//! Offline tests for `src/config.rs`: TOML loading/validation, credential
//! resolution + redaction, pipeline-state persistence and the monthly quota
//! ledger. No network access.
//!
//! Filter note: `cargo test config` runs this file because every test name
//! contains `config`.

mod common;

use std::path::PathBuf;
use std::sync::MutexGuard;

use broksum_rs::config::{
    self, AppConfig, Env, Mode, PipelineState, QuotaLedger, WebConfig, DEFAULT_MONTHLY_QUOTA_LIMIT,
    DEFAULT_REQUEST_DELAY_MS, DEFAULT_WEB_HOST, DEFAULT_WEB_PORT, DEFAULT_WEB_STATIC_DIR,
};
use common::{workspace_path, EnvVar};
use serde_json::json;
use tempfile::TempDir;

fn lock_env() -> MutexGuard<'static, ()> {
    common::env_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write_config(tmp: &TempDir, body: &str) -> PathBuf {
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, body).expect("write temp config");
    path
}

fn load_toml(body: &str, env: Env) -> anyhow::Result<AppConfig> {
    let tmp = TempDir::new().expect("tempdir");
    let path = write_config(&tmp, body);
    AppConfig::load(Some(&path), env)
}

fn test_config(tmp: &TempDir, mode: Mode) -> AppConfig {
    let warehouse_dir = tmp.path().join("warehouse");
    AppConfig {
        env: Env::Dev,
        watchlist: vec!["BBCA".to_string(), "TLKM".to_string()],
        monthly_quota_limit: DEFAULT_MONTHLY_QUOTA_LIMIT,
        mode,
        staging_dir: tmp.path().join("staging"),
        warehouse_dir: warehouse_dir.clone(),
        db_path: warehouse_dir.join("idx_dw.duckdb"),
        api_co_id_base_url: "https://use.api.co.id".to_string(),
        idx_base_url: "https://www.idx.co.id".to_string(),
        request_delay_ms: 0,
        idx_cache_secs: 300,
        web: WebConfig::default(),
    }
}

#[test]
fn config_example_loads_with_spec_defaults() {
    let _lock = lock_env();
    let path = workspace_path("config/config.example.toml");
    let cfg = AppConfig::load(Some(&path), Env::Dev).expect("example config must load");

    // 15-stock cross-sector watchlist.
    assert_eq!(cfg.watchlist.len(), 15);
    let expected = [
        "BBCA", "BBRI", "BMRI", "BBNI", "TLKM", "ASII", "UNVR", "ICBP", "INDF", "ADRO", "PTBA",
        "ITMG", "ANTM", "KLBF", "SMGR",
    ];
    assert_eq!(cfg.watchlist, expected.map(str::to_string).to_vec());
    // Cross-sector coverage sanity check.
    for sector_sanity in ["BBCA", "TLKM", "UNVR", "ADRO", "ANTM", "SMGR"] {
        assert!(cfg.watchlist.iter().any(|symbol| symbol == sector_sanity));
    }

    // Quota: 15 * 4 * 5 = 300 <= 450, leaving operational buffer.
    assert_eq!(cfg.monthly_quota_limit, 450);
    assert_eq!(config::projected_hits(cfg.watchlist.len(), 5), 300);
    assert!(config::projected_hits(cfg.watchlist.len(), 5) <= cfg.monthly_quota_limit as u64);

    // Mode + paths + endpoints + throttling.
    assert_eq!(cfg.env, Env::Dev);
    assert_eq!(cfg.mode, Mode::Unverified);
    assert_eq!(cfg.staging_dir, PathBuf::from("staging"));
    assert_eq!(cfg.warehouse_dir, PathBuf::from("warehouse"));
    assert_eq!(cfg.db_path, PathBuf::from("warehouse/idx_dw.duckdb"));
    assert_eq!(cfg.api_co_id_base_url, "https://use.api.co.id");
    assert_eq!(cfg.idx_base_url, "https://www.idx.co.id");
    assert_eq!(cfg.request_delay_ms, 2500);
    assert_eq!(cfg.request_delay_ms, DEFAULT_REQUEST_DELAY_MS);
    assert_eq!(cfg.idx_cache_secs, 300);
    assert_eq!(cfg.web, WebConfig::default());

    // Derived runtime paths.
    assert_eq!(
        cfg.state_path(),
        PathBuf::from("warehouse/pipeline_state.json")
    );
    assert_eq!(
        cfg.quota_state_path(),
        PathBuf::from("warehouse/quota_state.json")
    );
}

#[test]
fn config_env_template_has_only_empty_placeholders() {
    let template = std::fs::read_to_string(workspace_path("config/broksum.env.example"))
        .expect("config/broksum.env.example must exist");

    let mut seen = Vec::new();
    for line in template.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .unwrap_or_else(|| panic!("unparseable env template line: {line}"));
        assert_eq!(
            value.trim(),
            "",
            "{key} must have no value in the tracked template"
        );
        assert!(
            matches!(key.trim(), "DEV_API_KEY" | "PROD_API_KEY"),
            "unexpected template key {key}"
        );
        seen.push(key.trim().to_string());
    }
    assert!(seen.contains(&"DEV_API_KEY".to_string()));
    assert!(seen.contains(&"PROD_API_KEY".to_string()));
    assert!(
        template.contains(".env"),
        "template must tell users real values live in an untracked .env"
    );
}

#[test]
fn config_example_toml_holds_no_credentials() {
    let text = std::fs::read_to_string(workspace_path("config/config.example.toml"))
        .expect("config/config.example.toml must exist");
    let parsed: toml::Value = toml::from_str(&text).expect("example config must be valid TOML");
    let table = parsed.as_table().expect("top-level TOML table");

    let allowed = [
        "watchlist",
        "monthly_quota_limit",
        "mode",
        "staging_dir",
        "warehouse_dir",
        "db_path",
        "api_co_id_base_url",
        "idx_base_url",
        "request_delay_ms",
        "idx_cache_secs",
        "web",
    ];
    for key in table.keys() {
        assert!(
            allowed.contains(&key.as_str()),
            "unexpected key `{key}` in config/config.example.toml"
        );
    }
    // No credential-shaped value anywhere in the parsed config.
    for (key, value) in table {
        if let Some(value) = value.as_str() {
            let lowered = value.to_ascii_lowercase();
            for forbidden in ["api_key", "apikey", "secret", "bearer"] {
                assert!(
                    !lowered.contains(forbidden),
                    "config key `{key}` must not hold a credential ({forbidden})"
                );
            }
            assert!(
                value.len() <= 64,
                "config key `{key}` looks like it could be a token"
            );
        }
    }
    // Comments must point at the env-var seam instead of embedding a key.
    assert!(text.contains("DEV_API_KEY"));
    assert!(text.contains("PROD_API_KEY"));
    assert!(text.contains("broksum.env.example"));
}

#[test]
fn config_load_default_resolves_the_repo_config() {
    let _lock = lock_env();
    let _config_env = EnvVar::unset("BROKSUM_CONFIG");
    let cfg = AppConfig::load_default(Env::Dev).expect("repo config must resolve");
    assert!(!cfg.watchlist.is_empty());
    assert!(cfg.validate().is_ok());
    assert_eq!(cfg.env, Env::Dev);
}

#[test]
fn config_defaults_apply_when_optional_keys_omitted() {
    let _lock = lock_env();
    let cfg = load_toml("watchlist = [\"BBCA\"]\n", Env::Dev).expect("minimal config must load");
    assert_eq!(cfg.watchlist, vec!["BBCA".to_string()]);
    assert_eq!(cfg.monthly_quota_limit, DEFAULT_MONTHLY_QUOTA_LIMIT);
    assert_eq!(cfg.mode, Mode::Unverified);
    assert_eq!(cfg.staging_dir, PathBuf::from("staging"));
    assert_eq!(cfg.warehouse_dir, PathBuf::from("warehouse"));
    assert_eq!(cfg.db_path, PathBuf::from("warehouse/idx_dw.duckdb"));
    assert_eq!(cfg.api_co_id_base_url, "https://use.api.co.id");
    assert_eq!(cfg.idx_base_url, "https://www.idx.co.id");
    assert_eq!(cfg.request_delay_ms, 2500);
    assert_eq!(cfg.idx_cache_secs, 300);
}

#[test]
fn config_watchlist_normalized_and_deduplicated() {
    let _lock = lock_env();
    let cfg = load_toml("watchlist = [\" bbca \", \"BBCA\", \"Tlkm\"]\n", Env::Dev)
        .expect("config must load");
    assert_eq!(
        cfg.watchlist,
        vec!["BBCA".to_string(), "TLKM".to_string()],
        "watchlist entries must be trimmed/upper-cased and de-duplicated"
    );
}

#[test]
fn config_watchlist_over_quota_cap_rejected() {
    let _lock = lock_env();
    let mut body = String::from("monthly_quota_limit = 450\nwatchlist = [");
    for index in 0..30 {
        body.push_str(&format!("\"ST{index:02}\","));
    }
    body.push_str("]\n");
    let error = load_toml(&body, Env::Dev).expect_err("30 symbols need 600 hits > 450 cap");
    let message = format!("{error:#}");
    assert!(
        message.contains("quota budget rejection"),
        "unexpected error: {message}"
    );
    assert!(
        message.contains("600"),
        "error must show the projected hits: {message}"
    );
}

#[test]
fn config_unknown_toml_key_rejected() {
    let _lock = lock_env();
    let error = load_toml("wachtlist = [\"BBCA\"]\n", Env::Dev)
        .expect_err("a misspelled key must not be silently ignored");
    assert!(format!("{error:#}").contains("cannot parse config file"));
}

#[test]
fn config_explicit_missing_path_errors() {
    let _lock = lock_env();
    let tmp = TempDir::new().unwrap();
    let missing = tmp.path().join("does-not-exist.toml");
    let error = AppConfig::load(Some(&missing), Env::Dev).expect_err("missing config path");
    assert!(format!("{error:#}").contains("cannot read config file"));
}

#[test]
fn config_missing_api_key_fails_fast() {
    let _lock = lock_env();
    let _dev = EnvVar::unset("DEV_API_KEY");
    let error = config::resolve_api_key(Env::Dev).expect_err("missing DEV_API_KEY must fail");
    let message = error.to_string();
    assert!(message.contains("DEV_API_KEY"), "message: {message}");
    assert!(
        message.contains("No HTTP request was attempted"),
        "message must state that nothing was dispatched: {message}"
    );
    assert!(
        !message.contains("PROD_API_KEY"),
        "dev resolution must not mention the prod variable: {message}"
    );
    assert!(message.contains("broksum.env.example"));
}

#[test]
fn config_empty_api_key_rejected() {
    let _lock = lock_env();
    let _dev = EnvVar::set("DEV_API_KEY", "   ");
    let error = config::resolve_api_key(Env::Dev).expect_err("blank key must fail");
    assert!(error.to_string().contains("set but empty"));
}

#[test]
fn config_prod_key_resolved_only_for_prod() {
    let _lock = lock_env();
    let _dev = EnvVar::unset("DEV_API_KEY");
    let prod_secret = "prod-key-0123456789";
    let _prod = EnvVar::set("PROD_API_KEY", prod_secret);

    let key = config::resolve_api_key(Env::Prod).expect("PROD_API_KEY is present");
    assert_eq!(key.expose(), prod_secret);
    assert!(
        config::resolve_api_key(Env::Dev).is_err(),
        "dev must not fall back to PROD_API_KEY"
    );
}

#[test]
fn config_api_key_debug_and_display_redacted() {
    let _lock = lock_env();
    let secret = "super-secret-key-do-not-leak-42";
    let _dev = EnvVar::set("DEV_API_KEY", secret);
    let key = config::resolve_api_key(Env::Dev).expect("key is present");

    assert_eq!(key.expose(), secret);
    let debug = format!("{key:?}");
    let display = format!("{key}");
    assert!(!debug.contains(secret), "Debug leaked the key: {debug}");
    assert!(
        !display.contains(secret),
        "Display leaked the key: {display}"
    );
    assert_eq!(debug, "RedactedApiKey(<redacted>)");
    assert_eq!(display, "<redacted>");
    assert_eq!(format!("{key:?}"), format!("{:?}", key.clone()));
}

#[test]
fn config_redact_secret_helper_scrubs_text() {
    let text = "request failed with header x-api-co-id=abc123 while talking to api.co.id";
    let scrubbed = config::redact_secret(text, "abc123");
    assert!(!scrubbed.contains("abc123"));
    assert!(scrubbed.contains("<redacted>"));
    assert!(
        !scrubbed.contains("api.co.id="),
        "only the secret is replaced"
    );
    assert_eq!(config::redact_secret(text, ""), text);
}

#[test]
fn config_quota_ledger_records_and_persists() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("warehouse/quota_state.json");
    let month = config::current_month_key();

    let mut ledger = QuotaLedger::open(&path).expect("open empty ledger");
    assert_eq!(ledger.count_current_month(), 0);
    assert!(!path.exists(), "opening must not create the file");
    ledger
        .ensure_capacity(2, DEFAULT_MONTHLY_QUOTA_LIMIT)
        .expect("first 2 hits fit the budget");
    ledger.record_hits(2).expect("record hits");
    assert!(path.exists(), "recording must persist the ledger");
    assert_eq!(ledger.count_current_month(), 2);

    // A fresh process/ledger sees the persisted count.
    let reopened = QuotaLedger::open(&path).expect("reopen ledger");
    assert_eq!(reopened.count_current_month(), 2);
    assert_eq!(reopened.hits_for_month(&month), 2);

    // Stored keyed by YYYY-MM in WIB, atomically (no temp files left behind).
    let raw = std::fs::read_to_string(&path).expect("read ledger");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("ledger must be JSON");
    assert_eq!(parsed["version"], 1);
    assert_eq!(
        parsed["hits_by_month"]
            .get(&month)
            .and_then(|value| value.as_u64()),
        Some(2),
        "ledger JSON: {parsed}"
    );
    let names: Vec<String> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["quota_state.json".to_string()],
        "temp file leaked"
    );
}

#[test]
fn config_quota_cap_rejects_excess_hits() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("quota_state.json");
    let mut ledger = QuotaLedger::open(&path).unwrap();
    ledger.record_hits(448).expect("record 448 hits");

    ledger
        .ensure_capacity(2, 450)
        .expect("448 + 2 == 450 is still within the cap");
    let error = ledger
        .ensure_capacity(3, 450)
        .expect_err("448 + 3 > 450 must halt");
    let message = error.to_string();
    assert!(message.contains("quota guardrail"), "message: {message}");
    assert!(message.contains("448"), "message: {message}");
    assert!(message.contains("450"), "message: {message}");
    assert!(
        message.contains("unaffected"),
        "message must reassure that IDX S3/S4 capture continues: {message}"
    );

    // A zero/negative limit is a configuration error, not an unlimited budget.
    assert!(ledger.ensure_capacity(1, 0).is_err());
    assert!(ledger.ensure_capacity(1, -5).is_err());

    // Recording 0 hits is a no-op (no file churn).
    let before = std::fs::metadata(&path).unwrap().len();
    ledger.record_hits(0).expect("zero hits is a no-op");
    assert_eq!(std::fs::metadata(&path).unwrap().len(), before);
}

#[test]
fn config_quota_corrupt_ledger_is_an_error() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("quota_state.json");
    std::fs::write(&path, "{ this is not json").unwrap();
    let error = QuotaLedger::open(&path).expect_err("corrupt ledger must not be silently reset");
    assert!(error.to_string().contains("corrupt"), "error: {error}");
}

#[test]
fn config_pipeline_state_roundtrip_and_effective_mode() {
    let tmp = TempDir::new().unwrap();
    let cfg = test_config(&tmp, Mode::Fallback3a);
    assert_eq!(
        cfg.state_path(),
        cfg.warehouse_dir.join("pipeline_state.json")
    );
    assert_eq!(
        cfg.quota_state_path(),
        cfg.warehouse_dir.join("quota_state.json")
    );

    // No persisted verdict yet -> configured default.
    assert_eq!(
        config::load_pipeline_state(&cfg.state_path()).unwrap(),
        None
    );
    assert_eq!(cfg.effective_mode().unwrap(), Mode::Fallback3a);

    let state = PipelineState {
        mode: Mode::Hybrid3b,
        verified_at_wib: Some("2026-11-22T09:41:05+07:00".to_string()),
        detail: json!({
            "preflight": "api_co_id_two_hit",
            "decision": "hybrid_3b",
            "http_statuses": [200, 200],
            "orderbook_depth_levels": 5,
        }),
    };
    config::save_pipeline_state(&cfg.state_path(), &state).expect("persist state");
    assert_eq!(
        config::load_pipeline_state(&cfg.state_path()).unwrap(),
        Some(state.clone())
    );
    // Persisted verdict wins over cfg.mode.
    assert_eq!(cfg.effective_mode().unwrap(), Mode::Hybrid3b);

    let raw = std::fs::read_to_string(cfg.state_path()).unwrap();
    assert!(raw.contains("\"hybrid_3b\""), "state JSON: {raw}");
    let names: Vec<String> = std::fs::read_dir(&cfg.warehouse_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["pipeline_state.json".to_string()],
        "atomic write must not leave temp files behind"
    );

    // Overwriting is atomic and yields the new verdict only.
    let fallback = PipelineState {
        mode: Mode::Fallback3a,
        verified_at_wib: Some("2026-11-23T09:00:00+07:00".to_string()),
        detail: json!({"reason": "denied"}),
    };
    config::save_pipeline_state(&cfg.state_path(), &fallback).expect("overwrite state");
    assert_eq!(cfg.effective_mode().unwrap(), Mode::Fallback3a);
    assert_eq!(
        config::load_pipeline_state(&cfg.state_path()).unwrap(),
        Some(fallback)
    );
}

#[test]
fn config_pipeline_state_absent_or_empty() {
    let tmp = TempDir::new().unwrap();
    let absent = tmp.path().join("warehouse/pipeline_state.json");
    assert_eq!(config::load_pipeline_state(&absent).unwrap(), None);

    std::fs::create_dir_all(absent.parent().unwrap()).unwrap();
    std::fs::write(&absent, "  \n").unwrap();
    assert_eq!(config::load_pipeline_state(&absent).unwrap(), None);

    std::fs::write(&absent, "{not json").unwrap();
    assert!(config::load_pipeline_state(&absent).is_err());
}

#[test]
fn config_web_section_defaults_and_validation() {
    // Omitting [web] keeps existing guiless config files backward-compatible.
    let omitted = load_toml("watchlist = [\"BBCA\"]\n", Env::Dev).expect("omitted [web] loads");
    assert_eq!(omitted.web.host, DEFAULT_WEB_HOST);
    assert_eq!(omitted.web.port, DEFAULT_WEB_PORT);
    assert_eq!(
        omitted.web.static_dir,
        PathBuf::from(DEFAULT_WEB_STATIC_DIR)
    );

    // Explicit [web] parses and trims host.
    let explicit = load_toml(
        "watchlist = [\"BBCA\"]\n\n[web]\nhost = \" 0.0.0.0 \"\nport = 9090\nstatic_dir = \"custom/dist\"\n",
        Env::Dev,
    )
    .expect("explicit [web] loads");
    assert_eq!(explicit.web.host, "0.0.0.0");
    assert_eq!(explicit.web.port, 9090);
    assert_eq!(explicit.web.static_dir, PathBuf::from("custom/dist"));

    // Invalid port = 0 or empty host must be rejected.
    assert!(load_toml("watchlist = [\"BBCA\"]\n[web]\nport = 0\n", Env::Dev).is_err());
    assert!(load_toml("watchlist = [\"BBCA\"]\n[web]\nhost = \"   \"\n", Env::Dev).is_err());
}

#[test]
fn config_web_resolve_cli_overrides_precedence() {
    let base = WebConfig {
        host: "127.0.0.1".to_string(),
        port: 9000,
        static_dir: PathBuf::from("from_toml"),
    };
    let inherited = base.resolve(None, None, None);
    assert_eq!(inherited, base);

    let overridden = base.resolve(
        Some("0.0.0.0".to_string()),
        Some(9090),
        Some(PathBuf::from("from_cli")),
    );
    assert_eq!(overridden.host, "0.0.0.0");
    assert_eq!(overridden.port, 9090);
    assert_eq!(overridden.static_dir, PathBuf::from("from_cli"));
}
