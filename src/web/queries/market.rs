//! Market-wide stock screener and national broker queries (`/api/v1/market/*`).

use anyhow::Result;
use duckdb::{params, Connection};

use super::common::{compute_change_pct, resolve_target_date};
use crate::web::dto::*;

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

    let query_lc = q
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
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
        if asc {
            ord
        } else {
            ord.reverse()
        }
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

    let query_lc = q
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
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
        if asc {
            ord
        } else {
            ord.reverse()
        }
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
