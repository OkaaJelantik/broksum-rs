//! Analytical query runner for anomaly detection and market summaries.
//!
//! Materializes two idempotent SQL views (`CREATE OR REPLACE`) inside the
//! embedded DuckDB warehouse and prints the requested date as a table or JSON:
//! - [`Mode::Hybrid3b`] -> `vw_daily_anomaly_3b` (`sql/20_analytics_3b.sql`):
//!   combines intraday bid/offer ratios with Top-3 broker net flow to assign
//!   one of 5 labels (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`,
//!   `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`).
//! - [`Mode::Fallback3a`] -> `vw_daily_market_3a` (`sql/21_analytics_3a.sql`):
//!   pure-IDX market-wide stock & broker summary correlation.
//! - [`Mode::Unverified`] -> refused until `preflight` selects 3B or 3A.
//!
//! Empty/holiday dates return an empty table or `[]` cleanly (exit 0).

use std::fmt;
use std::str::FromStr;

use anyhow::{bail, Context, Result};
use chrono::NaiveDate;
use duckdb::{params, Connection};
use serde::Serialize;

use crate::config::{self, AppConfig, Mode};
use crate::warehouse;

// ---------------------------------------------------------------------------
// Embedded SQL (single-binary deployment: no runtime `sql/` path dependency)
// ---------------------------------------------------------------------------

const ANALYTICS_3B_SQL: &str = include_str!("../sql/20_analytics_3b.sql");
const ANALYTICS_3A_SQL: &str = include_str!("../sql/21_analytics_3a.sql");

const ANALYTICS_3B_SCRIPT: &str = "sql/20_analytics_3b.sql";
const ANALYTICS_3A_SCRIPT: &str = "sql/21_analytics_3a.sql";

/// Hybrid (3B) classification view.
pub const VIEW_ANOMALY_3B: &str = "vw_daily_anomaly_3b";
/// Fallback (3A) market-wide correlation view.
pub const VIEW_MARKET_3A: &str = "vw_daily_market_3a";

// ---------------------------------------------------------------------------
// CLI-facing enums
// ---------------------------------------------------------------------------

/// `analyze --mode` selector: `auto` follows the persisted preflight verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalyzeMode {
    /// Use [`AppConfig::effective_mode`] (persisted preflight verdict wins).
    Auto,
    /// Force the Hybrid 3B anomaly view (`--mode 3b`).
    Hybrid3b,
    /// Force the Pure IDX fallback view (`--mode 3a`).
    Fallback3a,
}

impl AnalyzeMode {
    /// Stable CLI name: `"auto"` / `"3b"` / `"3a"`.
    pub fn as_str(self) -> &'static str {
        match self {
            AnalyzeMode::Auto => "auto",
            AnalyzeMode::Hybrid3b => "3b",
            AnalyzeMode::Fallback3a => "3a",
        }
    }

    /// Resolve this selector against the configured/persisted pipeline mode.
    ///
    /// `Auto` consults [`AppConfig::effective_mode`] (which prefers the
    /// `warehouse/pipeline_state.json` preflight verdict) and refuses to guess:
    /// an [`Mode::Unverified`] pipeline returns an actionable error telling the
    /// operator to run `broksum-rs preflight` first. The explicit `3b`/`3a`
    /// selectors always win, so an operator can inspect either view before the
    /// verdict is persisted (or re-inspect the other option after a flip).
    pub fn resolve(self, cfg: &AppConfig) -> Result<Mode> {
        let resolved = match self {
            AnalyzeMode::Hybrid3b => Mode::Hybrid3b,
            AnalyzeMode::Fallback3a => Mode::Fallback3a,
            AnalyzeMode::Auto => cfg.effective_mode().with_context(|| {
                format!(
                    "cannot resolve the active analytics mode: the preflight verdict at {} \
                     could not be read",
                    cfg.state_path().display()
                )
            })?,
        };
        if resolved == Mode::Unverified {
            bail!(
                "analytics mode is unverified: no preflight verdict has been persisted at {}. \
                 Run `broksum-rs preflight --env dev` first (it decides hybrid_3b vs fallback_3a), \
                 or pass an explicit `--mode 3b` / `--mode 3a` to inspect a specific view.",
                cfg.state_path().display()
            );
        }
        Ok(resolved)
    }
}

impl Default for AnalyzeMode {
    fn default() -> Self {
        AnalyzeMode::Auto
    }
}

impl fmt::Display for AnalyzeMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AnalyzeMode {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "auto" => Ok(AnalyzeMode::Auto),
            "3b" | "hybrid_3b" | "hybrid3b" => Ok(AnalyzeMode::Hybrid3b),
            "3a" | "fallback_3a" | "fallback3a" => Ok(AnalyzeMode::Fallback3a),
            other => bail!("unknown analytics mode `{other}`: expected `auto`, `3b` or `3a`"),
        }
    }
}

/// `analyze --format` selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    /// Aligned text table with a header row.
    Table,
    /// Pretty-printed JSON array of objects.
    Json,
}

impl OutputFormat {
    /// Stable CLI name: `"table"` / `"json"`.
    pub fn as_str(self) -> &'static str {
        match self {
            OutputFormat::Table => "table",
            OutputFormat::Json => "json",
        }
    }
}

impl Default for OutputFormat {
    fn default() -> Self {
        OutputFormat::Table
    }
}

impl fmt::Display for OutputFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for OutputFormat {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "table" | "txt" | "text" => Ok(OutputFormat::Table),
            "json" => Ok(OutputFormat::Json),
            other => bail!("unknown output format `{other}`: expected `table` or `json`"),
        }
    }
}

// ---------------------------------------------------------------------------
// Result rows
// ---------------------------------------------------------------------------

/// One row of `vw_daily_anomaly_3b` (Hybrid 3B daily classification).
///
/// Field names are the serialized JSON keys (snake_case, matching the SQL
/// column names in spirit: `Label` -> `label`, `Top3NetBuy` -> `top3_net_buy`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AnomalyRow {
    /// `Dim_Date.DateKey` (`YYYYMMDD`).
    pub date_key: i32,
    /// `Dim_Date.FullDate` as `YYYY-MM-DD`.
    pub full_date: Option<String>,
    /// Normalized IDX ticker (`Dim_Stock.StockCode`).
    pub stock_code: String,
    /// Display name (`Dim_Stock.StockName`), when known.
    pub stock_name: Option<String>,
    /// Deterministic classification (`openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md` Decision 6).
    pub label: String,
    /// Top-5 `BidOfferRatio` at `PRE_OPEN` (`999999.0` when offers are absent).
    pub bid_offer_ratio_pre_open: Option<f64>,
    /// Top-5 `BidOfferRatio` at `MID_DAY`.
    pub bid_offer_ratio_mid_day: Option<f64>,
    /// Top-5 `BidOfferRatio` at `PRE_CLOSE`.
    pub bid_offer_ratio_pre_close: Option<f64>,
    /// Intraday snapshots with `BidOfferRatio >= 2.0`.
    pub bid_dominant_slots: i64,
    /// Intraday snapshots with `BidOfferRatio <= 0.5`.
    pub offer_dominant_slots: i64,
    /// Distinct intraday snapshots present (`PRE_OPEN`, `MID_DAY`, `PRE_CLOSE`).
    pub snapshot_slots: i64,
    /// `SUM(NetVolumeLot)` of the top-3 positive net buyers.
    pub top3_net_buy: f64,
    /// `SUM(ABS(NetVolumeLot))` of the top-3 net sellers.
    pub top3_net_sell: f64,
    /// `ForeignBuyLot - ForeignSellLot` from the daily summary.
    pub net_foreign_flow: Option<f64>,
    /// Daily close.
    pub close_price: Option<f64>,
    /// Previous daily close.
    pub previous_price: Option<f64>,
}

/// One row of `vw_daily_market_3a` (Fallback 3A Pure IDX correlation).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MarketRow {
    /// `Dim_Date.DateKey` (`YYYYMMDD`).
    pub date_key: i32,
    /// `Dim_Date.FullDate` as `YYYY-MM-DD`.
    pub full_date: Option<String>,
    /// Normalized IDX ticker.
    pub stock_code: String,
    /// Display name, when known.
    pub stock_name: Option<String>,
    /// Daily close from `Fact_StockDailySummary`.
    pub close_price: Option<f64>,
    /// Previous daily close.
    pub previous_price: Option<f64>,
    /// Best bid volume (lots).
    pub best_bid_volume_lot: Option<f64>,
    /// Best offer volume (lots).
    pub best_offer_volume_lot: Option<f64>,
    /// Zero-safe top-of-book pressure (`999999.0` when offers are absent).
    pub bid_offer_pressure_ratio: Option<f64>,
    /// `ForeignBuyLot - ForeignSellLot`.
    pub net_foreign_flow: Option<f64>,
    /// `Dim_Broker.IDFirm` of the largest-turnover broker of the day.
    pub market_top_broker_id_firm: Option<String>,
    /// `Dim_Broker.FirmName` of that broker.
    pub market_top_broker_firm_name: Option<String>,
    /// `TotalValue` of that broker.
    pub market_top_broker_total_value: f64,
    /// Number of S4 broker rows for the day.
    pub market_broker_count: i64,
    /// Market-wide `SUM(TotalValue)` of the day.
    pub market_total_value: f64,
    /// Top broker's share of the market total, in percent.
    pub market_top_broker_share_pct: Option<f64>,
}

// ---------------------------------------------------------------------------
// View creation
// ---------------------------------------------------------------------------

/// Create/replace both analytics views in `conn`'s warehouse without re-running `init_schema`.
pub fn ensure_views_only(conn: &Connection) -> Result<()> {
    for (script, sql) in [
        (ANALYTICS_3B_SCRIPT, ANALYTICS_3B_SQL),
        (ANALYTICS_3A_SCRIPT, ANALYTICS_3A_SQL),
    ] {
        conn.execute_batch(sql)
            .with_context(|| format!("cannot create the analytics views from {script}"))?;
        tracing::debug!(script, "created/replaced analytics view script");
    }
    Ok(())
}

/// Create/replace both analytics views in `conn`'s warehouse.
///
/// Idempotent: the SQL scripts use `CREATE OR REPLACE VIEW`, and the Star Schema
/// itself is initialised first (`warehouse::init_schema` is also idempotent), so
/// this can be called on every `analyze` run and repeatedly within one process.
pub fn ensure_views(conn: &Connection) -> Result<()> {
    warehouse::init_schema(conn)
        .context("cannot initialise the Star Schema before creating the analytics views")?;
    ensure_views_only(conn)
}

// ---------------------------------------------------------------------------
// Query runner
// ---------------------------------------------------------------------------

/// Run `analyze` for one trading date and render it.
///
/// `date` is `YYYYMMDD` and defaults to today in `Asia/Jakarta`. The returned
/// string is complete, newline-terminated CLI output (the caller should print it
/// with `print!`, not `println!`).
///
/// # Errors
/// - [`Mode::Unverified`] after [`AnalyzeMode::resolve`] (run `preflight` first),
/// - malformed `date`,
/// - an unreadable/undeletable warehouse or a broken analytics view.
///
/// An empty result set is **not** an error.
pub fn run(
    cfg: &AppConfig,
    mode: AnalyzeMode,
    date: Option<&str>,
    format: OutputFormat,
) -> Result<String> {
    let resolved = mode.resolve(cfg)?;
    let (date_key, date_label) = resolve_date(date)?;
    let conn = warehouse::open_or_create(cfg)?;
    ensure_views(&conn)?;

    let output = match resolved {
        Mode::Hybrid3b => {
            let rows = query_anomaly_rows(&conn, date_key)?;
            tracing::info!(
                date = %date_label,
                mode = %resolved,
                rows = rows.len(),
                "hybrid 3B analytics query"
            );
            match format {
                OutputFormat::Table => render_anomaly_table(&rows),
                OutputFormat::Json => pretty_json(&rows)?,
            }
        }
        Mode::Fallback3a => {
            let rows = query_market_rows(&conn, date_key)?;
            tracing::info!(
                date = %date_label,
                mode = %resolved,
                rows = rows.len(),
                "fallback 3A analytics query"
            );
            match format {
                OutputFormat::Table => render_market_table(&rows),
                OutputFormat::Json => pretty_json(&rows)?,
            }
        }
        Mode::Unverified => bail!(
            "analytics mode is unverified: no preflight verdict has been persisted at {}. \
             Run `broksum-rs preflight --env dev` first (it decides hybrid_3b vs fallback_3a), \
             or pass an explicit `--mode 3b` / `--mode 3a`.",
            cfg.state_path().display()
        ),
    };
    Ok(output)
}

/// Normalize `--date` to `(DateKey, "YYYY-MM-DD")`; defaults to today in WIB.
fn resolve_date(date: Option<&str>) -> Result<(i32, String)> {
    let raw = match date {
        Some(value) => value.trim().to_string(),
        None => config::now_wib().format("%Y%m%d").to_string(),
    };
    // Strict YYYYMMDD: chrono parses `2026111` leniently as 2026-11-01, so the
    // digit count is validated before parsing.
    if raw.len() != 8 || !raw.chars().all(|c| c.is_ascii_digit()) {
        bail!("invalid date `{raw}`: expected an 8-digit YYYYMMDD trading date (e.g. 20261117)");
    }
    let parsed = NaiveDate::parse_from_str(&raw, "%Y%m%d").with_context(|| {
        format!("invalid date `{raw}`: expected an 8-digit YYYYMMDD trading date (e.g. 20261117)")
    })?;
    let date_key: i32 = raw
        .parse()
        .with_context(|| format!("cannot use `{raw}` as an integer Dim_Date.DateKey"))?;
    Ok((date_key, parsed.format("%Y-%m-%d").to_string()))
}

/// Query `vw_daily_anomaly_3b` for one date, ordered by stock code.
fn query_anomaly_rows(conn: &Connection, date_key: i32) -> Result<Vec<AnomalyRow>> {
    let sql = format!(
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
             CAST(NetForeignFlow AS DOUBLE), \
             CAST(ClosePrice AS DOUBLE), \
             CAST(PreviousPrice AS DOUBLE) \
         FROM {VIEW_ANOMALY_3B} \
         WHERE DateKey = ? \
         ORDER BY StockCode"
    );
    let mut stmt = conn
        .prepare(&sql)
        .with_context(|| format!("cannot prepare the {VIEW_ANOMALY_3B} query"))?;
    let rows = stmt
        .query_map(params![date_key], |row| {
            Ok(AnomalyRow {
                date_key: row.get(0)?,
                full_date: row.get(1)?,
                stock_code: row.get(2)?,
                stock_name: row.get(3)?,
                label: row.get(4)?,
                bid_offer_ratio_pre_open: row.get(5)?,
                bid_offer_ratio_mid_day: row.get(6)?,
                bid_offer_ratio_pre_close: row.get(7)?,
                bid_dominant_slots: row.get(8)?,
                offer_dominant_slots: row.get(9)?,
                snapshot_slots: row.get(10)?,
                top3_net_buy: row.get(11)?,
                top3_net_sell: row.get(12)?,
                net_foreign_flow: row.get(13)?,
                close_price: row.get(14)?,
                previous_price: row.get(15)?,
            })
        })
        .with_context(|| {
            format!("cannot run the {VIEW_ANOMALY_3B} query for DateKey {date_key}")
        })?;

    let mut collected = Vec::new();
    for row in rows {
        collected.push(row.with_context(|| format!("cannot read a {VIEW_ANOMALY_3B} row"))?);
    }
    Ok(collected)
}

/// Query `vw_daily_market_3a` for one date, ordered by stock code.
fn query_market_rows(conn: &Connection, date_key: i32) -> Result<Vec<MarketRow>> {
    let sql = format!(
        "SELECT \
             CAST(DateKey AS INTEGER), \
             CAST(FullDate AS VARCHAR), \
             StockCode, \
             StockName, \
             CAST(ClosePrice AS DOUBLE), \
             CAST(PreviousPrice AS DOUBLE), \
             CAST(BestBidVolumeLot AS DOUBLE), \
             CAST(BestOfferVolumeLot AS DOUBLE), \
             CAST(BidOfferPressureRatio AS DOUBLE), \
             CAST(NetForeignFlow AS DOUBLE), \
             MarketTopBrokerIDFirm, \
             MarketTopBrokerFirmName, \
             CAST(MarketTopBrokerTotalValue AS DOUBLE), \
             CAST(MarketBrokerCount AS BIGINT), \
             CAST(MarketTotalValue AS DOUBLE), \
             CAST(MarketTopBrokerSharePct AS DOUBLE) \
         FROM {VIEW_MARKET_3A} \
         WHERE DateKey = ? \
         ORDER BY StockCode"
    );
    let mut stmt = conn
        .prepare(&sql)
        .with_context(|| format!("cannot prepare the {VIEW_MARKET_3A} query"))?;
    let rows = stmt
        .query_map(params![date_key], |row| {
            Ok(MarketRow {
                date_key: row.get(0)?,
                full_date: row.get(1)?,
                stock_code: row.get(2)?,
                stock_name: row.get(3)?,
                close_price: row.get(4)?,
                previous_price: row.get(5)?,
                best_bid_volume_lot: row.get(6)?,
                best_offer_volume_lot: row.get(7)?,
                bid_offer_pressure_ratio: row.get(8)?,
                net_foreign_flow: row.get(9)?,
                market_top_broker_id_firm: row.get(10)?,
                market_top_broker_firm_name: row.get(11)?,
                market_top_broker_total_value: row.get(12)?,
                market_broker_count: row.get(13)?,
                market_total_value: row.get(14)?,
                market_top_broker_share_pct: row.get(15)?,
            })
        })
        .with_context(|| format!("cannot run the {VIEW_MARKET_3A} query for DateKey {date_key}"))?;

    let mut collected = Vec::new();
    for row in rows {
        collected.push(row.with_context(|| format!("cannot read a {VIEW_MARKET_3A} row"))?);
    }
    Ok(collected)
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// Column alignment for the text table renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Left,
    Right,
}

/// Render an aligned table: header, dashed separator, one line per row.
///
/// Empty `rows` still produce a valid header + separator. Columns are padded to
/// the widest cell (header included) and separated by two spaces, so the output
/// is deterministic and `grep`/`awk` friendly.
fn render_table(headers: &[&str], aligns: &[Align], rows: &[Vec<String>]) -> String {
    debug_assert_eq!(headers.len(), aligns.len());
    let widths: Vec<usize> = (0..headers.len())
        .map(|column| {
            rows.iter()
                .map(|row| cell_width(&row[column]))
                .chain(std::iter::once(cell_width(headers[column])))
                .max()
                .unwrap_or(0)
        })
        .collect();

    let line = |cells: &[String], aligns_override: Option<&[Align]>| -> String {
        let mut out = String::new();
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                out.push_str("  ");
            }
            let width = widths[index];
            let pad = width.saturating_sub(cell_width(cell));
            let align = aligns_override
                .map(|aligns| aligns[index])
                .unwrap_or(Align::Left);
            match align {
                Align::Left => {
                    out.push_str(cell);
                    out.extend(std::iter::repeat(' ').take(pad));
                }
                Align::Right => {
                    out.extend(std::iter::repeat(' ').take(pad));
                    out.push_str(cell);
                }
            }
        }
        out
    };

    let header_cells: Vec<String> = headers.iter().map(|header| header.to_string()).collect();
    let separator: Vec<String> = widths.iter().map(|width| "-".repeat(*width)).collect();

    let mut out = String::new();
    out.push_str(&line(&header_cells, None));
    out.push('\n');
    out.push_str(&line(&separator, None));
    out.push('\n');
    for row in rows {
        out.push_str(&line(row, Some(aligns)));
        out.push('\n');
    }
    out
}

/// Number of characters a table cell occupies (multi-byte safe).
fn cell_width(cell: &str) -> usize {
    cell.chars().count()
}

/// Fixed-decimals rendering of an optional measure (`-` when absent).
fn format_number(value: Option<f64>, decimals: usize) -> String {
    match value {
        Some(value) if value.is_finite() => format!("{value:.precision$}", precision = decimals),
        Some(_) => "+inf".to_string(),
        None => "-".to_string(),
    }
}

fn render_anomaly_table(rows: &[AnomalyRow]) -> String {
    let headers = [
        "DateKey",
        "StockCode",
        "StockName",
        "Label",
        "SnapshotSlots",
        "BidDominantSlots",
        "OfferDominantSlots",
        "BidOfferRatioPreOpen",
        "BidOfferRatioMidDay",
        "BidOfferRatioPreClose",
        "Top3NetBuy",
        "Top3NetSell",
        "NetForeignFlow",
        "ClosePrice",
        "PreviousPrice",
    ];
    let aligns = [
        Align::Right,
        Align::Left,
        Align::Left,
        Align::Left,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
    ];
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            vec![
                row.date_key.to_string(),
                row.stock_code.clone(),
                row.stock_name.clone().unwrap_or_else(|| "-".to_string()),
                row.label.clone(),
                row.snapshot_slots.to_string(),
                row.bid_dominant_slots.to_string(),
                row.offer_dominant_slots.to_string(),
                format_number(row.bid_offer_ratio_pre_open, 4),
                format_number(row.bid_offer_ratio_mid_day, 4),
                format_number(row.bid_offer_ratio_pre_close, 4),
                format_number(Some(row.top3_net_buy), 2),
                format_number(Some(row.top3_net_sell), 2),
                format_number(row.net_foreign_flow, 2),
                format_number(row.close_price, 2),
                format_number(row.previous_price, 2),
            ]
        })
        .collect();
    render_table(&headers, &aligns, &cells)
}

fn render_market_table(rows: &[MarketRow]) -> String {
    let headers = [
        "DateKey",
        "StockCode",
        "StockName",
        "ClosePrice",
        "BestBidVolumeLot",
        "BestOfferVolumeLot",
        "BidOfferPressureRatio",
        "NetForeignFlow",
        "MarketTopBrokerIDFirm",
        "MarketTopBrokerFirmName",
        "MarketTopBrokerTotalValue",
        "MarketBrokerCount",
        "MarketTotalValue",
        "MarketTopBrokerSharePct",
    ];
    let aligns = [
        Align::Right,
        Align::Left,
        Align::Left,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Left,
        Align::Left,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
    ];
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            vec![
                row.date_key.to_string(),
                row.stock_code.clone(),
                row.stock_name.clone().unwrap_or_else(|| "-".to_string()),
                format_number(row.close_price, 2),
                format_number(row.best_bid_volume_lot, 2),
                format_number(row.best_offer_volume_lot, 2),
                format_number(row.bid_offer_pressure_ratio, 4),
                format_number(row.net_foreign_flow, 2),
                row.market_top_broker_id_firm
                    .clone()
                    .unwrap_or_else(|| "-".to_string()),
                row.market_top_broker_firm_name
                    .clone()
                    .unwrap_or_else(|| "-".to_string()),
                format_number(Some(row.market_top_broker_total_value), 2),
                row.market_broker_count.to_string(),
                format_number(Some(row.market_total_value), 2),
                format_number(row.market_top_broker_share_pct, 4),
            ]
        })
        .collect();
    render_table(&headers, &aligns, &cells)
}

/// Pretty-printed JSON array (newline-terminated; `[]` when empty).
fn pretty_json<T: Serialize>(rows: &[T]) -> Result<String> {
    let mut text = serde_json::to_string_pretty(rows)
        .context("cannot serialize the analytics result rows as JSON")?;
    text.push('\n');
    Ok(text)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyze_mode_names_roundtrip() {
        assert_eq!(AnalyzeMode::default(), AnalyzeMode::Auto);
        assert_eq!(AnalyzeMode::Auto.as_str(), "auto");
        assert_eq!(AnalyzeMode::Hybrid3b.as_str(), "3b");
        assert_eq!(AnalyzeMode::Fallback3a.as_str(), "3a");
        assert_eq!("3b".parse::<AnalyzeMode>().unwrap(), AnalyzeMode::Hybrid3b);
        assert_eq!(
            "fallback_3a".parse::<AnalyzeMode>().unwrap(),
            AnalyzeMode::Fallback3a
        );
        assert_eq!("AUTO".parse::<AnalyzeMode>().unwrap(), AnalyzeMode::Auto);
        assert!("nope".parse::<AnalyzeMode>().is_err());
        assert_eq!(OutputFormat::default(), OutputFormat::Table);
        assert_eq!("json".parse::<OutputFormat>().unwrap(), OutputFormat::Json);
        assert_eq!(
            "table".parse::<OutputFormat>().unwrap(),
            OutputFormat::Table
        );
        assert!("yaml".parse::<OutputFormat>().is_err());
    }

    #[test]
    fn table_renderer_aligns_and_survives_empty_rows() {
        let output = render_table(
            &["Name", "Count"],
            &[Align::Left, Align::Right],
            &[vec!["ALPHA".to_string(), "7".to_string()]],
        );
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "Name   Count");
        assert_eq!(lines[1], "-----  -----");
        // Right alignment of a 1-char number in a 5-wide column.
        assert_eq!(lines[2], "ALPHA      7");
        assert!(output.ends_with('\n'));

        // With no rows the widths come from the headers alone: "Name" (4) and
        // "Count" (5), so the header/separator shrink accordingly.
        let empty = render_table(&["Name", "Count"], &[Align::Left, Align::Right], &[]);
        assert_eq!(empty, "Name  Count\n----  -----\n");
    }

    #[test]
    fn number_formatting_is_fixed_and_null_safe() {
        assert_eq!(format_number(None, 2), "-");
        assert_eq!(format_number(Some(12.0), 2), "12.00");
        assert_eq!(format_number(Some(999999.0), 4), "999999.0000");
    }

    #[test]
    fn date_resolution_is_strict() {
        let (key, label) = resolve_date(Some("20261117")).unwrap();
        assert_eq!(key, 20261117);
        assert_eq!(label, "2026-11-17");
        assert!(resolve_date(Some("2026-11-17")).is_err());
        assert!(resolve_date(Some("2026111")).is_err());
        assert!(resolve_date(Some("20261332")).is_err());
    }
}
