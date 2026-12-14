//! The bottom panel: search, filter chips and a horizontal strip of cards.
//!
//! Keyboard first: type to search, ←/→ to move, Enter to paste, Shift+Enter to paste as plain
//! text, Ctrl+1…9 for quick paste, Ctrl+P to pin, Delete to remove, Esc to close.

use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::{Rc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use adw::prelude::*;
use copiera_api::{Category, ClipCard, CopieraError, HistoryQuery, PageCursor, Snippet};
use gtk::glib::translate::IntoGlib;
use gtk::{gdk, gio, glib};

use crate::i18n::{n_, tr};
use crate::{State, UiEvent, card, clipboard, errors};

const PAGE: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Pinned,
    Sensitive,
    Categories(&'static [Category]),
}

const FILTERS: &[(Filter, &str)] = &[
    (Filter::All, n_("All")),
    (Filter::Pinned, n_("Pinned")),
    (Filter::Categories(&[Category::Text, Category::Email, Category::Phone]), n_("Text")),
    (Filter::Categories(&[Category::Link]), n_("Links")),
    (Filter::Categories(&[Category::Code]), n_("Code")),
    (Filter::Categories(&[Category::Image]), n_("Images")),
    (Filter::Categories(&[Category::File]), n_("Files")),
    (Filter::Categories(&[Category::Color]), n_("Colors")),
    (Filter::Sensitive, n_("Sensitive")),
];

#[derive(Clone)]
pub struct Panel(Rc<Inner>);

pub struct Inner {
    state: Weak<State>,
    pub window: adw::ApplicationWindow,
    search: gtk::SearchEntry,
    toasts: adw::ToastOverlay,
    stack: gtk::Stack,
    clips: gio::ListStore,
    clip_sel: gtk::SingleSelection,
    clip_list: gtk::ListView,
    snippets: gio::ListStore,
    snippet_sel: gtk::SingleSelection,
    empty: adw::StatusPage,
    chips: Vec<gtk::ToggleButton>,
    filter: Cell<Filter>,
    next: RefCell<Option<PageCursor>>,
}

impl Deref for Panel {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

fn boxed<T: 'static>(obj: &glib::Object) -> std::cell::Ref<'_, T> {
    obj.downcast_ref::<glib::BoxedAnyObject>().expect("BoxedAnyObject").borrow::<T>()
}

impl Panel {
    pub fn new(state: Rc<State>) -> Self {
        let window = adw::ApplicationWindow::builder()
            .application(&state.app)
            .title("Copiera")
            .hide_on_close(true)
            .resizable(false)
            .build();
        window.add_css_class("copiera-panel");
        let width = gdk::Display::default()
            .and_then(|d| d.monitors().item(0))
            .and_downcast::<gdk::Monitor>()
            .map_or(1200, |m| (m.geometry().width() - 80).clamp(720, 1800));
        window.set_default_size(width, 340);
        configure_layer_shell(&window);

        // --- Header: search · filter chips · history/snippets · menu
        let search = gtk::SearchEntry::builder().placeholder_text(tr("Search clipboard history")).hexpand(true).build();
        search.set_size_request(260, -1);
        let chips_box = gtk::Box::builder().spacing(4).css_classes(["filter-chips"]).build();
        let mut chips: Vec<gtk::ToggleButton> = Vec::new();
        for (i, (_, label)) in FILTERS.iter().enumerate() {
            let b = gtk::ToggleButton::builder().label(tr(label)).css_classes(["flat"]).active(i == 0).build();
            if let Some(first) = chips.first() {
                b.set_group(Some(first));
            }
            chips_box.append(&b);
            chips.push(b);
        }
        let chips_scroller = gtk::ScrolledWindow::builder()
            .child(&chips_box)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::External)
            .propagate_natural_width(true)
            .build();

        let mode = gtk::Box::builder().css_classes(["linked"]).build();
        let history_btn = gtk::ToggleButton::builder()
            .icon_name("document-open-recent-symbolic")
            .tooltip_text(tr("History"))
            .active(true)
            .build();
        let snippet_btn = gtk::ToggleButton::builder()
            .icon_name("insert-text-symbolic")
            .tooltip_text(tr("Snippets"))
            .group(&history_btn)
            .build();
        mode.append(&history_btn);
        mode.append(&snippet_btn);

        let menu = gio::Menu::new();
        menu.append(Some(tr("Preferences")), Some("app.preferences"));
        menu.append(Some(tr("Pause Capture")), Some("app.pause"));
        menu.append(Some(tr("Lock Vault")), Some("panel.lock"));
        let danger = gio::Menu::new();
        danger.append(Some(tr("Clear History…")), Some("panel.clear"));
        danger.append(Some(tr("Quit")), Some("app.quit"));
        menu.append_section(None, &danger);
        let menu_btn = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .tooltip_text(tr("Menu"))
            .build();

        let header =
            gtk::Box::builder().spacing(10).margin_top(12).margin_bottom(8).margin_start(16).margin_end(16).build();
        header.append(&search);
        header.append(&chips_scroller);
        header.append(&mode);
        header.append(&menu_btn);

        // --- History strip
        let clips = gio::ListStore::new::<glib::BoxedAnyObject>();
        let clip_sel = gtk::SingleSelection::builder().model(&clips).autoselect(true).build();
        let clip_list = gtk::ListView::builder()
            .model(&clip_sel)
            .orientation(gtk::Orientation::Horizontal)
            .single_click_activate(true)
            .css_classes(["clip-list"])
            .build();
        let clip_scroller = gtk::ScrolledWindow::builder()
            .child(&clip_list)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hexpand(true)
            .vexpand(true)
            .build();
        let empty = adw::StatusPage::builder()
            .icon_name("edit-paste-symbolic")
            .title(tr("Nothing here yet"))
            .description(tr("Copy something and it will appear here."))
            .css_classes(["compact"])
            .build();
        let history_stack = gtk::Stack::new();
        history_stack.add_named(&clip_scroller, Some("list"));
        history_stack.add_named(&empty, Some("empty"));

        // --- Snippets strip
        let snippets = gio::ListStore::new::<glib::BoxedAnyObject>();
        let snippet_sel = gtk::SingleSelection::builder().model(&snippets).autoselect(true).build();
        let snippet_list = gtk::ListView::builder()
            .model(&snippet_sel)
            .orientation(gtk::Orientation::Horizontal)
            .single_click_activate(true)
            .css_classes(["clip-list"])
            .build();
        let snippet_factory = gtk::SignalListItemFactory::new();
        snippet_factory.connect_bind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
            let Some(obj) = item.item() else { return };
            item.set_child(Some(&card::snippet_card(&boxed::<Snippet>(&obj))));
        });
        snippet_list.set_factory(Some(&snippet_factory));
        let snippet_scroller =
            gtk::ScrolledWindow::builder().child(&snippet_list).vscrollbar_policy(gtk::PolicyType::Never).build();

        let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
        stack.add_named(&history_stack, Some("history"));
        stack.add_named(&snippet_scroller, Some("snippets"));

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&stack));
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&header);
        content.append(&toasts);
        window.set_content(Some(&content));

        let panel = Panel(Rc::new(Inner {
            state: Rc::downgrade(&state),
            window,
            search,
            toasts,
            stack,
            clips,
            clip_sel,
            clip_list,
            snippets,
            snippet_sel,
            empty,
            chips,
            filter: Cell::new(Filter::All),
            next: RefCell::new(None),
        }));

        // Card factory with index badges and context menus.
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_bind({
            let p = panel.downgrade();
            move |_, item| {
                let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
                let (Some(obj), Some(p)) = (item.item(), p.upgrade()) else { return };
                let pos = item.position();
                let widget = card::clip_card(&boxed::<ClipCard>(&obj), Some(pos));
                p.attach_context_menu(&widget, pos);
                item.set_child(Some(&widget));
            }
        });
        panel.clip_list.set_factory(Some(&factory));

        // Signals
        panel.search.connect_search_changed({
            let p = panel.downgrade();
            move |_| {
                if let Some(p) = p.upgrade() {
                    p.refresh();
                }
            }
        });
        for (i, chip) in panel.chips.iter().enumerate() {
            chip.connect_toggled({
                let p = panel.downgrade();
                move |b| {
                    if let (true, Some(p)) = (b.is_active(), p.upgrade()) {
                        p.filter.set(FILTERS[i].0);
                        p.refresh();
                    }
                }
            });
        }
        history_btn.connect_toggled({
            let p = panel.downgrade();
            move |b| {
                if let Some(p) = p.upgrade() {
                    p.stack.set_visible_child_name(if b.is_active() { "history" } else { "snippets" });
                    p.refresh();
                }
            }
        });
        panel.clip_list.connect_activate({
            let p = panel.downgrade();
            move |_, pos| {
                if let Some(p) = p.upgrade() {
                    p.paste_clip(pos, false);
                }
            }
        });
        snippet_list.connect_activate({
            let p = panel.downgrade();
            move |_, pos| {
                if let Some(p) = p.upgrade() {
                    p.paste_snippet(pos);
                }
            }
        });
        clip_scroller.connect_edge_reached({
            let p = panel.downgrade();
            move |_, edge| {
                if let (gtk::PositionType::Right, Some(p)) = (edge, p.upgrade()) {
                    p.load_more();
                }
            }
        });
        // Light dismiss: hide when another window takes focus.
        panel.window.connect_is_active_notify(|w| {
            if !w.is_active() && w.is_visible() && w.visible_dialog().is_none() {
                w.set_visible(false);
            }
        });
        panel.window.connect_map(place_on_x11);
        panel.install_keys();
        panel.install_actions();
        panel
    }

    fn downgrade(&self) -> WeakPanel {
        WeakPanel(Rc::downgrade(&self.0))
    }

    fn state(&self) -> Rc<State> {
        self.state.upgrade().expect("app state outlives the panel")
    }

    pub fn show(&self) {
        self.search.set_text("");
        self.refresh();
        self.window.present();
        self.search.grab_focus();
    }

    pub fn handle(&self, event: UiEvent) {
        match event {
            UiEvent::HistoryChanged | UiEvent::VaultChanged if self.window.is_visible() => self.refresh(),
            _ => {}
        }
    }

    fn query(&self, after: Option<PageCursor>) -> HistoryQuery {
        let search = Some(self.search.text().to_string()).filter(|s| !s.trim().is_empty());
        let mut q = HistoryQuery { search, limit: PAGE, after, ..Default::default() };
        match self.filter.get() {
            Filter::All => {}
            Filter::Pinned => q.pinned_only = true,
            Filter::Sensitive => q.sensitive_only = true,
            Filter::Categories(c) => q.categories = c.to_vec(),
        }
        q
    }

    pub fn refresh(&self) {
        let engine = self.state().engine.clone();
        if self.stack.visible_child_name().as_deref() == Some("snippets") {
            let search = Some(self.search.text().to_string()).filter(|s| !s.trim().is_empty());
            let items: Vec<glib::BoxedAnyObject> =
                engine.snippets(search).unwrap_or_default().into_iter().map(glib::BoxedAnyObject::new).collect();
            self.snippets.splice(0, self.snippets.n_items(), &items);
            return;
        }
        match engine.history(self.query(None)) {
            Ok(page) => {
                let items: Vec<glib::BoxedAnyObject> = page.cards.into_iter().map(glib::BoxedAnyObject::new).collect();
                let has_items = !items.is_empty();
                self.clips.splice(0, self.clips.n_items(), &items);
                *self.next.borrow_mut() = page.next;
                if has_items {
                    self.clip_sel.set_selected(0);
                    self.clip_list.scroll_to(0, gtk::ListScrollFlags::NONE, None);
                }
                let searching = !self.search.text().is_empty() || self.filter.get() != Filter::All;
                self.empty.set_title(if searching { tr("No matches") } else { tr("Nothing here yet") });
                self.empty.set_description(Some(if searching {
                    tr("Try another search or filter.")
                } else {
                    tr("Copy something and it will appear here.")
                }));
                if let Some(stack) = self.empty.parent().and_downcast::<gtk::Stack>() {
                    stack.set_visible_child_name(if has_items { "list" } else { "empty" });
                }
            }
            Err(e) => self.toast(&errors::describe(&e)),
        }
    }

    fn load_more(&self) {
        let Some(cursor) = self.next.borrow_mut().take() else { return };
        if let Ok(page) = self.state().engine.history(self.query(Some(cursor))) {
            for c in page.cards {
                self.clips.append(&glib::BoxedAnyObject::new(c));
            }
            *self.next.borrow_mut() = page.next;
        }
    }

    fn selected_card(&self) -> Option<ClipCard> {
        self.clip_sel.selected_item().map(|o| boxed::<ClipCard>(&o).clone())
    }

    fn card_at(&self, pos: u32) -> Option<ClipCard> {
        self.clips.item(pos).map(|o| boxed::<ClipCard>(&o).clone())
    }

    fn toast(&self, msg: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(msg).timeout(2).build());
    }

    // ----- Paste ------------------------------------------------------------

    fn paste_clip(&self, pos: u32, plain: bool) {
        let Some(card) = self.card_at(pos) else { return };
        let state = self.state();
        match state.engine.content(card.id.clone()) {
            Ok(content) => {
                let plain = plain ^ state.engine.settings().paste_plain_text;
                clipboard::write(&content, plain, &state.guard);
                let _ = state.engine.mark_used(card.id);
                self.finish_paste();
            }
            Err(CopieraError::VaultLocked) => {
                let p = self.clone();
                self.unlock(move || p.paste_clip(pos, plain));
            }
            Err(e) => self.toast(&errors::describe(&e)),
        }
    }

    fn paste_snippet(&self, pos: u32) {
        let Some(snippet) = self.snippets.item(pos).map(|o| boxed::<Snippet>(&o).clone()) else { return };
        let state = self.state();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let offset_min = glib::DateTime::now_local().map(|d| (d.utc_offset().as_seconds() / 60) as i32).unwrap_or(0);
        let current = state
            .engine
            .history(HistoryQuery { limit: 1, ..Default::default() })
            .ok()
            .and_then(|p| p.cards.into_iter().next())
            .filter(|c| c.sensitive.is_none())
            .map(|c| c.preview);
        match state.engine.expand_snippet(snippet.id, current, now, offset_min) {
            Ok(exp) => {
                let content = copiera_api::ClipContent {
                    text: Some(exp.text),
                    html: None,
                    image_path: None,
                    files: vec![],
                    sensitive: false,
                };
                clipboard::write(&content, true, &state.guard);
                self.finish_paste();
            }
            Err(e) => self.toast(&errors::describe(&e)),
        }
    }

    fn finish_paste(&self) {
        let state = self.state();
        self.window.set_visible(false);
        // On Wayland the item is on the clipboard and the user presses Ctrl+V.
        if state.engine.settings().paste_directly {
            clipboard::paste_into_previous_app(state.x11_session);
        }
    }

    /// Asks for the vault passcode, then runs `then`.
    fn unlock(&self, then: impl FnOnce() + 'static) {
        let entry = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
        let dialog = adw::AlertDialog::builder()
            .heading(tr("Unlock Sensitive Items"))
            .body(tr("Enter your Copiera passcode to view or paste this item."))
            .extra_child(&entry)
            .default_response("unlock")
            .close_response("cancel")
            .build();
        dialog.add_responses(&[("cancel", tr("Cancel")), ("unlock", tr("Unlock"))]);
        dialog.set_response_appearance("unlock", adw::ResponseAppearance::Suggested);
        let p = self.clone();
        let then = RefCell::new(Some(then));
        dialog.connect_response(None, move |_, response| {
            if response != "unlock" {
                return;
            }
            let passcode = entry.text().to_string();
            let engine = p.state().engine.clone();
            let p = p.clone();
            let then = then.borrow_mut().take();
            glib::spawn_future_local(async move {
                // Argon2 takes ~0.5 s: keep it off the UI thread.
                let result = gio::spawn_blocking(move || engine.vault_unlock(passcode)).await;
                match result {
                    Ok(Ok(())) => {
                        if let Some(then) = then {
                            then();
                        }
                    }
                    Ok(Err(e)) => p.toast(&errors::describe(&e)),
                    Err(_) => p.toast(tr("Unlock failed")),
                }
            });
        });
        dialog.present(Some(&self.window));
    }

    // ----- Keyboard -----------------------------------------------------------

    fn install_keys(&self) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let p = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(p) = p.upgrade() else { return glib::Propagation::Proceed };
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
            let history = p.stack.visible_child_name().as_deref() == Some("history");
            let sel = if history { &p.clip_sel } else { &p.snippet_sel };
            let n = sel.n_items();
            match key {
                gdk::Key::Escape => {
                    if p.search.text().is_empty() {
                        p.window.set_visible(false);
                    } else {
                        p.search.set_text("");
                    }
                }
                gdk::Key::Return | gdk::Key::KP_Enter if n > 0 => {
                    if history {
                        p.paste_clip(sel.selected(), shift);
                    } else {
                        p.paste_snippet(sel.selected());
                    }
                }
                gdk::Key::Left | gdk::Key::Right if n > 0 => {
                    let cur = sel.selected().min(n - 1);
                    let next = if key == gdk::Key::Left { cur.saturating_sub(1) } else { (cur + 1).min(n - 1) };
                    sel.set_selected(next);
                    if history {
                        p.clip_list.scroll_to(next, gtk::ListScrollFlags::NONE, None);
                    }
                }
                k if ctrl && history && (gdk::Key::_1..=gdk::Key::_9).contains(&k) => {
                    let idx = k.into_glib() - gdk::Key::_1.into_glib();
                    if idx < n {
                        p.paste_clip(idx, shift);
                    }
                }
                gdk::Key::p if ctrl && history => {
                    if let Some(c) = p.selected_card() {
                        let _ = p.state().engine.set_pinned(c.id, !c.pinned);
                    }
                }
                gdk::Key::Delete if history && (ctrl || p.search.text().is_empty()) => {
                    if let Some(c) = p.selected_card() {
                        let _ = p.state().engine.delete(c.id);
                    }
                }
                gdk::Key::f if ctrl => {
                    p.search.grab_focus();
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
    }

    // ----- Actions & context menu ----------------------------------------------

    fn install_actions(&self) {
        let group = gio::SimpleActionGroup::new();
        type CardAction = Box<dyn Fn(&Panel, ClipCard)>;
        let add = |name: &str, f: CardAction| {
            let a = gio::SimpleAction::new(name, None);
            let p = self.downgrade();
            a.connect_activate(move |_, _| {
                if let Some(p) = p.upgrade()
                    && let Some(c) = p.selected_card()
                {
                    f(&p, c);
                }
            });
            group.add_action(&a);
        };
        add("paste", Box::new(|p, _| p.paste_clip(p.clip_sel.selected(), false)));
        add("paste-plain", Box::new(|p, _| p.paste_clip(p.clip_sel.selected(), true)));
        add("pin", Box::new(|p, c| report(p, p.state().engine.set_pinned(c.id, !c.pinned))));
        add(
            "sensitive",
            Box::new(|p, c| report(p, p.state().engine.set_sensitive(c.id, c.sensitive.is_none()).map(|_| ()))),
        );
        add(
            "snippet",
            Box::new(|p, c| match p.state().engine.snippet_from_clip(c.id) {
                Ok(s) => p.toast(&tr("Saved snippet “{title}”").replace("{title}", &s.title)),
                Err(CopieraError::VaultLocked) => p.toast(tr("Unlock the vault first")),
                Err(e) => p.toast(&errors::describe(&e)),
            }),
        );
        add("delete", Box::new(|p, c| report(p, p.state().engine.delete(c.id))));

        let lock = gio::SimpleAction::new("lock", None);
        let p = self.downgrade();
        lock.connect_activate(move |_, _| {
            if let Some(p) = p.upgrade() {
                p.state().engine.vault_lock();
                p.toast(tr("Vault locked"));
            }
        });
        group.add_action(&lock);

        let clear = gio::SimpleAction::new("clear", None);
        let p = self.downgrade();
        clear.connect_activate(move |_, _| {
            let Some(p) = p.upgrade() else { return };
            let dialog = adw::AlertDialog::builder()
                .heading(tr("Clear History?"))
                .body(tr("All items except pinned ones will be deleted on every synced device."))
                .close_response("cancel")
                .build();
            dialog.add_responses(&[("cancel", tr("Cancel")), ("clear", tr("Clear"))]);
            dialog.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
            let p2 = p.clone();
            dialog.connect_response(Some("clear"), move |_, _| {
                report(&p2, p2.state().engine.clear_history(false).map(|_| ()))
            });
            dialog.present(Some(&p.window));
        });
        group.add_action(&clear);
        self.window.insert_action_group("panel", Some(&group));
    }

    fn attach_context_menu(&self, widget: &gtk::Widget, pos: u32) {
        let gesture = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let p = self.downgrade();
        let w = widget.downgrade();
        gesture.connect_pressed(move |g, _, x, y| {
            let (Some(p), Some(w)) = (p.upgrade(), w.upgrade()) else { return };
            g.set_state(gtk::EventSequenceState::Claimed);
            p.clip_sel.set_selected(pos);
            let Some(card) = p.selected_card() else { return };
            let menu = gio::Menu::new();
            menu.append(Some(tr("Paste")), Some("panel.paste"));
            menu.append(Some(tr("Paste as Plain Text")), Some("panel.paste-plain"));
            let edit = gio::Menu::new();
            edit.append(Some(if card.pinned { tr("Unpin") } else { tr("Pin") }), Some("panel.pin"));
            edit.append(
                Some(if card.sensitive.is_some() { tr("Mark as Not Sensitive") } else { tr("Mark as Sensitive") }),
                Some("panel.sensitive"),
            );
            edit.append(Some(tr("Save as Snippet")), Some("panel.snippet"));
            menu.append_section(None, &edit);
            let danger = gio::Menu::new();
            danger.append(Some(tr("Delete")), Some("panel.delete"));
            menu.append_section(None, &danger);
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            popover.set_parent(&w);
            popover.set_has_arrow(false);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            popover.connect_closed(|pop| {
                let pop = pop.clone();
                glib::idle_add_local_once(move || pop.unparent());
            });
            popover.popup();
        });
        widget.add_controller(gesture);
    }
}

fn report(p: &Panel, r: Result<(), CopieraError>) {
    if let Err(e) = r {
        p.toast(&errors::describe(&e));
    }
}

#[derive(Clone)]
struct WeakPanel(Weak<Inner>);

impl WeakPanel {
    fn upgrade(&self) -> Option<Panel> {
        self.0.upgrade().map(Panel)
    }
}

/// X11: bottom-centre placement (Wayland compositors place the window themselves; with the
/// `layer-shell` feature it is anchored to the bottom edge instead).
fn place_on_x11(window: &adw::ApplicationWindow) {
    let Some(surface) = window.surface().and_downcast::<gdk_x11::X11Surface>() else { return };
    let scale = surface.scale_factor();
    let monitors: Vec<(i32, i32, i32, i32)> = WidgetExt::display(window)
        .monitors()
        .iter::<gdk::Monitor>()
        .flatten()
        .map(|m| {
            let g = m.geometry();
            (g.x() * scale, g.y() * scale, g.width() * scale, g.height() * scale)
        })
        .collect();
    let (w, h) = window.default_size();
    let xid = surface.xid() as u32;
    if let Err(e) = crate::x11::place_panel(xid, (w * scale) as u32, (h * scale) as u32, &monitors) {
        log::debug!("cannot place the panel: {e}");
    }
}

#[cfg(feature = "layer-shell")]
fn configure_layer_shell(window: &adw::ApplicationWindow) {
    use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
    if !gtk4_layer_shell::is_supported() {
        return;
    }
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    for edge in [Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }
    window.set_margin(Edge::Bottom, 8);
    window.set_margin(Edge::Left, 8);
    window.set_margin(Edge::Right, 8);
    window.set_namespace(Some("copiera"));
}

#[cfg(not(feature = "layer-shell"))]
fn configure_layer_shell(_window: &adw::ApplicationWindow) {}
