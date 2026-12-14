# Flatpak

```sh
# Once: vendor crates for the offline Flatpak build (re-run when Cargo.lock changes)
pipx run flatpak-cargo-generator ../../../Cargo.lock -o cargo-sources.json
flatpak-builder --user --install --force-clean build-dir io.github.vovnit.Copiera.json
flatpak run io.github.vovnit.Copiera
```

Why `--socket=x11` and not `fallback-x11`: on GNOME and KDE Wayland sessions an app that is not
focused cannot see clipboard changes. Copiera watches the clipboard through XWayland's selection
bridge instead, so it needs the X11 socket even on Wayland. The window itself still uses Wayland.

Secrets go through the Secret portal (libsecret does this automatically inside the sandbox), the
global shortcut through the GlobalShortcuts portal, and "Launch at Login" through the Background
portal. A sync folder is granted through the file chooser portal.
