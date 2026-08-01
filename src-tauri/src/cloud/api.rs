//! The HTTP client for the UsagePal Cloud backend.
//!
//! Every call here is made from Rust with the device token read fresh from the
//! Keychain. Nothing in this module returns the token to its caller, and the
//! only thing that ever leaves the process with it attached is an outbound
//! HTTPS request to [`BASE_URL`].
//!
//! ## The one branch that matters
//!
//! `401` and `403` mean different things and must never be collapsed:
//!
//! - **401** — this token is not valid. Clear it and ask the user to sign in.
//! - **403 `cloud_access_disabled`** — this token is fine; the ACCOUNT is not
//!   enabled for the private test. **Keep the credential.**
//!
//! Treating 403 as 401 would throw away a working token on every attempt and
//! make the user re-pair for nothing, forever, since re-pairing cannot enable an
//! account. The backend went out of its way to keep these separate — see the
//! comment on `hasCloudAccess` in the server's `src/lib/cloud-access.ts` — and
//! this is the half that honours it.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Overridable so a developer can point the app at `wrangler dev` without
/// editing code. Not a user-facing setting: an attacker-controlled base URL
/// would be handed the device token on the next request.
const DEFAULT_BASE_URL: &str = "https://usagepal.com";
const BASE_URL_ENV: &str = "USAGEPAL_CLOUD_BASE_URL";

/// An unbounded request would pin the sync thread forever on a black-holed
/// network, and sync must never be able to wedge the app.
const TIMEOUT: Duration = Duration::from_secs(30);

pub fn base_url() -> String {
    let raw = std::env::var(BASE_URL_ENV)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    // Trailing slash trimmed so every `format!("{base}/api/...")` in this module
    // produces one separator, not two. A developer setting
    // `USAGEPAL_CLOUD_BASE_URL=http://localhost:8787/` should not get 404s for it.
    raw.trim().trim_end_matches('/').to_string()
}

/// Every way a cloud call can fail, in the shape the UI needs.
///
/// These map onto the status states in spec §6.5 rather than onto HTTP, because
/// HTTP is an implementation detail the front end should never have to reason
/// about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudError {
    /// 401 — the token is dead. Clear it.
    Unauthorized,
    /// 403 `cloud_access_disabled` — the account is not in the private test.
    CloudAccessDisabled,
    /// 409 — this device is already paired to a different, non-anonymous
    /// account. Permanent until the user acts; never retried.
    DeviceBelongsToAnotherAccount,
    /// 404 on exchange — the code was already spent, or the 60 seconds elapsed.
    InvalidOrExpiredCode,
    /// 429 — backed off, retried later.
    RateLimited,
    /// 503 from `/api/anon` — the server could not allocate a username.
    UsernameUnavailable,
    /// The request never completed: offline, DNS failure, timeout.
    Network(String),
    /// Anything else, carrying whatever the server said.
    Server { status: u16, message: String },
}

impl CloudError {
    /// Whether this failure means the stored credential is worthless.
    ///
    /// ONLY `Unauthorized`. This is the single most consequential predicate in
    /// the module — see the note at the top of the file.
    pub fn should_clear_token(&self) -> bool {
        matches!(self, CloudError::Unauthorized)
    }

    /// Whether trying the same call again later could plausibly succeed.
    ///
    /// A refused account and a spent code will never come good on their own, so
    /// retrying them is noise in the log and, for the rate limiter, actively
    /// counterproductive.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            CloudError::Network(_) | CloudError::RateLimited | CloudError::Server { .. }
        )
    }
}

impl std::fmt::Display for CloudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CloudError::Unauthorized => write!(f, "not signed in"),
            CloudError::CloudAccessDisabled => write!(f, "cloud access is not enabled yet"),
            CloudError::DeviceBelongsToAnotherAccount => {
                write!(f, "this Mac is already linked to another UsagePal account")
            }
            CloudError::InvalidOrExpiredCode => write!(f, "the sign-in link expired"),
            CloudError::RateLimited => write!(f, "too many attempts, try again shortly"),
            CloudError::UsernameUnavailable => write!(f, "could not allocate a username"),
            CloudError::Network(detail) => write!(f, "network error: {detail}"),
            CloudError::Server { status, message } => write!(f, "server error {status}: {message}"),
        }
    }
}

pub type CloudResult<T> = Result<T, CloudError>;

/// Turn a status and the server's `error` string into a [`CloudError`].
///
/// Split out from the request path so the mapping can be tested exhaustively
/// without a network — it is a table, and tables are where drift hides.
pub fn classify(status: u16, error: &str) -> CloudError {
    match status {
        401 => CloudError::Unauthorized,
        // Matched on the server's error string, not on 403 alone: 403 is a
        // general refusal and a future one that is not about cloud access must
        // not silently inherit "your account is not enabled yet".
        403 if error == "cloud_access_disabled" => CloudError::CloudAccessDisabled,
        404 if error == "invalid_or_expired" => CloudError::InvalidOrExpiredCode,
        409 => CloudError::DeviceBelongsToAnotherAccount,
        429 => CloudError::RateLimited,
        503 if error == "username_unavailable" => CloudError::UsernameUnavailable,
        _ => CloudError::Server {
            status,
            message: error.to_string(),
        },
    }
}

/// Pull the `error` field out of a JSON error body, tolerating a body that is
/// not JSON at all (a proxy's HTML 502, say).
fn error_field(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from))
        .unwrap_or_else(|| body.chars().take(200).collect())
}

// ── Response shapes ─────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct AnonAccount {
    pub device_token: String,
    pub username: String,
}

#[derive(Debug, Deserialize)]
pub struct PairedDevice {
    pub device_token: String,
    /// Present and true only when this request absorbed an anonymous account.
    /// It is the signal for spec §4.3's plain-words message, and it must not be
    /// inferred from anything else.
    #[serde(default)]
    pub claimed: bool,
}

/// `/api/me` — everything the account UI needs in one call.
// No `specta::Type`: `Me` never crosses into the webview. What the front end
// sees is `CloudStatus`, which copies across only the fields it renders.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub username: Option<String>,
    pub display_name: Option<String>,
    /// `null` when the account has no GitHub image. That is the signal to draw
    /// the generated pixel avatar, and it is why this is an `Option` rather
    /// than a defaulted empty string.
    pub avatar_url: Option<String>,
    pub is_private: bool,
    pub cloud_access_enabled: bool,
    /// What the generated pixel avatar is seeded from. The server falls this
    /// back to the account id, so it is stable across a rename AND a claim —
    /// seeding from the username would change a user's avatar under them.
    #[serde(default)]
    pub avatar_seed: Option<String>,
    /// Milliseconds since the epoch. The server already converted from its
    /// seconds column, so nothing here needs to.
    pub last_sync_at: Option<i64>,
}

/// One row of `/api/sync`. Field names are the server's, exactly.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SyncDayRow {
    pub day: String,
    pub provider: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Omitted when zero rather than sent as 0 — the server defaults them, and a
    /// smaller body is cheaper on a 100-row batch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
    pub active_seconds: u64,
    pub sessions: u64,
    /// Both stay `None` for the whole of Phase 1. `project_key` needs Work
    /// Session Tracking, and `cost_microusd` is derived server-side and ignored
    /// from the payload — sending it would be claiming a number we are not
    /// trusted for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_microusd: Option<u64>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct SyncResult {
    pub accepted: u32,
    pub flagged: u32,
}

/// The payload shape this client speaks. Sent on every sync so the server can
/// detect a granularity change later instead of double-counting history.
pub const SYNC_SCHEMA_VERSION: u32 = 1;

/// The server's documented per-call ceiling.
pub const MAX_ROWS_PER_SYNC: usize = 100;

// ── Requests ────────────────────────────────────────────────────────────────

fn client() -> CloudResult<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| CloudError::Network(e.to_string()))
}

/// Send a request and split the response into `Ok(body)` / `Err(CloudError)`.
fn send(request: reqwest::blocking::RequestBuilder) -> CloudResult<String> {
    let response = request
        .send()
        .map_err(|e| CloudError::Network(e.to_string()))?;
    let status = response.status().as_u16();
    let body = response.text().unwrap_or_default();
    if (200..300).contains(&status) {
        Ok(body)
    } else {
        Err(classify(status, &error_field(&body)))
    }
}

fn parse<T: serde::de::DeserializeOwned>(body: &str) -> CloudResult<T> {
    serde_json::from_str(body).map_err(|e| CloudError::Server {
        status: 200,
        message: format!("unreadable response: {e}"),
    })
}

/// `POST /api/anon` — create an anonymous account (spec §4.2).
///
/// The account it returns is born with `cloud_access_enabled = false`, so the
/// token works but sync answers 403 until an operator enables it by hand. That
/// is the private-test gate, not a bug to work around.
pub fn create_anonymous(device_name: &str, installation_id: Option<&str>) -> CloudResult<AnonAccount> {
    let body = serde_json::json!({
        "device_name": device_name,
        "installation_id": installation_id,
    });
    let response = send(
        client()?
            .post(format!("{}/api/anon", base_url()))
            .json(&body),
    )?;
    parse(&response)
}

/// `POST /api/pair/exchange` — redeem a deep-link code for a device token.
///
/// `existing_token` is sent as a bearer ONLY when the app already holds one. It
/// is how the server identifies which anonymous account is being claimed;
/// without it there is no way to connect the browser session to the app's
/// existing account and the history would be stranded.
pub fn exchange(
    code: &str,
    device_name: &str,
    installation_id: Option<&str>,
    existing_token: Option<&str>,
) -> CloudResult<PairedDevice> {
    let body = serde_json::json!({
        "code": code,
        "device_name": device_name,
        "installation_id": installation_id,
    });
    let mut request = client()?
        .post(format!("{}/api/pair/exchange", base_url()))
        .json(&body);
    if let Some(token) = existing_token {
        request = request.bearer_auth(token);
    }
    parse(&send(request)?)
}

/// `GET /api/me`.
///
/// Deliberately reachable while `cloudAccessEnabled` is false — it is the only
/// channel through which the app ever learns that, so it is never gated.
pub fn me(token: &str) -> CloudResult<Me> {
    let response = send(
        client()?
            .get(format!("{}/api/me", base_url()))
            .bearer_auth(token),
    )?;
    parse(&response)
}

/// `POST /api/sync` — one batch, 1..=100 rows.
///
/// Batching is the caller's job (see `cloud::sync`); this refuses an oversized
/// batch locally rather than spending a round trip to be told the same thing.
pub fn sync(token: &str, rows: &[SyncDayRow]) -> CloudResult<SyncResult> {
    if rows.is_empty() || rows.len() > MAX_ROWS_PER_SYNC {
        return Err(CloudError::Server {
            status: 0,
            message: format!("batch of {} rows is outside 1..={MAX_ROWS_PER_SYNC}", rows.len()),
        });
    }
    let body = serde_json::json!({
        "schema_version": SYNC_SCHEMA_VERSION,
        "days": rows,
    });
    let response = send(
        client()?
            .post(format!("{}/api/sync", base_url()))
            .bearer_auth(token)
            .json(&body),
    )?;
    parse(&response)
}

/// Fetch a remote avatar and return it as a `data:` URI.
///
/// This exists because of the app's CSP. `src-tauri/tauri.conf.json` sets
/// `img-src 'self' data: blob:`, so an `https://avatars.githubusercontent.com/…`
/// URL simply does not render in the webview. Widening the CSP to a third-party
/// host is the alternative, and it is worse: it would put an outbound request on
/// a page that otherwise talks to nothing.
///
/// Fetching here instead has a second benefit — the bytes are cached in the
/// status payload, so the avatar still renders with no network.
///
/// Returns `None` rather than an error on every failure path. A missing avatar
/// falls back to the generated pixel one, which is a perfectly good outcome and
/// not worth surfacing to the user.
pub fn fetch_avatar_data_uri(url: &str) -> Option<String> {
    // Only ever https, and only a URL the SERVER gave us. Never a user-supplied
    // string: this function turns its argument into an outbound request.
    if !url.starts_with("https://") {
        return None;
    }
    let response = client().ok()?.get(url).send().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/png")
        .to_string();
    // Refuse anything that is not an image. Without this, an HTML error page
    // would be base64'd into an <img src> and rendered as a broken image.
    if !content_type.starts_with("image/") {
        return None;
    }
    let bytes = response.bytes().ok()?;
    // GitHub avatars are a few KB. A megabyte here would mean something is very
    // wrong, and the payload crosses the IPC boundary on every status change.
    if bytes.is_empty() || bytes.len() > 1_000_000 {
        return None;
    }
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{content_type};base64,{encoded}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_avatar_url_that_is_not_https_is_refused() {
        // The argument becomes an outbound request. file:// and http:// are
        // both refused before any connection is attempted.
        assert_eq!(fetch_avatar_data_uri("http://example.invalid/a.png"), None);
        assert_eq!(fetch_avatar_data_uri("file:///etc/passwd"), None);
        assert_eq!(fetch_avatar_data_uri(""), None);
    }

    #[test]
    fn a_refused_account_keeps_its_token_and_a_dead_one_does_not() {
        // THE branch. Getting this backwards makes a private-test account
        // re-pair on every sync attempt, forever, and re-pairing cannot enable
        // an account — so the user would never escape it.
        assert!(CloudError::Unauthorized.should_clear_token());
        assert!(!CloudError::CloudAccessDisabled.should_clear_token());

        // Nothing else may clear a credential either.
        for error in [
            CloudError::DeviceBelongsToAnotherAccount,
            CloudError::InvalidOrExpiredCode,
            CloudError::RateLimited,
            CloudError::UsernameUnavailable,
            CloudError::Network("offline".into()),
            CloudError::Server { status: 500, message: "boom".into() },
        ] {
            assert!(
                !error.should_clear_token(),
                "{error:?} must not cost the user their credential"
            );
        }
    }

    #[test]
    fn each_status_maps_to_its_own_state() {
        assert_eq!(classify(401, "unauthorized"), CloudError::Unauthorized);
        assert_eq!(classify(403, "cloud_access_disabled"), CloudError::CloudAccessDisabled);
        assert_eq!(classify(404, "invalid_or_expired"), CloudError::InvalidOrExpiredCode);
        assert_eq!(classify(409, "device_belongs_to_another_account"), CloudError::DeviceBelongsToAnotherAccount);
        assert_eq!(classify(429, "rate_limited"), CloudError::RateLimited);
        assert_eq!(classify(503, "username_unavailable"), CloudError::UsernameUnavailable);
    }

    #[test]
    fn an_unrelated_403_is_not_read_as_a_disabled_account() {
        // The server returns 403 for a bad origin on /connect/app/approve too.
        // Inheriting "your account is not enabled yet" from an unrelated
        // refusal would show the user a message with nothing to act on.
        assert_eq!(
            classify(403, "bad_origin"),
            CloudError::Server { status: 403, message: "bad_origin".into() }
        );
    }

    #[test]
    fn permanent_refusals_are_not_retried() {
        assert!(!CloudError::CloudAccessDisabled.is_retryable());
        assert!(!CloudError::DeviceBelongsToAnotherAccount.is_retryable());
        assert!(!CloudError::InvalidOrExpiredCode.is_retryable());
        assert!(!CloudError::Unauthorized.is_retryable());
        assert!(CloudError::Network("timeout".into()).is_retryable());
        assert!(CloudError::RateLimited.is_retryable());
    }

    #[test]
    fn an_error_body_that_is_not_json_still_produces_a_message() {
        // A proxy 502 is HTML. Falling over on it would turn a transient
        // network problem into an unreadable panic.
        assert_eq!(error_field(r#"{"error":"rate_limited"}"#), "rate_limited");
        assert!(error_field("<html>502 Bad Gateway</html>").contains("502"));
        assert_eq!(error_field(""), "");
    }

    #[test]
    fn a_sync_row_omits_the_fields_phase_1_does_not_send() {
        // cost_microusd is derived server-side and IGNORED from the payload;
        // project_key needs Work Session Tracking. Sending either would be
        // claiming something this client is not entitled to claim.
        let row = SyncDayRow {
            day: "2026-07-01".into(),
            provider: "claude".into(),
            model: "sonnet".into(),
            input_tokens: 10,
            output_tokens: 20,
            cache_read_tokens: Some(5),
            cache_write_tokens: None,
            active_seconds: 0,
            sessions: 0,
            project_key: None,
            cost_microusd: None,
        };
        let json = serde_json::to_string(&row).unwrap();
        assert!(!json.contains("cost_microusd"));
        assert!(!json.contains("project_key"));
        assert!(!json.contains("cache_write_tokens"));
        assert!(json.contains(r#""cache_read_tokens":5"#));
        // The two zeroes ARE sent — the server requires them present.
        assert!(json.contains(r#""active_seconds":0"#));
        assert!(json.contains(r#""sessions":0"#));
    }

    #[test]
    fn an_oversized_batch_is_refused_before_it_costs_a_round_trip() {
        let rows = vec![
            SyncDayRow {
                day: "2026-07-01".into(), provider: "claude".into(), model: "sonnet".into(),
                input_tokens: 1, output_tokens: 1, cache_read_tokens: None,
                cache_write_tokens: None, active_seconds: 0, sessions: 0,
                project_key: None, cost_microusd: None,
            };
            MAX_ROWS_PER_SYNC + 1
        ];
        assert!(sync("tok", &rows).is_err());
        assert!(sync("tok", &[]).is_err());
    }

    #[test]
    fn me_reads_the_servers_camel_case_payload() {
        let me: Me = serde_json::from_str(
            r#"{"username":"ragnar-athena","displayName":null,"avatarUrl":null,
                "isPrivate":true,"cloudAccessEnabled":false,"lastSyncAt":1753800000000}"#,
        )
        .unwrap();
        assert_eq!(me.username.as_deref(), Some("ragnar-athena"));
        // null avatar is the signal to draw the pixel avatar, and must survive
        // deserialisation as None rather than becoming "".
        assert_eq!(me.avatar_url, None);
        assert!(!me.cloud_access_enabled);
        assert_eq!(me.last_sync_at, Some(1753800000000));
        // Absent in the payload above: an older server that does not send it
        // must not fail to parse.
        assert_eq!(me.avatar_seed, None);
    }

    #[test]
    fn a_pair_response_without_claimed_is_not_a_claim() {
        // The server omits the field entirely unless an account was absorbed.
        // Defaulting it to true, or reading a missing field as a claim, would
        // tell the user their usage moved when nothing did.
        let plain: PairedDevice = serde_json::from_str(r#"{"device_token":"t"}"#).unwrap();
        assert!(!plain.claimed);
        let claimed: PairedDevice =
            serde_json::from_str(r#"{"device_token":"t","claimed":true}"#).unwrap();
        assert!(claimed.claimed);
    }

    #[test]
    fn base_url_defaults_to_production() {
        // The env override exists for `wrangler dev`; the default must never
        // drift to something a device token would be sent to by accident.
        assert_eq!(DEFAULT_BASE_URL, "https://usagepal.com");
    }
}
