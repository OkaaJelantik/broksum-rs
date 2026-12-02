//! `broksum-rs` CLI entrypoint (Data Warehouse pipeline + Local Web Dashboard).
//!
//! Subcommands are grouped into two layers:
//! 1. **Data Pipeline & Warehouse (`oneshot` / `systemd --user`):**
//!    - `preflight` -> [`broksum_rs::preflight`] (2-hit `api.co.id` tier check)
//!    - `capture --slot <slot>` -> [`broksum_rs::capture`] (fetch & stage raw JSON)
//!    - `load` -> [`broksum_rs::warehouse`] (idempotent DuckDB Star Schema ETL)
//!    - `analyze` -> [`broksum_rs::analytics`] (print anomaly table or JSON)
//! 2. **Web Presentation & Demo Seeder (Local Read-Only):**
//!    - `serve` -> [`broksum_rs::web`] (Axum `/api/v1/*` + runtime SPA `ServeDir`)
//!    - `seed-demo` -> [`broksum_rs::demo_seed`] (offline demo bundle from fixtures)

use clap::{Args, Parser, Subcommand, ValueEnum};

use std::path::{Path, PathBuf};

use broksum_rs::analytics::{self, AnalyzeMode, OutputFormat};
use broksum_rs::capture::{self, Slot};
use broksum_rs::config::{self, AppConfig, Env, Mode};
use broksum_rs::demo_seed;
use broksum_rs::preflight;
use broksum_rs::warehouse;
use broksum_rs::web::{self, ServeConfig};

#[derive(Debug, Parser)]
#[command(
    name = "broksum-rs",
    version,
    about = "IDX orderbook + broker summary capture-to-warehouse pipeline (Hybrid 3B / Fallback 3A)",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the mandatory 2-hit api.co.id verification gate (S1 + S2)
    Preflight(PreflightArgs),
    /// Capture raw JSON for a market slot into staging/
    Capture(CaptureArgs),
    /// Run idempotent embedded DuckDB ETL from staging/
    Load(LoadArgs),
    /// Run the analytical classification view
    Analyze(AnalyzeArgs),
    /// Start the local read-only Web Dashboard API and SPA server
    Serve(ServeArgs),
    /// Generate an isolated offline demo bundle from local fixtures (0 API quota)
    SeedDemo(SeedDemoArgs),
}

#[derive(Debug, Args)]
struct PreflightArgs {
    /// Credential environment to use
    #[arg(long, value_enum, default_value_t = EnvArg::Dev)]
    env: EnvArg,
    /// Symbol used for the two probes
    #[arg(long, default_value = "BBCA")]
    symbol: String,
    /// Persist the probe responses into tests/fixtures/
    #[arg(long)]
    save_fixtures: bool,
}

#[derive(Debug, Args)]
struct CaptureArgs {
    /// Market slot to capture
    #[arg(long, value_enum)]
    slot: SlotArg,
    /// Trading date (YYYYMMDD); defaults to today in Asia/Jakarta
    #[arg(long)]
    date: Option<String>,
    /// Credential environment to use
    #[arg(long, value_enum, default_value_t = EnvArg::Dev)]
    env: EnvArg,
    /// Immediately run the warehouse ETL after a successful capture
    #[arg(long)]
    and_load: bool,
}

#[derive(Debug, Args)]
struct LoadArgs {
    /// Trading date (YYYYMMDD); defaults to today in Asia/Jakarta
    #[arg(long)]
    date: Option<String>,
    /// Staging root directory override
    #[arg(long)]
    staging_dir: Option<String>,
    /// DuckDB database path override
    #[arg(long)]
    db: Option<String>,
}

#[derive(Debug, Args)]
struct AnalyzeArgs {
    /// Analytics mode: auto follows the active preflight mode
    #[arg(long, value_enum, default_value_t = AnalyzeModeArg::Auto)]
    mode: AnalyzeModeArg,
    /// Trading date (YYYYMMDD); defaults to today in Asia/Jakarta
    #[arg(long)]
    date: Option<String>,
    /// Output format
    #[arg(long, value_enum, default_value_t = FormatArg::Table)]
    format: FormatArg,
}

#[derive(Debug, Args)]
struct ServeArgs {
    /// Host address to bind (defaults to `[web].host` in config.toml, or `127.0.0.1`)
    #[arg(long)]
    host: Option<String>,
    /// HTTP port to bind (defaults to `[web].port` in config.toml, or `8080`)
    #[arg(long)]
    port: Option<u16>,
    /// Analytics mode override: auto follows pipeline_state.json
    #[arg(long, value_enum, default_value_t = AnalyzeModeArg::Auto)]
    mode: AnalyzeModeArg,
    /// DuckDB database path override
    #[arg(long)]
    db: Option<String>,
    /// Warehouse directory override (pipeline_state.json, quota_state.json)
    #[arg(long)]
    warehouse_dir: Option<String>,
    /// Staging directory override
    #[arg(long)]
    staging_dir: Option<String>,
    /// Static SPA directory served at runtime (defaults to `[web].static_dir`, or `./web/dist`)
    #[arg(long)]
    static_dir: Option<String>,
}

#[derive(Debug, Args)]
struct SeedDemoArgs {
    /// Output directory for isolated demo bundle (refuses production warehouse/staging)
    #[arg(long, default_value = "demo_data")]
    out_dir: String,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum EnvArg {
    Dev,
    Prod,
}

impl From<EnvArg> for Env {
    fn from(value: EnvArg) -> Self {
        match value {
            EnvArg::Dev => Env::Dev,
            EnvArg::Prod => Env::Prod,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum SlotArg {
    PreOpen,
    MidDay,
    PreClose,
    EodBroksum,
    EodIdx,
}

impl From<SlotArg> for Slot {
    fn from(value: SlotArg) -> Self {
        match value {
            SlotArg::PreOpen => Slot::PreOpen,
            SlotArg::MidDay => Slot::MidDay,
            SlotArg::PreClose => Slot::PreClose,
            SlotArg::EodBroksum => Slot::EodBroksum,
            SlotArg::EodIdx => Slot::EodIdx,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum AnalyzeModeArg {
    Auto,
    #[value(name = "3b")]
    Hybrid3b,
    #[value(name = "3a")]
    Fallback3a,
}

impl From<AnalyzeModeArg> for AnalyzeMode {
    fn from(value: AnalyzeModeArg) -> Self {
        match value {
            AnalyzeModeArg::Auto => AnalyzeMode::Auto,
            AnalyzeModeArg::Hybrid3b => AnalyzeMode::Hybrid3b,
            AnalyzeModeArg::Fallback3a => AnalyzeMode::Fallback3a,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum FormatArg {
    Table,
    Json,
}

impl From<FormatArg> for OutputFormat {
    fn from(value: FormatArg) -> Self {
        match value {
            FormatArg::Table => OutputFormat::Table,
            FormatArg::Json => OutputFormat::Json,
        }
    }
}

fn init_tracing() {
    use tracing_subscriber::{fmt, EnvFilter};

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // Logs go to stderr so `analyze --format json` keeps stdout machine-readable.
    let _ = fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();
    let cli = Cli::parse();
    match cli.command {
        Command::Preflight(args) => run_preflight(args).await,
        Command::Capture(args) => run_capture(args).await,
        Command::Load(args) => run_load(args),
        Command::Analyze(args) => run_analyze(args),
        Command::Serve(args) => run_serve(args).await,
        Command::SeedDemo(args) => run_seed_demo(args),
    }
}

async fn run_preflight(args: PreflightArgs) -> anyhow::Result<()> {
    let env: Env = args.env.into();
    let cfg = AppConfig::load_default(env)?;
    let report = preflight::run_preflight(&cfg, &args.symbol, args.save_fixtures).await?;

    println!("preflight decision: {}", report.mode);
    for probe in &report.probes {
        println!(
            "  {}  http={}  captured_at_wib={}  depth_levels={}",
            probe.source, probe.status, probe.captured_at_wib, probe.depth_levels
        );
    }
    println!(
        "  state: {}",
        config::load_pipeline_state(&cfg.state_path())?
            .map(|state| format!(
                "{} (verified_at_wib={})",
                state.mode,
                state.verified_at_wib.unwrap_or_default()
            ))
            .unwrap_or_else(|| "not persisted".to_string())
    );
    Ok(())
}

async fn run_capture(args: CaptureArgs) -> anyhow::Result<()> {
    let env: Env = args.env.into();
    let cfg = AppConfig::load_default(env)?;
    let slot: Slot = args.slot.into();
    let outcome = capture::run_capture(&cfg, slot, args.date.as_deref()).await?;

    println!(
        "capture slot: {} ({})",
        outcome.slot.as_str(),
        outcome.slot.label()
    );
    println!("date: {}", outcome.date_key);
    if let Some(reason) = &outcome.skipped {
        println!("skipped: {reason}");
    }
    if outcome.non_trading {
        println!("non_trading_day: true (recordsTotal: 0, zero retries, exit 0)");
    }
    if let Some(records) = outcome.records_total_s3 {
        println!("S3 recordsTotal: {records}");
    }
    if let Some(records) = outcome.records_total_s4 {
        println!("S4 recordsTotal: {records}");
    }
    println!("staged_files: {}", outcome.files.len());
    for file in &outcome.files {
        println!("  {}", file.display());
    }

    // `--and-load`: chain the idempotent embedded DuckDB ETL for this date.
    if args.and_load {
        let report = warehouse::load(&cfg, Some(&outcome.date_key), None, None)?;
        print_load_report(&report);
    }
    Ok(())
}

fn run_load(args: LoadArgs) -> anyhow::Result<()> {
    // `load` reads no credentials, so config resolution does not depend on the
    // environment; the dev environment is used for path/quota defaults only.
    let cfg = AppConfig::load_default(Env::Dev)?;
    let staging = args.staging_dir.as_deref().map(Path::new);
    let db = args.db.as_deref().map(Path::new);
    let report = warehouse::load(&cfg, args.date.as_deref(), staging, db)?;
    print_load_report(&report);
    Ok(())
}

fn run_analyze(args: AnalyzeArgs) -> anyhow::Result<()> {
    // `analyze` reads only local warehouse data; the dev environment is used for
    // config/path resolution (the persisted preflight verdict supplies the mode).
    let cfg = AppConfig::load_default(Env::Dev)?;
    let mode: AnalyzeMode = args.mode.into();
    let format: OutputFormat = args.format.into();
    let output = analytics::run(&cfg, mode, args.date.as_deref(), format)?;
    if output.ends_with('\n') {
        print!("{output}");
    } else {
        println!("{output}");
    }
    Ok(())
}

fn print_load_report(report: &warehouse::LoadReport) {
    println!("load date: {}", report.date_key);
    println!("database: {}", report.db_path.display());
    if report.non_trading {
        println!("non_trading_day: true (IsTradingDay = false, zero fact rows)");
    }
    println!("applied scripts:");
    for script in &report.applied_scripts {
        println!("  {script}");
    }
    for reason in &report.skipped_reasons {
        println!("  skipped: {reason}");
    }
    println!("row counts:");
    for (table, count) in &report.table_counts {
        println!("  {table:<30} {count}");
    }
}

async fn run_serve(args: ServeArgs) -> anyhow::Result<()> {
    let mut cfg = AppConfig::load_default(Env::Dev)?;
    if let Some(w) = &args.warehouse_dir {
        cfg.warehouse_dir = PathBuf::from(w);
        if args.db.is_none() {
            cfg.db_path = cfg.warehouse_dir.join("idx_dw.duckdb");
        }
    }
    if let Some(d) = &args.db {
        cfg.db_path = PathBuf::from(d);
    }
    if let Some(s) = &args.staging_dir {
        cfg.staging_dir = PathBuf::from(s);
    }
    let mode_override = match args.mode {
        AnalyzeModeArg::Auto => None,
        AnalyzeModeArg::Hybrid3b => Some(Mode::Hybrid3b),
        AnalyzeModeArg::Fallback3a => Some(Mode::Fallback3a),
    };
    let resolved_web = cfg.web.resolve(
        args.host,
        args.port,
        args.static_dir.map(PathBuf::from),
    );
    web::serve(
        cfg,
        ServeConfig {
            host: resolved_web.host,
            port: resolved_web.port,
            mode_override,
            static_dir: resolved_web.static_dir,
        },
    )
    .await
}

fn run_seed_demo(args: SeedDemoArgs) -> anyhow::Result<()> {
    let cfg = AppConfig::load_default(Env::Dev)?;
    let report = demo_seed::seed_demo(&cfg, Path::new(&args.out_dir))?;
    println!("demo bundle seeded at: {}", report.out_dir.display());
    println!("database: {}", report.db_path.display());
    println!("staging: {}", report.staging_dir.display());
    println!("dates loaded: {}", report.dates_loaded.join(", "));
    println!("row counts:");
    for (table, count) in &report.table_counts {
        println!("  {table:<30} {count}");
    }
    Ok(())
}
