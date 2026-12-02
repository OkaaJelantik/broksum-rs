# Backend–Frontend Cleanup, Modularization & Portfolio Documentation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Transform `broksum-rs` from a loosely stitched CLI + Web Dashboard repo into a clean, modular, portfolio-ready backend–frontend codebase with 100% self-contained Bahasa Indonesia project documentation and a one-command `up` / `scripts/dev.sh` workflow.

**Architecture:** Keep the Rust crate at repo root (`Cargo.toml`, `src/`, `sql/`, `tests/`) and the React/TypeScript SPA in `web/` so DuckDB's bundled C++ build cache stays warm. Add `[web]` configuration to `AppConfig` with CLI override precedence, decompose `src/web/queries.rs` (1,456 lines) by API domain under `src/web/queries/`, decompose oversized React pages into domain component folders under `web/src/components/{stock,radar,market}/`, add unified `scripts/dev.sh` + `scripts/up` runner with dynamic Vite proxy target, remove temporary/junk artifacts, and consolidate all project documentation into `README.md`, `web/README.md`, and `docs/*.md` in Bahasa Indonesia with zero links to manually-excluded agentic directories.

**Tech Stack:** Rust (edition 2021, Axum 0.8, DuckDB bundled, Clap 4, Tokio, Serde/TOML), React 19, TypeScript 5.7, Vite 6, Tailwind CSS 4, Vitest 3, Bash.

**Spec:** [`docs/superpowers/specs/2026-12-02-backend-frontend-cleanup-design.md`](../specs/2026-12-02-backend-frontend-cleanup-design.md)

## Global Constraints

- **Cargo Cache Discipline:** Every Rust build/test command MUST use `./scripts/cargo.sh build --all-targets` or `./scripts/cargo.sh test`. Never invoke plain `cargo check`, `cargo run`, or `--bin`.
- **Offline Only:** Zero live HTTP requests to `use.api.co.id` or `www.idx.co.id` during implementation or verification.
- **Zero Secret Leakage:** Never read, print, or commit `.env`, `config/broksum.env`, `DEV_API_KEY`, or `PROD_API_KEY`.
- **Preserved Directories (DO NOT delete or reorganize):** `.agents/`, `.dsh/`, `.archify/`, `skills-lock.json`, `.impeccable.md`, `docs/superpowers/`, `openspec/`, `.envrc`, `scripts/prototype`, `docs/report/` (except deleting `.~lock.Laporan.docx#`), `docs/assets/`, `samples/`, `status/`, `prototype/`.
- **Backward Compatibility:** Zero changes to any `/api/v1/*` route, JSON DTO shape, HTTP status code, SQL DDL/ETL/view, or existing CLI flag names; existing `config.toml` files without `[web]` must continue to parse cleanly.
- **Documentation Language & Isolation:** All project documentation (`README.md`, `web/README.md`, and every `docs/*.md`) MUST be in **Bahasa Indonesia** and **100% self-contained** — zero links or agentic jargon referencing `docs/superpowers/`, `.impeccable.md`, `openspec/`, `.agents/`, `.dsh/`, `.archify/`, `AGENTS.md`, `21stExample.md`, "Tahap 2/3", "harness", or "Worker".

## Review Focus

1. **Old `config/config.toml` without `[web]` section** — `RawConfig` uses `#[serde(deny_unknown_fields)]`, so omitting `[web]` must still load `127.0.0.1:8080` and `./web/dist` defaults without error (pinned in Task 2 `config_defaults_apply_when_optional_keys_omitted` & `config_web_section_defaults_and_validation`).
2. **CLI flags vs `[web]` config precedence in `broksum-rs serve`** — explicit `--host` / `--port` / `--static-dir` must override `config.toml` `[web]`, while omitted flags must inherit `[web]` rather than hardcoding `127.0.0.1:8080` (pinned in Task 2 `config_web_resolve_cli_overrides_precedence`).
3. **Custom port proxy mismatch & orphan backend process in `scripts/up` / `scripts/dev.sh dev`** — running `./scripts/up --port 9090` must pass `VITE_API_TARGET=http://127.0.0.1:9090` to Vite and trap `EXIT INT TERM` to kill the background `broksum-rs serve` cleanly (pinned in Task 5 syntax/help/proxy checks).
4. **Sentinel `999999.0` (`∞ (Offer 0)`) and `FirmName = NULL` regression during React extraction** — extracting `OrderbookRatioChart`, `DepthLadderTable`, and `BrokerAnalysisPanel` from `StockDashboardPage.tsx` must preserve sentinel display and nullable broker fallback (pinned in Task 4 `web/src/__tests__/stock_components.test.tsx`).
5. **Dead links or leaked agentic references in self-contained Bahasa Indonesia docs** — stripping `.agents/`, `.dsh/`, `.archify/`, `.impeccable.md`, `docs/superpowers/`, `openspec/`, and `AGENTS.md` when zipping must leave zero broken links across `README.md`, `web/README.md`, and `docs/*.md` (pinned in Task 6 automated link + forbidden-reference verification script).

---

## File Map

- **Task 1 (Repo Hygiene):**
  - Delete: `docs/report/.~lock.Laporan.docx#`, `web/tsconfig.tsbuildinfo`, `21stExample.md`
  - Modify: `.gitignore`
- **Task 2 (Backend `[web]` Config & Headers):**
  - Modify: `src/config.rs`, `src/main.rs`, `src/lib.rs`, `config/config.example.toml`
  - Modify tests: `tests/config_tests.rs`, `tests/preflight_tests.rs`, `tests/integration_http.rs`, `tests/integration_dw.rs`, `tests/integration_analytics.rs`, `tests/integration_e2e.rs`
- **Task 3 (Backend Queries Split):**
  - Delete: `src/web/queries.rs`
  - Create: `src/web/queries/mod.rs`, `src/web/queries/common.rs`, `src/web/queries/meta.rs`, `src/web/queries/watchlist.rs`, `src/web/queries/stock.rs`, `src/web/queries/market.rs`, `src/web/queries/health.rs`
- **Task 4 (Frontend Modularization + Tests):**
  - Create: `web/src/components/stock/WatchlistSidebar.tsx`, `web/src/components/stock/StockHeaderPanel.tsx`, `web/src/components/stock/OrderbookRatioChart.tsx`, `web/src/components/stock/DepthLadderTable.tsx`, `web/src/components/stock/BrokerAnalysisPanel.tsx`, `web/src/components/stock/Pressure3aSection.tsx`, `web/src/components/stock/MultiDayTrendChart.tsx`
  - Create: `web/src/components/radar/RadarCharts.tsx`, `web/src/components/market/MarketCharts.tsx`
  - Create test: `web/src/__tests__/stock_components.test.tsx`
  - Modify: `web/src/pages/StockDashboardPage.tsx`, `web/src/pages/RadarAnomaliPage.tsx`, `web/src/pages/MarketExplorerPage.tsx`
- **Task 5 (Unified Scripts & `up` Alias):**
  - Create: `scripts/dev.sh`, `scripts/up`
  - Modify: `web/vite.config.ts`
- **Task 6 (Self-Contained Bahasa Indonesia Docs Consolidation):**
  - Move/Update: `PRD.md` → `docs/prd-pipeline.md`, `DESIGN.md` → `docs/design.md`, `catalog.md` → `docs/data-catalog.md`
  - Delete: `STACK.md`
  - Create: `docs/README.md`, `docs/architecture.md`, `docs/api.md`, `docs/operations.md`, `web/README.md`
  - Rewrite: `README.md`
  - Update links only: `AGENTS.md`, `deploy/systemd/broksum-capture@.service` (if `catalog.md` or stale links appear)

---

### Task 1: Repository Hygiene & `.gitignore` Hardening

**Files:**
- Modify: `.gitignore`
- Delete: `docs/report/.~lock.Laporan.docx#`, `web/tsconfig.tsbuildinfo`, `21stExample.md`

**Interfaces:**
- Produces: Clean working tree and `.gitignore` rules ensuring future `npm --prefix web run build` runs never dirty git with `tsconfig.tsbuildinfo` and LibreOffice never tracks lock files.

- [ ] **Step 1: Update `.gitignore` to ignore TypeScript buildinfo and Office lock files**

Append to `.gitignore`:
```gitignore
# TypeScript incremental build info
*.tsbuildinfo

# LibreOffice / Office lock files
**/.~lock.*#
```

- [ ] **Step 2: Remove junk/temporary artifacts from git and working tree**

Run:
```bash
git rm -f "docs/report/.~lock.Laporan.docx#" web/tsconfig.tsbuildinfo 21stExample.md
```
Expected: All three files staged for deletion and removed from disk; `docs/report/Laporan.docx` remains untouched.

- [ ] **Step 3: Verify `git status` and confirm `tsc -b` stays ignored**

Run:
```bash
npm --prefix web run build && git status -s
```
Expected: Vite build succeeds; `git status -s` shows ONLY `.gitignore` modified and the 3 deleted files (NO untracked `web/tsconfig.tsbuildinfo`).

- [ ] **Step 4: Commit Task 1**

```bash
git add .gitignore
git commit -m "chore: remove temporary artifacts and harden gitignore"
```

---

### Task 2: Backend `[web]` Configuration, CLI Precedence & Doc Headers

**Files:**
- Modify: `src/config.rs:28-55`, `src/config.rs:170-200`, `src/config.rs:284-390`, `src/config.rs:411-485`
- Modify: `src/main.rs:1-25`, `src/main.rs:105-135`, `src/main.rs:339-368`
- Modify: `src/lib.rs:1-22`
- Modify: `config/config.example.toml`
- Modify tests: `tests/config_tests.rs:39-175`, `tests/preflight_tests.rs:37-55`, `tests/integration_http.rs:52-67`, `tests/integration_dw.rs:89-103`, `tests/integration_analytics.rs:59-73`, `tests/integration_e2e.rs:103-118`

**Interfaces:**
- Produces in `broksum_rs::config`:
  - `pub const DEFAULT_WEB_HOST: &str = "127.0.0.1";`
  - `pub const DEFAULT_WEB_PORT: u16 = 8080;`
  - `pub const DEFAULT_WEB_STATIC_DIR: &str = "./web/dist";`
  - `#[derive(Clone, Debug, PartialEq, Eq, Deserialize)] #[serde(deny_unknown_fields)] pub struct WebConfig { pub host: String, pub port: u16, pub static_dir: PathBuf }` implementing `Default`
  - `pub fn WebConfig::resolve(&self, host: Option<String>, port: Option<u16>, static_dir: Option<PathBuf>) -> WebConfig`
  - `AppConfig.web: WebConfig`
- Consumed by: `src/main.rs::run_serve`, `tests/config_tests.rs`, and all 5 other integration test config helpers.

- [ ] **Step 1: Write failing tests in `tests/config_tests.rs`**

Add `"web"` to the allowlist in `config_example_toml_holds_no_credentials`, assert `cfg.web == WebConfig::default()` in `config_example_loads_with_spec_defaults`, and append two tests:

```rust
#[test]
fn config_web_section_defaults_and_validation() {
    // Omitting [web] keeps existing guiless config files backward-compatible.
    let omitted = load_toml("watchlist = [\"BBCA\"]\n", Env::Dev).expect("omitted [web] loads");
    assert_eq!(omitted.web.host, DEFAULT_WEB_HOST);
    assert_eq!(omitted.web.port, DEFAULT_WEB_PORT);
    assert_eq!(omitted.web.static_dir, PathBuf::from(DEFAULT_WEB_STATIC_DIR));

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
```

- [ ] **Step 2: Run config tests to confirm they fail**

Run: `./scripts/cargo.sh test --test config_tests`
Expected: FAIL (`WebConfig`, `DEFAULT_WEB_HOST`, `DEFAULT_WEB_PORT`, `DEFAULT_WEB_STATIC_DIR`, and `cfg.web` do not exist yet).

- [ ] **Step 3: Implement `WebConfig` in `src/config.rs` and update `config/config.example.toml`**

In `src/config.rs`:
- Define `DEFAULT_WEB_HOST`, `DEFAULT_WEB_PORT`, `DEFAULT_WEB_STATIC_DIR`, `WebConfig` (with `#[serde(deny_unknown_fields)]`, field defaults, `impl Default`, and `pub fn resolve(&self, host: Option<String>, port: Option<u16>, static_dir: Option<PathBuf>) -> WebConfig`).
- Add `pub web: WebConfig` to `AppConfig` and `#[serde(default)] web: WebConfig` to `RawConfig` (and `RawConfig::default()`).
- Trim `web.host` in `AppConfig::from_raw`.
- Validate `self.web.host.trim().is_empty()` and `self.web.port == 0` in `AppConfig::validate()`.

In `config/config.example.toml`, append:
```toml
# Local read-only Web Dashboard server (`broksum-rs serve`).
# CLI flags (`--host`, `--port`, `--static-dir`) override values set here.
[web]
host = "127.0.0.1"
port = 8080
static_dir = "./web/dist"
```

- [ ] **Step 4: Wire `ServeArgs` precedence and update doc headers in `src/main.rs` and `src/lib.rs`**

In `src/main.rs`:
- Update top `//!` doc comment to describe all 6 subcommands grouped into Data Pipeline (`preflight`, `capture`, `load`, `analyze`) and Local Web Dashboard (`serve`, `seed-demo`).
- Update `ServeArgs`: change `host: Option<String>`, `port: Option<u16>`, `static_dir: Option<String>` (removing hardcoded clap `default_value*` so `None` inherits `cfg.web.*`, while documenting `[web]` defaults in `///` help strings).
- In `run_serve`: call `let resolved_web = cfg.web.resolve(args.host, args.port, args.static_dir.map(PathBuf::from));` and pass `resolved_web.host`, `resolved_web.port`, `resolved_web.static_dir` into `ServeConfig`.

In `src/lib.rs`:
- Update top `//!` doc comment to document the 3 logical layers: (1) Data Pipeline & Warehouse (`config`, `preflight`, `http`, `staging`, `capture`, `warehouse`, `analytics`), (2) Web Presentation Backend & Demo Seeder (`web`, `demo_seed`), and (3) CLI Entrypoint (`src/main.rs`).

- [ ] **Step 5: Update the 6 `AppConfig { ... }` literal helpers in `tests/`**

Add `web: WebConfig::default(),` (importing `WebConfig` from `broksum_rs::config`) in:
- `tests/config_tests.rs::test_config`
- `tests/preflight_tests.rs::test_config`
- `tests/integration_http.rs::app_config`
- `tests/integration_dw.rs::TestWarehouse::cfg`
- `tests/integration_analytics.rs::TestDb::cfg`
- `tests/integration_e2e.rs::e2e_config`

- [ ] **Step 6: Run tests to verify everything compiles and passes**

Run:
```bash
./scripts/cargo.sh test --test config_tests && ./scripts/cargo.sh test --test integration_web_api
```
Expected: All config and web API tests PASS.

- [ ] **Step 7: Commit Task 2**

```bash
git add src/config.rs src/main.rs src/lib.rs config/config.example.toml tests/
git commit -m "feat(config): add [web] config section with CLI override precedence"
```

---

### Task 3: Decompose `src/web/queries.rs` into Domain Submodules

**Files:**
- Delete: `src/web/queries.rs`
- Create: `src/web/queries/mod.rs`
- Create: `src/web/queries/common.rs`
- Create: `src/web/queries/meta.rs`
- Create: `src/web/queries/watchlist.rs`
- Create: `src/web/queries/stock.rs`
- Create: `src/web/queries/market.rs`
- Create: `src/web/queries/health.rs`

**Interfaces:**
- Preserves exact public re-exports at `broksum_rs::web::queries::*` consumed by `src/web/routes.rs`:
  - `resolve_effective_mode`, `resolve_target_date` (from `common`)
  - `query_meta`, `query_dates` (from `meta`)
  - `query_watchlist_anomalies` (from `watchlist`)
  - `query_stock_overview`, `query_stock_orderbook`, `query_stock_brokers`, `query_stock_history` (from `stock`)
  - `query_market_stocks`, `query_market_brokers` (from `market`)
  - `read_pipeline_and_quota`, `query_health_warehouse` (from `health`)

- [ ] **Step 1: Create `src/web/queries/` domain submodules with zero SQL/DTO logic changes**

Split `src/web/queries.rs` cleanly along existing function boundaries:
- `common.rs`: `resolve_effective_mode`, `resolve_target_date`, `compute_change_pct`, `DateSlotPresence`, `inspect_date_slots` (marking internal helpers `pub(super)`).
- `meta.rs`: `query_meta`, `query_dates`.
- `watchlist.rs`: `query_watchlist_anomalies`.
- `stock.rs`: `query_stock_overview`, `query_stock_orderbook`, `query_stock_brokers`, `query_stock_history`.
- `market.rs`: `query_market_stocks`, `query_market_brokers`.
- `health.rs`: `read_pipeline_and_quota`, `query_health_warehouse`.
- `mod.rs`: module doc header, submodule declarations (`mod common; mod health; mod market; mod meta; mod stock; mod watchlist;`), and `pub use` re-exports of all 13 public functions.

- [ ] **Step 2: Remove `src/web/queries.rs`**

Run: `git rm src/web/queries.rs`

- [ ] **Step 3: Run full offline Rust test suite and build check**

Run: `./scripts/cargo.sh test`
Expected: 100% of unit, integration, web API, web E2E, and pipeline tests PASS with zero compiler warnings in `src/web/`.

- [ ] **Step 4: Commit Task 3**

```bash
git add src/web/queries/
git commit -m "refactor(web): split monolithic queries.rs into domain submodules"
```

---

### Task 4: Modularize Frontend Oversized Pages & Add Component Tests

**Files:**
- Create: `web/src/components/stock/WatchlistSidebar.tsx`
- Create: `web/src/components/stock/StockHeaderPanel.tsx`
- Create: `web/src/components/stock/OrderbookRatioChart.tsx`
- Create: `web/src/components/stock/DepthLadderTable.tsx`
- Create: `web/src/components/stock/BrokerAnalysisPanel.tsx`
- Create: `web/src/components/stock/Pressure3aSection.tsx`
- Create: `web/src/components/stock/MultiDayTrendChart.tsx`
- Create: `web/src/components/radar/RadarCharts.tsx`
- Create: `web/src/components/market/MarketCharts.tsx`
- Create test: `web/src/__tests__/stock_components.test.tsx`
- Modify: `web/src/pages/StockDashboardPage.tsx`
- Modify: `web/src/pages/RadarAnomaliPage.tsx`
- Modify: `web/src/pages/MarketExplorerPage.tsx`

**Interfaces:**
- Consumes: existing types from `web/src/api/types.ts`, formatting helpers from `web/src/utils/format.ts`, and `AnomalyBadge` / `EmptyStates`.
- Produces named exports:
  - `WatchlistSidebar`, `StockHeaderPanel`, `OrderbookRatioChart`, `DepthLadderTable`, `BrokerAnalysisPanel`, `Pressure3aSection`, `MultiDayTrendChart`
  - `Scatter3bChart`, `WatchlistComparisonBars`, `Scatter3aChart`, `avgRatio` (in `RadarCharts.tsx`)
  - `ForeignTop10Panel`, `TopBrokersBar` (in `MarketCharts.tsx`)

- [ ] **Step 1: Write failing component unit test `web/src/__tests__/stock_components.test.tsx`**

Test the extracted stock components directly for the edge cases listed in Review Focus:
1. `OrderbookRatioChart` renders sentinel `∞ (Offer 0)` without crashing or displaying `999999`.
2. `DepthLadderTable` renders populated bid/offer rows and shows empty notice when `orderbook` has 0 levels.
3. `BrokerAnalysisPanel` renders `FirmName = NULL` broker rows using `display_name` (`IDFirm` fallback `"ZZ"`), never printing `"null"`.

- [ ] **Step 2: Run Vitest to confirm the new test fails before extraction**

Run: `npm --prefix web test -- --run`
Expected: FAIL (cannot resolve extracted component modules under `../components/stock/`).

- [ ] **Step 3: Extract Stock Dashboard components under `web/src/components/stock/` and slim `StockDashboardPage.tsx`**

Move each cohesive visual block from `StockDashboardPage.tsx` into its own file under `web/src/components/stock/` without changing DOM semantics, CSS variables, Tailwind classes, or Indonesian copy:
- `WatchlistSidebar.tsx`: desktop `248px` sidebar + mobile horizontal watchlist strip + filter input.
- `StockHeaderPanel.tsx`: stock identity, OHLC/change metrics, foreign flow, non-regular volume, anomaly badge & plain-language insight banner.
- `OrderbookRatioChart.tsx`: Chart A1 (3-slot Bid/Offer ratio SVG chart).
- `DepthLadderTable.tsx`: Chart A2 (orderbook depth ladder + slot/depth controls or passed props).
- `BrokerAnalysisPanel.tsx`: Chart B (`DivergingBrokerChart` + `BrokerCompactTable` + Lot/Value toggle).
- `Pressure3aSection.tsx`: Fallback 3A section.
- `MultiDayTrendChart.tsx`: Chart C multi-day SVG chart with interactive date cross-filtering.
- Refactor `StockDashboardPage.tsx` to compose these 7 components (~180–260 lines).

- [ ] **Step 4: Extract `RadarCharts.tsx` and `MarketCharts.tsx`**

- Move `avgRatio`, `Scatter3bChart`, `WatchlistComparisonBars`, `Scatter3aChart` from `RadarAnomaliPage.tsx` into `web/src/components/radar/RadarCharts.tsx` and import them in `RadarAnomaliPage.tsx`.
- Move `ForeignTop10Panel`, `TopBrokersBar` from `MarketExplorerPage.tsx` into `web/src/components/market/MarketCharts.tsx` and import them in `MarketExplorerPage.tsx`.

- [ ] **Step 5: Run Vitest and full TypeScript/Vite build**

Run:
```bash
npm --prefix web test -- --run && npm --prefix web run build
```
Expected: All Vitest test files (`format.test.ts`, `components.test.tsx`, `stock_components.test.tsx`) PASS; `tsc -b && vite build` succeeds with 0 errors.

- [ ] **Step 6: Commit Task 4**

```bash
git add web/src/
git commit -m "refactor(web): extract domain chart and panel components from monolithic pages"
```

---

### Task 5: Unified Dev/Demo Runner, `up` Alias & Dynamic Vite Proxy

**Files:**
- Modify: `web/vite.config.ts:5-16`
- Create: `scripts/dev.sh`
- Create: `scripts/up`

**Interfaces:**
- `web/vite.config.ts`: reads `process.env.VITE_API_TARGET ?? 'http://127.0.0.1:8080'` for `/api` proxy target.
- `scripts/dev.sh`: executable bash script supporting:
  - `up [--demo] [--mode auto|3b|3a] [--port 8080]` (and `dev` alias): builds debug binary via `./scripts/cargo.sh build --all-targets` if absent, auto-seeds `demo_data/` when `--demo` is set OR `warehouse/idx_dw.duckdb` does not exist, ensures `web/node_modules` exists, starts `broksum-rs serve` in background with `EXIT INT TERM` cleanup trap, and runs `VITE_API_TARGET=http://127.0.0.1:<port> npm --prefix web run dev` in foreground.
  - `demo [--mode auto|3b|3a] [--port 8080] [--host 127.0.0.1] [--reseed] [--rebuild]`: builds binary & `web/dist` (if missing or `--rebuild`), seeds `demo_data/` (if missing or `--reseed`), and runs single-port `broksum-rs serve` serving both `/api/v1/*` and `./web/dist`.
  - `check`: runs `./scripts/cargo.sh test`, `npm --prefix web test -- --run`, and `npm --prefix web run build`.
  - `-h|--help|help`: prints concise usage in Bahasa Indonesia.
- `scripts/up`: executable wrapper forwarding `exec "$(dirname "${BASH_SOURCE[0]}")/dev.sh" up "$@"` (automatically available as `up` via `.envrc` `PATH_add scripts`).

- [ ] **Step 1: Update `web/vite.config.ts` to read `VITE_API_TARGET`**

Replace the hardcoded `'http://127.0.0.1:8080'` proxy target with `process.env.VITE_API_TARGET ?? 'http://127.0.0.1:8080'`.

- [ ] **Step 2: Create executable `scripts/dev.sh` and `scripts/up`**

Write `scripts/dev.sh` (`set -euo pipefail`, `chmod +x`) implementing `up`, `dev`, `demo`, `check`, and `--help` (strictly invoking `./scripts/cargo.sh`, never plain `cargo check`/`cargo run`/`--bin`, never touching external APIs, trapping `EXIT INT TERM` to stop background backend PID cleanly).
Write `scripts/up` (`chmod +x`):
```bash
#!/usr/bin/env bash
exec "$(dirname "${BASH_SOURCE[0]}")/dev.sh" up "$@"
```

- [ ] **Step 3: Verify shell syntax, help output, and full `check` suite**

Run:
```bash
bash -n scripts/dev.sh scripts/up && ./scripts/dev.sh --help && ./scripts/up --help && ./scripts/dev.sh check
```
Expected: Zero syntax errors, help prints cleanly, and `./scripts/dev.sh check` passes Rust tests + Vitest + Vite production build.

- [ ] **Step 4: Commit Task 5**

```bash
git add web/vite.config.ts scripts/dev.sh scripts/up
git commit -m "chore(scripts): add unified dev/demo runner, up alias, and configurable Vite proxy"
```

---

### Task 6: Consolidate & Rewrite Self-Contained Bahasa Indonesia Documentation

**Files:**
- Move: `PRD.md` → `docs/prd-pipeline.md`
- Move: `DESIGN.md` → `docs/design.md`
- Move: `catalog.md` → `docs/data-catalog.md`
- Delete: `STACK.md`
- Create: `docs/README.md`, `docs/architecture.md`, `docs/api.md`, `docs/operations.md`, `web/README.md`
- Rewrite: `README.md`
- Modify (stale links only): `AGENTS.md`, `deploy/systemd/broksum-capture@.service`

**Interfaces:**
- All project documentation (`README.md`, `web/README.md`, `docs/*.md`) MUST be in **Bahasa Indonesia**, accurate to the current codebase (6 CLI subcommands, 10 `/api/v1/*` endpoints, `[web]` config, `scripts/up` & `scripts/dev.sh`, custom SVG charts rather than ECharts/Recharts, modularized `src/web/queries/` & `web/src/components/{stock,radar,market}/`), and **100% self-contained** (zero links or agentic jargon referencing `docs/superpowers/`, `.impeccable.md`, `openspec/`, `.agents/`, `.dsh/`, `.archify/`, `AGENTS.md`, `21stExample.md`, "Tahap 2/3", "harness", or "Worker").

- [ ] **Step 1: Move existing root reference docs into `docs/` and remove superseded `STACK.md`**

Run:
```bash
git mv PRD.md docs/prd-pipeline.md
git mv DESIGN.md docs/design.md
git mv catalog.md docs/data-catalog.md
git rm STACK.md
```

- [ ] **Step 2: Create `docs/architecture.md`, `docs/api.md`, `docs/operations.md`, `docs/README.md`, and `web/README.md` (all Bahasa Indonesia, self-contained)**

- `docs/architecture.md`: Fullstack architecture & tech stack (Data Pipeline Rust+Staging+DuckDB Star Schema + Local Web API Axum/ServeDir + React 19/TS/Vite/Tailwind/Custom SVG SPA + bidirectional DuckDB lock-retry + Hybrid 3B vs Fallback 3A + backend/frontend module maps + `scripts/cargo.sh` cache note).
- `docs/api.md`: Verified contract for all 10 `GET /api/v1/*` endpoints from `src/web/routes.rs` & `src/web/dto.rs` (params, defaults, `RatioValue` sentinel, tagged unions, error envelope `{ "error": "..." }`, `503 Retry-After: 1`, SPA fallback vs API 404 separation).
- `docs/operations.md`: Complete pipeline operations manual in Bahasa Indonesia migrated from old `README.md` (prerequisites, install, `config.toml` resolution including `[web]`, secrets/env rules, mandatory 2-hit preflight decision table, 5 WIB slots, `systemd --user` enable/disable/rollback, full CLI reference tables for all 6 subcommands, troubleshooting table).
- `docs/README.md`: Master documentation index organized cleanly into Arsitektur & API, Operasional, Desain & Produk, dan Bukti Riset & Prototipe (`../samples/`, `../status/`, `../prototype/`).
- `web/README.md`: Dedicated frontend guide in Bahasa Indonesia (Node/npm prerequisites, `dev`/`build`/`preview`/`test`, Vite `/api` proxy & `VITE_API_TARGET`, modularized directory layout, Light/Dark design tokens & typography, UI edge-case guarantees).

- [ ] **Step 3: Update migrated `docs/design.md`, `docs/prd-pipeline.md`, and `docs/data-catalog.md` for self-containment & accuracy**

- `docs/design.md`: Update status to **Terimplementasi (MVP Selesai)**; remove all links/mentions of `docs/superpowers/`, `.impeccable.md`, `21stExample.md`, "Tahap 1/2/3", "harness", "agent"; repoint architecture/API links to `architecture.md` and `api.md`; fold in domain glossary, Web Dashboard goals/non-goals/anti-goals, deterministic 5-label plain-language verdict templates, adaptive edge-case rules, and inline visual do/don't table; update prototype image links to `../prototype/exports/...`.
- `docs/prd-pipeline.md`: Update status header to **Terimplementasi — PRD Pipeline Data Warehouse Inti** (adding a note that the historical out-of-scope Web Dashboard is now implemented and documented in `architecture.md` & `design.md`, and replacing "Tim harness" wording in header/body with neutral phrasing "Tim pengembang").
- `docs/data-catalog.md`: Update relative links `samples/` → `../samples/` and `status/` → `../status/`.

- [ ] **Step 4: Rewrite root `README.md` (Bahasa Indonesia portfolio entry point) and fix stale doc paths in `AGENTS.md` & `deploy/systemd/broksum-capture@.service`**

- `README.md`: Crisp portfolio landing page (~180–240 lines) with overview, Mermaid fullstack architecture diagram, quickstart (`./scripts/up` / `up` and `./scripts/dev.sh demo` + manual equivalent), dev & check commands, 6-subcommand CLI table, 10-endpoint REST API overview, clean repo structure (core + research/prototype only, no agentic folders), and documentation index.
- `AGENTS.md`: Update ONLY moved/broken reference links (`PRD.md` → `docs/prd-pipeline.md`, `DESIGN.md` → `docs/design.md`, `STACK.md` → `docs/architecture.md`, `catalog.md` → `docs/data-catalog.md`, `openspec/changes/idx-dw-pipeline/` → `openspec/changes/archive/2026-11-22-idx-dw-pipeline/`).
- `deploy/systemd/broksum-capture@.service`: Update `README.md` reference to `docs/operations.md` where it cites section 4.2 secrets setup if needed.

- [ ] **Step 5: Run automated link audit, self-containment check, live local smoke check, and `./scripts/dev.sh check`**

Run:
1. Automated Python verification over `README.md`, `web/README.md`, `docs/*.md`, and `AGENTS.md`:
   - Confirm every relative markdown link `[...](...)` resolves to an existing file or directory on disk.
   - Confirm `README.md`, `web/README.md`, and `docs/*.md` contain ZERO occurrences of forbidden agentic references (`docs/superpowers`, `superpowers/`, `.impeccable.md`, `openspec`, `.agents`, `.dsh`, `.archify`, `AGENTS.md`, `21stExample`, `Tahap 2`, `Tahap 3`, `harness`).
2. Run `./scripts/dev.sh check` (Rust test suite + Vitest + Vite build).
3. Run offline CLI & server smoke test:
   - `target/debug/broksum-rs --help` and `target/debug/broksum-rs serve --help`
   - Start `target/debug/broksum-rs serve` against an isolated `/tmp` demo seed on a free port, `curl -sf http://127.0.0.1:<port>/api/v1/meta`, confirm `"warehouse_ready":true`, then terminate the process cleanly and clean `/tmp`.
4. Inspect `git status` and confirm all preserved directories (`.agents/`, `.dsh/`, `.archify/`, `skills-lock.json`, `.impeccable.md`, `docs/superpowers/`, `openspec/`, `docs/report/Laporan.docx`, `docs/assets/`, `samples/`, `status/`, `prototype/`) remain intact.

- [ ] **Step 6: Commit Task 6**

```bash
git add README.md web/README.md docs/ AGENTS.md deploy/
git commit -m "docs: consolidate self-contained Bahasa Indonesia backend-frontend documentation"
```
