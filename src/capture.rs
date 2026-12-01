//! Scheduled market-slot dispatcher (`pre-open`, `mid-day`, `pre-close`,
//! `eod-broksum`, `eod-idx`).
//!
//! Maps each time slot to its data source and writes raw JSON to [`staging`]:
//! - `pre-open` (08:55), `mid-day` (12:00), `pre-close` (15:55 WIB) -> fetches
//!   `api.co.id` Orderbook (`S1`) for every watchlist stock.
//! - `eod-broksum` (16:30 WIB) -> fetches `api.co.id` Broker Summary (`S2`) per watchlist stock.
//! - `eod-idx` (21:55 WIB) -> fetches IDX public Stock Summary (`S3`) + Broker
//!   Summary (`S4`) for the whole market (runs in *both* 3B and 3A modes).
//!
//! Built-in safeguards:
//! - Mode `fallback_3a` skips `api.co.id` slots with zero requests (exit 0);
//!   `unverified` refuses them and tells you to run `preflight` first.
//! - Non-trading days (IDX `HTTP 200` with `recordsTotal: 0`) are staged cleanly
//!   with [`CaptureOutcome::non_trading`] = `true` and exit 0 (no retry loop).
//! - `--and-load` chaining is handled in `src/main.rs` after capture succeeds.

use std::path::PathBuf;
use std::str::FromStr;

use anyhow::{anyhow, bail, Context, Result};

use crate::config::{self, AppConfig, Mode};
use crate::http::{api_co_id, idx};
use crate::staging::{self, ManifestEntry};

/// One scheduled market slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// 08:55 WIB — pre-open auction snapshot (`S1`).
    PreOpen,
    /// 12:00 WIB — mid-day snapshot (`S1`).
    MidDay,
    /// 15:55 WIB — pre-close snapshot (`S1`).
    PreClose,
    /// 16:30 WIB — end-of-day per-stock broker summary (`S2`).
    EodBroksum,
    /// 21:55 WIB — end-of-day IDX public market-wide summaries (`S3` + `S4`).
    EodIdx,
}

impl Slot {
    /// CLI / log spelling (`pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx`).
    pub fn as_str(self) -> &'static str {
        match self {
            Slot::PreOpen => "pre-open",
            Slot::MidDay => "mid-day",
            Slot::PreClose => "pre-close",
            Slot::EodBroksum => "eod-broksum",
            Slot::EodIdx => "eod-idx",
        }
    }

    /// Staging / manifest spelling (`pre_open`, `mid_day`, `pre_close`,
    /// `eod_broksum`, `eod_idx`) — frozen by design Decision 2.
    pub fn label(self) -> &'static str {
        match self {
            Slot::PreOpen => "pre_open",
            Slot::MidDay => "mid_day",
            Slot::PreClose => "pre_close",
            Slot::EodBroksum => "eod_broksum",
            Slot::EodIdx => "eod_idx",
        }
    }

    /// `true` for the three intraday (`S1`) slots.
    pub fn is_intraday(self) -> bool {
        matches!(self, Slot::PreOpen | Slot::MidDay | Slot::PreClose)
    }

    /// `true` when the slot needs `api.co.id` (`S1`/`S2`) rather than IDX public.
    pub fn uses_api_co_id(self) -> bool {
        matches!(
            self,
            Slot::PreOpen | Slot::MidDay | Slot::PreClose | Slot::EodBroksum
        )
    }
}

impl std::fmt::Display for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Slot {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        let normalized = value.trim().to_ascii_lowercase().replace('_', "-");
        match normalized.as_str() {
            "pre-open" | "preopen" => Ok(Slot::PreOpen),
            "mid-day" | "midday" => Ok(Slot::MidDay),
            "pre-close" | "preclose" => Ok(Slot::PreClose),
            "eod-broksum" | "eodbroksum" => Ok(Slot::EodBroksum),
            "eod-idx" | "eodidx" => Ok(Slot::EodIdx),
            other => bail!(
                "unknown capture slot `{other}`: expected one of pre-open, mid-day, pre-close, \
                 eod-broksum, eod-idx"
            ),
        }
    }
}

/// Resolve `--date` to a `YYYYMMDD` key.
///
/// `None` means "today in Asia/Jakarta" (WIB), never the host's local timezone.
/// An explicit value must be 8 digits forming a real calendar date.
pub fn resolve_date_key(date: Option<&str>) -> Result<String> {
    match date {
        Some(raw) => {
            let trimmed = raw.trim();
            validate_date_key(trimmed)?;
            Ok(trimmed.to_string())
        }
        None => Ok(config::now_wib().format("%Y%m%d").to_string()),
    }
}

/// Validate that `date_key` is a real `YYYYMMDD` calendar date.
pub fn validate_date_key(date_key: &str) -> Result<()> {
    if date_key.len() != 8 || !date_key.chars().all(|character| character.is_ascii_digit()) {
        bail!("invalid --date `{date_key}`: expected 8 digits in YYYYMMDD form (e.g. 20261120)");
    }
    chrono::NaiveDate::parse_from_str(date_key, "%Y%m%d").map_err(|error| {
        anyhow!("invalid --date `{date_key}`: {error} (expected a real calendar date YYYYMMDD)")
    })?;
    Ok(())
}

/// Result of one capture run.
#[derive(Clone, Debug)]
pub struct CaptureOutcome {
    /// The slot that ran.
    pub slot: Slot,
    /// Resolved trading date key (`YYYYMMDD`).
    pub date_key: String,
    /// Every staged raw file (absolute or configured-root-relative).
    pub files: Vec<PathBuf>,
    /// `true` when IDX reported a non-trading day (`recordsTotal: 0`); the empty
    /// payloads were still staged and the capture is a success (exit 0).
    pub non_trading: bool,
    /// Set when the slot was skipped without any request (e.g. `fallback_3a`);
    /// the run is still a success (exit 0).
    pub skipped: Option<String>,
    /// `recordsTotal` of the `S3` payload (`EOD_IDX` only).
    pub records_total_s3: Option<i64>,
    /// `recordsTotal` of the `S4` payload (`EOD_IDX` only).
    pub records_total_s4: Option<i64>,
}

/// Run one capture slot.
///
/// Returns `Ok` for a successful capture, a skipped `fallback_3a` slot and a
/// non-trading day (all exit 0). Returns `Err` for an unusable mode
/// (`unverified`), a missing credential, an IDX endpoint-path error (e.g. `302`)
/// and any exhausted retry — a `401`/`403` hard stop aborts the remaining symbols
/// immediately while already-staged files stay on disk.
pub async fn run_capture(
    cfg: &AppConfig,
    slot: Slot,
    date: Option<&str>,
) -> Result<CaptureOutcome> {
    let date_key = resolve_date_key(date)?;
    let mode = cfg.effective_mode().context(
        "cannot resolve the active pipeline mode (config default + persisted preflight verdict)",
    )?;

    tracing::info!(
        slot = slot.as_str(),
        slot_label = slot.label(),
        date = %date_key,
        mode = %mode,
        watchlist = cfg.watchlist.len(),
        staging_dir = %cfg.staging_dir.display(),
        "capture starting"
    );

    let mut outcome = CaptureOutcome {
        slot,
        date_key: date_key.clone(),
        files: Vec::new(),
        non_trading: false,
        skipped: None,
        records_total_s3: None,
        records_total_s4: None,
    };

    if slot.uses_api_co_id() {
        if let Some(reason) = api_co_id_gate(mode, slot)? {
            outcome.skipped = Some(reason);
            tracing::info!(
                slot = slot.as_str(),
                date = %date_key,
                mode = %mode,
                reason = %outcome.skipped.as_deref().unwrap_or_default(),
                "capture slot skipped; no HTTP request was made"
            );
            return Ok(outcome);
        }
    }

    match slot {
        Slot::PreOpen | Slot::MidDay | Slot::PreClose => {
            capture_api_co_id(cfg, slot, &date_key, ApiSlotSource::Orderbook, &mut outcome).await?;
        }
        Slot::EodBroksum => {
            capture_api_co_id(
                cfg,
                slot,
                &date_key,
                ApiSlotSource::BrokerSummary,
                &mut outcome,
            )
            .await?;
        }
        Slot::EodIdx => {
            capture_eod_idx(cfg, &date_key, &mut outcome).await?;
        }
    }

    tracing::info!(
        slot = slot.as_str(),
        date = %date_key,
        files = outcome.files.len(),
        non_trading = outcome.non_trading,
        records_total_s3 = ?outcome.records_total_s3,
        records_total_s4 = ?outcome.records_total_s4,
        "capture complete"
    );

    Ok(outcome)
}

/// Mode gate for `api.co.id` slots.
///
/// - `hybrid_3b` -> `Ok(None)`: proceed with the capture;
/// - `fallback_3a` -> `Ok(Some(reason))`: skip with zero requests, exit 0;
/// - `unverified` -> `Err`: actionable "run preflight first" refusal, zero requests.
fn api_co_id_gate(mode: Mode, slot: Slot) -> Result<Option<String>> {
    match mode {
        Mode::Hybrid3b => Ok(None),
        Mode::Fallback3a => Ok(Some(format!(
            "fallback_3a: slot `{}` needs api.co.id {} but the active mode is Pure IDX only; zero \
             api.co.id requests made and the capture exits cleanly. Use `capture --slot eod-idx` \
             for the IDX S3/S4 data.",
            slot.as_str(),
            if slot == Slot::EodBroksum { "S2" } else { "S1" }
        ))),
        Mode::Unverified => bail!(
            "capture --slot {} needs api.co.id {} but no preflight verdict is persisted (active \
             mode `unverified`): run `broksum-rs preflight` first (2 hits) to verify api.co.id, or \
             use `capture --slot eod-idx`, which works in any mode. No HTTP request was attempted.",
            slot.as_str(),
            if slot == Slot::EodBroksum { "S2" } else { "S1" }
        ),
    }
}

/// `api.co.id` source used by a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ApiSlotSource {
    Orderbook,
    BrokerSummary,
}

impl ApiSlotSource {
    /// Manifest `endpoint` value.
    fn endpoint(self) -> &'static str {
        match self {
            ApiSlotSource::Orderbook => api_co_id::S1_ORDERBOOK_PATH,
            ApiSlotSource::BrokerSummary => api_co_id::S2_BROKER_SUMMARY_PATH,
        }
    }
}

/// Capture every watchlist symbol for an `api.co.id` slot.
///
/// Callers gate the mode first: `fallback_3a` never reaches this point and
/// `unverified` is refused by [`api_co_id_gate`].
async fn capture_api_co_id(
    cfg: &AppConfig,
    slot: Slot,
    date_key: &str,
    source: ApiSlotSource,
    outcome: &mut CaptureOutcome,
) -> Result<()> {
    // Fail fast on a missing credential before staging a partial watchlist.
    config::resolve_api_key(cfg.env).context(
        "api.co.id credentials are required for this slot; no HTTP request was attempted",
    )?;

    let mut failures: Vec<String> = Vec::new();

    for (index, symbol) in cfg.watchlist.iter().enumerate() {
        let fetched = match source {
            ApiSlotSource::Orderbook => api_co_id::fetch_orderbook(cfg, symbol).await,
            ApiSlotSource::BrokerSummary => api_co_id::fetch_broker_summary(cfg, symbol).await,
        };

        match fetched {
            Ok(fetch) => {
                let path = match source {
                    ApiSlotSource::Orderbook => {
                        staging::orderbook_path(&cfg.staging_dir, date_key, slot.label(), symbol)
                    }
                    ApiSlotSource::BrokerSummary => {
                        staging::per_stock_broksum_path(&cfg.staging_dir, date_key, symbol)
                    }
                };
                staging::write_raw_atomic(&path, &fetch.body).with_context(|| {
                    format!(
                        "cannot stage the api.co.id payload for {symbol} at {}",
                        path.display()
                    )
                })?;
                let entry = ManifestEntry {
                    captured_at_wib: config::wib_timestamp(),
                    source: staging::API_SOURCE_DIR.to_string(),
                    endpoint: source.endpoint().to_string(),
                    slot: slot.label().to_string(),
                    symbol: Some(symbol.clone()),
                    http_status: fetch.status,
                    records_total: None,
                    raw_file: path.display().to_string(),
                    raw_volume_unit: staging::RAW_VOLUME_UNIT_SHARES.to_string(),
                };
                staging::append_manifest(&cfg.staging_dir, date_key, &entry)?;

                tracing::info!(
                    slot = slot.as_str(),
                    symbol = %symbol,
                    status = fetch.status,
                    retries = fetch.retries,
                    bytes = fetch.body.len(),
                    raw_file = %path.display(),
                    "staged api.co.id payload"
                );
                outcome.files.push(path);
            }
            Err(error) if api_co_id::is_hard_stop(&error) => {
                // Hard stop: abort the remaining symbols immediately, keep what is
                // already staged, and exit non-zero.
                tracing::error!(
                    slot = slot.as_str(),
                    symbol = %symbol,
                    staged_files = outcome.files.len(),
                    remaining_symbols = cfg.watchlist.len().saturating_sub(index + 1),
                    error = %error,
                    "api.co.id hard stop: aborting the remaining watchlist symbols in this job"
                );
                return Err(error.context(format!(
                    "capture aborted for slot `{}` on {date_key}",
                    slot.as_str()
                )));
            }
            Err(error) => {
                // Recoverable per-symbol failure after bounded retries: record it,
                // keep going, and never lose the symbols already staged.
                tracing::error!(
                    slot = slot.as_str(),
                    symbol = %symbol,
                    staged_files = outcome.files.len(),
                    error = %error,
                    "api.co.id symbol capture failed; already staged symbols are preserved"
                );
                failures.push(format!("{symbol} ({error:#})"));
            }
        }
    }

    if !failures.is_empty() {
        bail!(
            "partial api.co.id capture failure for slot `{}` on {date_key}: {} of {} symbol(s) \
             failed after bounded retries [{}]; {} file(s) were staged successfully and are kept on \
             disk (re-run the slot to fill the gaps).",
            slot.as_str(),
            failures.len(),
            cfg.watchlist.len(),
            failures.join("; "),
            outcome.files.len()
        );
    }

    Ok(())
}

/// Capture the market-wide IDX `S3` + `S4` payloads for one date.
///
/// The 300 s cache is honoured inside [`idx::fetch`]: a second run within the
/// window makes zero network requests. A non-trading day stages the empty
/// payloads, records `recordsTotal: 0` and exits cleanly.
async fn capture_eod_idx(
    cfg: &AppConfig,
    date_key: &str,
    outcome: &mut CaptureOutcome,
) -> Result<()> {
    let stock = idx::fetch_stock_summary(cfg, date_key)
        .await
        .context("S3 GetStockSummary capture failed")?;
    let stock_path = stage_idx_payload(cfg, date_key, &stock)?;
    outcome.records_total_s3 = Some(stock.records_total);
    outcome.files.push(stock_path);

    let broker = idx::fetch_broker_summary(cfg, date_key)
        .await
        .context("S4 GetBrokerSummary capture failed")?;
    let broker_path = stage_idx_payload(cfg, date_key, &broker)?;
    outcome.records_total_s4 = Some(broker.records_total);
    outcome.files.push(broker_path);

    outcome.non_trading = stock.non_trading || broker.non_trading;
    if outcome.non_trading {
        tracing::info!(
            date = %date_key,
            records_total_s3 = stock.records_total,
            records_total_s4 = broker.records_total,
            s3_from_cache = stock.from_cache,
            s4_from_cache = broker.from_cache,
            "IDX reported a non-trading day / unpublished session: empty payloads staged, zero \
             retries, capture exits cleanly"
        );
    }

    Ok(())
}

/// Atomically stage one IDX payload and append its manifest entry.
fn stage_idx_payload(cfg: &AppConfig, date_key: &str, fetch: &idx::IdxFetch) -> Result<PathBuf> {
    let path = match fetch.kind {
        idx::IdxKind::StockSummary => staging::stock_summary_path(&cfg.staging_dir, date_key),
        idx::IdxKind::BrokerSummary => staging::broker_summary_path(&cfg.staging_dir, date_key),
    };
    staging::write_raw_atomic(&path, &fetch.body).with_context(|| {
        format!(
            "cannot stage the IDX {} payload at {}",
            fetch.kind.as_str(),
            path.display()
        )
    })?;

    let entry = ManifestEntry {
        captured_at_wib: config::wib_timestamp(),
        source: staging::IDX_SOURCE_DIR.to_string(),
        endpoint: fetch.kind.endpoint_path().to_string(),
        slot: Slot::EodIdx.label().to_string(),
        symbol: None,
        http_status: fetch.status,
        records_total: Some(fetch.records_total),
        raw_file: path.display().to_string(),
        raw_volume_unit: staging::RAW_VOLUME_UNIT_SHARES.to_string(),
    };
    staging::append_manifest(&cfg.staging_dir, date_key, &entry)?;

    tracing::info!(
        kind = fetch.kind.as_str(),
        date = %date_key,
        status = fetch.status,
        records_total = fetch.records_total,
        non_trading = fetch.non_trading,
        from_cache = fetch.from_cache,
        used_cf_retry = fetch.used_cf_retry,
        bytes = fetch.body.len(),
        raw_file = %path.display(),
        "staged IDX payload"
    );

    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_spellings_are_stable() {
        assert_eq!(Slot::PreOpen.as_str(), "pre-open");
        assert_eq!(Slot::MidDay.as_str(), "mid-day");
        assert_eq!(Slot::PreClose.as_str(), "pre-close");
        assert_eq!(Slot::EodBroksum.as_str(), "eod-broksum");
        assert_eq!(Slot::EodIdx.as_str(), "eod-idx");

        assert_eq!(Slot::PreOpen.label(), "pre_open");
        assert_eq!(Slot::MidDay.label(), "mid_day");
        assert_eq!(Slot::PreClose.label(), "pre_close");
        assert_eq!(Slot::EodBroksum.label(), "eod_broksum");
        assert_eq!(Slot::EodIdx.label(), "eod_idx");
    }

    #[test]
    fn slot_parsing_accepts_the_cli_spellings() {
        for (text, expected) in [
            ("pre-open", Slot::PreOpen),
            ("PRE_OPEN", Slot::PreOpen),
            ("mid-day", Slot::MidDay),
            ("mid_day", Slot::MidDay),
            ("pre-close", Slot::PreClose),
            ("eod-broksum", Slot::EodBroksum),
            ("eod_idx", Slot::EodIdx),
        ] {
            assert_eq!(text.parse::<Slot>().unwrap(), expected, "parsing `{text}`");
        }
        assert!("nope".parse::<Slot>().is_err());
        assert!("pre open".parse::<Slot>().is_err());
    }

    #[test]
    fn slot_classification_matches_the_dispatch_table() {
        assert!(Slot::PreOpen.is_intraday());
        assert!(Slot::MidDay.is_intraday());
        assert!(Slot::PreClose.is_intraday());
        assert!(!Slot::EodBroksum.is_intraday());
        assert!(!Slot::EodIdx.is_intraday());

        assert!(Slot::PreOpen.uses_api_co_id());
        assert!(Slot::MidDay.uses_api_co_id());
        assert!(Slot::PreClose.uses_api_co_id());
        assert!(Slot::EodBroksum.uses_api_co_id());
        assert!(!Slot::EodIdx.uses_api_co_id());
    }

    #[test]
    fn date_keys_are_validated_and_default_to_today_in_wib() {
        assert_eq!(resolve_date_key(Some("20261120")).unwrap(), "20261120");
        assert!(resolve_date_key(Some("2026-11-20")).is_err());
        assert!(resolve_date_key(Some("2026112")).is_err());
        assert!(resolve_date_key(Some("20260230")).is_err());

        let today = resolve_date_key(None).unwrap();
        assert_eq!(today, config::now_wib().format("%Y%m%d").to_string());
        assert_eq!(today.len(), 8);
    }

    #[test]
    fn fallback_mode_skips_api_slots_and_unverified_is_refused_by_the_gate() {
        // The gate returns a skip reason for fallback_3a, allows hybrid_3b, and
        // refuses `unverified` with the actionable preflight hint.
        assert!(api_co_id_gate(Mode::Fallback3a, Slot::PreOpen)
            .unwrap()
            .is_some());
        assert!(api_co_id_gate(Mode::Fallback3a, Slot::EodBroksum)
            .unwrap()
            .is_some());
        assert!(api_co_id_gate(Mode::Hybrid3b, Slot::PreOpen)
            .unwrap()
            .is_none());
        let refusal = api_co_id_gate(Mode::Unverified, Slot::PreOpen).unwrap_err();
        assert!(refusal.to_string().contains("preflight"));
        assert!(refusal.to_string().contains("eod-idx"));
    }
}
