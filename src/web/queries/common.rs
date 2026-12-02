//! Shared mode, date, and slot-presence helpers for web OLAP queries.

use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use duckdb::{params, Connection};

use crate::config::{AppConfig, Mode};
use crate::staging;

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

pub(super) fn compute_change_pct(close: Option<f64>, prev: Option<f64>) -> Option<f64> {
    match (close, prev) {
        (Some(c), Some(p)) if p > 0.0 => Some(((c - p) / p * 10000.0).round() / 100.0),
        _ => None,
    }
}

/// Compute slot presence for a date from `_manifest.jsonl` first, falling back
/// to DuckDB fact tables when `_manifest.jsonl` is absent.
pub(super) struct DateSlotPresence {
    pub(super) has_s1: bool,
    pub(super) has_s2: bool,
    pub(super) has_s3: bool,
    pub(super) has_s4: bool,
    pub(super) pre_open: bool,
    pub(super) mid_day: bool,
    pub(super) pre_close: bool,
    pub(super) eod_broksum: bool,
    pub(super) eod_idx: bool,
    pub(super) last_captured_wib: Option<String>,
    pub(super) source: String,
}

pub(super) fn inspect_date_slots(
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

