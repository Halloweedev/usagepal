//! Installation identity — the id that tells the server "this Mac again".
//!
//! ## Why this exists at all
//!
//! `device_id` is part of the backend's `daily_aggregates` primary key, so each
//! installation owns its own rows and an account's total is a SUM across them.
//! That only works if a machine keeps the same `devices` row across sign-outs.
//! It does not do so on its own: a `devices` row is created per *pairing*, and
//! signing out deletes the local token, so signing back in presents no bearer
//! and looks exactly like a brand new Mac. Without a stable id the server would
//! insert a second row, the app's routine last-7-days re-send would land under
//! both ids, and every read path that sums across devices would count that
//! machine's history twice.
//!
//! ## Where it lives, and why not the Keychain
//!
//! The settings store, beside every other preference — **not** next to the
//! device token. Sign-out clears the Keychain entry, and an installation id
//! that vanished on sign-out would defeat its only purpose.
//!
//! It is not a secret. It identifies an installation, not a person, and grants
//! nothing on its own: presenting one gets you a `devices` row lookup, never
//! access to an account.
//!
//! Deliberately **not** derived from hardware. A client that sends none simply
//! gets a new row, which is the safe direction to be wrong in — guessing that
//! two machines are the same one merges them and destroys usage.

use tauri_plugin_store::StoreExt;
use uuid::Uuid;

/// Same store every other preference uses.
const STORE: &str = crate::onboarding::SETTINGS_STORE;
pub const INSTALLATION_ID_KEY: &str = "cloud.installationId";

/// The server's bound, from `isInstallationId` in the backend's
/// `src/lib/devices.ts`. Sending anything outside it is a flat 400 on
/// `/api/anon` and `/api/pair/exchange`, so it is checked here rather than
/// discovered in a failed pairing.
const MIN_LEN: usize = 8;
const MAX_LEN: usize = 128;

pub fn is_valid_installation_id(value: &str) -> bool {
    (MIN_LEN..=MAX_LEN).contains(&value.len())
}

/// A freshly minted id. A v4 UUID is 36 characters, comfortably inside the
/// server's 8..=128 window.
pub fn new_installation_id() -> String {
    Uuid::new_v4().to_string()
}

/// Read a stored id back, rejecting anything the server would refuse.
///
/// Returns `None` for missing, wrong-typed, and out-of-range values alike —
/// every one of them means "mint a fresh id". Validating on the way OUT as well
/// as in matters because `settings.json` is a plain file a user can edit, and a
/// truncated id there would otherwise turn into a 400 on every pairing attempt
/// with nothing in the UI to explain it.
pub fn installation_id_from_value(value: Option<&serde_json::Value>) -> Option<String> {
    let found = value?.as_str()?;
    is_valid_installation_id(found).then(|| found.to_string())
}

/// This installation's id, minting and persisting one on first use.
///
/// Thin on purpose — the decision it makes lives in `installation_id_from_value`
/// so it can be tested without an `AppHandle`, exactly as `onboarding.rs` splits
/// `onboarding_completed_from_value` out of `is_onboarding_completed`.
pub fn installation_id(app_handle: &tauri::AppHandle) -> Option<String> {
    let store = match app_handle.store(STORE) {
        Ok(store) => store,
        Err(error) => {
            // Not fatal. A missing installation id costs this Mac its row reuse,
            // which the server handles by inserting a new row; failing the whole
            // sign-in over it would be the larger harm.
            log::warn!("failed to open settings store for installation id: {error}");
            return None;
        }
    };

    if let Some(existing) = installation_id_from_value(store.get(INSTALLATION_ID_KEY).as_ref()) {
        return Some(existing);
    }

    let minted = new_installation_id();
    store.set(INSTALLATION_ID_KEY, serde_json::json!(minted));
    if let Err(error) = store.save() {
        // Returned anyway: it is valid for this run, and the alternative is
        // refusing to pair. The cost of the unsaved case is one extra `devices`
        // row next launch, not a broken sign-in.
        log::warn!("failed to persist installation id: {error}");
    }
    Some(minted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_id_is_returned_unchanged() {
        // Stability IS the property. If this ever returns something new for an
        // id already on disk, a signed-out-and-back-in Mac becomes a second
        // device and its whole history is counted twice.
        let stored = serde_json::json!("11111111-2222-3333-4444-555555555555");
        assert_eq!(
            installation_id_from_value(Some(&stored)).as_deref(),
            Some("11111111-2222-3333-4444-555555555555")
        );
    }

    #[test]
    fn a_fresh_install_has_nothing_to_return() {
        assert_eq!(installation_id_from_value(None), None);
    }

    #[test]
    fn values_the_server_would_refuse_are_treated_as_absent() {
        // Each of these is a 400 from the backend if it ever reached the wire.
        for bad in [
            serde_json::json!("short"),            // under 8
            serde_json::json!("x".repeat(129)),    // over 128
            serde_json::json!(""),                 // empty
            serde_json::json!(12345678),           // not a string
            serde_json::json!(true),
            serde_json::json!(null),
        ] {
            assert_eq!(
                installation_id_from_value(Some(&bad)),
                None,
                "{bad:?} should be rejected so a fresh id is minted"
            );
        }
    }

    #[test]
    fn a_minted_id_satisfies_the_servers_bound() {
        let id = new_installation_id();
        assert!(
            is_valid_installation_id(&id),
            "minted id {id:?} is outside the server's 8..=128 window"
        );
        // Round-trips through the same validation the read path applies.
        assert_eq!(
            installation_id_from_value(Some(&serde_json::json!(id))).as_deref(),
            Some(id.as_str())
        );
    }

    #[test]
    fn minted_ids_are_distinct_between_installations() {
        assert_ne!(new_installation_id(), new_installation_id());
    }
}
