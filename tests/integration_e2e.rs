//! Cross-cutting offline end-to-end pipeline test (`tasks.md` 7.1).
//!
//! This binary drives the **real** code paths the CLI uses, in order:
//!
//! ```text
//! capture::run_capture (all five slots)
//!     -> raw staging/YYYYMMDD/<source>/... + _manifest.jsonl
//!     -> warehouse::load (embedded DuckDB, Pure SQL ETL)  [run twice]
//!     -> analytics::run (Hybrid 3B / Fallback 3A, table + JSON)
//! ```
//!
//! It covers the three operating situations of the spec delta end-to-end:
//!
//! 1. **`hybrid_3b` full trading day** — `S1` (three intraday slots) + `S2` +
//!    `S3` + `S4` captured from `wiremock`, double load idempotency, and the
//!    Hybrid 3B classification of `BBCA`.
//! 2. **`fallback_3a`** — the four `api.co.id` slots make *zero* requests and
//!    skip cleanly, `EOD_IDX` still captures `S3`+`S4`, Fallback 3A analytics
//!    return actionable per-stock rows, and Hybrid 3B degrades to
//!    `INCOMPLETE_DATA` instead of failing.
//! 3. **Holiday / non-trading day** — `S3`+`S4` answer `recordsTotal: 0`, the
//!    capture stages the empty payloads and exits 0, `load` records
//!    `IsTradingDay = false` with zero facts (idempotently), and `analyze`
//!    yields a header-only table / `[]`.
//!
//! Two cross-cutting guardrails close the file: the five `systemd` timers are
//! asserted against the frozen Mon-Fri `Asia/Jakarta` slot schedule (the unit
//! contract for `market-scheduling`), and `src/` is audited so the forbidden IDX
//! `GetTradingInfoDaily` endpoint never appears in executable code.
//!
//! Everything is offline: HTTP is `wiremock` on loopback, the staging tree and
//! DuckDB file live in a `tempfile` directory, fixtures are only ever read, and
//! no test writes into the repository's real `staging/`, `warehouse/` or
//! `tests/fixtures/`.
//!
//! Scenario-by-scenario spec tracing lives in the doc comments of each test.

mod common;

use std::path::{Path, PathBuf};

use broksum_rs::analytics::{self, AnalyzeMode, OutputFormat};
use broksum_rs::capture::{self, Slot};
use broksum_rs::config::{self, AppConfig, Env, Mode, PipelineState};
use broksum_rs::http::{api_co_id, idx};
use broksum_rs::staging;
use broksum_rs::warehouse::{self, LoadReport};
use common::{fixture_path, fixture_text};
use duckdb::Connection;
use serde_json::Value;
use tempfile::TempDir;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Tuesday, 2026-11-17 — the trading day of the verified `S3` fixture
/// (`samples/idx-stocksummary-json`, 945 rows) and of the `S4` fixture.
const TRADING_DATE: &str = "20261117";
/// Saturday, 2026-11-21 — the verified `recordsTotal: 0` non-trading day
/// (`status/2026-11-22/idx-broksum-20261121-sabtu`).
const HOLIDAY_DATE: &str = "20261121";

/// Throwaway credential; the fake value is never a real key.
const TEST_KEY: &str = "test-dev-api-key-not-a-real-secret";

/// Frozen `_manifest.jsonl` field set (design Decision 2, `openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md`).
const MANIFEST_FIELDS: [&str; 9] = [
    "captured_at_wib",
    "source",
    "endpoint",
    "slot",
    "symbol",
    "http_status",
    "records_total",
    "raw_file",
    "raw_volume_unit",
];

/// Frozen staged paths for the full trading day (`None` = unknown slot).
///
/// All five slots must land on exactly these files; the real `staging/` layout is
/// part of the inter-worker contract, so the e2e asserts byte-for-byte equality
/// against the path helpers rather than a string that merely "contains" the date.
fn expected_paths(staging_dir: &Path, date: &str, symbol: &str) -> Vec<PathBuf> {
    vec![
        staging::orderbook_path(staging_dir, date, "pre_open", symbol),
        staging::orderbook_path(staging_dir, date, "mid_day", symbol),
        staging::orderbook_path(staging_dir, date, "pre_close", symbol),
        staging::per_stock_broksum_path(staging_dir, date, symbol),
        staging::stock_summary_path(staging_dir, date),
        staging::broker_summary_path(staging_dir, date),
    ]
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// Structurally build an `AppConfig` for one throwaway root (bypassing TOML).
///
/// `mode` is deliberately [`Mode::Unverified`]: every test proves that the
/// **persisted preflight verdict** (`save_pipeline_state`) is what the pipeline
/// actually obeys (`AppConfig::effective_mode`).
fn e2e_config(root: &Path, api_base: &str, idx_base: &str) -> AppConfig {
    let warehouse_dir = root.join("warehouse");
    AppConfig {
        env: Env::Dev,
        watchlist: vec!["BBCA".to_string()],
        monthly_quota_limit: config::DEFAULT_MONTHLY_QUOTA_LIMIT,
        mode: Mode::Unverified,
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

/// Persist a preflight verdict exactly as `preflight::run_preflight` would.
fn persist_mode(cfg: &AppConfig, mode: Mode) {
    let state = PipelineState {
        mode,
        verified_at_wib: Some(config::wib_timestamp()),
        detail: serde_json::json!({
            "source": "tests/integration_e2e.rs",
            "decision": mode.as_str(),
        }),
    };
    config::save_pipeline_state(&cfg.state_path(), &state)
        .unwrap_or_else(|error| panic!("cannot persist the {mode} verdict: {error:#}"));
    assert_eq!(
        cfg.effective_mode().expect("effective mode"),
        mode,
        "the persisted verdict must win over the configured default"
    );
}

/// Guardrail: the whole e2e only ever talks to the loopback mock server.
fn assert_loopback_targets(cfg: &AppConfig) {
    for url in [&cfg.api_co_id_base_url, &cfg.idx_base_url] {
        assert!(
            url.starts_with("http://127.0.0.1:") || url.starts_with("http://[::1]:"),
            "e2e target {url} is not loopback; the test must stay offline"
        );
    }
}

fn json_response(status: u16, body: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_raw(body.as_bytes().to_vec(), "application/json")
}

/// Mount one `api.co.id` `S1`/`S2` response; the matcher includes the credential
/// header so a request without `x-api-co-id` never matches.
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

/// Mount one IDX `S3`/`S4` response for `date` (matched on the `date` query param).
async fn mount_idx(server: &MockServer, kind: idx::IdxKind, date: &str, body: &str) {
    Mock::given(method("GET"))
        .and(path(kind.endpoint_path()))
        .and(query_param("date", date))
        .respond_with(json_response(200, body))
        .mount(server)
        .await;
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

/// Every received request must target the loopback mock; nothing else was dialled.
fn assert_all_requests_loopback(requests: &[wiremock::Request]) {
    for request in requests {
        let host = request
            .url
            .host_str()
            .expect("wiremock request URL has a host");
        assert!(
            host == "127.0.0.1" || host == "localhost" || host == "::1",
            "the e2e made a non-loopback request to {host}: {}",
            request.url
        );
    }
}

// ---------------------------------------------------------------------------
// DuckDB read helpers (read-only assertions over the loaded warehouse)
// ---------------------------------------------------------------------------

fn connect(cfg: &AppConfig) -> Connection {
    warehouse::connect(&cfg.db_path)
        .unwrap_or_else(|error| panic!("cannot open the e2e warehouse: {error:#}"))
}

fn query_i64(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0))
        .unwrap_or_else(|error| panic!("query failed: {sql}\n{error:#}"))
}

fn query_f64(conn: &Connection, sql: &str) -> f64 {
    conn.query_row(sql, [], |row| row.get(0))
        .unwrap_or_else(|error| panic!("query failed: {sql}\n{error:#}"))
}

fn query_bool(conn: &Connection, sql: &str) -> bool {
    conn.query_row(sql, [], |row| row.get(0))
        .unwrap_or_else(|error| panic!("query failed: {sql}\n{error:#}"))
}

fn query_text(conn: &Connection, sql: &str) -> String {
    conn.query_row(sql, [], |row| row.get(0))
        .unwrap_or_else(|error| panic!("query failed: {sql}\n{error:#}"))
}

fn approx(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= 1e-6 * expected.abs().max(1.0)
}

/// Number of rows whose composite grain appears more than once (must always be 0).
fn duplicate_grains(conn: &Connection, table: &str, grain: &str) -> i64 {
    query_i64(
        conn,
        &format!(
            "SELECT COUNT(*) FROM (SELECT {grain} FROM {table} \
             GROUP BY {grain} HAVING COUNT(*) > 1)"
        ),
    )
}

// ---------------------------------------------------------------------------
// JSON output helpers (`analytics::run` rows are serialized with serde)
// ---------------------------------------------------------------------------

fn json_rows(output: &str) -> Vec<Value> {
    serde_json::from_str(output)
        .unwrap_or_else(|error| panic!("analytics JSON output is not valid JSON: {error:#}"))
}

fn find_row<'a>(rows: &'a [Value], stock_code: &str) -> Option<&'a Value> {
    rows.iter()
        .find(|row| row.get("stock_code").and_then(Value::as_str) == Some(stock_code))
}

fn field_f64(row: &Value, key: &str) -> f64 {
    row.get(key)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("row field `{key}` is not a JSON number: {row}"))
}

fn field_i64(row: &Value, key: &str) -> i64 {
    row.get(key)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("row field `{key}` is not a JSON integer: {row}"))
}

fn field_text(row: &Value, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("row field `{key}` is not a JSON string: {row}"))
        .to_string()
}

/// Assert the full trading day produced exactly the expected table counts.
fn assert_full_day_counts(report: &LoadReport) {
    let expected: [(&str, u64); 9] = [
        ("Dim_Date", 1),
        ("Dim_TimeSlot", 4),
        ("Dim_Stock", 945),
        ("Dim_Broker", 88),
        ("Dim_Source", 4),
        ("Fact_OrderbookSnapshot", 15), // 3 intraday slots x 5 price levels
        ("Fact_StockBrokerSummary", 6), // 6 S2 broker rows
        ("Fact_StockDailySummary", 945), // one S3 row per listed issuer
        ("Fact_MarketBrokerSummary", 88), // one S4 row per exchange member
    ];
    for (table, count) in expected {
        assert_eq!(
            report.table_counts.get(table).copied(),
            Some(count),
            "unexpected row count for {table} (load for {})",
            report.date_key
        );
    }
}

/// Zero duplicate composite keys across every dimension/fact grain.
fn assert_no_duplicate_grains(conn: &Connection) {
    let checks: [(&str, &str); 4] = [
        (
            "Fact_OrderbookSnapshot",
            "DateKey, TimeSlotKey, StockKey, SourceKey, PriceLevel",
        ),
        (
            "Fact_StockBrokerSummary",
            "DateKey, StockKey, BrokerKey, SourceKey",
        ),
        ("Fact_StockDailySummary", "DateKey, StockKey, SourceKey"),
        ("Fact_MarketBrokerSummary", "DateKey, BrokerKey, SourceKey"),
    ];
    for (table, grain) in checks {
        assert_eq!(
            duplicate_grains(conn, table, grain),
            0,
            "{table} has duplicate rows for its UNIQUE grain ({grain})"
        );
    }
    assert_eq!(
        query_i64(
            conn,
            "SELECT COUNT(*) FROM (SELECT StockCode FROM Dim_Stock GROUP BY StockCode HAVING COUNT(*) > 1)"
        ),
        0,
        "Dim_Stock.StockCode is not unique"
    );
    assert_eq!(
        query_i64(
            conn,
            "SELECT COUNT(*) FROM (SELECT IDFirm FROM Dim_Broker GROUP BY IDFirm HAVING COUNT(*) > 1)"
        ),
        0,
        "Dim_Broker.IDFirm is not unique"
    );
}

/// Read `_manifest.jsonl` and return its parsed lines (raw, before the typed reader).
fn raw_manifest_lines(cfg: &AppConfig, date: &str) -> Vec<Value> {
    let path = staging::manifest_path(&cfg.staging_dir, date);
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read manifest {}: {error}", path.display()));
    raw.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str::<Value>(line).unwrap_or_else(|error| {
                panic!(
                    "manifest {} line is not JSON: {error}\n{line}",
                    path.display()
                )
            })
        })
        .collect()
}

/// Assert every manifest line carries exactly the frozen nine-field contract.
fn assert_manifest_contract(cfg: &AppConfig, date: &str, expected_lines: usize) -> Vec<Value> {
    let lines = raw_manifest_lines(cfg, date);
    assert_eq!(
        lines.len(),
        expected_lines,
        "unexpected manifest line count for {date}"
    );
    let mut expected_keys: Vec<String> = MANIFEST_FIELDS.iter().map(|f| f.to_string()).collect();
    expected_keys.sort();
    for (index, line) in lines.iter().enumerate() {
        let object = line
            .as_object()
            .unwrap_or_else(|| panic!("manifest line {index} is not a JSON object: {line}"));
        let mut keys: Vec<String> = object.keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys, expected_keys,
            "manifest line {index} does not match the frozen field contract"
        );
        assert!(
            object["captured_at_wib"]
                .as_str()
                .is_some_and(|value| value.ends_with("+07:00")),
            "manifest line {index} captured_at_wib must be RFC 3339 with +07:00: {line}"
        );
        assert_eq!(
            object["raw_volume_unit"].as_str(),
            Some("shares"),
            "manifest line {index} must declare the raw volume unit: {line}"
        );
    }
    lines
}

/// Read the repo-relative fixtures without ever writing to `tests/fixtures/`.
fn s2_broker_rows() -> Vec<Value> {
    let value = common::fixture_json("api_co_id_broksum_response.json");
    value["data"]["brokers"]
        .as_array()
        .expect("S2 fixture `data.brokers` array")
        .clone()
}

// ---------------------------------------------------------------------------
// 1. Hybrid 3B — full five-slot trading day
// ---------------------------------------------------------------------------

/// A complete `hybrid_3b` trading day, end to end.
///
/// Scenario tracing:
/// - `data-capture` / "Intraday S1 capture in Hybrid Mode": three `S1` slots
///   staged, one file per watchlist symbol, one payload per slot.
/// - `data-capture` / "EOD IDX capture in any mode": `S3` (`?date=`) + `S4`
///   (`?length=9999&start=0&date=`) staged.
/// - `data-capture` / "Multiple intraday slots coexist without overwrite" and
///   "Decoupled ... staging": frozen path layout + `_manifest.jsonl` contract.
/// - `warehouse-etl` / "Warehouse schema initialization", "Repeated ETL
///   execution produces identical row counts", "New intraday slot preserves
///   previous slots", "Share-to-Lot volume conversion", "Automatic Dim_Broker
///   upsert from S4", "UTC timestamp conversion to WIB".
/// - `anomaly-analytics` / "Hybrid Mode (3B) daily anomaly classification"
///   (deterministic label for the fixture data, and it is NOT `INCOMPLETE_DATA`).
///
/// Fixture arithmetic for `BBCA` (2026-11-17): top-5 bids 99,163 lots vs top-5
/// offers 24,352 lots (ratio ≈ 4.072, bid-dominant in all 3 slots), S2 top-3 net
/// buy 177,000 lots == top-3 net sell 177,000 lots, `Close 5500 < Previous 5600`
/// -> design Decision 6 precedence (`openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md`)
/// yields `POTENTIAL_FAKE_BID` (valid accumulation needs `ClosePrice >= PreviousPrice` and net-buy > net-sell).
#[tokio::test]
async fn hybrid_3b_full_day_captures_all_slots_loads_idempotently_and_classifies_bbca() {
    // `DEV_API_KEY` is process-global: hold the shared mutex and restore on drop.
    let _env_guard = common::async_env_lock().lock().await;
    let _key = common::EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    let s1 = fixture_text("api_co_id_orderbook_response.json");
    let s2 = fixture_text("api_co_id_broksum_response.json");
    let s3 = fixture_text("idx_stock_summary_eod.json");
    let s4 = fixture_text("idx_broker_summary_eod.json");

    mount_api(&server, api_co_id::S1_ORDERBOOK_PATH, "BBCA", 200, &s1).await;
    mount_api(&server, api_co_id::S2_BROKER_SUMMARY_PATH, "BBCA", 200, &s2).await;
    mount_idx(&server, idx::IdxKind::StockSummary, TRADING_DATE, &s3).await;
    mount_idx(&server, idx::IdxKind::BrokerSummary, TRADING_DATE, &s4).await;

    let tmp = TempDir::new().expect("tempdir");
    let cfg = e2e_config(tmp.path(), &server.uri(), &server.uri());
    assert_loopback_targets(&cfg);
    persist_mode(&cfg, Mode::Hybrid3b);

    // -- capture all five slots ------------------------------------------------
    let mut staged: Vec<PathBuf> = Vec::new();
    for slot in [
        Slot::PreOpen,
        Slot::MidDay,
        Slot::PreClose,
        Slot::EodBroksum,
        Slot::EodIdx,
    ] {
        let outcome = capture::run_capture(&cfg, slot, Some(TRADING_DATE))
            .await
            .unwrap_or_else(|error| panic!("capture {slot} failed: {error:#}"));
        assert_eq!(outcome.slot, slot);
        assert_eq!(outcome.date_key, TRADING_DATE);
        assert!(
            !outcome.non_trading,
            "{slot} on a trading day is not non_trading"
        );
        assert!(
            outcome.skipped.is_none(),
            "{slot} must not be skipped in hybrid_3b"
        );
        if slot == Slot::EodIdx {
            assert_eq!(outcome.records_total_s3, Some(945));
            assert_eq!(outcome.records_total_s4, Some(88));
            assert_eq!(outcome.files.len(), 2);
        } else {
            assert_eq!(outcome.files.len(), 1, "one staged payload per api slot");
        }
        staged.extend(outcome.files);
    }

    // Frozen staging paths: exact equality with the documented layout.
    let expected = expected_paths(&cfg.staging_dir, TRADING_DATE, "BBCA");
    assert_eq!(
        staged, expected,
        "staging paths drifted from the frozen design Decision 2 layout"
    );
    for path in &staged {
        assert!(path.is_file(), "{} must exist", path.display());
    }
    assert_eq!(staging::read_staged(&staged[0]).unwrap(), s1.as_bytes());
    assert_eq!(staging::read_staged(&staged[1]).unwrap(), s1.as_bytes());
    assert_eq!(staging::read_staged(&staged[2]).unwrap(), s1.as_bytes());
    assert_eq!(staging::read_staged(&staged[3]).unwrap(), s2.as_bytes());
    assert_eq!(staging::read_staged(&staged[4]).unwrap(), s3.as_bytes());
    assert_eq!(staging::read_staged(&staged[5]).unwrap(), s4.as_bytes());

    // `_manifest.jsonl`: exactly the nine frozen fields, one line per payload.
    let manifest = assert_manifest_contract(&cfg, TRADING_DATE, 6);
    let typed = staging::read_manifest(&cfg.staging_dir, TRADING_DATE).expect("typed manifest");
    assert_eq!(typed.len(), 6);
    let expected_slots = [
        "pre_open",
        "mid_day",
        "pre_close",
        "eod_broksum",
        "eod_idx",
        "eod_idx",
    ];
    for (index, entry) in typed.iter().enumerate() {
        assert_eq!(entry.slot, expected_slots[index], "manifest entry {index}");
        assert_eq!(entry.http_status, 200);
        assert_eq!(entry.raw_volume_unit, staging::RAW_VOLUME_UNIT_SHARES);
        assert_eq!(entry.raw_file, staged[index].display().to_string());
        assert!(staging::read_staged(Path::new(&entry.raw_file)).is_ok());
    }
    // api.co.id payloads: per-symbol, no recordsTotal, S1/S2 endpoints.
    for (entry, raw) in typed.iter().take(4).zip(manifest.iter().take(4)) {
        assert_eq!(entry.source, staging::API_SOURCE_DIR);
        assert_eq!(entry.symbol.as_deref(), Some("BBCA"));
        assert_eq!(entry.records_total, None);
        assert_eq!(raw["symbol"].as_str(), Some("BBCA"));
    }
    assert_eq!(typed[0].endpoint, api_co_id::S1_ORDERBOOK_PATH);
    assert_eq!(typed[1].endpoint, api_co_id::S1_ORDERBOOK_PATH);
    assert_eq!(typed[2].endpoint, api_co_id::S1_ORDERBOOK_PATH);
    assert_eq!(typed[3].endpoint, api_co_id::S2_BROKER_SUMMARY_PATH);
    // IDX payloads: market-wide, recordsTotal carried.
    for entry in typed.iter().skip(4) {
        assert_eq!(entry.source, staging::IDX_SOURCE_DIR);
        assert_eq!(entry.symbol, None);
    }
    assert_eq!(typed[4].endpoint, idx::S3_PATH);
    assert_eq!(typed[4].records_total, Some(945));
    assert_eq!(typed[5].endpoint, idx::S4_PATH);
    assert_eq!(typed[5].records_total, Some(88));

    // Guardrail: exactly the four documented endpoints were hit, nothing else.
    let requests = received(&server).await;
    assert_all_requests_loopback(&requests);
    assert_eq!(requests.len(), 6, "3x S1 + 1x S2 + 1x S3 + 1x S4");
    assert_eq!(
        count_path(&requests, &format!("{}/BBCA", api_co_id::S1_ORDERBOOK_PATH)),
        3
    );
    assert_eq!(
        count_path(
            &requests,
            &format!("{}/BBCA", api_co_id::S2_BROKER_SUMMARY_PATH)
        ),
        1
    );
    assert_eq!(count_path(&requests, idx::S3_PATH), 1);
    assert_eq!(count_path(&requests, idx::S4_PATH), 1);
    assert_eq!(
        count_path(&requests, "/"),
        0,
        "no IDX homepage fetch needed"
    );

    // -- double load (idempotency) --------------------------------------------
    let first = warehouse::load(&cfg, Some(TRADING_DATE), None, None)
        .unwrap_or_else(|error| panic!("first load failed: {error:#}"));
    assert!(!first.non_trading);
    assert_full_day_counts(&first);
    for script in [
        "sql/00_schema.sql",
        "sql/10_etl_idx_stock.sql",
        "sql/11_etl_idx_broker.sql",
        "sql/12_etl_api_orderbook.sql",
        "sql/13_etl_api_broksum.sql",
    ] {
        assert!(
            first.applied_scripts.contains(&script.to_string()),
            "expected ETL script {script} in {:?}",
            first.applied_scripts
        );
    }
    assert!(
        first.skipped_reasons.is_empty(),
        "every source is staged, nothing should be skipped: {:?}",
        first.skipped_reasons
    );

    let second = warehouse::load(&cfg, Some(TRADING_DATE), None, None)
        .unwrap_or_else(|error| panic!("second load failed: {error:#}"));
    assert_eq!(
        first.table_counts, second.table_counts,
        "re-running the ETL must not change any row count"
    );
    assert_full_day_counts(&second);

    let conn = connect(&cfg);
    assert_no_duplicate_grains(&conn);

    // All three intraday slots coexist for the same stock/date (non-volatile).
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_OrderbookSnapshot"),
        15
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(DISTINCT TimeSlotKey) FROM Fact_OrderbookSnapshot"
        ),
        3,
        "PRE_OPEN, MID_DAY and PRE_CLOSE must all survive the second load"
    );
    for (slot_key, slot_name) in [(1, "PRE_OPEN"), (2, "MID_DAY"), (3, "PRE_CLOSE")] {
        assert_eq!(
            query_i64(
                &conn,
                &format!(
                    "SELECT COUNT(*) FROM Fact_OrderbookSnapshot \
                     WHERE TimeSlotKey = {slot_key}"
                )
            ),
            5,
            "{slot_name} must keep its five price levels"
        );
    }
    // `data.as_of` 2026-11-20T07:42:11Z -> Asia/Jakarta (UTC+7).
    assert_eq!(
        query_text(
            &conn,
            "SELECT CAST(MAX(CapturedAtWIB) AS VARCHAR) FROM Fact_OrderbookSnapshot"
        ),
        "2026-11-20 14:42:11"
    );
    // Share -> Lot conversion on both S1 and S3 measures (DOUBLE preserved).
    assert!(approx(
        query_f64(
            &conn,
            "SELECT MAX(BidVolumeLot) FROM Fact_OrderbookSnapshot WHERE PriceLevel = 1"
        ),
        43_366.0
    ));
    assert!(approx(
        query_f64(
            &conn,
            "SELECT MAX(OfferVolumeLot) FROM Fact_OrderbookSnapshot WHERE PriceLevel = 1"
        ),
        1_650.0
    ));
    assert_eq!(
        query_text(
            &conn,
            "SELECT RawVolumeUnit FROM Fact_StockDailySummary f \
             JOIN Dim_Stock s ON s.StockKey = f.StockKey WHERE s.StockCode = 'BBCA'"
        ),
        "shares"
    );
    // Automatic Dim_Broker upsert from S4 (88 exchange members, no manual seed).
    assert_eq!(
        query_text(&conn, "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'CC'"),
        "MANDIRI SEKURITAS"
    );

    // -- analytics: Hybrid 3B, table + JSON -----------------------------------
    let json = analytics::run(
        &cfg,
        AnalyzeMode::Hybrid3b,
        Some(TRADING_DATE),
        OutputFormat::Json,
    )
    .unwrap_or_else(|error| panic!("3B JSON analytics failed: {error:#}"));
    let rows = json_rows(&json);
    assert_eq!(
        rows.len(),
        1,
        "only the watchlist stock has a classification row: {json}"
    );
    let bbca = find_row(&rows, "BBCA").expect("BBCA row");
    assert_ne!(
        field_text(bbca, "label"),
        "INCOMPLETE_DATA",
        "a full 3-slot + S2 day must never classify as INCOMPLETE_DATA: {bbca}"
    );
    assert_eq!(field_text(bbca, "label"), "POTENTIAL_FAKE_BID");
    assert_eq!(field_i64(bbca, "snapshot_slots"), 3);
    assert_eq!(field_i64(bbca, "bid_dominant_slots"), 3);
    assert_eq!(field_i64(bbca, "offer_dominant_slots"), 0);
    assert_eq!(field_i64(bbca, "date_key"), 20261117);
    assert_eq!(field_text(bbca, "full_date"), "2026-11-17");
    for key in [
        "bid_offer_ratio_pre_open",
        "bid_offer_ratio_mid_day",
        "bid_offer_ratio_pre_close",
    ] {
        assert!(
            approx(field_f64(bbca, key), 4.072_068_002_628_121),
            "{key} must be the fixture top-5 ratio 99163/24352 lots: {bbca}"
        );
    }
    assert!(approx(field_f64(bbca, "top3_net_buy"), 177_000.0));
    assert!(approx(field_f64(bbca, "top3_net_sell"), 177_000.0));
    assert!(approx(field_f64(bbca, "net_foreign_flow"), -447_748.0));
    assert!(approx(field_f64(bbca, "close_price"), 5_500.0));
    assert!(approx(field_f64(bbca, "previous_price"), 5_600.0));

    let table = analytics::run(
        &cfg,
        AnalyzeMode::Hybrid3b,
        Some(TRADING_DATE),
        OutputFormat::Table,
    )
    .unwrap_or_else(|error| panic!("3B table analytics failed: {error:#}"));
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 3, "header + separator + one BBCA row: {table}");
    assert!(lines[0].contains("StockCode") && lines[0].contains("Label"));
    assert!(table.contains("BBCA"));
    assert!(table.contains("POTENTIAL_FAKE_BID"));
    assert!(table.ends_with('\n'));
}

// ---------------------------------------------------------------------------
// 2. Fallback 3A — zero api.co.id requests, Pure IDX analytics
// ---------------------------------------------------------------------------

/// `fallback_3a` after a denied preflight, end to end.
///
/// Scenario tracing:
/// - `data-capture` / "Intraday S1 or S2 capture in Fallback Mode": zero
///   `api.co.id` requests, a skip reason naming the mode, exit 0.
/// - `data-capture` / "EOD IDX capture in any mode": `S3`+`S4` still captured.
/// - `warehouse-etl` / "Repeated ETL execution produces identical row counts"
///   with the `S1`/`S2` ETL scripts skipped.
/// - `anomaly-analytics` / "Pure IDX fallback analytical query": per-stock
///   pressure + market-wide broker concentration without S1/S2 fact rows.
/// - `anomaly-analytics` / "Incomplete data retention": Hybrid 3B still returns
///   the BBCA stock-date, labelled `INCOMPLETE_DATA`.
/// - `market-scheduling` / "Intraday timer runs in Fallback Mode 3A": the CLI
///   capture path exits 0 for every skipped slot (same code the units invoke).
#[tokio::test]
async fn fallback_3a_makes_zero_api_co_id_requests_and_keeps_3a_analytics_actionable() {
    let server = MockServer::start().await;
    let s3 = fixture_text("idx_stock_summary_eod.json");
    let s4 = fixture_text("idx_broker_summary_eod.json");

    let tmp = TempDir::new().expect("tempdir");
    let cfg = e2e_config(tmp.path(), &server.uri(), &server.uri());
    assert_loopback_targets(&cfg);
    persist_mode(&cfg, Mode::Fallback3a);

    // No api.co.id mock is mounted at all: a stray request would also 404, but
    // the assertion below is on the *request log*, so zero means zero.
    for slot in [
        Slot::PreOpen,
        Slot::MidDay,
        Slot::PreClose,
        Slot::EodBroksum,
    ] {
        let outcome = capture::run_capture(&cfg, slot, Some(TRADING_DATE))
            .await
            .unwrap_or_else(|error| panic!("fallback_3a {slot} must exit cleanly: {error:#}"));
        let reason = outcome
            .skipped
            .as_deref()
            .unwrap_or_else(|| panic!("{slot} must report a skip reason in fallback_3a"));
        assert!(
            reason.starts_with("fallback_3a"),
            "the skip reason must name the active mode: {reason}"
        );
        assert!(outcome.files.is_empty(), "{slot} must stage nothing");
        assert!(!outcome.non_trading);
    }
    let after_skips = received(&server).await;
    assert!(
        after_skips.is_empty(),
        "fallback_3a made api.co.id requests: {:?}",
        after_skips
            .iter()
            .map(|request| request.url.path().to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        count_path(&after_skips, api_co_id::S1_ORDERBOOK_PATH),
        0,
        "zero /idx/v2/orderbook requests in fallback_3a"
    );
    assert_eq!(
        count_path(&after_skips, api_co_id::S2_BROKER_SUMMARY_PATH),
        0,
        "zero /idx/v2/broker-summary requests in fallback_3a"
    );

    // EOD_IDX is allowed in both modes and never touches api.co.id.
    mount_idx(&server, idx::IdxKind::StockSummary, TRADING_DATE, &s3).await;
    mount_idx(&server, idx::IdxKind::BrokerSummary, TRADING_DATE, &s4).await;
    let eod = capture::run_capture(&cfg, Slot::EodIdx, Some(TRADING_DATE))
        .await
        .expect("EOD_IDX capture in fallback_3a");
    assert!(eod.skipped.is_none(), "EOD_IDX must run in fallback_3a");
    assert_eq!(eod.files.len(), 2);
    assert_eq!(eod.records_total_s3, Some(945));
    assert_eq!(eod.records_total_s4, Some(88));
    assert_eq!(
        eod.files,
        vec![
            staging::stock_summary_path(&cfg.staging_dir, TRADING_DATE),
            staging::broker_summary_path(&cfg.staging_dir, TRADING_DATE),
        ]
    );
    let after_eod = received(&server).await;
    assert_all_requests_loopback(&after_eod);
    assert_eq!(
        after_eod.len(),
        2,
        "only S3 + S4 were fetched: {:?}",
        after_eod
    );
    assert_manifest_contract(&cfg, TRADING_DATE, 2);

    // -- double load with the S1/S2 ETL skipped --------------------------------
    let first = warehouse::load(&cfg, Some(TRADING_DATE), None, None)
        .unwrap_or_else(|error| panic!("first fallback load failed: {error:#}"));
    assert!(!first.non_trading);
    assert_eq!(first.table_counts["Fact_OrderbookSnapshot"], 0);
    assert_eq!(first.table_counts["Fact_StockBrokerSummary"], 0);
    assert_eq!(first.table_counts["Fact_StockDailySummary"], 945);
    assert_eq!(first.table_counts["Fact_MarketBrokerSummary"], 88);
    assert_eq!(first.table_counts["Dim_Broker"], 88);
    assert!(
        !first
            .applied_scripts
            .contains(&"sql/12_etl_api_orderbook.sql".to_string()),
        "S1 ETL must be skipped without staged orderbook files: {:?}",
        first.applied_scripts
    );
    assert!(
        !first
            .applied_scripts
            .contains(&"sql/13_etl_api_broksum.sql".to_string()),
        "S2 ETL must be skipped without staged broker-summary files: {:?}",
        first.applied_scripts
    );
    assert_eq!(
        first
            .skipped_reasons
            .iter()
            .filter(|reason| reason.contains("sql/12_etl_api_orderbook.sql")
                || reason.contains("sql/13_etl_api_broksum.sql"))
            .count(),
        2,
        "both api.co.id ETL scripts must report their skip: {:?}",
        first.skipped_reasons
    );

    let second = warehouse::load(&cfg, Some(TRADING_DATE), None, None)
        .unwrap_or_else(|error| panic!("second fallback load failed: {error:#}"));
    assert_eq!(
        first.table_counts, second.table_counts,
        "the fallback ETL must be idempotent as well"
    );

    // -- Fallback 3A analytics: per-stock rows + market-wide context ----------
    let json = analytics::run(
        &cfg,
        AnalyzeMode::Fallback3a,
        Some(TRADING_DATE),
        OutputFormat::Json,
    )
    .unwrap_or_else(|error| panic!("3A JSON analytics failed: {error:#}"));
    let rows = json_rows(&json);
    assert_eq!(
        rows.len(),
        945,
        "the 3A view returns one row per S3 stock for the date"
    );
    let bbca = find_row(&rows, "BBCA").expect("BBCA 3A row");

    // Per-stock best bid/offer pressure from S3 (volumes are lots).
    assert!(approx(field_f64(bbca, "close_price"), 5_500.0));
    assert!(approx(field_f64(bbca, "previous_price"), 5_600.0));
    assert!(approx(field_f64(bbca, "best_bid_volume_lot"), 43_366.0));
    assert!(approx(field_f64(bbca, "best_offer_volume_lot"), 1_650.0));
    assert!(approx(
        field_f64(bbca, "bid_offer_pressure_ratio"),
        43_366.0 / 1_650.0
    ));
    assert!(approx(field_f64(bbca, "net_foreign_flow"), -447_748.0));

    // Market-wide broker turnover concentration from S4, computed from the fixture.
    let market_value = field_f64(bbca, "market_total_value");
    assert_eq!(field_i64(bbca, "market_broker_count"), 88);
    assert_eq!(field_text(bbca, "market_top_broker_id_firm"), "CC");
    assert_eq!(
        field_text(bbca, "market_top_broker_firm_name"),
        "MANDIRI SEKURITAS"
    );
    let expected_market_total: f64 = common::fixture_json("idx_broker_summary_eod.json")["data"]
        .as_array()
        .expect("S4 rows")
        .iter()
        .map(|row| row["Value"].as_f64().expect("S4 Value"))
        .sum();
    assert!(
        approx(market_value, expected_market_total),
        "market total {market_value} != fixture total {expected_market_total}"
    );
    assert!(
        approx(
            field_f64(bbca, "market_top_broker_total_value"),
            2_444_665_382_048.0
        ),
        "top broker turnover must come from the S4 row with the largest Value"
    );
    assert!(approx(
        field_f64(bbca, "market_top_broker_share_pct"),
        100.0 * 2_444_665_382_048.0 / expected_market_total
    ));

    // -- Hybrid 3B degrades, it does not fail ---------------------------------
    let hybrid_json = analytics::run(
        &cfg,
        AnalyzeMode::Hybrid3b,
        Some(TRADING_DATE),
        OutputFormat::Json,
    )
    .unwrap_or_else(|error| panic!("3B analytics without S1/S2 failed: {error:#}"));
    let hybrid_rows = json_rows(&hybrid_json);
    assert_eq!(
        hybrid_rows.len(),
        1,
        "the watchlist stock-date is retained, not discarded"
    );
    let incomplete = find_row(&hybrid_rows, "BBCA").expect("BBCA 3B row");
    assert_eq!(field_text(incomplete, "label"), "INCOMPLETE_DATA");
    assert_eq!(field_i64(incomplete, "snapshot_slots"), 0);

    // Sanity: the S2 arithmetic helper is exercised by the trading-day test; here
    // the fixture is only read, never written.
    assert_eq!(s2_broker_rows().len(), 6);
    assert!(fixture_path("api_co_id_broksum_response.json").is_file());
}

// ---------------------------------------------------------------------------
// 3. Holiday / non-trading day
// ---------------------------------------------------------------------------

/// A weekday holiday (`recordsTotal: 0`) must be a clean, idempotent no-op.
///
/// Scenario tracing:
/// - `data-capture` / "IDX returns empty payload on holiday or non-trading date":
///   empty payloads staged, zero retries, clean exit.
/// - `warehouse-etl` / "Non-trading day staging does not pollute fact tables":
///   `Dim_Date.IsTradingDay = false` with zero fact rows, re-run keeps the
///   verdict and deletes nothing.
/// - `market-scheduling` / "Market holiday during weekday timer run": the
///   capture path the `21:55` unit invokes exits 0 on the holiday.
/// - `anomaly-analytics` / "Pure IDX fallback analytical query": an empty date
///   yields an empty result set (header-only table / `[]`), not an error.
#[tokio::test]
async fn holiday_eod_idx_capture_and_load_stay_clean_and_empty() {
    let server = MockServer::start().await;
    let s3_empty = fixture_text("idx_stock_summary_holiday.json");
    let s4_empty = fixture_text("idx_broker_summary_holiday.json");
    // Both verified holiday envelopes are the same `recordsTotal: 0` JSON body
    // (the S3 sample keeps a trailing newline; staging is byte-for-byte anyway).
    for body in [&s3_empty, &s4_empty] {
        let parsed: Value = serde_json::from_str(body).expect("holiday envelope JSON");
        assert_eq!(parsed["recordsTotal"].as_i64(), Some(0));
        assert_eq!(parsed["data"].as_array().map(Vec::len), Some(0));
    }

    mount_idx(&server, idx::IdxKind::StockSummary, HOLIDAY_DATE, &s3_empty).await;
    mount_idx(
        &server,
        idx::IdxKind::BrokerSummary,
        HOLIDAY_DATE,
        &s4_empty,
    )
    .await;

    let tmp = TempDir::new().expect("tempdir");
    let cfg = e2e_config(tmp.path(), &server.uri(), &server.uri());
    assert_loopback_targets(&cfg);
    // The holding mode is irrelevant for EOD_IDX: holiday handling is mode-agnostic.
    persist_mode(&cfg, Mode::Hybrid3b);

    let outcome = capture::run_capture(&cfg, Slot::EodIdx, Some(HOLIDAY_DATE))
        .await
        .expect("a non-trading day is a clean exit (status 0), not an error");
    assert!(outcome.non_trading, "recordsTotal: 0 must flag non_trading");
    assert!(outcome.skipped.is_none());
    assert_eq!(outcome.records_total_s3, Some(0));
    assert_eq!(outcome.records_total_s4, Some(0));
    assert_eq!(
        outcome.files,
        vec![
            staging::stock_summary_path(&cfg.staging_dir, HOLIDAY_DATE),
            staging::broker_summary_path(&cfg.staging_dir, HOLIDAY_DATE),
        ],
        "the empty payloads are still staged at the frozen paths"
    );
    for (file, expected) in outcome.files.iter().zip([&s3_empty, &s4_empty]) {
        assert_eq!(
            staging::read_staged(file).unwrap(),
            expected.as_bytes(),
            "{} must hold its raw empty payload",
            file.display()
        );
    }
    let requests = received(&server).await;
    assert_all_requests_loopback(&requests);
    assert_eq!(
        requests.len(),
        2,
        "a non-trading day is never retried (exactly S3 + S4)"
    );

    // Manifest records recordsTotal: 0 for both market-wide payloads.
    let manifest = assert_manifest_contract(&cfg, HOLIDAY_DATE, 2);
    let typed = staging::read_manifest(&cfg.staging_dir, HOLIDAY_DATE).expect("typed manifest");
    assert_eq!(typed.len(), 2);
    assert_eq!(typed[0].records_total, Some(0));
    assert_eq!(typed[1].records_total, Some(0));
    for line in &manifest {
        assert_eq!(line["records_total"].as_i64(), Some(0));
        assert_eq!(line["source"].as_str(), Some(staging::IDX_SOURCE_DIR));
    }

    // -- double load: non-trading verdict, zero facts, nothing deleted --------
    let first = warehouse::load(&cfg, Some(HOLIDAY_DATE), None, None)
        .unwrap_or_else(|error| panic!("holiday load failed: {error:#}"));
    assert!(
        first.non_trading,
        "LoadReport must broadcast the non-trading verdict"
    );
    assert_full_day_counts_of_empty_warehouse(&first);

    let second = warehouse::load(&cfg, Some(HOLIDAY_DATE), None, None)
        .unwrap_or_else(|error| panic!("second holiday load failed: {error:#}"));
    assert!(second.non_trading, "the verdict survives a second load");
    assert_eq!(
        first.table_counts, second.table_counts,
        "a second holiday load must not delete or add rows"
    );
    assert_full_day_counts_of_empty_warehouse(&second);

    let conn = connect(&cfg);
    assert!(
        !query_bool(
            &conn,
            &format!("SELECT IsTradingDay FROM Dim_Date WHERE DateKey = {HOLIDAY_DATE}")
        ),
        "Dim_Date.IsTradingDay must be false for the holiday"
    );
    for table in [
        "Fact_OrderbookSnapshot",
        "Fact_StockBrokerSummary",
        "Fact_StockDailySummary",
        "Fact_MarketBrokerSummary",
    ] {
        assert_eq!(
            query_i64(&conn, &format!("SELECT COUNT(*) FROM {table}")),
            0,
            "{table} must stay empty on a non-trading day"
        );
    }

    // -- analyze: empty result set, not an error ------------------------------
    let table_3a = analytics::run(
        &cfg,
        AnalyzeMode::Fallback3a,
        Some(HOLIDAY_DATE),
        OutputFormat::Table,
    )
    .expect("analyze --mode 3a on a holiday is an empty result, not an error");
    assert_eq!(
        table_3a.lines().count(),
        2,
        "header-only 3A table on a holiday: {table_3a:?}"
    );
    assert!(table_3a.lines().next().unwrap().contains("DateKey"));

    let json_3a = analytics::run(
        &cfg,
        AnalyzeMode::Fallback3a,
        Some(HOLIDAY_DATE),
        OutputFormat::Json,
    )
    .expect("analyze --mode 3a --format json on a holiday");
    assert_eq!(json_3a.trim(), "[]");

    // Hybrid 3B also excludes the date (`IsTradingDay = false`).
    let json_3b = analytics::run(
        &cfg,
        AnalyzeMode::Hybrid3b,
        Some(HOLIDAY_DATE),
        OutputFormat::Json,
    )
    .expect("3B on a holiday is an empty result");
    assert_eq!(json_3b.trim(), "[]");
}

/// `Dim_TimeSlot`/`Dim_Source` seeds are always present; every other table is empty.
fn assert_full_day_counts_of_empty_warehouse(report: &LoadReport) {
    let expected: [(&str, u64); 9] = [
        ("Dim_Date", 1),
        ("Dim_TimeSlot", 4),
        ("Dim_Stock", 0),
        ("Dim_Broker", 0),
        ("Dim_Source", 4),
        ("Fact_OrderbookSnapshot", 0),
        ("Fact_StockBrokerSummary", 0),
        ("Fact_StockDailySummary", 0),
        ("Fact_MarketBrokerSummary", 0),
    ];
    for (table, count) in expected {
        assert_eq!(
            report.table_counts.get(table).copied(),
            Some(count),
            "unexpected holiday row count for {table}"
        );
    }
}

// ---------------------------------------------------------------------------
// 4. Guardrail: the forbidden IDX endpoint is never called
// ---------------------------------------------------------------------------

/// Recursively collect `*.rs` files under `dir`.
fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()));
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// `data-capture` / "Multi-source slot-based capture": the system SHALL NOT call
/// IDX `GetTradingInfoDaily`. Only the two verified `TradingSummary` endpoints
/// (`S3` + `S4`) may appear as request paths.
///
/// The token may legitimately appear in a *doc comment* that states it is never
/// called (`src/http/idx.rs`); executable code and SQL must not reference it.
#[test]
fn src_never_calls_the_forbidden_idx_endpoint() {
    const FORBIDDEN: &str = "GetTradingInfoDaily";
    let src = common::workspace_path("src");
    let mut files = Vec::new();
    rust_sources(&src, &mut files);
    assert!(
        files.len() >= 8,
        "expected the whole src/ tree to be scanned, found {} files",
        files.len()
    );

    let mut denials: Vec<String> = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", file.display()));
        for (index, line) in text.lines().enumerate() {
            if !line.contains(FORBIDDEN) {
                continue;
            }
            if line.trim_start().starts_with("//") {
                assert!(
                    line.to_ascii_lowercase().contains("never"),
                    "a comment mentioning {FORBIDDEN} must be an explicit denial, found \
                     {}:{}: {line}",
                    file.display(),
                    index + 1
                );
                denials.push(format!("{}:{}", file.display(), index + 1));
                continue;
            }
            panic!(
                "executable code references the forbidden IDX endpoint {FORBIDDEN} at {}:{}: {line}",
                file.display(),
                index + 1
            );
        }
    }
    assert_eq!(
        denials.len(),
        1,
        "expected exactly the documented denial comment, found {denials:?}"
    );

    // SQL, deploy and tracked config must never mention it at all.
    for relative in ["sql", "deploy", "config"] {
        let root = common::workspace_path(relative);
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir)
                .unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()))
            {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
                assert!(
                    !text.contains(FORBIDDEN),
                    "{} references the forbidden IDX endpoint {FORBIDDEN}",
                    path.display()
                );
            }
        }
    }

    // The live S3/S4 the system does call are the verified TradingSummary paths.
    assert_eq!(idx::S3_PATH, "/primary/TradingSummary/GetStockSummary");
    assert_eq!(idx::S4_PATH, "/primary/TradingSummary/GetBrokerSummary");
}

// ---------------------------------------------------------------------------
// 5. Market scheduling: the `systemd` unit contract
// ---------------------------------------------------------------------------

/// `market-scheduling` / "Weekday WIB market schedule slots" and the unit half of
/// "Zero-daemon, environment-isolated, holiday-safe timer behavior".
///
/// `cargo test` cannot start `systemd`, so this asserts the unit contract that
/// encodes the schedule: five Mon-Fri `Asia/Jakarta` timers at exactly the spec
/// times, each paired with the zero-daemon oneshot `capture --and-load` service,
/// non-persistent (no missed-slot replay) and fed by an environment file. The
/// runtime code path those units invoke (`capture` -> `load`, including the
/// holiday and `fallback_3a` clean-exit cases) is exercised end-to-end by tests
/// 1-3 above; `systemd-analyze verify` on all six units is part of the audit.
#[test]
fn systemd_units_schedule_every_weekday_wib_slot() {
    let dir = common::workspace_path("deploy/systemd");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "broksum-capture@.service",
            "broksum-eod-broksum.timer",
            "broksum-eod-idx.timer",
            "broksum-mid-day.timer",
            "broksum-pre-close.timer",
            "broksum-pre-open.timer",
        ],
        "the deploy/systemd directory must hold exactly one template service + five timers"
    );

    // Slot -> WIB time from the spec (`08:55`, `12:00`, `15:55`, `16:30`, `21:55`).
    let schedule: [(&str, &str); 5] = [
        ("pre-open", "08:55"),
        ("mid-day", "12:00"),
        ("pre-close", "15:55"),
        ("eod-broksum", "16:30"),
        ("eod-idx", "21:55"),
    ];
    for (slot, wib_time) in schedule {
        // The timer instance name is forwarded verbatim to `capture --slot %i`,
        // so it must be one of the clap `SlotArg` values.
        let parsed: Slot = slot
            .parse()
            .unwrap_or_else(|error| panic!("timer instance `{slot}` is not a CLI slot: {error}"));
        assert_eq!(parsed.as_str(), slot);

        let path = dir.join(format!("broksum-{slot}.timer"));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        for needle in [
            format!("OnCalendar=Mon-Fri *-*-* {wib_time}:00 Asia/Jakarta"),
            format!("Unit=broksum-capture@{slot}.service"),
            "Persistent=false".to_string(),
            "WantedBy=timers.target".to_string(),
        ] {
            assert!(
                text.contains(&needle),
                "{} must contain `{needle}`",
                path.display()
            );
        }
        // A timer unit never runs a command itself.
        assert!(
            !text.contains("ExecStart"),
            "{} must not define ExecStart",
            path.display()
        );
    }

    let service_path = dir.join("broksum-capture@.service");
    let service = std::fs::read_to_string(&service_path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", service_path.display()));
    for needle in [
        "Type=oneshot",
        "Restart=no",
        "EnvironmentFile=",
        "capture --slot %i",
        "--env prod",
        "--and-load",
    ] {
        assert!(
            service.contains(needle),
            "{} must contain `{needle}`",
            service_path.display()
        );
    }
    // Zero daemon and no retry loop: exactly one ExecStart, never a restart policy.
    assert_eq!(
        service.matches("ExecStart=").count(),
        1,
        "the oneshot service must define a single ExecStart"
    );
    let active_restart: Vec<&str> = service
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with(';'))
        .filter(|line| line.starts_with("Restart="))
        .collect();
    assert_eq!(
        active_restart,
        vec!["Restart=no"],
        "a holiday / 403 / fallback_3a skip must never become a retry loop"
    );
}
