//! The IPC surface, and the deep-link callback that completes a sign-in.
//!
//! Every command here returns a [`CloudStatus`] or a plain error string. None
//! returns the device token, and none accepts one — the credential is read from
//! the Keychain inside Rust at the moment it is needed.
//!
//! Long-running work (anything that talks to the network) is spawned onto a
//! background thread and reports back through the `cloud:status` event. Sync
//! must never be able to block or fail local tracking, so no command waits on a
//! request.

use std::sync::Mutex;

use tauri::{Emitter, Manager};

use crate::cloud::api::{self, CloudError, Me};
use crate::cloud::auth::{self, PendingSignIn};
use crate::cloud::status::{self, CloudStatus, StatusInputs};
use crate::cloud::sync::{self, SyncScope};
use crate::cloud::token::device_token_store;

pub const STATUS_EVENT: &str = "cloud:status";

/// Emitted whenever the cloud state changes, so the sidebar dot and the
/// Settings line follow the background thread without polling.
#[derive(Debug, Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "cloud:status")]
pub struct CloudStatusChanged(pub CloudStatus);

/// In-memory half of the cloud state. The durable half lives in the settings
/// store (`cloud::status`) and the Keychain (`cloud::token`).
#[derive(Default)]
pub struct CloudState {
    pub pending: PendingSignIn,
    inner: Mutex<Runtime>,
}

#[derive(Default)]
struct Runtime {
    syncing: bool,
    last_error: Option<CloudError>,
    me: Option<Me>,
    avatar: Option<String>,
}

impl CloudState {
    fn snapshot(&self, app: &tauri::AppHandle) -> CloudStatus {
        let runtime = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let has_token = device_token_store().map(|s| s.has()).unwrap_or(false);
        let inputs = StatusInputs {
            has_token,
            sync_enabled: status::sync_enabled(app),
            syncing: runtime.syncing,
            // Assumed true until /api/me says otherwise, so a brand new sign-in
            // does not flash "not enabled" before the first call returns.
            cloud_access_enabled: runtime
                .me
                .as_ref()
                .map(|m| m.cloud_access_enabled)
                .unwrap_or(true),
            last_sync_at: status::last_sync_at(app),
            last_error: runtime.last_error.clone(),
        };
        status::build(
            &inputs,
            runtime.me.as_ref(),
            runtime.me.as_ref().and_then(|m| m.avatar_seed.as_deref()),
            runtime.avatar.clone(),
        )
    }
}

/// Publish the current state to the front end.
fn emit(app: &tauri::AppHandle) {
    let state = app.state::<CloudState>();
    let status = state.snapshot(app);
    if let Err(error) = app.emit(STATUS_EVENT, status) {
        log::error!("failed to emit cloud status: {error}");
    }
}

fn set_error(app: &tauri::AppHandle, error: Option<CloudError>) {
    {
        let state = app.state::<CloudState>();
        let mut runtime = state.inner.lock().expect("cloud state mutex");
        // A 401 means the stored credential is worthless. Clearing it here, at
        // the one place every failure passes through, is what keeps the rule
        // from being re-litigated per call site.
        if matches!(error, Some(CloudError::Unauthorized)) {
            if let Ok(store) = device_token_store() {
                let _ = store.clear();
            }
            runtime.me = None;
            runtime.avatar = None;
        }
        runtime.last_error = error;
    }
    emit(app);
}

/// This Mac's name, as macOS shows it in Sharing preferences.
fn device_name() -> String {
    std::process::Command::new("scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Mac".to_string())
}

/// Fetch the account once, at startup.
///
/// [`Runtime`] is in-memory and starts empty, so every launch begins with no
/// username, no display name and no avatar — however good the credential in the
/// Keychain is. `refresh_me` is the only thing that fills them, and until this
/// existed it was reached only as a side effect of a successful sync, a pairing,
/// or creating an anonymous account.
///
/// Nothing schedules a sync on a timer — `cloud_sync_now` is only ever called by
/// the user pressing Sync now — so after a restart a signed-in account stayed
/// nameless and pictureless until they happened to press it. Not slow:
/// indefinite.
///
/// Cheap when signed out. `refresh_me` returns before touching the network if
/// the Keychain holds no token.
///
/// The result arrives by `cloud:status` rather than being awaited, so it does
/// not matter that the webview is still loading when this is called — the store
/// reads a snapshot when it mounts, and the listener in App.tsx catches the emit
/// if it lands after that.
pub fn refresh_on_launch(app: tauri::AppHandle) {
    refresh_me(app);
}

/// Refresh the cached `/api/me` on a background thread.
fn refresh_me(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let Ok(store) = device_token_store() else { return };
        let Ok(Some(token)) = store.read() else { return };
        match api::me(&token) {
            Ok(me) => {
                // Fetched here, on this background thread, and BEFORE the lock
                // is taken — it is a network call and must not be held across
                // the mutex the UI thread reads through.
                //
                // Only when the URL changed. Re-downloading an unchanged avatar
                // on every /api/me would spend a request per sync for a picture
                // that is already in memory.
                let previous_url = {
                    let state = app.state::<CloudState>();
                    let runtime = state.inner.lock().expect("cloud state mutex");
                    runtime.me.as_ref().and_then(|m| m.avatar_url.clone())
                };
                let avatar = match me.avatar_url.as_deref() {
                    Some(url) if Some(url) != previous_url.as_deref() => {
                        api::fetch_avatar_data_uri(url)
                    }
                    Some(_) => {
                        let state = app.state::<CloudState>();
                        let runtime = state.inner.lock().expect("cloud state mutex");
                        runtime.avatar.clone()
                    }
                    // No GitHub image: the front end draws the generated pixel
                    // avatar from the seed instead.
                    None => None,
                };
                {
                    let state = app.state::<CloudState>();
                    let mut runtime = state.inner.lock().expect("cloud state mutex");
                    runtime.avatar = avatar;
                    runtime.me = Some(me);
                    // A successful /api/me clears a stale failure: whatever went
                    // wrong before, the credential and the network are fine now.
                    runtime.last_error = None;
                }
                emit(&app);
            }
            Err(error) => set_error(&app, Some(error)),
        }
    });
}

/// Run a sync on a background thread.
///
/// Returns whether this call is the one that took the job: `true` if a sync
/// was actually spawned, `false` if it returned immediately because one was
/// already running (from a previous scheduler tick or from Sync now).
/// Callers that only fire-and-forget are free to ignore it; the scheduler
/// uses it to avoid logging a run that never happened.
pub fn spawn_sync(app: tauri::AppHandle, scope: SyncScope) -> bool {
    {
        let state = app.state::<CloudState>();
        // Poison-tolerant, not `.expect(..)`: this lock is reached from the
        // auto-update scheduler thread (`maybe_sync_cloud`), which has no
        // supervisor and no restart. A panic on some other thread while
        // holding this mutex must not be allowed to propagate here and take
        // that thread down with it — the file-local standard for exactly this
        // reason is the probe queue lock in `lib.rs`.
        let mut runtime = state
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if runtime.syncing {
            // Already running. A second pass would send the same rows to the
            // same overwrite-keyed table for no benefit.
            return false;
        }
        runtime.syncing = true;
    }
    emit(&app);

    std::thread::spawn(move || {
        let result = sync::run_with_stored_token(scope);
        {
            let state = app.state::<CloudState>();
            let mut runtime = state.inner.lock().expect("cloud state mutex");
            runtime.syncing = false;
        }
        match result {
            Ok(outcome) => {
                status::set_last_sync_at(&app, crate::unix_now_ms() as i64);
                log::info!(
                    "cloud sync: {} accepted, {} flagged",
                    outcome.accepted,
                    outcome.flagged
                );
                set_error(&app, None);
                // Picks up the account-wide last-sync time and any change to
                // cloud access.
                refresh_me(app);
            }
            Err(error) => {
                log::warn!("cloud sync failed: {error}");
                set_error(&app, Some(error));
            }
        }
    });
    true
}

/// Complete a sign-in from the deep-link callback.
///
/// Runs on a background thread because it makes an HTTPS request, and the
/// handler that calls it is on the main thread.
pub fn complete_sign_in(app: tauri::AppHandle, code: String) {
    std::thread::spawn(move || {
        let installation = crate::cloud::state::installation_id(&app);
        // Sent only if one is already held. It is how the server identifies
        // which anonymous account is being claimed; without it the history
        // would be stranded on an account nobody can reach again.
        let existing = device_token_store()
            .ok()
            .and_then(|s| s.read().ok())
            .flatten();

        match api::exchange(
            &code,
            &device_name(),
            installation.as_deref(),
            existing.as_deref(),
        ) {
            Ok(paired) => {
                let Ok(store) = device_token_store() else {
                    set_error(&app, Some(CloudError::Network("keychain unavailable".into())));
                    return;
                };
                if let Err(error) = store.store(&paired.device_token) {
                    set_error(&app, Some(CloudError::Network(error)));
                    return;
                }
                if paired.claimed {
                    // Spec §4.3: the user is told in plain words, never silently.
                    log::info!("cloud: anonymous account absorbed into the signed-in account");
                    let _ = app.emit("cloud:claimed", ());
                }
                set_error(&app, None);
                refresh_me(app.clone());
                // First sync after signing in sends everything.
                spawn_sync(app, SyncScope::Full);
            }
            Err(error) => set_error(&app, Some(error)),
        }
    });
}

/// Handle a `usagepal://auth` callback.
///
/// Returns whether the URL was accepted, which is what the tests assert on.
pub fn handle_deep_link(app: &tauri::AppHandle, url: &str) -> bool {
    let Some(callback) = auth::parse_auth_callback(url) else {
        return false;
    };
    let state = app.state::<CloudState>();
    // The nonce check. A callback whose state is not the one this app minted is
    // dropped WITHOUT a message: an unsolicited deep link is not something the
    // user did, so there is nothing to tell them about.
    if state.pending.take_if_matches(&callback.state).is_none() {
        log::warn!("cloud: ignoring an auth callback with an unrecognised state");
        return false;
    }
    complete_sign_in(app.clone(), callback.code);
    true
}

// ── Commands ────────────────────────────────────────────────────────────────

#[tauri::command]
#[specta::specta]
pub fn cloud_status(app_handle: tauri::AppHandle) -> CloudStatus {
    app_handle.state::<CloudState>().snapshot(&app_handle)
}

/// Open the system browser to the connect page.
#[tauri::command]
#[specta::specta]
pub fn cloud_sign_in(app_handle: tauri::AppHandle) -> Result<(), String> {
    let nonce = app_handle.state::<CloudState>().pending.begin();
    tauri_plugin_opener::open_url(auth::connect_url(&nonce), None::<&str>)
        .map_err(|error| format!("failed to open the sign-in page: {error}"))
}

/// Sign out: forget the credential, keep the data.
///
/// **Nothing is deleted server-side.** Spec §5.3 — disabling sync never deletes
/// anything, and deletion is a separate explicit action that is not in Phase 1.
#[tauri::command]
#[specta::specta]
pub fn cloud_sign_out(app_handle: tauri::AppHandle) -> Result<(), String> {
    device_token_store()?.clear()?;
    {
        let state = app_handle.state::<CloudState>();
        let mut runtime = state.inner.lock().expect("cloud state mutex");
        runtime.me = None;
        runtime.avatar = None;
        runtime.last_error = None;
    }
    // The installation id deliberately SURVIVES this, so signing back in reuses
    // this Mac's devices row instead of doubling its history.
    emit(&app_handle);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn cloud_set_sync_enabled(app_handle: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    status::set_sync_enabled(&app_handle, enabled)?;
    emit(&app_handle);
    if enabled {
        // Read before the handle moves. Turning sync back on after a long spell
        // off is exactly the case the widened window exists for.
        let last_sync_at_ms = status::last_sync_at(&app_handle);
        spawn_sync(app_handle, SyncScope::Recent { last_sync_at_ms });
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn cloud_sync_now(app_handle: tauri::AppHandle) -> Result<(), String> {
    let last_sync_at_ms = status::last_sync_at(&app_handle);
    spawn_sync(app_handle, SyncScope::Recent { last_sync_at_ms });
    Ok(())
}

/// Create an anonymous cloud account (spec §4.2) — "Continue without an
/// account" with sharing left on.
#[tauri::command]
#[specta::specta]
pub fn cloud_create_anonymous(app_handle: tauri::AppHandle) -> Result<(), String> {
    if device_token_store()?.has() {
        // Already has an account. Minting a second would orphan the first.
        return Ok(());
    }
    std::thread::spawn(move || {
        let installation = crate::cloud::state::installation_id(&app_handle);
        match api::create_anonymous(&device_name(), installation.as_deref()) {
            Ok(account) => {
                let Ok(store) = device_token_store() else { return };
                if let Err(error) = store.store(&account.device_token) {
                    set_error(&app_handle, Some(CloudError::Network(error)));
                    return;
                }
                log::info!("cloud: anonymous account created as {}", account.username);
                set_error(&app_handle, None);
                refresh_me(app_handle.clone());
                spawn_sync(app_handle, SyncScope::Full);
            }
            Err(error) => set_error(&app_handle, Some(error)),
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deep_link_that_is_not_ours_is_not_accepted() {
        // handle_deep_link needs an AppHandle, so the parse half is asserted
        // here and the nonce half in cloud::auth. Together they cover the
        // branch: parse failure and state mismatch both refuse.
        assert!(auth::parse_auth_callback("https://evil.example/auth?state=a&code=b").is_none());
        assert!(auth::parse_auth_callback("usagepal://auth?code=only").is_none());
    }

    #[test]
    fn the_device_name_is_never_empty() {
        // It is sent as `device_name`, which the server rejects when blank.
        assert!(!device_name().is_empty());
    }

    #[test]
    fn the_status_event_name_matches_the_bindings() {
        assert_eq!(STATUS_EVENT, "cloud:status");
    }

    #[test]
    fn a_fresh_runtime_knows_nothing_about_the_account() {
        // This is why `refresh_on_launch` has to exist. The identity is held in
        // memory only, so a launch starts blank no matter how good the stored
        // credential is, and nothing fetches it on a schedule.
        //
        // If this ever stops being true — someone persists the identity — the
        // launch fetch stops being the only thing standing between a signed-in
        // user and a nameless account, and this test is where to notice that.
        let runtime = Runtime::default();
        assert!(runtime.me.is_none(), "a launch cannot start knowing the account");
        assert!(runtime.avatar.is_none(), "nor its picture");
    }
}
