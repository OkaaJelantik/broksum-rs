//! Watchlist anomaly & 3A market pressure queries (`/api/v1/watchlist/anomalies`).

use std::collections::BTreeMap;

use anyhow::Result;
use duckdb::{params, Connection};

use crate::config::Mode;
use crate::web::dto::*;
use super::common::{compute_change_pct, resolve_target_date};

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

