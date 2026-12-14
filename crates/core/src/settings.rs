//! User settings. Stored as JSON so new fields can be added without migrations
//! (`#[serde(default)]` everywhere). Settings are per-device and never synced: retention,
//! shortcuts and sync credentials legitimately differ between a phone and a laptop.

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, Millis};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Global pause switch ("Pause capture" in the menu bar / tray).
    pub capture_enabled: bool,
    pub retention: Retention,
    /// Max unpinned items kept, regardless of age. 0 = unlimited.
    pub max_items: u32,
    /// Skip content that the source app marked as secret (password managers).
    pub ignore_concealed: bool,
    /// Skip content marked transient/auto-generated (nspasteboard.org).
    pub ignore_transient: bool,
    pub detect_sensitive: bool,
    /// Minutes a sensitive item is kept in plaintext while no vault passcode exists.
    pub unprotected_sensitive_ttl_minutes: u32,
    /// Lock the vault after this many minutes of inactivity. 0 = only on explicit lock.
    pub auto_lock_minutes: u32,
    /// App ids (bundle id, package, exe name) whose copies are never saved.
    pub excluded_apps: Vec<String>,
    pub max_image_mb: u32,
    pub shortcut: Shortcut,
    /// Desktop: selecting a card pastes into the previous app (otherwise only copies).
    pub paste_directly: bool,
    /// Desktop: paste as plain text by default (Shift inverts it).
    pub paste_plain_text: bool,
    /// Desktop: start at login. Applied by the platform shell.
    pub launch_at_login: bool,
    pub sync: SyncSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            capture_enabled: true,
            retention: Retention::Month,
            max_items: 5_000,
            ignore_concealed: true,
            ignore_transient: true,
            detect_sensitive: true,
            unprotected_sensitive_ttl_minutes: 60,
            auto_lock_minutes: 5,
            excluded_apps: DEFAULT_EXCLUDED_APPS.iter().map(|s| (*s).to_owned()).collect(),
            max_image_mb: 20,
            shortcut: Shortcut::default(),
            paste_directly: true,
            paste_plain_text: false,
            launch_at_login: false,
            sync: SyncSettings::default(),
        }
    }
}

/// Password managers and system credential UIs. Most also flag their pasteboard content as
/// concealed; this list is the belt to that pair of braces.
pub const DEFAULT_EXCLUDED_APPS: &[&str] = &[
    "com.apple.keychainaccess",
    "com.apple.Passwords",
    "com.1password.1password",
    "com.agilebits.onepassword7",
    "com.bitwarden.desktop",
    "com.x8bit.bitwarden",
    "org.keepassxc.keepassxc",
    "org.keepassxc.KeePassXC",
    "com.dashlane.dashlane",
    "keepassxc.exe",
    "keepass.exe",
    "1password.exe",
    "bitwarden.exe",
    // Linux process names
    "keepassxc",
    "1password",
    "bitwarden",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    Day,
    Week,
    Month,
    ThreeMonths,
    Year,
    Forever,
}

impl Retention {
    pub fn duration(self) -> Option<Millis> {
        match self {
            Retention::Day => Some(DAY),
            Retention::Week => Some(7 * DAY),
            Retention::Month => Some(30 * DAY),
            Retention::ThreeMonths => Some(90 * DAY),
            Retention::Year => Some(365 * DAY),
            Retention::Forever => None,
        }
    }
}

/// A platform-neutral keyboard shortcut.
///
/// `primary` is ⌘ on Apple platforms and Ctrl elsewhere, so one default
/// (`Primary+Shift+V`) means ⌘⇧V on macOS and Ctrl+Shift+V on Windows/Linux.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcut {
    /// Key name: a letter/digit (`V`), `Space`, `F1`…`F24`, `Insert`, etc.
    pub key: String,
    pub primary: bool,
    pub shift: bool,
    /// ⌥ Option / Alt.
    pub alt: bool,
    /// Physical ⌃ Control on macOS (on other platforms `primary` already means Ctrl).
    pub control: bool,
    /// ⊞ Win / Super key (Windows, Linux).
    pub meta: bool,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self { key: "V".into(), primary: true, shift: true, alt: false, control: false, meta: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Apple,
    Windows,
    Linux,
    Android,
}

impl Shortcut {
    /// Parses `Primary+Shift+V`, `Ctrl+Alt+Space`, `Cmd+Shift+V`… (case-insensitive).
    pub fn parse(s: &str) -> Option<Shortcut> {
        let mut sc =
            Shortcut { key: String::new(), primary: false, shift: false, alt: false, control: false, meta: false };
        for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "primary" | "cmd" | "command" | "cmdorctrl" | "commandorcontrol" | "ctrl" | "control" => {
                    sc.primary = true
                }
                "shift" => sc.shift = true,
                "alt" | "option" | "opt" => sc.alt = true,
                "macctrl" => sc.control = true,
                "meta" | "super" | "win" => sc.meta = true,
                key if sc.key.is_empty() => sc.key = normalize_key(key)?,
                _ => return None,
            }
        }
        (!sc.key.is_empty() && sc.has_modifier()).then_some(sc)
    }

    pub fn has_modifier(&self) -> bool {
        self.primary || self.alt || self.control || self.meta
    }

    /// Human-readable label following each platform's conventions (`⌃⌥⇧⌘V`, `Ctrl+Shift+V`).
    pub fn display(&self, platform: Platform) -> String {
        match platform {
            Platform::Apple => {
                let mut out = String::new();
                if self.control {
                    out.push('⌃');
                }
                if self.alt {
                    out.push('⌥');
                }
                if self.shift {
                    out.push('⇧');
                }
                if self.primary {
                    out.push('⌘');
                }
                out.push_str(&self.key);
                out
            }
            _ => {
                let mut parts: Vec<&str> = Vec::new();
                if self.primary || self.control {
                    parts.push("Ctrl");
                }
                if self.meta {
                    parts.push(if platform == Platform::Windows { "Win" } else { "Super" });
                }
                if self.alt {
                    parts.push("Alt");
                }
                if self.shift {
                    parts.push("Shift");
                }
                parts.push(&self.key);
                parts.join("+")
            }
        }
    }

    /// Canonical accelerator string, the inverse of [`Shortcut::parse`].
    pub fn accelerator(&self) -> String {
        let mut parts = Vec::new();
        if self.primary {
            parts.push("Primary");
        }
        if self.control {
            parts.push("MacCtrl");
        }
        if self.meta {
            parts.push("Meta");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(&self.key);
        parts.join("+")
    }
}

fn normalize_key(k: &str) -> Option<String> {
    let upper = k.to_ascii_uppercase();
    if upper.len() == 1 && upper.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(upper);
    }
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) {
        return (1..=24).contains(&n).then(|| format!("F{n}"));
    }
    let named = [
        "Space",
        "Tab",
        "Insert",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "Grave",
        "Comma",
        "Period",
        "Slash",
        "Semicolon",
    ];
    named.iter().find(|n| n.eq_ignore_ascii_case(k)).map(|n| (*n).to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SyncProvider {
    #[default]
    None,
    /// iCloud (Apple platforms). Transport implemented natively in Swift.
    ICloud,
    WebDav,
    /// A local folder kept in sync by another tool (Syncthing, Nextcloud client, iCloud Drive).
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncSettings {
    pub provider: SyncProvider,
    /// WebDAV collection URL, e.g. `https://cloud.example.com/remote.php/dav/files/me/`.
    pub webdav_url: Option<String>,
    pub webdav_username: Option<String>,
    /// Folder provider path.
    pub folder_path: Option<String>,
    pub sync_images: bool,
    pub sync_sensitive: bool,
    /// Background sync interval used by the platform scheduler.
    pub interval_minutes: u32,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            provider: SyncProvider::None,
            webdav_url: None,
            webdav_username: None,
            folder_path: None,
            sync_images: true,
            sync_sensitive: true,
            interval_minutes: 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcut_per_platform() {
        let sc = Shortcut::default();
        assert_eq!(sc.display(Platform::Apple), "⇧⌘V");
        assert_eq!(sc.display(Platform::Windows), "Ctrl+Shift+V");
        assert_eq!(sc.accelerator(), "Primary+Shift+V");
    }

    #[test]
    fn parse_roundtrip() {
        for s in ["Primary+Shift+V", "Alt+Space", "Meta+Shift+F12", "Primary+MacCtrl+C"] {
            let sc = Shortcut::parse(s).unwrap();
            assert_eq!(Shortcut::parse(&sc.accelerator()).unwrap(), sc, "{s}");
        }
        assert_eq!(Shortcut::parse("cmd+shift+v").unwrap(), Shortcut::default());
        assert!(Shortcut::parse("V").is_none(), "a modifier is required");
        assert!(Shortcut::parse("Ctrl+Shift").is_none());
        assert!(Shortcut::parse("Ctrl+V+X").is_none());
    }

    #[test]
    fn settings_tolerate_unknown_and_missing_fields() {
        let s: Settings = serde_json::from_str(r#"{"retention":"week","future_field":1}"#).unwrap();
        assert_eq!(s.retention, Retention::Week);
        assert!(s.capture_enabled);
        assert_eq!(s.shortcut, Shortcut::default());
    }
}
