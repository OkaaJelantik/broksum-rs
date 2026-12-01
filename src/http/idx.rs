//! Public IDX REST client for End-of-Day market-wide summaries:
//! - `S3` `GetStockSummary?date=YYYYMMDD` (all listed stocks)
//! - `S4` `GetBrokerSummary?length=9999&start=0&date=YYYYMMDD` (all exchange brokers)
//!
//! Resilience rules (`GetTradingInfoDaily` is never called; no CAPTCHA solving):
//! 1. **Plain-first**: sends no cookies initially; only on `HTTP 403` does it
//!    fetch `/` once to get a `__cf_bm` cookie and retry once.
//! 2. **Holiday-safe**: `HTTP 200` with `recordsTotal: 0` is returned as
//!    [`IdxFetch::non_trading`] = `true` with zero retries (exit 0).
//! 3. **No redirects**: `HTTP 3xx` fails loudly so HTML pages are never staged as JSON.
//! 4. **300 s cache**: reuses a fresh staged file via [`crate::staging::is_cache_fresh`].
//! 5. **`5xx` retry**: one 200 ms backoff retry, then fails cleanly.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

use crate::config::AppConfig;
use crate::http::{REQUEST_TIMEOUT, USER_AGENT};
use crate::staging;

/// `S3` endpoint path relative to `idx_base_url`.
pub const S3_PATH: &str = "/primary/TradingSummary/GetStockSummary";
/// `S4` endpoint path relative to `idx_base_url`.
pub const S4_PATH: &str = "/primary/TradingSummary/GetBrokerSummary";
/// IDX homepage path used to obtain a `__cf_bm` cookie after a `403`.
pub const HOMEPAGE_PATH: &str = "/";
/// Backoff before the single bounded `5xx` retry.
const SERVER_ERROR_BACKOFF: std::time::Duration = std::time::Duration::from_millis(200);
/// `S4` is requested unpaged: every broker row in one response.
const BROKER_SUMMARY_LENGTH: &str = "9999";

/// Which verified IDX public payload is being fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdxKind {
    /// `S3` `GetStockSummary` — one row per listed issuer.
    StockSummary,
    /// `S4` `GetBrokerSummary` — one row per exchange member.
    BrokerSummary,
}

impl IdxKind {
    /// Stable short name (`stock_summary` / `broker_summary`).
    pub fn as_str(self) -> &'static str {
        match self {
            IdxKind::StockSummary => "stock_summary",
            IdxKind::BrokerSummary => "broker_summary",
        }
    }

    /// Endpoint path used in request URLs and manifest entries.
    pub fn endpoint_path(self) -> &'static str {
        match self {
            IdxKind::StockSummary => S3_PATH,
            IdxKind::BrokerSummary => S4_PATH,
        }
    }
}

/// One IDX fetch outcome, with its raw body kept byte-for-byte.
#[derive(Clone, Debug)]
pub struct IdxFetch {
    /// Which endpoint produced this payload.
    pub kind: IdxKind,
    /// HTTP status observed (`200` for a cache reuse).
    pub status: u16,
    /// Raw, unmodified response body.
    pub body: Vec<u8>,
    /// `recordsTotal` reported by the envelope (`0` for non-trading days).
    pub records_total: i64,
    /// `true` when the envelope says `recordsTotal: 0` and `data: []`
    /// (holiday / not-yet-published session): stage it, retry nothing, exit 0.
    pub non_trading: bool,
    /// `true` when a fresh staged payload was reused with no network request.
    pub from_cache: bool,
    /// `true` when a `403` required the single homepage `__cf_bm` retry.
    pub used_cf_retry: bool,
}

/// Fetch `S3` `GetStockSummary` for `date_key` (`YYYYMMDD`).
pub async fn fetch_stock_summary(cfg: &AppConfig, date_key: &str) -> Result<IdxFetch> {
    fetch(cfg, IdxKind::StockSummary, date_key).await
}

/// Fetch `S4` `GetBrokerSummary` for `date_key` (`YYYYMMDD`).
pub async fn fetch_broker_summary(cfg: &AppConfig, date_key: &str) -> Result<IdxFetch> {
    fetch(cfg, IdxKind::BrokerSummary, date_key).await
}

/// Fetch one IDX endpoint, honouring the cache, the plain-first rule, the single
/// `__cf_bm` retry and the non-trading-day exit.
pub async fn fetch(cfg: &AppConfig, kind: IdxKind, date_key: &str) -> Result<IdxFetch> {
    validate_date_key(date_key)?;
    let staged_path = staged_path_for(cfg, kind, date_key);

    if let Some(fetch) = reuse_fresh_staged(cfg, kind, date_key, &staged_path) {
        return Ok(fetch);
    }

    let client = build_client()?;
    let api_url = api_url(cfg, kind, date_key)?;
    let homepage_url = format!("{}/", cfg.idx_base_url.trim_end_matches('/'));

    let mut used_cf_retry = false;
    let mut server_error_retried = false;

    loop {
        let response = client
            .get(api_url.clone())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .with_context(|| {
                format!(
                    "IDX {} request to {api_url} failed before a response was received (network \
                     or timeout); nothing was staged",
                    kind.as_str()
                )
            })?;

        let status = response.status().as_u16();
        tracing::debug!(
            kind = kind.as_str(),
            date = date_key,
            url = %api_url,
            status,
            used_cf_retry,
            "IDX response received"
        );

        match status {
            200..=299 => {
                let body = response.bytes().await.with_context(|| {
                    format!(
                        "IDX {} returned HTTP {status} but its body could not be read",
                        kind.as_str()
                    )
                })?;
                return finish_success(kind, status, body.to_vec(), used_cf_retry, date_key);
            }
            403 if !used_cf_retry => {
                used_cf_retry = true;
                tracing::warn!(
                    kind = kind.as_str(),
                    date = date_key,
                    url = %api_url,
                    "IDX returned HTTP 403 (Cloudflare); fetching the homepage once for a __cf_bm \
                     cookie, then retrying the API call exactly once"
                );
                fetch_homepage_cookie(&client, &homepage_url).await;
                continue;
            }
            403 => {
                bail!(
                    "IDX {} ({api_url}) returned HTTP 403 again after the single __cf_bm homepage \
                     retry: Cloudflare blocked the request. No challenge solving, CAPTCHA bypass or \
                     login scraping is attempted; nothing was staged and the capture exits non-zero. \
                     Retry later or check the endpoint path.",
                    kind.as_str()
                );
            }
            300..=399 => {
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("<none>")
                    .to_string();
                bail!(
                    "IDX {} ({api_url}) returned HTTP {status} redirect to `{location}`: this is an \
                     endpoint-path error, not a JSON API response. No HTML was staged as JSON.",
                    kind.as_str()
                );
            }
            500..=599 if !server_error_retried => {
                server_error_retried = true;
                tracing::warn!(
                    kind = kind.as_str(),
                    date = date_key,
                    url = %api_url,
                    status,
                    retry_in_ms = SERVER_ERROR_BACKOFF.as_millis() as u64,
                    "IDX server error; retrying once after a short backoff"
                );
                tokio::time::sleep(SERVER_ERROR_BACKOFF).await;
                continue;
            }
            500..=599 => {
                bail!(
                    "IDX {} ({api_url}) returned HTTP {status} again after one bounded retry: the \
                     IDX endpoint is unavailable. Nothing was staged.",
                    kind.as_str()
                );
            }
            other => {
                bail!(
                    "IDX {} ({api_url}) returned unexpected HTTP {other}; nothing was staged. \
                     Expected HTTP 200 (JSON payload) or HTTP 403 (Cloudflare).",
                    kind.as_str()
                );
            }
        }
    }
}

/// Staged file that a cache hit would reuse for this endpoint + date.
fn staged_path_for(cfg: &AppConfig, kind: IdxKind, date_key: &str) -> PathBuf {
    match kind {
        IdxKind::StockSummary => staging::stock_summary_path(&cfg.staging_dir, date_key),
        IdxKind::BrokerSummary => staging::broker_summary_path(&cfg.staging_dir, date_key),
    }
}

/// Reuse a fresh staged payload (IDX `max-age=300` discipline) instead of
/// re-polling. A corrupt cached file is not fatal: it is ignored with a warning
/// and the payload is refetched.
fn reuse_fresh_staged(
    cfg: &AppConfig,
    kind: IdxKind,
    date_key: &str,
    staged_path: &Path,
) -> Option<IdxFetch> {
    if !staging::is_cache_fresh(staged_path, cfg.idx_cache_secs) {
        return None;
    }
    let body = match staging::read_staged(staged_path) {
        Ok(body) => body,
        Err(error) => {
            tracing::warn!(
                kind = kind.as_str(),
                path = %staged_path.display(),
                error = %error,
                "fresh staged IDX payload could not be read; falling back to a network request"
            );
            return None;
        }
    };
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(error) => {
            tracing::warn!(
                kind = kind.as_str(),
                path = %staged_path.display(),
                error = %error,
                "fresh staged IDX payload is not valid JSON; ignoring the cache and refetching"
            );
            return None;
        }
    };
    let (records_total, non_trading) = classify_payload(&parsed);
    tracing::info!(
        kind = kind.as_str(),
        date = date_key,
        path = %staged_path.display(),
        records_total,
        non_trading,
        cache_secs = cfg.idx_cache_secs,
        "reusing a fresh staged IDX payload (no network request)"
    );
    Some(IdxFetch {
        kind,
        status: 200,
        body,
        records_total,
        non_trading,
        from_cache: true,
        used_cf_retry: false,
    })
}

/// Build a response object for a successful (non-redirect) HTTP 200.
fn finish_success(
    kind: IdxKind,
    status: u16,
    body: Vec<u8>,
    used_cf_retry: bool,
    date_key: &str,
) -> Result<IdxFetch> {
    let parsed: Value = serde_json::from_slice(&body).map_err(|error| {
        anyhow!(
            "IDX {} returned HTTP {status} for date {date_key} with a body that is not JSON \
             ({error}); refusing to stage HTML/non-JSON as a JSON payload. The endpoint path may \
             have changed.",
            kind.as_str()
        )
    })?;
    let (records_total, non_trading) = classify_payload(&parsed);

    if non_trading {
        tracing::info!(
            kind = kind.as_str(),
            date = date_key,
            status,
            used_cf_retry,
            "IDX returned HTTP 200 with recordsTotal=0 and data=[]: non-trading day or unpublished \
             session, zero retries, capture exits cleanly"
        );
    } else {
        tracing::info!(
            kind = kind.as_str(),
            date = date_key,
            status,
            records_total,
            used_cf_retry,
            bytes = body.len(),
            "IDX payload fetched"
        );
    }

    Ok(IdxFetch {
        kind,
        status,
        body,
        records_total,
        non_trading,
        from_cache: false,
        used_cf_retry,
    })
}

/// Single standard homepage `GET` to let the cookie store pick up `__cf_bm`.
///
/// A homepage failure is only logged: the API retry follows regardless and its
/// own status decides the outcome (never a silent success without the API call).
async fn fetch_homepage_cookie(client: &reqwest::Client, homepage_url: &str) {
    match client.get(homepage_url).send().await {
        Ok(response) => {
            let status = response.status().as_u16();
            tracing::debug!(
                url = homepage_url,
                status,
                "IDX homepage requested for the __cf_bm cookie"
            );
        }
        Err(error) => {
            tracing::warn!(
                url = homepage_url,
                error = %error,
                "IDX homepage request failed; retrying the API call anyway (it may still return 403)"
            );
        }
    }
}

/// `(recordsTotal, non_trading)` from an IDX envelope.
///
/// Non-trading means `recordsTotal == 0` **and** `data: []`, exactly as observed
/// for weekends and future dates (`status/2026-11-22/REPORT.md` §2.2).
fn classify_payload(payload: &Value) -> (i64, bool) {
    let records_total = payload
        .get("recordsTotal")
        .and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_u64().and_then(|number| i64::try_from(number).ok()))
                .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
        })
        .unwrap_or(0);
    let data_is_empty = payload
        .get("data")
        .and_then(|value| value.as_array())
        .map(|rows| rows.is_empty())
        .unwrap_or(false);
    (records_total, records_total == 0 && data_is_empty)
}

/// Build the plain-first client: cookie store enabled (for the single
/// `__cf_bm` retry), redirects never followed (so a `302` stays visible).
fn build_client() -> Result<reqwest::Client> {
    let jar = std::sync::Arc::new(reqwest::cookie::Jar::default());
    reqwest::Client::builder()
        .cookie_provider(jar)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT)
        .build()
        .context("cannot build the IDX public REST HTTP client")
}

/// Full request URL for one IDX endpoint + date.
fn api_url(cfg: &AppConfig, kind: IdxKind, date_key: &str) -> Result<reqwest::Url> {
    let base = cfg.idx_base_url.trim_end_matches('/');
    let raw = format!("{base}{}", kind.endpoint_path());
    let mut url = reqwest::Url::parse(&raw).with_context(|| {
        format!(
            "config idx_base_url `{}` does not form a valid API URL",
            cfg.idx_base_url
        )
    })?;
    {
        let mut query = url.query_pairs_mut();
        match kind {
            IdxKind::StockSummary => {
                query.append_pair("date", date_key);
            }
            IdxKind::BrokerSummary => {
                query.append_pair("length", BROKER_SUMMARY_LENGTH);
                query.append_pair("start", "0");
                query.append_pair("date", date_key);
            }
        }
    }
    Ok(url)
}

/// `YYYYMMDD` shape + real calendar date.
fn validate_date_key(date_key: &str) -> Result<()> {
    let trimmed = date_key.trim();
    if trimmed.len() != 8 || !trimmed.chars().all(|character| character.is_ascii_digit()) {
        bail!("invalid IDX date `{date_key}`: expected 8 digits in YYYYMMDD form (e.g. 20261120)");
    }
    chrono::NaiveDate::parse_from_str(trimmed, "%Y%m%d").map_err(|error| {
        anyhow!("invalid IDX date `{date_key}`: {error} (expected a real calendar date YYYYMMDD)")
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classify_distinguishes_holiday_from_a_real_payload() {
        assert_eq!(
            classify_payload(&json!({"recordsTotal": 0, "data": []})),
            (0, true)
        );
        assert_eq!(
            classify_payload(&json!({"recordsTotal": 945, "data": [{"StockCode": "BBCA"}]})),
            (945, false)
        );
        // Zero rows but a non-empty data array is not the documented empty envelope.
        assert_eq!(
            classify_payload(&json!({"recordsTotal": 0, "data": [{"x": 1}]})),
            (0, false)
        );
        // Defensive: a missing data array is not classified as a holiday.
        assert_eq!(classify_payload(&json!({"recordsTotal": 0})), (0, false));
    }

    #[test]
    fn endpoint_paths_are_the_verified_ones() {
        assert_eq!(
            IdxKind::StockSummary.endpoint_path(),
            "/primary/TradingSummary/GetStockSummary"
        );
        assert_eq!(
            IdxKind::BrokerSummary.endpoint_path(),
            "/primary/TradingSummary/GetBrokerSummary"
        );
        // Guardrail: the forbidden endpoint is never constructed here.
        assert!(!S3_PATH.contains("TradingInfoDaily"));
        assert!(!S4_PATH.contains("TradingInfoDaily"));
    }

    #[test]
    fn date_keys_are_validated() {
        assert!(validate_date_key("20261120").is_ok());
        assert!(validate_date_key("2026112").is_err());
        assert!(validate_date_key("2026-11-20").is_err());
        assert!(validate_date_key("20260230").is_err());
    }
}
