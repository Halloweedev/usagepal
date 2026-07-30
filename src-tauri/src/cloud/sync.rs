//! Turning ccusage's daily report into `/api/sync` rows, and sending them.
//!
//! ## There is no upload queue, on purpose
//!
//! UsagePal has no local usage database — totals are recomputed from provider
//! transcripts on demand — so there are no records to mark `pending` or
//! `synced`. Idempotency is structural instead: the server's primary key is
//! `(user_id, device_id, day, provider, project_id, model)`, so re-sending a day
//! overwrites this device's row rather than duplicating it. A failed sync needs
//! no bookkeeping; the next one covers the same ground.
//!
//! ## The two providers do NOT share a payload shape
//!
//! This is the trap in this module, and it is not what the spec assumed.
//!
//! **Claude** reports disjoint buckets in a `modelBreakdowns` ARRAY:
//! `totalTokens == inputTokens + outputTokens + cacheCreationTokens +
//! cacheReadTokens`, so each maps straight across.
//!
//! **Codex** reports a `models` OBJECT keyed by model name, and its
//! `inputTokens` **already includes** `cachedInputTokens`. The vendored loader
//! says so itself — `calculate_codex_model_cost` prices
//! `input_tokens.saturating_sub(cached_input_tokens)` at the input rate and the
//! cached remainder at the cache-read rate.
//!
//! Sending Codex's `inputTokens` as-is *and* its `cachedInputTokens` as
//! `cache_read_tokens` would bill the cached portion twice, because the server
//! scores `input + output + floor(cacheWrite*1.25 + cacheRead*0.10)`. The cached
//! tokens would count at 1.10x instead of 0.10x — an eleven-fold overstatement
//! of the one number the leaderboard ranks. Hence the subtraction below.
//!
//! Codex has no cache-creation concept at all, so `cache_write_tokens` is always
//! absent for it. `reasoningOutputTokens` is NOT added to `output_tokens`: it is
//! a breakdown OF the output, which is why the vendored cost function prices
//! `output_tokens` alone and never adds reasoning to it.

use serde_json::Value;

use crate::cloud::api::{self, CloudError, CloudResult, SyncDayRow, MAX_ROWS_PER_SYNC};
use crate::plugin_engine::ccusage::{query_daily, Provider};

/// How much history a routine sync re-sends. Cheap because re-sending is an
/// overwrite, and it repairs any day a failed run missed.
pub const RECENT_DAYS: i64 = 7;

/// How much history to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncScope {
    /// The routine case: [`RECENT_DAYS`], widened to cover any gap since the
    /// last successful sync. Carries that timestamp rather than reading it,
    /// which keeps this module free of the app handle and unit-testable.
    Recent { last_sync_at_ms: Option<i64> },
    /// Everything available. The first sync after signing in.
    Full,
}

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "claude",
        Provider::Codex => "codex",
    }
}

fn u64_at(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// `None` for zero, so the field is omitted from the JSON entirely.
fn optional(count: u64) -> Option<u64> {
    (count > 0).then_some(count)
}

fn row(day: &str, provider: Provider, model: &str) -> SyncDayRow {
    SyncDayRow {
        day: day.to_string(),
        provider: provider_name(provider).to_string(),
        model: model.to_string(),
        input_tokens: 0,
        output_tokens: 0,
        cache_read_tokens: None,
        cache_write_tokens: None,
        // Both zero for the whole of Phase 1. `active_seconds` needs Work
        // Session Tracking; the daily report carries no session count.
        active_seconds: 0,
        sessions: 0,
        project_key: None,
        cost_microusd: None,
    }
}

/// A row worth sending: one with no tokens at all is payload for nothing.
fn is_meaningful(r: &SyncDayRow) -> bool {
    !r.model.is_empty()
        && (r.input_tokens > 0
            || r.output_tokens > 0
            || r.cache_read_tokens.is_some()
            || r.cache_write_tokens.is_some())
}

/// Claude: `daily[].modelBreakdowns[]`, buckets already disjoint.
fn rows_from_claude(report: &Value) -> Vec<SyncDayRow> {
    let mut rows = Vec::new();
    let Some(days) = report.get("daily").and_then(Value::as_array) else {
        return rows;
    };
    for day in days {
        let Some(date) = day.get("date").and_then(Value::as_str) else {
            continue;
        };
        let Some(models) = day.get("modelBreakdowns").and_then(Value::as_array) else {
            continue;
        };
        for model in models {
            let Some(name) = model.get("modelName").and_then(Value::as_str) else {
                continue;
            };
            let mut r = row(date, Provider::Claude, name);
            r.input_tokens = u64_at(model, "inputTokens");
            r.output_tokens = u64_at(model, "outputTokens");
            // cacheCreationTokens -> cache_WRITE_tokens. The names do not match
            // across the boundary and swapping them silently misprices the row:
            // the server weights writes at 1.25 and reads at 0.10.
            r.cache_write_tokens = optional(u64_at(model, "cacheCreationTokens"));
            r.cache_read_tokens = optional(u64_at(model, "cacheReadTokens"));
            if is_meaningful(&r) {
                rows.push(r);
            }
        }
    }
    rows
}

/// Codex: `daily[].models` keyed by model name, with cached input folded INTO
/// `inputTokens`. See the module header for why the subtraction is mandatory.
fn rows_from_codex(report: &Value) -> Vec<SyncDayRow> {
    let mut rows = Vec::new();
    let Some(days) = report.get("daily").and_then(Value::as_array) else {
        return rows;
    };
    for day in days {
        let Some(date) = day.get("date").and_then(Value::as_str) else {
            continue;
        };
        let Some(models) = day.get("models").and_then(Value::as_object) else {
            continue;
        };
        for (name, usage) in models {
            let mut r = row(date, Provider::Codex, name);
            let cached = u64_at(usage, "cachedInputTokens");
            // saturating_sub, not `-`: a malformed log where cached exceeds
            // input must not wrap to an astronomical count and take rank 1.
            r.input_tokens = u64_at(usage, "inputTokens").saturating_sub(cached);
            r.output_tokens = u64_at(usage, "outputTokens");
            r.cache_read_tokens = optional(cached);
            // Codex has no cache-creation concept. Left absent rather than sent
            // as zero.
            r.cache_write_tokens = None;
            if is_meaningful(&r) {
                rows.push(r);
            }
        }
    }
    rows
}

pub fn build_rows(report: &Value, provider: Provider) -> Vec<SyncDayRow> {
    match provider {
        Provider::Claude => rows_from_claude(report),
        Provider::Codex => rows_from_codex(report),
    }
}

/// Split into batches the server will accept (1..=100 rows).
pub fn batch(rows: &[SyncDayRow]) -> Vec<&[SyncDayRow]> {
    rows.chunks(MAX_ROWS_PER_SYNC).collect()
}

/// The `since` bound for a [`SyncScope::Recent`] run, as ccusage's `YYYYMMDD`.
///
/// Computed in UTC while the days it bounds are local dates. That skew is safe
/// in both directions: UTC is never more than a day from any local date, and
/// erring EARLY only re-sends a day that would be overwritten anyway. Erring
/// late would silently drop a day, so the asymmetry is the point.
///
/// The window reaches back to whichever is EARLIER: [`RECENT_DAYS`], or the day
/// before `last_sync_at_ms`. A fixed week alone loses data permanently, because
/// only signing in asks for everything — so a fortnight with the app shut left
/// every day of the gap outside all subsequent windows, unreachable, while the
/// local logs still held them. Reaching back to the last sync closes that on the
/// next run instead of never.
///
/// A `last_sync_at_ms` in the future — a clock that jumped, a restored backup —
/// is ignored rather than trusted, since honouring it would narrow the window
/// and quietly stop uploading. The same comparison that picks the earlier bound
/// handles it, so there is no separate branch to keep in step.
pub fn recent_since(last_sync_at_ms: Option<i64>, now: time::OffsetDateTime) -> String {
    let week_floor = now.date() - time::Duration::days(RECENT_DAYS);
    // A day of margin: the day a sync landed on was still in progress when it
    // ran, so re-send it rather than trusting it was complete.
    let from_last_sync = last_sync_at_ms
        .and_then(|ms| time::OffsetDateTime::from_unix_timestamp(ms / 1_000).ok())
        .map(|at| at.date() - time::Duration::days(1));
    let day = match from_last_sync {
        Some(earlier) if earlier < week_floor => earlier,
        _ => week_floor,
    };
    format!(
        "{:04}{:02}{:02}",
        day.year(),
        day.month() as u8,
        day.day()
    )
}

/// The floor between two cloud syncs.
///
/// Deliberately NOT the plugin probe interval. That one is a user-facing
/// setting which defaults to fifteen minutes and can be set lower; the server
/// rate-limits. Tying the two together would turn a settings change into a 429.
///
/// An hour is chosen against what a miss costs, which is nothing: `SyncScope::
/// Recent` re-sends a week and widens that window to cover the gap since the
/// last success (see `recent_since`), so a skipped hour is repaired by the next
/// run rather than lost.
pub const CLOUD_SYNC_MIN_INTERVAL_MS: u64 = 60 * 60 * 1_000;

/// Whether enough time has passed since the last sync ATTEMPT.
///
/// Attempt, not success, and the distinction is the point: throttling on the
/// last success would make a persistently failing sync retry on every tick
/// forever — the exact opposite of backing off — while the server is already
/// telling us to stop.
///
/// `now_ms` before `last_attempt_ms` reads as DUE rather than as a huge
/// remaining wait. A restored backup or a corrected clock must never be able to
/// quietly stop uploading; `recent_since` takes the same view of a last-sync
/// time in the future, for the same reason.
///
/// Pure, and takes its clock as an argument, so the whole schedule is testable
/// without a thread, a timer, or an app handle.
pub fn cloud_sync_due(last_attempt_ms: u64, now_ms: u64, min_interval_ms: u64) -> bool {
    if now_ms < last_attempt_ms {
        return true;
    }
    now_ms - last_attempt_ms >= min_interval_ms
}

/// Collect every row this device should report.
pub fn collect_rows(scope: SyncScope, now: time::OffsetDateTime) -> Vec<SyncDayRow> {
    let since = match scope {
        SyncScope::Recent { last_sync_at_ms } => Some(recent_since(last_sync_at_ms, now)),
        SyncScope::Full => None,
    };
    let mut rows = Vec::new();
    // Cursor is excluded from Phase 1 — it needs the hybrid local/API reader
    // that comes with Work Session Tracking.
    for provider in [Provider::Claude, Provider::Codex] {
        match query_daily(provider, None, since.as_deref(), None, None) {
            Ok(report) => rows.extend(build_rows(&report, provider)),
            Err(error) => {
                // One provider failing must not cost the other its upload. A
                // Mac with no Codex history at all takes this path every run.
                log::warn!(
                    "cloud sync: {} daily report unavailable: {error}",
                    provider_name(provider)
                );
            }
        }
    }
    rows
}

/// Upload every batch, returning how many rows the server accepted and flagged.
///
/// Stops at the first failure and reports it: a 401 or 403 will not come good
/// on the next batch, and continuing would spend the rate-limit budget learning
/// the same thing repeatedly.
pub fn upload(token: &str, rows: &[SyncDayRow]) -> CloudResult<api::SyncResult> {
    let mut accepted = 0;
    let mut flagged = 0;
    for chunk in batch(rows) {
        let result = api::sync(token, chunk)?;
        accepted += result.accepted;
        flagged += result.flagged;
    }
    Ok(api::SyncResult { accepted, flagged })
}

/// One full sync pass: read the providers, upload what they report.
pub fn run(token: &str, scope: SyncScope) -> CloudResult<api::SyncResult> {
    let rows = collect_rows(scope, time::OffsetDateTime::now_utc());
    if rows.is_empty() {
        // Not an error. A brand new Mac with no Claude or Codex history yet has
        // nothing to say, and saying it with a 400 would surface as "sync
        // failed" for a state that is entirely normal.
        return Ok(api::SyncResult { accepted: 0, flagged: 0 });
    }
    upload(token, &rows)
}

/// Read the stored credential and sync, or report that there is none.
pub fn run_with_stored_token(scope: SyncScope) -> CloudResult<api::SyncResult> {
    let store = crate::cloud::token::device_token_store()
        .map_err(|e| CloudError::Network(e))?;
    match store.read() {
        Ok(Some(token)) => run(&token, scope),
        Ok(None) => Err(CloudError::Unauthorized),
        Err(error) => Err(CloudError::Network(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = include_str!("../../tests/fixtures/ccusage/claude-expected.json");
    const CODEX: &str = include_str!("../../tests/fixtures/ccusage/codex-expected.json");

    fn claude_rows() -> Vec<SyncDayRow> {
        build_rows(&serde_json::from_str(CLAUDE).unwrap(), Provider::Claude)
    }

    fn codex_rows() -> Vec<SyncDayRow> {
        build_rows(&serde_json::from_str(CODEX).unwrap(), Provider::Codex)
    }

    fn find<'a>(rows: &'a [SyncDayRow], day: &str, model: &str) -> &'a SyncDayRow {
        rows.iter()
            .find(|r| r.day == day && r.model == model)
            .unwrap_or_else(|| panic!("no row for {day} / {model}"))
    }

    #[test]
    fn maps_a_claude_day_from_the_real_fixture() {
        let rows = claude_rows();
        let r = find(&rows, "2026-07-13", "claude-sonnet-4-5-20250929");
        assert_eq!(r.provider, "claude");
        assert_eq!(r.input_tokens, 1000);
        assert_eq!(r.output_tokens, 500);
        // cacheCreationTokens is a cache WRITE. Swapping these two misprices the
        // row by 12.5x, since the server weights writes 1.25 and reads 0.10.
        assert_eq!(r.cache_write_tokens, Some(300));
        assert_eq!(r.cache_read_tokens, Some(50));
        assert_eq!(r.active_seconds, 0);
        assert_eq!(r.sessions, 0);
        assert_eq!(r.project_key, None);
        assert_eq!(r.cost_microusd, None);
    }

    #[test]
    fn claude_buckets_are_disjoint_and_are_not_adjusted() {
        // The fixture's own totalTokens proves the buckets do not overlap:
        // 1000 + 500 + 300 + 50 == 1850. So nothing may be subtracted here, and
        // this test fails if someone "helpfully" mirrors the Codex subtraction.
        let rows = claude_rows();
        let r = find(&rows, "2026-07-13", "claude-sonnet-4-5-20250929");
        let total = r.input_tokens
            + r.output_tokens
            + r.cache_write_tokens.unwrap_or(0)
            + r.cache_read_tokens.unwrap_or(0);
        assert_eq!(total, 1850, "must match the fixture's totalTokens");
    }

    #[test]
    fn codex_cached_input_is_not_billed_twice() {
        // THE test of this module. The fixture day has inputTokens 120 which
        // INCLUDES cachedInputTokens 30. Sending 120 alongside a cache_read of
        // 30 would score the cached tokens at 1.10x instead of 0.10x.
        let rows = codex_rows();
        let r = find(&rows, "2026-07-10", "gpt-5.3-codex");
        assert_eq!(r.provider, "codex");
        assert_eq!(r.input_tokens, 90, "120 reported minus 30 cached");
        assert_eq!(r.cache_read_tokens, Some(30));
        assert_eq!(r.output_tokens, 80);
        // Codex has no cache-creation concept.
        assert_eq!(r.cache_write_tokens, None);
    }

    #[test]
    fn codex_reasoning_tokens_are_not_added_to_output() {
        // reasoningOutputTokens is a breakdown OF the output, not an addition to
        // it — which is why the vendored cost function prices output_tokens
        // alone. The fixture row has reasoningOutputTokens 8.
        let rows = codex_rows();
        let r = find(&rows, "2026-07-10", "gpt-5.3-codex");
        assert_eq!(r.output_tokens, 80, "not 88");
    }

    #[test]
    fn codex_reads_its_models_object_not_an_array() {
        // Codex's per-model breakdown is an OBJECT keyed by model name, unlike
        // Claude's modelBreakdowns array. Reading it as an array yields nothing
        // at all, which would look like "this user has no Codex usage".
        let rows = codex_rows();
        assert!(!rows.is_empty());
        assert!(rows.iter().any(|r| r.model == "gpt-5.3-codex"));
        assert!(rows.iter().any(|r| r.model == "gpt-5"));
    }

    #[test]
    fn a_codex_day_with_no_cache_sends_input_unchanged() {
        let rows = codex_rows();
        let r = find(&rows, "2026-07-11", "gpt-5");
        assert_eq!(r.input_tokens, 40);
        assert_eq!(r.output_tokens, 10);
        // Zero cache is omitted rather than sent as 0.
        assert_eq!(r.cache_read_tokens, None);
    }

    #[test]
    fn every_row_carries_a_day_the_server_will_accept() {
        // The server rejects anything that is not YYYY-MM-DD outright.
        for r in claude_rows().into_iter().chain(codex_rows()) {
            assert_eq!(r.day.len(), 10, "{:?}", r.day);
            assert_eq!(r.day.as_bytes()[4], b'-');
            assert_eq!(r.day.as_bytes()[7], b'-');
            assert!(!r.model.is_empty());
            assert!(matches!(r.provider.as_str(), "claude" | "codex"));
        }
    }

    #[test]
    fn rows_with_no_tokens_are_not_sent() {
        let empty = serde_json::json!({
            "daily": [{
                "date": "2026-07-01",
                "modelBreakdowns": [{
                    "modelName": "sonnet", "inputTokens": 0, "outputTokens": 0,
                    "cacheCreationTokens": 0, "cacheReadTokens": 0
                }]
            }]
        });
        assert!(build_rows(&empty, Provider::Claude).is_empty());
    }

    #[test]
    fn a_malformed_report_yields_nothing_rather_than_panicking() {
        // Local tracking must survive a provider writing something unexpected.
        for junk in [
            serde_json::json!({}),
            serde_json::json!({"daily": "not an array"}),
            serde_json::json!({"daily": [{"no": "date"}]}),
            serde_json::json!({"daily": [{"date": "2026-07-01"}]}),
            serde_json::json!(null),
        ] {
            assert!(build_rows(&junk, Provider::Claude).is_empty());
            assert!(build_rows(&junk, Provider::Codex).is_empty());
        }
    }

    #[test]
    fn cached_exceeding_input_does_not_wrap() {
        // A malformed log must not produce u64::MAX and take rank 1.
        let odd = serde_json::json!({
            "daily": [{
                "date": "2026-07-01",
                "models": { "gpt-5": { "inputTokens": 10, "cachedInputTokens": 99, "outputTokens": 1 } }
            }]
        });
        let rows = build_rows(&odd, Provider::Codex);
        assert_eq!(rows[0].input_tokens, 0);
    }

    #[test]
    fn batches_never_exceed_the_servers_limit() {
        let source = claude_rows();
        let one = find(&source, "2026-07-13", "claude-sonnet-4-5-20250929").clone();
        let rows = vec![one; 250];
        let batches = batch(&rows);
        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0].len(), 100);
        assert_eq!(batches[2].len(), 50);
        assert!(batches.iter().all(|b| !b.is_empty() && b.len() <= MAX_ROWS_PER_SYNC));
    }

    #[test]
    fn an_empty_payload_produces_no_batches() {
        // upload() must then make no request at all rather than send an empty
        // one, which the server answers with a 400.
        assert!(batch(&[]).is_empty());
    }

    #[test]
    fn recent_since_reaches_back_a_week_in_ccusages_format() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_785_000_000).unwrap();
        let since = recent_since(None, now);
        assert_eq!(since.len(), 8, "ccusage wants YYYYMMDD, not YYYY-MM-DD");
        assert!(since.chars().all(|c| c.is_ascii_digit()));
        // 2026-07-25 minus 7 days.
        assert_eq!(since, "20260718");
    }

    #[test]
    fn recent_since_handles_a_month_boundary() {
        // 2026-07-03 -> 2026-06-26, not "20260703"-7 done as arithmetic on the
        // day component.
        let now = time::OffsetDateTime::from_unix_timestamp(1_783_100_000).unwrap();
        assert_eq!(recent_since(None, now), "20260626");
    }

    /// The gap this whole change exists to close: nothing re-sends a day once it
    /// falls out of the rolling window, because only sign-in asks for
    /// everything. Three weeks with the app shut therefore left a permanent hole
    /// in the cloud history while the local logs still had every day of it.
    #[test]
    fn recent_since_reaches_back_to_the_last_sync_when_that_is_older_than_a_week() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_785_000_000).unwrap(); // 2026-07-25
        // Synced 21 days before `now`, then the app was closed.
        let last = (1_785_000_000 - 21 * 86_400) * 1_000;
        // A day of margin past the last sync, so the day the sync itself landed
        // on is re-sent rather than trusted to have been complete at the time.
        assert_eq!(recent_since(Some(last), now), "20260703");
    }

    #[test]
    fn recent_since_keeps_the_week_floor_when_the_last_sync_is_recent() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_785_000_000).unwrap();
        // Synced two days ago: the week floor is the wider of the two, so it wins.
        let last = (1_785_000_000 - 2 * 86_400) * 1_000;
        assert_eq!(recent_since(Some(last), now), "20260718");
    }

    #[test]
    fn recent_since_ignores_a_last_sync_in_the_future() {
        // A clock that jumped, or a restored backup. Trusting it would narrow the
        // window to nothing and quietly stop uploading.
        let now = time::OffsetDateTime::from_unix_timestamp(1_785_000_000).unwrap();
        let last = (1_785_000_000 + 30 * 86_400) * 1_000;
        assert_eq!(recent_since(Some(last), now), "20260718");
    }

    #[test]
    fn an_attempt_clock_of_zero_reads_as_due() {
        // `last_attempt_ms == 0` is the in-memory clock's state for "no attempt
        // yet this launch", and this is what makes the first tick that reaches
        // `maybe_sync_cloud` always due. It is NOT the same as "always due at
        // launch": `start_auto_update_scheduler` waits a full probe interval
        // before the first tick fires at all, so a session shorter than that
        // interval never reaches this check in the first place. See the doc
        // comment on `LAST_CLOUD_SYNC_ATTEMPT_MS` in `lib.rs`.
        assert!(cloud_sync_due(0, 1_785_000_000_000, CLOUD_SYNC_MIN_INTERVAL_MS));
    }

    #[test]
    fn a_sync_inside_the_hour_is_not_due_again() {
        let last = 1_785_000_000_000u64;
        // 59 minutes later: the probe tick has fired four times by now at the
        // default 15-minute interval, and none of them may sync.
        assert!(!cloud_sync_due(last, last + 59 * 60_000, CLOUD_SYNC_MIN_INTERVAL_MS));
        // Exactly on the hour is due — the boundary is inclusive.
        assert!(cloud_sync_due(last, last + 60 * 60_000, CLOUD_SYNC_MIN_INTERVAL_MS));
        assert!(cloud_sync_due(last, last + 61 * 60_000, CLOUD_SYNC_MIN_INTERVAL_MS));
    }

    #[test]
    fn a_clock_that_jumped_backwards_makes_sync_due_rather_than_stalling_it() {
        // A restored backup or a corrected clock. Subtracting would saturate to
        // zero and hold sync off for up to an hour; worse, a clock set far
        // forward and then back would hold it off indefinitely. recent_since
        // takes the same view of a last-sync time in the future, for the same
        // reason: a bad clock must never quietly stop uploading.
        let last = 1_785_000_000_000u64;
        assert!(cloud_sync_due(last, last - 30 * 86_400_000, CLOUD_SYNC_MIN_INTERVAL_MS));
    }

    #[test]
    fn the_cloud_floor_is_independent_of_and_above_the_probe_interval() {
        // The probe cadence is user-configurable and defaults to 15 minutes;
        // the server rate-limits. If someone ever "simplifies" this by reusing
        // the probe interval, this is where it is caught.
        assert_eq!(CLOUD_SYNC_MIN_INTERVAL_MS, 3_600_000);
        let default_probe_ms =
            crate::local_http_api::cache::DEFAULT_AUTO_UPDATE_INTERVAL_MINUTES * 60 * 1_000;
        assert!(
            CLOUD_SYNC_MIN_INTERVAL_MS > default_probe_ms,
            "cloud sync must be rarer than the probe it rides on"
        );
    }

    #[test]
    fn a_launch_syncs_only_when_the_last_successful_one_is_stale() {
        // The launch check reuses cloud_sync_due, but reads the PERSISTED
        // last-success time rather than the in-memory attempt clock. This test
        // pins the rule in the units that clock is actually stored in
        // (milliseconds, via cloud.lastSuccessfulSyncAt).
        let now = 1_785_000_000_000u64;

        // Never synced — the settings key is absent, which the caller maps to 0.
        assert!(cloud_sync_due(0, now, CLOUD_SYNC_MIN_INTERVAL_MS));

        // Synced two hours ago: stale, so opening the app uploads.
        assert!(cloud_sync_due(now - 2 * 60 * 60 * 1_000, now, CLOUD_SYNC_MIN_INTERVAL_MS));

        // Synced ten minutes ago: quitting and reopening must NOT re-upload.
        // This is the whole reason the launch sync is conditional.
        assert!(!cloud_sync_due(now - 10 * 60 * 1_000, now, CLOUD_SYNC_MIN_INTERVAL_MS));
    }
}
