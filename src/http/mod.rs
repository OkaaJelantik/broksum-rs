//! Two separate HTTP clients tailored to each upstream API's rules.
//!
//! - [`idx`] — Public IDX REST (`GetStockSummary` & `GetBrokerSummary`):
//!   cookie-free first, 1× `__cf_bm` retry on `403`, holiday-safe, no redirects.
//! - [`api_co_id`] — Authenticated `api.co.id` (`orderbook` & `broker-summary`):
//!   2.5 s pacing between calls, bounded backoff on `429`/`5xx`, hard-stop on
//!   `401`/`403`, and monthly quota accounting.
//!
//! Both clients read their base URL from [`crate::config::AppConfig`], so
//! offline tests point them at a local `wiremock` server instead of the internet.

use std::time::Duration;

pub mod api_co_id;
pub mod idx;

/// `User-Agent` sent by every outbound request.
pub const USER_AGENT: &str = concat!("broksum-rs/", env!("CARGO_PKG_VERSION"));

/// Per-request timeout shared by both source clients (a hung endpoint must fail
/// the capture, not hang the systemd timer).
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
