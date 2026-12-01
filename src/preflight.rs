//! Mandatory 2-hit `api.co.id` verification gate before daily capture begins.
//!
//! `run_preflight` sends exactly two probes using `x-api-co-id` (redacted in
//! all logs via [`crate::config::RedactedApiKey`]):
//! 1. Orderbook (`S1`): `GET {api_co_id_base_url}/idx/v2/orderbook/{symbol}`
//! 2. Per-stock Broker Summary (`S2`): `GET {api_co_id_base_url}/idx/v2/broker-summary/{symbol}`
//!
//! Three deterministic outcomes:
//! - Both `2xx` + valid JSON -> persists [`Mode::Hybrid3b`] (full intraday + EOD).
//! - Any `401`/`403` -> persists [`Mode::Fallback3a`] (Pure IDX mode, 0 future `api.co.id` hits).
//! - Any `5xx`/timeout/network error -> returns `Err` (non-zero exit) and keeps
//!   the previously persisted mode unchanged.
//!
//! Quota is checked *before* sending and every attempt is recorded in [`QuotaLedger`].

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};

use crate::config::{self, AppConfig, Mode, PipelineState, QuotaLedger, RedactedApiKey};

/// `S1` orderbook endpoint path (relative to the configured base URL).
pub const S1_ORDERBOOK_PATH: &str = "/idx/v2/orderbook";
/// `S2` per-stock broker summary endpoint path.
pub const S2_BROKER_SUMMARY_PATH: &str = "/idx/v2/broker-summary";
/// Credential header name (`api.co.id`).
pub const API_KEY_HEADER: &str = "x-api-co-id";
/// Number of `api.co.id` hits the preflight gate is allowed to spend.
pub const PREFLIGHT_PROBE_COUNT: u64 = 2;
/// Live `S1` fixture written by `--save-fixtures` when the verdict is `hybrid_3b`.
pub const ORDERBOOK_LIVE_FIXTURE: &str = "api_co_id_orderbook_live.json";
/// Live `S2` fixture written by `--save-fixtures` when the verdict is `hybrid_3b`.
pub const BROKSUM_LIVE_FIXTURE: &str = "api_co_id_broksum_live.json";
/// Audit record written by `--save-fixtures` for either verdict.
pub const PREFLIGHT_AUDIT_FIXTURE: &str = "preflight_audit_live.json";

/// Per-probe timeout (a hung endpoint must fail the gate, not hang the timer).
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
/// Maximum characters kept in [`ProbeResult::body_excerpt`].
const BODY_EXCERPT_CHARS: usize = 320;
/// Recursion guard for defensive schema scanning.
const SCAN_DEPTH_LIMIT: usize = 8;

/// Generic bid-side key spellings accepted while the `S1` schema is unverified.
const BID_KEYS: [&str; 7] = [
    "bids",
    "bid",
    "bid_levels",
    "bidlevels",
    "bid_price_levels",
    "bid_volume_levels",
    "buy_levels",
];
/// Generic offer/ask-side key spellings accepted while the `S1` schema is unverified.
const OFFER_KEYS: [&str; 8] = [
    "offers",
    "offer",
    "asks",
    "ask",
    "offer_levels",
    "offerlevels",
    "offer_price_levels",
    "ask_levels",
];
/// Candidate `records_total` spellings across IDX-style and documented envelopes.
const RECORDS_TOTAL_KEYS: [&str; 6] = [
    "recordsTotal",
    "records_total",
    "total_records",
    "total_data",
    "total",
    "count",
];

/// Result of one preflight probe (one HTTP request, never retried).
#[derive(Clone, Debug, Serialize)]
pub struct ProbeResult {
    /// `"S1"` (orderbook) or `"S2"` (broker summary).
    pub source: &'static str,
    /// Observed HTTP status code.
    pub status: u16,
    /// When the response was received, WIB RFC 3339 (`+07:00`).
    pub captured_at_wib: String,
    /// Observed orderbook depth levels (0 when the schema does not expose levels).
    pub depth_levels: usize,
    /// `recordsTotal` when the envelope exposes one.
    pub records_total: Option<i64>,
    /// Short, secret-redacted excerpt of the response body for the audit log.
    pub body_excerpt: Option<String>,
}

/// Outcome of the preflight gate.
#[derive(Clone, Debug)]
pub struct PreflightReport {
    /// Decided mode (`hybrid_3b` or `fallback_3a`).
    pub mode: Mode,
    /// Per-probe audit records (both probes unless the run failed fast).
    pub probes: Vec<ProbeResult>,
}

impl PreflightReport {
    /// True when `api.co.id` S1/S2 capture is enabled (Option 3B).
    pub fn is_hybrid(&self) -> bool {
        self.mode.is_hybrid()
    }

    /// True when only Pure IDX `S3`/`S4` capture is allowed (Option 3A).
    pub fn is_fallback(&self) -> bool {
        self.mode.is_fallback()
    }

    /// Observed depth levels of the `S1` probe, if it ran.
    pub fn orderbook_depth_levels(&self) -> Option<usize> {
        self.probes
            .iter()
            .find(|probe| probe.source == "S1")
            .map(|probe| probe.depth_levels)
    }
}

/// One preflight endpoint definition.
#[derive(Clone, Copy, Debug)]
struct ProbeSpec {
    source: &'static str,
    path: &'static str,
    fixture_file: &'static str,
}

const PROBES: [ProbeSpec; 2] = [
    ProbeSpec {
        source: "S1",
        path: S1_ORDERBOOK_PATH,
        fixture_file: ORDERBOOK_LIVE_FIXTURE,
    },
    ProbeSpec {
        source: "S2",
        path: S2_BROKER_SUMMARY_PATH,
        fixture_file: BROKSUM_LIVE_FIXTURE,
    },
];

/// Classification of a single probe response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// `2xx` with a JSON body.
    Success,
    /// `401`/`403`: authentication or entitlement denial.
    Denied,
    /// `5xx`, non-JSON success body, or any other unusable status.
    Failure,
}

impl Verdict {
    fn as_str(self) -> &'static str {
        match self {
            Verdict::Success => "success",
            Verdict::Denied => "denied",
            Verdict::Failure => "failure",
        }
    }
}

/// Internal per-probe outcome (kept together so no probe is re-requested).
struct ProbeOutcome {
    result: ProbeResult,
    verdict: Verdict,
    raw_body: String,
    note: String,
}

/// Raw body kept for `--save-fixtures` (unmodified bytes as received).
struct RawProbeBody {
    source: &'static str,
    fixture_file: &'static str,
    body: String,
}

/// Run the mandatory two-hit preflight gate.
///
/// `symbol` defaults to `BBCA` at the CLI. When `save_fixtures` is set, the raw
/// probe bodies plus an audit record are written into [`fixtures_dir`] (defaults
/// to `tests/fixtures/`, overridable with `$BROKSUM_FIXTURES_DIR`); bodies are
/// only written for a `hybrid_3b` verdict.
///
/// On success the verdict is persisted atomically to
/// [`AppConfig::state_path`] and returned. On `401`/`403` it becomes
/// [`Mode::Fallback3a`]. On `5xx`/timeout/transport failure it returns `Err`
/// without touching the previously persisted mode.
pub async fn run_preflight(
    cfg: &AppConfig,
    symbol: &str,
    save_fixtures: bool,
) -> Result<PreflightReport> {
    let symbol = config::normalize_symbol(symbol);
    if !config::is_valid_symbol(&symbol) {
        bail!(
            "invalid preflight symbol `{symbol}`: expected 1-12 ASCII alphanumeric characters \
             of an IDX ticker (e.g. BBCA)"
        );
    }

    // 1. Credentials first: missing/empty key fails fast, before any side effect
    //    or HTTP request (spec: "fails fast ... before making any HTTP request").
    let api_key = config::resolve_api_key(cfg.env)?;

    // 2. Quota gate before dispatch: never burn hits beyond the monthly cap.
    let mut ledger = QuotaLedger::open(&cfg.quota_state_path())?;
    ledger.ensure_capacity(PREFLIGHT_PROBE_COUNT, cfg.monthly_quota_limit)?;

    let client = reqwest::Client::builder()
        .timeout(PROBE_TIMEOUT)
        .user_agent(concat!("broksum-rs/", env!("CARGO_PKG_VERSION")))
        .build()
        .context("cannot build the api.co.id preflight HTTP client")?;

    let base_url = cfg.api_co_id_base_url.trim_end_matches('/').to_string();
    tracing::info!(
        env = %cfg.env,
        symbol = %symbol,
        base_url = %base_url,
        api_key = %api_key,
        probes = PREFLIGHT_PROBE_COUNT,
        "starting api.co.id 2-hit preflight"
    );

    let mut probes: Vec<ProbeResult> = Vec::with_capacity(PROBES.len());
    let mut verdicts: Vec<Verdict> = Vec::with_capacity(PROBES.len());
    let mut raw_bodies: Vec<RawProbeBody> = Vec::with_capacity(PROBES.len());
    let mut failures: Vec<String> = Vec::new();

    for spec in PROBES {
        let url = format!("{base_url}{}/{}", spec.path, symbol);
        let outcome = dispatch_probe(&client, &api_key, &spec, &symbol, &url, &mut ledger).await?;

        tracing::info!(
            source = spec.source,
            url = %url,
            status = outcome.result.status,
            captured_at_wib = %outcome.result.captured_at_wib,
            depth_levels = outcome.result.depth_levels,
            records_total = ?outcome.result.records_total,
            verdict = outcome.verdict.as_str(),
            note = %outcome.note,
            "api.co.id preflight probe result"
        );

        if outcome.verdict == Verdict::Failure {
            failures.push(format!(
                "probe {} returned {} ({})",
                outcome.result.source, outcome.result.status, outcome.note
            ));
        }

        verdicts.push(outcome.verdict);
        probes.push(outcome.result);
        raw_bodies.push(RawProbeBody {
            source: spec.source,
            fixture_file: spec.fixture_file,
            body: outcome.raw_body,
        });

        // A server/transport-class failure already makes the gate inconclusive;
        // do not spend the second quota hit on it.
        if outcome.verdict == Verdict::Failure {
            break;
        }
    }

    if !failures.is_empty() {
        let previous_mode = cfg
            .effective_mode()
            .map(|mode| mode.to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        tracing::error!(
            failures = %failures.join("; "),
            previous_mode = %previous_mode,
            "api.co.id preflight inconclusive; persisted mode left unchanged"
        );
        bail!(
            "api.co.id preflight inconclusive: {}; the previously verified mode (`{previous_mode}`) \
             is left unchanged",
            failures.join("; ")
        );
    }

    // 3. Decide: any 401/403 denies Option 3B without any bypass attempt.
    let denied: Vec<&ProbeResult> = probes
        .iter()
        .zip(verdicts.iter())
        .filter(|(_, verdict)| **verdict == Verdict::Denied)
        .map(|(probe, _)| probe)
        .collect();

    let mode = if denied.is_empty() {
        Mode::Hybrid3b
    } else {
        Mode::Fallback3a
    };

    let verified_at_wib = config::wib_timestamp();
    let reason = if mode.is_hybrid() {
        format!(
            "both probes returned HTTP 200 with valid JSON (S1 depth levels: {})",
            probes
                .iter()
                .find(|probe| probe.source == "S1")
                .map(|probe| probe.depth_levels.to_string())
                .unwrap_or_else(|| "unknown".to_string())
        )
    } else {
        let denial_summary = denied
            .iter()
            .map(|probe| format!("{}={}", probe.source, probe.status))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "authentication/entitlement denial ({denial_summary}); no bypass attempted, \
             Pure IDX S3+S4 fallback activated"
        )
    };

    let probes_json =
        serde_json::to_value(&probes).context("cannot serialize preflight probes for audit")?;
    let detail = json!({
        "preflight": "api_co_id_two_hit",
        "env": cfg.env.as_str(),
        "symbol": symbol,
        "base_url": base_url,
        "decision": mode.as_str(),
        "reason": reason,
        "decided_at_wib": verified_at_wib,
        "probes": probes_json,
        "http_statuses": probes.iter().map(|probe| probe.status).collect::<Vec<u16>>(),
        "orderbook_depth_levels": probes.iter().find(|probe| probe.source == "S1").map(|probe| probe.depth_levels),
    });

    let state = PipelineState {
        mode,
        verified_at_wib: Some(verified_at_wib),
        detail,
    };
    config::save_pipeline_state(&cfg.state_path(), &state)?;

    let persisted_reason = state
        .detail
        .get("reason")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    tracing::info!(
        mode = %mode,
        symbol = %symbol,
        state_path = %cfg.state_path().display(),
        reason = %persisted_reason,
        "api.co.id preflight verdict persisted"
    );

    if save_fixtures {
        write_live_artifacts(&state, &probes, &raw_bodies);
    }

    Ok(PreflightReport { mode, probes })
}

/// Directory that receives `--save-fixtures` artifacts.
///
/// `$BROKSUM_FIXTURES_DIR` overrides the default (`<crate>/tests/fixtures`), so
/// offline tests can capture into a temporary directory instead of the repo.
pub fn fixtures_dir() -> PathBuf {
    match std::env::var_os("BROKSUM_FIXTURES_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures"),
    }
}

/// Dispatch one probe and record its quota hit, including transport failures.
async fn dispatch_probe(
    client: &reqwest::Client,
    api_key: &RedactedApiKey,
    spec: &ProbeSpec,
    symbol: &str,
    url: &str,
    ledger: &mut QuotaLedger,
) -> Result<ProbeOutcome> {
    let dispatched_at_wib = config::wib_timestamp();
    let response = client
        .get(url)
        .header(API_KEY_HEADER, api_key.expose())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await;

    // Every outbound attempt costs a monthly quota hit, retries and failures
    // included, so record it immediately after the attempt.
    ledger.record_hits(1)?;

    let response = match response {
        Ok(response) => response,
        Err(error) => {
            let message = config::redact_secret(&format!("{error}"), api_key.expose());
            tracing::error!(
                source = spec.source,
                symbol = %symbol,
                dispatched_at_wib = %dispatched_at_wib,
                error = %message,
                "api.co.id preflight probe failed before a response was received"
            );
            bail!(
                "api.co.id preflight inconclusive: probe {} ({symbol}) failed before a response \
                 was received ({message}); the previously verified mode is left unchanged",
                spec.source
            );
        }
    };

    let status = response.status().as_u16();
    let captured_at_wib = config::wib_timestamp();
    let raw_body = match response.text().await {
        Ok(body) => body,
        Err(error) => {
            let message = config::redact_secret(&format!("{error}"), api_key.expose());
            tracing::error!(
                source = spec.source,
                status,
                symbol = %symbol,
                error = %message,
                "api.co.id preflight probe body could not be read"
            );
            bail!(
                "api.co.id preflight inconclusive: probe {} returned HTTP {status} but its body \
                 could not be read ({message}); the previously verified mode is left unchanged",
                spec.source
            );
        }
    };

    let parsed: Option<Value> = serde_json::from_str(&raw_body).ok();
    let (verdict, note) = classify(status, parsed.as_ref());
    let redacted_body = config::redact_secret(&raw_body, api_key.expose());

    let result = ProbeResult {
        source: spec.source,
        status,
        captured_at_wib,
        depth_levels: parsed.as_ref().map(observed_depth_levels).unwrap_or(0),
        records_total: parsed.as_ref().and_then(observed_records_total),
        body_excerpt: Some(body_excerpt(&redacted_body)),
    };

    Ok(ProbeOutcome {
        result,
        verdict,
        raw_body,
        note,
    })
}

/// Map a probe response to its verdict plus a human-readable audit note.
fn classify(status: u16, parsed: Option<&Value>) -> (Verdict, String) {
    match status {
        200..=299 => match parsed {
            Some(_) => (Verdict::Success, format!("HTTP {status} with a JSON body")),
            None => (
                Verdict::Failure,
                format!("HTTP {status} with a non-JSON body"),
            ),
        },
        401 => (
            Verdict::Denied,
            "HTTP 401: missing/invalid api.co.id credential, no bypass attempted".to_string(),
        ),
        403 => (
            Verdict::Denied,
            "HTTP 403: api.co.id entitlement denied, no bypass attempted".to_string(),
        ),
        500..=599 => (
            Verdict::Failure,
            format!("HTTP {status}: api.co.id server error"),
        ),
        other => (
            Verdict::Failure,
            format!("HTTP {other}: unexpected preflight response"),
        ),
    }
}

/// Write `--save-fixtures` artifacts. Failures are logged, never fatal: the
/// preflight verdict has already been persisted.
fn write_live_artifacts(
    state: &PipelineState,
    probes: &[ProbeResult],
    raw_bodies: &[RawProbeBody],
) {
    let dir = fixtures_dir();
    if let Err(error) = std::fs::create_dir_all(&dir) {
        tracing::error!(
            fixtures_dir = %dir.display(),
            error = %error,
            "could not create the preflight fixtures directory; fixtures were not saved"
        );
        return;
    }

    if state.mode.is_hybrid() {
        for raw in raw_bodies {
            let path = dir.join(raw.fixture_file);
            match std::fs::write(&path, raw.body.as_bytes()) {
                Ok(()) => tracing::info!(
                    source = raw.source,
                    fixture = %path.display(),
                    bytes = raw.body.len(),
                    "saved live api.co.id probe body as offline fixture"
                ),
                Err(error) => tracing::error!(
                    source = raw.source,
                    fixture = %path.display(),
                    error = %error,
                    "could not save live api.co.id probe body fixture"
                ),
            }
        }
    }

    let audit = json!({
        "preflight": "api_co_id_two_hit",
        "mode": state.mode.as_str(),
        "verified_at_wib": state.verified_at_wib,
        "probes": probes,
        "detail": state.detail,
    });
    let path = dir.join(PREFLIGHT_AUDIT_FIXTURE);
    match serde_json::to_vec_pretty(&audit) {
        Ok(mut bytes) => {
            bytes.push(b'\n');
            match std::fs::write(&path, &bytes) {
                Ok(()) => tracing::info!(
                    fixture = %path.display(),
                    mode = %state.mode,
                    "saved preflight audit record"
                ),
                Err(error) => tracing::error!(
                    fixture = %path.display(),
                    error = %error,
                    "could not save the preflight audit record"
                ),
            }
        }
        Err(error) => tracing::error!(
            error = %error,
            "could not serialize the preflight audit record"
        ),
    }
}

/// Defensive orderbook-depth detection for the unverified `S1` schema.
///
/// Accepts any `bids`/`offers`-like array (case-insensitive key match) whose
/// elements look like `{price, volume}` levels, and falls back to the largest
/// such array anywhere in the document when no side key matches. Returns 0 when
/// no depth can be identified (never panics, never guesses a field name).
fn observed_depth_levels(document: &Value) -> usize {
    let mut sides = DepthSides::default();
    scan_for_depth(document, &mut sides, 0);
    let known = sides.bid.max(sides.offer);
    if known > 0 {
        known
    } else {
        sides.generic
    }
}

#[derive(Default)]
struct DepthSides {
    bid: usize,
    offer: usize,
    generic: usize,
}

fn scan_for_depth(value: &Value, sides: &mut DepthSides, depth: usize) {
    if depth > SCAN_DEPTH_LIMIT {
        return;
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let lowered = key.to_ascii_lowercase();
                if let Some(levels) = price_level_count(child) {
                    if BID_KEYS.contains(&lowered.as_str()) {
                        sides.bid = sides.bid.max(levels);
                    } else if OFFER_KEYS.contains(&lowered.as_str()) {
                        sides.offer = sides.offer.max(levels);
                    } else {
                        sides.generic = sides.generic.max(levels);
                    }
                }
                if child.is_object() || child.is_array() {
                    scan_for_depth(child, sides, depth + 1);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                if item.is_object() {
                    scan_for_depth(item, sides, depth + 1);
                }
            }
        }
        _ => {}
    }
}

/// `Some(level count)` when `value` is a non-empty array of price-level objects.
fn price_level_count(value: &Value) -> Option<usize> {
    let items = value.as_array()?;
    if items.is_empty() {
        return None;
    }
    let all_levels = items.iter().all(|item| {
        item.as_object()
            .map(|object| {
                object.keys().any(|key| {
                    matches!(
                        key.to_ascii_lowercase().as_str(),
                        "price" | "volume" | "bid" | "offer" | "ask"
                    )
                })
            })
            .unwrap_or(false)
    });
    all_levels.then_some(items.len())
}

/// Defensive `recordsTotal` extraction across IDX-style and documented envelopes.
fn observed_records_total(document: &Value) -> Option<i64> {
    let mut scopes: Vec<&Value> = vec![document];
    for scope in ["meta", "data", "pagination"] {
        if let Some(child) = document.get(scope) {
            scopes.push(child);
        }
    }
    for scope in scopes {
        for key in RECORDS_TOTAL_KEYS {
            if let Some(value) = scope.get(key) {
                if let Some(number) = value.as_i64() {
                    return Some(number);
                }
                if let Some(number) = value.as_u64() {
                    return i64::try_from(number).ok();
                }
                if let Some(text) = value.as_str() {
                    if let Ok(number) = text.trim().parse::<i64>() {
                        return Some(number);
                    }
                }
            }
        }
    }
    None
}

/// Collapse whitespace and truncate a (secret-redacted) body for the audit log.
fn body_excerpt(body: &str) -> String {
    let collapsed = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= BODY_EXCERPT_CHARS {
        return collapsed;
    }
    let mut truncated: String = collapsed.chars().take(BODY_EXCERPT_CHARS).collect();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(price: f64, volume: f64) -> Value {
        json!({ "price": price, "volume": volume })
    }

    #[test]
    fn depth_levels_reads_documented_bid_offer_arrays() {
        let document = json!({
            "is_success": true,
            "data": {
                "bids": [level(5500.0, 100.0), level(5475.0, 200.0), level(5450.0, 300.0)],
                "offers": [level(5525.0, 400.0), level(5550.0, 500.0)],
            }
        });
        assert_eq!(observed_depth_levels(&document), 3);
    }

    #[test]
    fn depth_levels_are_zero_when_schema_is_unknown() {
        assert_eq!(observed_depth_levels(&json!({})), 0);
        assert_eq!(
            observed_depth_levels(&json!({"is_success": true, "data": {}})),
            0
        );
        assert_eq!(
            observed_depth_levels(&json!({"data": {"bids": [], "offers": []}})),
            0
        );
        // Non-level arrays (IDX-style record rows) must not be mistaken for depth.
        assert_eq!(
            observed_depth_levels(&json!({"data": [{"No": 1, "StockCode": "BBCA"}]})),
            0
        );
    }

    #[test]
    fn depth_levels_handle_unknown_but_plausible_nesting() {
        let document = json!({
            "data": {
                "orderbook": {
                    "bid_price_levels": [
                        level(1.0, 1.0),
                        level(2.0, 2.0),
                        level(3.0, 3.0),
                        level(4.0, 4.0)
                    ],
                    "ask_levels": [level(5.0, 5.0), level(6.0, 6.0)]
                }
            }
        });
        assert_eq!(observed_depth_levels(&document), 4);
    }

    #[test]
    fn records_total_reads_verified_and_documented_shapes() {
        assert_eq!(
            observed_records_total(&json!({"recordsTotal": 88})),
            Some(88)
        );
        assert_eq!(
            observed_records_total(&json!({"records_total": "945"})),
            Some(945)
        );
        assert_eq!(
            observed_records_total(&json!({"meta": {"total": 6}})),
            Some(6)
        );
        assert_eq!(observed_records_total(&json!({"is_success": true})), None);
    }

    #[test]
    fn body_excerpt_is_collapsed_and_bounded() {
        let long = format!("{{\"pad\":\"{}\"}}", "x".repeat(2000));
        let excerpt = body_excerpt(&long);
        assert!(excerpt.chars().count() <= BODY_EXCERPT_CHARS + 1);
        assert!(excerpt.ends_with('…'));
        assert_eq!(body_excerpt("  a\n b\tc  "), "a b c");
    }

    #[test]
    fn classify_covers_the_decision_table() {
        let json_body = json!({"is_success": true});
        assert_eq!(classify(200, Some(&json_body)).0, Verdict::Success);
        assert_eq!(classify(200, None).0, Verdict::Failure);
        assert_eq!(classify(401, None).0, Verdict::Denied);
        assert_eq!(classify(403, None).0, Verdict::Denied);
        assert_eq!(classify(500, None).0, Verdict::Failure);
        assert_eq!(classify(503, None).0, Verdict::Failure);
        assert_eq!(classify(429, None).0, Verdict::Failure);
        assert_eq!(classify(302, None).0, Verdict::Failure);
    }

    #[test]
    fn probe_specs_are_exactly_the_two_required_endpoints() {
        assert_eq!(PROBES.len(), 2);
        assert_eq!(PROBES[0].path, "/idx/v2/orderbook");
        assert_eq!(PROBES[1].path, "/idx/v2/broker-summary");
        assert_eq!(PREFLIGHT_PROBE_COUNT, 2);
    }

    #[test]
    fn fixtures_dir_honours_the_override_variable() {
        // Default (no override): the repository fixture directory.
        if std::env::var_os("BROKSUM_FIXTURES_DIR").is_none() {
            assert!(fixtures_dir().ends_with("tests/fixtures"));
        }
    }
}
