//! Offline integration tests for the ingestor HTTP layer, raw staging and slot
//! capture orchestration (`src/staging.rs`, `src/http/*`, `src/capture.rs`).
//!
//! Everything here is offline: HTTP is simulated by `wiremock` on loopback and
//! payload bodies come from `tests/fixtures/`. No live network call is made and
//! no fixture is fetched at test time.
//!
//! Scenario coverage (spec `openspec/changes/idx-dw-pipeline/specs/data-capture`):
//!
//! | Area | Scenarios |
//! |---|---|
//! | staging | atomic writes, 300 s cache freshness, multi-slot coexistence, append-only manifest |
//! | IDX `S3`/`S4` | plain-first 200, empty/non-trading 200, `403` -> homepage retry (success and failure), `302` endpoint error, `5xx` bounded retry, cache reuse |
//! | `api.co.id` `S1`/`S2` | 200 first try, `429`/`5xx` backoff, `401` hard stop, quota cap, key redaction, throttling |
//! | capture | per-slot dispatch, fallback skip, unverified refusal, holiday exit, per-symbol staging, cache reuse on EOD_IDX, partial failures |

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use broksum_rs::capture::{self, Slot};
use broksum_rs::config::{self, AppConfig, Env, Mode, QuotaLedger};
use broksum_rs::http::{api_co_id, idx};
use broksum_rs::staging;
use common::{fixture_text, EnvVar};
use serde_json::json;
use tempfile::TempDir;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Throwaway credential used by every test. It is deliberately not a real key
/// and must never appear in a log line (asserted in
/// [`api_key_is_sent_in_the_header_and_never_logged`]).
const TEST_KEY: &str = "test-dev-api-key-not-a-real-secret";

/// Friday, 2026-11-20 — a trading day used for `S3`/`S4` request matching.
const IDX_DATE: &str = "20261120";
/// Saturday, 2026-11-21 — the verified non-trading day (`recordsTotal: 0`).
const HOLIDAY_DATE: &str = "20261121";

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

async fn lock_env() -> tokio::sync::MutexGuard<'static, ()> {
    common::async_env_lock().lock().await
}

/// Structurally build an `AppConfig` (bypassing the TOML layer) for a temp root.
fn app_config(api_base: &str, idx_base: &str, root: &Path) -> AppConfig {
    let warehouse_dir = root.join("warehouse");
    AppConfig {
        env: Env::Dev,
        watchlist: vec!["BBCA".to_string()],
        monthly_quota_limit: config::DEFAULT_MONTHLY_QUOTA_LIMIT,
        mode: Mode::Hybrid3b,
        staging_dir: root.join("staging"),
        warehouse_dir: warehouse_dir.clone(),
        db_path: warehouse_dir.join("idx_dw.duckdb"),
        api_co_id_base_url: api_base.to_string(),
        idx_base_url: idx_base.to_string(),
        request_delay_ms: 0,
        idx_cache_secs: config::DEFAULT_IDX_CACHE_SECS,
        web: config::WebConfig::default(),
    }
}

fn json_response(status: u16, body: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_raw(body.as_bytes().to_vec(), "application/json")
}

/// Homepage response that hands out a `__cf_bm` cookie to the client's jar.
fn homepage_with_cf_cookie() -> ResponseTemplate {
    ResponseTemplate::new(200).insert_header(
        "set-cookie",
        "__cf_bm=wiremock-test-cookie-value; Path=/; HttpOnly",
    )
}

/// Mount one IDX endpoint response for `date` (matched on the date query param).
async fn mount_idx(server: &MockServer, kind: idx::IdxKind, status: u16, body: &str) {
    Mock::given(method("GET"))
        .and(path(kind.endpoint_path()))
        .and(query_param("date", IDX_DATE))
        .respond_with(json_response(status, body))
        .mount(server)
        .await;
}

/// Mount one `api.co.id` endpoint response for `symbol` (matched on the header,
/// so a request without `x-api-co-id` does not match).
async fn mount_api(
    server: &MockServer,
    endpoint_path: &str,
    symbol: &str,
    status: u16,
    body: &str,
) {
    Mock::given(method("GET"))
        .and(path(format!("{endpoint_path}/{symbol}")))
        .and(header(api_co_id::API_KEY_HEADER, TEST_KEY))
        .respond_with(json_response(status, body))
        .mount(server)
        .await;
}

fn orderbook_fixture() -> String {
    fixture_text("api_co_id_orderbook_response.json")
}

fn broksum_fixture() -> String {
    fixture_text("api_co_id_broksum_response.json")
}

fn denial_fixture() -> String {
    fixture_text("api_co_id_401_response.json")
}

fn stock_summary_fixture() -> String {
    fixture_text("idx_stock_summary_eod.json")
}

fn broker_summary_fixture() -> String {
    fixture_text("idx_broker_summary_eod.json")
}

async fn received(server: &MockServer) -> Vec<wiremock::Request> {
    server
        .received_requests()
        .await
        .expect("wiremock request recording must be enabled")
}

fn count_path(requests: &[wiremock::Request], wanted: &str) -> usize {
    requests
        .iter()
        .filter(|request| request.url.path() == wanted)
        .count()
}

// ---------------------------------------------------------------------------
// Staging: atomic writes, cache freshness, multi-slot coexistence, manifest
// ---------------------------------------------------------------------------

#[test]
fn staging_atomic_write_is_byte_exact_and_leaves_no_partial_file() {
    let tmp = TempDir::new().unwrap();
    let path = staging::orderbook_path(tmp.path(), IDX_DATE, "pre_open", "BBCA");
    let payload = fixture_text("api_co_id_orderbook_response.json");

    staging::write_raw_atomic(&path, payload.as_bytes()).unwrap();

    assert_eq!(staging::read_staged(&path).unwrap(), payload.as_bytes());
    let leftovers: Vec<PathBuf> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "an atomic staging write must not leave a .tmp file behind: {leftovers:?}"
    );
}

#[test]
fn staging_cache_freshness_honours_the_idx_window() {
    let tmp = TempDir::new().unwrap();
    let path = staging::stock_summary_path(tmp.path(), IDX_DATE);
    staging::write_raw_atomic(&path, b"{}").unwrap();

    assert!(
        staging::is_cache_fresh(&path, 300),
        "a just-written payload is inside the 300 s window"
    );

    // Backdate the mtime beyond the IDX max-age window.
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(400))
        .unwrap();
    assert!(
        !staging::is_cache_fresh(&path, 300),
        "a payload older than 300 s must not be reused"
    );

    assert!(!staging::is_cache_fresh(
        &tmp.path().join("absent.json"),
        300
    ));
}

#[test]
fn staging_multi_slot_payloads_coexist_without_overwrite() {
    let tmp = TempDir::new().unwrap();
    let labels = ["pre_open", "mid_day", "pre_close"];
    let mut paths = Vec::new();
    for label in labels {
        let path = staging::orderbook_path(tmp.path(), IDX_DATE, label, "BBCA");
        staging::write_raw_atomic(&path, label.as_bytes()).unwrap();
        paths.push(path);
    }

    assert_eq!(paths.len(), 3);
    assert_ne!(paths[0], paths[1]);
    assert_ne!(paths[1], paths[2]);
    for (path, label) in paths.iter().zip(labels) {
        assert_eq!(
            staging::read_staged(path).unwrap(),
            label.as_bytes(),
            "earlier intraday slots must remain untouched"
        );
    }
}

#[test]
fn staging_manifest_round_trips_and_appends_only() {
    let tmp = TempDir::new().unwrap();
    assert!(staging::read_manifest(tmp.path(), IDX_DATE)
        .unwrap()
        .is_empty());

    let first = staging::ManifestEntry {
        captured_at_wib: config::wib_timestamp(),
        source: staging::IDX_SOURCE_DIR.to_string(),
        endpoint: idx::S3_PATH.to_string(),
        slot: Slot::EodIdx.label().to_string(),
        symbol: None,
        http_status: 200,
        records_total: Some(945),
        raw_file: staging::stock_summary_path(tmp.path(), IDX_DATE)
            .display()
            .to_string(),
        raw_volume_unit: staging::RAW_VOLUME_UNIT_SHARES.to_string(),
    };
    staging::append_manifest(tmp.path(), IDX_DATE, &first).unwrap();
    let after_first = std::fs::read(staging::manifest_path(tmp.path(), IDX_DATE)).unwrap();

    let second = staging::ManifestEntry {
        symbol: Some("BBCA".to_string()),
        endpoint: api_co_id::S1_ORDERBOOK_PATH.to_string(),
        slot: "pre_open".to_string(),
        source: staging::API_SOURCE_DIR.to_string(),
        records_total: None,
        raw_file: staging::orderbook_path(tmp.path(), IDX_DATE, "pre_open", "BBCA")
            .display()
            .to_string(),
        ..first.clone()
    };
    staging::append_manifest(tmp.path(), IDX_DATE, &second).unwrap();

    let after_second = std::fs::read(staging::manifest_path(tmp.path(), IDX_DATE)).unwrap();
    assert!(
        after_second.starts_with(&after_first),
        "appending must never rewrite earlier manifest lines"
    );
    assert_eq!(
        staging::read_manifest(tmp.path(), IDX_DATE).unwrap(),
        vec![first, second]
    );
}

// ---------------------------------------------------------------------------
// IDX public REST client (`S3` / `S4`)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn idx_stock_summary_plain_200_needs_no_homepage() {
    let server = MockServer::start().await;
    let body = stock_summary_fixture();
    mount_idx(&server, idx::IdxKind::StockSummary, 200, &body).await;

    // Guardrail: a plain-first request must never trigger the homepage fetch.
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(homepage_with_cf_cookie())
        .expect(0u64)
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let fetch = idx::fetch_stock_summary(&cfg, IDX_DATE).await.unwrap();

    assert_eq!(fetch.kind, idx::IdxKind::StockSummary);
    assert_eq!(fetch.status, 200);
    assert_eq!(fetch.records_total, 945);
    assert!(!fetch.non_trading);
    assert!(!fetch.from_cache);
    assert!(!fetch.used_cf_retry);
    assert_eq!(fetch.body, body.as_bytes(), "raw body is stored unmodified");

    let requests = received(&server).await;
    assert_eq!(
        requests.len(),
        1,
        "plain-first: exactly one API request and no homepage request"
    );
    assert_eq!(requests[0].url.path(), idx::S3_PATH);
    assert_eq!(requests[0].url.query(), Some("date=20261120"));
    assert!(
        requests[0].headers.get("cookie").is_none(),
        "the first request must be cookie-free"
    );
}

#[tokio::test]
async fn idx_broker_summary_plain_200_uses_the_unpaged_params() {
    let server = MockServer::start().await;
    let body = broker_summary_fixture();
    Mock::given(method("GET"))
        .and(path(idx::S4_PATH))
        .and(query_param("length", "9999"))
        .and(query_param("start", "0"))
        .and(query_param("date", IDX_DATE))
        .respond_with(json_response(200, &body))
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let fetch = idx::fetch_broker_summary(&cfg, IDX_DATE).await.unwrap();
    assert_eq!(fetch.kind, idx::IdxKind::BrokerSummary);
    assert_eq!(fetch.records_total, 88);
    assert_eq!(fetch.body, body.as_bytes());
    assert_eq!(received(&server).await.len(), 1);
}

#[tokio::test]
async fn idx_empty_payload_is_a_non_trading_day_with_no_retry() {
    let server = MockServer::start().await;
    let body = fixture_text("idx_stock_summary_holiday.json");
    Mock::given(method("GET"))
        .and(path(idx::S3_PATH))
        .and(query_param("date", HOLIDAY_DATE))
        .respond_with(json_response(200, &body))
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let fetch = idx::fetch_stock_summary(&cfg, HOLIDAY_DATE).await.unwrap();

    assert!(
        fetch.non_trading,
        "recordsTotal=0 + data=[] is a non-trading day"
    );
    assert_eq!(fetch.records_total, 0);
    assert_eq!(fetch.status, 200);
    assert_eq!(fetch.body, body.as_bytes());
    assert_eq!(
        received(&server).await.len(),
        1,
        "a non-trading day must not be retried"
    );
}

#[tokio::test]
async fn idx_403_then_403_fails_after_one_homepage_retry() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(idx::S3_PATH))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_raw(b"<html>Just a moment...</html>".to_vec(), "text/html"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(homepage_with_cf_cookie())
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let error = idx::fetch_stock_summary(&cfg, IDX_DATE).await.unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("403"),
        "error must report the status: {message}"
    );
    assert!(
        message.contains("Cloudflare") || message.contains("__cf_bm"),
        "error must explain the Cloudflare situation: {message}"
    );
    assert!(
        message.contains("challenge") || message.contains("bypass"),
        "error must state that no challenge bypass was attempted: {message}"
    );

    let requests = received(&server).await;
    assert_eq!(
        count_path(&requests, idx::S3_PATH),
        2,
        "exactly one API retry"
    );
    assert_eq!(count_path(&requests, "/"), 1, "exactly one homepage fetch");
    assert!(
        !staging::stock_summary_path(&cfg.staging_dir, IDX_DATE).exists(),
        "nothing may be staged when the IDX endpoint is blocked"
    );
}

#[tokio::test]
async fn idx_403_then_200_succeeds_after_the_cookie_retry() {
    let server = MockServer::start().await;
    let body = stock_summary_fixture();
    // First API call -> 403, second (after the homepage cookie) -> 200.
    Mock::given(method("GET"))
        .and(path(idx::S3_PATH))
        .respond_with(ResponseTemplate::new(403))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(idx::S3_PATH))
        .respond_with(json_response(200, &body))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(homepage_with_cf_cookie())
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let fetch = idx::fetch_stock_summary(&cfg, IDX_DATE).await.unwrap();
    assert_eq!(fetch.status, 200);
    assert!(fetch.used_cf_retry);
    assert_eq!(fetch.records_total, 945);
    assert_eq!(fetch.body, body.as_bytes());

    let requests = received(&server).await;
    assert_eq!(count_path(&requests, idx::S3_PATH), 2);
    assert_eq!(count_path(&requests, "/"), 1);

    let api_requests: Vec<&wiremock::Request> = requests
        .iter()
        .filter(|request| request.url.path() == idx::S3_PATH)
        .collect();
    assert!(
        api_requests[0].headers.get("cookie").is_none(),
        "the first IDX request is plain and cookie-free"
    );
    let retry_cookie = api_requests[1]
        .headers
        .get("cookie")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert!(
        retry_cookie.contains("__cf_bm"),
        "the retried IDX request must carry the __cf_bm cookie, got `{retry_cookie}`"
    );
}

#[tokio::test]
async fn idx_302_is_an_endpoint_path_error_and_stages_no_html() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(idx::S3_PATH))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", "/primary/TradingSummary/GetStockSummary.html"),
        )
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let error = idx::fetch_stock_summary(&cfg, IDX_DATE).await.unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("302"),
        "error must report the status: {message}"
    );
    assert!(
        message.contains("redirect") && message.contains("endpoint-path"),
        "a redirect must be reported as an endpoint-path error: {message}"
    );

    assert!(
        !staging::stock_summary_path(&cfg.staging_dir, IDX_DATE).exists(),
        "HTML must never be staged as JSON"
    );
    assert_eq!(
        received(&server).await.len(),
        1,
        "a redirect is not retried"
    );
}

#[tokio::test]
async fn idx_5xx_is_retried_once_then_fails() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(idx::S3_PATH))
        .respond_with(ResponseTemplate::new(503).set_body_string("service unavailable"))
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let error = idx::fetch_stock_summary(&cfg, IDX_DATE).await.unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("503"), "{message}");
    assert!(message.contains("bounded retry"), "{message}");
    assert_eq!(
        received(&server).await.len(),
        2,
        "5xx gets exactly one bounded retry"
    );
    assert!(!staging::stock_summary_path(&cfg.staging_dir, IDX_DATE).exists());
}

#[tokio::test]
async fn idx_200_non_json_body_is_rejected() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(idx::S3_PATH))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(b"<html><body>challenge</body></html>".to_vec(), "text/html"),
        )
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let error = idx::fetch_stock_summary(&cfg, IDX_DATE).await.unwrap_err();
    assert!(
        format!("{error:#}").contains("not JSON"),
        "HTML must never be accepted as a staged JSON payload"
    );
    assert!(!staging::stock_summary_path(&cfg.staging_dir, IDX_DATE).exists());
}

#[tokio::test]
async fn idx_fresh_staged_payload_is_reused_with_zero_requests() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let cfg = app_config("https://api.invalid.example", &server.uri(), tmp.path());

    let body = stock_summary_fixture();
    let staged = staging::stock_summary_path(&cfg.staging_dir, IDX_DATE);
    staging::write_raw_atomic(&staged, body.as_bytes()).unwrap();

    let fetch = idx::fetch_stock_summary(&cfg, IDX_DATE).await.unwrap();
    assert!(fetch.from_cache);
    assert_eq!(fetch.status, 200);
    assert_eq!(fetch.records_total, 945);
    assert!(!fetch.non_trading);
    assert_eq!(fetch.body, body.as_bytes());
    assert!(
        received(&server).await.is_empty(),
        "a fresh staged payload must be reused without any network request"
    );
}

// ---------------------------------------------------------------------------
// `api.co.id` client (`S1` / `S2`)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn api_orderbook_200_first_try_records_no_retry() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    let body = orderbook_fixture();
    mount_api(&server, api_co_id::S1_ORDERBOOK_PATH, "BBCA", 200, &body).await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());

    let fetch = api_co_id::fetch_orderbook(&cfg, "bbca").await.unwrap();
    assert_eq!(fetch.status, 200);
    assert_eq!(fetch.retries, 0);
    assert_eq!(fetch.body, body.as_bytes());

    let requests = received(&server).await;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url.path(), "/idx/v2/orderbook/BBCA");
    assert_eq!(
        requests[0]
            .headers
            .get(api_co_id::API_KEY_HEADER)
            .unwrap()
            .to_str()
            .unwrap(),
        TEST_KEY,
        "the request must carry the x-api-co-id header"
    );

    let ledger = QuotaLedger::open(&cfg.quota_state_path()).unwrap();
    assert_eq!(
        ledger.count_current_month(),
        1,
        "one attempt = one quota hit"
    );
}

#[tokio::test]
async fn api_429_then_200_records_one_retry() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    let body = orderbook_fixture();
    Mock::given(method("GET"))
        .and(path("/idx/v2/orderbook/BBCA"))
        .respond_with(json_response(429, r#"{"message":"rate limited"}"#))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    mount_api(&server, api_co_id::S1_ORDERBOOK_PATH, "BBCA", 200, &body).await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());

    let fetch = api_co_id::fetch_orderbook(&cfg, "BBCA").await.unwrap();
    assert_eq!(fetch.status, 200);
    assert_eq!(fetch.retries, 1, "the 429 must be retried exactly once");
    assert_eq!(fetch.body, body.as_bytes());
    assert_eq!(received(&server).await.len(), 2);

    let ledger = QuotaLedger::open(&cfg.quota_state_path()).unwrap();
    assert_eq!(
        ledger.count_current_month(),
        2,
        "every attempt including the retry costs a quota hit"
    );
}

#[tokio::test]
async fn api_5xx_then_200_records_one_retry() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    let body = broksum_fixture();
    Mock::given(method("GET"))
        .and(path("/idx/v2/broker-summary/BBCA"))
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    mount_api(
        &server,
        api_co_id::S2_BROKER_SUMMARY_PATH,
        "BBCA",
        200,
        &body,
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());

    let fetch = api_co_id::fetch_broker_summary(&cfg, "BBCA").await.unwrap();
    assert_eq!(fetch.status, 200);
    assert_eq!(fetch.retries, 1);
    assert_eq!(fetch.body, body.as_bytes());
    assert_eq!(received(&server).await.len(), 2);
}

#[tokio::test]
async fn api_401_hard_stops_after_exactly_one_request() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBCA",
        401,
        &denial_fixture(),
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());

    let error = api_co_id::fetch_orderbook(&cfg, "BBCA").await.unwrap_err();
    assert!(
        api_co_id::is_hard_stop(&error),
        "a 401 must surface the distinctive hard-stop error, got: {error:#}"
    );
    let message = format!("{error:#}");
    assert!(message.contains("401"), "{message}");
    assert!(message.contains("hard stop"), "{message}");
    assert_eq!(
        received(&server).await.len(),
        1,
        "a 401 must never be retried"
    );
}

#[tokio::test]
async fn api_quota_cap_halts_before_dispatch_and_leaves_idx_untouched() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBCA",
        200,
        &orderbook_fixture(),
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), &server.uri(), tmp.path());
    std::fs::create_dir_all(&cfg.warehouse_dir).unwrap();

    // Saturate the ledger for the current WIB month.
    let mut hits = serde_json::Map::new();
    hits.insert(
        config::current_month_key(),
        serde_json::Value::from(cfg.monthly_quota_limit),
    );
    let ledger_file = json!({ "version": 1, "hits_by_month": serde_json::Value::Object(hits) });
    std::fs::write(
        cfg.quota_state_path(),
        serde_json::to_vec(&ledger_file).unwrap(),
    )
    .unwrap();

    let error = api_co_id::fetch_orderbook(&cfg, "BBCA").await.unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("quota guardrail"),
        "the quota cap must halt before dispatch: {message}"
    );
    assert!(
        received(&server).await.is_empty(),
        "a quota-cap breach must dispatch zero requests"
    );

    // IDX public S3/S4 never consult the quota ledger.
    mount_idx(
        &server,
        idx::IdxKind::StockSummary,
        200,
        &stock_summary_fixture(),
    )
    .await;
    let idx_fetch = idx::fetch_stock_summary(&cfg, IDX_DATE).await.unwrap();
    assert_eq!(idx_fetch.records_total, 945);
    assert_eq!(received(&server).await.len(), 1);
}

/// Log capture writer: collects every formatted `tracing` line in memory.
#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl LogBuffer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl std::io::Write for LogBuffer {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test]
async fn api_key_is_sent_in_the_header_and_never_logged() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let server = MockServer::start().await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBCA",
        200,
        &orderbook_fixture(),
    )
    .await;
    mount_api(
        &server,
        api_co_id::S2_BROKER_SUMMARY_PATH,
        "BBCA",
        401,
        &denial_fixture(),
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());

    api_co_id::fetch_orderbook(&cfg, "BBCA").await.unwrap();
    let error = api_co_id::fetch_broker_summary(&cfg, "BBCA")
        .await
        .unwrap_err();
    assert!(api_co_id::is_hard_stop(&error));

    let logs = buffer.text();
    assert!(
        !logs.is_empty(),
        "the tracing writer must capture log lines"
    );
    assert!(
        !logs.contains(TEST_KEY),
        "the api.co.id key must never appear in a log line: {logs}"
    );
    assert!(
        logs.contains("<redacted>"),
        "the key must only ever be logged through RedactedApiKey: {logs}"
    );
    assert!(logs.contains("HARD STOP"), "the 401 alert must be logged");

    let requests = received(&server).await;
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(
            request
                .headers
                .get(api_co_id::API_KEY_HEADER)
                .unwrap()
                .to_str()
                .unwrap(),
            TEST_KEY
        );
    }
}

#[tokio::test]
async fn api_missing_credential_fails_fast_with_zero_requests() {
    let _env = lock_env().await;
    let _key = EnvVar::unset("DEV_API_KEY");

    let server = MockServer::start().await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBCA",
        200,
        &orderbook_fixture(),
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());

    let error = api_co_id::fetch_orderbook(&cfg, "BBCA").await.unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("DEV_API_KEY"), "{message}");
    assert!(
        received(&server).await.is_empty(),
        "a missing credential must fail before any HTTP request"
    );
}

#[tokio::test]
async fn api_consecutive_requests_are_throttled() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBCA",
        200,
        &orderbook_fixture(),
    )
    .await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBRI",
        200,
        &orderbook_fixture(),
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let mut cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());
    cfg.watchlist = vec!["BBCA".to_string(), "BBRI".to_string()];
    cfg.request_delay_ms = 50;

    let started = Instant::now();
    api_co_id::fetch_orderbook(&cfg, "BBCA").await.unwrap();
    api_co_id::fetch_orderbook(&cfg, "BBRI").await.unwrap();
    let elapsed = started.elapsed();

    assert!(
        elapsed >= Duration::from_millis(50),
        "consecutive api.co.id requests must be spaced by request_delay_ms, observed {elapsed:?}"
    );
    assert_eq!(received(&server).await.len(), 2);
}

// ---------------------------------------------------------------------------
// Capture orchestration (slot dispatch table)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn capture_pre_open_stages_one_s1_payload_per_watchlist_symbol() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    let body = orderbook_fixture();
    mount_api(&server, api_co_id::S1_ORDERBOOK_PATH, "BBCA", 200, &body).await;
    mount_api(&server, api_co_id::S1_ORDERBOOK_PATH, "BBRI", 200, &body).await;

    let tmp = TempDir::new().unwrap();
    let mut cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());
    cfg.watchlist = vec!["BBCA".to_string(), "BBRI".to_string()];

    let outcome = capture::run_capture(&cfg, Slot::PreOpen, Some(IDX_DATE))
        .await
        .unwrap();

    assert_eq!(outcome.slot, Slot::PreOpen);
    assert_eq!(outcome.date_key, IDX_DATE);
    assert_eq!(outcome.files.len(), 2);
    assert!(!outcome.non_trading);
    assert!(outcome.skipped.is_none());

    let bbca = staging::orderbook_path(&cfg.staging_dir, IDX_DATE, "pre_open", "BBCA");
    let bbri = staging::orderbook_path(&cfg.staging_dir, IDX_DATE, "pre_open", "BBRI");
    assert_ne!(bbca, bbri, "each symbol gets a distinct staged path");
    assert_eq!(staging::read_staged(&bbca).unwrap(), body.as_bytes());
    assert_eq!(staging::read_staged(&bbri).unwrap(), body.as_bytes());

    let manifest = staging::read_manifest(&cfg.staging_dir, IDX_DATE).unwrap();
    assert_eq!(manifest.len(), 2, "one manifest line per staged symbol");
    assert_eq!(manifest[0].slot, "pre_open");
    assert_eq!(manifest[0].source, staging::API_SOURCE_DIR);
    assert_eq!(manifest[0].endpoint, api_co_id::S1_ORDERBOOK_PATH);
    assert_eq!(manifest[0].symbol.as_deref(), Some("BBCA"));
    assert_eq!(manifest[0].http_status, 200);
    assert!(manifest[0].records_total.is_none());
    assert_eq!(manifest[0].raw_volume_unit, "shares");
    assert!(manifest[0].captured_at_wib.ends_with("+07:00"));
    assert_eq!(manifest[0].raw_file, bbca.display().to_string());
    assert!(staging::read_staged(Path::new(&manifest[0].raw_file)).is_ok());
    assert_eq!(received(&server).await.len(), 2);
}

#[tokio::test]
async fn capture_intraday_slots_coexist_without_overwriting() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBCA",
        200,
        &orderbook_fixture(),
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());

    let mut paths = Vec::new();
    for slot in [Slot::PreOpen, Slot::MidDay, Slot::PreClose] {
        let outcome = capture::run_capture(&cfg, slot, Some(IDX_DATE))
            .await
            .unwrap();
        assert_eq!(outcome.files.len(), 1);
        paths.push(outcome.files[0].clone());
    }

    assert_eq!(paths.len(), 3);
    assert_ne!(paths[0], paths[1]);
    assert_ne!(paths[1], paths[2]);
    for (path, label) in paths.iter().zip(["pre_open", "mid_day", "pre_close"]) {
        assert!(path.exists(), "{} must exist", path.display());
        assert!(
            path.to_string_lossy().contains(label),
            "{} must include the slot label {label}",
            path.display()
        );
    }
    assert!(
        staging::read_staged(&paths[0]).unwrap() == orderbook_fixture().as_bytes(),
        "the earlier slot must keep its payload"
    );
    assert_eq!(received(&server).await.len(), 3);
    assert_eq!(
        staging::read_manifest(&cfg.staging_dir, IDX_DATE)
            .unwrap()
            .len(),
        3
    );
}

#[tokio::test]
async fn capture_eod_broksum_stages_one_s2_payload_per_symbol() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    let body = broksum_fixture();
    mount_api(
        &server,
        api_co_id::S2_BROKER_SUMMARY_PATH,
        "BBCA",
        200,
        &body,
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());

    let outcome = capture::run_capture(&cfg, Slot::EodBroksum, Some(IDX_DATE))
        .await
        .unwrap();

    assert_eq!(outcome.files.len(), 1);
    let expected = staging::per_stock_broksum_path(&cfg.staging_dir, IDX_DATE, "BBCA");
    assert_eq!(outcome.files[0], expected);
    assert_eq!(staging::read_staged(&expected).unwrap(), body.as_bytes());

    let manifest = staging::read_manifest(&cfg.staging_dir, IDX_DATE).unwrap();
    assert_eq!(manifest.len(), 1);
    assert_eq!(manifest[0].endpoint, api_co_id::S2_BROKER_SUMMARY_PATH);
    assert_eq!(manifest[0].slot, "eod_broksum");
    assert_eq!(manifest[0].symbol.as_deref(), Some("BBCA"));
}

#[tokio::test]
async fn capture_eod_idx_stages_s3_and_s4_with_manifest_metadata() {
    let server = MockServer::start().await;
    let stock = stock_summary_fixture();
    let broker = broker_summary_fixture();
    mount_idx(&server, idx::IdxKind::StockSummary, 200, &stock).await;
    mount_idx(&server, idx::IdxKind::BrokerSummary, 200, &broker).await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), &server.uri(), tmp.path());

    let outcome = capture::run_capture(&cfg, Slot::EodIdx, Some(IDX_DATE))
        .await
        .unwrap();

    assert_eq!(outcome.slot, Slot::EodIdx);
    assert_eq!(outcome.records_total_s3, Some(945));
    assert_eq!(outcome.records_total_s4, Some(88));
    assert!(!outcome.non_trading);
    assert_eq!(outcome.files.len(), 2);

    let s3 = staging::stock_summary_path(&cfg.staging_dir, IDX_DATE);
    let s4 = staging::broker_summary_path(&cfg.staging_dir, IDX_DATE);
    assert_eq!(staging::read_staged(&s3).unwrap(), stock.as_bytes());
    assert_eq!(staging::read_staged(&s4).unwrap(), broker.as_bytes());

    let manifest = staging::read_manifest(&cfg.staging_dir, IDX_DATE).unwrap();
    assert_eq!(manifest.len(), 2);
    assert_eq!(manifest[0].source, staging::IDX_SOURCE_DIR);
    assert_eq!(manifest[0].slot, "eod_idx");
    assert_eq!(manifest[0].endpoint, idx::S3_PATH);
    assert_eq!(manifest[0].symbol, None);
    assert_eq!(manifest[0].records_total, Some(945));
    assert_eq!(manifest[0].raw_file, s3.display().to_string());
    assert_eq!(manifest[1].endpoint, idx::S4_PATH);
    assert_eq!(manifest[1].records_total, Some(88));
    assert_eq!(received(&server).await.len(), 2);
}

#[tokio::test]
async fn capture_eod_idx_reuses_the_cache_on_a_second_run() {
    let server = MockServer::start().await;
    mount_idx(
        &server,
        idx::IdxKind::StockSummary,
        200,
        &stock_summary_fixture(),
    )
    .await;
    mount_idx(
        &server,
        idx::IdxKind::BrokerSummary,
        200,
        &broker_summary_fixture(),
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), &server.uri(), tmp.path());

    let first = capture::run_capture(&cfg, Slot::EodIdx, Some(IDX_DATE))
        .await
        .unwrap();
    assert_eq!(first.files.len(), 2);
    assert_eq!(received(&server).await.len(), 2);

    let second = capture::run_capture(&cfg, Slot::EodIdx, Some(IDX_DATE))
        .await
        .unwrap();
    assert_eq!(second.files.len(), 2);
    assert_eq!(
        received(&server).await.len(),
        2,
        "the second EOD_IDX run inside the 300 s window must make zero requests"
    );
    assert_eq!(
        staging::read_manifest(&cfg.staging_dir, IDX_DATE)
            .unwrap()
            .len(),
        4,
        "the cache-reusing run still records its own manifest lines"
    );
}

#[tokio::test]
async fn capture_holiday_stages_empty_payloads_and_exits_cleanly() {
    let server = MockServer::start().await;
    let empty = fixture_text("idx_stock_summary_holiday.json");
    Mock::given(method("GET"))
        .and(path(idx::S3_PATH))
        .and(query_param("date", HOLIDAY_DATE))
        .respond_with(json_response(200, &empty))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(idx::S4_PATH))
        .and(query_param("date", HOLIDAY_DATE))
        .respond_with(json_response(200, &empty))
        .mount(&server)
        .await;

    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), &server.uri(), tmp.path());

    let outcome = capture::run_capture(&cfg, Slot::EodIdx, Some(HOLIDAY_DATE))
        .await
        .expect("a non-trading day is a clean exit (status 0), not an error");

    assert!(outcome.non_trading);
    assert_eq!(outcome.records_total_s3, Some(0));
    assert_eq!(outcome.records_total_s4, Some(0));
    assert_eq!(outcome.files.len(), 2);
    for file in &outcome.files {
        assert!(file.exists(), "the empty payload is still staged");
        assert_eq!(staging::read_staged(file).unwrap(), empty.as_bytes());
    }

    let manifest = staging::read_manifest(&cfg.staging_dir, HOLIDAY_DATE).unwrap();
    assert_eq!(manifest.len(), 2);
    for entry in &manifest {
        assert_eq!(entry.records_total, Some(0));
        assert_eq!(entry.http_status, 200);
    }
    assert_eq!(
        received(&server).await.len(),
        2,
        "non-trading days are never retried"
    );
}

#[tokio::test]
async fn capture_fallback_3a_skips_api_slots_with_zero_requests() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let mut cfg = app_config(&server.uri(), &server.uri(), tmp.path());
    cfg.mode = Mode::Fallback3a;

    for slot in [
        Slot::PreOpen,
        Slot::MidDay,
        Slot::PreClose,
        Slot::EodBroksum,
    ] {
        let outcome = capture::run_capture(&cfg, slot, Some(IDX_DATE))
            .await
            .unwrap_or_else(|error| panic!("fallback_3a must exit cleanly for {slot}: {error:#}"));
        let reason = outcome.skipped.expect("the skipped reason is exposed");
        assert!(
            reason.starts_with("fallback_3a"),
            "the skip reason must name the mode: {reason}"
        );
        assert!(outcome.files.is_empty());
        assert!(!outcome.non_trading);
    }
    assert!(
        received(&server).await.is_empty(),
        "fallback_3a must make zero api.co.id requests"
    );

    // EOD_IDX remains allowed in fallback_3a.
    mount_idx(
        &server,
        idx::IdxKind::StockSummary,
        200,
        &stock_summary_fixture(),
    )
    .await;
    mount_idx(
        &server,
        idx::IdxKind::BrokerSummary,
        200,
        &broker_summary_fixture(),
    )
    .await;
    let outcome = capture::run_capture(&cfg, Slot::EodIdx, Some(IDX_DATE))
        .await
        .unwrap();
    assert!(
        outcome.skipped.is_none(),
        "EOD_IDX is allowed in fallback_3a"
    );
    assert_eq!(outcome.files.len(), 2);
}

#[tokio::test]
async fn capture_unverified_refuses_api_slots_without_requests() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let mut cfg = app_config(&server.uri(), &server.uri(), tmp.path());
    cfg.mode = Mode::Unverified;

    for slot in [Slot::PreOpen, Slot::EodBroksum] {
        let error = capture::run_capture(&cfg, slot, Some(IDX_DATE))
            .await
            .unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("preflight"),
            "the refusal must tell the operator to run preflight: {message}"
        );
        assert!(
            message.contains("eod-idx"),
            "the refusal must name the usable slot"
        );
    }
    assert!(
        received(&server).await.is_empty(),
        "an unverified mode must make zero requests"
    );

    // EOD_IDX works in any mode, including `unverified`.
    mount_idx(
        &server,
        idx::IdxKind::StockSummary,
        200,
        &stock_summary_fixture(),
    )
    .await;
    mount_idx(
        &server,
        idx::IdxKind::BrokerSummary,
        200,
        &broker_summary_fixture(),
    )
    .await;
    let outcome = capture::run_capture(&cfg, Slot::EodIdx, Some(IDX_DATE))
        .await
        .unwrap();
    assert_eq!(outcome.files.len(), 2);
}

#[tokio::test]
async fn capture_401_hard_stop_aborts_remaining_symbols() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBCA",
        401,
        &denial_fixture(),
    )
    .await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BBRI",
        200,
        &orderbook_fixture(),
    )
    .await;
    mount_api(
        &server,
        api_co_id::S1_ORDERBOOK_PATH,
        "BMRI",
        200,
        &orderbook_fixture(),
    )
    .await;

    let tmp = TempDir::new().unwrap();
    let mut cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());
    cfg.watchlist = vec!["BBCA".to_string(), "BBRI".to_string(), "BMRI".to_string()];

    let error = capture::run_capture(&cfg, Slot::PreOpen, Some(IDX_DATE))
        .await
        .unwrap_err();
    assert!(
        api_co_id::is_hard_stop(&error),
        "the capture error must preserve the hard-stop marker: {error:#}"
    );

    let requests = received(&server).await;
    assert_eq!(
        requests.len(),
        1,
        "a 401 must abort the job: remaining symbols are never requested"
    );
    assert_eq!(requests[0].url.path(), "/idx/v2/orderbook/BBCA");

    for symbol in ["BBCA", "BBRI", "BMRI"] {
        assert!(
            !staging::orderbook_path(&cfg.staging_dir, IDX_DATE, "pre_open", symbol).exists(),
            "{symbol} must not be staged after a hard stop"
        );
    }
    assert!(staging::read_manifest(&cfg.staging_dir, IDX_DATE)
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn capture_partial_failure_keeps_already_staged_symbols() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/idx/v2/orderbook/BBCA"))
        .and(header(api_co_id::API_KEY_HEADER, TEST_KEY))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let body = orderbook_fixture();
    mount_api(&server, api_co_id::S1_ORDERBOOK_PATH, "BBRI", 200, &body).await;

    let tmp = TempDir::new().unwrap();
    let mut cfg = app_config(&server.uri(), "https://idx.invalid.example", tmp.path());
    cfg.watchlist = vec!["BBCA".to_string(), "BBRI".to_string()];

    let error = capture::run_capture(&cfg, Slot::PreOpen, Some(IDX_DATE))
        .await
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("partial api.co.id capture failure"),
        "the run must exit non-zero with a partial-failure summary: {message}"
    );
    assert!(message.contains("BBCA"), "{message}");

    let bbri = staging::orderbook_path(&cfg.staging_dir, IDX_DATE, "pre_open", "BBRI");
    assert!(
        bbri.exists(),
        "the already-staged symbol must survive the partial failure"
    );
    assert_eq!(staging::read_staged(&bbri).unwrap(), body.as_bytes());

    let manifest = staging::read_manifest(&cfg.staging_dir, IDX_DATE).unwrap();
    assert_eq!(manifest.len(), 1);
    assert_eq!(manifest[0].symbol.as_deref(), Some("BBRI"));

    // BBCA: 3 bounded attempts; BBRI: 1 successful attempt.
    assert_eq!(received(&server).await.len(), 4);
}

#[tokio::test]
async fn capture_invalid_date_is_rejected_before_any_request() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let cfg = app_config(&server.uri(), &server.uri(), tmp.path());

    for bad in ["2026-11-20", "2026112", "20260230", "not-a-date"] {
        let error = capture::run_capture(&cfg, Slot::EodIdx, Some(bad))
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("invalid --date"),
            "`{bad}` must be rejected with an actionable message: {error:#}"
        );
    }
    assert!(received(&server).await.is_empty());
}

// ---------------------------------------------------------------------------
// Guardrail greps enforced as compile-time-ish assertions
// ---------------------------------------------------------------------------

#[test]
fn module_constants_never_reference_the_forbidden_trading_info_endpoint() {
    assert!(!idx::S3_PATH.contains("TradingInfoDaily"));
    assert!(!idx::S4_PATH.contains("TradingInfoDaily"));
    assert!(!api_co_id::S1_ORDERBOOK_PATH.contains("TradingInfo"));
    assert!(!api_co_id::S2_BROKER_SUMMARY_PATH.contains("TradingInfo"));
    // `Slot` spelling used by systemd `%i`.
    assert_eq!(Slot::PreOpen.as_str(), "pre-open");
    assert_eq!(Slot::EodIdx.as_str(), "eod-idx");
}
