//! Writing items back to the system clipboard and pasting them into the previous app.

use std::time::Duration;

use copiera_api::ClipContent;
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::x11;

/// Puts `content` on the clipboard. Sensitive items carry KDE's password-manager hint so
/// other clipboard managers (and our own monitor) skip them.
pub fn write(content: &ClipContent, plain_text: bool, guard: &x11::SelfWriteGuard) {
    let Some(display) = gdk::Display::default() else { return };
    let clipboard = display.clipboard();
    guard.suppress_for(Duration::from_millis(800));

    let mut providers: Vec<gdk::ContentProvider> = Vec::new();
    if let Some(path) = content.image_path.as_deref().filter(|_| content.text.is_none())
        && let Ok(texture) = gdk::Texture::from_filename(path)
    {
        providers.push(gdk::ContentProvider::for_value(&texture.to_value()));
    }
    if !content.files.is_empty() {
        let list = content.files.join("\r\n") + "\r\n";
        providers.push(gdk::ContentProvider::for_bytes("text/uri-list", &glib::Bytes::from_owned(list.into_bytes())));
    }
    if let Some(html) = content.html.as_deref().filter(|_| !plain_text) {
        providers.push(gdk::ContentProvider::for_bytes("text/html", &glib::Bytes::from(html.as_bytes())));
    }
    if let Some(text) = &content.text {
        providers.push(gdk::ContentProvider::for_value(&text.to_value()));
    }
    if content.sensitive {
        providers
            .push(gdk::ContentProvider::for_bytes("x-kde-passwordManagerHint", &glib::Bytes::from_static(b"secret")));
    }
    match providers.len() {
        0 => {}
        1 => {
            let _ = clipboard.set_content(providers.first());
        }
        _ => {
            let _ = clipboard.set_content(Some(&gdk::ContentProvider::new_union(&providers)));
        }
    }
}

/// After the panel hides, give focus back to the previous window and send Ctrl+V.
/// Only possible on X11; Wayland compositors do not allow synthetic input without consent.
pub fn paste_into_previous_app(x11_session: bool) {
    if !x11_session {
        return;
    }
    glib::timeout_add_local_once(Duration::from_millis(120), || {
        if let Err(e) = x11::send_paste() {
            log::warn!("synthetic paste failed: {e}");
        }
    });
}
