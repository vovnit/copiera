# Copiera for Android

Jetpack Compose app over the shared Rust core.

```
core/   Android library: UniFFI Kotlin bindings + libcopiera_api.so, both built from the
        Cargo workspace by Gradle tasks (generateBindings, buildRustLibraries)
app/    the app
  CopieraApp          owns the engine (one per process)
  data/               Keystore secret store, clipboard access, biometric unlock, engine events
  capture/            share target, “Save to Copiera” text action, Quick Settings tile
  sync/               WorkManager job: maintenance + WebDAV sync every 30 min on a network
  ui/                 history grid, snippets, settings, unlock dialog
```

## Build

Requires JDK 21, the Android SDK (platform 37), the NDK, Rust and
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk):

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk
cd apps/android
./gradlew :app:assembleDebug          # or open the folder in Android Studio
```

Gradle regenerates the Kotlin bindings and the native libraries whenever the Rust sources
change, so the Kotlin API always matches the Rust one.

## Strings

`app/src/main/res/values/strings.xml` (English) with `values-fr` and `values-ru`. The languages in
`localeFilters` (`app/build.gradle.kts`) become the generated locale config, so Android 13+ offers
them in the per-app language setting. Lint fails on a missing translation. See
[Localization](../../docs/UX.md#localization).

## Platform notes

**Clipboard access.** Since Android 10 only the focused app (or the default keyboard) can read
the clipboard, and nothing can watch it in the background. Copiera therefore saves the clipboard
whenever its window gains focus, and offers three ways in from elsewhere, all handled by the
invisible `CaptureActivity`:

- **Share** → Copiera (text and images);
- **Save to Copiera** in the text selection menu (`PROCESS_TEXT`);
- the **Save clipboard** Quick Settings tile, which focuses the capture activity for a moment so it
  can read the clipboard. Android 13+ lets the app offer to add the tile in place.

Content that apps flag with `ClipDescription.EXTRA_IS_SENSITIVE` (password managers, banking apps)
is treated as concealed and skipped by default. Items Copiera copies back that are sensitive carry
the same flag, so the system hides their preview. Android 13+ shows its own “Copied” confirmation,
so the app only shows a snackbar on older versions.

**Secrets.** The secret store keeps values encrypted with an AES-GCM key in the Android Keystore.
Biometric unlock wraps the vault's device key with a second Keystore key that requires
`BIOMETRIC_STRONG` per use and is invalidated when biometrics change; the decrypt runs through a
`BiometricPrompt` `CryptoObject`, so the key is useless without a real authentication.

**Privacy.** `allowBackup="false"` and data-extraction rules keep history out of cloud backups and
device transfers. The window is excluded from recent-apps screenshots on Android 13+, and dialogs that
show secrets set `FLAG_SECURE`.

**Sync.** WebDAV only: iCloud is not available on Android, and plain folders would need the
Storage Access Framework, which doesn't fit the core's file-path transport.
