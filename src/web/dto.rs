//! Data Transfer Objects (DTOs) for `/api/v1/*` JSON responses.

use std::collections::BTreeMap;

use serde::Serialize;

/// Sentinel threshold matching `sql/20_analytics_3b.sql` and `sql/21_analytics_3a.sql`.
const INFINITE_SENTINEL: f64 = 999_998.5;

/// Structured ratio field preventing sentinel `999999.0` from distorting charts.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RatioValue {
    pub value: Option<f64>,
    pub is_infinite_bid: bool,
    pub display: String,
}

impl RatioValue {
    pub fn from_raw(raw: Option<f64>) -> Self {
        match raw {
            Some(v) if v >= INFINITE_SENTINEL || !v.is_finite() => RatioValue {
                value: None,
                is_infinite_bid: true,
                display: "∞ (Offer 0)".to_string(),
            },
            Some(v) => RatioValue {
                value: Some((v * 100.0).round() / 100.0),
                is_infinite_bid: false,
                display: format!("{v:.2}x"),
            },
            None => RatioValue {
                value: None,
                is_infinite_bid: false,
                display: "N/A".to_string(),
            },
        }
    }
}

/// Format an integer/lot number with `.` thousands separator for Indonesian copy.
fn fmt_lot(v: f64) -> String {
    let n = v.round() as i64;
    let abs = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (idx, ch) in abs.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if n < 0 {
        format!("-{formatted}")
    } else {
        formatted
    }
}

/// Deterministic Indonesian plain-language summary matching Spec Section 5.2.
pub fn plain_language_summary(
    label: &str,
    bid_dominant_slots: i64,
    offer_dominant_slots: i64,
    snapshot_slots: i64,
    broker_rows: i64,
    top3_net_buy: f64,
    top3_net_sell: f64,
) -> String {
    match label {
        "VALID_ACCUMULATION" => format!(
            "Antrean beli (Bid) dominan di {bid_dominant_slots}/3 sesi intraday, selaras dengan Top-3 broker yang akumulasi bersih (+{} lot vs -{} lot) dan harga tutup menguat/stabil.",
            fmt_lot(top3_net_buy),
            fmt_lot(top3_net_sell)
        ),
        "POTENTIAL_FAKE_BID" => format!(
            "Antrean beli (Bid) sempat menebal di {bid_dominant_slots}/3 sesi, tetapi realisasi menunjukkan distribusi Top-3 broker atau harga tutup melemah—indikasi potensi fake bid."
        ),
        "POTENTIAL_FAKE_OFFER" => format!(
            "Antrean jual (Offer) sempat menekan di {offer_dominant_slots}/3 sesi, namun Top-3 broker justru mencatat akumulasi bersih lebih besar (+{} lot vs -{} lot)—indikasi potensi fake offer.",
            fmt_lot(top3_net_buy),
            fmt_lot(top3_net_sell)
        ),
        "INCOMPLETE_DATA" => format!(
            "Data belum lengkap untuk klasifikasi penuh ({snapshot_slots}/3 snapshot orderbook, {broker_rows} baris broker). Data tetap disimpan sesuai prinsip non-volatile."
        ),
        _ => "Data lengkap (3/3 sesi & broksum EOD), namun tidak ditemukan ketimpangan antrean maupun konsentrasi anomali yang melewati ambang batas.".to_string(),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct FreshnessInfo {
    pub date_key: Option<i32>,
    pub last_captured_wib: Option<String>,
    pub slots_present: usize,
    pub slots_total: usize,
    pub source: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MetaResponse {
    pub mode: String,
    pub warehouse_ready: bool,
    pub latest_trading_date: Option<i32>,
    pub latest_trading_full_date: Option<String>,
    pub watchlist: Vec<String>,
    pub freshness: FreshnessInfo,
}

#[derive(Clone, Debug, Serialize)]
pub struct DateItem {
    pub date_key: i32,
    pub full_date: String,
    pub day_of_week: String,
    pub is_trading_day: bool,
    pub has_s1: bool,
    pub has_s2: bool,
    pub has_s3: bool,
    pub has_s4: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct DatesResponse {
    pub dates: Vec<DateItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WatchlistAnomaly3bItem {
    pub date_key: i32,
    pub full_date: Option<String>,
    pub stock_code: String,
    pub stock_name: Option<String>,
    pub label: String,
    pub plain_summary: String,
    pub bid_offer_ratio_pre_open: RatioValue,
    pub bid_offer_ratio_mid_day: RatioValue,
    pub bid_offer_ratio_pre_close: RatioValue,
    pub bid_dominant_slots: i64,
    pub offer_dominant_slots: i64,
    pub snapshot_slots: i64,
    pub top3_net_buy: f64,
    pub top3_net_sell: f64,
    pub top3_net_diff: f64,
    pub net_foreign_flow: Option<f64>,
    pub close_price: Option<f64>,
    pub previous_price: Option<f64>,
    pub change_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WatchlistMarket3aItem {
    pub date_key: i32,
    pub full_date: Option<String>,
    pub stock_code: String,
    pub stock_name: Option<String>,
    pub close_price: Option<f64>,
    pub previous_price: Option<f64>,
    pub change_pct: Option<f64>,
    pub best_bid_volume_lot: Option<f64>,
    pub best_offer_volume_lot: Option<f64>,
    pub bid_offer_pressure_ratio: RatioValue,
    pub net_foreign_flow: Option<f64>,
    pub non_regular_volume_lot: Option<f64>,
    pub market_top_broker_id_firm: Option<String>,
    pub market_top_broker_firm_name: Option<String>,
    pub market_top_broker_share_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Summary3a {
    pub bid_dominant_count: usize,
    pub offer_dominant_count: usize,
    pub net_foreign_total: f64,
    pub market_top_broker_id_firm: Option<String>,
    pub market_top_broker_share_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "mode")]
pub enum WatchlistAnomaliesResponse {
    #[serde(rename = "hybrid_3b")]
    Hybrid3b {
        date_key: i32,
        is_trading_day: bool,
        rows_3b: Vec<WatchlistAnomaly3bItem>,
        label_counts: BTreeMap<String, usize>,
        net_foreign_total: f64,
        default_stock: String,
    },
    #[serde(rename = "fallback_3a")]
    Fallback3a {
        date_key: i32,
        is_trading_day: bool,
        rows_3a: Vec<WatchlistMarket3aItem>,
        summary_3a: Summary3a,
        default_stock: String,
    },
    #[serde(rename = "unverified")]
    Unverified {
        date_key: Option<i32>,
        is_trading_day: bool,
        rows: Vec<()>,
        notice: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct StockHeader {
    pub stock_code: String,
    pub stock_name: Option<String>,
    pub is_watchlist: bool,
    pub date_key: i32,
    pub full_date: Option<String>,
    pub is_trading_day: bool,
    pub previous_price: Option<f64>,
    pub open_price: Option<f64>,
    pub high_price: Option<f64>,
    pub low_price: Option<f64>,
    pub close_price: Option<f64>,
    pub change: Option<f64>,
    pub change_pct: Option<f64>,
    pub foreign_buy_lot: Option<f64>,
    pub foreign_sell_lot: Option<f64>,
    pub net_foreign_flow: Option<f64>,
    pub non_regular_volume_lot: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Overview3bDetail {
    pub label: String,
    pub plain_summary: String,
    pub bid_offer_ratio_pre_open: RatioValue,
    pub bid_offer_ratio_mid_day: RatioValue,
    pub bid_offer_ratio_pre_close: RatioValue,
    pub bid_dominant_slots: i64,
    pub offer_dominant_slots: i64,
    pub snapshot_slots: i64,
    pub top3_net_buy: f64,
    pub top3_net_sell: f64,
    pub top3_net_diff: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Overview3aDetail {
    pub best_bid: Option<f64>,
    pub best_bid_volume_lot: Option<f64>,
    pub best_offer: Option<f64>,
    pub best_offer_volume_lot: Option<f64>,
    pub bid_offer_pressure_ratio: RatioValue,
    pub market_top_broker_id_firm: Option<String>,
    pub market_top_broker_firm_name: Option<String>,
    pub market_top_broker_total_value: f64,
    pub market_broker_count: i64,
    pub market_total_value: f64,
    pub market_top_broker_share_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "mode")]
pub enum StockOverviewResponse {
    #[serde(rename = "hybrid_3b")]
    Hybrid3b {
        header: StockHeader,
        detail_3b: Option<Overview3bDetail>,
        detail_3a: Option<Overview3aDetail>,
    },
    #[serde(rename = "fallback_3a")]
    Fallback3a {
        header: StockHeader,
        detail_3a: Option<Overview3aDetail>,
    },
    #[serde(rename = "unverified")]
    Unverified {
        header: StockHeader,
        notice: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct OrderbookSlotSummary {
    pub slot_name: String,
    pub bid_volume_lot: f64,
    pub offer_volume_lot: f64,
    pub ratio: RatioValue,
    pub is_bid_dominant: bool,
    pub is_offer_dominant: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct OrderbookLevelItem {
    pub price_level: i32,
    pub bid_price: Option<f64>,
    pub bid_volume_lot: Option<f64>,
    pub offer_price: Option<f64>,
    pub offer_volume_lot: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StockOrderbookResponse {
    pub stock_code: String,
    pub date_key: i32,
    pub slot: String,
    pub captured_at_wib: Option<String>,
    pub total_levels: usize,
    pub slot_ratios: Vec<OrderbookSlotSummary>,
    pub levels: Vec<OrderbookLevelItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StockBrokerItem {
    pub id_firm: String,
    pub firm_name: Option<String>,
    pub display_name: String,
    pub buy_volume_lot: f64,
    pub buy_value: f64,
    pub buy_avg_price: Option<f64>,
    pub sell_volume_lot: f64,
    pub sell_value: f64,
    pub sell_avg_price: Option<f64>,
    pub net_volume_lot: f64,
    pub net_value: f64,
    pub avg_price: Option<f64>,
    pub avg_vs_close_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StockBrokersResponse {
    pub stock_code: String,
    pub date_key: i32,
    pub close_price: Option<f64>,
    pub total_brokers: usize,
    pub top3_net_buy: f64,
    pub top3_net_sell: f64,
    pub top3_net_diff: f64,
    pub top_buyers: Vec<StockBrokerItem>,
    pub top_sellers: Vec<StockBrokerItem>,
    pub rows: Vec<StockBrokerItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StockHistoryPoint {
    pub date_key: i32,
    pub full_date: String,
    pub close_price: Option<f64>,
    pub previous_price: Option<f64>,
    pub net_foreign_flow: Option<f64>,
    pub top3_net_buy: Option<f64>,
    pub top3_net_sell: Option<f64>,
    pub top3_net_diff: Option<f64>,
    pub label: Option<String>,
    pub bid_offer_pressure_ratio: Option<RatioValue>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StockHistoryResponse {
    pub stock_code: String,
    pub mode: String,
    pub points: Vec<StockHistoryPoint>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MarketStockItem {
    pub stock_code: String,
    pub stock_name: Option<String>,
    pub is_watchlist: bool,
    pub close_price: Option<f64>,
    pub previous_price: Option<f64>,
    pub change_pct: Option<f64>,
    pub best_bid: Option<f64>,
    pub best_offer: Option<f64>,
    pub bid_offer_pressure_ratio: RatioValue,
    pub net_foreign_flow: Option<f64>,
    pub non_regular_volume_lot: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ForeignMoverItem {
    pub stock_code: String,
    pub stock_name: Option<String>,
    pub net_foreign_flow: f64,
    pub close_price: Option<f64>,
    pub change_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MarketStocksResponse {
    pub date_key: i32,
    pub is_trading_day: bool,
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
    pub top_foreign_buy: Vec<ForeignMoverItem>,
    pub top_foreign_sell: Vec<ForeignMoverItem>,
    pub rows: Vec<MarketStockItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MarketBrokerItem {
    pub id_firm: String,
    pub firm_name: Option<String>,
    pub display_name: String,
    pub total_volume_lot: f64,
    pub total_value: f64,
    pub total_frequency: i64,
    pub market_share_pct: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MarketBrokersResponse {
    pub date_key: i32,
    pub is_trading_day: bool,
    pub market_total_value: f64,
    pub market_total_volume_lot: f64,
    pub market_total_frequency: i64,
    pub market_broker_count: usize,
    pub top1_share_pct: f64,
    pub top5_share_pct: f64,
    pub top10_share_pct: f64,
    pub rows: Vec<MarketBrokerItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PipelineStatusDto {
    pub mode: String,
    pub verified_at_wib: Option<String>,
    pub orderbook_depth_levels: Option<u64>,
    pub s1_status: Option<u64>,
    pub s2_status: Option<u64>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct QuotaStatusDto {
    pub month_key: String,
    pub used_hits: u64,
    pub operational_cap: i64,
    pub free_tier_ceiling: i64,
    pub remaining_hits: i64,
    pub pct_used: f64,
    pub estimated_trading_days_left: f64,
    pub hits_per_trading_day: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct TableCountDto {
    pub table_name: String,
    pub category: String,
    pub row_count: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SlotMatrixRowDto {
    pub date_key: i32,
    pub full_date: String,
    pub day_of_week: String,
    pub is_trading_day: bool,
    pub pre_open: String,
    pub mid_day: String,
    pub pre_close: String,
    pub eod_broksum: String,
    pub eod_idx: String,
    pub source: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct HealthWarehouseResponse {
    pub warehouse_ready: bool,
    pub db_path: String,
    pub db_size_bytes: u64,
    pub pipeline: PipelineStatusDto,
    pub quota: QuotaStatusDto,
    pub table_counts: Vec<TableCountDto>,
    pub slot_matrix: Vec<SlotMatrixRowDto>,
}
