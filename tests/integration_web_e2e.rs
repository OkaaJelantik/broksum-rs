use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tempfile::TempDir;
use tower::ServiceExt;

use broksum_rs::config::{AppConfig, Env};
use broksum_rs::demo_seed;
use broksum_rs::warehouse;
use broksum_rs::web::routes::{build_router, AppState};

#[tokio::test]
async fn concurrent_warehouse_load_and_ephemeral_readonly_reads_do_not_corrupt_or_deadlock() {
    let tmp = TempDir::new().unwrap();
    let mut cfg = AppConfig::load_default(Env::Dev).unwrap();
    let out_dir = tmp.path().join("demo");
    let report = demo_seed::seed_demo(&cfg, &out_dir).unwrap();
    cfg.warehouse_dir = out_dir;
    cfg.staging_dir = report.staging_dir.clone();
    cfg.db_path = report.db_path.clone();

    let state = Arc::new(AppState {
        cfg: cfg.clone(),
        mode_override: None,
        static_dir: tmp.path().join("no_static"),
    });

    // Spawn concurrent read requests while `warehouse::load` runs on the same DB
    let mut read_handles = Vec::new();
    for _ in 0..8 {
        let st = state.clone();
        read_handles.push(tokio::spawn(async move {
            let app = build_router(st);
            let resp = app
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/watchlist/anomalies?date=20261201")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            resp.status()
        }));
    }

    let load_cfg = cfg.clone();
    let load_handle = tokio::task::spawn_blocking(move || {
        warehouse::load(&load_cfg, Some("20261201"), None, None)
    });

    let load_res = load_handle.await.unwrap();
    assert!(
        load_res.is_ok(),
        "concurrent warehouse::load must succeed with lock retry: {:?}",
        load_res.err()
    );

    for h in read_handles {
        let status = h.await.unwrap();
        assert!(
            status == StatusCode::OK || status == StatusCode::SERVICE_UNAVAILABLE,
            "unexpected status under concurrent lock: {status}"
        );
    }
}

#[tokio::test]
async fn servedir_spa_fallback_and_api_404_separation() {
    let tmp = TempDir::new().unwrap();
    let mut cfg = AppConfig::load_default(Env::Dev).unwrap();
    let out_dir = tmp.path().join("demo");
    let report = demo_seed::seed_demo(&cfg, &out_dir).unwrap();
    cfg.warehouse_dir = out_dir;
    cfg.staging_dir = report.staging_dir;
    cfg.db_path = report.db_path;

    let static_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(
        static_dir.join("index.html"),
        "<!doctype html><html><body>broksum-spa-ok</body></html>",
    )
    .unwrap();

    let state = Arc::new(AppState {
        cfg,
        mode_override: None,
        static_dir,
    });

    // SPA routes serve index.html
    for path in ["/", "/radar", "/stocks/BBCA", "/health"] {
        let resp = build_router(state.clone())
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(
            text.contains("broksum-spa-ok"),
            "missing SPA HTML at {path}"
        );
    }

    // Unknown /api/v1/* returns JSON 404, NOT index.html
    let resp = build_router(state)
        .oneshot(
            Request::builder()
                .uri("/api/v1/does-not-exist")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let val: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(val.get("error").is_some());
}
