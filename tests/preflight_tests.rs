//! Offline `wiremock` tests for the 2-hit preflight gate (`src/preflight.rs`).
//!
//! Covered decision table (spec `preflight-and-config`):
//! - `200`/`200` valid JSON -> `hybrid_3b`, persisted, fixtures on request
//! - `401` -> `fallback_3a`, both statuses recorded, no retry/bypass
//! - `403` -> `fallback_3a`
//! - `500` -> `Err` (non-zero) with the previously persisted mode untouched
//! - missing credential -> fast failure before any HTTP request
//! - exhausted quota -> halt before dispatch
//!
//! Zero live network: every request in this file goes to a `wiremock` server on
//! loopback. The inter-request delay is 0 in tests (it applies to capture loops).
//!
//! Filter note: `cargo test preflight` runs this file because every test name
//! contains `preflight`.

mod common;

use std::path::Path;

use broksum_rs::config::{self, AppConfig, Env, Mode, PipelineState, QuotaLedger};
use broksum_rs::preflight::{
    run_preflight, BROKSUM_LIVE_FIXTURE, ORDERBOOK_LIVE_FIXTURE, PREFLIGHT_AUDIT_FIXTURE,
};
use common::{fixture_text, EnvVar};
use serde_json::json;
use tempfile::TempDir;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TEST_KEY: &str = "test-dev-api-key-not-a-real-secret";

async fn lock_env() -> tokio::sync::MutexGuard<'static, ()> {
    common::async_env_lock().lock().await
}

fn test_config(base_url: &str, root: &Path) -> AppConfig {
    let warehouse_dir = root.join("warehouse");
    AppConfig {
        env: Env::Dev,
        watchlist: config::DEFAULT_WATCHLIST
            .iter()
            .map(|symbol| symbol.to_string())
            .collect(),
        monthly_quota_limit: config::DEFAULT_MONTHLY_QUOTA_LIMIT,
        mode: Mode::Unverified,
        staging_dir: root.join("staging"),
        warehouse_dir: warehouse_dir.clone(),
        db_path: warehouse_dir.join("idx_dw.duckdb"),
        api_co_id_base_url: base_url.to_string(),
        idx_base_url: "https://idx.invalid.example".to_string(),
        request_delay_ms: 0,
        idx_cache_secs: 300,
        web: config::WebConfig::default(),
    }
}

async fn mount_endpoint(server: &MockServer, endpoint: &str, status: u16, body: impl Into<String>) {
    let body = body.into();
    Mock::given(method("GET"))
        .and(path(format!("/idx/v2/{endpoint}/BBCA")))
        .and(header("x-api-co-id", TEST_KEY))
        .respond_with(
            ResponseTemplate::new(status).set_body_raw(body.into_bytes(), "application/json"),
        )
        .mount(server)
        .await;
}

fn orderbook_fixture() -> String {
    fixture_text("api_co_id_orderbook_response.json")
}

fn broksum_fixture() -> String {
    fixture_text("api_co_id_broksum_response.json")
}

fn denial_fixture() -> String {
    fixture_text("api_co_id_401_response.json")
}

#[tokio::test]
async fn preflight_200_200_sets_hybrid_3b_and_persists_verdict() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    let orderbook_body = orderbook_fixture();
    let broksum_body = broksum_fixture();
    mount_endpoint(&server, "orderbook", 200, orderbook_body.clone()).await;
    mount_endpoint(&server, "broker-summary", 200, broksum_body.clone()).await;

    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());

    let report = run_preflight(&cfg, "BBCA", false)
        .await
        .expect("both probes 200/JSON must succeed");

    assert_eq!(report.mode, Mode::Hybrid3b);
    assert!(report.is_hybrid());
    assert_eq!(report.probes.len(), 2);

    let orderbook = &report.probes[0];
    assert_eq!(orderbook.source, "S1");
    assert_eq!(orderbook.status, 200);
    assert_eq!(orderbook.depth_levels, 5, "5 bid + 5 offer levels");
    assert!(
        orderbook.records_total.is_none(),
        "S1 envelope has no recordsTotal"
    );
    assert!(orderbook.captured_at_wib.contains("+07:00"), "WIB RFC3339");
    assert!(orderbook
        .body_excerpt
        .as_deref()
        .unwrap_or_default()
        .contains("is_success"));

    let broksum = &report.probes[1];
    assert_eq!(broksum.source, "S2");
    assert_eq!(broksum.status, 200);
    assert_eq!(report.orderbook_depth_levels(), Some(5));

    // Exactly two hits, both authenticated with the env-var key.
    let requests = server
        .received_requests()
        .await
        .expect("wiremock records requests");
    assert_eq!(requests.len(), 2, "preflight must execute exactly 2 probes");
    let mut paths: Vec<String> = requests
        .iter()
        .map(|request| request.url.path().to_string())
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        vec![
            "/idx/v2/broker-summary/BBCA".to_string(),
            "/idx/v2/orderbook/BBCA".to_string()
        ]
    );
    for request in &requests {
        assert_eq!(
            request
                .headers
                .get("x-api-co-id")
                .map(|value| value.to_str().unwrap()),
            Some(TEST_KEY)
        );
    }

    // Verdict persisted atomically and readable by `effective_mode`.
    let state = config::load_pipeline_state(&cfg.state_path())
        .expect("load persisted state")
        .expect("state must exist after a successful preflight");
    assert_eq!(state.mode, Mode::Hybrid3b);
    assert!(state.verified_at_wib.is_some());
    assert_eq!(state.detail["decision"], "hybrid_3b");
    assert_eq!(state.detail["symbol"], "BBCA");
    assert_eq!(state.detail["http_statuses"], json!([200, 200]));
    assert_eq!(state.detail["probes"].as_array().map(Vec::len), Some(2));
    assert_eq!(cfg.effective_mode().unwrap(), Mode::Hybrid3b);

    // Quota ledger: exactly 2 hits for the current WIB month.
    let ledger = QuotaLedger::open(&cfg.quota_state_path()).unwrap();
    assert_eq!(ledger.count_current_month(), 2);

    // Guardrail: the credential must never reach disk.
    for path in [cfg.state_path(), cfg.quota_state_path()] {
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(
            !raw.contains(TEST_KEY),
            "credential leaked into {}",
            path.display()
        );
    }
    let state_raw = std::fs::read_to_string(cfg.state_path()).unwrap();
    assert!(
        !state_raw.contains("x-api-co-id"),
        "audit state must not echo the credential header"
    );
}

#[tokio::test]
async fn preflight_401_sets_fallback_3a_without_retry() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_endpoint(&server, "orderbook", 401, denial_fixture()).await;
    mount_endpoint(&server, "broker-summary", 401, denial_fixture()).await;

    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());

    let report = run_preflight(&cfg, "BBCA", false)
        .await
        .expect("401 is a denial, not a transport error");

    assert_eq!(report.mode, Mode::Fallback3a);
    assert!(report.is_fallback());
    assert_eq!(report.probes.len(), 2, "both probe statuses are recorded");
    assert!(report.probes.iter().all(|probe| probe.status == 401));
    assert_eq!(report.probes[0].depth_levels, 0, "no orderbook on a 401");

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2, "401 must not trigger any retry");

    let state = config::load_pipeline_state(&cfg.state_path())
        .unwrap()
        .expect("fallback verdict must be persisted");
    assert_eq!(state.mode, Mode::Fallback3a);
    assert_eq!(state.detail["decision"], "fallback_3a");
    assert_eq!(state.detail["http_statuses"], json!([401, 401]));
    assert!(state.detail["reason"]
        .as_str()
        .unwrap_or_default()
        .contains("no bypass"));
    assert_eq!(cfg.effective_mode().unwrap(), Mode::Fallback3a);
    assert_eq!(
        QuotaLedger::open(&cfg.quota_state_path())
            .unwrap()
            .count_current_month(),
        2
    );
}

#[tokio::test]
async fn preflight_403_on_either_probe_sets_fallback_3a() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    // S1 succeeds, S2 is denied: either denial is enough for Option 3A.
    mount_endpoint(&server, "orderbook", 200, orderbook_fixture()).await;
    mount_endpoint(&server, "broker-summary", 403, denial_fixture()).await;

    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());

    let report = run_preflight(&cfg, "BBCA", false)
        .await
        .expect("403 is a denial");
    assert_eq!(report.mode, Mode::Fallback3a);
    assert_eq!(report.probes[0].status, 200);
    assert_eq!(report.probes[1].status, 403);
    assert_eq!(
        config::load_pipeline_state(&cfg.state_path())
            .unwrap()
            .unwrap()
            .detail["http_statuses"],
        json!([200, 403])
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn preflight_500_errors_and_keeps_previous_mode() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_endpoint(
        &server,
        "orderbook",
        500,
        "{\"is_success\":false,\"message\":\"boom\"}",
    )
    .await;
    mount_endpoint(&server, "broker-summary", 200, broksum_fixture()).await;

    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());

    // A previously verified verdict that must survive the inconclusive run.
    let previous = PipelineState {
        mode: Mode::Fallback3a,
        verified_at_wib: Some("2026-11-21T09:00:00+07:00".to_string()),
        detail: json!({"seed": true, "decision": "fallback_3a"}),
    };
    config::save_pipeline_state(&cfg.state_path(), &previous).unwrap();

    let error = run_preflight(&cfg, "BBCA", false)
        .await
        .expect_err("HTTP 500 must make the preflight inconclusive");
    let message = error.to_string();
    assert!(message.contains("inconclusive"), "message: {message}");
    assert!(message.contains("500"), "message: {message}");

    // The previously persisted mode is untouched.
    let state = config::load_pipeline_state(&cfg.state_path())
        .unwrap()
        .expect("previous state must still exist");
    assert_eq!(state, previous, "500 must not overwrite the verdict");
    assert_eq!(cfg.effective_mode().unwrap(), Mode::Fallback3a);

    // Fail fast: the second probe is not dispatched, so no quota hit is wasted.
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    assert_eq!(
        QuotaLedger::open(&cfg.quota_state_path())
            .unwrap()
            .count_current_month(),
        1,
        "the failed outbound attempt is still accounted"
    );
}

#[tokio::test]
async fn preflight_non_json_200_is_inconclusive() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_endpoint(&server, "orderbook", 200, "<html>not json</html>").await;
    mount_endpoint(&server, "broker-summary", 200, broksum_fixture()).await;

    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());
    let error = run_preflight(&cfg, "BBCA", false)
        .await
        .expect_err("200 with a non-JSON body is not a hybrid_3b verdict");
    assert!(error.to_string().contains("inconclusive"));
    assert!(
        !cfg.state_path().exists(),
        "no verdict may be persisted for an inconclusive run"
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn preflight_missing_key_fails_fast_before_any_http() {
    let _env = lock_env().await;
    let _missing = EnvVar::unset("DEV_API_KEY");

    let server = MockServer::start().await;
    mount_endpoint(&server, "orderbook", 200, orderbook_fixture()).await;
    mount_endpoint(&server, "broker-summary", 200, broksum_fixture()).await;

    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());

    let error = run_preflight(&cfg, "BBCA", false)
        .await
        .expect_err("missing DEV_API_KEY must fail fast");
    let message = error.to_string();
    assert!(message.contains("DEV_API_KEY"), "message: {message}");
    assert!(
        message.contains("No HTTP request was attempted"),
        "message: {message}"
    );

    assert!(
        server.received_requests().await.unwrap().is_empty(),
        "no request may be dispatched without a credential"
    );
    assert!(!cfg.state_path().exists());
    assert!(
        !cfg.quota_state_path().exists(),
        "no quota hit may be recorded for a request that never left"
    );
}

#[tokio::test]
async fn preflight_quota_cap_halts_before_dispatch() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    mount_endpoint(&server, "orderbook", 200, orderbook_fixture()).await;
    mount_endpoint(&server, "broker-summary", 200, broksum_fixture()).await;

    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());

    // The account is already at the monthly cap.
    let month = config::current_month_key();
    std::fs::create_dir_all(&cfg.warehouse_dir).unwrap();
    std::fs::write(
        cfg.quota_state_path(),
        format!(
            "{{\"version\":1,\"hits_by_month\":{{\"{month}\":{}}}}}\n",
            cfg.monthly_quota_limit
        ),
    )
    .unwrap();

    let error = run_preflight(&cfg, "BBCA", false)
        .await
        .expect_err("an exhausted quota must halt the preflight");
    assert!(
        error.to_string().contains("quota guardrail"),
        "error: {error}"
    );
    assert!(
        server.received_requests().await.unwrap().is_empty(),
        "no request may be dispatched past the quota cap"
    );
    assert!(!cfg.state_path().exists());
}

#[tokio::test]
async fn preflight_save_fixtures_writes_live_bodies_and_audit() {
    let _env = lock_env().await;
    let _key = EnvVar::set("DEV_API_KEY", TEST_KEY);

    let server = MockServer::start().await;
    let orderbook_body = orderbook_fixture();
    let broksum_body = broksum_fixture();
    mount_endpoint(&server, "orderbook", 200, orderbook_body.clone()).await;
    mount_endpoint(&server, "broker-summary", 200, broksum_body.clone()).await;

    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());

    // Capture into a temporary directory instead of the repository fixtures.
    let fixture_root = TempDir::new().unwrap();
    let _fixtures_override = EnvVar::set(
        "BROKSUM_FIXTURES_DIR",
        fixture_root.path().to_str().expect("utf-8 temp path"),
    );

    let report = run_preflight(&cfg, "BBCA", true)
        .await
        .expect("preflight with --save-fixtures");
    assert_eq!(report.mode, Mode::Hybrid3b);

    let orderbook_path = fixture_root.path().join(ORDERBOOK_LIVE_FIXTURE);
    let broksum_path = fixture_root.path().join(BROKSUM_LIVE_FIXTURE);
    let audit_path = fixture_root.path().join(PREFLIGHT_AUDIT_FIXTURE);
    for path in [&orderbook_path, &broksum_path, &audit_path] {
        assert!(path.is_file(), "expected fixture {}", path.display());
    }

    // Raw, unmodified bodies are saved verbatim.
    assert_eq!(
        std::fs::read_to_string(&orderbook_path).unwrap(),
        orderbook_body
    );
    assert_eq!(
        std::fs::read_to_string(&broksum_path).unwrap(),
        broksum_body
    );

    // The audit record carries statuses, WIB timestamps and the decision.
    let audit: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&audit_path).unwrap()).unwrap();
    assert_eq!(audit["mode"], "hybrid_3b");
    assert_eq!(audit["preflight"], "api_co_id_two_hit");
    let probes = audit["probes"].as_array().expect("audit probes");
    assert_eq!(probes.len(), 2);
    assert!(probes.iter().all(|probe| probe["captured_at_wib"]
        .as_str()
        .unwrap()
        .contains("+07:00")));
    assert!(!std::fs::read_to_string(&audit_path)
        .unwrap()
        .contains(TEST_KEY));
}

#[tokio::test]
async fn preflight_rejects_invalid_symbol_before_any_http() {
    let _env = lock_env().await;
    let _missing = EnvVar::unset("DEV_API_KEY");

    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&server.uri(), tmp.path());

    let error = run_preflight(&cfg, "BBCA.JK", false)
        .await
        .expect_err("non-ALNUM ticker must be rejected");
    assert!(error.to_string().contains("invalid preflight symbol"));
    assert!(server.received_requests().await.unwrap().is_empty());
}
