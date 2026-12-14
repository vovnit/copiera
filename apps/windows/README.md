# Copiera for Windows

WinUI 3 (Windows App SDK) app over the shared Rust core. It lives in the notification area:
**Ctrl+Shift+V** or a click on the icon opens the panel at the bottom of the screen; launching
Copiera again opens Settings.

```
Copiera.Core/                C# bindings to the Rust core (generated) + native library loader
Copiera.Presentation/        view models and the ports they need (IShell, IDeviceUnlock, …);
                             no UI framework, so it builds and is tested on any OS
Copiera.Presentation.Tests/  xUnit v3 tests against the real core
Copiera.Platform/            Win32/WinRT adapters: clipboard monitor and writer, hotkey, paste,
                             tray icon, DPAPI secrets, Windows Hello, launch at login (CsWin32)
Copiera/                     WinUI app: panel window, settings window, dialogs, strings (resw)
```

## Build

Requires Windows 10 1809+ for running, Visual Studio 2026 with the WinUI application
development workload (or the .NET 10 SDK), and Rust (`rustup`).

```powershell
cargo install --locked uniffi-bindgen-cs --git https://github.com/NordSecurity/uniffi-bindgen-cs --tag v0.12.1+v0.32.2
scripts/build-windows.ps1                       # Rust → copiera_api.dll + C# bindings
dotnet test --project apps/windows/Copiera.Presentation.Tests
dotnet build apps/windows/Copiera/Copiera.csproj -p:Platform=x64
```

Open `Copiera.slnx` in Visual Studio and run the `Copiera` project (packaged, MSIX). The view
models and their tests also build on Linux and macOS: `scripts/gen-bindings.sh csharp` produces the
bindings and the host library, then `dotnet test --project apps/windows/Copiera.Presentation.Tests`.

## Strings

`Copiera/Strings/{en-US,fr,ru}/Resources.resw`. View models get text through `ILocalizer`
(`Get`, `Format`, `Plural`). Counts use one key per CLDR plural form (`Items_One`, `Items_Few`,
`Items_Many`, `Items_Other`); `Plural` picks the form for the UI language and falls back to
`_Other`. `LocalizationTests` fails when a translation lacks a key, a placeholder or a plural form
that English has. See [Localization](../../docs/UX.md#localization).

## Platform notes

**Capture.** `AddClipboardFormatListener` delivers `WM_CLIPBOARDUPDATE`; Copiera waits 60 ms for
the owner to finish writing, skips its own writes (by clipboard owner process) and ignored apps,
then reads text, HTML, images and files through `Windows.ApplicationModel.DataTransfer`. Content
carrying `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`,
`CanUploadToCloudClipboard` or `Clipboard Viewer Ignore` is treated as private and, with the
default setting, never read.

**Writing back.** Sensitive items are written with `IsAllowedInHistory = false` and
`IsRoamable = false` plus the exclude-from-monitors marker, so neither Windows clipboard history,
cloud clipboard nor other clipboard managers keep them. They are not flushed, so they leave the
clipboard when Copiera quits.

**Pasting.** The panel remembers the window that was in front, gives it focus back and sends
Ctrl+V with `SendInput`, first releasing Shift or Alt if they are still held. Windows does not let
a normal app type into apps running as administrator.

**Shortcut.** `RegisterHotKey` (no keyboard hook). Ctrl+Shift+V is also "paste as plain text" in
some apps; while Copiera runs it opens the panel instead, so choose another shortcut in Settings if
you rely on that. Win+V stays with Windows clipboard history.

**Secrets.** Engine secrets (database key, sync keys, WebDAV password) are encrypted with DPAPI for
the current user. Windows Hello unlock signs a fixed challenge with a Hello key and uses the hash
of the signature to wrap the vault's device key (see `docs/SECURITY.md`). The panel is excluded
from screen capture while a sensitive item is shown.

**Starting with Windows.** A packaged `StartupTask` (also visible in Settings › Apps › Startup), or
the per-user Run key when unpackaged.
