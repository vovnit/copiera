# How AltStore's Clip saves the clipboard on iOS

*Researched December 2026 from the public source code of
[rileytestut/Clip](https://github.com/rileytestut/Clip) (Unlicense; last commit June 2025) and
press coverage. The question: how does Clip, by the AltStore developers, keep a clipboard history
on iOS, which normally lets apps read the clipboard only in the foreground? And what can Copiera
use?*

## Summary

Clip does not get background clipboard access. It uses four workarounds together:

1. **Change detection**: a private API that posts a notification whenever the clipboard changes.
2. **Staying alive**: background location updates, earlier a silent audio loop, so iOS does not
   suspend the app.
3. **Reading the clipboard**: on each change Clip posts a local notification. When the user
   expands it, a Notification Content Extension starts and reads `UIPasteboard`.
4. **Using the history**: a custom keyboard lists the saved clippings in any app.

The README says outright that these hacks "would not pass App Store review". Clip is distributed
outside the App Store: sideloaded through AltStore, and since April 2024 notarized for AltStore
PAL, the EU alternative marketplace.

For Copiera's App Store build: **use the keyboard extension, foreground auto-save and own-write
marker ideas. Skip the private API, the location/audio keep-alive and the notification reader.**
The separate sideload build does use Clip's approach (see [Sideload build](#sideload-build-implemented)).
Details and reasons are below.

## What Clip does, step by step

### 1. Detecting changes: private `Pasteboard.framework`

`UIPasteboard.changedNotification` only arrives while the app is in the foreground. Clip calls
the private `PBServerConnection.beginListeningToPasteboardChangeNotifications` and then observes
the in-process `com.apple.pasteboard.changed` notification (`PasteboardMonitor.swift`,
`CFNotification+PasteboardListener.swift`).

* It skips false positives: the same `changeCount`, or a `changeCount` of 0 (commit 82d06ad,
  2019).
* In 2024 ("Prepares app for notarization", "Removes remaining references to
  Pasteboard.framework") the code stopped linking the framework explicitly. It now builds the
  class, selector and notification names from reversed string arrays at runtime, so that Apple's
  automated static scan during notarization does not flag the private API.

**App Store: not allowed.** Guideline 2.5.1 rejects apps that use private APIs, and hiding the
names is exactly what review tries to catch. Undocumented behaviour can also break in any iOS
update.

### 2. Staying alive in the background

The change notification only helps while the process is running. Clip's history:

| Period | Technique | Notes |
| --- | --- | --- |
| 2019 | Silent audio loop (`AVAudioEngine`, `inter-app-audio` entitlement) | Had to restart the engine after audio-session interruptions such as calls or other apps' audio. |
| Dec 2020 → today | **Background location updates** | `UIBackgroundModes: location`, "Always" authorization, `allowsBackgroundLocationUpdates = true`, `pausesLocationUpdatesAutomatically = false`, `distanceFilter = CLLocationDistanceMax`, reduced accuracy (`NSLocationDefaultAccuracyReduced`). The goal is the lowest possible battery cost while staying runnable. |
| 2024 | Location made into a feature "to appease App Review" | Each clipping stores where it was copied; a Map tab and a location icon on clippings; reworded permission texts. This was for notarization review in the EU. |

Clip's setup instructions therefore ask users for location access set to **Always** and
clipboard access set to **Allow**.

Clip also has an **"App stopped running" watchdog**. While alive, it schedules a local
notification 6 s in the future and re-schedules it every 5 s. If iOS kills the app, the
notification fires: "Tap this notification to resume monitoring your clipboard."

**App Store: not allowed.** Guideline 2.5.4 limits background modes to their intended purpose,
and keeping an app alive with location or silent audio is a classic rejection. It also costs
battery and asks for a sensitive permission that a clipboard manager cannot justify.

### 3. Reading the clipboard: a Notification Content Extension

Even a running background app cannot read `UIPasteboard`. So on every change Clip posts a local
notification ("Clipboard Changed — Swipe down to save to Clip.") in the category
`ClipboardReader`.

* **Expanding** the notification (long press or swipe down) launches the `ClipboardReader`
  Notification Content Extension. It has a visible UI (hidden default content, tiny height ratio),
  so iOS treats it as foreground. It reads the pasteboard and saves the clipping into a Core Data
  store in the shared App Group container.
* **Tapping** the notification opens Clip, which saves the clipboard too.
* An iOS 17 regression forced a fix: the extension must read the pasteboard *before* it dismisses
  itself.
* This replaced an earlier hack (2019) that polled the pasteboard from an AudioUnit extension.

The cost to the user is one notification per copy and one gesture per copy they want to keep.
Unless "Paste from Other Apps" is set to Allow, each read also shows the system paste prompt.

### 4. Ignoring its own writes

When Clip puts a clipping back on the clipboard, it adds a custom type (`UTI.clipping`) to the
item and posts a Darwin notification `ignoreNextPasteboardChange`. The monitor skips changes that
carry the marker, so re-copying from the history never creates a notification or a duplicate.

### 5. Saving on return to the foreground (2024)

`SceneDelegate.sceneWillEnterForeground` saves the current pasteboard whenever the user opens
Clip. It ignores "no item" and "duplicate" results. **Images are skipped** because Clip's
duplicate detection does not work for them.

### 6. The "ClipBoard" keyboard extension

* A custom keyboard (`RequestsOpenAccess = true`, same App Group). It lists recent clippings with
  a SwiftUI `@FetchRequest` on the shared Core Data store. Tapping one inserts it as text through
  `textDocumentProxy`.
* It shows a globe/switch-keyboard button when `needsInputModeSwitchKey` is true.
* **Without Full Access**, iOS gives keyboards no shared container. Clip then uses an empty
  in-memory store and shows "Allow Full Access for this keyboard in Settings…" with an "Open
  Settings" button. In 2025 a **"Paste Random UUID"** button was added "to appease App Review",
  because keyboards must stay useful without Full Access (guideline 4.4.1).

### 7. Distribution glue

* AltStore: before refreshing (re-signing) apps, AltStore posts the Darwin notification
  `com.altstore.RequestAppState.<bundle id>`. Clip answers `com.altstore.AppState.Running.<bundle
  id>` while it is in the foreground, so a refresh never closes it while the user is in it.
* AltStore and SideStore rewrite App Group IDs when they re-sign and list the new IDs under
  `ALTAppGroups` in each bundle's Info.plist; Clip reads its group from there.
* EU: notarized and distributed in AltStore PAL since April 2024; iPad layout support since 2025.
  Notarization checks security, privacy and basic functionality, not the full App Review
  Guidelines. That is why the obfuscation and the "location as a feature" changes were enough.

## What this means for Copiera

Copiera ships on the App Store, and its iOS design already follows Apple's rules
(see [PLATFORMS.md](../PLATFORMS.md#ios--ipados-target-ios-26)):

* capture when the app opens (no prompt if the user chose **Allow**),
* the system Paste button,
* a share extension,
* App Intents for Shortcuts, Back Tap and the Action button.

Clip shows which other ideas are worth taking.

### Adopt (App Store-safe)

1. **A keyboard extension with history and snippets** (implemented, see the
   [Apple README](../../apps/apple/README.md#keyboard)). This is the biggest everyday win: the user
   can paste from history in any app without switching to Copiera. One adjustment is needed:
   Copiera's database deliberately lives in the app's own container, not the App Group, because
   iOS kills suspended apps that hold SQLite locks in a shared container (`0xdead10cc`). The
   keyboard should therefore not open the database. Instead:
   * the app writes a small **read-only snapshot** to the App Group whenever the history changes:
     recent text clips, pinned items and snippets, with sensitive items left out;
   * the keyboard reads the snapshot and inserts text through `textDocumentProxy`;
   * a **"Save clipboard" key** drops the current clipboard into the existing App Group
     **inbox**, the same path the share extension uses. Whether iOS shows the paste prompt for a
     keyboard reading the clipboard must be checked on a device.
   * Without Full Access, the keyboard explains why it needs it and offers small offline tools
     that work anyway (Copiera's types the date and time), which satisfies guideline 4.4.1.
2. **Foreground auto-save.** Already implemented (`ClipboardWatcher`, "Save on open"). Unlike
   Clip, Copiera also saves images, because the Rust core deduplicates by content hash.
3. **Own-write marker** (implemented). Besides remembering `changeCount`, Copiera adds a private
   type (`io.github.vovnit.copiera.item`) to what it copies, as Clip does, so its own items are
   recognised even when they come back through Universal Clipboard.

### Do not adopt (App Store builds)

* Private pasteboard notifications, hidden or not (guideline 2.5.1).
* Background location or silent audio to stay alive (guideline 2.5.4). They also add battery
  drain and an "Always" location request that contradicts Copiera's privacy stance.
* The notification-per-copy reader. It depends on the two items above, and one notification per
  copy is a lot of noise.

### Sideload build (implemented)

Clip's approach is in a separate target, `Copiera-iOS-Sideload`, compiled with the
`COPIERA_SIDELOAD` flag; the App Store target never compiles it. See the
[Apple README](../../apps/apple/README.md#sideload-build). Differences from Clip:

* No obfuscation of the private names: the build is for sideloading, not notarization.
* If the private call is missing, it polls `changeCount` every 2 s instead.
* Significant-change monitoring relaunches it after iOS ends it (with "Always" location).
* Locations are not stored or shown; Clip tags clippings with them to justify the permission.
* The reader extension writes to the App Group inbox and never opens the database, and it shows
  no preview of the item, because notifications can be expanded on the Lock Screen.

Expect upkeep on every major iOS release: Clip needed fixes for iOS 17. AltStore PAL
distribution would also need notarization, which this build is not prepared for.

## Risks to watch on iOS 26

* Users report that paste prompts appear more often on iPadOS 26 and that the per-app **Paste
  from Other Apps** setting is sometimes missing or reset. Copiera's onboarding should keep
  checking whether a read caused a prompt and point to the setting again if needed.
* macOS has a similar per-app pasteboard permission (`NSPasteboard.accessBehavior`, macOS 15.4+).
  Copiera's macOS monitor already handles it.

## Sources

* Source code: [github.com/rileytestut/Clip](https://github.com/rileytestut/Clip). Read in
  particular: `PasteboardMonitor.swift`, `CFNotification+PasteboardListener.swift`,
  `ApplicationMonitor.swift`, `LocationManager.swift`, `ClipboardReader/`, `ClipBoard/`,
  `SceneDelegate.swift`, `DatabaseManager.swift`, and the commit history.
* [MacStories — AltStore's Clip Is the Best Clipboard Manager on iOS Yet](https://www.macstories.net/reviews/altstores-clip-is-the-best-clipboard-manager-on-ios-yet/)
* [heise — Clip: a clipboard manager for iPads, only in the EU outside the App Store](https://heise.de/-10454689)
* [MacTech — AltStore PAL opens in the EU with first two apps, Delta and Clip](https://www.mactech.com/2024/04/17/altstore-pal-opens-in-the-eu-with-first-two-apps-delta-and-clip/amp/)
* [Michael Tsai — AltStore PAL](https://mjtsai.com/blog/2024/05/02/altstore-pal)
* [Apple Developer Forums — Clipboard access from background processes](https://developer.apple.com/forums/thread/100501)
* [Apple Community — paste permission prompts on iPadOS 26](https://discussions.apple.com/thread/256139741),
  [setting missing in 26](https://discussions.apple.com/thread/256141529)
* [MacRumors — Apple to block Mac apps from secretly accessing your clipboard](https://www.macrumors.com/2025/05/12/apple-mac-apps-clipboard-change/)
