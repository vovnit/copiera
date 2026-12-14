//! Preferences: an `adw::PreferencesDialog` with General, History, Privacy, Sync and Snippets
//! pages. Every control writes through to the engine immediately (GNOME HIG: no Apply button).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use copiera_api::{RemoteState, Retention, Settings, Snippet, SnippetDraft, SyncPhase, SyncProvider, VaultState};
use gtk::{gio, glib};

use crate::i18n::{n_, tr, trc, trn};
use crate::{State, UiEvent, card, errors, hotkey};

const RETENTIONS: &[(Retention, &str)] = &[
    (Retention::Day, n_("1 Day")),
    (Retention::Week, n_("1 Week")),
    (Retention::Month, n_("1 Month")),
    (Retention::ThreeMonths, n_("3 Months")),
    (Retention::Year, n_("1 Year")),
    (Retention::Forever, n_("Forever")),
];

/// Providers offered on Linux (iCloud has no Linux API).
const PROVIDERS: &[(SyncProvider, &str)] =
    &[(SyncProvider::None, n_("Off")), (SyncProvider::WebDav, "WebDAV"), (SyncProvider::Folder, n_("Folder"))];

struct Prefs {
    state: Rc<State>,
    dialog: adw::PreferencesDialog,
    vault_group: adw::PreferencesGroup,
    vault_rows: RefCell<Vec<gtk::Widget>>,
    sync_status: adw::ActionRow,
    sync_now: gtk::Button,
    snippets_group: adw::PreferencesGroup,
    snippet_rows: RefCell<Vec<gtk::Widget>>,
    excluded_list: gtk::ListBox,
}

thread_local! {
    static OPEN: RefCell<Weak<Prefs>> = const { RefCell::new(Weak::new()) };
}

/// Forwards engine events to an open Preferences dialog.
pub fn handle(event: UiEvent) {
    if let Some(p) = OPEN.with_borrow(Weak::upgrade) {
        match event {
            UiEvent::VaultChanged => p.refresh_vault(),
            UiEvent::SyncChanged => p.refresh_sync(),
            UiEvent::HistoryChanged => p.refresh_snippets(),
        }
    }
}

pub fn present(state: &Rc<State>, parent: Option<gtk::Widget>) {
    if let Some(p) = OPEN.with_borrow(Weak::upgrade) {
        p.dialog.present(parent.as_ref());
        return;
    }
    let dialog = adw::PreferencesDialog::builder().search_enabled(true).build();
    let p = Rc::new(Prefs {
        state: state.clone(),
        dialog: dialog.clone(),
        vault_group: adw::PreferencesGroup::builder()
            .title(tr("Passcode"))
            .description(tr(
                "Detected passwords, keys and card numbers are encrypted. Viewing or pasting them needs your passcode.",
            ))
            .build(),
        vault_rows: RefCell::default(),
        sync_status: adw::ActionRow::builder().title(tr("Status")).build(),
        sync_now: gtk::Button::builder().label(tr("Sync Now")).valign(gtk::Align::Center).build(),
        snippets_group: adw::PreferencesGroup::builder()
            .title(tr("Snippets"))
            .description(tr("Reusable text. Placeholders: {{date}}, {{time}}, {{clipboard}}, {{cursor}}."))
            .build(),
        snippet_rows: RefCell::default(),
        excluded_list: gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build(),
    });
    dialog.add(&p.general_page());
    dialog.add(&p.history_page());
    dialog.add(&p.privacy_page());
    dialog.add(&p.sync_page());
    dialog.add(&p.snippets_page());
    // Keep `p` alive exactly as long as the dialog.
    let keep = RefCell::new(Some(p.clone()));
    dialog.connect_closed(move |_| {
        keep.borrow_mut().take();
    });
    OPEN.with_borrow_mut(|o| *o = Rc::downgrade(&p));
    dialog.present(parent.as_ref());
}

/// Applies `f` to the current settings and saves them.
fn edit(state: &State, f: impl FnOnce(&mut Settings)) {
    let mut s = state.engine.settings();
    f(&mut s);
    if let Err(e) = state.engine.update_settings(s) {
        log::warn!("cannot save settings: {e}");
    }
}

fn switch_row(
    state: &Rc<State>,
    title: &str,
    subtitle: &str,
    get: fn(&Settings) -> bool,
    set: fn(&mut Settings, bool),
) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).active(get(&state.engine.settings())).build();
    if !subtitle.is_empty() {
        row.set_subtitle(subtitle);
    }
    let state = state.clone();
    row.connect_active_notify(move |r| edit(&state, |s| set(s, r.is_active())));
    row
}

fn spin_row(
    state: &Rc<State>,
    title: &str,
    subtitle: &str,
    range: (f64, f64, f64),
    get: fn(&Settings) -> u32,
    set: fn(&mut Settings, u32),
) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(range.0, range.1, range.2);
    row.set_title(title);
    if !subtitle.is_empty() {
        row.set_subtitle(subtitle);
    }
    row.set_value(f64::from(get(&state.engine.settings())));
    let state = state.clone();
    row.connect_value_notify(move |r| edit(&state, |s| set(s, r.value() as u32)));
    row
}

fn toast(dialog: &adw::PreferencesDialog, msg: &str) {
    dialog.add_toast(adw::Toast::new(msg));
}

impl Prefs {
    // ----- General ---------------------------------------------------------------

    fn general_page(self: &Rc<Self>) -> adw::PreferencesPage {
        let state = &self.state;
        let page =
            adw::PreferencesPage::builder().title(tr("General")).icon_name("preferences-system-symbolic").build();

        let capture = adw::PreferencesGroup::new();
        capture.add(&switch_row(
            state,
            tr("Save Clipboard History"),
            tr("Copied items are saved automatically"),
            |s| s.capture_enabled,
            |s, v| s.capture_enabled = v,
        ));
        page.add(&capture);

        let shortcut = adw::PreferencesGroup::builder().title(tr("Shortcut")).build();
        shortcut.add(&self.shortcut_row());
        page.add(&shortcut);

        let paste = adw::PreferencesGroup::builder().title(tr("Pasting")).build();
        let direct = switch_row(
            state,
            tr("Paste Directly"),
            tr("Insert the chosen item into the previous app. Otherwise it is only copied"),
            |s| s.paste_directly,
            |s, v| s.paste_directly = v,
        );
        if !state.x11_session {
            direct
                .set_subtitle(tr("Insert the chosen item into the previous app (X11 only — on Wayland press Ctrl+V)"));
        }
        paste.add(&direct);
        paste.add(&switch_row(
            state,
            trc("setting", "Paste as Plain Text"),
            tr("Strip formatting by default. Shift+Enter does the opposite"),
            |s| s.paste_plain_text,
            |s, v| s.paste_plain_text = v,
        ));
        page.add(&paste);

        let startup = adw::PreferencesGroup::builder().title(tr("Startup")).build();
        let login = adw::SwitchRow::builder()
            .title(tr("Launch at Login"))
            .subtitle(tr("Keep history even before you open Copiera"))
            .active(state.engine.settings().launch_at_login)
            .build();
        let st = state.clone();
        let dialog = self.dialog.clone();
        login.connect_active_notify(move |r| {
            let on = r.is_active();
            edit(&st, |s| s.launch_at_login = on);
            let dialog = dialog.clone();
            let r = r.clone();
            glib::spawn_future_local(async move {
                if let Err(e) = request_autostart(on).await {
                    log::warn!("autostart request failed: {e}");
                    toast(&dialog, tr("The system did not allow running in the background"));
                    if on {
                        r.set_active(false);
                    }
                }
            });
        });
        startup.add(&login);
        page.add(&startup);
        page
    }

    fn shortcut_row(self: &Rc<Self>) -> adw::ActionRow {
        let row = adw::ActionRow::builder().title(tr("Show Clipboard History")).build();
        let state = self.state.clone();
        match hotkey::backend() {
            hotkey::Backend::Portal { trigger, configurable } => {
                row.set_subtitle(tr("Managed by your desktop"));
                let label = trigger.unwrap_or_else(|| tr("Not set").into());
                row.add_suffix(&gtk::Label::builder().label(label).css_classes(["dim-label"]).build());
                if configurable {
                    let b = gtk::Button::builder().label(tr("Change…")).valign(gtk::Align::Center).build();
                    b.connect_clicked(|_| hotkey::configure_in_system());
                    row.add_suffix(&b);
                }
            }
            hotkey::Backend::X11 => {
                let accel = gtk_accel(&state.engine.settings().shortcut);
                let label = gtk::ShortcutLabel::new(&accel);
                label.set_valign(gtk::Align::Center);
                row.add_suffix(&label);
                row.set_activatable(true);
                let dialog = self.dialog.clone();
                row.connect_activated(move |_| record_shortcut(&state, &dialog, &label));
            }
            hotkey::Backend::Pending | hotkey::Backend::Unavailable => {
                row.set_subtitle(tr("Add a custom shortcut in system settings with the command “copiera --toggle”"));
                let copy = gtk::Button::builder()
                    .icon_name("edit-copy-symbolic")
                    .tooltip_text(tr("Copy Command"))
                    .valign(gtk::Align::Center)
                    .css_classes(["flat"])
                    .build();
                let dialog = self.dialog.clone();
                copy.connect_clicked(move |b| {
                    b.clipboard().set_text("copiera --toggle");
                    toast(&dialog, tr("Command copied"));
                });
                row.add_suffix(&copy);
            }
        }
        row
    }

    // ----- History -----------------------------------------------------------------

    fn history_page(self: &Rc<Self>) -> adw::PreferencesPage {
        let state = &self.state;
        let page =
            adw::PreferencesPage::builder().title(tr("History")).icon_name("document-open-recent-symbolic").build();
        let group = adw::PreferencesGroup::builder()
            .title(tr("Keep History"))
            .description(tr("Pinned items are kept forever"))
            .build();

        let names: Vec<&str> = RETENTIONS.iter().map(|(_, n)| tr(n)).collect();
        let retention =
            adw::ComboRow::builder().title(tr("Delete Items Older Than")).model(&gtk::StringList::new(&names)).build();
        let current = state.engine.settings().retention;
        retention.set_selected(RETENTIONS.iter().position(|(r, _)| *r == current).unwrap_or(2) as u32);
        let st = state.clone();
        retention.connect_selected_notify(move |r| {
            let value = RETENTIONS[r.selected() as usize].0;
            edit(&st, |s| s.retention = value);
            let _ = st.engine.run_maintenance();
        });
        group.add(&retention);
        group.add(&spin_row(
            state,
            tr("Maximum Items"),
            tr("Oldest unpinned items are removed first"),
            (100.0, 100_000.0, 100.0),
            |s| s.max_items,
            |s, v| s.max_items = v,
        ));
        group.add(&spin_row(
            state,
            tr("Largest Image"),
            tr("Megabytes"),
            (1.0, 200.0, 1.0),
            |s| s.max_image_mb,
            |s, v| s.max_image_mb = v,
        ));
        page.add(&group);

        let danger = adw::PreferencesGroup::new();
        let clear = adw::ActionRow::builder()
            .title(tr("Clear History"))
            .subtitle(tr("Delete every item except pinned ones"))
            .build();
        let button = gtk::Button::builder()
            .label(tr("Clear…"))
            .valign(gtk::Align::Center)
            .css_classes(["destructive-action"])
            .build();
        let (st, dialog) = (state.clone(), self.dialog.clone());
        button.connect_clicked(move |_| {
            let alert = adw::AlertDialog::new(
                Some(tr("Clear History?")),
                Some(tr("Unpinned items will be deleted on every synced device.")),
            );
            alert.add_responses(&[("cancel", tr("Cancel")), ("clear", tr("Clear"))]);
            alert.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
            let (st, d) = (st.clone(), dialog.clone());
            alert.connect_response(Some("clear"), move |_, _| match st.engine.clear_history(false) {
                Ok(n) => toast(&d, &trn("Deleted {n} item", "Deleted {n} items", n.into())),
                Err(e) => toast(&d, &errors::describe(&e)),
            });
            alert.present(Some(&dialog));
        });
        clear.add_suffix(&button);
        danger.add(&clear);
        page.add(&danger);
        page
    }

    // ----- Privacy -----------------------------------------------------------------

    fn privacy_page(self: &Rc<Self>) -> adw::PreferencesPage {
        let state = &self.state;
        let page = adw::PreferencesPage::builder().title(tr("Privacy")).icon_name("channel-secure-symbolic").build();

        let detect = adw::PreferencesGroup::builder().title(tr("Sensitive Content")).build();
        detect.add(&switch_row(
            state,
            tr("Skip Passwords From Password Managers"),
            tr("Items marked as concealed are never saved"),
            |s| s.ignore_concealed,
            |s, v| s.ignore_concealed = v,
        ));
        detect.add(&switch_row(
            state,
            tr("Skip Transient Items"),
            tr("Items apps mark as temporary"),
            |s| s.ignore_transient,
            |s, v| s.ignore_transient = v,
        ));
        detect.add(&switch_row(
            state,
            tr("Detect Sensitive Content"),
            tr("Recognize passwords, keys, tokens, card and bank numbers and hide them"),
            |s| s.detect_sensitive,
            |s, v| s.detect_sensitive = v,
        ));
        detect.add(&spin_row(
            state,
            tr("Forget Unprotected Secrets After"),
            tr("Minutes. Applies while no passcode is set"),
            (5.0, 1440.0, 5.0),
            |s| s.unprotected_sensitive_ttl_minutes,
            |s, v| s.unprotected_sensitive_ttl_minutes = v,
        ));
        page.add(&detect);

        page.add(&self.vault_group);
        self.refresh_vault();

        page.add(&self.excluded_apps_group());
        page
    }

    fn refresh_vault(self: &Rc<Self>) {
        for w in self.vault_rows.borrow_mut().drain(..) {
            self.vault_group.remove(&w);
        }
        let status = match self.state.engine.vault_status() {
            Ok(s) => s,
            Err(e) => return log::warn!("vault status: {e}"),
        };
        let mut rows: Vec<gtk::Widget> = Vec::new();
        match status.state {
            VaultState::NotSetUp => {
                let row = adw::ActionRow::builder()
                    .title(tr("Set Up Passcode"))
                    .subtitle(tr("Required to keep sensitive items longer than an hour"))
                    .activatable(true)
                    .build();
                row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
                let p = self.clone();
                row.connect_activated(move |_| p.passcode_dialog(None));
                rows.push(row.upcast());
            }
            state => {
                let locked = state == VaultState::Locked;
                let row = adw::ActionRow::builder()
                    .title(if locked { tr("Locked") } else { tr("Unlocked") })
                    .subtitle(if locked {
                        tr("Sensitive items stay hidden until you enter your passcode")
                    } else {
                        tr("Sensitive items can be viewed and pasted")
                    })
                    .build();
                row.add_prefix(&gtk::Image::from_icon_name(if locked {
                    "channel-secure-symbolic"
                } else {
                    "channel-insecure-symbolic"
                }));
                if !locked {
                    let lock = gtk::Button::builder().label(tr("Lock Now")).valign(gtk::Align::Center).build();
                    let st = self.state.clone();
                    lock.connect_clicked(move |_| st.engine.vault_lock());
                    row.add_suffix(&lock);
                }
                rows.push(row.upcast());

                let auto = spin_row(
                    &self.state,
                    tr("Lock Automatically After"),
                    tr("Minutes of inactivity"),
                    (1.0, 240.0, 1.0),
                    |s| s.auto_lock_minutes,
                    |s, v| s.auto_lock_minutes = v,
                );
                rows.push(auto.upcast());

                let change = adw::ActionRow::builder().title(tr("Change Passcode")).activatable(true).build();
                change.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
                let p = self.clone();
                change.connect_activated(move |_| p.passcode_dialog(Some(())));
                rows.push(change.upcast());

                let reset = adw::ActionRow::builder()
                    .title(tr("Forgot Passcode"))
                    .subtitle(tr("Deletes all protected items. They cannot be recovered"))
                    .activatable(true)
                    .build();
                reset.add_css_class("error");
                let p = self.clone();
                reset.connect_activated(move |_| p.reset_vault());
                rows.push(reset.upcast());
            }
        }
        for r in &rows {
            self.vault_group.add(r);
        }
        *self.vault_rows.borrow_mut() = rows;
    }

    /// `change`: `None` = set up a new passcode; `Some` = change the existing one.
    fn passcode_dialog(self: &Rc<Self>, change: Option<()>) {
        let current =
            gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text(tr("Current passcode")).build();
        let new = gtk::PasswordEntry::builder()
            .show_peek_icon(true)
            .placeholder_text(tr("New passcode (6+ characters)"))
            .build();
        let confirm = gtk::PasswordEntry::builder()
            .show_peek_icon(true)
            .placeholder_text(tr("Repeat new passcode"))
            .activates_default(true)
            .build();
        let form = gtk::Box::new(gtk::Orientation::Vertical, 8);
        if change.is_some() {
            form.append(&current);
        }
        form.append(&new);
        form.append(&confirm);
        let alert = adw::AlertDialog::builder()
            .heading(if change.is_some() { tr("Change Passcode") } else { tr("Set Up Passcode") })
            .body(tr("There is no way to recover a forgotten passcode. Protected items would have to be deleted."))
            .extra_child(&form)
            .default_response("ok")
            .close_response("cancel")
            .build();
        alert.add_responses(&[("cancel", tr("Cancel")), ("ok", tr("Save"))]);
        alert.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        alert.set_response_enabled("ok", false);
        let validate = {
            let (alert, new, confirm) = (alert.clone(), new.clone(), confirm.clone());
            move || {
                let (a, b) = (new.text(), confirm.text());
                alert.set_response_enabled("ok", a.chars().count() >= 6 && a == b);
            }
        };
        new.connect_changed({
            let v = validate.clone();
            move |_| v()
        });
        confirm.connect_changed(move |_| validate());
        let p = self.clone();
        alert.connect_response(Some("ok"), move |_, _| {
            let engine = p.state.engine.clone();
            let (cur, pass) = (current.text().to_string(), new.text().to_string());
            let p = p.clone();
            glib::spawn_future_local(async move {
                let result = gio::spawn_blocking(move || match change {
                    Some(()) => engine.vault_change_passcode(cur, pass),
                    None => engine.vault_setup(pass),
                })
                .await;
                match result {
                    Ok(Ok(())) => toast(&p.dialog, tr("Passcode saved")),
                    Ok(Err(e)) => toast(&p.dialog, &errors::describe(&e)),
                    Err(_) => toast(&p.dialog, tr("Something went wrong")),
                }
                p.refresh_vault();
            });
        });
        alert.present(Some(&self.dialog));
    }

    fn reset_vault(self: &Rc<Self>) {
        let alert = adw::AlertDialog::new(
            Some(tr("Delete Protected Items?")),
            Some(tr(
                "Your passcode will be removed and every protected item deleted on all synced devices. This cannot be undone.",
            )),
        );
        alert.add_responses(&[("cancel", tr("Cancel")), ("reset", tr("Delete and Reset"))]);
        alert.set_response_appearance("reset", adw::ResponseAppearance::Destructive);
        let p = self.clone();
        alert.connect_response(Some("reset"), move |_, _| {
            match p.state.engine.vault_reset() {
                Ok(n) => toast(&p.dialog, &trn("Deleted {n} protected item", "Deleted {n} protected items", n.into())),
                Err(e) => toast(&p.dialog, &errors::describe(&e)),
            }
            p.refresh_vault();
        });
        alert.present(Some(&self.dialog));
    }

    fn excluded_apps_group(self: &Rc<Self>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::builder()
            .title(tr("Ignored Apps"))
            .description(tr("Nothing copied in these apps is saved. Use the process or window class name"))
            .build();
        group.add(&self.excluded_list);
        self.refresh_excluded();
        group
    }

    fn refresh_excluded(self: &Rc<Self>) {
        let list = &self.excluded_list;
        list.remove_all();
        for app in self.state.engine.settings().excluded_apps {
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(&app)).build();
            let remove = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text(tr("Remove"))
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            let p = Rc::downgrade(self);
            remove.connect_clicked(move |_| {
                if let Some(p) = p.upgrade() {
                    edit(&p.state, |s| s.excluded_apps.retain(|a| a != &app));
                    p.refresh_excluded();
                }
            });
            row.add_suffix(&remove);
            list.append(&row);
        }
        let add = adw::EntryRow::builder().title(tr("Add App")).show_apply_button(true).build();
        let p = Rc::downgrade(self);
        add.connect_apply(move |e| {
            let name = e.text().trim().to_owned();
            let Some(p) = p.upgrade().filter(|_| !name.is_empty()) else { return };
            edit(&p.state, |s| {
                if !s.excluded_apps.iter().any(|a| a.eq_ignore_ascii_case(&name)) {
                    s.excluded_apps.push(name);
                }
            });
            // Rebuilding removes the row this handler runs in: do it afterwards.
            glib::idle_add_local_once(move || p.refresh_excluded());
        });
        list.append(&add);
    }

    // ----- Sync --------------------------------------------------------------------

    fn sync_page(self: &Rc<Self>) -> adw::PreferencesPage {
        let state = &self.state;
        let settings = state.engine.settings();
        let page = adw::PreferencesPage::builder().title(tr("Sync")).icon_name("emblem-synchronizing-symbolic").build();

        let provider_group = adw::PreferencesGroup::builder()
            .title(tr("Sync Between Devices"))
            .description(tr(
                "Everything is end-to-end encrypted with your sync passphrase before it leaves this device",
            ))
            .build();
        let names: Vec<&str> = PROVIDERS.iter().map(|(_, n)| tr(n)).collect();
        let provider = adw::ComboRow::builder().title(tr("Sync With")).model(&gtk::StringList::new(&names)).build();
        provider.set_selected(PROVIDERS.iter().position(|(p, _)| *p == settings.sync.provider).unwrap_or(0) as u32);
        provider_group.add(&provider);

        let webdav = adw::PreferencesGroup::builder()
            .title(tr("WebDAV Server"))
            .description(tr("Nextcloud, ownCloud, Synology, Fastmail, Koofr, Yandex Disk and others"))
            .build();
        let url = adw::EntryRow::builder()
            .title(tr("Server Address"))
            .text(settings.sync.webdav_url.clone().unwrap_or_default())
            .show_apply_button(true)
            .input_purpose(gtk::InputPurpose::Url)
            .build();
        let user = adw::EntryRow::builder()
            .title(tr("Username"))
            .text(settings.sync.webdav_username.clone().unwrap_or_default())
            .show_apply_button(true)
            .build();
        let password = adw::PasswordEntryRow::builder().title(tr("App Password")).show_apply_button(true).build();
        webdav.add(&url);
        webdav.add(&user);
        webdav.add(&password);

        let folder = adw::PreferencesGroup::builder()
            .title(tr("Folder"))
            .description(tr("A folder kept in sync by another app, such as Syncthing or the Nextcloud client"))
            .build();
        let folder_row = adw::ActionRow::builder()
            .title(tr("Location"))
            .subtitle(settings.sync.folder_path.clone().unwrap_or_else(|| tr("Not chosen").into()))
            .activatable(true)
            .build();
        folder_row.add_suffix(&gtk::Image::from_icon_name("folder-open-symbolic"));
        folder.add(&folder_row);

        let options = adw::PreferencesGroup::builder().title(tr("Options")).build();
        options.add(&switch_row(state, tr("Sync Images"), "", |s| s.sync.sync_images, |s, v| s.sync.sync_images = v));
        options.add(&switch_row(
            state,
            tr("Sync Sensitive Items"),
            tr("They stay encrypted with your passcode"),
            |s| s.sync.sync_sensitive,
            |s, v| s.sync.sync_sensitive = v,
        ));
        options.add(&spin_row(
            state,
            tr("Sync Every"),
            tr("Minutes"),
            (1.0, 120.0, 1.0),
            |s| s.sync.interval_minutes,
            |s, v| s.sync.interval_minutes = v,
        ));

        let status = adw::PreferencesGroup::new();
        self.sync_status.add_suffix(&self.sync_now);
        status.add(&self.sync_status);
        let disconnect = adw::ActionRow::builder()
            .title(tr("Disconnect This Device"))
            .subtitle(tr("Stops syncing and forgets the passphrase. Synced data stays on the server"))
            .activatable(true)
            .build();
        status.add(&disconnect);

        for g in [&provider_group, &webdav, &folder, &options, &status] {
            page.add(g);
        }

        let update_visibility = {
            let (webdav, folder, options, status) = (webdav.clone(), folder.clone(), options.clone(), status.clone());
            move |p: SyncProvider| {
                webdav.set_visible(p == SyncProvider::WebDav);
                folder.set_visible(p == SyncProvider::Folder);
                options.set_visible(p != SyncProvider::None);
                status.set_visible(p != SyncProvider::None);
            }
        };
        update_visibility(settings.sync.provider);

        let p = self.clone();
        provider.connect_selected_notify(move |r| {
            let value = PROVIDERS[r.selected() as usize].0;
            edit(&p.state, |s| s.sync.provider = value);
            update_visibility(value);
            p.refresh_sync();
        });
        let st = state.clone();
        url.connect_apply(move |e| {
            let v = e.text().trim().to_owned();
            edit(&st, |s| s.sync.webdav_url = Some(v).filter(|v| !v.is_empty()));
        });
        let st = state.clone();
        user.connect_apply(move |e| {
            let v = e.text().trim().to_owned();
            edit(&st, |s| s.sync.webdav_username = Some(v).filter(|v| !v.is_empty()));
        });
        let p = self.clone();
        password.connect_apply(move |e| match p.state.engine.sync_set_webdav_password(e.text().to_string()) {
            Ok(()) => {
                e.set_text("");
                toast(&p.dialog, tr("Password saved to your keyring"));
                p.start_sync();
            }
            Err(err) => toast(&p.dialog, &errors::describe(&err)),
        });
        let p = self.clone();
        folder_row.connect_activated(move |row| {
            let chooser = gtk::FileDialog::builder().title(tr("Choose Sync Folder")).modal(true).build();
            let window = row.root().and_downcast::<gtk::Window>();
            let (p, row) = (p.clone(), row.clone());
            chooser.select_folder(window.as_ref(), gio::Cancellable::NONE, move |res| {
                if let Some(path) = res.ok().and_then(|f| f.path()) {
                    let path = path.to_string_lossy().into_owned();
                    row.set_subtitle(&path);
                    edit(&p.state, |s| s.sync.folder_path = Some(path));
                    p.start_sync();
                }
            });
        });
        let p = self.clone();
        self.sync_now.connect_clicked(move |_| p.start_sync());
        let p = self.clone();
        disconnect.connect_activated(move |_| {
            let alert = adw::AlertDialog::new(
                Some(tr("Disconnect This Device?")),
                Some(tr("You will need the sync passphrase to connect again.")),
            );
            alert.add_responses(&[("cancel", tr("Cancel")), ("disconnect", tr("Disconnect"))]);
            alert.set_response_appearance("disconnect", adw::ResponseAppearance::Destructive);
            let p2 = p.clone();
            alert.connect_response(Some("disconnect"), move |_, _| {
                if let Err(e) = p2.state.engine.sync_disconnect() {
                    toast(&p2.dialog, &errors::describe(&e));
                }
                p2.refresh_sync();
            });
            alert.present(Some(&p.dialog));
        });
        self.refresh_sync();
        page
    }

    fn refresh_sync(self: &Rc<Self>) {
        let status = self.state.engine.sync_status();
        let (text, busy) = match status.phase {
            SyncPhase::Disabled => (tr("Off").to_owned(), false),
            SyncPhase::Syncing => (tr("Syncing…").to_owned(), true),
            SyncPhase::NeedsPassphrase => (tr("Passphrase needed").to_owned(), false),
            SyncPhase::Error => {
                (tr("Failed: {error}").replace("{error}", &status.last_error.unwrap_or_default()), false)
            }
            SyncPhase::Idle => match status.last_success_at {
                Some(t) => (tr("Up to date · synced {time}").replace("{time}", &card::relative_time(t)), false),
                None => (tr("Ready").to_owned(), false),
            },
        };
        self.sync_status.set_subtitle(&text);
        self.sync_now.set_sensitive(!busy);
    }

    /// Runs a sync; asks for (or creates) the passphrase first when needed.
    fn start_sync(self: &Rc<Self>) {
        let p = self.clone();
        glib::spawn_future_local(async move {
            let engine = p.state.engine.clone();
            let needs_passphrase = !matches!(engine.sync_has_passphrase(), Ok(true));
            if needs_passphrase {
                let engine = engine.clone();
                match gio::spawn_blocking(move || engine.sync_remote_state()).await {
                    Ok(Ok(remote)) => p.passphrase_dialog(remote),
                    Ok(Err(e)) => toast(&p.dialog, &errors::describe(&e)),
                    Err(_) => {}
                }
                return;
            }
            p.sync_now.set_sensitive(false);
            let result = gio::spawn_blocking(move || engine.sync_now()).await;
            if let Ok(Err(e)) = result {
                toast(&p.dialog, &errors::describe(&e));
            }
            p.refresh_sync();
        });
    }

    fn passphrase_dialog(self: &Rc<Self>, remote: RemoteState) {
        let creating = remote == RemoteState::Empty;
        let entry = gtk::PasswordEntry::builder()
            .show_peek_icon(true)
            .activates_default(true)
            .placeholder_text(tr("Sync passphrase"))
            .build();
        let alert = adw::AlertDialog::builder()
            .heading(if creating { tr("Create a Sync Passphrase") } else { tr("Enter Your Sync Passphrase") })
            .body(if creating {
                tr("It encrypts your history before upload. You will enter it once on each device. Use at least 8 characters and keep it safe: it cannot be recovered.")
            } else {
                tr("This server already has Copiera data. Enter the passphrase you chose on your other device.")
            })
            .extra_child(&entry)
            .default_response("ok")
            .close_response("cancel")
            .build();
        alert.add_responses(&[("cancel", tr("Cancel")), ("ok", if creating { tr("Create") } else { tr("Connect") })]);
        alert.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        alert.set_response_enabled("ok", false);
        let a = alert.clone();
        entry.connect_changed(move |e| a.set_response_enabled("ok", e.text().chars().count() >= 8));
        let p = self.clone();
        alert.connect_response(Some("ok"), move |_, _| {
            let engine = p.state.engine.clone();
            let pass = entry.text().to_string();
            let p = p.clone();
            glib::spawn_future_local(async move {
                match gio::spawn_blocking(move || engine.sync_set_passphrase(pass)).await {
                    Ok(Ok(())) => p.start_sync(),
                    Ok(Err(e)) => toast(&p.dialog, &errors::describe(&e)),
                    Err(_) => {}
                }
            });
        });
        alert.present(Some(&self.dialog));
    }

    // ----- Snippets ----------------------------------------------------------------

    fn snippets_page(self: &Rc<Self>) -> adw::PreferencesPage {
        let page = adw::PreferencesPage::builder().title(tr("Snippets")).icon_name("insert-text-symbolic").build();
        let add = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(tr("New Snippet"))
            .css_classes(["flat"])
            .build();
        let p = self.clone();
        add.connect_clicked(move |_| p.snippet_editor(None));
        self.snippets_group.set_header_suffix(Some(&add));
        page.add(&self.snippets_group);
        self.refresh_snippets();
        page
    }

    fn refresh_snippets(self: &Rc<Self>) {
        for w in self.snippet_rows.borrow_mut().drain(..) {
            self.snippets_group.remove(&w);
        }
        let snippets = self.state.engine.snippets(None).unwrap_or_default();
        let mut rows: Vec<gtk::Widget> = Vec::new();
        if snippets.is_empty() {
            rows.push(
                adw::ActionRow::builder()
                    .title(tr("No snippets yet"))
                    .subtitle(tr("Create one here, or right-click a history item → Save as Snippet"))
                    .build()
                    .upcast(),
            );
        }
        for s in snippets {
            let preview: String = s.body.lines().next().unwrap_or("").chars().take(80).collect();
            let subtitle = match &s.keyword {
                Some(k) => format!("{k} · {preview}"),
                None => preview,
            };
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&s.title))
                .subtitle(glib::markup_escape_text(&subtitle))
                .activatable(true)
                .build();
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let p = self.clone();
            row.connect_activated(move |_| p.snippet_editor(Some(s.clone())));
            rows.push(row.upcast());
        }
        for r in &rows {
            self.snippets_group.add(r);
        }
        *self.snippet_rows.borrow_mut() = rows;
    }

    fn snippet_editor(self: &Rc<Self>, existing: Option<Snippet>) {
        let title = adw::EntryRow::builder()
            .title(tr("Title"))
            .text(existing.as_ref().map(|s| s.title.as_str()).unwrap_or(""))
            .build();
        let keyword = adw::EntryRow::builder()
            .title(tr("Keyword (optional)"))
            .text(existing.as_ref().and_then(|s| s.keyword.as_deref()).unwrap_or(""))
            .build();
        let folder = adw::EntryRow::builder()
            .title(tr("Folder (optional)"))
            .text(existing.as_ref().and_then(|s| s.folder.as_deref()).unwrap_or(""))
            .build();
        let fields =
            gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        fields.append(&title);
        fields.append(&keyword);
        fields.append(&folder);
        let body = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(10)
            .bottom_margin(10)
            .left_margin(10)
            .right_margin(10)
            .monospace(true)
            .build();
        body.buffer().set_text(existing.as_ref().map(|s| s.body.as_str()).unwrap_or(""));
        let body_scroller =
            gtk::ScrolledWindow::builder().child(&body).min_content_height(180).css_classes(["card"]).build();

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        content.append(&fields);
        content.append(&body_scroller);

        let save = gtk::Button::builder().label(tr("Save")).css_classes(["suggested-action"]).build();
        let header = adw::HeaderBar::new();
        header.pack_end(&save);
        let editor = adw::Dialog::builder()
            .title(if existing.is_some() { tr("Edit Snippet") } else { tr("New Snippet") })
            .content_width(480)
            .build();
        if existing.is_some() {
            let delete = gtk::Button::builder().label(tr("Delete")).css_classes(["destructive-action"]).build();
            header.pack_start(&delete);
            let (p, ed, id) = (self.clone(), editor.clone(), existing.as_ref().map(|s| s.id.clone()));
            delete.connect_clicked(move |_| {
                if let Some(id) = id.clone() {
                    let _ = p.state.engine.delete_snippet(id);
                }
                ed.close();
                p.refresh_snippets();
            });
        }
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&content));
        editor.set_child(Some(&toolbar));

        let (p, ed) = (self.clone(), editor.clone());
        save.connect_clicked(move |_| {
            let buf = body.buffer();
            let opt = |s: glib::GString| Some(s.trim().to_owned()).filter(|s| !s.is_empty());
            let draft = SnippetDraft {
                id: existing.as_ref().map(|s| s.id.clone()),
                title: title.text().trim().to_owned(),
                body: buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string(),
                keyword: opt(keyword.text()),
                folder: opt(folder.text()),
            };
            match p.state.engine.save_snippet(draft) {
                Ok(_) => {
                    ed.close();
                    p.refresh_snippets();
                }
                Err(e) => toast(&p.dialog, &errors::describe(&e)),
            }
        });
        editor.present(Some(&self.dialog));
    }
}

/// GTK accelerator string (`<Control><Shift>v`) for a `ShortcutLabel`.
fn gtk_accel(s: &copiera_api::Shortcut) -> String {
    let mut out = String::new();
    if s.primary || s.control {
        out.push_str("<Control>");
    }
    if s.meta {
        out.push_str("<Super>");
    }
    if s.alt {
        out.push_str("<Alt>");
    }
    if s.shift {
        out.push_str("<Shift>");
    }
    out.push_str(&hotkey::keysym_name(&s.key));
    out
}

/// "Press the new shortcut" dialog (X11 grab backend).
fn record_shortcut(state: &Rc<State>, parent: &adw::PreferencesDialog, label: &gtk::ShortcutLabel) {
    let alert = adw::AlertDialog::new(
        Some(tr("Press the New Shortcut")),
        Some(tr("Use at least one of Ctrl, Alt or Super. Press Esc to cancel.")),
    );
    alert.add_response("cancel", tr("Cancel"));
    let keys = gtk::EventControllerKey::new();
    let (st, a, l, parent2) = (state.clone(), alert.clone(), label.clone(), parent.clone());
    keys.connect_key_pressed(move |_, key, _, mods| {
        if key == gtk::gdk::Key::Escape {
            a.close();
            return glib::Propagation::Stop;
        }
        let Some(shortcut) = hotkey::from_key_event(key, mods & gtk::accelerator_get_default_mod_mask()) else {
            return glib::Propagation::Proceed; // a lone modifier: keep waiting
        };
        let previous = st.engine.settings().shortcut;
        match hotkey::apply(&shortcut) {
            Ok(()) => {
                l.set_accelerator(&gtk_accel(&shortcut));
                edit(&st, |s| s.shortcut = shortcut);
            }
            Err(msg) => {
                let _ = hotkey::apply(&previous);
                toast(&parent2, &msg);
            }
        }
        a.close();
        glib::Propagation::Stop
    });
    alert.add_controller(keys);
    alert.present(Some(parent));
}

/// Starts Copiera at login. Inside Flatpak this must go through the Background portal; for host
/// installs an XDG autostart entry is written directly (portals cannot always identify host apps).
async fn request_autostart(enable: bool) -> Result<(), Box<dyn std::error::Error>> {
    if !std::path::Path::new("/.flatpak-info").exists() {
        let path = glib::user_config_dir().join("autostart").join(format!("{}.desktop", crate::APP_ID));
        if enable {
            std::fs::create_dir_all(path.parent().ok_or("no config dir")?)?;
            std::fs::write(
                &path,
                "[Desktop Entry]\nType=Application\nName=Copiera\nExec=copiera --background\nIcon=io.github.vovnit.Copiera\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
            )?;
        } else if path.exists() {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    use ashpd::desktop::background::Background;
    Background::request()
        .reason(tr("Save clipboard history from the moment you log in"))
        .auto_start(enable)
        .command(["copiera", "--background"])
        .dbus_activatable(false)
        .send()
        .await?
        .response()?;
    Ok(())
}
