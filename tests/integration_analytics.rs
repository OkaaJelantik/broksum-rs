//! Offline integration tests for the `anomaly-analytics` capability
//! (`openspec/changes/idx-dw-pipeline/specs/anomaly-analytics/spec.md`).
//!
//! Every test builds a throw-away DuckDB warehouse in a `tempfile` directory,
//! seeds deterministic dimension/fact rows with plain SQL (no fixtures, no
//! network), and then exercises `sql/20_analytics_3b.sql`,
//! `sql/21_analytics_3a.sql` and the `broksum_rs::analytics` runner.
//!
//! The threshold values asserted here come verbatim from `openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md` Decision 6:
//! `BidOfferRatio >= 2.0` / `<= 0.5`, the `999999.0` zero-offer sentinel, Top-3
//! broker concentration, and the label precedence
//! `INCOMPLETE_DATA > VALID_ACCUMULATION > POTENTIAL_FAKE_BID >
//! POTENTIAL_FAKE_OFFER > NEUTRAL`.

use std::path::PathBuf;

use broksum_rs::analytics::{self, AnalyzeMode, OutputFormat};
use broksum_rs::config::{self, AppConfig, Env, Mode, PipelineState};
use broksum_rs::warehouse;
use duckdb::Connection;

/// Canonical trading day used by every hybrid fixture (Tuesday 2026-11-17).
const TRADING_DATE_KEY: i32 = 20261117;
const TRADING_DATE: &str = "20261117";
/// Saturday 2026-11-21 — the verified `recordsTotal: 0` non-trading day.
const HOLIDAY_DATE_KEY: i32 = 20261121;
/// A date that was never loaded at all (empty-result behaviour).
const UNLOADED_DATE: &str = "20260101";

/// Watchlist tickers of the label fixture, in ascending (view output) order.
const LABEL_WATCHLIST: [&str; 8] = [
    "ASII", "BBCA", "BBRI", "BMRI", "ICBP", "INDF", "TLKM", "UNVR",
];

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// One isolated warehouse file (`tempfile`-owned) per test.
struct AnalyticsStage {
    _tmp: tempfile::TempDir,
    db: PathBuf,
    warehouse_dir: PathBuf,
}

impl AnalyticsStage {
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let warehouse_dir = tmp.path().join("warehouse");
        let db = warehouse_dir.join("idx_dw.duckdb");
        AnalyticsStage {
            _tmp: tmp,
            db,
            warehouse_dir,
        }
    }

    /// Config that is structurally valid but never loaded from TOML.
    fn cfg(&self, watchlist: &[&str], mode: Mode) -> AppConfig {
        AppConfig {
            env: Env::Dev,
            watchlist: watchlist.iter().map(|symbol| symbol.to_string()).collect(),
            monthly_quota_limit: 450,
            mode,
            staging_dir: self.warehouse_dir.join("staging"),
            warehouse_dir: self.warehouse_dir.clone(),
            db_path: self.db.clone(),
            api_co_id_base_url: "https://use.api.co.id".to_string(),
            idx_base_url: "https://www.idx.co.id".to_string(),
            request_delay_ms: 2500,
            idx_cache_secs: 300,
            web: broksum_rs::config::WebConfig::default(),
        }
    }

    /// Connection with the schema **and** both analytics views materialised.
    fn conn(&self) -> Connection {
        let conn = warehouse::connect(&self.db).expect("open warehouse");
        warehouse::init_schema(&conn).expect("init schema");
        analytics::ensure_views(&conn).expect("ensure analytics views");
        conn
    }
}

fn exec(conn: &Connection, sql: &str) {
    conn.execute_batch(sql)
        .unwrap_or_else(|error| panic!("SQL failed: {error}\n{sql}"));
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

fn approx(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

// ---------------------------------------------------------------------------
// Deterministic seeds
// ---------------------------------------------------------------------------

fn insert_date(conn: &Connection, date_key: i32, full_date: &str, is_trading_day: bool) {
    exec(
        conn,
        &format!(
            "INSERT INTO Dim_Date (DateKey, FullDate, DayOfWeek, IsTradingDay, Month, Quarter, Year)
             VALUES ({date_key}, DATE '{full_date}', strftime(DATE '{full_date}', '%A'),
                     {is_trading_day}, month(DATE '{full_date}'), quarter(DATE '{full_date}'),
                     year(DATE '{full_date}'))
             ON CONFLICT (DateKey) DO UPDATE SET IsTradingDay = excluded.IsTradingDay;"
        ),
    );
}

fn insert_stock(
    conn: &Connection,
    stock_key: i64,
    stock_code: &str,
    stock_name: &str,
    is_watchlist: bool,
) {
    exec(
        conn,
        &format!(
            "INSERT INTO Dim_Stock (StockKey, StockCode, StockName, ListedShares, TradableShares,
                                    IsWatchlist)
             VALUES ({stock_key}, '{stock_code}', '{stock_name}', NULL, NULL, {is_watchlist});"
        ),
    );
}

fn insert_broker(conn: &Connection, broker_key: i64, id_firm: &str, firm_name: &str) {
    exec(
        conn,
        &format!(
            "INSERT INTO Dim_Broker (BrokerKey, IDFirm, FirmName)
             VALUES ({broker_key}, '{id_firm}', '{firm_name}');"
        ),
    );
}

/// One orderbook level (`SourceKey 1`, volume unit `lots`, no share scaling).
fn insert_snapshot(
    conn: &Connection,
    date_key: i32,
    time_slot_key: i32,
    stock_key: i64,
    price_level: i32,
    bid_volume_lot: f64,
    offer_volume_lot: f64,
) {
    exec(
        conn,
        &format!(
            "INSERT INTO Fact_OrderbookSnapshot (
                 DateKey, TimeSlotKey, StockKey, SourceKey, PriceLevel,
                 BidPrice, BidVolumeLot, OfferPrice, OfferVolumeLot, CapturedAtWIB, RawVolumeUnit)
             VALUES ({date_key}, {time_slot_key}, {stock_key}, 1, {price_level},
                     {bid_price}, {bid_volume_lot}, {offer_price}, {offer_volume_lot},
                     TIMESTAMP '2026-11-17 09:00:00', 'lots');",
            bid_price = 1000.0 - f64::from(price_level),
            offer_price = 1000.0 + f64::from(price_level),
        ),
    );
}

/// Three top-5 price levels for one intraday slot, with a constant bid/offer
/// volume per level (the ratio is therefore independent of the level count).
fn add_slot(
    conn: &Connection,
    date_key: i32,
    stock_key: i64,
    time_slot_key: i32,
    bid_lot_per_level: f64,
    offer_lot_per_level: f64,
) {
    for price_level in 1..=3 {
        insert_snapshot(
            conn,
            date_key,
            time_slot_key,
            stock_key,
            price_level,
            bid_lot_per_level,
            offer_lot_per_level,
        );
    }
}

/// One S2 broker row (`SourceKey 2`) with only `NetVolumeLot` populated.
fn insert_stock_broker_net(
    conn: &Connection,
    date_key: i32,
    stock_key: i64,
    broker_key: i64,
    net_volume_lot: f64,
) {
    exec(
        conn,
        &format!(
            "INSERT INTO Fact_StockBrokerSummary (
                 DateKey, StockKey, BrokerKey, SourceKey,
                 BuyVolumeLot, BuyValue, BuyAvgPrice,
                 SellVolumeLot, SellValue, SellAvgPrice, NetVolumeLot)
             VALUES ({date_key}, {stock_key}, {broker_key}, 2,
                     NULL, NULL, NULL, NULL, NULL, NULL, {net_volume_lot});"
        ),
    );
}

/// S3 daily-summary measures used by a fixture.
#[derive(Clone, Copy, Debug)]
struct DailyFixture {
    previous: f64,
    close: f64,
    best_bid: f64,
    best_bid_volume_lot: f64,
    best_offer: f64,
    best_offer_volume_lot: f64,
    foreign_buy_lot: f64,
    foreign_sell_lot: f64,
}

impl DailyFixture {
    /// Plain day: close vs previous, neutral top-of-book, no foreign flow.
    fn plain(previous: f64, close: f64) -> Self {
        DailyFixture {
            previous,
            close,
            best_bid: close - 1.0,
            best_bid_volume_lot: 100.0,
            best_offer: close + 1.0,
            best_offer_volume_lot: 100.0,
            foreign_buy_lot: 0.0,
            foreign_sell_lot: 0.0,
        }
    }

    fn with_foreign(mut self, buy_lot: f64, sell_lot: f64) -> Self {
        self.foreign_buy_lot = buy_lot;
        self.foreign_sell_lot = sell_lot;
        self
    }

    fn with_book(mut self, bid_volume_lot: f64, offer_volume_lot: f64) -> Self {
        self.best_bid_volume_lot = bid_volume_lot;
        self.best_offer_volume_lot = offer_volume_lot;
        self
    }
}

fn insert_daily(conn: &Connection, date_key: i32, stock_key: i64, fixture: DailyFixture) {
    exec(
        conn,
        &format!(
            "INSERT INTO Fact_StockDailySummary (
                 DateKey, StockKey, SourceKey, PreviousPrice, OpenPrice, HighPrice, LowPrice,
                 ClosePrice, BestBid, BestBidVolumeLot, BestOffer, BestOfferVolumeLot,
                 ForeignBuyLot, ForeignSellLot, NonRegularVolumeLot, RawVolumeUnit)
             VALUES ({date_key}, {stock_key}, 3,
                     {previous}, {previous}, {high}, {low}, {close},
                     {best_bid}, {best_bid_volume_lot}, {best_offer}, {best_offer_volume_lot},
                     {foreign_buy_lot}, {foreign_sell_lot}, 0, 'shares');",
            previous = fixture.previous,
            close = fixture.close,
            high = fixture.close.max(fixture.previous),
            low = fixture.close.min(fixture.previous),
            best_bid = fixture.best_bid,
            best_bid_volume_lot = fixture.best_bid_volume_lot,
            best_offer = fixture.best_offer,
            best_offer_volume_lot = fixture.best_offer_volume_lot,
            foreign_buy_lot = fixture.foreign_buy_lot,
            foreign_sell_lot = fixture.foreign_sell_lot,
        ),
    );
}

/// One S4 broker row (`SourceKey 4`).
fn insert_market_broker(
    conn: &Connection,
    date_key: i32,
    broker_key: i64,
    total_value: f64,
    total_volume_lot: f64,
    total_frequency: i64,
) {
    exec(
        conn,
        &format!(
            "INSERT INTO Fact_MarketBrokerSummary (
                 DateKey, BrokerKey, SourceKey, TotalVolumeLot, TotalValue, TotalFrequency,
                 RawVolumeUnit)
             VALUES ({date_key}, {broker_key}, 4, {total_volume_lot}, {total_value},
                     {total_frequency}, 'shares');"
        ),
    );
}

// ---------------------------------------------------------------------------
// Hybrid (3B) fixtures
// ---------------------------------------------------------------------------

/// Broker keys shared by every hybrid fixture (`Dim_Broker` rows are optional
/// for S2: `Fact_StockBrokerSummary` has no foreign key).
const BROKER_KEYS: [i64; 5] = [201, 202, 203, 204, 205];

/// Seed the full hybrid label matrix on `TRADING_DATE`, plus a holiday and a
/// non-watchlist stock:
///
/// | ticker | fixture | expected label |
/// |---|---|---|
/// | `BBCA` | 2 bid-dominant slots, net-buy concentration, rising close | `VALID_ACCUMULATION` |
/// | `BBRI` | 2 bid-dominant slots, net-sell concentration | `POTENTIAL_FAKE_BID` |
/// | `BMRI` | 1 bid-dominant slot, weakening close | `POTENTIAL_FAKE_BID` |
/// | `TLKM` | 2 offer-dominant slots, net-buy concentration | `POTENTIAL_FAKE_OFFER` |
/// | `ASII` | only 2 intraday slots | `INCOMPLETE_DATA` |
/// | `UNVR` | complete snapshots, no S2 rows | `INCOMPLETE_DATA` |
/// | `ICBP` | balanced snapshots, balanced brokers | `NEUTRAL` |
/// | `INDF` | 2 bid-dominant slots + net-buy, but weakening close | `POTENTIAL_FAKE_BID` (precedence) |
/// | `ANTM` | full valid setup but `IsWatchlist = FALSE` | not in the view |
fn seed_label_market(stage: &AnalyticsStage) -> Connection {
    let conn = stage.conn();
    insert_date(&conn, TRADING_DATE_KEY, "2026-11-17", true);
    insert_date(&conn, HOLIDAY_DATE_KEY, "2026-11-21", false);

    // (stock_key, code, name, watchlist)
    let stocks: [(i64, &str, &str, bool); 9] = [
        (101, "BBCA", "Bank Central Asia", true),
        (102, "BBRI", "Bank Rakyat Indonesia", true),
        (103, "BMRI", "Bank Mandiri", true),
        (104, "TLKM", "Telkom Indonesia", true),
        (105, "ASII", "Astra International", true),
        (106, "UNVR", "Unilever Indonesia", true),
        (107, "ICBP", "Indofood CBP", true),
        (108, "INDF", "Indofood Sukses Makmur", true),
        (109, "ANTM", "Aneka Tambang", false),
    ];
    for (key, code, name, watchlist) in stocks {
        insert_stock(&conn, key, code, name, watchlist);
    }

    let d = TRADING_DATE_KEY;
    // PriceLevel 1..=3 per slot; totals are 3x the per-level volume.
    let slot1 = 1; // PRE_OPEN
    let slot2 = 2; // MID_DAY
    let slot3 = 3; // PRE_CLOSE

    // BBCA — VALID_ACCUMULATION: ratios 10.0, 10.0, 1.0; 4th buyer excluded.
    add_slot(&conn, d, 101, slot1, 100.0, 10.0);
    add_slot(&conn, d, 101, slot2, 100.0, 10.0);
    add_slot(&conn, d, 101, slot3, 100.0, 100.0);
    for (broker_key, net) in BROKER_KEYS
        .into_iter()
        .zip([500.0_f64, 300.0, 200.0, 50.0, -100.0])
    {
        insert_stock_broker_net(&conn, d, 101, broker_key, net);
    }
    insert_daily(
        &conn,
        d,
        101,
        DailyFixture::plain(1000.0, 1050.0).with_foreign(700.0, 300.0),
    );

    // BBRI — POTENTIAL_FAKE_BID via net-sell concentration (close is fine).
    add_slot(&conn, d, 102, slot1, 100.0, 10.0);
    add_slot(&conn, d, 102, slot2, 100.0, 10.0);
    add_slot(&conn, d, 102, slot3, 100.0, 100.0);
    for (broker_key, net) in BROKER_KEYS
        .into_iter()
        .zip([100.0_f64, -500.0, -300.0, -200.0, 50.0])
    {
        insert_stock_broker_net(&conn, d, 102, broker_key, net);
    }
    insert_daily(&conn, d, 102, DailyFixture::plain(1000.0, 1050.0));

    // BMRI — POTENTIAL_FAKE_BID via weakening close (only 1 bid-dominant slot).
    add_slot(&conn, d, 103, slot1, 100.0, 10.0);
    add_slot(&conn, d, 103, slot2, 50.0, 50.0);
    add_slot(&conn, d, 103, slot3, 50.0, 50.0);
    insert_stock_broker_net(&conn, d, 103, 201, 500.0);
    insert_stock_broker_net(&conn, d, 103, 202, 300.0);
    insert_stock_broker_net(&conn, d, 103, 203, -100.0);
    insert_daily(&conn, d, 103, DailyFixture::plain(1000.0, 990.0));

    // TLKM — POTENTIAL_FAKE_OFFER: ratios 0.1, 0.25, 1.0 and net buying.
    add_slot(&conn, d, 104, slot1, 10.0, 100.0);
    add_slot(&conn, d, 104, slot2, 25.0, 100.0);
    add_slot(&conn, d, 104, slot3, 100.0, 100.0);
    insert_stock_broker_net(&conn, d, 104, 201, 600.0);
    insert_stock_broker_net(&conn, d, 104, 202, 400.0);
    insert_stock_broker_net(&conn, d, 104, 203, -100.0);
    insert_daily(&conn, d, 104, DailyFixture::plain(1000.0, 1100.0));

    // ASII — INCOMPLETE_DATA: PRE_CLOSE slot never captured.
    add_slot(&conn, d, 105, slot1, 100.0, 10.0);
    add_slot(&conn, d, 105, slot2, 100.0, 10.0);
    insert_stock_broker_net(&conn, d, 105, 201, 100.0);
    insert_stock_broker_net(&conn, d, 105, 202, -50.0);
    insert_daily(&conn, d, 105, DailyFixture::plain(1000.0, 1010.0));

    // UNVR — INCOMPLETE_DATA: complete snapshots but no S2 broker rows.
    add_slot(&conn, d, 106, slot1, 100.0, 10.0);
    add_slot(&conn, d, 106, slot2, 100.0, 10.0);
    add_slot(&conn, d, 106, slot3, 100.0, 10.0);
    insert_daily(&conn, d, 106, DailyFixture::plain(1000.0, 1010.0));

    // ICBP — NEUTRAL: balanced snapshots, balanced brokers, flat close.
    add_slot(&conn, d, 107, slot1, 50.0, 50.0);
    add_slot(&conn, d, 107, slot2, 50.0, 50.0);
    add_slot(&conn, d, 107, slot3, 50.0, 50.0);
    insert_stock_broker_net(&conn, d, 107, 201, 300.0);
    insert_stock_broker_net(&conn, d, 107, 202, -300.0);
    insert_daily(&conn, d, 107, DailyFixture::plain(1000.0, 1000.0));

    // INDF — precedence conflict: would be VALID_ACCUMULATION on slots+brokers,
    // but the close weakened, so POTENTIAL_FAKE_BID must win.
    add_slot(&conn, d, 108, slot1, 100.0, 10.0);
    add_slot(&conn, d, 108, slot2, 100.0, 10.0);
    add_slot(&conn, d, 108, slot3, 100.0, 100.0);
    insert_stock_broker_net(&conn, d, 108, 201, 500.0);
    insert_stock_broker_net(&conn, d, 108, 202, 400.0);
    insert_stock_broker_net(&conn, d, 108, 203, -100.0);
    insert_daily(&conn, d, 108, DailyFixture::plain(1000.0, 990.0));

    // ANTM — not a watchlist stock: same valid setup, must stay out of the view.
    add_slot(&conn, d, 109, slot1, 100.0, 10.0);
    add_slot(&conn, d, 109, slot2, 100.0, 10.0);
    add_slot(&conn, d, 109, slot3, 100.0, 100.0);
    insert_stock_broker_net(&conn, d, 109, 201, 500.0);
    insert_stock_broker_net(&conn, d, 109, 202, -100.0);
    insert_daily(&conn, d, 109, DailyFixture::plain(1000.0, 1050.0));

    conn
}

fn label_of(conn: &Connection, stock_code: &str) -> String {
    query_text(
        conn,
        &format!(
            "SELECT Label FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = '{stock_code}'"
        ),
    )
}

// ---------------------------------------------------------------------------
// Fallback (3A) fixtures
// ---------------------------------------------------------------------------

/// Seed S3 + S4 only: `Fact_OrderbookSnapshot` and `Fact_StockBrokerSummary`
/// stay empty (the Option 3A deployment).
fn seed_fallback_market(stage: &AnalyticsStage) -> Connection {
    let conn = stage.conn();
    insert_date(&conn, TRADING_DATE_KEY, "2026-11-17", true);
    insert_date(&conn, HOLIDAY_DATE_KEY, "2026-11-21", false);

    insert_stock(&conn, 101, "BBCA", "Bank Central Asia", true);
    insert_stock(&conn, 102, "BBRI", "Bank Rakyat Indonesia", true);
    insert_stock(&conn, 103, "TLKM", "Telkom Indonesia", true);

    insert_broker(&conn, 201, "YP", "YP Securities");
    insert_broker(&conn, 202, "CC", "Mandiri Sekuritas");
    insert_broker(&conn, 203, "NI", "BNI Sekuritas");

    let d = TRADING_DATE_KEY;
    // BBCA: bid-heavy book, net foreign inflow.
    insert_daily(
        &conn,
        d,
        101,
        DailyFixture::plain(1000.0, 1050.0)
            .with_book(800.0, 200.0)
            .with_foreign(500.0, 200.0),
    );
    // BBRI: offers absent but bids present -> 999999.0 sentinel.
    insert_daily(
        &conn,
        d,
        102,
        DailyFixture::plain(2000.0, 2000.0)
            .with_book(100.0, 0.0)
            .with_foreign(0.0, 0.0),
    );
    // TLKM: both sides absent -> NULL pressure, net foreign outflow.
    insert_daily(
        &conn,
        d,
        103,
        DailyFixture::plain(3000.0, 2950.0)
            .with_book(0.0, 0.0)
            .with_foreign(50.0, 300.0),
    );

    // S4: three brokers, top broker is YP with 60% of the market turnover.
    insert_market_broker(&conn, d, 201, 600_000.0, 60_000.0, 1_200);
    insert_market_broker(&conn, d, 202, 300_000.0, 30_000.0, 800);
    insert_market_broker(&conn, d, 203, 100_000.0, 10_000.0, 400);

    conn
}

// ---------------------------------------------------------------------------
// Hybrid 3B: labels
// ---------------------------------------------------------------------------

#[test]
fn hybrid_3b_labels_cover_every_classification_branch() {
    let stage = AnalyticsStage::new();
    let conn = seed_label_market(&stage);

    assert_eq!(label_of(&conn, "BBCA"), "VALID_ACCUMULATION");
    assert_eq!(label_of(&conn, "BBRI"), "POTENTIAL_FAKE_BID");
    assert_eq!(label_of(&conn, "BMRI"), "POTENTIAL_FAKE_BID");
    assert_eq!(label_of(&conn, "TLKM"), "POTENTIAL_FAKE_OFFER");
    assert_eq!(label_of(&conn, "ASII"), "INCOMPLETE_DATA");
    assert_eq!(label_of(&conn, "UNVR"), "INCOMPLETE_DATA");
    assert_eq!(label_of(&conn, "ICBP"), "NEUTRAL");

    // Every label value used by the view exists in the spec vocabulary.
    let allowed = [
        "VALID_ACCUMULATION",
        "POTENTIAL_FAKE_BID",
        "POTENTIAL_FAKE_OFFER",
        "INCOMPLETE_DATA",
        "NEUTRAL",
    ];
    let rows = query_i64(
        &conn,
        &format!(
            "SELECT COUNT(*) FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} \
               AND Label NOT IN ('{}')",
            allowed.join("', '")
        ),
    );
    assert_eq!(rows, 0, "unexpected label outside the spec vocabulary");

    // The two INCOMPLETE_DATA paths are distinct: ASII lacks a slot (but has
    // S2 rows), UNVR has all slots but no S2 rows.
    let asii_slots = query_i64(
        &conn,
        &format!(
            "SELECT SnapshotSlots FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'ASII'"
        ),
    );
    let asii_brokers = query_i64(
        &conn,
        &format!(
            "SELECT BrokerRows FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'ASII'"
        ),
    );
    assert_eq!(asii_slots, 2);
    assert!(asii_brokers > 0);
    let unvr_slots = query_i64(
        &conn,
        &format!(
            "SELECT SnapshotSlots FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'UNVR'"
        ),
    );
    let unvr_brokers = query_i64(
        &conn,
        &format!(
            "SELECT BrokerRows FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'UNVR'"
        ),
    );
    assert_eq!(unvr_slots, 3);
    assert_eq!(unvr_brokers, 0);
}

#[test]
fn classification_precedence_prefers_fake_bid_over_valid_accumulation() {
    let stage = AnalyticsStage::new();
    let conn = seed_label_market(&stage);

    // Both stocks are bid-dominant in 2 of 3 snapshots AND show net-buy
    // concentration; only the close direction differs.
    let both_bid_dominant = query_i64(
        &conn,
        &format!(
            "SELECT COUNT(*) FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} \
               AND StockCode IN ('BBCA', 'INDF') \
               AND BidDominantSlots = 2 \
               AND Top3NetBuy > Top3NetSell"
        ),
    );
    assert_eq!(both_bid_dominant, 2);

    let bbca_close = query_f64(
        &conn,
        &format!(
            "SELECT ClosePrice - PreviousPrice FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBCA'"
        ),
    );
    let indf_close = query_f64(
        &conn,
        &format!(
            "SELECT ClosePrice - PreviousPrice FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'INDF'"
        ),
    );
    assert!(bbca_close >= 0.0);
    assert!(indf_close < 0.0);

    assert_eq!(label_of(&conn, "BBCA"), "VALID_ACCUMULATION");
    // Bid dominance alone would satisfy VALID_ACCUMULATION's slot/broker half,
    // but the weakening close must resolve to POTENTIAL_FAKE_BID (rule 3) and
    // never fall through to POTENTIAL_FAKE_OFFER/NEUTRAL.
    assert_eq!(label_of(&conn, "INDF"), "POTENTIAL_FAKE_BID");
}

#[test]
fn hybrid_3b_retains_one_row_per_watchlist_stock_per_trading_date() {
    let stage = AnalyticsStage::new();
    let conn = seed_label_market(&stage);

    let rows = query_i64(
        &conn,
        &format!("SELECT COUNT(*) FROM vw_daily_anomaly_3b WHERE DateKey = {TRADING_DATE_KEY}"),
    );
    assert_eq!(rows, 8, "one retained row per watchlist stock");

    let distinct = query_i64(
        &conn,
        &format!(
            "SELECT COUNT(DISTINCT StockCode) FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY}"
        ),
    );
    assert_eq!(distinct, 8);

    // A stock with no facts at all is still retained as INCOMPLETE_DATA.
    exec(
        &conn,
        "DELETE FROM Fact_OrderbookSnapshot WHERE StockKey = 107;",
    );
    exec(
        &conn,
        "DELETE FROM Fact_StockBrokerSummary WHERE StockKey = 107;",
    );
    exec(
        &conn,
        "DELETE FROM Fact_StockDailySummary WHERE StockKey = 107;",
    );
    assert_eq!(label_of(&conn, "ICBP"), "INCOMPLETE_DATA");
    let still_rows = query_i64(
        &conn,
        &format!("SELECT COUNT(*) FROM vw_daily_anomaly_3b WHERE DateKey = {TRADING_DATE_KEY}"),
    );
    assert_eq!(still_rows, 8);

    // Non-watchlist stocks are outside the grain.
    let anmt = query_i64(
        &conn,
        &format!(
            "SELECT COUNT(*) FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'ANTM'"
        ),
    );
    assert_eq!(anmt, 0);

    // An explicit holiday (`IsTradingDay = FALSE`) is not a trading date.
    let holiday = query_i64(
        &conn,
        &format!("SELECT COUNT(*) FROM vw_daily_anomaly_3b WHERE DateKey = {HOLIDAY_DATE_KEY}"),
    );
    assert_eq!(holiday, 0);
    let holiday_dates = query_i64(
        &conn,
        &format!("SELECT COUNT(*) FROM vw_daily_anomaly_3b WHERE FullDate = DATE '2026-11-21'"),
    );
    assert_eq!(holiday_dates, 0);
}

#[test]
fn hybrid_3b_top3_concentration_ignores_the_fourth_broker() {
    let stage = AnalyticsStage::new();
    let conn = seed_label_market(&stage);

    // BBCA has 4 net buyers (+500, +300, +200, +50) and 1 net seller (-100):
    // only the three largest buyers may be summed (500+300+200 = 1000, not
    // 1050), and sellers contribute their absolute volume (100).
    let top3_buy = query_f64(
        &conn,
        &format!(
            "SELECT Top3NetBuy FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBCA'"
        ),
    );
    let top3_sell = query_f64(
        &conn,
        &format!(
            "SELECT Top3NetSell FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBCA'"
        ),
    );
    assert!(approx(top3_buy, 1000.0), "Top3NetBuy = {top3_buy}");
    assert!(approx(top3_sell, 100.0), "Top3NetSell = {top3_sell}");

    // BBRI has two small positive buyers (+100, +50) and three sellers
    // (-500, -300, -200): the buyers sum to 150 and only the three most
    // negative brokers count as sell concentration (500+300+200 = 1000).
    let bbri_buy = query_f64(
        &conn,
        &format!(
            "SELECT Top3NetBuy FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBRI'"
        ),
    );
    let bbri_sell = query_f64(
        &conn,
        &format!(
            "SELECT Top3NetSell FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBRI'"
        ),
    );
    assert!(approx(bbri_buy, 150.0), "Top3NetBuy = {bbri_buy}");
    assert!(approx(bbri_sell, 1000.0), "Top3NetSell = {bbri_sell}");

    // Net foreign flow and prices come from Fact_StockDailySummary.
    let net_foreign = query_opt_f64(
        &conn,
        &format!(
            "SELECT NetForeignFlow FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBCA'"
        ),
    );
    assert_eq!(net_foreign, Some(400.0));
    let close = query_opt_f64(
        &conn,
        &format!(
            "SELECT ClosePrice FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBCA'"
        ),
    );
    let previous = query_opt_f64(
        &conn,
        &format!(
            "SELECT PreviousPrice FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBCA'"
        ),
    );
    assert_eq!(close, Some(1050.0));
    assert_eq!(previous, Some(1000.0));
}

// ---------------------------------------------------------------------------
// Hybrid 3B: ratio edge cases
// ---------------------------------------------------------------------------

#[test]
fn bid_offer_ratio_zero_offer_sentinel_and_dominant_boundaries() {
    let stage = AnalyticsStage::new();
    let conn = stage.conn();
    insert_date(&conn, TRADING_DATE_KEY, "2026-11-17", true);
    insert_stock(&conn, 301, "ZZZZ", "Zero Offer Co", true);
    insert_stock(&conn, 302, "YYYY", "Empty Book Co", true);

    let d = TRADING_DATE_KEY;
    // ZZZZ: PRE_OPEN has no offers at all -> 999999.0 sentinel.
    add_slot(&conn, d, 301, 1, 100.0, 0.0);
    // MID_DAY is exactly the bid-dominant boundary (ratio == 2.0).
    add_slot(&conn, d, 301, 2, 60.0, 30.0);
    // PRE_CLOSE is exactly the offer-dominant boundary (ratio == 0.5).
    add_slot(&conn, d, 301, 3, 30.0, 60.0);
    insert_stock_broker_net(&conn, d, 301, 201, 100.0);
    insert_stock_broker_net(&conn, d, 301, 202, -50.0);
    insert_daily(&conn, d, 301, DailyFixture::plain(1000.0, 1010.0));

    // YYYY: both sides empty in PRE_OPEN -> NULL (not a divide-by-zero error).
    add_slot(&conn, d, 302, 1, 0.0, 0.0);
    add_slot(&conn, d, 302, 2, 30.0, 60.0); // 0.5 -> offer-dominant
    add_slot(&conn, d, 302, 3, 60.0, 30.0); // 2.0 -> bid-dominant
    insert_stock_broker_net(&conn, d, 302, 201, 100.0);
    insert_daily(&conn, d, 302, DailyFixture::plain(1000.0, 1000.0));

    let pre_open = query_opt_f64(
        &conn,
        &format!(
            "SELECT BidOfferRatioPreOpen FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'ZZZZ'"
        ),
    );
    let mid_day = query_opt_f64(
        &conn,
        &format!(
            "SELECT BidOfferRatioMidDay FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'ZZZZ'"
        ),
    );
    let pre_close = query_opt_f64(
        &conn,
        &format!(
            "SELECT BidOfferRatioPreClose FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'ZZZZ'"
        ),
    );
    assert_eq!(pre_open, Some(999999.0));
    assert_eq!(mid_day, Some(2.0));
    assert_eq!(pre_close, Some(0.5));

    // 999999.0 and 2.0 are bid-dominant; exactly 0.5 is offer-dominant.
    let bid_slots = query_i64(
        &conn,
        &format!(
            "SELECT BidDominantSlots FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'ZZZZ'"
        ),
    );
    let offer_slots = query_i64(
        &conn,
        &format!(
            "SELECT OfferDominantSlots FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'ZZZZ'"
        ),
    );
    assert_eq!(bid_slots, 2);
    assert_eq!(offer_slots, 1);

    // Empty book: NULL ratio, still exactly 3 snapshots present.
    let empty_pre_open = query_opt_f64(
        &conn,
        &format!(
            "SELECT BidOfferRatioPreOpen FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'YYYY'"
        ),
    );
    assert_eq!(empty_pre_open, None);
    let empty_slots = query_i64(
        &conn,
        &format!(
            "SELECT SnapshotSlots FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'YYYY'"
        ),
    );
    assert_eq!(empty_slots, 3);

    // The per-snapshot view exposes the same values plus dominance flags.
    let long_ratio = query_f64(
        &conn,
        &format!(
            "SELECT BidOfferRatio FROM vw_orderbook_ratio_3b \
             WHERE DateKey = {d} AND StockCode = 'ZZZZ' AND SlotName = 'PRE_OPEN'"
        ),
    );
    assert_eq!(long_ratio, 999999.0);
    let flagged = query_i64(
        &conn,
        &format!(
            "SELECT COUNT(*) FROM vw_orderbook_ratio_3b \
             WHERE DateKey = {d} AND StockCode = 'ZZZZ' \
               AND ((SlotName = 'MID_DAY' AND IsBidDominant) \
                 OR (SlotName = 'PRE_CLOSE' AND IsOfferDominant))"
        ),
    );
    assert_eq!(flagged, 2);
}

#[test]
fn bid_offer_ratio_ignores_price_levels_above_five() {
    let stage = AnalyticsStage::new();
    let conn = stage.conn();
    insert_date(&conn, TRADING_DATE_KEY, "2026-11-17", true);
    insert_stock(&conn, 401, "XXXX", "Deep Book Co", true);

    let d = TRADING_DATE_KEY;
    // Levels 1..=5 are balanced (bid 10 / offer 10 each => ratio 1.0) ...
    for slot in [1, 2, 3] {
        for price_level in 1..=5 {
            insert_snapshot(&conn, d, slot, 401, price_level, 10.0, 10.0);
        }
    }
    // ... but level 6 carries a huge hidden bid. If `PriceLevel > 5` leaked into
    // the aggregate the PRE_OPEN ratio would explode instead of staying 1.0.
    insert_snapshot(&conn, d, 1, 401, 6, 1_000_000.0, 0.0);
    insert_stock_broker_net(&conn, d, 401, 201, 100.0);
    insert_stock_broker_net(&conn, d, 401, 202, -100.0);
    insert_daily(&conn, d, 401, DailyFixture::plain(1000.0, 1000.0));

    let ratio = query_f64(
        &conn,
        &format!(
            "SELECT BidOfferRatioPreOpen FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'XXXX'"
        ),
    );
    assert_eq!(ratio, 1.0, "PriceLevel > 5 must be excluded");

    // Only the five top levels contribute their volumes.
    let bid_volume = query_f64(
        &conn,
        &format!(
            "SELECT BidVolumeLot FROM vw_orderbook_ratio_3b \
             WHERE DateKey = {d} AND StockCode = 'XXXX' AND SlotName = 'PRE_OPEN'"
        ),
    );
    assert_eq!(bid_volume, 50.0);

    let bid_slots = query_i64(
        &conn,
        &format!(
            "SELECT BidDominantSlots FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'XXXX'"
        ),
    );
    assert_eq!(bid_slots, 0);
    // The single level-6 row is not an intraday snapshot of its own.
    let snapshots = query_i64(
        &conn,
        &format!(
            "SELECT SnapshotSlots FROM vw_daily_anomaly_3b \
             WHERE DateKey = {d} AND StockCode = 'XXXX'"
        ),
    );
    assert_eq!(snapshots, 3);
}

// ---------------------------------------------------------------------------
// Fallback 3A
// ---------------------------------------------------------------------------

#[test]
fn fallback_3a_view_returns_actionable_rows_without_s1_s2() {
    let stage = AnalyticsStage::new();
    let conn = seed_fallback_market(&stage);

    // Option 3A deployment: neither api.co.id fact table holds a single row.
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_OrderbookSnapshot"),
        0
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_StockBrokerSummary"),
        0
    );

    // Yet the 3A view is fully populated for the date.
    let rows = query_i64(
        &conn,
        &format!("SELECT COUNT(*) FROM vw_daily_market_3a WHERE DateKey = {TRADING_DATE_KEY}"),
    );
    assert_eq!(rows, 3);

    // Per-stock pressure + foreign flow for BBCA.
    let (close, best_bid_vol, best_offer_vol, ratio, net_foreign) = conn
        .query_row(
            &format!(
                "SELECT ClosePrice, BestBidVolumeLot, BestOfferVolumeLot, \
                        BidOfferPressureRatio, NetForeignFlow \
                 FROM vw_daily_market_3a \
                 WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBCA'"
            ),
            (),
            |row| {
                Ok((
                    row.get::<_, Option<f64>>(0)?,
                    row.get::<_, Option<f64>>(1)?,
                    row.get::<_, Option<f64>>(2)?,
                    row.get::<_, Option<f64>>(3)?,
                    row.get::<_, Option<f64>>(4)?,
                ))
            },
        )
        .expect("BBCA 3A row");
    assert_eq!(close, Some(1050.0));
    assert_eq!(best_bid_vol, Some(800.0));
    assert_eq!(best_offer_vol, Some(200.0));
    assert_eq!(ratio, Some(4.0));
    assert_eq!(net_foreign, Some(300.0));

    // Market-wide broker concentration repeats on every row of the date.
    let (id_firm, firm_name, top_value, broker_count, market_value, share) = conn
        .query_row(
            &format!(
                "SELECT MarketTopBrokerIDFirm, MarketTopBrokerFirmName, \
                        MarketTopBrokerTotalValue, MarketBrokerCount, MarketTotalValue, \
                        MarketTopBrokerSharePct \
                 FROM vw_daily_market_3a \
                 WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'TLKM'"
            ),
            (),
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, f64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, f64>(4)?,
                    row.get::<_, Option<f64>>(5)?,
                ))
            },
        )
        .expect("TLKM 3A row");
    assert_eq!(id_firm.as_deref(), Some("YP"));
    assert_eq!(firm_name.as_deref(), Some("YP Securities"));
    assert!(approx(top_value, 600_000.0));
    assert_eq!(broker_count, 3);
    assert!(approx(market_value, 1_000_000.0));
    assert!(approx(share.expect("share"), 60.0));

    // A holiday / recordsTotal:0 day produces no rows and no error.
    let holiday = query_i64(
        &conn,
        &format!("SELECT COUNT(*) FROM vw_daily_market_3a WHERE DateKey = {HOLIDAY_DATE_KEY}"),
    );
    assert_eq!(holiday, 0);
    let unloaded = query_i64(
        &conn,
        &format!("SELECT COUNT(*) FROM vw_daily_market_3a WHERE DateKey = {UNLOADED_DATE}"),
    );
    assert_eq!(unloaded, 0);

    // 3A independence: the 3B view degrades to INCOMPLETE_DATA, not an error.
    let hybrid_labels = query_i64(
        &conn,
        &format!(
            "SELECT COUNT(*) FROM vw_daily_anomaly_3b \
             WHERE DateKey = {TRADING_DATE_KEY} AND Label = 'INCOMPLETE_DATA'"
        ),
    );
    assert_eq!(hybrid_labels, 3);
}

#[test]
fn fallback_3a_pressure_ratio_is_zero_safe() {
    let stage = AnalyticsStage::new();
    let conn = seed_fallback_market(&stage);

    let sentinel = query_opt_f64(
        &conn,
        &format!(
            "SELECT BidOfferPressureRatio FROM vw_daily_market_3a \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'BBRI'"
        ),
    );
    assert_eq!(sentinel, Some(999999.0));

    let null_ratio = query_opt_f64(
        &conn,
        &format!(
            "SELECT BidOfferPressureRatio FROM vw_daily_market_3a \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'TLKM'"
        ),
    );
    assert_eq!(null_ratio, None);

    let tlkm_foreign = query_opt_f64(
        &conn,
        &format!(
            "SELECT NetForeignFlow FROM vw_daily_market_3a \
             WHERE DateKey = {TRADING_DATE_KEY} AND StockCode = 'TLKM'"
        ),
    );
    assert_eq!(tlkm_foreign, Some(-250.0));
}

// ---------------------------------------------------------------------------
// analyze (2B) runner: table / JSON rendering
// ---------------------------------------------------------------------------

/// Extract the `StockCode` column of a rendered table (fixed-width columns, so
/// the header offset is stable and the codes are left-aligned).
fn table_stock_codes(table: &str) -> Vec<String> {
    let lines: Vec<&str> = table.lines().collect();
    let offset = lines[0]
        .find("StockCode")
        .expect("StockCode column in the header");
    lines[2..]
        .iter()
        .map(|line| {
            line[offset..]
                .split("  ")
                .next()
                .expect("StockCode cell")
                .trim()
                .to_string()
        })
        .collect()
}

#[test]
fn analyze_table_output_is_aligned_and_deterministic() {
    let stage = AnalyticsStage::new();
    let _conn = seed_label_market(&stage);
    let cfg = stage.cfg(&LABEL_WATCHLIST, Mode::Hybrid3b);

    let table = analytics::run(
        &cfg,
        AnalyzeMode::Auto,
        Some(TRADING_DATE),
        OutputFormat::Table,
    )
    .expect("analyze table");
    assert!(table.ends_with('\n'), "table output is newline terminated");

    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 2 + LABEL_WATCHLIST.len(), "header + rows");
    assert!(lines[0].contains("DateKey"));
    assert!(lines[0].contains("StockCode"));
    assert!(lines[0].contains("Label"));
    assert!(lines[0].contains("Top3NetBuy"));
    assert!(lines[0].contains("BidOfferRatioPreOpen"));
    assert!(lines[1].chars().all(|c| c == '-' || c == ' '));

    // Every line has the same width: the columns are padded/aligned.
    let width = lines[0].chars().count();
    for line in &lines {
        assert_eq!(line.chars().count(), width, "misaligned line: {line:?}");
    }

    assert!(table.contains("VALID_ACCUMULATION"));
    assert!(table.contains("POTENTIAL_FAKE_BID"));
    assert!(table.contains("POTENTIAL_FAKE_OFFER"));
    assert!(table.contains("INCOMPLETE_DATA"));
    assert!(table.contains("NEUTRAL"));

    // Deterministic ascending stock-code ordering.
    assert_eq!(table_stock_codes(&table), LABEL_WATCHLIST.to_vec());

    // Re-running the same query renders byte-identical output.
    let again = analytics::run(
        &cfg,
        AnalyzeMode::Hybrid3b,
        Some(TRADING_DATE),
        OutputFormat::Table,
    )
    .expect("analyze table again");
    assert_eq!(table, again);
}

#[test]
fn analyze_json_output_parses_and_matches_the_view() {
    let stage = AnalyticsStage::new();
    let _conn = seed_label_market(&stage);
    let cfg = stage.cfg(&LABEL_WATCHLIST, Mode::Hybrid3b);

    let json = analytics::run(
        &cfg,
        AnalyzeMode::Auto,
        Some(TRADING_DATE),
        OutputFormat::Json,
    )
    .expect("analyze json");
    assert!(json.ends_with('\n'));

    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON output");
    let rows = parsed.as_array().expect("JSON array");
    assert_eq!(rows.len(), LABEL_WATCHLIST.len());

    let codes: Vec<String> = rows
        .iter()
        .map(|row| {
            row["stock_code"]
                .as_str()
                .expect("stock_code string")
                .to_string()
        })
        .collect();
    assert_eq!(codes, LABEL_WATCHLIST.to_vec());

    let bbca = rows
        .iter()
        .find(|row| row["stock_code"] == "BBCA")
        .expect("BBCA row");
    assert_eq!(bbca["date_key"].as_i64(), Some(i64::from(TRADING_DATE_KEY)));
    assert_eq!(bbca["full_date"].as_str(), Some("2026-11-17"));
    assert_eq!(bbca["label"].as_str(), Some("VALID_ACCUMULATION"));
    assert_eq!(bbca["snapshot_slots"].as_i64(), Some(3));
    assert_eq!(bbca["bid_dominant_slots"].as_i64(), Some(2));
    assert_eq!(bbca["offer_dominant_slots"].as_i64(), Some(0));
    assert_eq!(bbca["bid_offer_ratio_pre_open"].as_f64(), Some(10.0));
    assert_eq!(bbca["top3_net_buy"].as_f64(), Some(1000.0));
    assert_eq!(bbca["top3_net_sell"].as_f64(), Some(100.0));
    assert_eq!(bbca["net_foreign_flow"].as_f64(), Some(400.0));
    assert_eq!(bbca["close_price"].as_f64(), Some(1050.0));
    assert_eq!(bbca["previous_price"].as_f64(), Some(1000.0));
    assert_eq!(bbca["stock_name"].as_str(), Some("Bank Central Asia"));

    let fake_bid = rows
        .iter()
        .find(|row| row["stock_code"] == "BBRI")
        .expect("BBRI row");
    assert_eq!(fake_bid["label"].as_str(), Some("POTENTIAL_FAKE_BID"));

    // Same query twice -> identical bytes (deterministic serialization).
    let again = analytics::run(
        &cfg,
        AnalyzeMode::Hybrid3b,
        Some(TRADING_DATE),
        OutputFormat::Json,
    )
    .expect("analyze json again");
    assert_eq!(json, again);
}

#[test]
fn analyze_fallback_mode_renders_table_and_json() {
    let stage = AnalyticsStage::new();
    let _conn = seed_fallback_market(&stage);
    let cfg = stage.cfg(&["BBCA", "BBRI", "TLKM"], Mode::Fallback3a);

    let table = analytics::run(
        &cfg,
        AnalyzeMode::Auto,
        Some(TRADING_DATE),
        OutputFormat::Table,
    )
    .expect("analyze 3A table");
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 2 + 3);
    assert!(lines[0].contains("BidOfferPressureRatio"));
    assert!(lines[0].contains("MarketTopBrokerIDFirm"));
    assert!(lines[0].contains("MarketTopBrokerSharePct"));
    assert!(table.contains("YP"));

    let json = analytics::run(
        &cfg,
        AnalyzeMode::Fallback3a,
        Some(TRADING_DATE),
        OutputFormat::Json,
    )
    .expect("analyze 3A json");
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON output");
    let rows = parsed.as_array().expect("JSON array");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["stock_code"].as_str(), Some("BBCA"));
    assert_eq!(rows[0]["bid_offer_pressure_ratio"].as_f64(), Some(4.0));
    assert_eq!(rows[0]["market_top_broker_id_firm"].as_str(), Some("YP"));
    assert_eq!(
        rows[0]["market_top_broker_firm_name"].as_str(),
        Some("YP Securities")
    );
    assert_eq!(rows[0]["market_broker_count"].as_i64(), Some(3));
    assert_eq!(
        rows[0]["market_top_broker_total_value"].as_f64(),
        Some(600_000.0)
    );
    assert_eq!(rows[0]["market_total_value"].as_f64(), Some(1_000_000.0));
    assert_eq!(rows[0]["market_top_broker_share_pct"].as_f64(), Some(60.0));
    assert_eq!(rows[0]["net_foreign_flow"].as_f64(), Some(300.0));

    let bbri = rows
        .iter()
        .find(|row| row["stock_code"] == "BBRI")
        .expect("BBRI row");
    assert_eq!(bbri["bid_offer_pressure_ratio"].as_f64(), Some(999999.0));
    let tlkm = rows
        .iter()
        .find(|row| row["stock_code"] == "TLKM")
        .expect("TLKM row");
    assert!(tlkm["bid_offer_pressure_ratio"].is_null());
}

#[test]
fn analyze_empty_date_is_not_an_error() {
    // A brand-new warehouse with no loaded date at all: `run` must create the
    // schema + views, then print a valid empty result.
    let stage = AnalyticsStage::new();
    let cfg = stage.cfg(&["BBCA"], Mode::Hybrid3b);

    let table = analytics::run(
        &cfg,
        AnalyzeMode::Auto,
        Some(UNLOADED_DATE),
        OutputFormat::Table,
    )
    .expect("empty 3B table");
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 2, "header + separator, no rows: {table:?}");
    assert!(lines[0].contains("DateKey"));
    assert!(lines[0].contains("StockCode"));
    assert!(table.ends_with('\n'));

    let json = analytics::run(
        &cfg,
        AnalyzeMode::Hybrid3b,
        Some(UNLOADED_DATE),
        OutputFormat::Json,
    )
    .expect("empty 3B json");
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid empty JSON");
    assert_eq!(parsed.as_array().map(Vec::len), Some(0));
    assert_eq!(json.trim(), "[]");

    // The fallback view behaves the same on an empty warehouse.
    let fallback_stage = AnalyticsStage::new();
    let fallback_cfg = fallback_stage.cfg(&["BBCA"], Mode::Fallback3a);
    let fallback_table = analytics::run(
        &fallback_cfg,
        AnalyzeMode::Auto,
        Some(UNLOADED_DATE),
        OutputFormat::Table,
    )
    .expect("empty 3A table");
    assert_eq!(fallback_table.lines().count(), 2);
    let fallback_json = analytics::run(
        &fallback_cfg,
        AnalyzeMode::Fallback3a,
        Some(UNLOADED_DATE),
        OutputFormat::Json,
    )
    .expect("empty 3A json");
    assert_eq!(fallback_json.trim(), "[]");
}

// ---------------------------------------------------------------------------
// analyze: mode resolution / view idempotency / error paths
// ---------------------------------------------------------------------------

#[test]
fn ensure_views_is_idempotent() {
    let stage = AnalyticsStage::new();
    let conn = seed_fallback_market(&stage);

    // Three more calls (same connection) leave the data untouched.
    for _ in 0..3 {
        analytics::ensure_views(&conn).expect("ensure_views is idempotent");
    }
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM vw_daily_market_3a"),
        3
    );
    assert_eq!(
        query_i64(&conn, "SELECT COUNT(*) FROM Fact_StockDailySummary"),
        3
    );

    // The views persist in the database file for a fresh connection.
    let reopened = warehouse::connect(&stage.db).expect("reopen warehouse");
    analytics::ensure_views(&reopened).expect("ensure_views on a reopened connection");
    assert_eq!(
        query_i64(&reopened, "SELECT COUNT(*) FROM vw_daily_anomaly_3b"),
        3
    );

    // `run` also calls ensure_views; two consecutive runs both succeed.
    let cfg = stage.cfg(&["BBCA", "BBRI", "TLKM"], Mode::Fallback3a);
    for _ in 0..2 {
        analytics::run(
            &cfg,
            AnalyzeMode::Fallback3a,
            Some(TRADING_DATE),
            OutputFormat::Table,
        )
        .expect("repeated analyze run");
    }
}

#[test]
fn analyze_mode_resolution_follows_config_and_state() {
    let stage = AnalyticsStage::new();

    // Auto follows the configured mode when no preflight verdict is persisted.
    let hybrid_cfg = stage.cfg(&["BBCA"], Mode::Hybrid3b);
    assert_eq!(
        AnalyzeMode::Auto.resolve(&hybrid_cfg).expect("auto 3b"),
        Mode::Hybrid3b
    );
    let fallback_cfg = stage.cfg(&["BBCA"], Mode::Fallback3a);
    assert_eq!(
        AnalyzeMode::Auto.resolve(&fallback_cfg).expect("auto 3a"),
        Mode::Fallback3a
    );

    // Explicit selectors always win over the configured mode.
    assert_eq!(
        AnalyzeMode::Fallback3a
            .resolve(&hybrid_cfg)
            .expect("explicit 3a"),
        Mode::Fallback3a
    );
    assert_eq!(
        AnalyzeMode::Hybrid3b
            .resolve(&fallback_cfg)
            .expect("explicit 3b"),
        Mode::Hybrid3b
    );

    // A persisted preflight verdict overrides the configured default.
    config::save_pipeline_state(
        &hybrid_cfg.state_path(),
        &PipelineState {
            mode: Mode::Fallback3a,
            verified_at_wib: Some("2026-11-22T09:41:05+07:00".to_string()),
            detail: serde_json::json!({"probe": "s2", "status": 401}),
        },
    )
    .expect("persist pipeline state");
    assert_eq!(
        AnalyzeMode::Auto
            .resolve(&hybrid_cfg)
            .expect("auto with state"),
        Mode::Fallback3a
    );

    // Unverified (no verdict, default mode) is refused with an actionable error.
    let unverified_stage = AnalyticsStage::new();
    let unverified_cfg = unverified_stage.cfg(&["BBCA"], Mode::Unverified);
    let error = AnalyzeMode::Auto
        .resolve(&unverified_cfg)
        .expect_err("unverified auto mode must be refused");
    let message = format!("{error:#}");
    assert!(
        message.contains("broksum-rs preflight"),
        "error must tell the operator to run preflight: {message}"
    );
    assert!(
        message.contains("unverified"),
        "error names the state: {message}"
    );

    // ... while an explicit mode still works before any verdict exists.
    assert_eq!(
        AnalyzeMode::Hybrid3b
            .resolve(&unverified_cfg)
            .expect("explicit 3b on unverified pipeline"),
        Mode::Hybrid3b
    );
}

#[test]
fn analyze_run_rejects_unverified_mode_and_bad_dates() {
    let stage = AnalyticsStage::new();
    let unverified_cfg = stage.cfg(&["BBCA"], Mode::Unverified);

    let error = analytics::run(
        &unverified_cfg,
        AnalyzeMode::Auto,
        Some(TRADING_DATE),
        OutputFormat::Table,
    )
    .expect_err("auto mode on an unverified pipeline must fail");
    assert!(format!("{error:#}").contains("broksum-rs preflight"));

    let bad_date = analytics::run(
        &unverified_cfg,
        AnalyzeMode::Hybrid3b,
        Some("17-11-2026"),
        OutputFormat::Table,
    )
    .expect_err("malformed date must fail");
    let message = format!("{bad_date:#}");
    assert!(
        message.contains("invalid date"),
        "unexpected error: {message}"
    );
    assert!(message.contains("YYYYMMDD"), "unexpected error: {message}");

    // A valid explicit mode + date on an empty warehouse succeeds.
    let output = analytics::run(
        &unverified_cfg,
        AnalyzeMode::Fallback3a,
        Some(TRADING_DATE),
        OutputFormat::Json,
    )
    .expect("explicit 3a on an empty warehouse");
    assert_eq!(output.trim(), "[]");
}
