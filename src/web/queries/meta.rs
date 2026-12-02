//! Metadata and trading-date queries (`/api/v1/meta`, `/api/v1/dates`).

use anyhow::Result;
use duckdb::{params, Connection};

use crate::config::{AppConfig, Mode};
use crate::web::dto::*;
use super::common::inspect_date_slots;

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

