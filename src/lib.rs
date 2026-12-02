//! `broksum-rs` library surface — IDX market microstructure Data Warehouse & local Web API.
//!
//! Organized into two logical layers behind the CLI entrypoint (`src/main.rs`):
//!
//! ## 1. Data Pipeline & Embedded Warehouse
//! 1. [`config`] — loads settings (`config.toml`), protects API keys, tracks monthly quota (450/500).
//! 2. [`preflight`] — runs a 2-hit check on `api.co.id` to pick mode `hybrid_3b` vs `fallback_3a`.
//! 3. [`http`] — two resilient HTTP clients: public IDX REST (`idx`) and `api.co.id` (`api_co_id`).
//! 4. [`staging`] — writes raw JSON payloads atomically to `staging/YYYYMMDD/` + `_manifest.jsonl`.
//! 5. [`capture`] — orchestrates the 5 daily market slots (`pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx`).
//! 6. [`warehouse`] — runs idempotent Pure-SQL ETL (`sql/00..13`) into embedded DuckDB (`idx_dw.duckdb`).
//! 7. [`analytics`] — queries anomaly-classification views (`sql/20..21`) as a table or JSON.
//!
//! ## 2. Web Presentation Backend & Offline Demo
//! 8. [`web`] — local read-only Axum HTTP server (`GET /api/v1/*`) + runtime SPA `ServeDir`.
//! 9. [`demo_seed`] — builds an isolated offline demo bundle from `tests/fixtures/` (0 API quota).

pub mod analytics;
pub mod capture;
pub mod config;
pub mod demo_seed;
pub mod http;
pub mod preflight;
pub mod staging;
pub mod warehouse;
pub mod web;
