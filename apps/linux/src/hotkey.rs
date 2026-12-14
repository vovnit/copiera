//! The global "show clipboard" shortcut.
//!
//! * Wayland: the XDG GlobalShortcuts portal (GNOME 48+, KDE Plasma, Hyprland). The desktop owns
//!   the binding: the user confirms it once and changes it in system settings.
//! * X11: a passive key grab on the root window, re-grabbed when the user changes the shortcut.
//! * Neither: users bind `copiera --toggle` as a custom shortcut (Preferences explains how).

use std::cell::RefCell;
use std::rc::Rc;

use ashpd::desktop::Session;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use copiera_api::Shortcut;
use futures_util::StreamExt;
use gtk::glib::translate::IntoGlib;
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::{State, x11};

const SHORTCUT_ID: &str = "toggle-panel";

/// How the shortcut is currently provided; drives the Preferences row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    Pending,
    /// Bound through the portal; `trigger` is the desktop's own description (e.g. "Ctrl+Shift+V").
    Portal {
        trigger: Option<String>,
        configurable: bool,
    },
    X11,
    Unavailable,
}

struct Portal {
    proxy: GlobalShortcuts,
    session: Session<GlobalShortcuts>,
}

thread_local! {
    static BACKEND: RefCell<Backend> = const { RefCell::new(Backend::Pending) };
    static PORTAL: RefCell<Option<Rc<Portal>>> = const { RefCell::new(None) };
    static GRAB: RefCell<Option<x11::HotkeyGrab>> = const { RefCell::new(None) };
}

pub fn backend() -> Backend {
    BACKEND.with_borrow(Clone::clone)
}

fn set_backend(b: Backend) {
    BACKEND.with_borrow_mut(|cur| *cur = b);
}

/// XKB keysym name for our key names (`V` → `v`, `PageUp` → `Page_Up`).
pub fn keysym_name(key: &str) -> String {
    match key {
        k if k.len() == 1 => k.to_ascii_lowercase(),
        "PageUp" => "Page_Up".into(),
        "PageDown" => "Page_Down".into(),
        "Space" | "Grave" | "Comma" | "Period" | "Slash" | "Semicolon" => key.to_ascii_lowercase(),
        k => k.to_owned(),
    }
}

/// Converts our shortcut to the XDG "shortcuts" trigger syntax, e.g. `CTRL+SHIFT+v`.
pub fn portal_trigger(s: &Shortcut) -> String {
    let mut parts: Vec<String> = Vec::new();
    if s.primary || s.control {
        parts.push("CTRL".into());
    }
    if s.alt {
        parts.push("ALT".into());
    }
    if s.shift {
        parts.push("SHIFT".into());
    }
    if s.meta {
        parts.push("LOGO".into());
    }
    parts.push(keysym_name(&s.key));
    parts.join("+")
}

/// Builds a shortcut from a key press in the "record shortcut" dialog.
pub fn from_key_event(key: gdk::Key, mods: gdk::ModifierType) -> Option<Shortcut> {
    let name = key.to_lower().name()?.to_string();
    let accel = [
        (mods.contains(gdk::ModifierType::CONTROL_MASK), "Ctrl"),
        (mods.contains(gdk::ModifierType::SUPER_MASK), "Super"),
        (mods.contains(gdk::ModifierType::ALT_MASK), "Alt"),
        (mods.contains(gdk::ModifierType::SHIFT_MASK), "Shift"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, m)| *m)
    .chain([name.replace('_', "").as_str()])
    .collect::<Vec<_>>()
    .join("+");
    copiera_api::parse_shortcut(accel)
}

pub fn start(state: Rc<State>) {
    if state.x11_session {
        let (tx, rx) = async_channel::unbounded::<()>();
        match x11::HotkeyGrab::spawn(move || {
            let _ = tx.try_send(());
        }) {
            Some(grab) => {
                GRAB.with_borrow_mut(|g| *g = Some(grab));
                if let Err(e) = apply_x11(&state.engine.settings().shortcut) {
                    log::warn!("cannot register the shortcut: {e}");
                }
                set_backend(Backend::X11);
                let state = state.clone();
                glib::spawn_future_local(async move {
                    while rx.recv().await.is_ok() {
                        state.toggle_panel();
                    }
                });
                return;
            }
            None => log::warn!("cannot grab keys on this X server"),
        }
    }
    glib::spawn_future_local(async move {
        if let Err(e) = run_portal(&state).await {
            log::info!("GlobalShortcuts portal unavailable ({e}); bind `copiera --toggle` in system settings");
            set_backend(Backend::Unavailable);
        }
    });
}

/// Re-grabs after the user changed the shortcut (X11 only; portal bindings belong to the desktop).
/// Returns an error message when another application already owns the combination.
pub fn apply(shortcut: &Shortcut) -> Result<(), String> {
    match backend() {
        Backend::X11 => apply_x11(shortcut),
        _ => Ok(()),
    }
}

fn apply_x11(s: &Shortcut) -> Result<(), String> {
    let keysym = gdk::Key::from_name(keysym_name(&s.key)).ok_or("unknown key")?.into_glib();
    GRAB.with_borrow(|g| match g {
        Some(g) => g.set(keysym, s.primary || s.control, s.shift, s.alt, s.meta),
        None => Err("no X11 connection".into()),
    })
}

/// Opens the desktop's own shortcut settings for Copiera (portal version 2+).
pub fn configure_in_system() {
    let Some(portal) = PORTAL.with_borrow(Clone::clone) else { return };
    glib::spawn_future_local(async move {
        if let Err(e) = portal.proxy.configure_shortcuts(&portal.session, None, Default::default()).await {
            log::warn!("cannot open shortcut settings: {e}");
        }
    });
}

async fn run_portal(state: &Rc<State>) -> ashpd::Result<()> {
    let proxy = GlobalShortcuts::new().await?;
    let session = proxy.create_session(Default::default()).await?;
    let trigger = portal_trigger(&state.engine.settings().shortcut);
    let shortcut = NewShortcut::new(SHORTCUT_ID, crate::i18n::tr("Show clipboard history"))
        .preferred_trigger(Some(trigger.as_str()));
    let bound = proxy.bind_shortcuts(&session, &[shortcut], None, Default::default()).await?.response()?;
    let description = bound
        .shortcuts()
        .iter()
        .find(|s| s.id() == SHORTCUT_ID)
        .map(|s| s.trigger_description().to_owned())
        .filter(|d| !d.is_empty());
    set_backend(Backend::Portal { trigger: description, configurable: proxy.version() >= 2 });
    let mut activated = proxy.receive_activated().await?;
    PORTAL.with_borrow_mut(|p| *p = Some(Rc::new(Portal { proxy, session })));
    while let Some(event) = activated.next().await {
        if event.shortcut_id() != SHORTCUT_ID {
            continue;
        }
        // Wayland focus: present the panel with the activation token the compositor gave us.
        let token = event.options().get("activation_token").and_then(|v| String::try_from(v.clone()).ok());
        if let (Some(token), Some(panel)) = (token, state.panel.get()) {
            panel.window.set_startup_id(&token);
        }
        state.toggle_panel();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_syntax() {
        let s = copiera_api::default_settings().shortcut;
        assert_eq!(portal_trigger(&s), "CTRL+SHIFT+v");
        let s = copiera_api::parse_shortcut("Meta+Alt+Space".into()).unwrap();
        assert_eq!(portal_trigger(&s), "ALT+LOGO+space");
        let s = copiera_api::parse_shortcut("Ctrl+PageUp".into()).unwrap();
        assert_eq!(portal_trigger(&s), "CTRL+Page_Up");
    }

    #[test]
    fn records_key_events() {
        let mods = gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK;
        let s = from_key_event(gdk::Key::V, mods).unwrap();
        assert_eq!(s, copiera_api::default_settings().shortcut);
        let s = from_key_event(gdk::Key::Page_Up, gdk::ModifierType::ALT_MASK).unwrap();
        assert_eq!(s.key, "PageUp");
        assert!(from_key_event(gdk::Key::v, gdk::ModifierType::empty()).is_none(), "needs a modifier");
    }
}
