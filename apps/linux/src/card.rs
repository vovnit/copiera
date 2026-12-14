//! Card widgets for the panel. Pure functions from view models to widgets, so the list
//! factory can rebuild a recycled row cheaply.

use std::time::{SystemTime, UNIX_EPOCH};

use copiera_api::{Category, ClipCard, SensitiveKind, Snippet};
use gtk::prelude::*;
use gtk::{gdk, pango};

use crate::i18n::{tr, trc, trn};

pub fn category_icon(c: Category) -> &'static str {
    match c {
        Category::Text => "text-x-generic-symbolic",
        Category::Link => "web-browser-symbolic",
        Category::Code => "utilities-terminal-symbolic",
        Category::Color => "color-select-symbolic",
        Category::Email => "mail-unread-symbolic",
        Category::Phone => "call-start-symbolic",
        Category::Image => "image-x-generic-symbolic",
        Category::File => "folder-documents-symbolic",
    }
}

pub fn category_label(c: Category) -> &'static str {
    match c {
        Category::Text => tr("Text"),
        Category::Link => tr("Link"),
        Category::Code => tr("Code"),
        Category::Color => tr("Color"),
        Category::Email => tr("Email"),
        Category::Phone => tr("Phone number"),
        Category::Image => tr("Image"),
        Category::File => tr("File"),
    }
}

pub fn sensitive_label(k: SensitiveKind) -> &'static str {
    match k {
        SensitiveKind::Concealed => tr("Password"),
        SensitiveKind::Password => tr("Possible password"),
        SensitiveKind::PaymentCard => tr("Payment card"),
        SensitiveKind::Iban => tr("Bank account"),
        SensitiveKind::PrivateKey => tr("Private key"),
        SensitiveKind::ApiToken => tr("API token"),
        SensitiveKind::Jwt => tr("Access token"),
        SensitiveKind::Credentials => tr("Credentials"),
        // TRANSLATORS: the kind of a sensitive item, shown on its card, singular.
        SensitiveKind::UserMarked => trc("item kind", "Sensitive"),
    }
}

pub fn relative_time(ms: i64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(ms);
    let secs = ((now - ms) / 1000).max(0);
    let (template, n) = match secs {
        0..=59 => return tr("now").into(),
        // TRANSLATORS: short relative times on cards: minutes, hours, days and weeks ago.
        60..=3599 => (tr("{n} min"), secs / 60),
        3600..=86_399 => (tr("{n} h"), secs / 3600),
        86_400..=604_799 => (tr("{n} d"), secs / 86_400),
        _ => (tr("{n} wk"), secs / 604_800),
    };
    template.replace("{n}", &n.to_string())
}

fn dim(text: &str) -> gtk::Label {
    let l = gtk::Label::builder()
        .label(text)
        .css_classes(["dim-label", "card-meta"])
        .ellipsize(pango::EllipsizeMode::End)
        .build();
    l.set_xalign(0.0);
    l
}

fn body_label(text: &str, lines: i32) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .lines(lines)
        .ellipsize(pango::EllipsizeMode::End)
        .xalign(0.0)
        .yalign(0.0)
        .vexpand(true)
        .max_width_chars(28)
        .css_classes(["card-body"])
        .build()
}

/// Builds the card for one history item. `index` (0-based) shows the Ctrl+1…9 badge.
pub fn clip_card(card: &ClipCard, index: Option<u32>) -> gtk::Widget {
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .css_classes(["card", "clip-card"])
        .build();
    root.set_size_request(220, 190);

    // Header: icon · source app · time · pin
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let icon_name =
        if card.locked || card.sensitive.is_some() { "channel-secure-symbolic" } else { category_icon(card.category) };
    header.append(&gtk::Image::from_icon_name(icon_name));
    let source = card
        .title
        .clone()
        .or_else(|| card.source_app_name.clone())
        .unwrap_or_else(|| category_label(card.category).to_owned());
    let source = dim(&source);
    source.set_hexpand(true);
    header.append(&source);
    if card.pinned {
        header.append(&gtk::Image::from_icon_name("view-pin-symbolic"));
    }
    header.append(&dim(&relative_time(card.last_used_at)));
    root.append(&header);

    // Body
    if let Some(kind) = card.sensitive {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
        b.set_vexpand(true);
        b.set_valign(gtk::Align::Center);
        let masked = gtk::Label::builder().label(&card.preview).css_classes(["masked"]).xalign(0.0).build();
        b.append(&masked);
        b.append(&dim(&format!("{} · {}", sensitive_label(kind), card.sensitive_hint.clone().unwrap_or_default())));
        if card.locked {
            b.append(&dim(tr("Locked — passcode required")));
        }
        root.append(&b);
    } else {
        match card.category {
            Category::Image => {
                let path = card.thumbnail_path.as_deref().or(card.image_path.as_deref());
                let picture = path.map(gtk::Picture::for_filename).unwrap_or_default();
                picture.set_content_fit(gtk::ContentFit::Cover);
                picture.set_vexpand(true);
                picture.set_size_request(196, 120);
                picture.set_overflow(gtk::Overflow::Hidden);
                picture.add_css_class("card");
                root.append(&picture);
            }
            Category::Color => {
                let swatch = gtk::DrawingArea::builder().content_height(96).vexpand(true).build();
                let rgba = card.color_hex.as_deref().and_then(|h| gdk::RGBA::parse(h).ok()).unwrap_or(gdk::RGBA::BLACK);
                swatch.set_draw_func(move |_, cr, w, h| {
                    let r = 10.0;
                    let (w, h) = (f64::from(w), f64::from(h));
                    cr.new_sub_path();
                    cr.arc(w - r, r, r, -90f64.to_radians(), 0.0);
                    cr.arc(w - r, h - r, r, 0.0, 90f64.to_radians());
                    cr.arc(r, h - r, r, 90f64.to_radians(), 180f64.to_radians());
                    cr.arc(r, r, r, 180f64.to_radians(), 270f64.to_radians());
                    cr.close_path();
                    cr.set_source_rgba(rgba.red().into(), rgba.green().into(), rgba.blue().into(), rgba.alpha().into());
                    let _ = cr.fill();
                });
                root.append(&swatch);
                root.append(&body_label(card.color_hex.as_deref().unwrap_or(&card.preview), 1));
            }
            Category::Link => {
                if let Some(host) = &card.link_host {
                    let l = body_label(host, 1);
                    l.add_css_class("card-host");
                    l.set_vexpand(false);
                    root.append(&l);
                }
                root.append(&body_label(&card.preview, 5));
            }
            Category::File => {
                let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
                b.set_vexpand(true);
                for name in card.file_names.iter().take(5) {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                    row.append(&gtk::Image::from_icon_name("text-x-generic-symbolic"));
                    let l = body_label(name, 1);
                    l.set_vexpand(false);
                    row.append(&l);
                    b.append(&row);
                }
                if card.file_names.len() > 5 {
                    b.append(&dim(&trn("+{n} more", "+{n} more", (card.file_names.len() - 5) as u64)));
                }
                root.append(&b);
            }
            Category::Code => {
                let l = body_label(&card.preview, 8);
                l.add_css_class("monospace");
                l.set_wrap_mode(pango::WrapMode::Char);
                root.append(&l);
            }
            _ => root.append(&body_label(&card.preview, 7)),
        }
    }

    // Footer: size info · quick-paste badge
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let info = match card.category {
        Category::Image => format!("{} × {}", card.image_width, card.image_height),
        Category::File => trn("{n} file", "{n} files", card.file_names.len() as u64),
        _ if card.text_length > 0 => trn("{n} character", "{n} characters", card.text_length.into()),
        _ => String::new(),
    };
    let info = dim(&info);
    info.set_hexpand(true);
    footer.append(&info);
    if let Some(i) = index.filter(|i| *i < 9) {
        footer.append(
            &gtk::Label::builder()
                .label(format!("Ctrl {}", i + 1))
                .css_classes(["shortcut-badge", "dim-label"])
                .build(),
        );
    }
    root.append(&footer);

    root.update_property(&[gtk::accessible::Property::Label(&accessible_label(card))]);
    root.upcast()
}

/// Screen-reader description: what it is, where it came from, never the secret itself.
pub fn accessible_label(card: &ClipCard) -> String {
    let what = match card.sensitive {
        Some(k) => tr("{kind}, hidden").replace("{kind}", sensitive_label(k)),
        None => match card.category {
            Category::Image => tr("Image, {width} by {height} pixels")
                .replace("{width}", &card.image_width.to_string())
                .replace("{height}", &card.image_height.to_string()),
            Category::File => trn("{n} file", "{n} files", card.file_names.len() as u64),
            c => tr("{category}: {preview}")
                .replace("{category}", category_label(c))
                .replace("{preview}", &card.preview.chars().take(120).collect::<String>()),
        },
    };
    let from = card.source_app_name.as_deref().map(|a| tr(", from {app}").replace("{app}", a)).unwrap_or_default();
    let pinned = if card.pinned { tr(", pinned") } else { "" };
    format!("{what}{from}{pinned}, {}", relative_time(card.last_used_at))
}

pub fn snippet_card(s: &Snippet) -> gtk::Widget {
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .css_classes(["card", "clip-card"])
        .build();
    root.set_size_request(220, 190);
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    header.append(&gtk::Image::from_icon_name("insert-text-symbolic"));
    let title = gtk::Label::builder()
        .label(&s.title)
        .ellipsize(pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["heading"])
        .build();
    header.append(&title);
    root.append(&header);
    root.append(&body_label(&s.body, 7));
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let folder = dim(s.folder.as_deref().unwrap_or(""));
    folder.set_hexpand(true);
    footer.append(&folder);
    if let Some(k) = &s.keyword {
        footer.append(&gtk::Label::builder().label(k).css_classes(["shortcut-badge", "monospace"]).build());
    }
    root.append(&footer);
    root.upcast()
}
