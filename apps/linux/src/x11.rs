//! Background clipboard monitoring and synthetic paste through X11.
//!
//! Works on X11 sessions and — via XWayland's selection bridge — on GNOME/KDE Wayland
//! sessions, where unfocused Wayland clients cannot observe the clipboard. Runs on its own
//! thread with its own X connection; GTK is never touched from here.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use copiera_api::CaptureRequest;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, GrabMode, Keycode, ModMask, Property, Window,
    WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

const MAX_TEXT: usize = 4 * 1024 * 1024;
const MAX_IMAGE: usize = 32 * 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_millis(1500);

/// Writes performed by Copiera itself are ignored until this instant (ms since epoch).
#[derive(Default, Clone)]
pub struct SelfWriteGuard(Arc<AtomicI64>);

impl SelfWriteGuard {
    pub fn suppress_for(&self, d: Duration) {
        self.0.store(now_ms() + d.as_millis() as i64, Ordering::SeqCst);
    }
    fn active(&self) -> bool {
        now_ms() < self.0.load(Ordering::SeqCst)
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

struct Atoms {
    clipboard: Atom,
    targets: Atom,
    incr: Atom,
    utf8: Atom,
    text_plain: Atom,
    html: Atom,
    png: Atom,
    uri_list: Atom,
    kde_secret: Atom,
    wm_class: Atom,
    net_wm_pid: Atom,
    prop: Atom,
}

impl Atoms {
    fn new(c: &RustConnection) -> Result<Self, Box<dyn std::error::Error>> {
        let intern = |name: &str| -> Result<Atom, Box<dyn std::error::Error>> {
            Ok(c.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        Ok(Self {
            clipboard: intern("CLIPBOARD")?,
            targets: intern("TARGETS")?,
            incr: intern("INCR")?,
            utf8: intern("UTF8_STRING")?,
            text_plain: intern("text/plain;charset=utf-8")?,
            html: intern("text/html")?,
            png: intern("image/png")?,
            uri_list: intern("text/uri-list")?,
            kde_secret: intern("x-kde-passwordManagerHint")?,
            wm_class: intern("WM_CLASS")?,
            net_wm_pid: intern("_NET_WM_PID")?,
            prop: intern("COPIERA_SELECTION")?,
        })
    }
}

/// Starts the monitor thread. Returns `false` when no X server (or XWayland) is reachable.
pub fn spawn_monitor(guard: SelfWriteGuard, on_capture: impl Fn(CaptureRequest) + Send + 'static) -> bool {
    let Ok((conn, screen)) = RustConnection::connect(None) else {
        return false;
    };
    std::thread::Builder::new()
        .name("copiera-x11-monitor".into())
        .spawn(move || {
            if let Err(e) = run_monitor(conn, screen, guard, on_capture) {
                log::warn!("X11 clipboard monitor stopped: {e}");
            }
        })
        .is_ok()
}

fn run_monitor(
    conn: RustConnection,
    screen: usize,
    guard: SelfWriteGuard,
    on_capture: impl Fn(CaptureRequest),
) -> Result<(), Box<dyn std::error::Error>> {
    conn.xfixes_query_version(5, 0)?.reply()?;
    let atoms = Atoms::new(&conn)?;
    let root = conn.setup().roots[screen].root;
    let win = conn.generate_id()?;
    conn.create_window(
        0,
        win,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?;
    conn.xfixes_select_selection_input(
        win,
        atoms.clipboard,
        SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE,
    )?;
    conn.flush()?;
    log::info!("watching the clipboard through X11/XWayland");

    loop {
        let event = conn.wait_for_event()?;
        let Event::XfixesSelectionNotify(ev) = event else { continue };
        if ev.selection != atoms.clipboard || ev.owner == NONE || guard.active() {
            continue;
        }
        // Let the owner finish publishing its formats.
        std::thread::sleep(Duration::from_millis(30));
        match read_clipboard(&conn, win, &atoms, ev.owner) {
            Ok(Some(req)) => on_capture(req),
            Ok(None) => {}
            Err(e) => log::debug!("clipboard read failed: {e}"),
        }
    }
}

fn read_clipboard(
    conn: &RustConnection,
    win: Window,
    atoms: &Atoms,
    owner: Window,
) -> Result<Option<CaptureRequest>, Box<dyn std::error::Error>> {
    let Some(targets_raw) = read_target(conn, win, atoms, atoms.targets, 64 * 1024)? else {
        return Ok(None);
    };
    let targets: Vec<Atom> = targets_raw.as_chunks::<4>().0.iter().copied().map(u32::from_ne_bytes).collect();
    let has = |a: Atom| targets.contains(&a);

    let concealed = has(atoms.kde_secret)
        && read_target(conn, win, atoms, atoms.kde_secret, 64)?.is_some_and(|v| v.starts_with(b"secret"));

    let mut req = CaptureRequest { concealed, ..Default::default() };
    let text_atom = [atoms.utf8, atoms.text_plain].into_iter().find(|a| has(*a));
    if let Some(a) = text_atom {
        req.text = read_target(conn, win, atoms, a, MAX_TEXT)?.map(|b| String::from_utf8_lossy(&b).into_owned());
    }
    if has(atoms.uri_list)
        && let Some(list) = read_target(conn, win, atoms, atoms.uri_list, MAX_TEXT)?
    {
        req.files = String::from_utf8_lossy(&list)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_owned)
            .collect();
    }
    if has(atoms.html) && req.files.is_empty() {
        req.html = read_target(conn, win, atoms, atoms.html, MAX_TEXT)?.map(|b| decode_html(&b));
    }
    if req.text.is_none()
        && req.files.is_empty()
        && has(atoms.png)
        && let Some(png) = read_target(conn, win, atoms, atoms.png, MAX_IMAGE)?
    {
        let (w, h) = png_size(&png).unwrap_or((0, 0));
        req.image_png = Some(png);
        req.image_width = w;
        req.image_height = h;
    }
    if !req.files.is_empty() {
        req.text = None; // file managers also publish the paths as text
    }
    let (app_id, app_name) = owner_app(conn, atoms, owner);
    req.source_app_id = app_id;
    req.source_app_name = app_name;
    Ok(Some(req))
}

/// Requests `target` from the CLIPBOARD owner and reads it, including INCR transfers.
fn read_target(
    conn: &RustConnection,
    win: Window,
    atoms: &Atoms,
    target: Atom,
    max: usize,
) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>> {
    conn.convert_selection(win, atoms.clipboard, target, atoms.prop, CURRENT_TIME)?;
    conn.flush()?;
    let deadline = Instant::now() + READ_TIMEOUT;
    loop {
        match conn.poll_for_event()? {
            Some(Event::SelectionNotify(ev)) if ev.requestor == win => {
                if ev.property == NONE {
                    return Ok(None);
                }
                break;
            }
            Some(_) => {}
            None if Instant::now() > deadline => return Ok(None),
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    let reply = conn.get_property(true, win, atoms.prop, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
    if reply.type_ != atoms.incr {
        return Ok(Some(reply.value));
    }
    // INCR: the owner sends chunks; each PropertyNotify(NewValue) carries the next one.
    let mut data = Vec::new();
    let deadline = Instant::now() + READ_TIMEOUT * 4;
    loop {
        match conn.poll_for_event()? {
            Some(Event::PropertyNotify(ev))
                if ev.window == win && ev.atom == atoms.prop && ev.state == Property::NEW_VALUE =>
            {
                let chunk = conn.get_property(true, win, atoms.prop, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
                if chunk.value.is_empty() {
                    return Ok(Some(data));
                }
                data.extend_from_slice(&chunk.value);
                if data.len() > max {
                    return Ok(None);
                }
            }
            Some(_) => {}
            None if Instant::now() > deadline => return Ok(None),
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

fn owner_app(conn: &RustConnection, atoms: &Atoms, owner: Window) -> (Option<String>, Option<String>) {
    // Prefer the process name: owner windows are often hidden helper windows without WM_CLASS.
    let pid = conn
        .get_property(false, owner, atoms.net_wm_pid, AtomEnum::CARDINAL, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut v| v.next()));
    if let Some(pid) = pid
        && let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm"))
    {
        let comm = comm.trim().to_owned();
        return (Some(comm.clone()), Some(comm));
    }
    let class = conn
        .get_property(false, owner, atoms.wm_class, AtomEnum::STRING, 0, 256)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.value);
    match class {
        Some(v) if !v.is_empty() => {
            let parts: Vec<String> = v
                .split(|b| *b == 0)
                .filter(|p| !p.is_empty())
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect();
            (parts.first().cloned(), parts.last().cloned())
        }
        _ => (None, None),
    }
}

/// Firefox publishes text/html as UTF-16 with a BOM; everyone else uses UTF-8.
fn decode_html(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(png[20..24].try_into().ok()?);
    Some((w, h))
}

/// Sends Ctrl+V to the focused window with XTest (X11 sessions only).
pub fn send_paste() -> Result<(), Box<dyn std::error::Error>> {
    let (conn, _) = RustConnection::connect(None)?;
    const XK_CONTROL_L: u32 = 0xffe3;
    const XK_V: u32 = 0x0076;
    let ctrl = keycode_for(&conn, XK_CONTROL_L)?.ok_or("no Control key")?;
    let v = keycode_for(&conn, XK_V)?.ok_or("no V key")?;
    let root = conn.setup().roots[0].root;
    for (kind, code) in [(2u8, ctrl), (2, v), (3, v), (3, ctrl)] {
        // 2 = KeyPress, 3 = KeyRelease
        conn.xtest_fake_input(kind, code, CURRENT_TIME, root, 0, 0, 0)?;
    }
    conn.sync()?;
    Ok(())
}

fn keycode_for(conn: &RustConnection, keysym: u32) -> Result<Option<Keycode>, Box<dyn std::error::Error>> {
    let setup = conn.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let mapping = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let per = usize::from(mapping.keysyms_per_keycode).max(1);
    Ok(mapping.keysyms.chunks(per).position(|syms| syms.contains(&keysym)).map(|i| min + i as u8))
}

/// A passive grab of one key combination on the root window (X11 sessions).
pub struct HotkeyGrab {
    conn: Arc<RustConnection>,
    root: Window,
    current: Arc<Mutex<Option<(Keycode, ModMask)>>>,
}

/// Lock modifiers that must not prevent the shortcut from firing (Caps Lock, Num Lock).
fn locks() -> [ModMask; 4] {
    [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2]
}

impl HotkeyGrab {
    pub fn spawn(on_press: impl Fn() + Send + 'static) -> Option<Self> {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let conn = Arc::new(conn);
        let root = conn.setup().roots[screen].root;
        let current: Arc<Mutex<Option<(Keycode, ModMask)>>> = Arc::default();
        let (c, cur) = (conn.clone(), current.clone());
        std::thread::Builder::new()
            .name("copiera-x11-hotkey".into())
            .spawn(move || {
                let mut last = Instant::now() - Duration::from_secs(1);
                while let Ok(event) = c.wait_for_event() {
                    let Event::KeyPress(ev) = event else { continue };
                    let wanted = *cur.lock().unwrap_or_else(|e| e.into_inner());
                    let state = u16::from(ev.state) & !(u16::from(ModMask::LOCK) | u16::from(ModMask::M2));
                    // Auto-repeat sends a stream of presses while the key is held.
                    if wanted == Some((ev.detail, ModMask::from(state))) && last.elapsed() > Duration::from_millis(250)
                    {
                        last = Instant::now();
                        on_press();
                    }
                }
            })
            .ok()?;
        Some(Self { conn, root, current })
    }

    /// Replaces the grabbed combination. Fails when another client already grabbed it.
    pub fn set(&self, keysym: u32, ctrl: bool, shift: bool, alt: bool, sup: bool) -> Result<(), String> {
        let err = |e: &dyn std::fmt::Display| e.to_string();
        let keycode = keycode_for(&self.conn, keysym)
            .map_err(|e| err(&e))?
            .ok_or(crate::i18n::tr("This key is not on the keyboard"))?;
        let mut mods = ModMask::from(0u16);
        for (on, m) in [(ctrl, ModMask::CONTROL), (shift, ModMask::SHIFT), (alt, ModMask::M1), (sup, ModMask::M4)] {
            if on {
                mods |= m;
            }
        }
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((old_code, old_mods)) = current.take() {
            for lock in locks() {
                let _ = self.conn.ungrab_key(old_code, self.root, old_mods | lock);
            }
        }
        for lock in locks() {
            let grab = self.conn.grab_key(false, self.root, mods | lock, keycode, GrabMode::ASYNC, GrabMode::ASYNC);
            if let Err(e) = grab.map_err(|e| err(&e)).and_then(|c| c.check().map_err(|e| err(&e))) {
                for lock in locks() {
                    let _ = self.conn.ungrab_key(keycode, self.root, mods | lock);
                }
                let _ = self.conn.flush();
                log::warn!("cannot grab shortcut: {e}");
                return Err(crate::i18n::tr("Another application already uses this shortcut").into());
            }
        }
        *current = Some((keycode, mods));
        self.conn.flush().map_err(|e| err(&e))
    }
}

/// Places an X11 window at the bottom centre of the monitor under the pointer and keeps it above
/// other windows without a taskbar entry. GTK 4 has no window positioning API, so this goes
/// straight to the X server. `monitors` are (x, y, width, height) in device pixels.
pub fn place_panel(
    xid: u32,
    width: u32,
    height: u32,
    monitors: &[(i32, i32, i32, i32)],
) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::protocol::xproto::{ClientMessageEvent, ConfigureWindowAux};
    let (conn, screen) = RustConnection::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let pointer = conn.query_pointer(root)?.reply()?;
    let (px, py) = (i32::from(pointer.root_x), i32::from(pointer.root_y));
    let (mx, my, mw, mh) = monitors
        .iter()
        .copied()
        .find(|(x, y, w, h)| px >= *x && px < x + w && py >= *y && py < y + h)
        .or_else(|| monitors.first().copied())
        .ok_or("no monitor")?;
    let (w, h) = (width.min(mw as u32) as i32, height as i32);
    let x = mx + (mw - w) / 2;
    let y = my + mh - h - 12;
    conn.configure_window(xid, &ConfigureWindowAux::new().x(x).y(y))?;

    // _NET_WM_STATE: add ABOVE, SKIP_TASKBAR, SKIP_PAGER (EWMH client message to the root).
    let atom = |n: &str| -> Result<Atom, Box<dyn std::error::Error>> {
        Ok(conn.intern_atom(false, n.as_bytes())?.reply()?.atom)
    };
    let state = atom("_NET_WM_STATE")?;
    for pair in [
        ["_NET_WM_STATE_ABOVE", "_NET_WM_STATE_SKIP_TASKBAR"],
        ["_NET_WM_STATE_SKIP_PAGER", "_NET_WM_STATE_SKIP_PAGER"],
    ] {
        let data = [1, atom(pair[0])?, atom(pair[1])?, 1, 0];
        let ev = ClientMessageEvent::new(32, xid, state, data);
        conn.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev)?;
    }
    conn.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf16_html() {
        let mut b = vec![0xFF, 0xFE];
        b.extend("<b>é</b>".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode_html(&b), "<b>é</b>");
        assert_eq!(decode_html("<i>x</i>".as_bytes()), "<i>x</i>");
    }

    #[test]
    fn reads_png_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(640u32.to_be_bytes());
        png.extend(480u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((640, 480)));
    }
}
