//! Offline integration tests for the `warehouse-etl` capability
//! (`openspec/changes/idx-dw-pipeline/specs/warehouse-etl/spec.md`).
//!
//! Every test builds a throw-away staging tree from `tests/fixtures/` and a
//! throw-away DuckDB file inside a `tempfile` directory; nothing is written to
//! the repository's real `staging/` or `warehouse/` directories and no network
//! call is made.

mod common;

use std::path::PathBuf;

use broksum_rs::config::{AppConfig, Env, Mode};
use broksum_rs::warehouse::{self, LoadReport};
use duckdb::Connection;

/// Canonical staged date used by the verified IDX fixtures
/// (`samples/idx-stocksummary-json` is the 2026-11-17 trading day).
const TRADING_DATE: &str = "20261117";
/// Saturday 2026-11-21: the verified `recordsTotal: 0` non-trading envelope.
const HOLIDAY_DATE: &str = "20261121";

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// One isolated staging root + warehouse file per test.
struct FixtureStage {
    _tmp: tempfile::TempDir,
    staging: PathBuf,
    db: PathBuf,
}

impl FixtureStage {
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let staging = tmp.path().join("staging");
        let db = tmp.path().join("warehouse").join("idx_dw.duckdb");
        std::fs::create_dir_all(&staging).expect("create staging tree");
        FixtureStage {
            _tmp: tmp,
            staging,
            db,
        }
    }

    fn date_dir(&self, date: &str) -> PathBuf {
        self.staging.join(date)
    }

    /// Copy an IDX (`idx_public/`) fixture under `staging/<date>/idx_public/<name>`.
    fn stage_idx(&self, date: &str, fixture: &str, name: &str) -> PathBuf {
        let dir = self.date_dir(date).join("idx_public");
        std::fs::create_dir_all(&dir).expect("create idx_public");
        let dest = dir.join(name);
        std::fs::copy(common::fixture_path(fixture), &dest).expect("copy idx fixture");
        dest
    }

    /// Copy an `api.co.id` (`api_co_id/`) fixture under
    /// `staging/<date>/api_co_id/<name>`.
    fn stage_api(&self, date: &str, fixture: &str, name: &str) -> PathBuf {
        let dir = self.date_dir(date).join("api_co_id");
        std::fs::create_dir_all(&dir).expect("create api_co_id");
        let dest = dir.join(name);
        std::fs::copy(common::fixture_path(fixture), &dest).expect("copy api.co.id fixture");
        dest
    }

    /// Write arbitrary JSON under `staging/<date>/<subdir>/<name>`.
    fn stage_json(
        &self,
        date: &str,
        subdir: &str,
        name: &str,
        value: &serde_json::Value,
    ) -> PathBuf {
        let dir = self.date_dir(date).join(subdir);
        std::fs::create_dir_all(&dir).expect("create staging subdir");
        let dest = dir.join(name);
        std::fs::write(
            &dest,
            serde_json::to_vec_pretty(value).expect("serialize json"),
        )
        .expect("write staged json");
        dest
    }

    fn cfg(&self, watchlist: &[&str]) -> AppConfig {
        AppConfig {
            env: Env::Dev,
            watchlist: watchlist.iter().map(|s| s.to_string()).collect(),
            monthly_quota_limit: 450,
            mode: Mode::Unverified,
            staging_dir: self.staging.clone(),
            warehouse_dir: self.db.parent().expect("db parent").to_path_buf(),
            db_path: self.db.clone(),
            api_co_id_base_url: "https://use.api.co.id".to_string(),
            idx_base_url: "https://www.idx.co.id".to_string(),
            request_delay_ms: 2500,
            idx_cache_secs: 300,
            web: broksum_rs::config::WebConfig::default(),
        }
    }

    fn load(&self, cfg: &AppConfig, date: &str) -> LoadReport {
        warehouse::load(cfg, Some(date), Some(&self.staging), Some(&self.db))
            .unwrap_or_else(|error| panic!("load({date}) failed: {error:?}"))
    }

    /// Fresh connection to the warehouse with the schema guaranteed to exist.
    fn conn(&self) -> Connection {
        let conn = warehouse::connect(&self.db).expect("open warehouse");
        warehouse::init_schema(&conn).expect("init schema");
        conn
    }
}

fn query_i64(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, (), |row| row.get::<_, i64>(0))
        .unwrap_or_else(|error| panic!("query `{sql}` failed: {error}"))
}

fn query_f64(conn: &Connection, sql: &str) -> f64 {
    conn.query_row(sql, (), |row| row.get::<_, f64>(0))
        .unwrap_or_else(|error| panic!("query `{sql}` failed: {error}"))
}

fn query_opt_f64(conn: &Connection, sql: &str) -> Option<f64> {
    conn.query_row(sql, (), |row| row.get::<_, Option<f64>>(0))
        .unwrap_or_else(|error| panic!("query `{sql}` failed: {error}"))
}

fn query_text(conn: &Connection, sql: &str) -> String {
    conn.query_row(sql, (), |row| row.get::<_, String>(0))
        .unwrap_or_else(|error| panic!("query `{sql}` failed: {error}"))
}

fn query_bool(conn: &Connection, sql: &str) -> bool {
    conn.query_row(sql, (), |row| row.get::<_, bool>(0))
        .unwrap_or_else(|error| panic!("query `{sql}` failed: {error}"))
}

fn count(conn: &Connection, table: &str) -> u64 {
    let value = query_i64(conn, &format!("SELECT COUNT(*) FROM {table}"));
    u64::try_from(value).expect("non-negative count")
}

/// Stage the two verified IDX payloads for `date`.
fn stage_idx_pair(stage: &FixtureStage, date: &str) {
    stage.stage_idx(date, "idx_stock_summary_eod.json", "stock_summary_eod.json");
    stage.stage_idx(
        date,
        "idx_broker_summary_eod.json",
        "broker_summary_eod.json",
    );
}

/// Stage the two `api.co.id` fixtures for `date` (one `PRE_OPEN` S1 file for
/// BBCA and one S2 file for BBCA).
fn stage_api_pair(stage: &FixtureStage, date: &str) {
    stage.stage_api(
        date,
        "api_co_id_orderbook_response.json",
        "orderbook_pre_open_BBCA.json",
    );
    stage.stage_api(
        date,
        "api_co_id_broksum_response.json",
        "broker_summary_eod_BBCA.json",
    );
}

/// Every fixture staged for a `hybrid_3b` day (S3 + S4 + S1 + S2).
fn stage_full_day(stage: &FixtureStage, date: &str) {
    stage_idx_pair(stage, date);
    stage_api_pair(stage, date);
}

/// Verified live `api.co.id` payloads captured by the decisive 2-hit preflight
/// on 2026-11-22 07:43 WIB (`status/2026-11-22/preflight-live-real/NOTES.md`).
const LIVE_ORDERBOOK: &str = "api_co_id_orderbook_live.json";
const LIVE_BROKSUM: &str = "api_co_id_broksum_live.json";
/// `data.meta.as_of` of the live S1 capture, rendered in Asia/Jakarta.
const LIVE_CAPTURED_WIB: &str = "2026-11-22 07:43:04";

/// Stage the two verified live `api.co.id` payloads exactly as `capture` lays
/// them out: `orderbook_pre_open_BBCA.json` (S1) and
/// `broker_summary_eod_BBCA.json` (S2).
fn stage_live_api_pair(stage: &FixtureStage, date: &str) {
    stage.stage_api(date, LIVE_ORDERBOOK, "orderbook_pre_open_BBCA.json");
    stage.stage_api(date, LIVE_BROKSUM, "broker_summary_eod_BBCA.json");
}

fn approx(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

fn read_fixture_json(name: &str) -> serde_json::Value {
    common::fixture_json(name)
}

// ---------------------------------------------------------------------------
// Schema initialisation
// ---------------------------------------------------------------------------

#[test]
fn schema_init_creates_five_dimensions_four_facts_and_seeds() {
    let stage = FixtureStage::new();
    let conn = warehouse::connect(&stage.db).expect("connect creates parent dirs");
    assert!(stage.db.is_file(), "warehouse file was created");

    warehouse::init_schema(&conn).expect("first init");
    warehouse::init_schema(&conn).expect("second init must be idempotent");

    let mut tables: Vec<String> = Vec::new();
    let mut stmt = conn
        .prepare(
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema = 'main' ORDER BY table_name",
        )
        .expect("prepare table list");
    let mut rows = stmt.query(()).expect("query table list");
    while let Some(row) = rows.next().expect("row") {
        tables.push(row.get::<_, String>(0).expect("table name"));
    }
    for expected in [
        "Dim_Date",
        "Dim_TimeSlot",
        "Dim_Stock",
        "Dim_Broker",
        "Dim_Source",
        "Fact_OrderbookSnapshot",
        "Fact_StockBrokerSummary",
        "Fact_StockDailySummary",
        "Fact_MarketBrokerSummary",
    ] {
        assert!(
            tables.iter().any(|name| name == expected),
            "missing warehouse table {expected} (found {tables:?})"
        );
    }
    assert_eq!(tables.len(), 9, "unexpected extra tables: {tables:?}");

    // Dim_TimeSlot is seeded exactly once, with the spec's slot keys/times.
    assert_eq!(count(&conn, "Dim_TimeSlot"), 4);
    assert_eq!(
        query_text(
            &conn,
            "SELECT SlotName FROM Dim_TimeSlot WHERE TimeSlotKey = 1"
        ),
        "PRE_OPEN"
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT ScheduledTimeWIB FROM Dim_TimeSlot WHERE TimeSlotKey = 1"
        ),
        "08:55"
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT SlotName FROM Dim_TimeSlot WHERE TimeSlotKey = 2"
        ),
        "MID_DAY"
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT ScheduledTimeWIB FROM Dim_TimeSlot WHERE TimeSlotKey = 3"
        ),
        "15:55"
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT SlotName FROM Dim_TimeSlot WHERE TimeSlotKey = 4"
        ),
        "EOD"
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT ScheduledTimeWIB FROM Dim_TimeSlot WHERE TimeSlotKey = 4"
        ),
        "16:30/21:55"
    );

    // Dim_Source is seeded exactly once with the four source/endpoint pairs.
    assert_eq!(count(&conn, "Dim_Source"), 4);
    let mut sources: Vec<(i32, String, String)> = Vec::new();
    let mut stmt = conn
        .prepare("SELECT SourceKey, SourceName, EndpointName FROM Dim_Source ORDER BY SourceKey")
        .expect("prepare source list");
    let mut rows = stmt.query(()).expect("query source list");
    while let Some(row) = rows.next().expect("source row") {
        sources.push((
            row.get(0).expect("key"),
            row.get(1).expect("name"),
            row.get(2).expect("endpoint"),
        ));
    }
    assert_eq!(
        sources,
        vec![
            (1, "api.co.id".to_string(), "orderbook".to_string()),
            (2, "api.co.id".to_string(), "broker-summary".to_string()),
            (3, "IDX_Public".to_string(), "GetStockSummary".to_string()),
            (4, "IDX_Public".to_string(), "GetBrokerSummary".to_string()),
        ]
    );
}

// ---------------------------------------------------------------------------
// S3 (IDX GetStockSummary) loading
// ---------------------------------------------------------------------------

#[test]
fn s3_load_inserts_945_daily_summary_rows_and_stock_dimension() {
    let stage = FixtureStage::new();
    stage.stage_idx(
        TRADING_DATE,
        "idx_stock_summary_eod.json",
        "stock_summary_eod.json",
    );
    let cfg = stage.cfg(&["BBCA", "BBRI", "TLKM"]);
    let report = stage.load(&cfg, TRADING_DATE);

    assert_eq!(report.date_key, TRADING_DATE);
    assert_eq!(report.db_path, stage.db);
    assert!(!report.non_trading);
    assert_eq!(report.table_counts["Fact_StockDailySummary"], 945);
    assert_eq!(report.table_counts["Dim_Stock"], 945);
    assert_eq!(report.table_counts["Fact_MarketBrokerSummary"], 0);

    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_StockDailySummary"), 945);
    assert_eq!(count(&conn, "Dim_Stock"), 945);

    // Dim_Date carries the staged trading date's calendar attributes.
    assert_eq!(
        query_text(&conn, "SELECT CAST(FullDate AS VARCHAR) FROM Dim_Date"),
        "2026-11-17"
    );
    assert_eq!(
        query_text(&conn, "SELECT DayOfWeek FROM Dim_Date"),
        "Tuesday"
    );
    assert!(query_bool(&conn, "SELECT IsTradingDay FROM Dim_Date"));
    assert_eq!(query_i64(&conn, "SELECT Month FROM Dim_Date"), 11);
    assert_eq!(query_i64(&conn, "SELECT Quarter FROM Dim_Date"), 4);
    assert_eq!(query_i64(&conn, "SELECT Year FROM Dim_Date"), 2026);

    // BBCA maps TradebleShares -> TradableShares and keeps ListedShares.
    let b = "JOIN Dim_Stock s ON s.StockKey = f.StockKey WHERE s.StockCode = 'BBCA'";
    assert!(approx(
        query_f64(
            &conn,
            &format!("SELECT ListedShares FROM Dim_Stock WHERE StockCode = 'BBCA'")
        ),
        122_042_299_500.0
    ));
    assert!(approx(
        query_f64(
            &conn,
            &format!("SELECT TradableShares FROM Dim_Stock WHERE StockCode = 'BBCA'")
        ),
        122_042_299_500.0
    ));
    assert!(query_bool(
        &conn,
        "SELECT IsWatchlist FROM Dim_Stock WHERE StockCode = 'BBCA'"
    ));
    assert!(!query_bool(
        &conn,
        "SELECT IsWatchlist FROM Dim_Stock WHERE StockCode = 'AADI'"
    ));
    assert_eq!(
        query_text(
            &conn,
            "SELECT StockName FROM Dim_Stock WHERE StockCode = 'BBCA'"
        ),
        "Bank Central Asia Tbk."
    );

    // Fact measures keep full precision (DailySummary grain = date+stock+source).
    assert_eq!(count(&conn, "Fact_StockDailySummary"), 945);
    assert!(approx(
        query_f64(
            &conn,
            &format!("SELECT f.ClosePrice FROM Fact_StockDailySummary f {b}")
        ),
        5500.0
    ));
    assert!(approx(
        query_f64(
            &conn,
            &format!("SELECT f.PreviousPrice FROM Fact_StockDailySummary f {b}")
        ),
        5600.0
    ));
    assert_eq!(
        query_text(
            &conn,
            &format!("SELECT f.RawVolumeUnit FROM Fact_StockDailySummary f {b}")
        ),
        "shares"
    );
    assert_eq!(
        query_i64(
            &conn,
            &format!("SELECT f.SourceKey FROM Fact_StockDailySummary f {b}")
        ),
        3
    );

    // The S3 script is the only ETL script applied for an S3-only day.
    assert!(report
        .applied_scripts
        .contains(&"sql/00_schema.sql".to_string()));
    assert!(report
        .applied_scripts
        .contains(&"sql/10_etl_idx_stock.sql".to_string()));
    assert!(!report
        .applied_scripts
        .contains(&"sql/11_etl_idx_broker.sql".to_string()));
}

#[test]
fn share_to_lot_conversion_preserves_fractional_odd_lots() {
    let stage = FixtureStage::new();
    stage.stage_idx(
        TRADING_DATE,
        "idx_stock_summary_eod.json",
        "stock_summary_eod.json",
    );
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);

    let conn = stage.conn();
    // AADI is the first fixture row: BidVolume 108300.0 shares -> 1083.0 lots,
    // NonRegularVolume 828767.0 shares -> 8287.67 lots (odd lot preserved).
    let sql = "SELECT f.BestBidVolumeLot, f.NonRegularVolumeLot, f.ForeignBuyLot \
               FROM Fact_StockDailySummary f \
               JOIN Dim_Stock s ON s.StockKey = f.StockKey \
               WHERE s.StockCode = 'AADI'";
    let (bid_lot, non_regular_lot, foreign_buy_lot): (f64, f64, f64) = conn
        .query_row(sql, (), |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .expect("AADI daily summary");
    assert!(approx(bid_lot, 1083.0), "BidVolume 108300.0 -> {bid_lot}");
    assert!(
        approx(non_regular_lot, 8287.67),
        "NonRegularVolume 828767.0 -> {non_regular_lot}"
    );
    assert!(
        approx(foreign_buy_lot, 2094700.0 / 100.0),
        "ForeignBuy -> {foreign_buy_lot}"
    );
}

// ---------------------------------------------------------------------------
// S4 (IDX GetBrokerSummary) loading
// ---------------------------------------------------------------------------

#[test]
fn s4_load_populates_broker_dimension_and_market_summary() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);
    let report = stage.load(&cfg, TRADING_DATE);

    assert_eq!(report.table_counts["Fact_MarketBrokerSummary"], 88);
    assert_eq!(report.table_counts["Dim_Broker"], 88);

    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_MarketBrokerSummary"), 88);
    assert_eq!(count(&conn, "Dim_Broker"), 88);

    // Automatic Dim_Broker upsert from S4 (no static broker seed table).
    assert_eq!(
        query_text(&conn, "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'AD'"),
        "Sukadana Prima Sekuritas"
    );
    // S4 row 1: Volume 74317800 shares -> 743178 lots, Frequency 138.
    let sql = "SELECT f.TotalVolumeLot, f.TotalFrequency, f.SourceKey \
               FROM Fact_MarketBrokerSummary f \
               JOIN Dim_Broker b ON b.BrokerKey = f.BrokerKey \
               WHERE b.IDFirm = 'AD'";
    let (volume_lot, frequency, source_key): (f64, i64, i32) = conn
        .query_row(sql, (), |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .expect("AD market summary");
    assert!(approx(volume_lot, 743_178.0), "Volume -> {volume_lot}");
    assert_eq!(frequency, 138);
    assert_eq!(source_key, 4);
    assert_eq!(
        query_text(
            &conn,
            "SELECT f.RawVolumeUnit FROM Fact_MarketBrokerSummary f \
             JOIN Dim_Broker b ON b.BrokerKey = f.BrokerKey WHERE b.IDFirm = 'AD'"
        ),
        "shares"
    );
}

#[test]
fn broker_upsert_updates_changed_firm_name_on_reload() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);

    // Rewrite the staged S4 payload with a renamed + re-measured broker.
    let mut payload = read_fixture_json("idx_broker_summary_eod.json");
    let rows = payload["data"].as_array_mut().expect("S4 data array");
    let ad = rows
        .iter_mut()
        .find(|row| row["IDFirm"] == "AD")
        .expect("AD row in S4 fixture");
    ad["FirmName"] = serde_json::Value::String("Sukadana Prima Sekuritas Tbk.".to_string());
    ad["Frequency"] = serde_json::Value::from(999.0);
    stage.stage_json(
        TRADING_DATE,
        "idx_public",
        "broker_summary_eod.json",
        &payload,
    );

    let report = stage.load(&cfg, TRADING_DATE);
    assert_eq!(report.table_counts["Fact_MarketBrokerSummary"], 88);

    let conn = stage.conn();
    assert_eq!(
        query_text(&conn, "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'AD'"),
        "Sukadana Prima Sekuritas Tbk.",
        "Dim_Broker must follow a changed FirmName without adding a new broker"
    );
    assert_eq!(count(&conn, "Dim_Broker"), 88);
    assert_eq!(count(&conn, "Fact_MarketBrokerSummary"), 88);
    assert_eq!(
        query_i64(
            &conn,
            "SELECT f.TotalFrequency FROM Fact_MarketBrokerSummary f \
             JOIN Dim_Broker b ON b.BrokerKey = f.BrokerKey WHERE b.IDFirm = 'AD'"
        ),
        999
    );
}

// ---------------------------------------------------------------------------
// Idempotency
// ---------------------------------------------------------------------------

#[test]
fn double_load_is_idempotent_across_all_nine_tables() {
    let stage = FixtureStage::new();
    stage_full_day(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA", "BBRI"]);

    let first = stage.load(&cfg, TRADING_DATE);

    // Fingerprint the measures after the first load...
    let fingerprint = |stage: &FixtureStage| -> (f64, f64, f64, f64) {
        let conn = stage.conn();
        (
            query_f64(
                &conn,
                "SELECT COALESCE(SUM(ClosePrice), 0) FROM Fact_StockDailySummary",
            ),
            query_f64(
                &conn,
                "SELECT COALESCE(SUM(BidVolumeLot), 0) FROM Fact_OrderbookSnapshot",
            ),
            query_f64(
                &conn,
                "SELECT COALESCE(SUM(NetVolumeLot), 0) FROM Fact_StockBrokerSummary",
            ),
            query_f64(
                &conn,
                "SELECT COALESCE(SUM(TotalValue), 0) FROM Fact_MarketBrokerSummary",
            ),
        )
    };
    let before = fingerprint(&stage);

    let second = stage.load(&cfg, TRADING_DATE);

    // ...and after running the exact same load again.
    assert_eq!(
        first.table_counts, second.table_counts,
        "second identical load changed row counts: {:?} vs {:?}",
        first.table_counts, second.table_counts
    );
    assert_eq!(first.skipped_reasons, second.skipped_reasons);
    assert_eq!(first.applied_scripts, second.applied_scripts);
    assert_eq!(first.date_key, second.date_key);
    assert_eq!(first.non_trading, second.non_trading);

    let after = fingerprint(&stage);
    assert!(
        approx(before.0, after.0),
        "SUM(ClosePrice) changed: {} -> {}",
        before.0,
        after.0
    );
    assert!(
        approx(before.1, after.1),
        "SUM(BidVolumeLot) changed: {} -> {}",
        before.1,
        after.1
    );
    assert!(
        approx(before.2, after.2),
        "SUM(NetVolumeLot) changed: {} -> {}",
        before.2,
        after.2
    );
    assert!(
        approx(before.3, after.3),
        "SUM(TotalValue) changed: {} -> {}",
        before.3,
        after.3
    );

    let conn = stage.conn();

    // Zero duplicate composite keys in every fact grain.
    for (table, grain) in [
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
    ] {
        let duplicates = query_i64(
            &conn,
            &format!(
                "SELECT COUNT(*) FROM \
                 (SELECT {grain} FROM {table} GROUP BY {grain} HAVING COUNT(*) > 1)"
            ),
        );
        assert_eq!(duplicates, 0, "{table} has duplicate grain rows");
    }

    // Exact expected row counts for the staged fixture set.
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_StockDailySummary"),
        945
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_MarketBrokerSummary"),
        88
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_OrderbookSnapshot"),
        5
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_StockBrokerSummary"),
        6
    );
    assert_eq!(count(&conn, "Dim_Stock"), 945);
    assert_eq!(count(&conn, "Dim_Date"), 1);
    assert_eq!(count(&conn, "Dim_Broker"), 88);
    assert_eq!(count(&conn, "Dim_TimeSlot"), 4);
    assert_eq!(count(&conn, "Dim_Source"), 4);
}

// ---------------------------------------------------------------------------
// S1 / S2 loading
// ---------------------------------------------------------------------------

#[test]
fn s1_load_converts_utc_as_of_to_wib() {
    let stage = FixtureStage::new();
    stage_full_day(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);

    let conn = stage.conn();
    // api.co.id fixture: as_of 2026-11-20T07:42:11Z -> 14:42:11 WIB.
    let captured: String = query_text(
        &conn,
        "SELECT CAST(f.CapturedAtWIB AS VARCHAR) FROM Fact_OrderbookSnapshot f \
         JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
         WHERE t.SlotName = 'PRE_OPEN' AND f.PriceLevel = 1",
    );
    assert_eq!(captured, "2026-11-20 14:42:11");

    // Level 1 maps bids[0]/offers[0] and shares -> lots.
    let sql = "SELECT f.BidPrice, f.BidVolumeLot, f.OfferPrice, f.OfferVolumeLot, f.RawVolumeUnit \
               FROM Fact_OrderbookSnapshot f WHERE f.PriceLevel = 1";
    let (bid_price, bid_lot, offer_price, offer_lot, unit): (f64, f64, f64, f64, String) = conn
        .query_row(sql, (), |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .expect("PRE_OPEN level 1");
    assert!(approx(bid_price, 5500.0));
    assert!(approx(bid_lot, 43_366.0), "4336600 shares -> {bid_lot}");
    assert!(approx(offer_price, 5525.0));
    assert!(approx(offer_lot, 1_650.0));
    assert_eq!(unit, "shares");
    assert_eq!(
        query_i64(
            &conn,
            "SELECT f.SourceKey FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey WHERE t.SlotName = 'PRE_OPEN'"
        ),
        1
    );
}

#[test]
fn s1_levels_pad_with_nulls_when_bid_and_offer_depth_differ() {
    let stage = FixtureStage::new();
    // PRE_OPEN: 5 bids, 3 offers -> 5 rows, offer columns NULL on levels 4-5.
    let mut short_offers = read_fixture_json("api_co_id_orderbook_response.json");
    short_offers["data"]["offers"]
        .as_array_mut()
        .expect("offers")
        .truncate(3);
    stage.stage_json(
        TRADING_DATE,
        "api_co_id",
        "orderbook_pre_open_BBCA.json",
        &short_offers,
    );
    // MID_DAY: 2 bids, 4 offers -> 4 rows, bid columns NULL on levels 3-4.
    let mut short_bids = read_fixture_json("api_co_id_orderbook_response.json");
    short_bids["data"]["bids"]
        .as_array_mut()
        .expect("bids")
        .truncate(2);
    short_bids["data"]["offers"]
        .as_array_mut()
        .expect("offers")
        .truncate(4);
    stage.stage_json(
        TRADING_DATE,
        "api_co_id",
        "orderbook_mid_day_BBCA.json",
        &short_bids,
    );

    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);
    let conn = stage.conn();

    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey WHERE t.SlotName = 'PRE_OPEN'"
        ),
        5,
        "the deeper side defines the row count"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey WHERE t.SlotName = 'MID_DAY'"
        ),
        4
    );
    assert!(approx(
        query_f64(
            &conn,
            "SELECT f.BidVolumeLot FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'PRE_OPEN' AND f.PriceLevel = 5"
        ),
        7541.0
    ));
    assert_eq!(
        query_opt_f64(
            &conn,
            "SELECT f.OfferPrice FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'PRE_OPEN' AND f.PriceLevel = 4"
        ),
        None,
        "offer side padded with NULL when it has fewer levels"
    );
    assert_eq!(
        query_opt_f64(
            &conn,
            "SELECT f.BidPrice FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'MID_DAY' AND f.PriceLevel = 3"
        ),
        None,
        "bid side padded with NULL when it has fewer levels"
    );
}

#[test]
fn s2_load_populates_stock_broker_summary() {
    let stage = FixtureStage::new();
    stage_full_day(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);
    let report = stage.load(&cfg, TRADING_DATE);
    assert_eq!(report.table_counts["Fact_StockBrokerSummary"], 6);

    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_StockBrokerSummary"), 6);
    assert!(count(&conn, "Dim_Broker") >= 6);
    assert_eq!(
        query_text(&conn, "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'AD'"),
        "Sukadana Prima Sekuritas"
    );

    // AD: buy 12400000, sell 4300000 shares -> 124000 / 43000 lots, net 81000.
    let sql = "SELECT f.BuyVolumeLot, f.SellVolumeLot, f.NetVolumeLot, f.BuyAvgPrice, \
                      f.SellAvgPrice, f.BuyValue, f.SourceKey \
               FROM Fact_StockBrokerSummary f \
               JOIN Dim_Broker b ON b.BrokerKey = f.BrokerKey \
               WHERE b.IDFirm = 'AD'";
    let (buy_lot, sell_lot, net_lot, buy_avg, sell_avg, buy_value, source_key): (
        f64,
        f64,
        f64,
        f64,
        f64,
        f64,
        i32,
    ) = conn
        .query_row(sql, (), |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })
        .expect("AD stock broker summary");
    assert!(approx(buy_lot, 124_000.0));
    assert!(approx(sell_lot, 43_000.0));
    assert!(approx(net_lot, 81_000.0));
    assert!(approx(buy_avg, 5500.0));
    assert!(approx(sell_avg, 5500.0));
    assert!(approx(buy_value, 68_200_000_000.0));
    assert_eq!(source_key, 2);

    // Average price is recomputed from value/volume when the payload omits it.
    let mut payload = read_fixture_json("api_co_id_broksum_response.json");
    let brokers = payload["data"]["brokers"].as_array_mut().expect("brokers");
    for broker in brokers.iter_mut() {
        broker
            .as_object_mut()
            .expect("object")
            .remove("buy_avg_price");
        broker
            .as_object_mut()
            .expect("object")
            .remove("sell_avg_price");
    }
    stage.stage_json(
        TRADING_DATE,
        "api_co_id",
        "broker_summary_eod_BBCA.json",
        &payload,
    );
    stage.load(&cfg, TRADING_DATE);
    let conn = stage.conn();
    let computed: f64 = query_f64(
        &conn,
        "SELECT f.BuyAvgPrice FROM Fact_StockBrokerSummary f \
         JOIN Dim_Broker b ON b.BrokerKey = f.BrokerKey WHERE b.IDFirm = 'AD'",
    );
    assert!(approx(computed, 5500.0), "computed avg -> {computed}");
    assert_eq!(count(&conn, "Fact_StockBrokerSummary"), 6);
}

// ---------------------------------------------------------------------------
// Non-volatile slots
// ---------------------------------------------------------------------------

#[test]
fn new_intraday_slot_preserves_previous_slots() {
    let stage = FixtureStage::new();
    stage.stage_idx(
        TRADING_DATE,
        "idx_stock_summary_eod.json",
        "stock_summary_eod.json",
    );
    stage.stage_api(
        TRADING_DATE,
        "api_co_id_orderbook_response.json",
        "orderbook_pre_open_BBCA.json",
    );
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);

    let conn = stage.conn();
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey WHERE t.SlotName = 'PRE_OPEN'"
        ),
        5
    );
    let pre_open_bid_l1 = query_f64(
        &conn,
        "SELECT f.BidPrice FROM Fact_OrderbookSnapshot f \
         JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
         WHERE t.SlotName = 'PRE_OPEN' AND f.PriceLevel = 1",
    );

    // Add the MID_DAY snapshot for the same stock/date, then reload.
    let mut mid_day = read_fixture_json("api_co_id_orderbook_response.json");
    mid_day["data"]["as_of"] = serde_json::Value::String("2026-11-20T05:00:00Z".to_string());
    mid_day["data"]["bids"][0]["price"] = serde_json::Value::from(5600.0);
    stage.stage_json(
        TRADING_DATE,
        "api_co_id",
        "orderbook_mid_day_BBCA.json",
        &mid_day,
    );
    stage.load(&cfg, TRADING_DATE);

    let conn = stage.conn();
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey WHERE t.SlotName = 'PRE_OPEN'"
        ),
        5,
        "PRE_OPEN rows must survive a later MID_DAY load"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey WHERE t.SlotName = 'MID_DAY'"
        ),
        5,
        "MID_DAY rows were added"
    );
    assert_eq!(count(&conn, "Fact_OrderbookSnapshot"), 10);
    assert_eq!(
        query_f64(
            &conn,
            "SELECT f.BidPrice FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'PRE_OPEN' AND f.PriceLevel = 1"
        ),
        pre_open_bid_l1,
        "PRE_OPEN measures are not overwritten by another slot"
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT CAST(f.CapturedAtWIB AS VARCHAR) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'MID_DAY' AND f.PriceLevel = 1"
        ),
        "2026-11-20 12:00:00"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(DISTINCT TimeSlotKey) FROM Fact_OrderbookSnapshot"
        ),
        2
    );
}

// ---------------------------------------------------------------------------
// Non-trading days
// ---------------------------------------------------------------------------

#[test]
fn non_trading_day_marks_dim_date_and_inserts_zero_facts() {
    let stage = FixtureStage::new();
    stage.stage_idx(
        HOLIDAY_DATE,
        "idx_stock_summary_holiday.json",
        "stock_summary_eod.json",
    );
    stage.stage_idx(
        HOLIDAY_DATE,
        "idx_broker_summary_holiday.json",
        "broker_summary_eod.json",
    );
    let cfg = stage.cfg(&["BBCA"]);
    let report = stage.load(&cfg, HOLIDAY_DATE);

    assert!(
        report.non_trading,
        "recordsTotal: 0 must flag a non-trading day"
    );
    assert_eq!(report.table_counts["Fact_StockDailySummary"], 0);
    assert_eq!(report.table_counts["Fact_MarketBrokerSummary"], 0);
    assert_eq!(report.table_counts["Dim_Stock"], 0);
    assert_eq!(report.table_counts["Dim_Broker"], 0);
    assert_eq!(report.table_counts["Dim_Date"], 1);

    let conn = stage.conn();
    assert!(!query_bool(&conn, "SELECT IsTradingDay FROM Dim_Date"));
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_StockDailySummary"),
        0
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_MarketBrokerSummary"),
        0
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_OrderbookSnapshot"),
        0
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_StockBrokerSummary"),
        0
    );
}

#[test]
fn non_trading_reload_preserves_previously_loaded_facts() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);
    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_StockDailySummary"), 945);
    assert_eq!(count(&conn, "Fact_MarketBrokerSummary"), 88);

    // Re-stage the same date with empty (`recordsTotal: 0`) envelopes.
    stage.stage_idx(
        TRADING_DATE,
        "idx_stock_summary_holiday.json",
        "stock_summary_eod.json",
    );
    stage.stage_idx(
        TRADING_DATE,
        "idx_broker_summary_holiday.json",
        "broker_summary_eod.json",
    );
    let report = stage.load(&cfg, TRADING_DATE);
    assert!(report.non_trading);
    assert_eq!(report.table_counts["Fact_StockDailySummary"], 945);
    assert_eq!(report.table_counts["Fact_MarketBrokerSummary"], 88);

    let conn = stage.conn();
    assert!(!query_bool(&conn, "SELECT IsTradingDay FROM Dim_Date"));
    assert_eq!(
        count(&conn, "Fact_StockDailySummary"),
        945,
        "a non-trading re-load must not delete previously loaded facts"
    );
    assert_eq!(count(&conn, "Fact_MarketBrokerSummary"), 88);
}

// ---------------------------------------------------------------------------
// Ticker normalization
// ---------------------------------------------------------------------------

#[test]
fn ticker_variants_collapse_to_one_normalized_stock_key() {
    let stage = FixtureStage::new();
    stage.stage_idx(
        TRADING_DATE,
        "idx_stock_summary_eod.json",
        "stock_summary_eod.json",
    );

    // Payload-carried variants: `BBCA.JK`, `IDX:BBCA`, lowercase `bbca`.
    for (slot, variant) in [
        ("pre_open", "BBCA.JK"),
        ("mid_day", "IDX:BBCA"),
        ("pre-close", "bbca"), // hyphenated slot spelling must normalize too
    ] {
        let mut payload = read_fixture_json("api_co_id_orderbook_response.json");
        payload["data"]["symbol"] = serde_json::Value::String(variant.to_string());
        stage.stage_json(
            TRADING_DATE,
            "api_co_id",
            &format!("orderbook_{slot}_BBCA.json"),
            &payload,
        );
    }
    // File-name-carried variant: payload has no symbol, the file name ends
    // with `.JK` (and the slot is derived from the name as well).
    let mut no_symbol = read_fixture_json("api_co_id_orderbook_response.json");
    no_symbol["data"]
        .as_object_mut()
        .expect("data object")
        .remove("symbol");
    stage.stage_json(
        TRADING_DATE,
        "api_co_id",
        "orderbook_eod_BBCA.JK.json",
        &no_symbol,
    );

    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);
    let conn = stage.conn();

    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(DISTINCT StockKey) FROM Fact_OrderbookSnapshot"
        ),
        1,
        "all ticker variants must resolve to one StockKey"
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_OrderbookSnapshot"),
        20,
        "4 slots x 5 price levels"
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT s.StockCode FROM Fact_OrderbookSnapshot f \
             JOIN Dim_Stock s ON s.StockKey = f.StockKey LIMIT 1"
        ),
        "BBCA"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Dim_Stock WHERE StockCode IN ('BBCA.JK', 'IDX:BBCA', 'bbca')"
        ),
        0,
        "no un-normalized ticker must leak into Dim_Stock"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Dim_Stock WHERE StockCode = 'BBCA'"
        ),
        1
    );
    // The four distinct slots were derived from the staged file names.
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(DISTINCT TimeSlotKey) FROM Fact_OrderbookSnapshot"
        ),
        4
    );
}

// ---------------------------------------------------------------------------
// Missing-source (Fallback 3A) tolerance
// ---------------------------------------------------------------------------

#[test]
fn missing_s1_s2_sources_load_cleanly_and_skip_their_scripts() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA", "BBRI"]);
    let report = stage.load(&cfg, TRADING_DATE);

    assert!(report
        .applied_scripts
        .contains(&"sql/00_schema.sql".to_string()));
    assert!(report
        .applied_scripts
        .contains(&"sql/10_etl_idx_stock.sql".to_string()));
    assert!(report
        .applied_scripts
        .contains(&"sql/11_etl_idx_broker.sql".to_string()));
    assert!(
        !report
            .applied_scripts
            .contains(&"sql/12_etl_api_orderbook.sql".to_string()),
        "S1 must be skipped without any orderbook_* staging file"
    );
    assert!(
        !report
            .applied_scripts
            .contains(&"sql/13_etl_api_broksum.sql".to_string()),
        "S2 must be skipped without any broker_summary_eod_* staging file"
    );
    assert_eq!(
        report.skipped_reasons.len(),
        2,
        "{:?}",
        report.skipped_reasons
    );
    assert!(report
        .skipped_reasons
        .iter()
        .any(|reason| reason.contains("12_etl_api_orderbook.sql")));
    assert!(report
        .skipped_reasons
        .iter()
        .any(|reason| reason.contains("13_etl_api_broksum.sql")));

    assert_eq!(report.table_counts["Fact_StockDailySummary"], 945);
    assert_eq!(report.table_counts["Fact_MarketBrokerSummary"], 88);
    assert_eq!(report.table_counts["Fact_OrderbookSnapshot"], 0);
    assert_eq!(report.table_counts["Fact_StockBrokerSummary"], 0);
}

#[test]
fn load_of_a_date_without_any_staging_only_creates_the_schema() {
    let stage = FixtureStage::new();
    let cfg = stage.cfg(&["BBCA"]);
    let report = stage.load(&cfg, HOLIDAY_DATE);

    assert_eq!(report.table_counts["Dim_Date"], 0);
    assert_eq!(report.table_counts["Fact_StockDailySummary"], 0);
    assert!(
        !report.non_trading,
        "no staged verdict => not declared non-trading"
    );
    assert_eq!(
        report.applied_scripts,
        vec!["sql/00_schema.sql".to_string()]
    );
    assert_eq!(report.skipped_reasons.len(), 4);
    // The database file itself exists and is a valid warehouse.
    let conn = stage.conn();
    assert_eq!(count(&conn, "Dim_TimeSlot"), 4);
    assert_eq!(count(&conn, "Dim_Source"), 4);
}

// ---------------------------------------------------------------------------
// Transactional failure handling
// ---------------------------------------------------------------------------

#[test]
fn failed_etl_rolls_back_and_keeps_previous_warehouse_state() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);

    let before = {
        let conn = stage.conn();
        (
            count(&conn, "Dim_Date"),
            count(&conn, "Dim_Stock"),
            count(&conn, "Fact_StockDailySummary"),
            count(&conn, "Fact_MarketBrokerSummary"),
        )
    };

    // Corrupt the staged S3 payload: read_json_auto must fail, the transaction
    // must roll back, and the previously loaded warehouse must be untouched.
    let s3_path = stage
        .date_dir(TRADING_DATE)
        .join("idx_public")
        .join("stock_summary_eod.json");
    std::fs::write(&s3_path, b"{ this is not valid json").expect("corrupt staged payload");

    let error = warehouse::load(
        &cfg,
        Some(TRADING_DATE),
        Some(&stage.staging),
        Some(&stage.db),
    )
    .expect_err("a corrupt staged payload must fail the load");
    let message = format!("{error:#}");
    assert!(
        message.contains("stage_s3_raw")
            || message.contains("rollback")
            || message.contains("rolled back"),
        "failure should name the failing staging view: {message}"
    );

    let after = {
        let conn = stage.conn();
        (
            count(&conn, "Dim_Date"),
            count(&conn, "Dim_Stock"),
            count(&conn, "Fact_StockDailySummary"),
            count(&conn, "Fact_MarketBrokerSummary"),
        )
    };
    assert_eq!(before, after, "failed load must not change the warehouse");
    let conn = stage.conn();
    assert!(query_bool(&conn, "SELECT IsTradingDay FROM Dim_Date"));

    // Restoring the valid payload makes the next load succeed unchanged.
    stage.stage_idx(
        TRADING_DATE,
        "idx_stock_summary_eod.json",
        "stock_summary_eod.json",
    );
    let report = stage.load(&cfg, TRADING_DATE);
    assert_eq!(report.table_counts["Fact_StockDailySummary"], 945);
    assert!(report.table_counts["Fact_MarketBrokerSummary"] == 88);
}

#[test]
fn load_uses_configured_paths_when_cli_overrides_are_omitted() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);

    // The CLI passes `None` for both overrides when `--staging-dir`/`--db` are
    // absent, so the AppConfig paths must be honoured.
    let report = warehouse::load(&cfg, Some(TRADING_DATE), None, None)
        .expect("load with AppConfig defaults");
    assert_eq!(report.db_path, cfg.db_path);
    assert!(cfg.db_path.is_file());
    assert_eq!(report.table_counts["Fact_StockDailySummary"], 945);
    assert_eq!(report.table_counts["Fact_MarketBrokerSummary"], 88);
}

#[test]
fn open_or_create_returns_an_initialized_connection() {
    let stage = FixtureStage::new();
    let cfg = stage.cfg(&["BBCA"]);

    let conn = warehouse::open_or_create(&cfg).expect("open_or_create");
    assert_eq!(count(&conn, "Dim_TimeSlot"), 4);
    assert_eq!(count(&conn, "Dim_Source"), 4);
    drop(conn);

    // Idempotent re-open (what `analytics` will do on every run).
    let conn = warehouse::open_or_create(&cfg).expect("open_or_create twice");
    assert_eq!(count(&conn, "Dim_TimeSlot"), 4);
}

// ---------------------------------------------------------------------------
// Argument handling
// ---------------------------------------------------------------------------

#[test]
fn load_rejects_malformed_dates_without_touching_the_warehouse() {
    let stage = FixtureStage::new();
    let cfg = stage.cfg(&["BBCA"]);
    for bad in ["2026-11-17", "2026111", "abcdefgh", ""] {
        let error = warehouse::load(&cfg, Some(bad), Some(&stage.staging), Some(&stage.db))
            .expect_err(&format!("date `{bad}` must be rejected"));
        assert!(
            format!("{error:#}").contains("YYYYMMDD"),
            "error should explain the expected format: {error:#}"
        );
    }
    assert!(
        !stage.db.exists(),
        "invalid dates must not create a warehouse"
    );
}

#[test]
fn init_schema_keeps_existing_history_and_seeds() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);

    // Re-running init (as `analytics` will) must not reset anything.
    let conn = stage.conn();
    warehouse::init_schema(&conn).expect("re-init");
    assert_eq!(count(&conn, "Fact_StockDailySummary"), 945);
    assert_eq!(count(&conn, "Dim_TimeSlot"), 4);
    assert_eq!(count(&conn, "Dim_Source"), 4);
}

// ---------------------------------------------------------------------------
// Verified live `api.co.id` payloads (2-hit preflight, 2026-11-22 07:43 WIB)
//
// These tests load the REAL captured bodies from
// `tests/fixtures/api_co_id_orderbook_live.json` (5763 B, 48 depth levels) and
// `tests/fixtures/api_co_id_broksum_live.json` (11187 B, 68 broker rows) in the
// staging layout `capture` produces, so `sql/12` / `sql/13` are reconciled to
// the verified schema rather than to the earlier provisional mocks.
// ---------------------------------------------------------------------------

#[test]
fn s1_live_orderbook_maps_verified_depth_lot_units_and_wib_capture_time() {
    let stage = FixtureStage::new();
    stage.stage_api(TRADING_DATE, LIVE_ORDERBOOK, "orderbook_pre_open_BBCA.json");
    let cfg = stage.cfg(&["BBCA"]);
    let report = stage.load(&cfg, TRADING_DATE);

    // 17 bid levels + 48 ask levels -> one row per level up to max depth.
    assert_eq!(report.table_counts["Fact_OrderbookSnapshot"], 48);
    assert_eq!(report.table_counts["Dim_Stock"], 1);

    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_OrderbookSnapshot"), 48);
    assert_eq!(
        query_i64(&conn, "SELECT MAX(PriceLevel) FROM Fact_OrderbookSnapshot"),
        48,
        "PriceLevel runs 1..GREATEST(bid depth, ask depth)"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot WHERE BidPrice IS NOT NULL"
        ),
        17,
        "only the 17 captured bid levels carry a bid price"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot WHERE OfferPrice IS NOT NULL"
        ),
        48,
        "all 48 captured ask levels carry an offer price"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot WHERE BidPrice IS NULL"
        ),
        31,
        "the shallower bid side is NULL-padded, never extrapolated"
    );

    // Level 1 = live asks[0] / bids[0]; `lot` is already lots (no /100).
    let sql = "SELECT BidPrice, BidVolumeLot, OfferPrice, OfferVolumeLot, RawVolumeUnit, \
                      CAST(CapturedAtWIB AS VARCHAR), SourceKey \
               FROM Fact_OrderbookSnapshot WHERE PriceLevel = 1";
    let (bid_price, bid_lot, offer_price, offer_lot, unit, captured, source_key): (
        f64,
        f64,
        f64,
        f64,
        String,
        String,
        i32,
    ) = conn
        .query_row(sql, (), |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })
        .expect("live level 1");
    assert!(approx(bid_price, 5575.0), "bid price -> {bid_price}");
    assert!(
        approx(bid_lot, 30_641.0),
        "`lot` is 30641 lots, NOT 306.41 (no /100 conversion) -> {bid_lot}"
    );
    assert!(approx(offer_price, 5600.0), "offer price -> {offer_price}");
    assert!(
        approx(offer_lot, 1_735.0),
        "ask `lot` is 1735 lots, NOT 17.35 -> {offer_lot}"
    );
    assert_eq!(unit, "lot", "verified live volumes are lot-denominated");
    assert_eq!(
        captured, LIVE_CAPTURED_WIB,
        "data.meta.as_of carries +07:00 and must not be shifted by another 7h"
    );
    assert_eq!(source_key, 1);

    // Slot/symbol derive from the staging layout.
    assert_eq!(
        query_text(
            &conn,
            "SELECT t.SlotName FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey LIMIT 1"
        ),
        "PRE_OPEN"
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT s.StockCode FROM Fact_OrderbookSnapshot f \
             JOIN Dim_Stock s ON s.StockKey = f.StockKey LIMIT 1"
        ),
        "BBCA"
    );

    // The deepest level exists on the ask side only.
    assert_eq!(
        query_opt_f64(
            &conn,
            "SELECT BidPrice FROM Fact_OrderbookSnapshot WHERE PriceLevel = 48"
        ),
        None,
        "level 48 is beyond the 17-level bid book"
    );
    assert!(approx(
        query_f64(
            &conn,
            "SELECT OfferPrice FROM Fact_OrderbookSnapshot WHERE PriceLevel = 48"
        ),
        6775.0
    ));

    // Real payload double-load is idempotent.
    let bid_sum = query_f64(
        &conn,
        "SELECT COALESCE(SUM(BidVolumeLot), 0) FROM Fact_OrderbookSnapshot",
    );
    let offer_sum = query_f64(
        &conn,
        "SELECT COALESCE(SUM(OfferVolumeLot), 0) FROM Fact_OrderbookSnapshot",
    );
    assert!(
        approx(bid_sum, 439_249.0),
        "live SUM(BidVolumeLot) -> {bid_sum}"
    );
    assert!(
        approx(offer_sum, 763_874.0),
        "live SUM(OfferVolumeLot) -> {offer_sum}"
    );
    drop(conn);

    let second = stage.load(&cfg, TRADING_DATE);
    assert_eq!(second.table_counts["Fact_OrderbookSnapshot"], 48);
    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_OrderbookSnapshot"), 48);
    assert!(approx(
        query_f64(
            &conn,
            "SELECT COALESCE(SUM(BidVolumeLot), 0) FROM Fact_OrderbookSnapshot"
        ),
        bid_sum
    ));
    assert!(approx(
        query_f64(
            &conn,
            "SELECT COALESCE(SUM(OfferVolumeLot), 0) FROM Fact_OrderbookSnapshot"
        ),
        offer_sum
    ));
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM (SELECT DateKey, TimeSlotKey, StockKey, SourceKey, PriceLevel \
             FROM Fact_OrderbookSnapshot GROUP BY 1, 2, 3, 4, 5 HAVING COUNT(*) > 1)"
        ),
        0,
        "no duplicate fact grain rows after a re-load"
    );
}

#[test]
fn s2_live_broksum_pivots_long_form_rows_onto_the_fact_grain() {
    let stage = FixtureStage::new();
    stage.stage_api(TRADING_DATE, LIVE_BROKSUM, "broker_summary_eod_BBCA.json");
    let cfg = stage.cfg(&["BBCA"]);
    let report = stage.load(&cfg, TRADING_DATE);

    // 68 long-form (broker_code, side) rows -> 68 pivoted fact rows.
    assert_eq!(report.table_counts["Fact_StockBrokerSummary"], 68);
    assert_eq!(report.table_counts["Dim_Broker"], 68);

    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_StockBrokerSummary"), 68);
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(DISTINCT BrokerKey) FROM Fact_StockBrokerSummary"
        ),
        68,
        "each live broker appears exactly once on the (DateKey, StockKey, BrokerKey, SourceKey) grain"
    );

    // AZ is a net BUYER: net_lot is already lots (+ buy value / avg price).
    let (buy_lot, sell_lot, net_lot, buy_value, buy_avg, source_key): (
        f64,
        f64,
        f64,
        f64,
        f64,
        i32,
    ) = conn
        .query_row(
            "SELECT f.BuyVolumeLot, f.SellVolumeLot, f.NetVolumeLot, f.BuyValue, \
                    f.BuyAvgPrice, f.SourceKey \
             FROM Fact_StockBrokerSummary f \
             JOIN Dim_Broker b ON b.BrokerKey = f.BrokerKey WHERE b.IDFirm = 'AZ'",
            (),
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .expect("AZ live row");
    assert!(approx(buy_lot, 81_097.0), "AZ buy lots -> {buy_lot}");
    assert!(approx(sell_lot, 0.0), "AZ has no sell side -> {sell_lot}");
    assert!(approx(net_lot, 81_097.0), "AZ net lots -> {net_lot}");
    assert!(
        approx(buy_value, 45_290_477_500.0),
        "AZ buy value -> {buy_value}"
    );
    assert!(
        (buy_avg - 5_584.915_622_978_773).abs() < 1e-6,
        "AZ avg_price is used verbatim -> {buy_avg}"
    );
    assert_eq!(source_key, 2);

    // KZ is a net SELLER: signed net_lot -254720, abs() on the sell side.
    let (buy_lot, sell_lot, net_lot, sell_value, sell_avg): (f64, f64, f64, f64, f64) = conn
        .query_row(
            "SELECT f.BuyVolumeLot, f.SellVolumeLot, f.NetVolumeLot, f.SellValue, f.SellAvgPrice \
             FROM Fact_StockBrokerSummary f \
             JOIN Dim_Broker b ON b.BrokerKey = f.BrokerKey WHERE b.IDFirm = 'KZ'",
            (),
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .expect("KZ live row");
    assert!(approx(buy_lot, 0.0), "KZ has no buy side -> {buy_lot}");
    assert!(approx(sell_lot, 254_720.0), "KZ sell lots -> {sell_lot}");
    assert!(
        approx(net_lot, -254_720.0),
        "KZ net lots stay signed -> {net_lot}"
    );
    assert!(
        approx(sell_value, 142_056_967_500.0),
        "KZ sell value is abs(net_value) -> {sell_value}"
    );
    assert!(
        (sell_avg - 5_577.090_562_986_422).abs() < 1e-6,
        "KZ avg_price -> {sell_avg}"
    );

    // 50 net-buy pivots + 18 net-sell pivots (one of the latter is flat: 0 lots).
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_StockBrokerSummary WHERE BuyVolumeLot > 0"
        ),
        50
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_StockBrokerSummary WHERE SellVolumeLot > 0"
        ),
        17
    );

    // S2 carries NO firm name: fresh brokers are inserted with NULL FirmName.
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Dim_Broker WHERE IDFirm IN ('AZ', 'KZ') AND FirmName IS NULL"
        ),
        2,
        "S2 only supplies broker_code, so S4 owns FirmName"
    );

    // Real payload double-load is idempotent.
    let net_sum = query_f64(
        &conn,
        "SELECT COALESCE(SUM(NetVolumeLot), 0) FROM Fact_StockBrokerSummary",
    );
    drop(conn);
    let second = stage.load(&cfg, TRADING_DATE);
    assert_eq!(second.table_counts["Fact_StockBrokerSummary"], 68);
    assert_eq!(second.table_counts["Dim_Broker"], 68);
    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_StockBrokerSummary"), 68);
    assert!(approx(
        query_f64(
            &conn,
            "SELECT COALESCE(SUM(NetVolumeLot), 0) FROM Fact_StockBrokerSummary"
        ),
        net_sum
    ));
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM (SELECT DateKey, StockKey, BrokerKey, SourceKey \
             FROM Fact_StockBrokerSummary GROUP BY 1, 2, 3, 4 HAVING COUNT(*) > 1)"
        ),
        0
    );
}

#[test]
fn s2_live_reload_never_nulls_firm_names_supplied_by_s4() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    stage.stage_api(TRADING_DATE, LIVE_BROKSUM, "broker_summary_eod_BBCA.json");
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);

    // S4 names AZ/KZ first; the live S2 load must keep them.
    let conn = stage.conn();
    assert_eq!(count(&conn, "Fact_StockBrokerSummary"), 68);
    assert_eq!(count(&conn, "Dim_Broker"), 88);
    assert_eq!(
        query_text(&conn, "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'AZ'"),
        "Sucor Sekuritas"
    );
    assert_eq!(
        query_text(&conn, "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'KZ'"),
        "CLSA Sekuritas Indonesia"
    );
    drop(conn);

    // Re-load the same date with the S4 payload gone: the live S2 path only
    // carries broker codes, so it must not blank the S4 names.
    std::fs::remove_file(
        stage
            .date_dir(TRADING_DATE)
            .join("idx_public")
            .join("broker_summary_eod.json"),
    )
    .expect("remove staged S4 payload");
    let report = stage.load(&cfg, TRADING_DATE);
    assert!(
        report
            .skipped_reasons
            .iter()
            .any(|reason| reason.contains("11_etl_idx_broker.sql")),
        "S4 was removed: {:?}",
        report.skipped_reasons
    );
    assert_eq!(
        query_text(
            &stage.conn(),
            "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'AZ'"
        ),
        "Sucor Sekuritas",
        "an existing non-NULL FirmName must survive an S2-only reload"
    );
    let conn = stage.conn();
    assert_eq!(
        query_text(&conn, "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'KZ'"),
        "CLSA Sekuritas Indonesia"
    );
    assert_eq!(count(&conn, "Dim_Broker"), 88);
    assert_eq!(count(&conn, "Fact_StockBrokerSummary"), 68);
}

#[test]
fn s1_live_multi_slot_load_preserves_slots_and_handles_zone_variants() {
    let stage = FixtureStage::new();
    stage.stage_api(TRADING_DATE, LIVE_ORDERBOOK, "orderbook_pre_open_BBCA.json");
    let cfg = stage.cfg(&["BBCA"]);
    stage.load(&cfg, TRADING_DATE);
    {
        let conn = stage.conn();
        assert_eq!(count(&conn, "Fact_OrderbookSnapshot"), 48);
        assert!(approx(
            query_f64(
                &conn,
                "SELECT f.BidPrice FROM Fact_OrderbookSnapshot f WHERE f.PriceLevel = 1"
            ),
            5575.0
        ));
    }

    // MID_DAY: same real body with a `Z` capture clock (-> 12:00 WIB) and a
    // moved best bid.
    let mut mid_day = read_fixture_json(LIVE_ORDERBOOK);
    mid_day["data"]["meta"]["as_of"] =
        serde_json::Value::String("2026-11-22T05:00:00Z".to_string());
    mid_day["data"]["data"]["bids"][0]["price"] = serde_json::Value::from(5600.0);
    mid_day["data"]["data"]["bids"][0]["lot"] = serde_json::Value::from(10);
    stage.stage_json(
        TRADING_DATE,
        "api_co_id",
        "orderbook_mid_day_BBCA.json",
        &mid_day,
    );

    // PRE_CLOSE: a naive clock (no zone) is the api.co.id UTC contract -> +7h.
    let mut pre_close = read_fixture_json(LIVE_ORDERBOOK);
    pre_close["data"]["meta"]["as_of"] =
        serde_json::Value::String("2026-11-22T08:55:00".to_string());
    stage.stage_json(
        TRADING_DATE,
        "api_co_id",
        "orderbook_pre_close_BBCA.json",
        &pre_close,
    );

    stage.load(&cfg, TRADING_DATE);
    let conn = stage.conn();

    assert_eq!(
        count(&conn, "Fact_OrderbookSnapshot"),
        144,
        "3 slots x 48 levels"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(DISTINCT TimeSlotKey) FROM Fact_OrderbookSnapshot"
        ),
        3
    );
    // The real PRE_OPEN payload is not overwritten by the later slots.
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey WHERE t.SlotName = 'PRE_OPEN'"
        ),
        48
    );
    assert!(approx(
        query_f64(
            &conn,
            "SELECT f.BidPrice FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'PRE_OPEN' AND f.PriceLevel = 1"
        ),
        5575.0
    ));
    assert_eq!(
        query_text(
            &conn,
            "SELECT CAST(f.CapturedAtWIB AS VARCHAR) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'PRE_OPEN' AND f.PriceLevel = 1"
        ),
        LIVE_CAPTURED_WIB
    );
    // `Z` clock: 05:00Z -> 12:00 WIB.
    assert_eq!(
        query_text(
            &conn,
            "SELECT CAST(f.CapturedAtWIB AS VARCHAR) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'MID_DAY' AND f.PriceLevel = 1"
        ),
        "2026-11-22 12:00:00"
    );
    assert!(approx(
        query_f64(
            &conn,
            "SELECT f.BidPrice FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'MID_DAY' AND f.PriceLevel = 1"
        ),
        5600.0
    ));
    assert!(
        approx(
            query_f64(
                &conn,
                "SELECT f.BidVolumeLot FROM Fact_OrderbookSnapshot f \
                 JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
                 WHERE t.SlotName = 'MID_DAY' AND f.PriceLevel = 1"
            ),
            10.0
        ),
        "a rewritten `lot` is still used as lots (no /100)"
    );
    // Naive clock: treated as UTC -> 08:55 + 7h = 15:55 WIB.
    assert_eq!(
        query_text(
            &conn,
            "SELECT CAST(f.CapturedAtWIB AS VARCHAR) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_TimeSlot t ON t.TimeSlotKey = f.TimeSlotKey \
             WHERE t.SlotName = 'PRE_CLOSE' AND f.PriceLevel = 1"
        ),
        "2026-11-22 15:55:00"
    );
    assert_eq!(
        query_i64(
            &conn,
            "SELECT COUNT(DISTINCT RawVolumeUnit) FROM Fact_OrderbookSnapshot"
        ),
        1
    );
    assert_eq!(
        query_text(
            &conn,
            "SELECT DISTINCT RawVolumeUnit FROM Fact_OrderbookSnapshot"
        ),
        "lot"
    );
}

#[test]
fn live_payloads_survive_a_holiday_reload() {
    let stage = FixtureStage::new();
    stage_idx_pair(&stage, TRADING_DATE);
    stage_live_api_pair(&stage, TRADING_DATE);
    let cfg = stage.cfg(&["BBCA"]);

    let first = stage.load(&cfg, TRADING_DATE);
    assert_eq!(first.table_counts["Fact_OrderbookSnapshot"], 48);
    assert_eq!(first.table_counts["Fact_StockBrokerSummary"], 68);
    assert!(!first.non_trading);

    // Re-stage the IDX sources as the verified empty (`recordsTotal: 0`)
    // envelopes: the real S1/S2 facts must survive the holiday reload.
    stage.stage_idx(
        TRADING_DATE,
        "idx_stock_summary_holiday.json",
        "stock_summary_eod.json",
    );
    stage.stage_idx(
        TRADING_DATE,
        "idx_broker_summary_holiday.json",
        "broker_summary_eod.json",
    );
    let second = stage.load(&cfg, TRADING_DATE);
    assert!(second.non_trading);
    assert_eq!(second.table_counts["Fact_OrderbookSnapshot"], 48);
    assert_eq!(second.table_counts["Fact_StockBrokerSummary"], 68);

    let conn = stage.conn();
    assert!(!query_bool(&conn, "SELECT IsTradingDay FROM Dim_Date"));
    assert_eq!(count(&conn, "Fact_OrderbookSnapshot"), 48);
    assert_eq!(count(&conn, "Fact_StockBrokerSummary"), 68);
    assert_eq!(
        query_text(&conn, "SELECT FirmName FROM Dim_Broker WHERE IDFirm = 'AZ'"),
        "Sucor Sekuritas",
        "the holiday reload must not blank broker names either"
    );

    // And a third identical load still changes nothing.
    drop(conn);
    let third = stage.load(&cfg, TRADING_DATE);
    assert_eq!(third.table_counts["Fact_OrderbookSnapshot"], 48);
    assert_eq!(third.table_counts["Fact_StockBrokerSummary"], 68);
    assert_eq!(
        third.table_counts["Fact_MarketBrokerSummary"], 88,
        "the holiday reload preserves the S4 facts loaded earlier, like the live S1/S2 ones"
    );
}
