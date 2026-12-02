use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use broksum_rs::analytics::{self, AnalyzeMode, OutputFormat};
use broksum_rs::config::{AppConfig, Env, Mode};
use broksum_rs::demo_seed;
use broksum_rs::web::routes::{build_router, AppState};

fn make_demo_state(tmp: &TempDir, mode_override: Option<Mode>) -> (AppConfig, Arc<AppState>) {
    let mut cfg = AppConfig::load_default(Env::Dev).unwrap();
    let out_dir = tmp.path().join("demo");
    let report = demo_seed::seed_demo(&cfg, &out_dir).unwrap();
    cfg.warehouse_dir = out_dir.clone();
    cfg.staging_dir = report.staging_dir;
    cfg.db_path = report.db_path;
    let state = Arc::new(AppState {
        cfg: cfg.clone(),
        mode_override,
        static_dir: tmp.path().join("nonexistent_static"),
    });
    (cfg, state)
}

async fn get_json(state: Arc<AppState>, uri: &str) -> (StatusCode, Value) {
    let app = build_router(state);
    let resp = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 10 * 1024 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

#[test]
fn seed_demo_refuses_production_warehouse_and_staging_paths() {
    let cfg = AppConfig::load_default(Env::Dev).unwrap();
    assert!(demo_seed::validate_demo_out_dir(&cfg, PathBuf::from("warehouse").as_path()).is_err());
    assert!(demo_seed::validate_demo_out_dir(&cfg, PathBuf::from("./staging").as_path()).is_err());
    assert!(
        demo_seed::validate_demo_out_dir(&cfg, PathBuf::from("warehouse/sub").as_path()).is_err()
    );
}

#[tokio::test]
async fn web_api_serves_all_10_endpoints_with_exact_cli_parity_and_edge_cases() {
    let tmp = TempDir::new().unwrap();
    let (cfg, state) = make_demo_state(&tmp, None);

    // 1. /api/v1/meta
    let (st, meta) = get_json(state.clone(), "/api/v1/meta").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(meta["mode"], "hybrid_3b");
    assert_eq!(meta["warehouse_ready"], true);
    assert_eq!(meta["latest_trading_date"], 20261201);
    assert_eq!(meta["freshness"]["slots_present"], 5);

    // 2. /api/v1/dates (includes holiday 20261128)
    let (st, dates) = get_json(state.clone(), "/api/v1/dates?limit=10").await;
    assert_eq!(st, StatusCode::OK);
    let arr = dates["dates"].as_array().unwrap();
    assert_eq!(arr.len(), 6);
    let holiday = arr.iter().find(|d| d["date_key"] == 20261128).unwrap();
    assert_eq!(holiday["is_trading_day"], false);

    // 3. /api/v1/watchlist/anomalies + 100% parity with CLI `broksum-rs analyze`
    let (st, wl) = get_json(state.clone(), "/api/v1/watchlist/anomalies?date=20261201").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(wl["mode"], "hybrid_3b");

    let cli_json = analytics::run(
        &cfg,
        AnalyzeMode::Hybrid3b,
        Some("20261201"),
        OutputFormat::Json,
    )
    .unwrap();
    let cli_rows: Vec<Value> = serde_json::from_str(&cli_json).unwrap();
    let api_rows = wl["rows_3b"].as_array().unwrap();
    assert_eq!(api_rows.len(), cli_rows.len());

    let mut api_map = BTreeMap::new();
    for r in api_rows {
        api_map.insert(
            r["stock_code"].as_str().unwrap().to_string(),
            r["label"].as_str().unwrap().to_string(),
        );
    }
    let mut cli_map = BTreeMap::new();
    for r in &cli_rows {
        cli_map.insert(
            r["stock_code"].as_str().unwrap().to_string(),
            r["label"].as_str().unwrap().to_string(),
        );
    }
    assert_eq!(api_map, cli_map, "Web API labels must match CLI 100%");

    // Verify all 5 labels + BBCA sentinel 999999.0 -> ∞ (Offer 0)
    assert_eq!(api_map["BBRI"], "VALID_ACCUMULATION");
    assert_eq!(api_map["BBCA"], "POTENTIAL_FAKE_BID");
    assert_eq!(api_map["BBNI"], "POTENTIAL_FAKE_OFFER");
    assert_eq!(api_map["ITMG"], "INCOMPLETE_DATA");
    assert_eq!(api_map["UNVR"], "NEUTRAL");

    let bbca = api_rows.iter().find(|r| r["stock_code"] == "BBCA").unwrap();
    assert_eq!(bbca["bid_offer_ratio_pre_open"]["is_infinite_bid"], true);
    assert!(bbca["bid_offer_ratio_pre_open"]["value"].is_null());
    assert_eq!(bbca["bid_offer_ratio_pre_open"]["display"], "∞ (Offer 0)");

    // 4. /api/v1/stocks/BBCA/overview
    let (st, ov) = get_json(state.clone(), "/api/v1/stocks/BBCA/overview?date=20261201").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ov["mode"], "hybrid_3b");
    assert_eq!(ov["header"]["stock_code"], "BBCA");

    // 5. /api/v1/stocks/BBCA/orderbook (48 levels)
    let (st, ob) = get_json(
        state.clone(),
        "/api/v1/stocks/BBCA/orderbook?date=20261201&slot=PRE_CLOSE&levels=48",
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ob["total_levels"], 48);
    assert_eq!(ob["levels"].as_array().unwrap().len(), 48);

    // 6. /api/v1/stocks/BBCA/brokers (nullable FirmName -> IDFirm fallback for ZZ)
    let (st, br) = get_json(
        state.clone(),
        "/api/v1/stocks/BBCA/brokers?date=20261201&top=20",
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let zz = br["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id_firm"] == "ZZ")
        .expect("ZZ broker present in BBCA S2");
    assert!(zz["firm_name"].is_null());
    assert_eq!(zz["display_name"], "ZZ");

    // 7. /api/v1/stocks/BBCA/history
    let (st, hist) = get_json(
        state.clone(),
        "/api/v1/stocks/BBCA/history?end_date=20261201&days=5",
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(hist["points"].as_array().unwrap().len(), 5);

    // 8. /api/v1/market/stocks
    let (st, ms) = get_json(
        state.clone(),
        "/api/v1/market/stocks?date=20261201&page=1&page_size=25",
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ms["total"], 945);
    assert_eq!(ms["rows"].as_array().unwrap().len(), 25);
    assert!(!ms["top_foreign_buy"].as_array().unwrap().is_empty());

    // 9. /api/v1/market/brokers
    let (st, mb) = get_json(state.clone(), "/api/v1/market/brokers?date=20261201").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(mb["market_broker_count"], 88);

    // 10. /api/v1/health/warehouse (and fallback when _manifest.jsonl is deleted)
    let (st, hl) = get_json(state.clone(), "/api/v1/health/warehouse?days=10").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(hl["table_counts"].as_array().unwrap().len(), 9);
    assert_eq!(hl["quota"]["used_hits"], 300);

    std::fs::remove_file(cfg.staging_dir.join("20261201/_manifest.jsonl")).unwrap();
    let (st, meta_fb) = get_json(state.clone(), "/api/v1/meta").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(meta_fb["freshness"]["source"], "duckdb_fallback");
    assert_eq!(meta_fb["freshness"]["slots_present"], 5);
}

#[tokio::test]
async fn fallback_3a_and_missing_warehouse_degrade_cleanly() {
    let tmp = TempDir::new().unwrap();
    let (_cfg, state_3a) = make_demo_state(&tmp, Some(Mode::Fallback3a));

    let (st, wl) = get_json(
        state_3a.clone(),
        "/api/v1/watchlist/anomalies?date=20261201",
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(wl["mode"], "fallback_3a");
    assert!(wl.get("rows_3b").is_none());
    assert!(!wl["rows_3a"].as_array().unwrap().is_empty());

    // Missing warehouse DB returns HTTP 200 with warehouse_ready: false
    let empty_tmp = TempDir::new().unwrap();
    let mut empty_cfg = AppConfig::load_default(Env::Dev).unwrap();
    empty_cfg.db_path = empty_tmp.path().join("missing.duckdb");
    empty_cfg.warehouse_dir = empty_tmp.path().to_path_buf();
    empty_cfg.staging_dir = empty_tmp.path().join("staging");
    let empty_state = Arc::new(AppState {
        cfg: empty_cfg,
        mode_override: None,
        static_dir: empty_tmp.path().join("no_static"),
    });
    let (st, meta) = get_json(empty_state.clone(), "/api/v1/meta").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(meta["warehouse_ready"], false);
}
