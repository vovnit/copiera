//! Copiera for Linux: a GTK 4 + libadwaita shell around `copiera-api`.
//!
//! Lifecycle: the app starts in the background (GApplication hold), watches the clipboard and
//! shows the bottom panel on the global shortcut or `copiera --toggle`.

mod card;
mod clipboard;
mod errors;
mod hotkey;
mod i18n;
mod panel;
mod prefs;
mod secrets;
mod x11;

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use copiera_api::{CopieraEngine, EngineConfig, EngineObserver, Platform, SyncPhase, SyncStatus, VaultStatus};
use gtk::{gio, glib};

pub const APP_ID: &str = "io.github.vovnit.Copiera";

static GLIB_LOGGER: glib::GlibLogger =
    glib::GlibLogger::new(glib::GlibLoggerFormat::Plain, glib::GlibLoggerDomain::CrateTarget);

/// Events from engine threads, delivered on the GTK main loop.
#[derive(Debug, Clone, Copy)]
pub enum UiEvent {
    HistoryChanged,
    VaultChanged,
    SyncChanged,
}

struct Observer(async_channel::Sender<UiEvent>);

impl EngineObserver for Observer {
    fn history_changed(&self) {
        let _ = self.0.try_send(UiEvent::HistoryChanged);
    }
    fn vault_changed(&self, _status: VaultStatus) {
        let _ = self.0.try_send(UiEvent::VaultChanged);
    }
    fn sync_changed(&self, _status: SyncStatus) {
        let _ = self.0.try_send(UiEvent::SyncChanged);
    }
}

/// Shared application state (main thread only, except `engine` which is thread-safe).
pub struct State {
    pub app: adw::Application,
    pub engine: Arc<CopieraEngine>,
    pub guard: x11::SelfWriteGuard,
    pub panel: OnceCell<panel::Panel>,
    pub x11_session: bool,
}

impl State {
    pub fn panel(self: &Rc<Self>) -> &panel::Panel {
        self.panel.get_or_init(|| panel::Panel::new(self.clone()))
    }

    pub fn toggle_panel(self: &Rc<Self>) {
        let panel = self.panel();
        if panel.window.is_visible() {
            panel.window.set_visible(false);
        } else {
            let _ = self.engine.run_maintenance();
            panel.show();
        }
    }
}

fn main() -> glib::ExitCode {
    log::set_logger(&GLIB_LOGGER).ok();
    log::set_max_level(log::LevelFilter::Info);
    i18n::init();

    let app =
        adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.add_main_option(
        "toggle",
        b't'.into(),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        i18n::tr("Show or hide the clipboard panel"),
        None,
    );
    app.add_main_option(
        "preferences",
        b'p'.into(),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        i18n::tr("Open preferences"),
        None,
    );
    app.add_main_option(
        "background",
        b'b'.into(),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        i18n::tr("Start without showing the panel"),
        None,
    );

    let state: Rc<OnceCell<Rc<State>>> = Rc::default();

    app.connect_startup({
        let state = state.clone();
        move |app| match startup(app) {
            Ok(s) => {
                let _ = state.set(s);
            }
            Err(e) => {
                log::error!("cannot start Copiera: {e}");
                app.quit();
            }
        }
    });

    app.connect_command_line({
        let state = state.clone();
        move |app, cmd| {
            let Some(state) = state.get() else { return glib::ExitCode::FAILURE };
            let opts = cmd.options_dict();
            if opts.contains("preferences") {
                prefs::present(state, None);
            } else if opts.contains("toggle") || (!opts.contains("background") && cmd.is_remote()) {
                state.toggle_panel();
            } else if !opts.contains("background") {
                state.panel().show();
            }
            app.activate_action("noop", None);
            glib::ExitCode::SUCCESS
        }
    });

    app.run()
}

fn startup(app: &adw::Application) -> Result<Rc<State>, Box<dyn std::error::Error>> {
    let data_dir = glib::user_data_dir().join("copiera");
    let engine = CopieraEngine::new(
        EngineConfig { data_dir: data_dir.to_string_lossy().into_owned(), platform: Platform::Linux },
        Arc::new(secrets::SecretService::new()),
    )?;
    let (tx, rx) = async_channel::unbounded();
    engine.set_observer(Some(Arc::new(Observer(tx))));

    let x11_session = std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "x11");
    let state = Rc::new(State {
        app: app.clone(),
        engine: engine.clone(),
        guard: x11::SelfWriteGuard::default(),
        panel: OnceCell::new(),
        x11_session,
    });

    // Keep running without windows: Copiera is a background utility.
    std::mem::forget(app.hold());
    install_actions(&state);
    load_css();

    // Background clipboard monitoring (X11, or XWayland on Wayland sessions).
    let capture_engine = engine.clone();
    if !x11::spawn_monitor(state.guard.clone(), move |req| {
        if let Err(e) = capture_engine.capture(req) {
            log::warn!("capture failed: {e}");
        }
    }) {
        log::warn!("no X11/XWayland display: history is captured only while Copiera is focused");
    }

    hotkey::start(state.clone());

    // Engine → UI events.
    glib::spawn_future_local({
        let state = state.clone();
        async move {
            while let Ok(event) = rx.recv().await {
                if let Some(panel) = state.panel.get() {
                    panel.handle(event);
                }
                prefs::handle(event);
            }
        }
    });

    // Periodic maintenance + background sync.
    glib::timeout_add_seconds_local(60, {
        let state = state.clone();
        let mut minutes = 0u32;
        move || {
            minutes += 1;
            let _ = state.engine.run_maintenance();
            let settings = state.engine.settings();
            if settings.sync.provider != copiera_api::SyncProvider::None
                && minutes.is_multiple_of(settings.sync.interval_minutes.max(1))
                && state.engine.sync_status().phase != SyncPhase::NeedsPassphrase
            {
                let engine = state.engine.clone();
                gio::spawn_blocking(move || engine.sync_now());
            }
            glib::ControlFlow::Continue
        }
    });
    glib::timeout_add_local_once(Duration::from_secs(3), {
        let engine = engine.clone();
        move || {
            gio::spawn_blocking(move || {
                let _ = engine.run_maintenance();
                if engine.settings().sync.provider != copiera_api::SyncProvider::None {
                    let _ = engine.sync_now();
                }
            });
        }
    });
    Ok(state)
}

fn install_actions(state: &Rc<State>) {
    let app = &state.app;
    let toggle = gio::SimpleAction::new("toggle", None);
    toggle.connect_activate({
        let state = state.clone();
        move |_, _| state.toggle_panel()
    });
    let preferences = gio::SimpleAction::new("preferences", None);
    preferences.connect_activate({
        let state = state.clone();
        move |_, _| prefs::present(&state, state.panel.get().map(|p| p.window.clone().upcast()))
    });
    let pause =
        gio::SimpleAction::new_stateful("pause", None, &(!state.engine.settings().capture_enabled).to_variant());
    pause.connect_activate({
        let state = state.clone();
        move |action, _| {
            let mut s = state.engine.settings();
            s.capture_enabled = !s.capture_enabled;
            action.set_state(&(!s.capture_enabled).to_variant());
            let _ = state.engine.update_settings(s);
        }
    });
    let quit = gio::SimpleAction::new("quit", None);
    quit.connect_activate({
        let app = app.clone();
        move |_, _| app.quit()
    });
    let noop = gio::SimpleAction::new("noop", None);
    for a in [&toggle, &preferences, &pause, &quit, &noop] {
        app.add_action(a);
    }
    app.set_accels_for_action("app.preferences", &["<Control>comma"]);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
}

fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}
