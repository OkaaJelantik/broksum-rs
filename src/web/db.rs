//! Ephemeral read-only DuckDB access with bidirectional lock-retry.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use duckdb::{AccessMode, Config, Connection};

use crate::analytics;
use crate::warehouse;

/// Structured database access error mapped to HTTP status codes by handlers.
#[derive(Debug)]
pub enum DbError {
    MissingWarehouse(PathBuf),
    BusyLocked(String),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for DbError {
    fn from(value: anyhow::Error) -> Self {
        DbError::Other(value)
    }
}

/// Ensure analytics views (`vw_orderbook_ratio_3b`, `vw_daily_anomaly_3b`,
/// `vw_daily_market_3a`) exist on `db_path` once at `serve` startup.
///
/// If the DB does not exist yet, returns `Ok(())` so `serve` starts cleanly
/// with `warehouse_ready: false`.
pub fn ensure_views_if_missing(db_path: &Path) -> Result<()> {
    if !db_path.is_file() {
        return Ok(());
    }
    let ro_cfg = Config::default()
        .access_mode(AccessMode::ReadOnly)
        .context("cannot configure DuckDB read-only mode")?;
    let missing = {
        let conn = Connection::open_with_flags(db_path, ro_cfg).with_context(|| {
            format!(
                "cannot open DuckDB {} to check analytics views",
                db_path.display()
            )
        })?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM duckdb_views() WHERE view_name IN \
                 ('vw_orderbook_ratio_3b', 'vw_daily_anomaly_3b', 'vw_daily_market_3a')",
                (),
                |row| row.get(0),
            )
            .unwrap_or(0);
        count < 3
    };
    if missing {
        tracing::info!(
            db = %db_path.display(),
            "initializing missing analytics views once before entering read-only serve mode"
        );
        let rw_conn = warehouse::connect(db_path)?;
        analytics::ensure_views(&rw_conn)?;
    }
    Ok(())
}

/// Run a read-only DuckDB query in `spawn_blocking` using an ephemeral
/// `AccessMode::ReadOnly` connection (`open -> query -> drop`), retrying up to
/// 8 times (~3s total) if `broksum-rs load` holds the write lock.
pub async fn query_readonly<T, F>(db_path: PathBuf, f: F) -> Result<T, DbError>
where
    T: Send + 'static,
    F: FnOnce(&Connection) -> Result<T> + Send + 'static,
{
    if !db_path.is_file() {
        return Err(DbError::MissingWarehouse(db_path));
    }

    tokio::task::spawn_blocking(move || -> Result<T, DbError> {
        let backoff_ms: [u64; 7] = [60, 120, 200, 350, 500, 700, 1000];
        let pid = u64::from(std::process::id());

        for attempt in 0..=backoff_ms.len() {
            let cfg = Config::default()
                .access_mode(AccessMode::ReadOnly)
                .map_err(|e| DbError::Other(anyhow::anyhow!(e)))?;
            match Connection::open_with_flags(&db_path, cfg) {
                Ok(conn) => {
                    return f(&conn).map_err(DbError::Other);
                }
                Err(err) if warehouse::is_duckdb_lock_error(&err) => {
                    if attempt == backoff_ms.len() {
                        return Err(DbError::BusyLocked(format!(
                            "DuckDB warehouse {} is currently locked by another process: {err}",
                            db_path.display()
                        )));
                    }
                    let jitter = (pid ^ (attempt as u64 + 1)) % 25;
                    std::thread::sleep(Duration::from_millis(backoff_ms[attempt] + jitter));
                }
                Err(err) => {
                    return Err(DbError::Other(anyhow::Error::new(err).context(format!(
                        "cannot open DuckDB warehouse {} in read-only mode",
                        db_path.display()
                    ))));
                }
            }
        }
        unreachable!()
    })
    .await
    .map_err(|e| DbError::Other(anyhow::anyhow!("blocking query task failed: {e}")))?
}
