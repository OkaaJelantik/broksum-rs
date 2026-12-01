//! Authenticated `api.co.id` HTTP client for per-stock market data:
//! - `S1` `/idx/v2/orderbook/{symbol}` (intraday bid/offer depth)
//! - `S2` `/idx/v2/broker-summary/{symbol}` (EOD per-stock broker flow)
//!
//! Sends `x-api-co-id` from [`crate::config::resolve_api_key`] (never logged).
//! Guardrails built into every request:
//! - **Pacing**: enforces `cfg.request_delay_ms` (default 2.5 s) between calls.
//! - **Bounded backoff**: retries `HTTP 429`/`5xx` up to [`MAX_ATTEMPTS`] (3)
//!   with exponential delay capped at [`BACKOFF_CAP_MS`].
//! - **Hard stop on `401`/`403`**: aborts immediately with [`HardStop`] and no retries.
//! - **Quota ledger**: checks [`QuotaLedger::ensure_capacity`] before dispatch
//!   and records every attempt (including retries) in `warehouse/quota_state.json`.

use std::fmt;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::sync::Mutex;

use crate::config::{self, AppConfig, QuotaLedger, RedactedApiKey};
use crate::http::{REQUEST_TIMEOUT, USER_AGENT};

/// `S1` orderbook endpoint path relative to `api_co_id_base_url`.
pub const S1_ORDERBOOK_PATH: &str = "/idx/v2/orderbook";
/// `S2` per-stock broker summary endpoint path relative to `api_co_id_base_url`.
pub const S2_BROKER_SUMMARY_PATH: &str = "/idx/v2/broker-summary";
/// Credential header name required by `api.co.id`.
pub const API_KEY_HEADER: &str = "x-api-co-id";
/// Maximum outbound attempts per fetch (first try + 2 bounded retries).
pub const MAX_ATTEMPTS: u32 = 3;
/// Base backoff between transient-error attempts (250–500 ms per the spec).
pub const BACKOFF_BASE_MS: u64 = 250;
/// Backoff ceiling (never sleeps longer than this between attempts).
pub const BACKOFF_CAP_MS: u64 = 4_000;

/// Last `api.co.id` dispatch instant, process-wide.
///
/// Throttling is enforced against a shared clock because capture calls the client
/// once per watchlist symbol: spacing must hold across calls, not just inside a
/// single one. Held across the sleep so concurrent dispatches queue up instead of
/// racing past the delay.
static LAST_DISPATCH: Mutex<Option<std::time::Instant>> = Mutex::const_new(None);

/// Outcome of one successful `api.co.id` fetch.
#[derive(Clone, Debug)]
pub struct ApiFetch {
    /// Observed HTTP status.
    pub status: u16,
    /// Raw, unmodified response body.
    pub body: Vec<u8>,
    /// Bounded retries performed before this response was accepted.
    pub retries: u32,
}

/// Distinctive error marking an authentication/entitlement hard stop.
///
/// `401` (and `403`) must abort the whole capture job immediately: the remaining
/// watchlist symbols are never requested and no bypass is attempted. Callers use
/// [`is_hard_stop`] to tell this apart from a recoverable per-symbol failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardStop {
    /// HTTP status that triggered the hard stop (`401` or `403`).
    pub status: u16,
}

impl fmt::Display for HardStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "api.co.id hard stop: HTTP {} — aborting the remaining api.co.id requests in this job. \
             No retry, no bypass, no challenge solving was attempted.",
            self.status
        )
    }
}

impl std::error::Error for HardStop {}

/// `true` when `error` (or any of its context layers) is a [`HardStop`].
pub fn is_hard_stop(error: &anyhow::Error) -> bool {
    error.downcast_ref::<HardStop>().is_some()
}

/// Fetch `S1` orderbook for one symbol.
pub async fn fetch_orderbook(cfg: &AppConfig, symbol: &str) -> Result<ApiFetch> {
    fetch_symbol(cfg, symbol, Source::Orderbook).await
}

/// Fetch `S2` per-stock broker summary for one symbol.
pub async fn fetch_broker_summary(cfg: &AppConfig, symbol: &str) -> Result<ApiFetch> {
    fetch_symbol(cfg, symbol, Source::BrokerSummary).await
}

/// Which `api.co.id` endpoint is being fetched (`S1` or `S2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Orderbook,
    BrokerSummary,
}

impl Source {
    /// `"S1"` / `"S2"` (also used in the manifest endpoint field).
    fn label(self) -> &'static str {
        match self {
            Source::Orderbook => "S1",
            Source::BrokerSummary => "S2",
        }
    }

    /// Endpoint path (also recorded in the staging manifest).
    fn path(self) -> &'static str {
        match self {
            Source::Orderbook => S1_ORDERBOOK_PATH,
            Source::BrokerSummary => S2_BROKER_SUMMARY_PATH,
        }
    }
}

/// Shared implementation of `S1`/`S2` with throttling, backoff, hard stop and
/// quota accounting.
async fn fetch_symbol(cfg: &AppConfig, symbol: &str, source: Source) -> Result<ApiFetch> {
    let symbol = config::normalize_symbol(symbol);
    if !config::is_valid_symbol(&symbol) {
        bail!(
            "invalid api.co.id symbol `{symbol}`: expected 1-12 ASCII alphanumeric characters of \
             an IDX ticker (e.g. BBCA). No HTTP request was attempted."
        );
    }

    // Credentials first: a missing key fails fast, before any dispatch or
    // side effect, with an actionable message that never echoes a secret.
    let api_key: RedactedApiKey = config::resolve_api_key(cfg.env)?;

    let url = format!(
        "{}{}/{}",
        cfg.api_co_id_base_url.trim_end_matches('/'),
        source.path(),
        symbol
    );
    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT)
        .build()
        .context("cannot build the api.co.id HTTP client")?;
    let mut ledger = QuotaLedger::open(&cfg.quota_state_path())?;
    let delay = cfg.request_delay();

    let mut retries: u32 = 0;
    let mut last_seen: Option<u16> = None;

    for attempt in 0..MAX_ATTEMPTS {
        // Quota guardrail before dispatch: never exceed the monthly cap.
        ledger.ensure_capacity(1, cfg.monthly_quota_limit)?;

        throttle(delay).await;

        tracing::debug!(
            source = source.label(),
            symbol = %symbol,
            attempt = attempt + 1,
            max_attempts = MAX_ATTEMPTS,
            url = %url,
            "dispatching api.co.id request"
        );

        let response = client
            .get(&url)
            .header(API_KEY_HEADER, api_key.expose())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await;

        // Every outbound attempt costs a monthly hit — retries and transport
        // failures included — so count it immediately after the attempt.
        ledger.record_hits(1)?;

        match response {
            Ok(response) => {
                let status = response.status().as_u16();
                last_seen = Some(status);

                match status {
                    200..=299 => {
                        let body = response.bytes().await.with_context(|| {
                            format!(
                                "api.co.id {} for {symbol} returned HTTP {status} but its body \
                                 could not be read",
                                source.label()
                            )
                        })?;
                        tracing::info!(
                            source = source.label(),
                            endpoint = source.path(),
                            symbol = %symbol,
                            status,
                            retries,
                            bytes = body.len(),
                            api_key = %api_key,
                            "api.co.id payload fetched"
                        );
                        return Ok(ApiFetch {
                            status,
                            body: body.to_vec(),
                            retries,
                        });
                    }
                    401 | 403 => {
                        tracing::error!(
                            source = source.label(),
                            endpoint = source.path(),
                            symbol = %symbol,
                            status,
                            api_key = %api_key,
                            "api.co.id HARD STOP alert: HTTP authentication/entitlement denial — \
                             aborting the remaining api.co.id requests in this job, no retry and no \
                             bypass attempted"
                        );
                        return Err(anyhow::Error::new(HardStop { status }).context(format!(
                            "api.co.id {} for {symbol} returned HTTP {status}",
                            source.label()
                        )));
                    }
                    429 | 500..=599 => {
                        if attempt + 1 < MAX_ATTEMPTS {
                            retries += 1;
                            let backoff = backoff_for(attempt);
                            tracing::warn!(
                                source = source.label(),
                                symbol = %symbol,
                                status,
                                attempt = attempt + 1,
                                retry_in_ms = backoff.as_millis() as u64,
                                "api.co.id transient error; retrying with bounded exponential backoff"
                            );
                            tokio::time::sleep(backoff).await;
                            continue;
                        }
                        bail!(
                            "api.co.id {} for {symbol} failed with HTTP {status} after \
                             {MAX_ATTEMPTS} attempts (bounded retries exhausted). Already staged \
                             symbols are preserved; re-run the slot later to fill the gap.",
                            source.label()
                        );
                    }
                    other => {
                        bail!(
                            "api.co.id {} for {symbol} returned unexpected HTTP {other}; no retry \
                             attempted (only 429/5xx are transient and 401/403 are a hard stop). \
                             Check the api.co.id endpoint path or the account entitlement.",
                            source.label()
                        );
                    }
                }
            }
            Err(error) => {
                let message = config::redact_secret(&format!("{error}"), api_key.expose());
                if attempt + 1 < MAX_ATTEMPTS {
                    retries += 1;
                    let backoff = backoff_for(attempt);
                    tracing::warn!(
                        source = source.label(),
                        symbol = %symbol,
                        attempt = attempt + 1,
                        retry_in_ms = backoff.as_millis() as u64,
                        error = %message,
                        "api.co.id transport failure; retrying with bounded exponential backoff"
                    );
                    tokio::time::sleep(backoff).await;
                    continue;
                }
                bail!(
                    "api.co.id {} for {symbol} failed after {MAX_ATTEMPTS} attempts without a \
                     response ({message}). Already staged symbols are preserved.",
                    source.label()
                );
            }
        }
    }

    // Unreachable: the loop either returns, bails, or continues into the next
    // attempt. Kept as an explicit failure instead of `unreachable!()`.
    bail!(
        "api.co.id {} for {symbol} exhausted {MAX_ATTEMPTS} attempts (last status: {:?})",
        source.label(),
        last_seen
    )
}

/// Sleep until at least `delay` has elapsed since the previous dispatch, then
/// record this dispatch. Holding the lock across the sleep serializes concurrent
/// callers, so the spacing holds even when capture dispatches quickly in a loop.
async fn throttle(delay: Duration) {
    let mut last_dispatch = LAST_DISPATCH.lock().await;
    if let Some(previous) = *last_dispatch {
        let elapsed = previous.elapsed();
        if elapsed < delay {
            tokio::time::sleep(delay - elapsed).await;
        }
    }
    *last_dispatch = Some(std::time::Instant::now());
}

/// Bounded exponential backoff for attempt `attempt` (0-based), capped at
/// [`BACKOFF_CAP_MS`].
fn backoff_for(attempt: u32) -> Duration {
    let multiplier = 1u64 << attempt.min(4);
    Duration::from_millis(
        BACKOFF_BASE_MS
            .saturating_mul(multiplier)
            .min(BACKOFF_CAP_MS),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_paths_are_the_verified_ones() {
        assert_eq!(S1_ORDERBOOK_PATH, "/idx/v2/orderbook");
        assert_eq!(S2_BROKER_SUMMARY_PATH, "/idx/v2/broker-summary");
        assert_eq!(API_KEY_HEADER, "x-api-co-id");
    }

    #[test]
    fn backoff_is_bounded_and_exponential() {
        assert_eq!(backoff_for(0), Duration::from_millis(250));
        assert_eq!(backoff_for(1), Duration::from_millis(500));
        assert_eq!(backoff_for(2), Duration::from_millis(1000));
        assert_eq!(backoff_for(99), Duration::from_millis(BACKOFF_CAP_MS));
        assert!(backoff_for(99) <= Duration::from_millis(BACKOFF_CAP_MS));
    }

    #[test]
    fn hard_stop_is_detectable_through_context_layers() {
        let error = anyhow::Error::new(HardStop { status: 401 }).context("capture aborted");
        assert!(is_hard_stop(&error));
        assert!(!is_hard_stop(&anyhow::anyhow!("some other failure")));
        assert!(error.to_string().contains("capture aborted"));
        assert!(format!("{error:#}").contains("hard stop"));
    }
}
