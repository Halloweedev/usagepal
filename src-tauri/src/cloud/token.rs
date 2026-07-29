//! The device token, in the macOS Keychain.
//!
//! ## The one rule
//!
//! **Nothing in this module is a `#[tauri::command]`, and nothing above it may
//! return the token to the webview.** The credential is read by Rust, spent on
//! an outbound HTTPS request, and dropped. `openrouter_key.rs` already holds
//! this line — its `key_status` command returns booleans and never the key — and
//! the reasoning is the same here, only stronger: this token has full read and
//! write access to a cloud account.
//!
//! ## Why an `Entry` is held rather than rebuilt
//!
//! `keyring::Entry` is a handle to a `(service, account)` pair, not an open
//! resource, so holding one costs nothing and saves rebuilding it per call. It
//! also happens to be what makes this module testable: keyring's mock store is
//! `CredentialPersistence::EntryOnly`, meaning the value lives in the `Entry`
//! itself, so a store-then-read across two freshly built entries would not
//! round-trip under test even though it does against the real Keychain.
//!
//! This does NOT cache the token. Every `read` goes to the Keychain, which is
//! what lets a sign-out take effect on the very next request rather than at the
//! next launch.

use keyring::{Entry, Error as KeyringError};

/// Spec §5.2. Changing either of these strands every already-signed-in user on
/// a credential the app can no longer find.
pub const SERVICE: &str = "app.usagepal.cloud";
pub const ACCOUNT: &str = "device-token";

pub struct TokenStore {
    entry: Entry,
}

impl TokenStore {
    /// `service` is a parameter purely so tests can work in their own namespace;
    /// production always goes through [`device_token_store`].
    pub fn new(service: &str) -> Result<Self, String> {
        Entry::new(service, ACCOUNT)
            .map(|entry| Self { entry })
            .map_err(|error| format!("failed to open keychain entry: {error}"))
    }

    pub fn store(&self, token: &str) -> Result<(), String> {
        self.entry
            .set_password(token)
            .map_err(|error| format!("failed to write device token: {error}"))
    }

    /// `Ok(None)` for a missing entry, which is the ordinary signed-out state
    /// and emphatically not an error. Collapsing it into `Err` would make every
    /// caller treat "not signed in" as "something broke".
    pub fn read(&self) -> Result<Option<String>, String> {
        match self.entry.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(error) => Err(format!("failed to read device token: {error}")),
        }
    }

    /// Idempotent: clearing a store that holds nothing succeeds.
    ///
    /// Sign-out calls this, and sign-out must never fail in a way that leaves
    /// the user unable to sign out. `NoEntry` means the desired end state is
    /// already true.
    pub fn clear(&self) -> Result<(), String> {
        match self.entry.delete_credential() {
            Ok(()) => Ok(()),
            Err(KeyringError::NoEntry) => Ok(()),
            Err(error) => Err(format!("failed to clear device token: {error}")),
        }
    }

    /// Whether a credential is present. A Keychain failure reads as "no token"
    /// rather than propagating, because every caller of this asks in order to
    /// render a signed-in/signed-out state and neither has anything better to
    /// do with an error.
    pub fn has(&self) -> bool {
        matches!(self.read(), Ok(Some(_)))
    }
}

/// The production store.
pub fn device_token_store() -> Result<TokenStore, String> {
    TokenStore::new(SERVICE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Once;

    /// Point keyring at its in-memory mock for the whole test process.
    ///
    /// Without this the suite would read and write the developer's REAL login
    /// keychain — which prompts for authorisation, can hang a test run behind a
    /// modal, and would leave `app.usagepal.cloud` entries behind on the machine
    /// of anyone who ran `cargo test`. It also means these tests pass in CI,
    /// where there is no keychain to talk to at all.
    fn use_mock_keychain() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
        });
    }

    fn store(name: &str) -> TokenStore {
        use_mock_keychain();
        TokenStore::new(name).expect("mock entry")
    }

    #[test]
    fn round_trips_a_token() {
        let s = store("usagepal-test-roundtrip");
        s.store("tok_abc").unwrap();
        assert_eq!(s.read().unwrap().as_deref(), Some("tok_abc"));
        assert!(s.has());
    }

    #[test]
    fn a_missing_entry_reads_as_none_not_an_error() {
        // The signed-out state. If this ever became an Err, the sidebar would
        // show a failure to someone who has simply never signed in.
        let s = store("usagepal-test-missing");
        assert_eq!(s.read().unwrap(), None);
        assert!(!s.has());
    }

    #[test]
    fn clear_removes_the_entry_rather_than_blanking_it() {
        let s = store("usagepal-test-clear");
        s.store("tok_abc").unwrap();
        s.clear().unwrap();
        assert_eq!(
            s.read().unwrap(),
            None,
            "a cleared store must be indistinguishable from one never written"
        );
    }

    #[test]
    fn clear_is_idempotent() {
        // Sign-out must not fail just because there was nothing to sign out of.
        let s = store("usagepal-test-idempotent");
        s.clear().unwrap();
        s.clear().unwrap();
    }

    #[test]
    fn overwriting_replaces_rather_than_appends() {
        // Re-pairing writes a fresh token over the old one; the stale credential
        // must not survive to be sent on a later request.
        let s = store("usagepal-test-overwrite");
        s.store("tok_old").unwrap();
        s.store("tok_new").unwrap();
        assert_eq!(s.read().unwrap().as_deref(), Some("tok_new"));
    }

    #[test]
    fn the_production_service_and_account_are_the_documented_ones() {
        // Spec §5.2. Pinned because changing either silently orphans every
        // existing user's credential.
        assert_eq!(SERVICE, "app.usagepal.cloud");
        assert_eq!(ACCOUNT, "device-token");
    }
}
