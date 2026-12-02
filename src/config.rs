//! Settings, secret protection, active pipeline mode, and monthly quota tracking.
//!
//! This module does local file I/O only (no network calls) and enforces four
//! safety guarantees:
//! - [`AppConfig::load`] resolves settings in order (`--config` -> `BROKSUM_CONFIG`
//!   -> `config/config.toml` -> `config/config.example.toml` -> defaults) and
//!   verifies the watchlist fits inside the monthly API quota.
//! - [`resolve_api_key`] reads `DEV_API_KEY` / `PROD_API_KEY` from the process
//!   environment into [`RedactedApiKey`], whose `Debug`/`Display` never print
//!   the secret.
//! - [`PipelineState`] persists the preflight verdict (`hybrid_3b` or
//!   `fallback_3a`) atomically to `warehouse/pipeline_state.json`.
//! - [`QuotaLedger`] counts `api.co.id` hits per `YYYY-MM` (WIB) in
//!   `warehouse/quota_state.json` and blocks requests before exceeding
//!   `monthly_quota_limit` (default 450 of 500 Free-tier hits).

use std::collections::BTreeMap;
use std::fmt;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{bail, Context, Result};
use chrono_tz::Asia::Jakarta;
use serde::{Deserialize, Serialize};

/// Default monthly `api.co.id` hit budget (Free tier is 500/month; the 50-hit
/// reserve covers manual verification).
pub const DEFAULT_MONTHLY_QUOTA_LIMIT: i64 = 450;
/// Default minimum spacing between consecutive `api.co.id` requests.
pub const DEFAULT_REQUEST_DELAY_MS: u64 = 2500;
/// Default IDX payload reuse window, matching `cache-control: max-age=300`.
pub const DEFAULT_IDX_CACHE_SECS: u64 = 300;
/// Default `api.co.id` API base URL.
pub const DEFAULT_API_CO_ID_BASE_URL: &str = "https://use.api.co.id";
/// Default IDX public REST base URL.
pub const DEFAULT_IDX_BASE_URL: &str = "https://www.idx.co.id";
/// Default raw-payload staging root.
pub const DEFAULT_STAGING_DIR: &str = "staging";
/// Default warehouse root (DuckDB file + runtime state files).
pub const DEFAULT_WAREHOUSE_DIR: &str = "warehouse";
/// `api.co.id` hits spent per watchlist symbol per trading day:
/// 3x `S1` intraday slots (`pre_open`, `mid_day`, `pre_close`) + 1x `S2` EOD.
pub const HITS_PER_STOCK_PER_DAY: u64 = 4;
/// Trading days used by the watchlist/quota validation (one Mon-Fri week).
pub const DEFAULT_TRADING_DAYS: u64 = 5;
/// Soft floor below which the inter-request delay is logged as a warning.
pub const MIN_REQUEST_DELAY_MS: u64 = 2000;
/// Default local bind address for `broksum-rs serve`.
pub const DEFAULT_WEB_HOST: &str = "127.0.0.1";
/// Default HTTP port for `broksum-rs serve`.
pub const DEFAULT_WEB_PORT: u16 = 8080;
/// Default static SPA directory served at runtime by `broksum-rs serve`.
pub const DEFAULT_WEB_STATIC_DIR: &str = "./web/dist";

/// Default cross-sector watchlist (15 issuers): 15 * 4 * 5 = 300 hits/week,
/// leaving a 150-hit buffer under the 450 monthly cap.
pub const DEFAULT_WATCHLIST: [&str; 15] = [
    "BBCA", "BBRI", "BMRI", "BBNI", "TLKM", "ASII", "UNVR", "ICBP", "INDF", "ADRO", "PTBA", "ITMG",
    "ANTM", "KLBF", "SMGR",
];

/// Runtime credential environment. `Dev` -> `DEV_API_KEY`, `Prod` -> `PROD_API_KEY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Env {
    /// Development credential (`DEV_API_KEY`).
    Dev,
    /// Production credential (`PROD_API_KEY`).
    Prod,
}

impl Env {
    /// Environment variable that holds this environment's `api.co.id` key.
    pub fn api_key_var(self) -> &'static str {
        match self {
            Env::Dev => "DEV_API_KEY",
            Env::Prod => "PROD_API_KEY",
        }
    }

    /// `"dev"` / `"prod"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Env::Dev => "dev",
            Env::Prod => "prod",
        }
    }
}

impl fmt::Display for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Env {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dev" | "development" => Ok(Env::Dev),
            "prod" | "production" => Ok(Env::Prod),
            other => bail!("unknown environment `{other}`: expected `dev` or `prod`"),
        }
    }
}

/// Active operating mode of the pipeline.
///
/// `Unverified` is the shipped default; the 2-hit preflight either upgrades to
/// [`Mode::Hybrid3b`] (S1 + S2 both usable) or downgrades to [`Mode::Fallback3a`]
/// (Pure IDX `S3` + `S4` only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mode {
    /// No preflight verdict persisted yet (or explicitly reset).
    #[serde(rename = "unverified")]
    Unverified,
    /// Option 3B: `api.co.id` S1/S2 verified usable, hybrid analytics enabled.
    #[serde(rename = "hybrid_3b")]
    Hybrid3b,
    /// Option 3A: `api.co.id` denied/unusable, Pure IDX fallback analytics.
    #[serde(rename = "fallback_3a")]
    Fallback3a,
}

impl Mode {
    /// Stable serialized name: `"unverified"` / `"hybrid_3b"` / `"fallback_3a"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Unverified => "unverified",
            Mode::Hybrid3b => "hybrid_3b",
            Mode::Fallback3a => "fallback_3a",
        }
    }

    /// True when `api.co.id` S1/S2 captures are enabled.
    pub fn is_hybrid(self) -> bool {
        matches!(self, Mode::Hybrid3b)
    }

    /// True when only IDX public `S3`/`S4` captures are allowed.
    pub fn is_fallback(self) -> bool {
        matches!(self, Mode::Fallback3a)
    }
}

impl Default for Mode {
    fn default() -> Self {
        Mode::Unverified
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Mode {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "unverified" | "unknown" => Ok(Mode::Unverified),
            "hybrid_3b" | "hybrid3b" | "3b" => Ok(Mode::Hybrid3b),
            "fallback_3a" | "fallback3a" | "3a" => Ok(Mode::Fallback3a),
            other => {
                bail!("unknown mode `{other}`: expected `unverified`, `hybrid_3b` or `fallback_3a`")
            }
        }
    }
}

/// Local Web Dashboard server configuration (`[web]` in `config.toml`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebConfig {
    /// Host address to bind (default `127.0.0.1` for local-only access).
    #[serde(default = "default_web_host")]
    pub host: String,
    /// HTTP port to bind (default `8080`).
    #[serde(default = "default_web_port")]
    pub port: u16,
    /// Static SPA directory served at runtime (default `./web/dist`).
    #[serde(default = "default_web_static_dir")]
    pub static_dir: PathBuf,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            host: default_web_host(),
            port: default_web_port(),
            static_dir: default_web_static_dir(),
        }
    }
}

impl WebConfig {
    /// Apply explicit CLI flag overrides on top of `[web]` configuration defaults.
    pub fn resolve(
        &self,
        host: Option<String>,
        port: Option<u16>,
        static_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            host: host.unwrap_or_else(|| self.host.clone()),
            port: port.unwrap_or(self.port),
            static_dir: static_dir.unwrap_or_else(|| self.static_dir.clone()),
        }
    }
}

/// Fully resolved application configuration.
///
/// Constructed via [`AppConfig::load`] / [`AppConfig::load_default`] (which also
/// validate it), or structurally by tests that bypass the TOML layer.
#[derive(Clone, Debug)]
pub struct AppConfig {
    /// Active credential environment (chooses which API-key variable is used).
    pub env: Env,
    /// IDX tickers, normalized to trimmed upper case, in configured order.
    pub watchlist: Vec<String>,
    /// Monthly `api.co.id` hit budget.
    pub monthly_quota_limit: i64,
    /// Configured default mode (a persisted preflight verdict wins, see
    /// [`AppConfig::effective_mode`]).
    pub mode: Mode,
    /// Raw JSON staging root.
    pub staging_dir: PathBuf,
    /// Warehouse root (DuckDB file, pipeline/quota state).
    pub warehouse_dir: PathBuf,
    /// Embedded DuckDB database file.
    pub db_path: PathBuf,
    /// `api.co.id` base URL, e.g. `https://use.api.co.id`.
    pub api_co_id_base_url: String,
    /// IDX public REST base URL, e.g. `https://www.idx.co.id`.
    pub idx_base_url: String,
    /// Minimum spacing between consecutive `api.co.id` requests (milliseconds).
    pub request_delay_ms: u64,
    /// IDX staged-payload reuse window (seconds), matching `max-age=300`.
    pub idx_cache_secs: u64,
    /// Local Web Dashboard server settings (`[web]`).
    pub web: WebConfig,
}

impl AppConfig {
    /// Load configuration.
    ///
    /// Resolution order when `path` is `None`:
    /// 1. `$BROKSUM_CONFIG` (fails if set but unreadable),
    /// 2. `config/config.toml`,
    /// 3. `config/config.example.toml`,
    /// 4. built-in defaults (with a warning).
    /// Each candidate is also tried relative to the crate root, so `cargo test`
    /// and `cargo run` behave identically.
    pub fn load(path: Option<&Path>, env: Env) -> Result<Self> {
        if let Some(path) = path {
            return Self::load_file(path, env);
        }

        if let Some(raw) = std::env::var_os("BROKSUM_CONFIG") {
            if raw.is_empty() {
                bail!(
                    "BROKSUM_CONFIG is set but empty; point it at a broksum-rs TOML config file \
                     or unset it"
                );
            }
            return Self::load_file(Path::new(&raw), env);
        }

        for candidate in Self::default_config_candidates() {
            if candidate.is_file() {
                return Self::load_file(&candidate, env);
            }
        }

        tracing::warn!(
            "no broksum-rs config file found (BROKSUM_CONFIG, config/config.toml and \
             config/config.example.toml are all absent); using built-in defaults"
        );
        let cfg = Self::from_raw(RawConfig::default(), env);
        cfg.validate()?;
        Ok(cfg)
    }

    /// [`AppConfig::load`] with automatic path resolution.
    pub fn load_default(env: Env) -> Result<Self> {
        Self::load(None, env)
    }

    fn load_file(path: &Path, env: Env) -> Result<Self> {
        let raw_text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read config file {}", path.display()))?;
        let raw: RawConfig = toml::from_str(&raw_text).with_context(|| {
            format!(
                "cannot parse config file {} as broksum-rs TOML (see \
                 config/config.example.toml for the expected keys)",
                path.display()
            )
        })?;
        let cfg = Self::from_raw(raw, env);
        cfg.validate()
            .with_context(|| format!("invalid broksum-rs config in {}", path.display()))?;
        tracing::debug!(
            config = %path.display(),
            env = %cfg.env,
            watchlist = cfg.watchlist.len(),
            mode = %cfg.mode,
            "loaded broksum-rs configuration"
        );
        Ok(cfg)
    }

    fn default_config_candidates() -> Vec<PathBuf> {
        let mut candidates = vec![
            PathBuf::from("config/config.toml"),
            PathBuf::from("config/config.example.toml"),
        ];
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        for relative in ["config/config.toml", "config/config.example.toml"] {
            let joined = manifest.join(relative);
            if !candidates.contains(&joined) {
                candidates.push(joined);
            }
        }
        candidates
    }

    fn from_raw(raw: RawConfig, env: Env) -> Self {
        let RawConfig {
            watchlist: raw_watchlist,
            monthly_quota_limit,
            mode,
            staging_dir,
            warehouse_dir,
            db_path,
            api_co_id_base_url,
            idx_base_url,
            request_delay_ms,
            idx_cache_secs,
            mut web,
        } = raw;

        web.host = web.host.trim().to_string();

        let mut watchlist: Vec<String> = Vec::with_capacity(raw_watchlist.len());
        for entry in raw_watchlist {
            let symbol = normalize_symbol(&entry);
            if symbol.is_empty() {
                continue;
            }
            if watchlist.iter().any(|known| known == &symbol) {
                tracing::warn!(symbol = %symbol, "duplicate watchlist symbol ignored");
                continue;
            }
            watchlist.push(symbol);
        }

        let db_path = db_path.unwrap_or_else(|| warehouse_dir.join("idx_dw.duckdb"));

        AppConfig {
            env,
            watchlist,
            monthly_quota_limit,
            mode,
            staging_dir,
            warehouse_dir,
            db_path,
            api_co_id_base_url: api_co_id_base_url.trim().trim_end_matches('/').to_string(),
            idx_base_url: idx_base_url.trim().trim_end_matches('/').to_string(),
            request_delay_ms,
            idx_cache_secs,
            web,
        }
    }

    /// Validate the watchlist, quota budget and URLs.
    ///
    /// The quota rule mirrors the spec scenario: 15 symbols at
    /// [`HITS_PER_STOCK_PER_DAY`] hits for [`DEFAULT_TRADING_DAYS`] trading days
    /// (300 hits) must fit the configured monthly cap (default 450). A watchlist
    /// that would exceed the cap is rejected so automated runs cannot silently
    /// exhaust the account quota.
    pub fn validate(&self) -> Result<()> {
        if self.watchlist.is_empty() {
            bail!("config watchlist is empty: at least one IDX ticker is required");
        }
        for symbol in &self.watchlist {
            if !is_valid_symbol(symbol) {
                bail!(
                    "config watchlist entry `{symbol}` is not a valid IDX ticker \
                     (expected 1-12 ASCII alphanumeric characters, e.g. BBCA)"
                );
            }
        }
        if self.monthly_quota_limit <= 0 {
            bail!(
                "config monthly_quota_limit must be a positive number of api.co.id hits, \
                 got {}",
                self.monthly_quota_limit
            );
        }
        let projected = projected_hits(self.watchlist.len(), DEFAULT_TRADING_DAYS);
        if projected > self.monthly_quota_limit as u64 {
            bail!(
                "quota budget rejection: {} watchlist symbols need {projected} api.co.id hits \
                 for {DEFAULT_TRADING_DAYS} trading days ({HITS_PER_STOCK_PER_DAY}/symbol/day) \
                 but monthly_quota_limit is {}; shrink the watchlist or raise the cap \
                 (IDX public S3/S4 captures are unaffected)",
                self.watchlist.len(),
                self.monthly_quota_limit
            );
        }
        for (name, url) in [
            ("api_co_id_base_url", &self.api_co_id_base_url),
            ("idx_base_url", &self.idx_base_url),
        ] {
            if url.is_empty() || !(url.starts_with("http://") || url.starts_with("https://")) {
                bail!("config {name} must be an http(s) URL, got `{url}`");
            }
        }
        if self.request_delay_ms < MIN_REQUEST_DELAY_MS {
            tracing::warn!(
                request_delay_ms = self.request_delay_ms,
                minimum = MIN_REQUEST_DELAY_MS,
                "request_delay_ms is below the 2-3s api.co.id throttle used to stay under \
                 30 req/min; only acceptable for offline tests"
            );
        }
        if self.idx_cache_secs == 0 {
            tracing::warn!("idx_cache_secs is 0: every IDX capture will hit the network");
        }
        if self.web.host.trim().is_empty() {
            bail!("config web.host cannot be empty");
        }
        if self.web.port == 0 {
            bail!("config web.port must be a positive port number (1-65535)");
        }
        Ok(())
    }

    /// Configured inter-request delay as a `Duration`.
    pub fn request_delay(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.request_delay_ms)
    }

    /// `warehouse/pipeline_state.json` — persisted preflight verdict.
    pub fn state_path(&self) -> PathBuf {
        self.warehouse_dir.join("pipeline_state.json")
    }

    /// `warehouse/quota_state.json` — persisted monthly `api.co.id` hit ledger.
    pub fn quota_state_path(&self) -> PathBuf {
        self.warehouse_dir.join("quota_state.json")
    }

    /// Active mode: a persisted preflight verdict wins over the configured default.
    pub fn effective_mode(&self) -> Result<Mode> {
        match load_pipeline_state(&self.state_path())? {
            Some(state) => Ok(state.mode),
            None => Ok(self.mode),
        }
    }
}

/// TOML representation (all keys optional; defaults mirror the example config).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default = "default_watchlist")]
    watchlist: Vec<String>,
    #[serde(default = "default_quota_limit")]
    monthly_quota_limit: i64,
    #[serde(default)]
    mode: Mode,
    #[serde(default = "default_staging_dir")]
    staging_dir: PathBuf,
    #[serde(default = "default_warehouse_dir")]
    warehouse_dir: PathBuf,
    #[serde(default)]
    db_path: Option<PathBuf>,
    #[serde(default = "default_api_co_id_base_url")]
    api_co_id_base_url: String,
    #[serde(default = "default_idx_base_url")]
    idx_base_url: String,
    #[serde(default = "default_request_delay_ms")]
    request_delay_ms: u64,
    #[serde(default = "default_idx_cache_secs")]
    idx_cache_secs: u64,
    #[serde(default)]
    web: WebConfig,
}

impl Default for RawConfig {
    fn default() -> Self {
        RawConfig {
            watchlist: default_watchlist(),
            monthly_quota_limit: DEFAULT_MONTHLY_QUOTA_LIMIT,
            mode: Mode::Unverified,
            staging_dir: default_staging_dir(),
            warehouse_dir: default_warehouse_dir(),
            db_path: None,
            api_co_id_base_url: default_api_co_id_base_url(),
            idx_base_url: default_idx_base_url(),
            request_delay_ms: DEFAULT_REQUEST_DELAY_MS,
            idx_cache_secs: DEFAULT_IDX_CACHE_SECS,
            web: WebConfig::default(),
        }
    }
}

fn default_watchlist() -> Vec<String> {
    DEFAULT_WATCHLIST.iter().map(|s| s.to_string()).collect()
}

fn default_quota_limit() -> i64 {
    DEFAULT_MONTHLY_QUOTA_LIMIT
}

fn default_staging_dir() -> PathBuf {
    PathBuf::from(DEFAULT_STAGING_DIR)
}

fn default_warehouse_dir() -> PathBuf {
    PathBuf::from(DEFAULT_WAREHOUSE_DIR)
}

fn default_api_co_id_base_url() -> String {
    DEFAULT_API_CO_ID_BASE_URL.to_string()
}

fn default_idx_base_url() -> String {
    DEFAULT_IDX_BASE_URL.to_string()
}

fn default_request_delay_ms() -> u64 {
    DEFAULT_REQUEST_DELAY_MS
}

fn default_idx_cache_secs() -> u64 {
    DEFAULT_IDX_CACHE_SECS
}

fn default_web_host() -> String {
    DEFAULT_WEB_HOST.to_string()
}

fn default_web_port() -> u16 {
    DEFAULT_WEB_PORT
}

fn default_web_static_dir() -> PathBuf {
    PathBuf::from(DEFAULT_WEB_STATIC_DIR)
}

/// Trim + upper-case an IDX ticker.
pub fn normalize_symbol(raw: &str) -> String {
    raw.trim().to_ascii_uppercase()
}

/// `true` when `symbol` looks like an IDX ticker (1-12 ASCII alphanumerics).
pub fn is_valid_symbol(symbol: &str) -> bool {
    !symbol.is_empty() && symbol.len() <= 12 && symbol.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Projected `api.co.id` hits for a watchlist over `trading_days`:
/// `symbols * 4 hits/day * trading_days` (see [`HITS_PER_STOCK_PER_DAY`]).
pub fn projected_hits(watchlist_len: usize, trading_days: u64) -> u64 {
    (watchlist_len as u64)
        .saturating_mul(HITS_PER_STOCK_PER_DAY)
        .saturating_mul(trading_days)
}

/// Current wall-clock time in WIB (`chrono_tz::Asia::Jakarta`).
pub fn now_wib() -> chrono::DateTime<chrono_tz::Tz> {
    chrono::Utc::now().with_timezone(&Jakarta)
}

/// RFC 3339 timestamp with the WIB offset, e.g. `2026-11-22T09:41:05+07:00`.
pub fn wib_timestamp() -> String {
    now_wib().format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

/// Current `api.co.id` quota month key in WIB, e.g. `2026-11`.
pub fn current_month_key() -> String {
    now_wib().format("%Y-%m").to_string()
}

/// An `api.co.id` credential whose `Debug`/`Display` output is always redacted.
///
/// The raw value is reachable only through [`RedactedApiKey::expose`], so a
/// stray `{:?}`/`{}` (tracing field, error message, `dbg!`) cannot leak it.
/// This type deliberately does not implement `Serialize`.
#[derive(Clone, PartialEq, Eq)]
pub struct RedactedApiKey {
    inner: String,
}

impl RedactedApiKey {
    fn new(inner: String) -> Self {
        RedactedApiKey { inner }
    }

    /// The raw key, for building the `x-api-co-id` request header only.
    pub fn expose(&self) -> &str {
        &self.inner
    }
}

impl fmt::Debug for RedactedApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RedactedApiKey(<redacted>)")
    }
}

impl fmt::Display for RedactedApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Resolve the `api.co.id` key for `env` **strictly** from the process
/// environment (`DEV_API_KEY` or `PROD_API_KEY`; never the other one, never
/// TOML, never a file).
///
/// Fails fast with an actionable message and makes no HTTP request, so callers
/// must use it before any dispatch (preflight/capture).
pub fn resolve_api_key(env: Env) -> Result<RedactedApiKey> {
    let var = env.api_key_var();
    match std::env::var_os(var) {
        Some(value) => {
            let key = value.to_string_lossy().trim().to_string();
            if key.is_empty() {
                bail!(
                    "{var} is set but empty: export the {env} api.co.id key first, e.g. \
                     `export {var}=<your-key>` (see config/broksum.env.example). No HTTP \
                     request was attempted."
                );
            }
            Ok(RedactedApiKey::new(key))
        }
        None => bail!(
            "missing {var}: the {env} api.co.id credential is read only from the environment. \
             Export it before running, e.g. `export {var}=<your-key>` (keep real values in an \
             untracked .env; see config/broksum.env.example). No HTTP request was attempted."
        ),
    }
}

/// Replace any occurrence of `secret` in `text` with `<redacted>`.
///
/// Defence-in-depth for log lines and error strings that may embed request
/// details.
pub fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "<redacted>")
}

/// Persisted preflight verdict (`warehouse/pipeline_state.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PipelineState {
    /// Verified operating mode.
    pub mode: Mode,
    /// WIB timestamp of the verification that produced this mode.
    #[serde(default)]
    pub verified_at_wib: Option<String>,
    /// Free-form audit detail (probe statuses, depth levels, decision, ...).
    #[serde(default)]
    pub detail: serde_json::Value,
}

/// Read the persisted pipeline state; `Ok(None)` when the file does not exist.
pub fn load_pipeline_state(path: &Path) -> Result<Option<PipelineState>> {
    if !path.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read pipeline state {}", path.display()))?;
    if raw.trim().is_empty() {
        tracing::warn!(path = %path.display(), "pipeline state file is empty; treating it as absent");
        return Ok(None);
    }
    let state: PipelineState = serde_json::from_str(&raw).with_context(|| {
        format!(
            "pipeline state {} is not valid broksum-rs pipeline state JSON",
            path.display()
        )
    })?;
    Ok(Some(state))
}

/// Atomically persist the pipeline state (temp file in the same directory, then
/// `rename(2)`), so a crash mid-write never leaves a truncated verdict.
pub fn save_pipeline_state(path: &Path, state: &PipelineState) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(state)
        .context("cannot serialize broksum-rs pipeline state as JSON")?;
    bytes.push(b'\n');
    atomic_write(path, &bytes)
        .with_context(|| format!("cannot persist pipeline state {}", path.display()))
}

/// Monthly `api.co.id` hit ledger, keyed by `YYYY-MM` in WIB
/// (`warehouse/quota_state.json`).
#[derive(Clone, Debug)]
pub struct QuotaLedger {
    path: PathBuf,
    hits_by_month: BTreeMap<String, u64>,
}

#[derive(Debug, Serialize, Deserialize)]
struct QuotaFile {
    #[serde(default = "quota_file_version")]
    version: u32,
    #[serde(default)]
    hits_by_month: BTreeMap<String, u64>,
}

fn quota_file_version() -> u32 {
    1
}

impl QuotaLedger {
    /// Open (or create in memory) the ledger at `path`.
    ///
    /// A corrupt ledger is a hard error rather than a silent reset: resetting it
    /// would under-count and risk exceeding the account quota.
    pub fn open(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(QuotaLedger {
                path: path.to_path_buf(),
                hits_by_month: BTreeMap::new(),
            });
        }
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read api.co.id quota ledger {}", path.display()))?;
        if raw.trim().is_empty() {
            tracing::warn!(
                ledger = %path.display(),
                "quota ledger file is empty; starting from zero recorded hits"
            );
            return Ok(QuotaLedger {
                path: path.to_path_buf(),
                hits_by_month: BTreeMap::new(),
            });
        }
        let file: QuotaFile = serde_json::from_str(&raw).with_context(|| {
            format!(
                "api.co.id quota ledger {} is corrupt; refusing to reset it automatically \
                 (inspect/delete it manually only if you are sure no hits would be lost)",
                path.display()
            )
        })?;
        Ok(QuotaLedger {
            path: path.to_path_buf(),
            hits_by_month: file.hits_by_month,
        })
    }

    /// Ledger file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Hits recorded for the current WIB month (`YYYY-MM`).
    pub fn count_current_month(&self) -> u64 {
        self.hits_for_month(&current_month_key())
    }

    /// Hits recorded for an explicit `YYYY-MM` month key.
    pub fn hits_for_month(&self, month: &str) -> u64 {
        self.hits_by_month.get(month).copied().unwrap_or(0)
    }

    /// Every recorded `YYYY-MM -> hits` entry (for operational reporting).
    pub fn hits_by_month(&self) -> &BTreeMap<String, u64> {
        &self.hits_by_month
    }

    /// Refuse to dispatch when `additional_hits` would exceed `limit`, reporting
    /// the quota-guardrail warning instead of burning the account quota.
    ///
    /// IDX public `S3`/`S4` captures never consult this ledger.
    pub fn ensure_capacity(&self, additional_hits: u64, limit: i64) -> Result<()> {
        if limit <= 0 {
            bail!("monthly_quota_limit must be a positive number of api.co.id hits, got {limit}");
        }
        let limit_hits = limit as u64;
        let month = current_month_key();
        let used = self.count_current_month();
        let projected = used.saturating_add(additional_hits);
        if projected > limit_hits {
            bail!(
                "api.co.id quota guardrail: {used} of {limit_hits} monthly hits already recorded \
                 for {month} (WIB) and {additional_hits} more requested; refusing to dispatch \
                 {projected} total. IDX public S3/S4 captures are unaffected. Raise \
                 monthly_quota_limit or wait for next month."
            );
        }
        if projected.saturating_mul(10) >= limit_hits.saturating_mul(9) {
            tracing::warn!(
                used,
                requested = additional_hits,
                limit = limit_hits,
                month = %month,
                "api.co.id monthly quota is at or above 90% of the configured cap"
            );
        }
        Ok(())
    }

    /// Record `hits` outbound `api.co.id` attempts against the current WIB month
    /// and persist the ledger atomically.
    pub fn record_hits(&mut self, hits: u64) -> Result<()> {
        if hits == 0 {
            return Ok(());
        }
        let month = current_month_key();
        let entry = self.hits_by_month.entry(month.clone()).or_insert(0);
        *entry = entry.saturating_add(hits);
        let total = *entry;
        self.persist()?;
        tracing::debug!(
            month = %month,
            hits,
            total,
            ledger = %self.path.display(),
            "api.co.id quota ledger updated"
        );
        Ok(())
    }

    fn persist(&self) -> Result<()> {
        let file = QuotaFile {
            version: quota_file_version(),
            hits_by_month: self.hits_by_month.clone(),
        };
        let mut bytes =
            serde_json::to_vec_pretty(&file).context("cannot serialize api.co.id quota ledger")?;
        bytes.push(b'\n');
        atomic_write(&self.path, &bytes)
            .with_context(|| format!("cannot persist quota ledger {}", self.path.display()))
    }
}

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `path` atomically: temp file in the same directory, fsync,
/// then rename. Creates missing parent directories.
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&parent)
        .with_context(|| format!("cannot create directory {}", parent.display()))?;

    let stem = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "broksum-state".to_string());
    let unique = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_path = parent.join(format!(".{stem}.tmp.{}.{}", std::process::id(), unique));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(anyhow::Error::new(error))
            .with_context(|| format!("cannot write temporary file {}", temp_path.display()));
    }

    if let Err(error) = std::fs::rename(&temp_path, path) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(anyhow::Error::new(error))
            .with_context(|| format!("cannot atomically replace {}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_hits_matches_spec_scenario() {
        // 15 stocks * 4 hits/day * 5 trading days = 300 <= 450
        assert_eq!(projected_hits(15, 5), 300);
        assert_eq!(projected_hits(0, 5), 0);
        assert_eq!(projected_hits(15, 0), 0);
        assert!(projected_hits(15, 5) <= DEFAULT_MONTHLY_QUOTA_LIMIT as u64);
    }

    #[test]
    fn symbol_normalization_and_validation() {
        assert_eq!(normalize_symbol("  bbca "), "BBCA");
        assert!(is_valid_symbol("BBCA"));
        assert!(is_valid_symbol("AADI"));
        assert!(!is_valid_symbol(""));
        assert!(!is_valid_symbol("BBCA.JK"));
        assert!(!is_valid_symbol("TOO-LONG-SYMBOL"));
    }

    #[test]
    fn mode_and_env_strings_are_stable() {
        assert_eq!(Mode::Unverified.as_str(), "unverified");
        assert_eq!(Mode::Hybrid3b.as_str(), "hybrid_3b");
        assert_eq!(Mode::Fallback3a.as_str(), "fallback_3a");
        assert_eq!(Mode::default(), Mode::Unverified);
        assert_eq!("hybrid_3b".parse::<Mode>().unwrap(), Mode::Hybrid3b);
        assert_eq!("fallback_3a".parse::<Mode>().unwrap(), Mode::Fallback3a);
        assert!("nope".parse::<Mode>().is_err());
        assert_eq!(Env::Dev.api_key_var(), "DEV_API_KEY");
        assert_eq!(Env::Prod.api_key_var(), "PROD_API_KEY");
        assert_eq!(Env::Dev.to_string(), "dev");
        assert!("prod".parse::<Env>().unwrap() == Env::Prod);
    }

    #[test]
    fn mode_serde_uses_spec_names() {
        assert_eq!(
            serde_json::to_string(&Mode::Unverified).unwrap(),
            "\"unverified\""
        );
        assert_eq!(
            serde_json::to_string(&Mode::Hybrid3b).unwrap(),
            "\"hybrid_3b\""
        );
        assert_eq!(
            serde_json::to_string(&Mode::Fallback3a).unwrap(),
            "\"fallback_3a\""
        );
        let parsed: Mode = serde_json::from_str("\"fallback_3a\"").unwrap();
        assert_eq!(parsed, Mode::Fallback3a);
    }
}
