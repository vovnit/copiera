# Copiera

A clipboard manager for **macOS, Windows, Linux, iOS and Android**: one shared core in Rust and a
native app on each platform.

Everything you copy is saved automatically. Press **Ctrl+Shift+V** (**⇧⌘V** on macOS) and a strip
of cards appears at the bottom of the screen: type to search, press Enter to paste into the app you
were using. On phones and tablets, the same cards form a grid; a tap copies.

* **Cards that look like their content.** Links show their site, colors their swatch, images a
  thumbnail, code is monospaced. Filter by Pinned, Text, Links, Code, Images, Files, Colors or
  Sensitive.
* **Secrets stay secret.** Passwords, card numbers, IBANs, private keys and API tokens are
  detected and masked. Set a passcode and they are encrypted on the device; showing or pasting
  one needs the passcode or Face ID / Touch ID / fingerprint / Windows Hello. Items that password
  managers mark as private are not saved at all.
* **Snippets** for text you paste often, with `{{date}}`, `{{time}}`, `{{clipboard}}` and
  `{{cursor}}` placeholders.
* **Your storage, end-to-end encrypted.** Optional sync through iCloud (Apple devices), a WebDAV
  server such as Nextcloud, or a folder kept in sync by another tool. Nothing leaves the device
  unencrypted, and there is no Copiera server.
* **Native everywhere.** SwiftUI and AppKit, Jetpack Compose with Material 3, WinUI 3 with Fluent,
  GTK 4 with libadwaita. Keyboard-first on desktop, accessible to screen readers.

## Platforms

| Platform | App | How it saves the clipboard |
|---|---|---|
| macOS 26+ | Menu bar app, bottom panel | Automatically |
| Windows 10 1809+ / 11 | Notification-area app, bottom panel | Automatically |
| Linux (GNOME, KDE, wlroots; X11 and Wayland) | GTK 4 / libadwaita, bottom panel | Automatically (X11, XWayland) |
| iOS / iPadOS 26 | Grid, share extension, App Intents | When you open Copiera, or share to it |
| Android 10+ | Grid, share target, Quick Settings tile | When you open Copiera, or share to it |

iOS and Android do not let apps read the clipboard in the background; [docs/UX.md](docs/UX.md)
explains what Copiera does instead, and [docs/PLATFORMS.md](docs/PLATFORMS.md) lists every
platform's capabilities and limits.

## Repository

```
crates/core      copiera-core: classification, sensitive-data detection, SQLite storage,
                 vault (Argon2id + XChaCha20-Poly1305 + X25519), snippets, encrypted sync
crates/api       copiera-api: the API every app uses, exported to Swift/Kotlin/C# with UniFFI
apps/apple       macOS and iOS apps, share extension, shared Swift package   → apps/apple/README.md
apps/android     Android app (Kotlin, Compose)                              → apps/android/README.md
apps/windows     Windows app (C#, WinUI 3)                                  → apps/windows/README.md
apps/linux       Linux app (Rust, GTK 4 / libadwaita), Flatpak manifest
scripts          build the core for each platform and generate the bindings
docs             architecture, platforms, UX, security, sync
```

## Building

Every app builds the Rust core and generates its bindings as part of its build; the platform
READMEs have the details.

```sh
cargo test                                  # core and API (any OS)
cargo run -p copiera-linux                  # Linux app (needs GTK 4.14+ and libadwaita 1.5+ headers)
scripts/build-apple.sh && (cd apps/apple && xcodegen)     # then open Copiera.xcodeproj
(cd apps/android && ./gradlew :app:assembleDebug)          # needs the Android SDK, NDK and cargo-ndk
scripts/build-windows.ps1; dotnet build apps/windows/Copiera/Copiera.csproj -p:Platform=x64
```

## Documentation

* [Architecture](docs/ARCHITECTURE.md): why a Rust core with native apps, modules, data model,
  performance, testing
* [Platforms](docs/PLATFORMS.md): capture, shortcut, panel, paste and secret storage per OS
* [UX](docs/UX.md): the panel, keys, mobile grid, categories, sensitive content, settings
* [Security](docs/SECURITY.md): threat model, detection, the vault, device unlock, crypto
* [Sync](docs/SYNC.md): encrypted segments, clocks, merging, transports
* [Research: AltStore's Clip on iOS](docs/research/ios-clip.md): how it saves the clipboard in
  the background, and what Copiera takes from it

## License

[GNU Affero General Public License v3.0 or later](LICENSE).
