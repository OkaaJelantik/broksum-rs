//! Warehouse audit, pipeline state, and quota health queries (`/api/v1/health/warehouse`).

use anyhow::Result;
use duckdb::{params, Connection};

use crate::config::{self, AppConfig, Mode, QuotaLedger, HITS_PER_STOCK_PER_DAY};
use crate::warehouse;
use crate::web::dto::*;
use super::common::inspect_date_slots;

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
