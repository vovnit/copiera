# UX

Copiera's job is to get something you copied earlier back into what you're doing now, with as
little thought as possible. Every decision below comes from that: **one shortcut, one glance,
one key.**

## Principles

1. **Zero setup to get value.** History starts saving on first launch with safe defaults
   (1 month, sensitive detection on, password managers ignored). Settings exist to adjust, not to
   start.
2. **Keyboard first on desktop, thumb first on mobile.** Every desktop action has a key; every
   mobile action is a tap or a long-press away, and never only a gesture.
3. **Recognition over recall.** Cards look like their content — a color shows its swatch, an image
   its thumbnail, a link its site, code is monospaced — so the right item is spotted, not read.
4. **Calm by default.** No notifications, no badges, no sounds. Copiera is visible only when asked
   for (desktop) or opened (mobile).
5. **Private by default.** Secrets are masked before anyone asks; the passcode is offered when it
   matters (the first sensitive item), not forced at onboarding.
6. **Native on each platform.** Platform controls, typography, materials and conventions (Liquid
   Glass, Material 3, Fluent, Adwaita) so Copiera feels like part of the system.
7. **Honest about platform limits.** When the OS restricts something (iOS/Android background
   reads, Wayland pasting), the UI says what happened and what to do, once, in plain words.

## Desktop: the panel

```
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│ 🔍 Search…        [All] [Pinned] [Text] [Links] [Code] [Images] [Files] [Colors] [🔒]  ⋯ │
│ ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐          │
│ │ 🔗 Link   │ │ ¶ Text   │ │ 🔒 Card  │ │ ▦ Image  │ │ { } Code │ │ 🎨 Color │  …       │
│ │ github…  │ │ Meeting  │ │ •••• •••• │ │ [thumb]  │ │ fn main  │ │ ████████ │          │
│ │          │ │ notes…   │ │ •••• 4242 │ │          │ │ ()…      │ │ #3B5BDB  │          │
│ │ 2 min ·  │ │ 5 min ·  │ │ 1 h ·    │ │ 2 h ·    │ │ 1 d ·    │ │ 2 d ·    │          │
│ │ Safari   │ │ Notes    │ │ Wallet   │ │ Preview  │ │ Xcode    │ │ Figma    │          │
│ └──────────┘ └──────────┘ └──────────┘ └──────────┘ └──────────┘ └──────────┘          │
└─────────────────────────────────────────────────────────────────────────────────────────┘
```

* **Summoned by a global shortcut**, default **Ctrl+Shift+V** (**⇧⌘V** on macOS) — "V" for paste,
  with a modifier pair that's free in most apps. Configurable in Settings; conflicts are explained.
* **Appears at the bottom of the screen with the pointer**, full width up to a comfortable maximum,
  above other windows, without stealing activation where the OS allows it (macOS non-activating
  panel), so the app you were typing in stays the paste target.
* **A horizontal strip of cards** — the most recent first, ~6–8 visible on a laptop. A strip reads
  as a timeline and keeps the panel short, covering less of what you're working on than a list.
* **The first card is selected** when the panel opens, so the most common case — paste the thing
  before last — is *shortcut, Enter*.
* **Typing searches immediately**; no need to click the field. Search matches substrings in any
  language (trigram index) and is instant.
* **Filters as chips** for the categories that matter: All, Pinned, Text (incl. email/phone),
  Links, Code, Images, Files, Colors, Sensitive. Ctrl/⌘+1…9 also jump to the Nth card.
* **Snippets** share the panel: a toggle switches the strip between history and snippets, with the
  same keys.
* **Light dismiss**: Esc, clicking outside or switching apps closes it. Nothing is lost.

### Keys

| Key | Action |
|---|---|
| ←/→ | Move selection |
| Enter | Paste the selected item into the previous app (or copy, if direct paste is off/unavailable) |
| Shift+Enter | Paste as plain text |
| Ctrl/⌘+1…9 | Paste the Nth item |
| Ctrl/⌘+P | Pin / unpin |
| Delete (⌘⌫ on macOS) | Delete |
| Ctrl/⌘+F, or just type | Search |
| Esc | Clear search, then close |
| Space | Show the whole item (Windows) |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous filter (Windows) |
| Ctrl/⌘+, | Settings (macOS, Windows) |
| Context menu / right-click | All actions: copy, paste as plain text, pin, rename, mark (not) sensitive, save as snippet, delete |

### Pasting

Choosing a card **pastes it where you were typing**: the panel hides, focus returns to the
previous app, and Copiera sends the system paste keystroke. Where the OS needs a permission for
that (macOS Accessibility), Copiera asks the first time you paste, explains why, and copies the
item meanwhile — the first use still works. On Wayland, which doesn't allow it, the item is copied
and a toast says "Copied — press Ctrl+V".

The pasted item moves to the front of history. Copiera ignores its own clipboard writes, so this
never creates duplicates.

## Mobile: the grid

* **A grid of the same cards**, adaptive columns (2 on phones, more on tablets and landscape),
  staggered so short items don't waste space.
* **Tap copies.** The system confirms ("Copied" on Android 13+, the paste UI on iOS); older
  Android versions show a snackbar.
* **Long-press opens actions** (copy as plain text, view/reveal, share, pin, save as snippet,
  mark sensitive, delete), also available to screen readers as custom accessibility actions.
* **Search and filter chips** at the top, as on desktop.
* **Snippets and Settings** are tabs in the bottom navigation bar.

### Capturing on mobile

Neither iOS nor Android lets an app watch the clipboard in the background, so Copiera saves what
it can without asking for attention, and offers one-tap ways in:

| | iOS | Android |
|---|---|---|
| Opening the app | Saves the clipboard when allowed (Paste from Other Apps → Allow); otherwise shows a Paste button that never prompts | Saves the clipboard when the window gains focus |
| From another app | Share → Copiera | Share → Copiera; text selection menu → Save to Copiera |
| Anywhere | "Save to Copiera" App Intent (Shortcuts, Action button, Back Tap, Control Center); the Copiera keyboard's save key, or saving whenever the keyboard opens (opt-in) | "Save clipboard" Quick Settings tile |

A one-time tip on the history screen explains this in two sentences and offers to add the tile
(Android 13+ can add it in place). It disappears for good once dismissed.

### Using the history in other apps (iOS keyboard)

On iOS the quickest way back to an item is the **Copiera keyboard**: switch to it with the globe
key, tap a card to type it, switch back. It has two tabs, History (pinned first, then recent; no
sensitive items) and Snippets (placeholders expanded as in the apps), a save key for the
clipboard, and space, delete and return so short edits don't need a switch. Cards use the same
category icons as the app. Without Full Access it says what to turn on and where, and still types
the date and time.

## Categories

The core classifies each item once, at capture, so every platform shows the same thing:

| Category | Detected from | Card shows |
|---|---|---|
| Text | default | first lines |
| Link | a single URL | site name + URL |
| Email / Phone | a single address / number | the value (grouped under Text in filters) |
| Code | indentation, brackets, keywords, shebangs, common syntax | monospaced block |
| Color | `#hex`, `rgb()`, `hsl()` | swatch + normalized hex |
| Image | image data | thumbnail (aspect-preserving) |
| File | file URLs/paths | file names |

Sensitive items are a cross-cutting flag rather than a category, so a password stays filterable as
"Sensitive" without losing what it is.

## Sensitive content

* **Detected automatically** (cards, IBANs, keys, tokens, credentials, generated passwords) and
  **from the source app's own marking** (password managers), which is skipped entirely by default.
* **Masked everywhere**: the card shows `•••• •••• ••••` and a hint that helps tell items apart
  without revealing them (`•••• 4242`, `20 characters`). Previews, search and notifications never
  contain the content.
* **A passcode is offered, not imposed.** On mobile, the first sensitive item brings a one-time
  card offering to set one; on desktop it lives in Settings › Privacy. Without a passcode, masked
  items are kept in clear for an hour (configurable) and then deleted — the safe default for
  people who never set one up.
* **With a passcode**, sensitive items are encrypted. Copying, pasting or revealing one asks for
  the passcode or biometrics once; the vault then stays open until the auto-lock delay (default
  5 minutes of inactivity) or a manual lock.
* **Never more than one prompt per intent**: the action that needed the unlock continues by
  itself afterwards.
* Any text item can be **marked sensitive** by hand, and any detection can be undone.

## Snippets

Reusable text — addresses, replies, signatures, code templates — with an optional keyword for quick
search. Placeholders are filled in when used: `{{date}}`, `{{time}}`, `{{datetime}}`, custom
formats like `{{date:%d/%m/%Y}}`, `{{clipboard}}`, and `{{cursor}}`, which marks where the caret
should land (the core reports the position; moving the caret after a desktop paste is planned).
Any history item can become a snippet from its menu.

## Settings

Grouped by what people look for, with defaults that are right for most:

| Group | Settings (default) |
|---|---|
| General (desktop) | Shortcut (Ctrl/⌘+Shift+V) · Paste directly (on) · Paste as plain text (off) · Launch at login (off) |
| Capture | Pause capture · Skip content apps mark as hidden (on) · Ignored apps (password managers) · Max image size (20 MB) |
| History | Keep history for (1 month: 1 day … forever) · Maximum items (5,000) · Clear history (keeps pinned) |
| Privacy | Detect sensitive content (on) · Passcode · Biometric unlock · Auto-lock (5 min) · Delete unprotected sensitive items after (1 h) · Forget passcode |
| Sync | Off / iCloud (Apple) / WebDAV / Folder (desktop) · Sync images (on) · Sync sensitive items (on, still encrypted) · Interval · Status and Sync now |
| Snippets | List and editor |

Destructive actions (clear history, forget passcode, disconnect sync) always confirm and say
exactly what will happen.

## Accessibility

* Full keyboard operation on desktop; visible focus; no time limits.
* Screen readers: cards expose their category, content summary (never a secret), age and source;
  actions are exposed as accessibility actions, not only gestures.
* Respects Dynamic Type / font scale, Reduce Motion, Increase Contrast, high-contrast themes, and
  right-to-left layouts.
* Color is never the only signal: sensitive and pinned states have icons and labels.

## Localization

Copiera is in English, French and Russian on every platform and follows the system language,
including per-app language choices (Android 13+, iOS and macOS Settings). Strings live in each
platform's native format so the usual tools and translators work:

| Platform | Strings | Plurals |
|---|---|---|
| macOS, iOS | `apps/apple/Shared/Localizable.xcstrings`: one catalog for the apps, the share extension and CopieraKit (whose `String(localized:)` resolves in the app bundle); `iOS/AppShortcuts.xcstrings`; `InfoPlist.strings` per `.lproj` | plural variations in the catalog |
| Android | `res/values{,-fr,-ru}/strings.xml`; AGP generates the locale config for the app-language picker | `<plurals>` |
| Windows | `Copiera/Strings/{en-US,fr,ru}/Resources.resw` (MRT Core) | `Key_One`/`_Few`/`_Many`/`_Other`, picked by CLDR rules in `ILocalizer.Plural` |
| Linux | `apps/linux/po/{fr,ru}.po`, compiled into the binary; the desktop file and metainfo carry their own translations | gettext `msgid_plural` |

* The Rust core never produces text for people. Errors reach the apps as typed values
  (`CopieraError`, `InputProblem`) and each app words them in its own voice and language.
* Placeholders are named or numbered so translations can reorder them (`%1$@`, `{0}`, `{title}`).
  Dates, times and numbers use the system formatters.
* Checks: Windows `LocalizationTests` and the Linux `catalogs_match_the_code` test fail when a
  key, placeholder or plural form is missing; Android lint fails on missing translations; Xcode
  flags stale and untranslated catalog entries.
* French uses typographic apostrophes and a no-break space before `: ; ? !` and inside « »;
  Russian uses «», — and ё.

Terminology:

| English | French | Russian |
|---|---|---|
| clipboard history | historique du presse-papiers | история буфера обмена |
| snippet | extrait | шаблон |
| pin / unpin | épingler / désépingler | закрепить / открепить |
| sensitive item | élément sensible | конфиденциальный элемент |
| passcode | code d’accès | код-пароль |
| sync passphrase | phrase secrète de synchronisation | парольная фраза синхронизации |
| settings | Réglages (Apple), Paramètres | Настройки, Параметры (Windows) |

To add a language: add it to the Apple catalogs in Xcode and to `knownRegions` via an
`InfoPlist.strings`; add `values-xx/strings.xml` and the code to `localeFilters` in
`app/build.gradle.kts`; add `Strings/xx/Resources.resw` (the Windows tests then check it); add
`po/xx.po` (template: `xgettext` command in `apps/linux/src/i18n.rs`), register it in `CATALOGS`
and its plural rule in `plural_index`.

## Research notes

* **Clipboard managers people praise** (Paste, Maccy, Raycast clipboard, Ditto, CopyQ, Windows
  clipboard history, KDE Klipper, GNOME extensions like Clipboard Indicator) converge on: global
  shortcut → instant search → Enter. Paste popularised the bottom strip of visual cards; Maccy and
  Win+V show that speed and keyboard flow matter more than features.
* **Common complaints** this design avoids: noisy onboarding and permission walls, losing focus
  so paste goes nowhere, secrets in plain view during screen sharing, heavy Electron footprints,
  cloud accounts for sync, and no way in on mobile.
* **Platform guidelines** followed: Apple HIG (panels, menu bar extras, Liquid Glass, privacy
  prompts on first use), Material 3 (adaptive grids, chips, edge-to-edge, predictive back),
  Fluent 2 (Acrylic for transient surfaces, Mica for windows), GNOME HIG (Adwaita preferences,
  toasts, no tray dependency).
