//! Per-stock overview, orderbook, broker summary, and history queries (`/api/v1/stocks/{code}/*`).

use anyhow::Result;
use duckdb::{params, Connection};

use super::common::{compute_change_pct, resolve_target_date};
use crate::config::Mode;
use crate::web::dto::*;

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
        return Ok(Some(StockOverviewResponse::Fallback3a {
            header,
            detail_3a,
        }));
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
