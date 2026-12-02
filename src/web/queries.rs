//! Parameterized read-only DuckDB queries and local state readers for `/api/v1/*`.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use anyhow::Result;
use duckdb::{params, Connection};

use crate::config::{self, AppConfig, Mode, QuotaLedger, HITS_PER_STOCK_PER_DAY};
use crate::staging;
use crate::warehouse;
use crate::web::dto::*;

/// Resolve effective mode from `--mode` override or `pipeline_state.json`.
pub fn resolve_effective_mode(cfg: &AppConfig, mode_override: Option<Mode>) -> Mode {
    if let Some(m) = mode_override {
        return m;
    }
    cfg.effective_mode().unwrap_or(Mode::Unverified)
}

/// Resolve target `DateKey`: explicit `YYYYMMDD` if provided, else latest trading date
/// (falling back to latest `Dim_Date` row).
pub fn resolve_target_date(conn: &Connection, explicit: Option<i32>) -> Result<(i32, bool)> {
    if let Some(dk) = explicit {
        let is_trading: Option<bool> = conn
            .query_row(
                "SELECT IsTradingDay FROM Dim_Date WHERE DateKey = ?",
                params![dk],
                |r| r.get(0),
            )
            .ok();
        return Ok((dk, is_trading.unwrap_or(true)));
    }

    let latest_trading: Option<i32> = conn
        .query_row(
            "SELECT DateKey FROM Dim_Date WHERE COALESCE(IsTradingDay, TRUE) = TRUE ORDER BY DateKey DESC LIMIT 1",
            (),
            |r| r.get(0),
        )
        .ok();
    if let Some(dk) = latest_trading {
        return Ok((dk, true));
    }

    let latest_any: Option<(i32, Option<bool>)> = conn
        .query_row(
            "SELECT DateKey, IsTradingDay FROM Dim_Date ORDER BY DateKey DESC LIMIT 1",
            (),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    match latest_any {
        Some((dk, td)) => Ok((dk, td.unwrap_or(false))),
        None => Ok((0, false)),
    }
}

fn compute_change_pct(close: Option<f64>, prev: Option<f64>) -> Option<f64> {
    match (close, prev) {
        (Some(c), Some(p)) if p > 0.0 => Some(((c - p) / p * 10000.0).round() / 100.0),
        _ => None,
    }
}

/// Compute slot presence for a date from `_manifest.jsonl` first, falling back
/// to DuckDB fact tables when `_manifest.jsonl` is absent.
struct DateSlotPresence {
    has_s1: bool,
    has_s2: bool,
    has_s3: bool,
    has_s4: bool,
    pre_open: bool,
    mid_day: bool,
    pre_close: bool,
    eod_broksum: bool,
    eod_idx: bool,
    last_captured_wib: Option<String>,
    source: String,
}

fn inspect_date_slots(
    conn: &Connection,
    staging_dir: &Path,
    date_key: i32,
) -> DateSlotPresence {
    let dk_str = date_key.to_string();
    if let Ok(entries) = staging::read_manifest(staging_dir, &dk_str) {
        if !entries.is_empty() {
            let mut pre_open = false;
            let mut mid_day = false;
            let mut pre_close = false;
            let mut eod_broksum = false;
            let mut eod_idx = false;
            let mut latest_ts: Option<String> = None;

            for e in entries {
                match e.slot.as_str() {
                    "pre_open" => pre_open = true,
                    "mid_day" => mid_day = true,
                    "pre_close" => pre_close = true,
                    "eod_broksum" => eod_broksum = true,
                    "eod_idx" => eod_idx = true,
                    _ => {}
                }
                if latest_ts
                    .as_ref()
                    .map(|cur| e.captured_at_wib > *cur)
                    .unwrap_or(true)
                {
                    latest_ts = Some(e.captured_at_wib);
                }
            }
            return DateSlotPresence {
                has_s1: pre_open || mid_day || pre_close,
                has_s2: eod_broksum,
                has_s3: eod_idx,
                has_s4: eod_idx,
                pre_open,
                mid_day,
                pre_close,
                eod_broksum,
                eod_idx,
                last_captured_wib: latest_ts,
                source: "manifest".to_string(),
            };
        }
    }

    // Fallback to DuckDB fact tables
    let mut slots: HashSet<i32> = HashSet::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT DISTINCT TimeSlotKey FROM Fact_OrderbookSnapshot WHERE DateKey = ?")
    {
        if let Ok(rows) = stmt.query_map(params![date_key], |r| r.get::<_, i32>(0)) {
            for s in rows.flatten() {
                slots.insert(s);
            }
        }
    }
    let pre_open = slots.contains(&1);
    let mid_day = slots.contains(&2);
    let pre_close = slots.contains(&3);

    let s2_cnt: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM Fact_StockBrokerSummary WHERE DateKey = ?",
            params![date_key],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let s3_cnt: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM Fact_StockDailySummary WHERE DateKey = ?",
            params![date_key],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let s4_cnt: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM Fact_MarketBrokerSummary WHERE DateKey = ?",
            params![date_key],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let max_ts: Option<String> = conn
        .query_row(
            "SELECT CAST(MAX(CapturedAtWIB) AS VARCHAR) FROM Fact_OrderbookSnapshot WHERE DateKey = ?",
            params![date_key],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    DateSlotPresence {
        has_s1: pre_open || mid_day || pre_close,
        has_s2: s2_cnt > 0,
        has_s3: s3_cnt > 0,
        has_s4: s4_cnt > 0,
        pre_open,
        mid_day,
        pre_close,
        eod_broksum: s2_cnt > 0,
        eod_idx: s3_cnt > 0 || s4_cnt > 0,
        last_captured_wib: max_ts,
        source: "duckdb_fallback".to_string(),
    }
}

pub fn query_meta(
    conn: &Connection,
    cfg: &AppConfig,
    mode: Mode,
) -> Result<MetaResponse> {
    let latest: Option<(i32, Option<String>)> = conn
        .query_row(
            "SELECT DateKey, CAST(FullDate AS VARCHAR) FROM Dim_Date \
             WHERE COALESCE(IsTradingDay, TRUE) = TRUE ORDER BY DateKey DESC LIMIT 1",
            (),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();

    let (latest_dk, latest_full) = match latest {
        Some((dk, fd)) => (Some(dk), fd),
        None => (None, None),
    };

    let mut wl_stmt = conn.prepare(
        "SELECT StockCode FROM Dim_Stock WHERE COALESCE(IsWatchlist, FALSE) = TRUE ORDER BY StockCode",
    )?;
    let mut watchlist: Vec<String> = wl_stmt
        .query_map((), |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();
    if watchlist.is_empty() {
        watchlist = cfg.watchlist.clone();
    }

    let freshness = if let Some(dk) = latest_dk {
        let p = inspect_date_slots(conn, &cfg.staging_dir, dk);
        let slots_total = if mode == Mode::Fallback3a { 2 } else { 5 };
        let slots_present = if mode == Mode::Fallback3a {
            usize::from(p.has_s3) + usize::from(p.has_s4)
        } else {
            usize::from(p.pre_open)
                + usize::from(p.mid_day)
                + usize::from(p.pre_close)
                + usize::from(p.eod_broksum)
                + usize::from(p.eod_idx)
        };
        FreshnessInfo {
            date_key: Some(dk),
            last_captured_wib: p.last_captured_wib,
            slots_present,
            slots_total,
            source: p.source,
        }
    } else {
        FreshnessInfo {
            date_key: None,
            last_captured_wib: None,
            slots_present: 0,
            slots_total: if mode == Mode::Fallback3a { 2 } else { 5 },
            source: "empty".to_string(),
        }
    };

    Ok(MetaResponse {
        mode: mode.as_str().to_string(),
        warehouse_ready: true,
        latest_trading_date: latest_dk,
        latest_trading_full_date: latest_full,
        watchlist,
        freshness,
    })
}

pub fn query_dates(conn: &Connection, cfg: &AppConfig, limit: usize) -> Result<DatesResponse> {
    let lim = limit.clamp(1, 365) as i64;
    let mut stmt = conn.prepare(
        "SELECT DateKey, CAST(FullDate AS VARCHAR), COALESCE(DayOfWeek, ''), COALESCE(IsTradingDay, TRUE) \
         FROM Dim_Date ORDER BY DateKey DESC LIMIT ?",
    )?;
    let rows = stmt.query_map(params![lim], |r| {
        Ok((
            r.get::<_, i32>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, bool>(3)?,
        ))
    })?;

    let mut dates = Vec::new();
    for item in rows {
        let (date_key, full_date, day_of_week, is_trading_day) = item?;
        let p = inspect_date_slots(conn, &cfg.staging_dir, date_key);
        dates.push(DateItem {
            date_key,
            full_date: full_date.unwrap_or_else(|| date_key.to_string()),
            day_of_week,
            is_trading_day,
            has_s1: p.has_s1,
            has_s2: p.has_s2,
            has_s3: p.has_s3,
            has_s4: p.has_s4,
        });
    }
    Ok(DatesResponse { dates })
}

pub fn query_watchlist_anomalies(
    conn: &Connection,
    mode: Mode,
    explicit_date: Option<i32>,
) -> Result<WatchlistAnomaliesResponse> {
    let (date_key, is_trading_day) = resolve_target_date(conn, explicit_date)?;
    if mode == Mode::Unverified {
        return Ok(WatchlistAnomaliesResponse::Unverified {
            date_key: if date_key > 0 { Some(date_key) } else { None },
            is_trading_day,
            rows: Vec::new(),
            notice: "Pipeline belum diverifikasi — jalankan `broksum-rs preflight --env dev` atau buka server dengan `--mode 3b|3a` untuk inspeksi manual.".to_string(),
        });
    }

    if mode == Mode::Hybrid3b {
        let mut stmt = conn.prepare(
            "SELECT \
                 CAST(DateKey AS INTEGER), \
                 CAST(FullDate AS VARCHAR), \
                 StockCode, \
                 StockName, \
                 Label, \
                 CAST(BidOfferRatioPreOpen AS DOUBLE), \
                 CAST(BidOfferRatioMidDay AS DOUBLE), \
                 CAST(BidOfferRatioPreClose AS DOUBLE), \
                 CAST(BidDominantSlots AS BIGINT), \
                 CAST(OfferDominantSlots AS BIGINT), \
                 CAST(SnapshotSlots AS BIGINT), \
                 CAST(Top3NetBuy AS DOUBLE), \
                 CAST(Top3NetSell AS DOUBLE), \
                 CAST(BrokerRows AS BIGINT), \
                 CAST(NetForeignFlow AS DOUBLE), \
                 CAST(ClosePrice AS DOUBLE), \
                 CAST(PreviousPrice AS DOUBLE) \
             FROM vw_daily_anomaly_3b \
             WHERE DateKey = ? \
             ORDER BY StockCode",
        )?;

        let mut rows_3b = Vec::new();
        let mut label_counts: BTreeMap<String, usize> = BTreeMap::new();
        for lbl in [
            "VALID_ACCUMULATION",
            "POTENTIAL_FAKE_BID",
            "POTENTIAL_FAKE_OFFER",
            "INCOMPLETE_DATA",
            "NEUTRAL",
        ] {
            label_counts.insert(lbl.to_string(), 0);
        }
        let mut net_foreign_total = 0.0;

        let mapped = stmt.query_map(params![date_key], |r| {
            let label: String = r.get(4)?;
            let bid_dom: i64 = r.get(8)?;
            let offer_dom: i64 = r.get(9)?;
            let snap_slots: i64 = r.get(10)?;
            let top3_buy: f64 = r.get(11)?;
            let top3_sell: f64 = r.get(12)?;
            let broker_rows: i64 = r.get(13)?;
            let net_foreign: Option<f64> = r.get(14)?;
            let close_px: Option<f64> = r.get(15)?;
            let prev_px: Option<f64> = r.get(16)?;

            Ok(WatchlistAnomaly3bItem {
                date_key: r.get(0)?,
                full_date: r.get(1)?,
                stock_code: r.get(2)?,
                stock_name: r.get(3)?,
                plain_summary: plain_language_summary(
                    &label,
                    bid_dom,
                    offer_dom,
                    snap_slots,
                    broker_rows,
                    top3_buy,
                    top3_sell,
                ),
                label,
                bid_offer_ratio_pre_open: RatioValue::from_raw(r.get(5)?),
                bid_offer_ratio_mid_day: RatioValue::from_raw(r.get(6)?),
                bid_offer_ratio_pre_close: RatioValue::from_raw(r.get(7)?),
                bid_dominant_slots: bid_dom,
                offer_dominant_slots: offer_dom,
                snapshot_slots: snap_slots,
                top3_net_buy: top3_buy,
                top3_net_sell: top3_sell,
                top3_net_diff: top3_buy - top3_sell,
                net_foreign_flow: net_foreign,
                close_price: close_px,
                previous_price: prev_px,
                change_pct: compute_change_pct(close_px, prev_px),
            })
        })?;

        for row in mapped {
            let item = row?;
            *label_counts.entry(item.label.clone()).or_insert(0) += 1;
            net_foreign_total += item.net_foreign_flow.unwrap_or(0.0);
            rows_3b.push(item);
        }

        // Default stock: first non-neutral/non-incomplete anomaly, fallback BBCA
        let default_stock = rows_3b
            .iter()
            .find(|r| {
                matches!(
                    r.label.as_str(),
                    "POTENTIAL_FAKE_BID" | "POTENTIAL_FAKE_OFFER" | "VALID_ACCUMULATION"
                )
            })
            .or_else(|| rows_3b.iter().find(|r| r.stock_code == "BBCA"))
            .or_else(|| rows_3b.first())
            .map(|r| r.stock_code.clone())
            .unwrap_or_else(|| "BBCA".to_string());

        return Ok(WatchlistAnomaliesResponse::Hybrid3b {
            date_key,
            is_trading_day,
            rows_3b,
            label_counts,
            net_foreign_total,
            default_stock,
        });
    }

    // Fallback 3A (no synthetic anomaly labels!)
    let mut stmt = conn.prepare(
        "SELECT \
             CAST(v.DateKey AS INTEGER), \
             CAST(v.FullDate AS VARCHAR), \
             v.StockCode, \
             v.StockName, \
             CAST(v.ClosePrice AS DOUBLE), \
             CAST(v.PreviousPrice AS DOUBLE), \
             CAST(v.BestBidVolumeLot AS DOUBLE), \
             CAST(v.BestOfferVolumeLot AS DOUBLE), \
             CAST(v.BidOfferPressureRatio AS DOUBLE), \
             CAST(v.NetForeignFlow AS DOUBLE), \
             CAST(v.NonRegularVolumeLot AS DOUBLE), \
             v.MarketTopBrokerIDFirm, \
             v.MarketTopBrokerFirmName, \
             CAST(v.MarketTopBrokerSharePct AS DOUBLE) \
         FROM vw_daily_market_3a v \
         WHERE v.DateKey = ? \
           AND COALESCE(v.IsWatchlist, FALSE) = TRUE \
         ORDER BY v.StockCode",
    )?;
    let mut rows_3a = Vec::new();
    let mut bid_dominant_count = 0usize;
    let mut offer_dominant_count = 0usize;
    let mut net_foreign_total = 0.0;
    let mut top_firm: Option<String> = None;
    let mut top_share: Option<f64> = None;

    let mapped = stmt.query_map(params![date_key], |r| {
        let close_px: Option<f64> = r.get(4)?;
        let prev_px: Option<f64> = r.get(5)?;
        let raw_ratio: Option<f64> = r.get(8)?;
        let net_foreign: Option<f64> = r.get(9)?;
        Ok((
            raw_ratio,
            WatchlistMarket3aItem {
                date_key: r.get(0)?,
                full_date: r.get(1)?,
                stock_code: r.get(2)?,
                stock_name: r.get(3)?,
                close_price: close_px,
                previous_price: prev_px,
                change_pct: compute_change_pct(close_px, prev_px),
                best_bid_volume_lot: r.get(6)?,
                best_offer_volume_lot: r.get(7)?,
                bid_offer_pressure_ratio: RatioValue::from_raw(raw_ratio),
                net_foreign_flow: net_foreign,
                non_regular_volume_lot: r.get(10)?,
                market_top_broker_id_firm: r.get(11)?,
                market_top_broker_firm_name: r.get(12)?,
                market_top_broker_share_pct: r.get(13)?,
            },
        ))
    })?;

    for row in mapped {
        let (raw_ratio, item) = row?;
        if let Some(rv) = raw_ratio {
            if rv >= 2.0 {
                bid_dominant_count += 1;
            } else if rv <= 0.5 {
                offer_dominant_count += 1;
            }
        }
        net_foreign_total += item.net_foreign_flow.unwrap_or(0.0);
        if top_firm.is_none() {
            top_firm = item.market_top_broker_id_firm.clone();
            top_share = item.market_top_broker_share_pct;
        }
        rows_3a.push(item);
    }

    let default_stock = rows_3a
        .iter()
        .max_by(|a, b| {
            a.net_foreign_flow
                .unwrap_or(0.0)
                .abs()
                .partial_cmp(&b.net_foreign_flow.unwrap_or(0.0).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|r| r.stock_code.clone())
        .unwrap_or_else(|| "BBCA".to_string());

    Ok(WatchlistAnomaliesResponse::Fallback3a {
        date_key,
        is_trading_day,
        rows_3a,
        summary_3a: Summary3a {
            bid_dominant_count,
            offer_dominant_count,
            net_foreign_total,
            market_top_broker_id_firm: top_firm,
            market_top_broker_share_pct: top_share,
        },
        default_stock,
    })
}

pub fn query_stock_overview(
    conn: &Connection,
    mode: Mode,
    code: &str,
    explicit_date: Option<i32>,
) -> Result<Option<StockOverviewResponse>> {
    let norm = code.trim().to_ascii_uppercase();
    let (date_key, is_trading_day) = resolve_target_date(conn, explicit_date)?;

    let stock_meta: Option<(i64, Option<String>, bool)> = conn
        .query_row(
            "SELECT StockKey, StockName, COALESCE(IsWatchlist, FALSE) FROM Dim_Stock WHERE StockCode = ?",
            params![norm],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let Some((stock_key, stock_name, is_watchlist)) = stock_meta else {
        return Ok(None);
    };

    let full_date: Option<String> = conn
        .query_row(
            "SELECT CAST(FullDate AS VARCHAR) FROM Dim_Date WHERE DateKey = ?",
            params![date_key],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let daily: Option<(
        Option<f64>,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        Option<f64>,
    )> = conn
        .query_row(
            "SELECT PreviousPrice, OpenPrice, HighPrice, LowPrice, ClosePrice, \
             ForeignBuyLot, ForeignSellLot, NonRegularVolumeLot \
             FROM Fact_StockDailySummary WHERE DateKey = ? AND StockKey = ? LIMIT 1",
            params![date_key, stock_key],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            },
        )
        .ok();

    let (prev, open, high, low, close, fbuy, fsell, nonreg) =
        daily.unwrap_or((None, None, None, None, None, None, None, None));
    let net_foreign = match (fbuy, fsell) {
        (Some(b), Some(s)) => Some(b - s),
        _ => None,
    };
    let change = match (close, prev) {
        (Some(c), Some(p)) => Some(c - p),
        _ => None,
    };

    let header = StockHeader {
        stock_code: norm.clone(),
        stock_name,
        is_watchlist,
        date_key,
        full_date,
        is_trading_day,
        previous_price: prev,
        open_price: open,
        high_price: high,
        low_price: low,
        close_price: close,
        change,
        change_pct: compute_change_pct(close, prev),
        foreign_buy_lot: fbuy,
        foreign_sell_lot: fsell,
        net_foreign_flow: net_foreign,
        non_regular_volume_lot: nonreg,
    };

    if mode == Mode::Unverified {
        return Ok(Some(StockOverviewResponse::Unverified {
            header,
            notice: "Pipeline belum diverifikasi — jalankan `broksum-rs preflight --env dev` atau buka server dengan `--mode 3b|3a`.".to_string(),
        }));
    }

    let detail_3a: Option<Overview3aDetail> = conn
        .query_row(
            "SELECT BestBid, BestBidVolumeLot, BestOffer, BestOfferVolumeLot, \
             BidOfferPressureRatio, MarketTopBrokerIDFirm, MarketTopBrokerFirmName, \
             MarketTopBrokerTotalValue, MarketBrokerCount, MarketTotalValue, MarketTopBrokerSharePct \
             FROM vw_daily_market_3a WHERE DateKey = ? AND StockCode = ? LIMIT 1",
            params![date_key, norm],
            |r| {
                Ok(Overview3aDetail {
                    best_bid: r.get(0)?,
                    best_bid_volume_lot: r.get(1)?,
                    best_offer: r.get(2)?,
                    best_offer_volume_lot: r.get(3)?,
                    bid_offer_pressure_ratio: RatioValue::from_raw(r.get(4)?),
                    market_top_broker_id_firm: r.get(5)?,
                    market_top_broker_firm_name: r.get(6)?,
                    market_top_broker_total_value: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                    market_broker_count: r.get::<_, Option<i64>>(8)?.unwrap_or(0),
                    market_total_value: r.get::<_, Option<f64>>(9)?.unwrap_or(0.0),
                    market_top_broker_share_pct: r.get(10)?,
                })
            },
        )
        .ok();

    if mode == Mode::Fallback3a {
        return Ok(Some(StockOverviewResponse::Fallback3a { header, detail_3a }));
    }

    let detail_3b: Option<Overview3bDetail> = conn
        .query_row(
            "SELECT Label, BidOfferRatioPreOpen, BidOfferRatioMidDay, BidOfferRatioPreClose, \
             BidDominantSlots, OfferDominantSlots, SnapshotSlots, Top3NetBuy, Top3NetSell, BrokerRows \
             FROM vw_daily_anomaly_3b WHERE DateKey = ? AND StockCode = ? LIMIT 1",
            params![date_key, norm],
            |r| {
                let label: String = r.get(0)?;
                let bid_dom: i64 = r.get(4)?;
                let offer_dom: i64 = r.get(5)?;
                let snap_slots: i64 = r.get(6)?;
                let t3b: f64 = r.get(7)?;
                let t3s: f64 = r.get(8)?;
                let brows: i64 = r.get(9)?;
                Ok(Overview3bDetail {
                    plain_summary: plain_language_summary(
                        &label, bid_dom, offer_dom, snap_slots, brows, t3b, t3s,
                    ),
                    label,
                    bid_offer_ratio_pre_open: RatioValue::from_raw(r.get(1)?),
                    bid_offer_ratio_mid_day: RatioValue::from_raw(r.get(2)?),
                    bid_offer_ratio_pre_close: RatioValue::from_raw(r.get(3)?),
                    bid_dominant_slots: bid_dom,
                    offer_dominant_slots: offer_dom,
                    snapshot_slots: snap_slots,
                    top3_net_buy: t3b,
                    top3_net_sell: t3s,
                    top3_net_diff: t3b - t3s,
                })
            },
        )
        .ok();

    Ok(Some(StockOverviewResponse::Hybrid3b {
        header,
        detail_3b,
        detail_3a,
    }))
}

pub fn query_stock_orderbook(
    conn: &Connection,
    code: &str,
    explicit_date: Option<i32>,
    slot: &str,
    levels_limit: usize,
) -> Result<StockOrderbookResponse> {
    let norm = code.trim().to_ascii_uppercase();
    let (date_key, _) = resolve_target_date(conn, explicit_date)?;
    let slot_norm = match slot.trim().to_ascii_uppercase().as_str() {
        "PRE_OPEN" | "PRE-OPEN" | "08:55" => "PRE_OPEN",
        "MID_DAY" | "MID-DAY" | "12:00" => "MID_DAY",
        _ => "PRE_CLOSE",
    };
    let slot_key: i32 = match slot_norm {
        "PRE_OPEN" => 1,
        "MID_DAY" => 2,
        _ => 3,
    };

    let mut ratio_stmt = conn.prepare(
        "SELECT SlotName, BidVolumeLot, OfferVolumeLot, BidOfferRatio, IsBidDominant, IsOfferDominant \
         FROM vw_orderbook_ratio_3b \
         WHERE DateKey = ? AND StockCode = ? \
         ORDER BY TimeSlotKey",
    )?;
    let slot_ratios: Vec<OrderbookSlotSummary> = ratio_stmt
        .query_map(params![date_key, norm], |r| {
            Ok(OrderbookSlotSummary {
                slot_name: r.get(0)?,
                bid_volume_lot: r.get::<_, Option<f64>>(1)?.unwrap_or(0.0),
                offer_volume_lot: r.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
                ratio: RatioValue::from_raw(r.get(3)?),
                is_bid_dominant: r.get::<_, Option<bool>>(4)?.unwrap_or(false),
                is_offer_dominant: r.get::<_, Option<bool>>(5)?.unwrap_or(false),
            })
        })?
        .filter_map(|r| r.ok())
        .collect();

    let lim = levels_limit.clamp(1, 100) as i64;
    let total_levels: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_Stock s ON s.StockKey = f.StockKey \
             WHERE f.DateKey = ? AND s.StockCode = ? AND f.TimeSlotKey = ?",
            params![date_key, norm, slot_key],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let captured_at_wib: Option<String> = conn
        .query_row(
            "SELECT CAST(MAX(f.CapturedAtWIB) AS VARCHAR) FROM Fact_OrderbookSnapshot f \
             JOIN Dim_Stock s ON s.StockKey = f.StockKey \
             WHERE f.DateKey = ? AND s.StockCode = ? AND f.TimeSlotKey = ?",
            params![date_key, norm, slot_key],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let mut lvl_stmt = conn.prepare(
        "SELECT f.PriceLevel, f.BidPrice, f.BidVolumeLot, f.OfferPrice, f.OfferVolumeLot \
         FROM Fact_OrderbookSnapshot f \
         JOIN Dim_Stock s ON s.StockKey = f.StockKey \
         WHERE f.DateKey = ? AND s.StockCode = ? AND f.TimeSlotKey = ? \
         ORDER BY f.PriceLevel ASC LIMIT ?",
    )?;
    let levels: Vec<OrderbookLevelItem> = lvl_stmt
        .query_map(params![date_key, norm, slot_key, lim], |r| {
            Ok(OrderbookLevelItem {
                price_level: r.get(0)?,
                bid_price: r.get(1)?,
                bid_volume_lot: r.get(2)?,
                offer_price: r.get(3)?,
                offer_volume_lot: r.get(4)?,
            })
        })?
        .filter_map(|r| r.ok())
        .collect();

    Ok(StockOrderbookResponse {
        stock_code: norm,
        date_key,
        slot: slot_norm.to_string(),
        captured_at_wib,
        total_levels: total_levels.max(0) as usize,
        slot_ratios,
        levels,
    })
}

pub fn query_stock_brokers(
    conn: &Connection,
    code: &str,
    explicit_date: Option<i32>,
    top_n: usize,
    sort_by: &str,
) -> Result<StockBrokersResponse> {
    let norm = code.trim().to_ascii_uppercase();
    let (date_key, _) = resolve_target_date(conn, explicit_date)?;

    let close_price: Option<f64> = conn
        .query_row(
            "SELECT f.ClosePrice FROM Fact_StockDailySummary f \
             JOIN Dim_Stock s ON s.StockKey = f.StockKey \
             WHERE f.DateKey = ? AND s.StockCode = ? LIMIT 1",
            params![date_key, norm],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let mut stmt = conn.prepare(
        "SELECT b.IDFirm, b.FirmName, \
                COALESCE(f.BuyVolumeLot, 0), COALESCE(f.BuyValue, 0), f.BuyAvgPrice, \
                COALESCE(f.SellVolumeLot, 0), COALESCE(f.SellValue, 0), f.SellAvgPrice, \
                COALESCE(f.NetVolumeLot, 0) \
         FROM Fact_StockBrokerSummary f \
         JOIN Dim_Stock s ON s.StockKey = f.StockKey \
         JOIN Dim_Broker b ON b.BrokerKey = f.BrokerKey \
         WHERE f.DateKey = ? AND s.StockCode = ?",
    )?;

    let mut all_rows: Vec<StockBrokerItem> = stmt
        .query_map(params![date_key, norm], |r| {
            let id_firm: String = r.get(0)?;
            let firm_name: Option<String> = r.get(1)?;
            let display_name = firm_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&id_firm)
                .to_string();
            let buy_lot: f64 = r.get(2)?;
            let buy_val: f64 = r.get(3)?;
            let buy_avg: Option<f64> = r.get(4)?;
            let sell_lot: f64 = r.get(5)?;
            let sell_val: f64 = r.get(6)?;
            let sell_avg: Option<f64> = r.get(7)?;
            let net_lot: f64 = r.get(8)?;
            let net_val = buy_val - sell_val;
            let avg_price = if net_lot >= 0.0 { buy_avg } else { sell_avg };
            let avg_vs_close_pct = match (avg_price, close_price) {
                (Some(a), Some(c)) if c > 0.0 => Some(((a - c) / c * 10000.0).round() / 100.0),
                _ => None,
            };
            Ok(StockBrokerItem {
                id_firm,
                firm_name,
                display_name,
                buy_volume_lot: buy_lot,
                buy_value: buy_val,
                buy_avg_price: buy_avg,
                sell_volume_lot: sell_lot,
                sell_value: sell_val,
                sell_avg_price: sell_avg,
                net_volume_lot: net_lot,
                net_value: net_val,
                avg_price,
                avg_vs_close_pct,
            })
        })?
        .filter_map(|r| r.ok())
        .collect();

    let total_brokers = all_rows.len();

    let mut buyers: Vec<StockBrokerItem> = all_rows
        .iter()
        .filter(|b| b.net_volume_lot > 0.0)
        .cloned()
        .collect();
    let mut sellers: Vec<StockBrokerItem> = all_rows
        .iter()
        .filter(|b| b.net_volume_lot < 0.0)
        .cloned()
        .collect();

    if sort_by == "net_value" {
        buyers.sort_by(|a, b| {
            b.net_value
                .partial_cmp(&a.net_value)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        sellers.sort_by(|a, b| {
            a.net_value
                .partial_cmp(&b.net_value)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        all_rows.sort_by(|a, b| {
            b.net_value
                .abs()
                .partial_cmp(&a.net_value.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    } else {
        buyers.sort_by(|a, b| {
            b.net_volume_lot
                .partial_cmp(&a.net_volume_lot)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.id_firm.cmp(&b.id_firm))
        });
        sellers.sort_by(|a, b| {
            a.net_volume_lot
                .partial_cmp(&b.net_volume_lot)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.id_firm.cmp(&b.id_firm))
        });
        all_rows.sort_by(|a, b| {
            b.net_volume_lot
                .abs()
                .partial_cmp(&a.net_volume_lot.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    let top3_net_buy: f64 = buyers.iter().take(3).map(|b| b.net_volume_lot).sum();
    let top3_net_sell: f64 = sellers.iter().take(3).map(|b| b.net_volume_lot.abs()).sum();
    let limit = top_n.clamp(1, 100);

    Ok(StockBrokersResponse {
        stock_code: norm,
        date_key,
        close_price,
        total_brokers,
        top3_net_buy,
        top3_net_sell,
        top3_net_diff: top3_net_buy - top3_net_sell,
        top_buyers: buyers.into_iter().take(limit).collect(),
        top_sellers: sellers.into_iter().take(limit).collect(),
        rows: all_rows.into_iter().take(limit).collect(),
    })
}

pub fn query_stock_history(
    conn: &Connection,
    mode: Mode,
    code: &str,
    end_date: Option<i32>,
    days: usize,
) -> Result<StockHistoryResponse> {
    let norm = code.trim().to_ascii_uppercase();
    let (resolved_end, _) = resolve_target_date(conn, end_date)?;
    let lim = days.clamp(1, 365) as i64;

    if mode == Mode::Hybrid3b {
        // Prefer 3B view for watchlist stocks, fallback to 3A view for non-watchlist stocks
        let is_wl: bool = conn
            .query_row(
                "SELECT COALESCE(IsWatchlist, FALSE) FROM Dim_Stock WHERE StockCode = ?",
                params![norm],
                |r| r.get(0),
            )
            .unwrap_or(false);

        if is_wl {
            let mut stmt = conn.prepare(
                "SELECT DateKey, CAST(FullDate AS VARCHAR), ClosePrice, PreviousPrice, \
                        NetForeignFlow, Top3NetBuy, Top3NetSell, Label \
                 FROM vw_daily_anomaly_3b \
                 WHERE StockCode = ? AND DateKey <= ? \
                 ORDER BY DateKey DESC LIMIT ?",
            )?;
            let mut points: Vec<StockHistoryPoint> = stmt
                .query_map(params![norm, resolved_end, lim], |r| {
                    let t3b: f64 = r.get(5)?;
                    let t3s: f64 = r.get(6)?;
                    Ok(StockHistoryPoint {
                        date_key: r.get(0)?,
                        full_date: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        close_price: r.get(2)?,
                        previous_price: r.get(3)?,
                        net_foreign_flow: r.get(4)?,
                        top3_net_buy: Some(t3b),
                        top3_net_sell: Some(t3s),
                        top3_net_diff: Some(t3b - t3s),
                        label: Some(r.get(7)?),
                        bid_offer_pressure_ratio: None,
                    })
                })?
                .filter_map(|r| r.ok())
                .collect();
            points.reverse();
            return Ok(StockHistoryResponse {
                stock_code: norm,
                mode: mode.as_str().to_string(),
                points,
            });
        }
    }

    let mut stmt = conn.prepare(
        "SELECT DateKey, CAST(FullDate AS VARCHAR), ClosePrice, PreviousPrice, \
                NetForeignFlow, BidOfferPressureRatio \
         FROM vw_daily_market_3a \
         WHERE StockCode = ? AND DateKey <= ? \
         ORDER BY DateKey DESC LIMIT ?",
    )?;
    let mut points: Vec<StockHistoryPoint> = stmt
        .query_map(params![norm, resolved_end, lim], |r| {
            Ok(StockHistoryPoint {
                date_key: r.get(0)?,
                full_date: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                close_price: r.get(2)?,
                previous_price: r.get(3)?,
                net_foreign_flow: r.get(4)?,
                top3_net_buy: None,
                top3_net_sell: None,
                top3_net_diff: None,
                label: None,
                bid_offer_pressure_ratio: Some(RatioValue::from_raw(r.get(5)?)),
            })
        })?
        .filter_map(|r| r.ok())
        .collect();
    points.reverse();

    Ok(StockHistoryResponse {
        stock_code: norm,
        mode: mode.as_str().to_string(),
        points,
    })
}

pub fn query_market_stocks(
    conn: &Connection,
    explicit_date: Option<i32>,
    q: Option<&str>,
    filter: &str,
    sort: &str,
    dir: &str,
    page: usize,
    page_size: usize,
) -> Result<MarketStocksResponse> {
    let (date_key, is_trading_day) = resolve_target_date(conn, explicit_date)?;

    let mut stmt = conn.prepare(
        "SELECT s.StockCode, s.StockName, COALESCE(s.IsWatchlist, FALSE), \
                f.ClosePrice, f.PreviousPrice, f.BestBid, f.BestOffer, \
                CASE \
                    WHEN COALESCE(f.BestOfferVolumeLot, 0) = 0 AND COALESCE(f.BestBidVolumeLot, 0) > 0 THEN 999999.0 \
                    WHEN COALESCE(f.BestOfferVolumeLot, 0) = 0 THEN NULL \
                    ELSE f.BestBidVolumeLot / f.BestOfferVolumeLot \
                END AS PressureRatio, \
                (COALESCE(f.ForeignBuyLot, 0) - COALESCE(f.ForeignSellLot, 0)) AS NetForeignFlow, \
                f.NonRegularVolumeLot \
         FROM Fact_StockDailySummary f \
         JOIN Dim_Stock s ON s.StockKey = f.StockKey \
         WHERE f.DateKey = ?",
    )?;

    let all: Vec<(Option<f64>, MarketStockItem)> = stmt
        .query_map(params![date_key], |r| {
            let close_px: Option<f64> = r.get(3)?;
            let prev_px: Option<f64> = r.get(4)?;
            let raw_ratio: Option<f64> = r.get(7)?;
            Ok((
                raw_ratio,
                MarketStockItem {
                    stock_code: r.get(0)?,
                    stock_name: r.get(1)?,
                    is_watchlist: r.get(2)?,
                    close_price: close_px,
                    previous_price: prev_px,
                    change_pct: compute_change_pct(close_px, prev_px),
                    best_bid: r.get(5)?,
                    best_offer: r.get(6)?,
                    bid_offer_pressure_ratio: RatioValue::from_raw(raw_ratio),
                    net_foreign_flow: r.get(8)?,
                    non_regular_volume_lot: r.get(9)?,
                },
            ))
        })?
        .filter_map(|r| r.ok())
        .collect();

    // Top-10 Foreign Net Buy & Sell across whole IDX market
    let mut buy_candidates: Vec<&MarketStockItem> = all
        .iter()
        .map(|(_, item)| item)
        .filter(|i| i.net_foreign_flow.unwrap_or(0.0) > 0.0)
        .collect();
    buy_candidates.sort_by(|a, b| {
        b.net_foreign_flow
            .unwrap_or(0.0)
            .partial_cmp(&a.net_foreign_flow.unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let top_foreign_buy: Vec<ForeignMoverItem> = buy_candidates
        .into_iter()
        .take(10)
        .map(|i| ForeignMoverItem {
            stock_code: i.stock_code.clone(),
            stock_name: i.stock_name.clone(),
            net_foreign_flow: i.net_foreign_flow.unwrap_or(0.0),
            close_price: i.close_price,
            change_pct: i.change_pct,
        })
        .collect();

    let mut sell_candidates: Vec<&MarketStockItem> = all
        .iter()
        .map(|(_, item)| item)
        .filter(|i| i.net_foreign_flow.unwrap_or(0.0) < 0.0)
        .collect();
    sell_candidates.sort_by(|a, b| {
        a.net_foreign_flow
            .unwrap_or(0.0)
            .partial_cmp(&b.net_foreign_flow.unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let top_foreign_sell: Vec<ForeignMoverItem> = sell_candidates
        .into_iter()
        .take(10)
        .map(|i| ForeignMoverItem {
            stock_code: i.stock_code.clone(),
            stock_name: i.stock_name.clone(),
            net_foreign_flow: i.net_foreign_flow.unwrap_or(0.0),
            close_price: i.close_price,
            change_pct: i.change_pct,
        })
        .collect();

    let query_lc = q.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let mut filtered: Vec<(Option<f64>, MarketStockItem)> = all
        .into_iter()
        .filter(|(_, item)| {
            if let Some(needle) = &query_lc {
                let code_hit = item.stock_code.to_ascii_lowercase().contains(needle);
                let name_hit = item
                    .stock_name
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains(needle);
                if !code_hit && !name_hit {
                    return false;
                }
            }
            match filter {
                "watchlist" => item.is_watchlist,
                "foreign_inflow" => item.net_foreign_flow.unwrap_or(0.0) > 0.0,
                "high_non_regular" => item.non_regular_volume_lot.unwrap_or(0.0) >= 1000.0,
                _ => true,
            }
        })
        .collect();

    let asc = dir.eq_ignore_ascii_case("asc");
    filtered.sort_by(|(ra, a), (rb, b)| {
        let ord = match sort {
            "stock_code" => a.stock_code.cmp(&b.stock_code),
            "close_price" => a
                .close_price
                .unwrap_or(0.0)
                .partial_cmp(&b.close_price.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal),
            "change_pct" => a
                .change_pct
                .unwrap_or(0.0)
                .partial_cmp(&b.change_pct.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal),
            "pressure" => ra
                .unwrap_or(-1.0)
                .partial_cmp(&rb.unwrap_or(-1.0))
                .unwrap_or(std::cmp::Ordering::Equal),
            "non_regular" => a
                .non_regular_volume_lot
                .unwrap_or(0.0)
                .partial_cmp(&b.non_regular_volume_lot.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal),
            _ => a
                .net_foreign_flow
                .unwrap_or(0.0)
                .partial_cmp(&b.net_foreign_flow.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal),
        };
        if asc { ord } else { ord.reverse() }
    });

    let total = filtered.len();
    let psize = page_size.clamp(1, 200);
    let page_num = page.max(1);
    let offset = (page_num - 1).saturating_mul(psize);
    let rows = filtered
        .into_iter()
        .skip(offset)
        .take(psize)
        .map(|(_, item)| item)
        .collect();

    Ok(MarketStocksResponse {
        date_key,
        is_trading_day,
        total,
        page: page_num,
        page_size: psize,
        top_foreign_buy,
        top_foreign_sell,
        rows,
    })
}

pub fn query_market_brokers(
    conn: &Connection,
    explicit_date: Option<i32>,
    q: Option<&str>,
    sort: &str,
    dir: &str,
) -> Result<MarketBrokersResponse> {
    let (date_key, is_trading_day) = resolve_target_date(conn, explicit_date)?;

    let mut stmt = conn.prepare(
        "SELECT b.IDFirm, b.FirmName, COALESCE(m.TotalVolumeLot, 0), COALESCE(m.TotalValue, 0), COALESCE(m.TotalFrequency, 0) \
         FROM Fact_MarketBrokerSummary m \
         JOIN Dim_Broker b ON b.BrokerKey = m.BrokerKey \
         WHERE m.DateKey = ?",
    )?;

    let raw_rows: Vec<(String, Option<String>, f64, f64, i64)> = stmt
        .query_map(params![date_key], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .filter_map(|r| r.ok())
        .collect();

    let market_total_value: f64 = raw_rows.iter().map(|r| r.3).sum();
    let market_total_volume_lot: f64 = raw_rows.iter().map(|r| r.2).sum();
    let market_total_frequency: i64 = raw_rows.iter().map(|r| r.4).sum();
    let market_broker_count = raw_rows.len();

    let mut all_items: Vec<MarketBrokerItem> = raw_rows
        .into_iter()
        .map(|(id_firm, firm_name, vol, val, freq)| {
            let display_name = firm_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&id_firm)
                .to_string();
            let market_share_pct = if market_total_value > 0.0 {
                (val / market_total_value * 10000.0).round() / 100.0
            } else {
                0.0
            };
            MarketBrokerItem {
                id_firm,
                firm_name,
                display_name,
                total_volume_lot: vol,
                total_value: val,
                total_frequency: freq,
                market_share_pct,
            }
        })
        .collect();

    // Concentration shares are always computed on value-sorted brokers
    all_items.sort_by(|a, b| {
        b.total_value
            .partial_cmp(&a.total_value)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let sum_top = |n: usize| -> f64 {
        if market_total_value <= 0.0 {
            return 0.0;
        }
        let s: f64 = all_items.iter().take(n).map(|b| b.total_value).sum();
        (s / market_total_value * 10000.0).round() / 100.0
    };
    let top1_share_pct = sum_top(1);
    let top5_share_pct = sum_top(5);
    let top10_share_pct = sum_top(10);

    let query_lc = q.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let mut rows: Vec<MarketBrokerItem> = all_items
        .into_iter()
        .filter(|b| {
            if let Some(needle) = &query_lc {
                return b.id_firm.to_ascii_lowercase().contains(needle)
                    || b.display_name.to_ascii_lowercase().contains(needle);
            }
            true
        })
        .collect();

    let asc = dir.eq_ignore_ascii_case("asc");
    rows.sort_by(|a, b| {
        let ord = match sort {
            "volume" => a
                .total_volume_lot
                .partial_cmp(&b.total_volume_lot)
                .unwrap_or(std::cmp::Ordering::Equal),
            "frequency" => a.total_frequency.cmp(&b.total_frequency),
            _ => a
                .total_value
                .partial_cmp(&b.total_value)
                .unwrap_or(std::cmp::Ordering::Equal),
        };
        if asc { ord } else { ord.reverse() }
    });

    Ok(MarketBrokersResponse {
        date_key,
        is_trading_day,
        market_total_value,
        market_total_volume_lot,
        market_total_frequency,
        market_broker_count,
        top1_share_pct,
        top5_share_pct,
        top10_share_pct,
        rows,
    })
}

pub fn read_pipeline_and_quota(cfg: &AppConfig, mode: Mode) -> (PipelineStatusDto, QuotaStatusDto) {
    let state = config::load_pipeline_state(&cfg.state_path())
        .ok()
        .flatten();
    let pipeline = match state {
        Some(st) => {
            let depth = st
                .detail
                .get("orderbook_depth_levels")
                .and_then(|v| v.as_u64());
            let statuses = st
                .detail
                .get("http_statuses")
                .and_then(|v| v.as_array());
            let s1_status = statuses.and_then(|a| a.first()).and_then(|v| v.as_u64());
            let s2_status = statuses.and_then(|a| a.get(1)).and_then(|v| v.as_u64());
            let reason = st
                .detail
                .get("reason")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            PipelineStatusDto {
                mode: mode.as_str().to_string(),
                verified_at_wib: st.verified_at_wib,
                orderbook_depth_levels: depth,
                s1_status,
                s2_status,
                reason,
            }
        }
        None => PipelineStatusDto {
            mode: mode.as_str().to_string(),
            verified_at_wib: None,
            orderbook_depth_levels: None,
            s1_status: None,
            s2_status: None,
            reason: Some("Belum ada warehouse/pipeline_state.json".to_string()),
        },
    };

    let month_key = config::current_month_key();
    let used_hits = QuotaLedger::open(&cfg.quota_state_path())
        .map(|l| l.hits_for_month(&month_key))
        .unwrap_or(0);
    let operational_cap = cfg.monthly_quota_limit;
    let free_tier_ceiling = 500_i64;
    let remaining_hits = (operational_cap - used_hits as i64).max(0);
    let pct_used = if operational_cap > 0 {
        ((used_hits as f64 / operational_cap as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let hits_per_day = (cfg.watchlist.len() as u64).saturating_mul(HITS_PER_STOCK_PER_DAY);
    let estimated_trading_days_left = if hits_per_day > 0 {
        ((remaining_hits as f64 / hits_per_day as f64) * 10.0).round() / 10.0
    } else {
        0.0
    };

    let quota = QuotaStatusDto {
        month_key,
        used_hits,
        operational_cap,
        free_tier_ceiling,
        remaining_hits,
        pct_used,
        estimated_trading_days_left,
        hits_per_trading_day: hits_per_day,
    };

    (pipeline, quota)
}

pub fn query_health_warehouse(
    conn: &Connection,
    cfg: &AppConfig,
    mode: Mode,
    days_limit: usize,
) -> Result<HealthWarehouseResponse> {
    let (pipeline, quota) = read_pipeline_and_quota(cfg, mode);
    let db_size_bytes = std::fs::metadata(&cfg.db_path).map(|m| m.len()).unwrap_or(0);

    let mut table_counts = Vec::with_capacity(warehouse::WAREHOUSE_TABLES.len());
    for table in warehouse::WAREHOUSE_TABLES {
        let cnt: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), (), |r| r.get(0))
            .unwrap_or(0);
        let category = if table.starts_with("Dim_") {
            "Dimensi"
        } else {
            "Fakta"
        };
        table_counts.push(TableCountDto {
            table_name: table.to_string(),
            category: category.to_string(),
            row_count: cnt.max(0) as u64,
        });
    }

    let lim = days_limit.clamp(1, 90) as i64;
    let mut stmt = conn.prepare(
        "SELECT DateKey, CAST(FullDate AS VARCHAR), COALESCE(DayOfWeek, ''), COALESCE(IsTradingDay, TRUE) \
         FROM Dim_Date ORDER BY DateKey DESC LIMIT ?",
    )?;
    let rows = stmt.query_map(params![lim], |r| {
        Ok((
            r.get::<_, i32>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, bool>(3)?,
        ))
    })?;

    let mut slot_matrix = Vec::new();
    for row in rows {
        let (date_key, full_date, day_of_week, is_trading_day) = row?;
        let p = inspect_date_slots(conn, &cfg.staging_dir, date_key);
        let slot_status = |present: bool, is_api: bool| -> String {
            if !is_trading_day {
                "holiday".to_string()
            } else if present {
                "ok".to_string()
            } else if is_api && mode == Mode::Fallback3a {
                "skipped_3a".to_string()
            } else {
                "missing".to_string()
            }
        };
        slot_matrix.push(SlotMatrixRowDto {
            date_key,
            full_date: full_date.unwrap_or_else(|| date_key.to_string()),
            day_of_week,
            is_trading_day,
            pre_open: slot_status(p.pre_open, true),
            mid_day: slot_status(p.mid_day, true),
            pre_close: slot_status(p.pre_close, true),
            eod_broksum: slot_status(p.eod_broksum, true),
            eod_idx: slot_status(p.eod_idx, false),
            source: p.source,
        });
    }

    Ok(HealthWarehouseResponse {
        warehouse_ready: true,
        db_path: cfg.db_path.to_string_lossy().into_owned(),
        db_size_bytes,
        pipeline,
        quota,
        table_counts,
        slot_matrix,
    })
}
