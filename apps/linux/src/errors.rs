//! Messages for the user from core errors.

use copiera_api::{CopieraError, InputProblem};

use crate::i18n::{tr, trn};

pub fn describe(e: &CopieraError) -> String {
    match e {
        CopieraError::NotFound => tr("This item no longer exists").into(),
        CopieraError::InvalidInput { problem } => describe_input(problem),
        CopieraError::VaultNotSetUp => tr("Set up a passcode first").into(),
        CopieraError::VaultLocked => tr("Unlock sensitive items first").into(),
        CopieraError::WrongPasscode { retry_after_secs: 0 } => tr("Wrong passcode").into(),
        CopieraError::WrongPasscode { retry_after_secs: s } | CopieraError::RateLimited { retry_after_secs: s } => {
            trn("Too many attempts. Try again in {n} second.", "Too many attempts. Try again in {n} seconds.", *s)
        }
        CopieraError::WeakPasscode { .. } => tr("Use at least 6 characters").into(),
        CopieraError::SyncNotConfigured => tr("Sync is off").into(),
        CopieraError::SyncPassphraseRequired => tr("Enter your sync passphrase to continue").into(),
        CopieraError::WrongSyncPassphrase => tr("Wrong sync passphrase").into(),
        CopieraError::Network { reason } => tr("Couldn’t reach the server: {reason}").replace("{reason}", reason),
        CopieraError::DeviceKeyInvalid => tr("Quick unlock was reset. Use your passcode.").into(),
        CopieraError::Internal { reason } => reason.clone(),
    }
}

fn describe_input(problem: &InputProblem) -> String {
    match problem {
        InputProblem::Shortcut => tr("Use Ctrl, Alt or Super with a key").into(),
        InputProblem::NotText => tr("Only text items can do this").into(),
        InputProblem::VaultAlreadySetUp => tr("A passcode is already set up").into(),
        InputProblem::EmptySnippet => tr("Enter the snippet text").into(),
        InputProblem::KeywordHasSpaces => tr("Keywords can’t contain spaces").into(),
        InputProblem::KeywordTaken { keyword, snippet } => tr("The keyword “{keyword}” is already used by “{snippet}”")
            .replace("{keyword}", keyword)
            .replace("{snippet}", snippet),
        InputProblem::WebDavUrl => tr("Enter a server address that starts with https://").into(),
        InputProblem::UnsafePath => tr("The synced data is damaged").into(),
        InputProblem::SecretStore => tr("The keyring couldn’t store the secret").into(),
    }
}
