//! What the account UI shows, and the preferences behind it.
//!
//! ## Nothing here carries the token
//!
//! [`CloudStatus`] is the whole of what crosses into the webview. It has no
//! field that holds a credential and must never gain one — the front end needs
//! to know *whether* the app is signed in and as whom, never *with what*.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_plugin_store::StoreExt;

use crate::cloud::api::{CloudError, Me};

const STORE: &str = crate::onboarding::SETTINGS_STORE;
/// Whether the user wants their usage uploaded. Separate from "is there a
/// token": someone can stay signed in with sync switched off.
pub const CLOUD_ENABLED_KEY: &str = "cloud.enabled";
pub const LAST_SYNC_AT_KEY: &str = "cloud.lastSuccessfulSyncAt";

/// Spec §6.5. One of these is on the sidebar dot and in Settings → Cloud.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CloudConnection {
    /// No account, or sync switched off. The app is fully functional.
    LocalOnly,
    /// Signed in and syncing is on, but nothing has been uploaded yet.
    CloudOn,
    Syncing,
    Synced,
    /// The last attempt could not reach the server.
    Offline,
    /// The last attempt reached the server and was refused for a reason that
    /// is not one of the two below.
    SyncFailed,
    /// There is no usable credential. The user must sign in again.
    SignInRequired,
    /// The credential is fine; the ACCOUNT is not in the private test. Note
    /// that this never costs the user their token.
    CloudAccessNotEnabled,
}

/// Everything the front end renders, and nothing more.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CloudStatus {
    pub state: CloudConnection,
    /// Whether the user has opted into uploading. Distinct from `state`, which
    /// folds in whether it is currently working.
    pub sync_enabled: bool,
    pub signed_in: bool,
    pub username: Option<String>,
    pub display_name: Option<String>,
    /// A `data:` URI, never a remote URL — the app's CSP is
    /// `img-src 'self' data: blob:`, so an `https://` avatar would not render.
    /// `None` means the front end draws the generated pixel avatar.
    pub avatar: Option<String>,
    /// Seeds the generated pixel avatar. The account id, not the username, so
    /// the avatar survives a rename and a claim.
    pub avatar_seed: Option<String>,
    pub is_private: bool,
    /// Milliseconds since the epoch, as `f64` because specta refuses to export
    /// 64-bit integers across the IPC boundary (they lose precision in JS).
    /// A millisecond epoch is far inside `f64`'s exact-integer range, so the
    /// conversion is lossless until the year 287396.
    pub last_sync_at: Option<f64>,
    /// A sentence the user can act on, already phrased for display.
    pub message: Option<String>,
}

/// The inputs the state is derived from, gathered in one place so the decision
/// itself stays a pure function.
#[derive(Debug, Clone, Default)]
pub struct StatusInputs {
    pub has_token: bool,
    pub sync_enabled: bool,
    pub syncing: bool,
    pub cloud_access_enabled: bool,
    pub last_sync_at: Option<i64>,
    pub last_error: Option<CloudError>,
}

/// Decide which of the eight states applies.
///
/// Order matters here and is the substance of the function:
///
/// 1. No credential at all comes first — there is nothing else to say.
/// 2. A refused ACCOUNT outranks any sync outcome, because every sync will fail
///    the same way until an operator enables it, and "Sync failed" would send
///    the user looking for a problem on their end.
/// 3. Sync switched off outranks sync results for the same reason: stale
///    results describe a thing that is no longer running.
pub fn derive(inputs: &StatusInputs) -> CloudConnection {
    if !inputs.has_token {
        // Wanting sync without a credential is the one case that needs the
        // user to act; wanting neither is simply the local app.
        return if inputs.sync_enabled {
            CloudConnection::SignInRequired
        } else {
            CloudConnection::LocalOnly
        };
    }

    // A dead token beats everything below: nothing else can succeed.
    if matches!(inputs.last_error, Some(CloudError::Unauthorized)) {
        return CloudConnection::SignInRequired;
    }

    if !inputs.cloud_access_enabled {
        return CloudConnection::CloudAccessNotEnabled;
    }

    if !inputs.sync_enabled {
        return CloudConnection::LocalOnly;
    }

    if inputs.syncing {
        return CloudConnection::Syncing;
    }

    match &inputs.last_error {
        // Distinguished from SyncFailed so the UI can say "we'll try again"
        // rather than implying the user did something wrong.
        Some(CloudError::Network(_)) => CloudConnection::Offline,
        Some(CloudError::CloudAccessDisabled) => CloudConnection::CloudAccessNotEnabled,
        Some(_) => CloudConnection::SyncFailed,
        None => {
            if inputs.last_sync_at.is_some() {
                CloudConnection::Synced
            } else {
                CloudConnection::CloudOn
            }
        }
    }
}

/// The sentence shown under the state.
pub fn message_for(state: CloudConnection, error: Option<&CloudError>) -> Option<String> {
    match state {
        CloudConnection::CloudAccessNotEnabled => Some(
            "UsagePal Cloud is in a private test. You're signed in, but this account \
             hasn't been enabled for syncing yet."
                .into(),
        ),
        CloudConnection::SignInRequired => {
            Some("Sign in again to keep syncing. Your local tracking is unaffected.".into())
        }
        CloudConnection::Offline => {
            Some("Can't reach UsagePal Cloud. Your usage is still being tracked locally.".into())
        }
        CloudConnection::SyncFailed => Some(match error {
            Some(e) => format!("Last sync didn't go through: {e}"),
            None => "Last sync didn't go through.".into(),
        }),
        _ => None,
    }
}

/// Build the payload the front end receives.
pub fn build(inputs: &StatusInputs, me: Option<&Me>, seed: Option<&str>, avatar: Option<String>) -> CloudStatus {
    let state = derive(inputs);
    CloudStatus {
        state,
        sync_enabled: inputs.sync_enabled,
        signed_in: inputs.has_token,
        username: me.and_then(|m| m.username.clone()),
        display_name: me.and_then(|m| m.display_name.clone()),
        avatar,
        avatar_seed: seed.map(str::to_string),
        is_private: me.map(|m| m.is_private).unwrap_or(true),
        // The account-wide value from /api/me when we have it, falling back to
        // what this device last managed on its own.
        last_sync_at: me.and_then(|m| m.last_sync_at).or(inputs.last_sync_at).map(|ms| ms as f64),
        message: message_for(state, inputs.last_error.as_ref()),
    }
}

// ── Preferences ─────────────────────────────────────────────────────────────

/// Whether the user has opted into uploading.
///
/// Defaults to **false**. The onboarding step's checkbox defaults to on, but
/// that is a choice the user is shown and can untick; an install that never saw
/// the step must not start uploading on its own.
pub fn sync_enabled(app: &tauri::AppHandle) -> bool {
    app.store(STORE)
        .ok()
        .and_then(|s| s.get(CLOUD_ENABLED_KEY))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub fn set_sync_enabled(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let store = app
        .store(STORE)
        .map_err(|e| format!("failed to open settings store: {e}"))?;
    store.set(CLOUD_ENABLED_KEY, serde_json::json!(enabled));
    store
        .save()
        .map_err(|e| format!("failed to save cloud preference: {e}"))
}

pub fn last_sync_at(app: &tauri::AppHandle) -> Option<i64> {
    app.store(STORE)
        .ok()
        .and_then(|s| s.get(LAST_SYNC_AT_KEY))
        .and_then(|v| v.as_i64())
}

pub fn set_last_sync_at(app: &tauri::AppHandle, at: i64) {
    if let Ok(store) = app.store(STORE) {
        store.set(LAST_SYNC_AT_KEY, serde_json::json!(at));
        if let Err(error) = store.save() {
            log::warn!("failed to save last sync time: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> StatusInputs {
        StatusInputs {
            has_token: true,
            sync_enabled: true,
            cloud_access_enabled: true,
            ..Default::default()
        }
    }

    #[test]
    fn no_account_and_no_interest_is_simply_the_local_app() {
        let i = StatusInputs::default();
        assert_eq!(derive(&i), CloudConnection::LocalOnly);
    }

    #[test]
    fn wanting_sync_without_a_credential_asks_for_a_sign_in() {
        let i = StatusInputs { sync_enabled: true, ..Default::default() };
        assert_eq!(derive(&i), CloudConnection::SignInRequired);
    }

    #[test]
    fn a_refused_account_is_not_reported_as_a_sync_failure() {
        // The distinction the whole 401/403 split exists to preserve. Showing
        // "Sync failed" here sends the user hunting for a problem that is not
        // theirs and cannot be fixed from the app.
        let i = StatusInputs { cloud_access_enabled: false, ..inputs() };
        assert_eq!(derive(&i), CloudConnection::CloudAccessNotEnabled);

        // ...and it outranks a stale error from before access was checked.
        let i = StatusInputs {
            cloud_access_enabled: false,
            last_error: Some(CloudError::CloudAccessDisabled),
            ..inputs()
        };
        assert_eq!(derive(&i), CloudConnection::CloudAccessNotEnabled);
    }

    #[test]
    fn a_refused_account_still_counts_as_signed_in() {
        // It must not render as a sign-in prompt: signing in again changes
        // nothing, because only an operator can enable the account.
        let i = StatusInputs { cloud_access_enabled: false, ..inputs() };
        let status = build(&i, None, None, None);
        assert!(status.signed_in);
        assert_eq!(status.state, CloudConnection::CloudAccessNotEnabled);
        assert!(status.message.unwrap().contains("private test"));
    }

    #[test]
    fn a_dead_token_asks_for_a_sign_in_even_before_access_is_known() {
        let i = StatusInputs {
            cloud_access_enabled: false,
            last_error: Some(CloudError::Unauthorized),
            ..inputs()
        };
        assert_eq!(derive(&i), CloudConnection::SignInRequired);
    }

    #[test]
    fn switching_sync_off_while_signed_in_reads_as_local_only() {
        let i = StatusInputs { sync_enabled: false, ..inputs() };
        assert_eq!(derive(&i), CloudConnection::LocalOnly);
    }

    #[test]
    fn a_stale_failure_is_not_shown_once_sync_is_switched_off() {
        // The error describes a thing that is no longer running.
        let i = StatusInputs {
            sync_enabled: false,
            last_error: Some(CloudError::Network("offline".into())),
            ..inputs()
        };
        assert_eq!(derive(&i), CloudConnection::LocalOnly);
    }

    #[test]
    fn a_network_failure_is_offline_not_failed() {
        let i = StatusInputs { last_error: Some(CloudError::Network("dns".into())), ..inputs() };
        assert_eq!(derive(&i), CloudConnection::Offline);
        let i = StatusInputs {
            last_error: Some(CloudError::Server { status: 500, message: "boom".into() }),
            ..inputs()
        };
        assert_eq!(derive(&i), CloudConnection::SyncFailed);
    }

    #[test]
    fn a_first_run_is_cloud_on_and_a_later_one_is_synced() {
        assert_eq!(derive(&inputs()), CloudConnection::CloudOn);
        let i = StatusInputs { last_sync_at: Some(1), ..inputs() };
        assert_eq!(derive(&i), CloudConnection::Synced);
    }

    #[test]
    fn syncing_outranks_a_previous_success() {
        let i = StatusInputs { syncing: true, last_sync_at: Some(1), ..inputs() };
        assert_eq!(derive(&i), CloudConnection::Syncing);
    }

    #[test]
    fn the_payload_has_no_field_that_could_hold_a_credential() {
        // Structural guard on the IPC boundary. If someone adds a token field
        // to CloudStatus, this fails and says why.
        let json = serde_json::to_string(&build(&inputs(), None, None, None)).unwrap();
        for forbidden in ["token", "secret", "bearer", "password", "credential"] {
            assert!(
                !json.to_lowercase().contains(forbidden),
                "CloudStatus must never carry a {forbidden}"
            );
        }
    }

    #[test]
    fn an_unknown_account_is_assumed_private() {
        // Erring the other way would render someone as public before /api/me
        // has confirmed anything.
        assert!(build(&inputs(), None, None, None).is_private);
    }

    #[test]
    fn the_account_wide_sync_time_wins_over_this_devices_own() {
        // /api/me returns the MAX across the account's Macs, which is what
        // "last synced" means for an account that spans several.
        let me = Me {
            username: Some("ragnar-athena".into()),
            display_name: None,
            avatar_url: None,
            is_private: true,
            cloud_access_enabled: true,
            avatar_seed: Some("u1".into()),
            last_sync_at: Some(2_000),
        };
        let i = StatusInputs { last_sync_at: Some(1_000), ..inputs() };
        assert_eq!(build(&i, Some(&me), None, None).last_sync_at, Some(2_000.0));
    }
}
