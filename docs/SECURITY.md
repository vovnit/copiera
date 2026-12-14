# Security and privacy

A clipboard manager sees passwords, one-time codes, card numbers and private keys. Copiera's
rules: **keep less, mask by default, encrypt what must be kept, never log content, and let the
operating system guard the keys.**

## Threat model

| Threat | Mitigation |
|---|---|
| Someone glances at the screen or a screen share while the panel is open | Sensitive items show a mask (`•••• •••• ••••`) and a hint (`•••• 4242`, `20 characters`), never the content. |
| Someone with the unlocked device opens the history | Sensitive items are sealed by the vault; revealing or copying them needs the passcode (or biometrics). Auto-lock after inactivity (default 5 min). |
| Theft of the database file (backup, malware reading the app's files, disk image) | Sealed items are XChaCha20-Poly1305 ciphertext; the decryption key exists only wrapped by the passcode (Argon2id) and optionally by a hardware-bound device key. The database is excluded from cloud backups (Android `allowBackup=false`, data-extraction rules). |
| Passcode guessing in the app | Exponential back-off persisted in the database: 5 failures → 30 s, then 1, 5, 15, 60 min. |
| Offline passcode guessing on a stolen database | Argon2id with 64 MiB memory and 3 passes per guess. A 6-character minimum is the floor; the UI encourages longer passcodes. This is the residual risk accepted for a passcode the user types often. |
| The sync server (WebDAV host, iCloud) or anyone on the network | Everything uploaded is encrypted on the device with a key derived from the sync passphrase. The server sees opaque files, their sizes and timestamps. Sensitive items are *additionally* sealed by the vault, so the sync passphrase alone does not reveal them. |
| Password managers and banking apps putting secrets on the clipboard | Content marked concealed/transient by the source (`org.nspasteboard.ConcealedType`, `ExcludeClipboardContentFromMonitorProcessing`, `x-kde-passwordManagerHint`, `ClipDescription.EXTRA_IS_SENSITIVE`) is not saved by default. Known password-manager apps are excluded by app id. |
| Logs and crash reports | The core never logs clipboard content, previews, passcodes or keys; only ids, counts and error kinds. |
| Memory disclosure after locking | Keys and passcode-derived material are `Zeroizing` buffers, wiped on drop and on lock. |

Out of scope: malware running as the same user with debugger or accessibility access (it can read
the clipboard directly), and a compromised OS.

## Sensitive-content detection

`crates/core/src/sensitive.rs` runs on every text capture (unless turned off):

* payment cards — 13–19 digits, Luhn check and known issuer prefixes;
* IBANs — country length table and mod-97 check;
* PEM/OpenSSH private keys;
* API tokens with well-known prefixes or shapes (AWS, GitHub, GitLab, Slack, Stripe, Google,
  OpenAI, Anthropic, …) and JWTs;
* credentials — `user:password@` in URLs, `PASSWORD=…`/`api_key: …` lines;
* generated passwords — a conservative heuristic (length, character classes, no spaces, entropy)
  tuned to avoid flagging words, identifiers and hashes.

Users can mark or unmark any text item as sensitive. Detection never stores a hash of the
secret: de-duplication is skipped for sensitive items.

## The vault

```
passcode ──Argon2id(salt, 64 MiB, t=3)──▶ wrap key ──XChaCha20-Poly1305──▶ wrapped secret key
                                                                              (vault header)
X25519 key pair:  public key (clear)  ──seal──▶ sensitive item payloads
                  secret key (wrapped) ──open──▶ reveal / copy / paste
```

* **Capturing never needs the passcode.** New sensitive items are sealed to the public key
  (ephemeral X25519 + XChaCha20-Poly1305, the item id as associated data), so the vault can stay
  locked while you keep copying.
* **The passcode is never stored**, not even hashed: a wrong passcode simply fails to unwrap.
* **Changing the passcode** re-wraps the same secret key; items are not re-encrypted.
* **Forgetting the passcode** (reset) deletes the sealed items, everywhere, and removes the vault.
  There is deliberately no recovery path.
* **The vault header is synced**, so one passcode works on every device.
* **Without a vault**, detected items are masked in the UI but kept in clear for a limited time
  (default 60 min, configurable), then deleted. Setting up a passcode seals everything kept so far.

### Biometric / device unlock

The shell may enable *device unlock*: the core wraps the vault secret key with a random 32-byte
device key, and the shell stores that device key in hardware-backed storage that requires user
presence:

| Platform | Storage | Gate |
|---|---|---|
| macOS, iOS | Keychain item with `.biometryCurrentSet` access control, `ThisDeviceOnly` | Touch ID / Face ID / Optic ID |
| Android | Keystore AES-GCM key, `setUserAuthenticationRequired`, invalidated by new enrollment; decrypted inside `BiometricPrompt` with a `CryptoObject` | Class 3 (strong) biometrics |
| Windows | Windows Hello (`KeyCredentialManager`) signature-derived key, stored with DPAPI | Windows Hello |
| Linux | Not offered: Secret Service has no presence gate, so it would amount to storing the key in clear for the session | — |

The device-wrapped copy is device-local, never synced. Adding a fingerprint or face invalidates it
(`DeviceKeyInvalid`), after which the passcode is required and biometrics must be re-enabled.

## Secrets kept by the shells

The core never writes secrets to its own database. Through the `SecretStore` callback each shell
keeps them in the OS store:

| Secret | Purpose | Apple | Android | Windows | Linux |
|---|---|---|---|---|---|
| `sync.key` | 32-byte end-to-end sync key | Keychain, synchronizable (iCloud Keychain) | Keystore-encrypted prefs | DPAPI (user scope) | Secret Service (libsecret) |
| `sync.webdav.password` | WebDAV login | Keychain | Keystore-encrypted prefs | DPAPI | Secret Service |
| device key | biometric unlock | Keychain + biometry ACL | Keystore + BiometricPrompt | Windows Hello | — |

Because the sync key is a synchronizable Keychain item, a second Apple device on the same iCloud
account joins sync without typing the passphrase.

## What Copiera writes back to the clipboard

When copying a sensitive item back, shells mark it so other clipboard tools and the OS skip it:

* macOS/iOS — `org.nspasteboard.ConcealedType`; on iOS also `localOnly` (no Universal Clipboard)
  and a 2-minute expiration;
* Android — `ClipDescription.EXTRA_IS_SENSITIVE` (hides the preview in the system copy toast);
* Windows — `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`,
  `CanUploadToCloudClipboard = 0`;
* Linux — `x-kde-passwordManagerHint: secret`.

Copiera also ignores its own writes, so pasting an item doesn't create a duplicate.

## Platform hardening

* **macOS** — App Sandbox (network client, user-selected read-only files, app group, iCloud);
  respects the macOS paste-privacy setting and stops reading when it is set to *Ask* or *Deny*.
* **iOS** — reads only in the foreground; uses the system Paste button when the user hasn't
  granted silent access. Database outside the App Group.
* **Android** — no background clipboard access is attempted; `allowBackup=false`; window excluded
  from recents screenshots (13+); `FLAG_SECURE` on dialogs that show secrets.
* **Windows** — MSIX package identity; the panel window is excluded from screen capture
  (`WDA_EXCLUDEFROMCAPTURE`) while a sensitive item is revealed.
* **Linux** — Flatpak with only the sockets it needs (Wayland, X11 for XWayland clipboard
  monitoring, network for WebDAV); secrets via the Secret Service portal-compatible libsecret.

## Cryptography summary

| Purpose | Primitive | Crate |
|---|---|---|
| Passcode / passphrase → key | Argon2id (m=64 MiB, t=3, p=1), 16-byte random salt | `argon2` |
| Symmetric encryption | XChaCha20-Poly1305, random 192-bit nonce, domain-separated AAD | `chacha20poly1305` |
| Sealing sensitive items | X25519 ephemeral-static ECDH → HKDF-SHA256 → XChaCha20-Poly1305 | `x25519-dalek`, `hkdf` |
| Content hashes (dedup, blob names) | SHA-256 | `sha2` |
| Randomness | OS CSPRNG | `getrandom` |

All primitives come from audited, widely used RustCrypto/dalek crates; Copiera implements no
cryptographic algorithm itself.

## Reporting a vulnerability

Please report security issues privately through GitHub's *Report a vulnerability* (Security
Advisories) on this repository rather than in a public issue.
