//! Embedded DuckDB data warehouse (`warehouse/idx_dw.duckdb`) & Pure-SQL ETL.
//!
//! Takes raw JSON files from `staging/YYYYMMDD/`, exposes them to DuckDB as
//! temporary views (`stage_s1_raw`..`stage_s4_raw`, `cfg_run`, `cfg_watchlist`),
//! and runs the embedded SQL scripts (`sql/00_schema.sql`, `sql/10..13_etl_*.sql`)
//! without any SQL string interpolation.
//!
//! Key design points:
//! - **Idempotent**: running `load` twice for the same date produces the exact
//!   same row counts (deterministic surrogate keys + `ON CONFLICT` / `MERGE`).
//! - **Star Schema (5 Dimensions + 4 Facts)**: `Dim_Date`, `Dim_TimeSlot`,
//!   `Dim_Stock`, `Dim_Broker`, `Dim_Source` and `Fact_OrderbookSnapshot`,
//!   `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`.
//! - **Unit normalization**: raw share counts are divided by `100.0` into Lots (`DOUBLE`).
//! - **Mode-safe**: missing `S1`/`S2` files (e.g. `fallback_3a` mode) are cleanly skipped.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::NaiveDate;
use duckdb::Connection;

use crate::config::{self, AppConfig};

// ---------------------------------------------------------------------------
// Embedded SQL (single-binary deployment: no runtime `sql/` path dependency)
// ---------------------------------------------------------------------------

const SCHEMA_SQL: &str = include_str!("../sql/00_schema.sql");
const ETL_IDX_STOCK_SQL: &str = include_str!("../sql/10_etl_idx_stock.sql");
const ETL_IDX_BROKER_SQL: &str = include_str!("../sql/11_etl_idx_broker.sql");
const ETL_API_ORDERBOOK_SQL: &str = include_str!("../sql/12_etl_api_orderbook.sql");
const ETL_API_BROKSUM_SQL: &str = include_str!("../sql/13_etl_api_broksum.sql");

const SCHEMA_SCRIPT: &str = "sql/00_schema.sql";
const S3_SCRIPT: &str = "sql/10_etl_idx_stock.sql";
const S4_SCRIPT: &str = "sql/11_etl_idx_broker.sql";
const S1_SCRIPT: &str = "sql/12_etl_api_orderbook.sql";
const S2_SCRIPT: &str = "sql/13_etl_api_broksum.sql";

/// Persistent warehouse tables, in creation order (used for row-count reports).
pub const WAREHOUSE_TABLES: [&str; 9] = [
    "Dim_Date",
    "Dim_TimeSlot",
    "Dim_Stock",
    "Dim_Broker",
    "Dim_Source",
    "Fact_OrderbookSnapshot",
    "Fact_StockBrokerSummary",
    "Fact_StockDailySummary",
    "Fact_MarketBrokerSummary",
];

/// Named-column projection for the IDX `S3`/`S4` envelopes. Declaring `data` as
/// `JSON` keeps nested payload handling in the ETL SQL (instead of relying on
/// per-payload struct inference), which is what makes the ETL stable across
/// holiday/empty envelopes and provisional S1/S2 shapes.
const IDX_ENVELOPE_COLUMNS: &str =
    "{'draw': 'BIGINT', 'recordsTotal': 'BIGINT', 'recordsFiltered': 'BIGINT', 'data': 'JSON'}";
/// Named-column projection for the `api.co.id` envelopes (`S1`/`S2`).
const API_CO_ID_COLUMNS: &str = "{'is_success': 'BOOLEAN', 'data': 'JSON', 'meta': 'JSON'}";

/// Typed empty stand-in for `stage_s3_raw`/`stage_s4_raw` when no payload exists.
const IDX_EMPTY_VIEW_SELECT: &str = "CAST(NULL AS VARCHAR) AS filename, \
     CAST(NULL AS BIGINT) AS draw, \
     CAST(NULL AS BIGINT) AS recordsTotal, \
     CAST(NULL AS BIGINT) AS recordsFiltered, \
     CAST(NULL AS JSON) AS data";

/// Typed empty stand-in for `stage_s1_raw`/`stage_s2_raw` when no payload exists.
const API_CO_ID_EMPTY_VIEW_SELECT: &str = "CAST(NULL AS VARCHAR) AS filename, \
     CAST(NULL AS BOOLEAN) AS is_success, \
     CAST(NULL AS JSON) AS data, \
     CAST(NULL AS JSON) AS meta";

/// Result of one idempotent [`load`] run.
#[derive(Clone, Debug)]
pub struct LoadReport {
    /// Loaded trading date as `YYYYMMDD` (the `Dim_Date.DateKey` value).
    pub date_key: String,
    /// DuckDB database file that was written.
    pub db_path: PathBuf,
    /// `true` when the staged S3/S4 payload reported `recordsTotal: 0`.
    pub non_trading: bool,
    /// Row count of every dimension/fact table after the load.
    pub table_counts: BTreeMap<String, u64>,
    /// SQL scripts applied in this run (always includes `sql/00_schema.sql`).
    pub applied_scripts: Vec<String>,
    /// Why an applicable ETL script was skipped (e.g. missing S1/S2 staging).
    pub skipped_reasons: Vec<String>,
}

/// Returns `true` when `err` is a DuckDB file-lock contention error.
pub fn is_duckdb_lock_error(err: &duckdb::Error) -> bool {
    let msg = err.to_string().to_ascii_lowercase();
    msg.contains("could not set lock")
        || msg.contains("conflicting lock")
        || msg.contains("database is locked")
        || msg.contains("lock on file")
}

/// Open (creating parent directories) the embedded DuckDB warehouse file with
/// bounded lock-retry (~5s total) so scheduled `load` runs succeed alongside
/// ephemeral read-only `serve` requests.
pub fn connect(db_path: &Path) -> Result<Connection> {
    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("cannot create warehouse directory {}", parent.display())
            })?;
        }
    }
    let backoff_ms: [u64; 9] = [50, 100, 150, 250, 400, 500, 650, 800, 1000];
    let pid = u64::from(std::process::id());
    for (attempt, delay) in backoff_ms.iter().enumerate() {
        match Connection::open(db_path) {
            Ok(conn) => return Ok(conn),
            Err(err) if is_duckdb_lock_error(&err) => {
                let jitter = (pid ^ (attempt as u64 + 1)) % 35;
                tracing::debug!(
                    attempt = attempt + 1,
                    delay_ms = delay + jitter,
                    db = %db_path.display(),
                    "duckdb write lock busy, retrying"
                );
                std::thread::sleep(std::time::Duration::from_millis(delay + jitter));
            }
            Err(err) => {
                return Err(err).with_context(|| {
                    format!("cannot open DuckDB warehouse {}", db_path.display())
                });
            }
        }
    }
    Connection::open(db_path)
        .with_context(|| format!("cannot open DuckDB warehouse {}", db_path.display()))
}

/// Open the configured warehouse and make sure the Star Schema exists.
pub fn open_or_create(cfg: &AppConfig) -> Result<Connection> {
    let conn = connect(&cfg.db_path)?;
    init_schema(&conn)?;
    Ok(conn)
}

/// Create all dimensions/facts and seed reference rows (idempotent).
pub fn init_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA_SQL).with_context(|| {
        format!("cannot initialize the broksum-rs Star Schema from {SCHEMA_SCRIPT}")
    })
}

/// Run the idempotent staging -> warehouse ETL for one date.
///
/// `date` (`YYYYMMDD`) defaults to today in `Asia/Jakarta`; `staging_dir` and
/// `db_path` default to the configured paths. The whole run (schema + ETL) is
/// one transaction: any failure rolls back and leaves the warehouse untouched.
pub fn load(
    cfg: &AppConfig,
    date: Option<&str>,
    staging_dir: Option<&Path>,
    db_path: Option<&Path>,
) -> Result<LoadReport> {
    let (date_key, run_date) = resolve_date(date)?;
    let date_key_int: i32 = date_key
        .parse()
        .with_context(|| format!("cannot use `{date_key}` as an integer Dim_Date.DateKey"))?;

    let staging_root = staging_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cfg.staging_dir.clone());
    let db_path_resolved = db_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cfg.db_path.clone());
    let date_dir = staging_root.join(&date_key);
    let idx_dir = date_dir.join("idx_public");
    let api_dir = date_dir.join("api_co_id");

    let s3_file = existing_file(idx_dir.join("stock_summary_eod.json"));
    let s4_file = existing_file(idx_dir.join("broker_summary_eod.json"));
    let s1_files = staged_files(&api_dir, "orderbook_", ".json")?;
    let s2_files = staged_files(&api_dir, "broker_summary_eod_", ".json")?;

    let conn = connect(&db_path_resolved)?;
    let mut applied_scripts: Vec<String> = Vec::new();
    let mut skipped_reasons: Vec<String> = Vec::new();

    tracing::info!(
        date = %date_key,
        db = %db_path_resolved.display(),
        staging = %date_dir.display(),
        "starting warehouse load"
    );

    conn.execute_batch("BEGIN TRANSACTION;")
        .context("cannot begin the warehouse load transaction")?;

    let outcome: Result<()> = (|| {
        init_schema(&conn)?;
        applied_scripts.push(SCHEMA_SCRIPT.to_string());

        create_config_objects(&conn, cfg, date_key_int, &run_date)?;

        // --- staging views (typed empty fallback when a source is absent) ---
        match &s3_file {
            Some(path) => create_json_view(
                &conn,
                "stage_s3_raw",
                std::slice::from_ref(path),
                IDX_ENVELOPE_COLUMNS,
            )?,
            None => create_empty_view(&conn, "stage_s3_raw", IDX_EMPTY_VIEW_SELECT)?,
        }
        match &s4_file {
            Some(path) => create_json_view(
                &conn,
                "stage_s4_raw",
                std::slice::from_ref(path),
                IDX_ENVELOPE_COLUMNS,
            )?,
            None => create_empty_view(&conn, "stage_s4_raw", IDX_EMPTY_VIEW_SELECT)?,
        }
        if s1_files.is_empty() {
            create_empty_view(&conn, "stage_s1_raw", API_CO_ID_EMPTY_VIEW_SELECT)?;
        } else {
            create_json_view(&conn, "stage_s1_raw", &s1_files, API_CO_ID_COLUMNS)?;
        }
        if s2_files.is_empty() {
            create_empty_view(&conn, "stage_s2_raw", API_CO_ID_EMPTY_VIEW_SELECT)?;
        } else {
            create_json_view(&conn, "stage_s2_raw", &s2_files, API_CO_ID_COLUMNS)?;
        }

        // --- ETL scripts, only for sources that actually have a payload ---
        if s3_file.is_some() {
            apply_script(&conn, S3_SCRIPT, ETL_IDX_STOCK_SQL)?;
            applied_scripts.push(S3_SCRIPT.to_string());
        } else {
            skipped_reasons.push(format!(
                "{S3_SCRIPT} skipped: no staged S3 payload at {}",
                idx_dir.join("stock_summary_eod.json").display()
            ));
        }
        if s4_file.is_some() {
            apply_script(&conn, S4_SCRIPT, ETL_IDX_BROKER_SQL)?;
            applied_scripts.push(S4_SCRIPT.to_string());
        } else {
            skipped_reasons.push(format!(
                "{S4_SCRIPT} skipped: no staged S4 payload at {}",
                idx_dir.join("broker_summary_eod.json").display()
            ));
        }
        if !s1_files.is_empty() {
            apply_script(&conn, S1_SCRIPT, ETL_API_ORDERBOOK_SQL)?;
            applied_scripts.push(S1_SCRIPT.to_string());
        } else {
            skipped_reasons.push(format!(
                "{S1_SCRIPT} skipped: no orderbook_*_*.json staged in {}",
                api_dir.display()
            ));
        }
        if !s2_files.is_empty() {
            apply_script(&conn, S2_SCRIPT, ETL_API_BROKSUM_SQL)?;
            applied_scripts.push(S2_SCRIPT.to_string());
        } else {
            skipped_reasons.push(format!(
                "{S2_SCRIPT} skipped: no broker_summary_eod_*.json staged in {}",
                api_dir.display()
            ));
        }

        // Persist analytics views inside the write transaction so read-only
        // `broksum-rs serve` can query `vw_*` without needing write access.
        // Intentionally not added to `applied_scripts` to preserve ETL report parity.
        crate::analytics::ensure_views_only(&conn)?;

        Ok(())
    })();

    if let Err(error) = outcome {
        let _ = conn.execute_batch("ROLLBACK;");
        return Err(error).with_context(|| {
            format!("warehouse load for {date_key} failed and was rolled back (no rows changed)")
        });
    }

    conn.execute_batch("COMMIT;")
        .with_context(|| format!("cannot commit the warehouse load for {date_key}"))?;

    let table_counts = table_counts(&conn)?;
    // A date is non-trading only when a source explicitly said so (S3/S4
    // recordsTotal 0 sets IsTradingDay = FALSE); an empty staging date leaves
    // the report's `non_trading` false instead of inventing a verdict.
    let non_trading: bool = conn
        .query_row(
            &format!(
                "SELECT COALESCE((SELECT NOT IsTradingDay FROM Dim_Date WHERE DateKey = {date_key_int}), FALSE)"
            ),
            (),
            |row| row.get(0),
        )
        .context("cannot read the Dim_Date trading verdict")?;

    let report = LoadReport {
        date_key,
        db_path: db_path_resolved,
        non_trading,
        table_counts,
        applied_scripts,
        skipped_reasons,
    };
    tracing::info!(
        date = %report.date_key,
        non_trading = report.non_trading,
        applied = ?report.applied_scripts,
        skipped = report.skipped_reasons.len(),
        "warehouse load complete"
    );
    Ok(report)
}

// ---------------------------------------------------------------------------
// Internals
// ---------------------------------------------------------------------------

/// Normalize `--date` to `(YYYYMMDD, YYYY-MM-DD)`; defaults to today in WIB.
fn resolve_date(date: Option<&str>) -> Result<(String, String)> {
    let raw = match date {
        Some(value) => value.trim().to_string(),
        // Local WIB helper (config::now_wib); intentionally not capture.rs.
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
    Ok((
        parsed.format("%Y%m%d").to_string(),
        parsed.format("%Y-%m-%d").to_string(),
    ))
}

/// `Some(path)` only when `path` is an existing regular file.
fn existing_file(path: PathBuf) -> Option<PathBuf> {
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

/// Sorted staged files in `dir` whose name starts with `prefix` and ends with
/// `suffix`. A missing directory is not an error (that source is just absent).
fn staged_files(dir: &Path, prefix: &str, suffix: &str) -> Result<Vec<PathBuf>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)
        .with_context(|| format!("cannot list staging directory {}", dir.display()))?
    {
        let entry = entry.with_context(|| format!("cannot read entry in {}", dir.display()))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(prefix) && name.ends_with(suffix) {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Create `cfg_run` (the loaded date) and `cfg_watchlist` (configured symbols).
fn create_config_objects(
    conn: &Connection,
    cfg: &AppConfig,
    date_key: i32,
    run_date: &str,
) -> Result<()> {
    let mut sql = String::from("CREATE OR REPLACE TEMP TABLE cfg_watchlist (StockCode VARCHAR);");
    if !cfg.watchlist.is_empty() {
        let values: Vec<String> = cfg
            .watchlist
            .iter()
            .map(|symbol| format!("({})", sql_string_literal(symbol)))
            .collect();
        sql.push_str(" INSERT INTO cfg_watchlist (StockCode) VALUES ");
        sql.push_str(&values.join(", "));
        sql.push(';');
    }
    sql.push_str(&format!(
        " CREATE OR REPLACE TEMP VIEW cfg_run AS SELECT {date_key} AS RunDateKey, CAST({} AS DATE) AS RunDate;",
        sql_string_literal(run_date)
    ));
    conn.execute_batch(&sql)
        .context("cannot create the cfg_run / cfg_watchlist load context")
}

/// `CREATE OR REPLACE TEMP VIEW <view> AS SELECT * FROM read_json_auto([...], filename = true, columns = ...)`.
///
/// Passing an explicit list (instead of a glob) makes the file set exactly the
/// one [`staged_files`] discovered, with no glob-metacharacter surprises.
fn create_json_view(conn: &Connection, view: &str, files: &[PathBuf], columns: &str) -> Result<()> {
    if files.is_empty() {
        bail!("internal error: create_json_view({view}) called without staged files");
    }
    let mut literals = Vec::with_capacity(files.len());
    for file in files {
        let absolute = std::fs::canonicalize(file)
            .with_context(|| format!("cannot resolve staged payload {}", file.display()))?;
        let text = absolute.to_str().with_context(|| {
            format!(
                "staged payload path {} is not valid UTF-8",
                absolute.display()
            )
        })?;
        literals.push(sql_string_literal(text));
    }
    let list = format!("[{}]", literals.join(", "));
    let sql = format!(
        "CREATE OR REPLACE TEMP VIEW {view} AS \
         SELECT * FROM read_json_auto({list}, filename = true, columns = {columns});"
    );
    conn.execute_batch(&sql)
        .with_context(|| format!("cannot create staging view {view} over {list}"))
}

/// Typed empty view (`LIMIT 0`) for a source with no staged payload.
fn create_empty_view(conn: &Connection, view: &str, select_list: &str) -> Result<()> {
    let sql = format!("CREATE OR REPLACE TEMP VIEW {view} AS SELECT {select_list} LIMIT 0;");
    conn.execute_batch(&sql)
        .with_context(|| format!("cannot create empty staging view {view}"))
}

/// Run one embedded ETL script, attributing failures to its file name.
fn apply_script(conn: &Connection, name: &str, sql: &str) -> Result<()> {
    conn.execute_batch(sql)
        .with_context(|| format!("ETL script {name} failed"))?;
    tracing::debug!(script = name, "applied warehouse ETL script");
    Ok(())
}

/// Row count of every dimension/fact table (table names are static constants).
fn table_counts(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    let mut counts = BTreeMap::new();
    for table in WAREHOUSE_TABLES {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), (), |row| {
                row.get(0)
            })
            .with_context(|| format!("cannot count warehouse table {table}"))?;
        counts.insert(table.to_string(), u64::try_from(count).unwrap_or(0));
    }
    Ok(counts)
}

/// Quote a string as a DuckDB SQL literal (single quotes doubled).
fn sql_string_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}
