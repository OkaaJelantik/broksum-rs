//! Offline demo & QA bundle generator (`broksum-rs seed-demo --out-dir <dir>`).
//!
//! Builds a self-contained warehouse + staging bundle purely from
//! `tests/fixtures/` (0 live HTTP calls, 0 API quota spent) with:
//! - 5 trading days + 1 holiday (`20261128`, `IsTradingDay = false`)
//! - All 945 IDX stocks (S3) and 88 IDX brokers (S4)
//! - All 5 anomaly labels on `20261201`:
//!   - `VALID_ACCUMULATION`: `BBRI`, `BMRI`, `ASII`, `ADRO`
//!   - `POTENTIAL_FAKE_BID`: `BBCA` (with `pre_open` `asks: []` -> `999999.0` sentinel), `TLKM`
//!   - `POTENTIAL_FAKE_OFFER`: `BBNI`
//!   - `INCOMPLETE_DATA`: `ITMG` (`mid_day` omitted -> 2/3 snapshots)
//!   - `NEUTRAL`: `UNVR`, `ICBP`, `INDF`, `PTBA`, `ANTM`, `KLBF`, `SMGR`
//! - 48-level orderbook for `BBCA` + broker `ZZ` (absent from S4) for `FirmName = NULL` fallback.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use crate::config::{self, AppConfig, Mode, PipelineState, DEFAULT_WATCHLIST};
use crate::staging::{self, ManifestEntry, RAW_VOLUME_UNIT_SHARES};
use crate::warehouse;

/// Summary returned by [`seed_demo`].
#[derive(Clone, Debug)]
pub struct SeedDemoReport {
    pub out_dir: PathBuf,
    pub db_path: PathBuf,
    pub staging_dir: PathBuf,
    pub dates_loaded: Vec<String>,
    pub table_counts: BTreeMap<String, u64>,
}

/// Normalize a path lexically (resolving `.` and `..` without requiring existence).
fn normalize_lexical(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut parts: Vec<Component<'_>> = Vec::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(parts.last(), Some(Component::Normal(_))) {
                    parts.pop();
                }
            }
            other => parts.push(other),
        }
    }
    parts.iter().collect()
}

fn is_same_or_inside(candidate: &Path, forbidden: &Path) -> bool {
    let c = normalize_lexical(candidate);
    let f = normalize_lexical(forbidden);
    c == f || c.starts_with(&f)
}

/// Reject `--out-dir` targets that point to production `warehouse` or `staging` directories.
pub fn validate_demo_out_dir(cfg: &AppConfig, out_dir: &Path) -> Result<()> {
    if out_dir.as_os_str().is_empty() {
        bail!("--out-dir cannot be empty");
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let forbidden_roots = [
        PathBuf::from("warehouse"),
        PathBuf::from("staging"),
        cwd.join("warehouse"),
        cwd.join("staging"),
        cfg.warehouse_dir.clone(),
        cfg.staging_dir.clone(),
    ];
    for root in &forbidden_roots {
        if is_same_or_inside(out_dir, root) {
            bail!(
                "refusing --out-dir `{}`: cannot overwrite or write inside production directory `{}`",
                out_dir.display(),
                root.display()
            );
        }
    }
    Ok(())
}

fn resolve_fixture(name: &str) -> Result<PathBuf> {
    let direct = PathBuf::from("tests/fixtures").join(name);
    if direct.is_file() {
        return Ok(direct);
    }
    let from_manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    if from_manifest.is_file() {
        return Ok(from_manifest);
    }
    bail!("cannot locate fixture `{name}` in tests/fixtures/")
}

#[derive(Clone, Copy)]
enum LabelProfile {
    ValidAccum,
    FakeBid,
    FakeOffer,
    Incomplete,
    Neutral,
}

fn profile_for(code: &str, day_idx: usize) -> LabelProfile {
    if day_idx == 5 {
        // Latest trading day (20261201): deterministic 5-label coverage
        match code {
            "BBRI" | "BMRI" | "ASII" | "ADRO" => LabelProfile::ValidAccum,
            "BBCA" | "TLKM" => LabelProfile::FakeBid,
            "BBNI" => LabelProfile::FakeOffer,
            "ITMG" => LabelProfile::Incomplete,
            _ => LabelProfile::Neutral,
        }
    } else {
        // Earlier days vary cleanly so Chart C multi-day history shows progression
        match (code, day_idx % 3) {
            ("BBCA", 0) => LabelProfile::Neutral,
            ("BBCA", 1) => LabelProfile::ValidAccum,
            ("BBCA", 2) => LabelProfile::FakeOffer,
            ("BBRI", _) => LabelProfile::ValidAccum,
            ("TLKM", 0) => LabelProfile::Neutral,
            ("TLKM", _) => LabelProfile::FakeBid,
            ("BBNI", 1) => LabelProfile::FakeOffer,
            _ => LabelProfile::Neutral,
        }
    }
}

fn stock_base_price(code: &str) -> f64 {
    match code {
        "BBCA" => 9550.0,
        "BBRI" => 4250.0,
        "BMRI" => 6075.0,
        "BBNI" => 4850.0,
        "TLKM" => 2780.0,
        "ASII" => 5075.0,
        "UNVR" => 1850.0,
        "ICBP" => 11400.0,
        "INDF" => 7600.0,
        "ADRO" => 2440.0,
        "PTBA" => 2870.0,
        "ITMG" => 25450.0,
        "ANTM" => 1575.0,
        "KLBF" => 1470.0,
        "SMGR" => 3240.0,
        _ => 1000.0,
    }
}

fn build_s1_payload(
    code: &str,
    slot_label: &str,
    date_iso: &str,
    base_px: f64,
    profile: LabelProfile,
    day_idx: usize,
) -> Value {
    let time_hms = match slot_label {
        "pre_open" => "08:55:02",
        "mid_day" => "12:00:03",
        _ => "15:55:02",
    };
    let as_of = format!("{date_iso}T{time_hms}+07:00");
    let tick = if base_px >= 5000.0 { 25.0 } else { 10.0 };

    // Sentinel 999999.0 edge case: BBCA pre_open on latest day has OfferVolumeLot = 0
    if code == "BBCA" && slot_label == "pre_open" && day_idx == 5 {
        let bids: Vec<Value> = (0..48)
            .map(|i| {
                json!({
                    "price": base_px - (i as f64) * tick,
                    "lot": 32000_i64.saturating_sub((i as i64) * 520).max(250),
                    "frequency": 120 + i,
                    "change_pct": -1.05
                })
            })
            .collect();
        return json!({
            "is_success": true,
            "message": "Success",
            "data": {
                "message": "Successfully retrieved orderbook",
                "data": {
                    "symbol": code,
                    "last": base_px,
                    "bids": bids,
                    "asks": []
                },
                "meta": {
                    "count": 1,
                    "cursor": null,
                    "as_of": as_of
                }
            }
        });
    }

    let (bid_mult, ask_mult) = match (profile, slot_label) {
        (LabelProfile::ValidAccum, _) => (3.0, 1.0),
        (LabelProfile::FakeBid, "pre_open") | (LabelProfile::FakeBid, "mid_day") => (2.8, 1.0),
        (LabelProfile::FakeBid, _) => (1.12, 1.0),
        (LabelProfile::FakeOffer, "pre_open") | (LabelProfile::FakeOffer, "mid_day") => (0.4, 1.0),
        (LabelProfile::FakeOffer, _) => (0.85, 1.0),
        _ => (1.25, 1.0),
    };

    let levels = if code == "BBCA" { 48 } else { 12 };
    let mut bids = Vec::with_capacity(levels);
    let mut asks = Vec::with_capacity(levels);
    for i in 0..levels {
        let base_lot = 18000.0 - (i as f64) * 280.0;
        let blot = (base_lot * bid_mult).max(200.0).round() as i64;
        let alot = (base_lot * ask_mult).max(200.0).round() as i64;
        bids.push(json!({
            "price": base_px - ((i + 1) as f64) * tick,
            "lot": blot,
            "frequency": 95 + i * 3,
            "change_pct": -0.5
        }));
        asks.push(json!({
            "price": base_px + ((i + 1) as f64) * tick,
            "lot": alot,
            "frequency": 80 + i * 2,
            "change_pct": 0.5
        }));
    }

    json!({
        "is_success": true,
        "message": "Success",
        "data": {
            "message": "Successfully retrieved orderbook",
            "data": {
                "symbol": code,
                "last": base_px,
                "bids": bids,
                "asks": asks
            },
            "meta": {
                "count": 1,
                "cursor": null,
                "as_of": as_of
            }
        }
    })
}

fn build_s2_payload(code: &str, date_iso: &str, base_px: f64, profile: LabelProfile) -> Value {
    // Brokers: ZZ is intentionally absent from S4 so Dim_Broker.FirmName stays NULL!
    let (buyers, sellers): (Vec<(&str, i64)>, Vec<(&str, i64)>) = match profile {
        LabelProfile::ValidAccum => (
            vec![
                ("YP", 38500),
                ("PD", 31200),
                ("XL", 26800),
                ("CC", 12400),
                ("SQ", 8100),
            ],
            vec![
                ("AK", -14200),
                ("BK", -11500),
                ("ZP", -8500),
                ("KZ", -4200),
                ("ZZ", -2100),
            ],
        ),
        LabelProfile::FakeBid => (
            vec![
                ("YP", 7450),
                ("PD", 5890),
                ("XL", 5080),
                ("CC", 3420),
                ("SQ", 2910),
            ],
            vec![
                ("AK", -18920),
                ("BK", -12640),
                ("ZP", -10330),
                ("KZ", -6150),
                ("ZZ", -4800),
            ],
        ),
        LabelProfile::FakeOffer => (
            vec![
                ("AZ", 21400),
                ("CP", 16300),
                ("AI", 11000),
                ("YP", 5200),
                ("PD", 3100),
            ],
            vec![
                ("KZ", -7800),
                ("BK", -6200),
                ("CC", -5300),
                ("XL", -2900),
                ("ZZ", -1800),
            ],
        ),
        LabelProfile::Incomplete => (
            vec![("YP", 900), ("PD", 700), ("XL", 500)],
            vec![("AK", -800), ("BK", -650), ("ZP", -500)],
        ),
        LabelProfile::Neutral => (
            vec![("YP", 8200), ("PD", 6400), ("XL", 5100), ("CC", 3200)],
            vec![("AK", -8100), ("BK", -6300), ("ZP", -5000), ("ZZ", -3100)],
        ),
    };

    let mut rows = Vec::new();
    for (bcode, lot) in buyers {
        let px = base_px - 15.0;
        rows.push(json!({
            "broker_code": bcode,
            "investor_group": "Local",
            "side": "BUY",
            "net_value": (lot as f64) * 100.0 * px,
            "net_volume": lot * 100,
            "net_lot": lot,
            "avg_price": px,
            "frequency": 420
        }));
    }
    for (bcode, lot) in sellers {
        let px = base_px + 20.0;
        rows.push(json!({
            "broker_code": bcode,
            "investor_group": "Foreign",
            "side": "SELL",
            "net_value": (lot as f64) * 100.0 * px,
            "net_volume": lot * 100,
            "net_lot": lot,
            "avg_price": px,
            "frequency": 390
        }));
    }

    json!({
        "is_success": true,
        "message": "Success",
        "data": {
            "message": format!("Successfully retrieved {} broker(s)", rows.len()),
            "data": rows,
            "symbol": code,
            "date": date_iso,
            "meta": {
                "count": rows.len(),
                "cursor": null,
                "as_of": format!("{date_iso}T16:30:00+07:00")
            }
        }
    })
}

fn adjust_s3_payload(base_s3: &Value, day_idx: usize) -> Value {
    let mut cloned = base_s3.clone();
    if let Some(arr) = cloned.get_mut("data").and_then(|v| v.as_array_mut()) {
        for item in arr.iter_mut() {
            let Some(code) = item
                .get("StockCode")
                .and_then(|v| v.as_str())
                .map(str::to_string)
            else {
                continue;
            };
            if DEFAULT_WATCHLIST.contains(&code.as_str()) {
                let prev = stock_base_price(&code);
                let profile = profile_for(&code, day_idx);
                let (close, fbuy, fsell, bbid_lot, boff_lot, nonreg_lot) = match profile {
                    LabelProfile::ValidAccum => (
                        (prev * 1.016).round(),
                        148250.0,
                        63650.0,
                        42000.0,
                        17500.0,
                        11983.96,
                    ),
                    LabelProfile::FakeBid => (
                        (prev * 0.9895).round(),
                        43767.0,
                        91967.0,
                        28000.0,
                        15100.0,
                        8287.67,
                    ),
                    LabelProfile::FakeOffer => (
                        (prev * 1.0082).round(),
                        62400.0,
                        31200.0,
                        11000.0,
                        25000.0,
                        412.50,
                    ),
                    LabelProfile::Incomplete => (prev, 18200.0, 20000.0, 9000.0, 8000.0, 0.0),
                    LabelProfile::Neutral => (
                        (prev * 1.003).round(),
                        42000.0,
                        36500.0,
                        18500.0,
                        15000.0,
                        1240.0,
                    ),
                };
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("Previous".into(), json!(prev));
                    obj.insert("OpenPrice".into(), json!(prev));
                    obj.insert("Close".into(), json!(close));
                    obj.insert("High".into(), json!(close.max(prev) + 50.0));
                    obj.insert("Low".into(), json!(close.min(prev) - 40.0));
                    obj.insert("ForeignBuy".into(), json!(fbuy * 100.0));
                    obj.insert("ForeignSell".into(), json!(fsell * 100.0));
                    obj.insert("Bid".into(), json!(close - 10.0));
                    obj.insert("BidVolume".into(), json!(bbid_lot * 100.0));
                    obj.insert("Offer".into(), json!(close + 10.0));
                    obj.insert("OfferVolume".into(), json!(boff_lot * 100.0));
                    obj.insert("NonRegularVolume".into(), json!(nonreg_lot * 100.0));
                }
            }
        }
    }
    cloned
}

/// Generate an isolated demo bundle in `out_dir` from local fixtures.
pub fn seed_demo(cfg: &AppConfig, out_dir: &Path) -> Result<SeedDemoReport> {
    validate_demo_out_dir(cfg, out_dir)?;

    let s3_raw_bytes = std::fs::read(resolve_fixture("idx_stock_summary_eod.json")?)?;
    let s4_raw_bytes = std::fs::read(resolve_fixture("idx_broker_summary_eod.json")?)?;
    let s3_holiday_bytes = std::fs::read(resolve_fixture("idx_stock_summary_holiday.json")?)?;
    let s4_holiday_bytes = std::fs::read(resolve_fixture("idx_broker_summary_holiday.json")?)?;
    let s3_base: Value = serde_json::from_slice(&s3_raw_bytes)
        .context("cannot parse idx_stock_summary_eod.json fixture")?;

    let staging_dir = out_dir.join("staging");
    let db_path = out_dir.join("idx_dw.duckdb");
    if db_path.exists() {
        std::fs::remove_file(&db_path)
            .with_context(|| format!("cannot replace existing demo DB {}", db_path.display()))?;
    }
    std::fs::create_dir_all(&staging_dir)?;

    let days: [(&str, &str, bool); 6] = [
        ("20261125", "2026-11-25", true),
        ("20261126", "2026-11-26", true),
        ("20261127", "2026-11-27", true),
        ("20261128", "2026-11-28", false), // Saturday holiday (IsTradingDay = false)
        ("20261130", "2026-11-30", true),
        ("20261201", "2026-12-01", true),
    ];

    let mut demo_cfg = cfg.clone();
    demo_cfg.staging_dir = staging_dir.clone();
    demo_cfg.warehouse_dir = out_dir.to_path_buf();
    demo_cfg.db_path = db_path.clone();

    let mut last_counts = BTreeMap::new();
    let mut loaded_dates = Vec::new();

    for (day_idx, (date_key, date_iso, is_trading)) in days.iter().enumerate() {
        let manifest_file = staging::manifest_path(&staging_dir, date_key);
        if manifest_file.exists() {
            let _ = std::fs::remove_file(&manifest_file);
        }

        if !*is_trading {
            let s3_p = staging::stock_summary_path(&staging_dir, date_key);
            let s4_p = staging::broker_summary_path(&staging_dir, date_key);
            staging::write_raw_atomic(&s3_p, &s3_holiday_bytes)?;
            staging::write_raw_atomic(&s4_p, &s4_holiday_bytes)?;
            staging::append_manifest(
                &staging_dir,
                date_key,
                &ManifestEntry {
                    captured_at_wib: format!("{date_iso}T21:55:04+07:00"),
                    source: "idx_public".to_string(),
                    endpoint: "/primary/TradingSummary/GetStockSummary".to_string(),
                    slot: "eod_idx".to_string(),
                    symbol: None,
                    http_status: 200,
                    records_total: Some(0),
                    raw_file: s3_p.to_string_lossy().into_owned(),
                    raw_volume_unit: RAW_VOLUME_UNIT_SHARES.to_string(),
                },
            )?;
            staging::append_manifest(
                &staging_dir,
                date_key,
                &ManifestEntry {
                    captured_at_wib: format!("{date_iso}T21:55:06+07:00"),
                    source: "idx_public".to_string(),
                    endpoint: "/primary/TradingSummary/GetBrokerSummary".to_string(),
                    slot: "eod_idx".to_string(),
                    symbol: None,
                    http_status: 200,
                    records_total: Some(0),
                    raw_file: s4_p.to_string_lossy().into_owned(),
                    raw_volume_unit: RAW_VOLUME_UNIT_SHARES.to_string(),
                },
            )?;
        } else {
            // S3 + S4
            let s3_val = adjust_s3_payload(&s3_base, day_idx);
            let s3_p = staging::stock_summary_path(&staging_dir, date_key);
            let s4_p = staging::broker_summary_path(&staging_dir, date_key);
            staging::write_raw_atomic(&s3_p, &serde_json::to_vec(&s3_val)?)?;
            staging::write_raw_atomic(&s4_p, &s4_raw_bytes)?;
            staging::append_manifest(
                &staging_dir,
                date_key,
                &ManifestEntry {
                    captured_at_wib: format!("{date_iso}T21:55:04+07:00"),
                    source: "idx_public".to_string(),
                    endpoint: "/primary/TradingSummary/GetStockSummary".to_string(),
                    slot: "eod_idx".to_string(),
                    symbol: None,
                    http_status: 200,
                    records_total: Some(945),
                    raw_file: s3_p.to_string_lossy().into_owned(),
                    raw_volume_unit: RAW_VOLUME_UNIT_SHARES.to_string(),
                },
            )?;
            staging::append_manifest(
                &staging_dir,
                date_key,
                &ManifestEntry {
                    captured_at_wib: format!("{date_iso}T21:55:06+07:00"),
                    source: "idx_public".to_string(),
                    endpoint: "/primary/TradingSummary/GetBrokerSummary".to_string(),
                    slot: "eod_idx".to_string(),
                    symbol: None,
                    http_status: 200,
                    records_total: Some(88),
                    raw_file: s4_p.to_string_lossy().into_owned(),
                    raw_volume_unit: RAW_VOLUME_UNIT_SHARES.to_string(),
                },
            )?;

            // S1 (3 slots) + S2 (EOD) for all 15 watchlist symbols
            for code in DEFAULT_WATCHLIST {
                let prof = profile_for(code, day_idx);
                let base_px = stock_base_price(code);
                for slot_label in ["pre_open", "mid_day", "pre_close"] {
                    if matches!(prof, LabelProfile::Incomplete) && slot_label == "mid_day" {
                        // Intentionally omit mid_day for ITMG so INCOMPLETE_DATA appears
                        continue;
                    }
                    let s1_val =
                        build_s1_payload(code, slot_label, date_iso, base_px, prof, day_idx);
                    let s1_p = staging::orderbook_path(&staging_dir, date_key, slot_label, code);
                    staging::write_raw_atomic(&s1_p, &serde_json::to_vec(&s1_val)?)?;
                    let hhmmss = match slot_label {
                        "pre_open" => "08:55:02",
                        "mid_day" => "12:00:03",
                        _ => "15:55:02",
                    };
                    staging::append_manifest(
                        &staging_dir,
                        date_key,
                        &ManifestEntry {
                            captured_at_wib: format!("{date_iso}T{hhmmss}+07:00"),
                            source: "api_co_id".to_string(),
                            endpoint: format!("/idx/v2/orderbook/{code}"),
                            slot: slot_label.to_string(),
                            symbol: Some(code.to_string()),
                            http_status: 200,
                            records_total: None,
                            raw_file: s1_p.to_string_lossy().into_owned(),
                            raw_volume_unit: "lot".to_string(),
                        },
                    )?;
                }

                let s2_val = build_s2_payload(code, date_iso, base_px, prof);
                let s2_p = staging::per_stock_broksum_path(&staging_dir, date_key, code);
                staging::write_raw_atomic(&s2_p, &serde_json::to_vec(&s2_val)?)?;
                staging::append_manifest(
                    &staging_dir,
                    date_key,
                    &ManifestEntry {
                        captured_at_wib: format!("{date_iso}T16:30:05+07:00"),
                        source: "api_co_id".to_string(),
                        endpoint: format!("/idx/v2/broker-summary/{code}"),
                        slot: "eod_broksum".to_string(),
                        symbol: Some(code.to_string()),
                        http_status: 200,
                        records_total: None,
                        raw_file: s2_p.to_string_lossy().into_owned(),
                        raw_volume_unit: "lot".to_string(),
                    },
                )?;
            }
        }

        let report = warehouse::load(
            &demo_cfg,
            Some(date_key),
            Some(&staging_dir),
            Some(&db_path),
        )?;
        last_counts = report.table_counts;
        loaded_dates.push(date_key.to_string());
    }

    // Persist realistic pipeline_state.json + quota_state.json in out_dir
    let state = PipelineState {
        mode: Mode::Hybrid3b,
        verified_at_wib: Some("2026-11-22T07:43:04+07:00".to_string()),
        detail: json!({
            "decision": "hybrid_3b",
            "env": "dev",
            "http_statuses": [200, 200],
            "orderbook_depth_levels": 48,
            "preflight": "api_co_id_two_hit",
            "symbol": "BBCA",
            "reason": "both probes returned HTTP 200 with valid JSON (S1 depth levels: 48)"
        }),
    };
    config::save_pipeline_state(&out_dir.join("pipeline_state.json"), &state)?;

    let month_now = config::current_month_key();
    let quota_json = json!({
        "version": 1,
        "hits_by_month": {
            month_now: 300,
            "2026-12": 300
        }
    });
    let quota_bytes = serde_json::to_vec_pretty(&quota_json)?;
    std::fs::write(out_dir.join("quota_state.json"), quota_bytes)?;

    Ok(SeedDemoReport {
        out_dir: out_dir.to_path_buf(),
        db_path,
        staging_dir,
        dates_loaded: loaded_dates,
        table_counts: last_counts,
    })
}
