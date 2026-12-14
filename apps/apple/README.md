# Copiera for macOS and iOS

SwiftUI apps over the shared Rust core.

```
CopieraKit/        Swift package shared by every target
  CopieraCore      generated Swift API for the Rust core (scripts/build-apple.sh)
  CopieraShared    inbox, image helpers, keyboard snapshot, snippet template; no core (extensions)
  CopieraKit       AppModel, Keychain, iCloud Drive transport, cards, settings sections
macOS/             menu bar app: bottom panel, pasteboard monitor, hotkey, paster, settings
iOS/               grid app: clipboard watcher, App Intents, background refresh, settings
ShareExtension/    “Copiera” in the share sheet
Keyboard/          the Copiera keyboard: history and snippets in any app (see below)
iOS-Sideload/      sideload build only: background capture (see below)
ClipboardReader/   sideload build only: notification extension that saves the clipboard
project.yml        XcodeGen spec
```

## Build

Requires Xcode 26, [XcodeGen](https://github.com/yonaskolb/XcodeGen) and Rust (`rustup`).

```sh
scripts/build-apple.sh            # Rust → CopieraCoreFFI.xcframework + CopieraCore.swift
cd apps/apple && xcodegen         # → Copiera.xcodeproj
open Copiera.xcodeproj            # set your team, run Copiera-macOS or Copiera-iOS
swift test --package-path CopieraKit
```

Capabilities to enable for your team's App ID: App Groups (`group.io.github.vovnit.copiera`),
iCloud Documents (`iCloud.io.github.vovnit.copiera`), Keychain Sharing.

## Keyboard

`CopieraKeyboard` is in both iOS apps. Switch to it with the globe key to type recent copies and
snippets into any app; it has space, delete and return, and is meant for switching back and forth
with your usual keyboard.

* **Data.** A keyboard can't open the database, which lives in the app's own container, and has
  too little memory for the core. The app publishes a small read-only `KeyboardSnapshot` to the
  App Group: up to 60 text items (pinned first, then recent; no sensitive or locked items, images,
  files, or text over 10,000 characters) and every snippet. It writes it 2 s after the history or
  snippets change, when Copiera goes to the background, and after background refresh, and posts a
  Darwin notification so an open keyboard reloads. Items saved but not yet imported are read from
  the inbox and listed first.
* **Only while used.** The keyboard touches a marker each time it opens. If it hasn't opened for
  30 days, or ever, the app deletes the snapshot instead of writing it.
* **Snippets** expand in the keyboard with `SnippetTemplate`, a Swift twin of the core's
  placeholder rules (`{{date}}`, `{{clipboard}}`, `{{cursor}}`…); `KeyboardTests` checks both
  give the same text and caret.
* **Saving.** The save key drops the clipboard's text into the inbox like the share extension.
  With *Settings › Keyboard › Save New Copies When the Keyboard Opens* it does so on its own when
  the clipboard changed. Images are left to the share sheet: decoding photos needs more memory
  than a keyboard has. Whether iOS shows a paste notice for a keyboard has to be checked on a
  device.
* **Full Access** is needed for the App Group and the clipboard. Without it the keyboard says how
  to turn it on and types the date and time (guideline 4.4.1). It has no network code.

To try it: run Copiera once, then Settings › Copiera › Keyboards › Copiera and Allow Full Access.

## Sideload build

`Copiera-iOS-Sideload` is the iOS app plus background capture as AltStore's Clip does it
([research](../../docs/research/ios-clip.md)). It uses a private API and a location keep-alive
that App Review rejects, so it lives in its own target, compiled with `COPIERA_SIDELOAD`
(`iOS-Sideload/`, the `ClipboardReader/` extension and a few `#if COPIERA_SIDELOAD` lines). The
App Store target `Copiera-iOS` never compiles any of it.

How it works, once *Settings › Background Saving* is on:

1. `PrivatePasteboard` calls `PBServerConnection.beginListeningToPasteboardChangeNotifications`, so
   iOS reports clipboard changes in the background (polling `changeCount` if the call is missing).
2. Location updates at reduced accuracy with the largest distance filter keep the app running;
   significant-change monitoring relaunches it. Locations are ignored, never stored or sent.
3. Each change posts a “Clipboard Changed” notification. Swiping it down (or touching and holding)
   starts the `CopieraClipboardReader` notification extension, which iOS lets read the clipboard.
   It drops the item into the App Group inbox and posts a Darwin notification; the running app
   imports it at once. Copiera's own copies carry a marker type and are skipped.
4. A watchdog notification stays 6 s ahead; if Copiera is closed it fires: tap to resume.

For it to work without questions, allow in iOS Settings › Copiera: Location *Always*,
Notifications, and Paste from Other Apps *Allow*.

Build and install:

```sh
scripts/build-apple.sh && (cd apps/apple && xcodegen)
# Xcode: pick the Copiera-iOS-Sideload scheme, set your team, run on the device. Or make an IPA
# for AltStore / SideStore, which re-sign it on install:
scripts/build-ios-sideload.sh      # → apps/apple/build/Copiera-Sideload.ipa
```

Notes: no iCloud entitlement (free Apple IDs can't use it), so sync through WebDAV or a folder.
With a free Apple ID the app and its three extensions use 4 of the 10 App IDs allowed per week.
AltStore and SideStore rewrite the App Group ID; `AppGroup` reads the new one from `ALTAppGroups`.
The private call is undocumented and may break in any iOS release.

## Strings

English, French and Russian. All UI text, including CopieraKit's, is in one String Catalog,
`Shared/Localizable.xcstrings`, which every target compiles: a Swift package can't hold strings
that the app's Text views look up in the main bundle. Use `%lld` for integers (`Int(value)` in the
interpolation) and `%@` for strings; text that is not language (`⌘1`, `;sig`) uses
`Text(verbatim:)`. Siri phrases are in `iOS/AppShortcuts.xcstrings`, Info.plist texts in
`*/Resources/*.lproj/InfoPlist.strings`. See [Localization](../../docs/UX.md#localization).

## Platform notes

**macOS.** The panel is a non-activating `NSPanel`: it takes the keyboard without activating
Copiera, so the previous app stays frontmost and receives ⌘V. Pasting for the user needs the
Accessibility permission; it is requested the first time it is needed and the item is on the
clipboard either way. The pasteboard is polled (`changeCount`, 0.4 s with timer tolerance) — macOS
has no change notification. When macOS paste privacy is set to *Ask* or *Deny* for Copiera, the
monitor stops reading and the panel explains how to allow it. The global shortcut uses Carbon's
`RegisterEventHotKey` (no permission needed) and follows the active keyboard layout.

**iOS.** iOS only lets the foreground app read the clipboard, and asks the user unless they chose
*Allow* in Settings › Copiera › Paste from Other Apps. Copiera detects new content without reading
it (`changeCount`, `hasStrings`) and then either saves it (when allowed) or shows the system Paste
button, which never prompts. Other ways in: the share sheet, the keyboard's save key, the “Save to
Copiera” App Intent (pair with *Get Clipboard* and Back Tap), and background refresh which imports
shared items and syncs.

The database lives in the app's own container, not the App Group: SQLite holds a lock while open,
and iOS terminates suspended apps that hold locks in shared containers. Extensions write to an
inbox folder in the App Group instead.

**Sync.** iCloud uses the app's iCloud Drive container through `NSFileCoordinator`; the sync key
is a synchronizable Keychain item, so a second Apple device joins without typing the passphrase.
