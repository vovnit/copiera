//! # Copiera core
//!
//! Platform-independent heart of Copiera, shared by the iOS, Android, macOS, Windows and
//! Linux apps. Platform shells only do what must be native: read/write the system
//! clipboard, register hotkeys, draw the UI and talk to OS keystores. Everything else —
//! classification, sensitive-data detection, storage, search, retention, the vault and
//! end-to-end encrypted sync — lives here and is covered by tests.
//!
//! Shells use it through the `copiera-api` crate (UniFFI bindings for Swift, Kotlin and C#;
//! a plain Rust dependency for the GTK app).

pub mod blobs;
pub mod classify;
pub mod clock;
pub mod crypto;
mod engine;
pub mod error;
pub mod model;
pub mod secrets;
pub mod sensitive;
pub mod settings;
pub mod snippet;
pub mod store;
pub mod sync;
pub mod vault;

pub use engine::{
    Engine, EngineConfig, MAX_TEXT_BYTES, MaintenanceReport, SnippetDraft, VaultState, VaultStatus, file_display_name,
};
pub use error::{Error, Invalid, Result};
