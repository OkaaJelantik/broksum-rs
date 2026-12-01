//! Immutable raw-JSON landing zone (`staging/YYYYMMDD/`) + `_manifest.jsonl`.
//!
//! Raw API responses are saved **byte-for-byte** before any SQL transformation
//! so `warehouse/idx_dw.duckdb` can be deleted and rebuilt from disk at any time:
//!
//! ```text
//! staging/YYYYMMDD/idx_public/stock_summary_eod.json        (IDX S3: all stocks)
//! staging/YYYYMMDD/idx_public/broker_summary_eod.json       (IDX S4: all brokers)
//! staging/YYYYMMDD/api_co_id/orderbook_<slot>_<SYM>.json    (S1: pre_open | mid_day | pre_close)
//! staging/YYYYMMDD/api_co_id/broker_summary_eod_<SYM>.json  (S2: per-stock broker summary)
//! staging/YYYYMMDD/_manifest.jsonl                          (append-only capture log)
//! ```
//!
//! Guarantees:
//! - Atomic writes (`<file>.tmp` -> `rename`) so crashes never leave half-written JSON.
//! - Intraday slots use distinct filenames so `pre_open`, `mid_day`, and `pre_close` never overwrite each other.
//! - [`is_cache_fresh`] enforces the IDX 300-second cache window to avoid redundant polling.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};

/// Sub-directory holding IDX public REST payloads (`S3`, `S4`).
pub const IDX_SOURCE_DIR: &str = "idx_public";
/// Sub-directory holding `api.co.id` payloads (`S1`, `S2`).
pub const API_SOURCE_DIR: &str = "api_co_id";
/// Append-only manifest file name.
pub const MANIFEST_FILE: &str = "_manifest.jsonl";
/// Raw `S3` (`GetStockSummary`) payload file name.
pub const STOCK_SUMMARY_FILE: &str = "stock_summary_eod.json";
/// Raw `S4` (`GetBrokerSummary`) payload file name.
pub const BROKER_SUMMARY_FILE: &str = "broker_summary_eod.json";
/// File-name prefix of raw `S1` orderbook payloads (`orderbook_<slot>_<SYMBOL>.json`).
pub const ORDERBOOK_PREFIX: &str = "orderbook";
/// File-name prefix of raw `S2` per-stock broker summary payloads.
pub const PER_STOCK_BROKSUM_PREFIX: &str = "broker_summary_eod";
/// Volume unit recorded in the manifest for every captured payload (IDX `S3`/`S4`
/// volumes are verified to be shares/lembar; `api.co.id` reuses the same unit).
pub const RAW_VOLUME_UNIT_SHARES: &str = "shares";

/// `<staging_root>/YYYYMMDD`.
pub fn date_dir(staging_root: &Path, date_key: &str) -> PathBuf {
    staging_root.join(date_key.trim())
}

/// `<staging_root>/YYYYMMDD/idx_public`.
pub fn idx_dir(staging_root: &Path, date_key: &str) -> PathBuf {
    date_dir(staging_root, date_key).join(IDX_SOURCE_DIR)
}

/// `<staging_root>/YYYYMMDD/api_co_id`.
pub fn api_dir(staging_root: &Path, date_key: &str) -> PathBuf {
    date_dir(staging_root, date_key).join(API_SOURCE_DIR)
}

/// `staging/YYYYMMDD/idx_public/stock_summary_eod.json` (`S3`).
pub fn stock_summary_path(root: &Path, date_key: &str) -> PathBuf {
    idx_dir(root, date_key).join(STOCK_SUMMARY_FILE)
}

/// `staging/YYYYMMDD/idx_public/broker_summary_eod.json` (`S4`).
pub fn broker_summary_path(root: &Path, date_key: &str) -> PathBuf {
    idx_dir(root, date_key).join(BROKER_SUMMARY_FILE)
}

/// `staging/YYYYMMDD/api_co_id/orderbook_<slot_label>_<SYMBOL>.json` (`S1`).
pub fn orderbook_path(root: &Path, date_key: &str, slot_label: &str, symbol: &str) -> PathBuf {
    api_dir(root, date_key).join(format!(
        "{ORDERBOOK_PREFIX}_{}_{}.json",
        slot_label.trim(),
        symbol.trim()
    ))
}

/// `staging/YYYYMMDD/api_co_id/broker_summary_eod_<SYMBOL>.json` (`S2`).
pub fn per_stock_broksum_path(root: &Path, date_key: &str, symbol: &str) -> PathBuf {
    api_dir(root, date_key).join(format!("{PER_STOCK_BROKSUM_PREFIX}_{}.json", symbol.trim()))
}

/// `staging/YYYYMMDD/_manifest.jsonl`.
pub fn manifest_path(root: &Path, date_key: &str) -> PathBuf {
    date_dir(root, date_key).join(MANIFEST_FILE)
}

/// One `_manifest.jsonl` line: capture metadata sidecar for a staged payload.
///
/// The field set (and order) is frozen by the staging contract; the raw payload
/// itself is never modified to carry this metadata. `records_total` is `None`
/// for endpoints that do not expose one (`S1`, `S2`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Capture time, RFC 3339 with the WIB offset (`+07:00`).
    pub captured_at_wib: String,
    /// `"api_co_id"` or `"idx_public"`.
    pub source: String,
    /// Endpoint path or name, e.g. `/primary/TradingSummary/GetStockSummary`.
    pub endpoint: String,
    /// Slot label: `pre_open|mid_day|pre_close|eod_broksum|eod_idx`.
    pub slot: String,
    /// IDX ticker for per-symbol payloads, `null` for market-wide IDX payloads.
    pub symbol: Option<String>,
    /// HTTP status observed when the payload was captured (`200` for a cache reuse).
    pub http_status: u16,
    /// `recordsTotal` reported by the endpoint when it exposes one.
    pub records_total: Option<i64>,
    /// Path of the staged payload, e.g. `staging/20261120/idx_public/stock_summary_eod.json`.
    pub raw_file: String,
    /// Unit of the volume fields inside the raw payload.
    pub raw_volume_unit: String,
}

/// Write `bytes` to `path` atomically: create missing directories, write
/// `<file>.tmp` in the same directory, `fsync`, then `rename(2)`.
///
/// The payload is stored byte-for-byte (no wrapping, no re-serialization). On any
/// error the temporary file is removed, so a failed capture never leaves a
/// partial payload behind.
pub fn write_raw_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&parent)
        .with_context(|| format!("cannot create staging directory {}", parent.display()))?;

    let file_name = path
        .file_name()
        .ok_or_else(|| anyhow!("cannot stage `{}`: path has no file name", path.display()))?;
    let temp_path = parent.join(format!("{}.tmp", file_name.to_string_lossy()));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(anyhow::Error::new(error))
            .with_context(|| format!("cannot write staging temp file {}", temp_path.display()));
    }

    if let Err(error) = std::fs::rename(&temp_path, path) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(anyhow::Error::new(error))
            .with_context(|| format!("cannot atomically replace {}", path.display()));
    }
    Ok(())
}

/// Append one manifest entry as a single JSON line (creating the date directory
/// and the manifest file on demand).
///
/// Append-only by construction: the file is opened with `append(true)` and prior
/// lines are never read back or rewritten.
pub fn append_manifest(root: &Path, date_key: &str, entry: &ManifestEntry) -> Result<()> {
    let path = manifest_path(root, date_key);
    let parent = path
        .parent()
        .ok_or_else(|| anyhow!("manifest path {} has no parent directory", path.display()))?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("cannot create staging directory {}", parent.display()))?;

    let mut line = serde_json::to_string(entry)
        .context("cannot serialize the staging manifest entry as JSON")?;
    line.push('\n');

    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("cannot open the staging manifest {}", path.display()))?;
    file.write_all(line.as_bytes())
        .with_context(|| format!("cannot append to the staging manifest {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("cannot flush the staging manifest {}", path.display()))?;
    Ok(())
}

/// Read every manifest entry for `date_key`.
///
/// A missing manifest is not an error (it simply means nothing was captured
/// yet). Blank lines are ignored; a malformed line reports its line number.
pub fn read_manifest(root: &Path, date_key: &str) -> Result<Vec<ManifestEntry>> {
    let path = manifest_path(root, date_key);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read the staging manifest {}", path.display()))?;
    let mut entries = Vec::new();
    for (index, line) in raw.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let entry: ManifestEntry = serde_json::from_str(line).with_context(|| {
            format!(
                "staging manifest {} line {} is not a valid manifest entry",
                path.display(),
                index + 1
            )
        })?;
        entries.push(entry);
    }
    Ok(entries)
}

/// `true` when `path` exists and its modification-time age is `<= cache_secs`.
///
/// Implements the IDX `cache-control: public, max-age=300` discipline: while a
/// staged payload is fresh it is reused instead of re-polling IDX. A file with a
/// modification time in the future (clock skew) is treated as fresh. `cache_secs
/// = 0` disables reuse.
pub fn is_cache_fresh(path: &Path, cache_secs: u64) -> bool {
    if cache_secs == 0 {
        return false;
    }
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => metadata,
        _ => return false,
    };
    let modified = match metadata.modified() {
        Ok(modified) => modified,
        Err(_) => return false,
    };
    match SystemTime::now().duration_since(modified) {
        // Age is within the cache window.
        Ok(age) => age <= Duration::from_secs(cache_secs),
        // mtime in the future: treat as fresh rather than re-polling IDX.
        Err(_) => true,
    }
}

/// Read a staged payload's raw bytes.
pub fn read_staged(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("cannot read staged payload {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn entry(raw_file: &str, symbol: Option<&str>) -> ManifestEntry {
        ManifestEntry {
            captured_at_wib: "2026-11-20T16:31:05+07:00".to_string(),
            source: "idx_public".to_string(),
            endpoint: "/primary/TradingSummary/GetStockSummary".to_string(),
            slot: "eod_idx".to_string(),
            symbol: symbol.map(str::to_string),
            http_status: 200,
            records_total: Some(945),
            raw_file: raw_file.to_string(),
            raw_volume_unit: RAW_VOLUME_UNIT_SHARES.to_string(),
        }
    }

    #[test]
    fn path_layout_matches_the_frozen_contract() {
        let root = Path::new("staging");
        assert_eq!(date_dir(root, "20261120"), Path::new("staging/20261120"));
        assert_eq!(
            idx_dir(root, "20261120"),
            Path::new("staging/20261120/idx_public")
        );
        assert_eq!(
            api_dir(root, "20261120"),
            Path::new("staging/20261120/api_co_id")
        );
        assert_eq!(
            stock_summary_path(root, "20261120"),
            Path::new("staging/20261120/idx_public/stock_summary_eod.json")
        );
        assert_eq!(
            broker_summary_path(root, "20261120"),
            Path::new("staging/20261120/idx_public/broker_summary_eod.json")
        );
        assert_eq!(
            orderbook_path(root, "20261120", "pre_open", "BBCA"),
            Path::new("staging/20261120/api_co_id/orderbook_pre_open_BBCA.json")
        );
        assert_eq!(
            per_stock_broksum_path(root, "20261120", "BBCA"),
            Path::new("staging/20261120/api_co_id/broker_summary_eod_BBCA.json")
        );
        assert_eq!(
            manifest_path(root, "20261120"),
            Path::new("staging/20261120/_manifest.jsonl")
        );
    }

    #[test]
    fn atomic_write_is_byte_exact_and_leaves_no_temp_file() {
        let tmp = TempDir::new().unwrap();
        let path = orderbook_path(tmp.path(), "20261120", "pre_open", "BBCA");
        let payload = br#"{"is_success":true,"data":{"symbol":"BBCA"}}"#;

        write_raw_atomic(&path, payload).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), payload);
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "no .tmp file may survive an atomic write"
        );
    }

    #[test]
    fn atomic_write_replaces_an_earlier_payload() {
        let tmp = TempDir::new().unwrap();
        let path = stock_summary_path(tmp.path(), "20261120");
        write_raw_atomic(&path, b"first").unwrap();
        write_raw_atomic(&path, b"second").unwrap();
        assert_eq!(read_staged(&path).unwrap(), b"second");
    }

    #[test]
    fn cache_freshness_distinguishes_fresh_and_stale_files() {
        let tmp = TempDir::new().unwrap();
        let path = stock_summary_path(tmp.path(), "20261120");
        write_raw_atomic(&path, b"{}").unwrap();

        // Freshly written: inside the 300 s window.
        assert!(is_cache_fresh(&path, 300));

        // Backdate the mtime beyond the window.
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(400))
            .unwrap();
        assert!(!is_cache_fresh(&path, 300));

        // A missing file is never fresh.
        assert!(!is_cache_fresh(&tmp.path().join("absent.json"), 300));

        // Teardown: keep the TempDir alive until here.
        drop(file);
    }

    #[test]
    fn multi_slot_paths_are_distinct_and_coexist() {
        let tmp = TempDir::new().unwrap();
        let pre_open = orderbook_path(tmp.path(), "20261120", "pre_open", "BBCA");
        let mid_day = orderbook_path(tmp.path(), "20261120", "mid_day", "BBCA");
        let pre_close = orderbook_path(tmp.path(), "20261120", "pre_close", "BBCA");
        assert_ne!(pre_open, mid_day);
        assert_ne!(mid_day, pre_close);

        write_raw_atomic(&pre_open, b"pre-open").unwrap();
        write_raw_atomic(&mid_day, b"mid-day").unwrap();
        write_raw_atomic(&pre_close, b"pre-close").unwrap();

        assert_eq!(read_staged(&pre_open).unwrap(), b"pre-open");
        assert_eq!(read_staged(&mid_day).unwrap(), b"mid-day");
        assert_eq!(read_staged(&pre_close).unwrap(), b"pre-close");
    }

    #[test]
    fn manifest_round_trip_is_append_only_and_preserves_field_order() {
        let tmp = TempDir::new().unwrap();
        assert!(read_manifest(tmp.path(), "20261120").unwrap().is_empty());

        let first = entry("staging/20261120/idx_public/stock_summary_eod.json", None);
        append_manifest(tmp.path(), "20261120", &first).unwrap();
        let raw_after_first = std::fs::read(manifest_path(tmp.path(), "20261120")).unwrap();

        let mut second = entry(
            "staging/20261120/api_co_id/orderbook_pre_open_BBCA.json",
            Some("BBCA"),
        );
        second.source = "api_co_id".to_string();
        second.slot = "pre_open".to_string();
        second.records_total = None;
        append_manifest(tmp.path(), "20261120", &second).unwrap();

        // Appending never rewrites earlier lines.
        let raw_after_second = std::fs::read(manifest_path(tmp.path(), "20261120")).unwrap();
        assert!(raw_after_second.starts_with(&raw_after_first));

        let entries = read_manifest(tmp.path(), "20261120").unwrap();
        assert_eq!(entries, vec![first, second]);

        let manifest_text = std::fs::read_to_string(manifest_path(tmp.path(), "20261120")).unwrap();
        let first_line = manifest_text.lines().next().unwrap();
        let first_json: serde_json::Value = serde_json::from_str(first_line).unwrap();
        assert!(first_json["symbol"].is_null());
        assert_eq!(first_json["records_total"], 945);
        assert_eq!(first_json["http_status"], 200);

        // Field order is part of the frozen contract (`serde_json::Value` sorts
        // keys, so the order is checked on the serialized line itself).
        let mut previous = 0usize;
        for field in [
            "captured_at_wib",
            "source",
            "endpoint",
            "slot",
            "symbol",
            "http_status",
            "records_total",
            "raw_file",
            "raw_volume_unit",
        ] {
            let needle = format!("\"{field}\"");
            let position = first_line.find(&needle).unwrap_or_else(|| {
                panic!("manifest line is missing field `{field}`: {first_line}")
            });
            assert!(
                position >= previous,
                "manifest field `{field}` is out of the frozen order: {first_line}"
            );
            previous = position;
        }
    }
}
