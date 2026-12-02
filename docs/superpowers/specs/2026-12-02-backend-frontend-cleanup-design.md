# Design Specification: Backend–Frontend Cleanup, Modularization & Portfolio Documentation (`broksum-rs`)

**Date:** 2026-12-02  
**Branch:** `refactor`  
**Selected Approach:** Option 1 — Logical Backend–Frontend Separation (Keep Cargo at Root) + Docs Consolidation + Code Modularization  
**Documentation Language:** Bahasa Indonesia (uniform across `README.md`, `web/README.md`, and all `docs/*.md`)  
**Archive Isolation:** Core project documentation (`README.md`, `web/README.md`, `docs/*.md`) is 100% self-contained with zero references to manually-excluded agentic/superpowers/openspec folders  
**Status:** Approved (with user addition: short `scripts/up` / `up` alias to bring up backend + frontend together)

---

## 1. Intent & Why

`broksum-rs` started as a guiless Rust CLI + embedded DuckDB Data Warehouse pipeline (`preflight`, `capture`, `load`, `analyze`). Recently, an OLAP Web Dashboard (`broksum-rs serve`, `seed-demo`, and a React/TypeScript SPA under `web/`) was added on top of it.

Because the web layer was added incrementally without reorganizing the repository or updating the original CLI-only documentation, the codebase currently looks like two loosely stitched systems:
- Root `README.md`, `PRD.md`, `STACK.md`, `DESIGN.md`, and Rust module headers still contain guiless assumptions, outdated statuses, incorrect library mentions (`ECharts/Recharts` vs actual custom SVG), and broken links to archived OpenSpec paths.
- Root directory is cluttered with 10+ top-level markdown/reference files (including a raw third-party UI prompt dump `21stExample.md`), plus committed build/editor artifacts (`web/tsconfig.tsbuildinfo`, `docs/report/.~lock.Laporan.docx#`).
- Backend and frontend boundaries lack operational glue (`[web]` configuration in `config.toml`, unified dev/demo runner script) and have two large monolithic source files (`src/web/queries.rs` at 1,456 lines; `web/src/pages/StockDashboardPage.tsx` at 1,226 lines).

**Target audience & lifecycle:**
- This repository is an **academic coursework implementation** (not intended for cloud/production deployment), which the author plans to publish on **GitHub as a portfolio project** and **compress into a hand-in archive** complete with project documentation.
- The author will **manually exclude** superpowers, skills, and agentic workflow files when creating the archive, so those directories must remain intact and cleanly separated from project documentation.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
1. **Portfolio-Ready Root & Unified Documentation:** Rewrite `README.md` as a clear fullstack Data Warehouse + Web Dashboard showcase (including a 2-minute offline demo quickstart requiring zero API keys), add `web/README.md`, and consolidate all project documentation under `docs/` with zero stale narratives or broken internal links.
2. **Clear Logical Backend–Frontend Architecture:** Keep the Rust crate at repo root and the React SPA in `web/`, while making the internal boundary unmistakable:
   - Modularize `src/web/queries.rs` by API domain under `src/web/queries/`.
   - Modularize monolithic frontend pages (`StockDashboardPage.tsx`, `RadarAnomaliPage.tsx`, `MarketExplorerPage.tsx`) by extracting focused visualization/panel components.
   - Integrate `[web]` configuration into `AppConfig` & `config/config.example.toml` with CLI flag override precedence.
   - Provide a single unified `scripts/dev.sh` workflow for offline demo, concurrent backend+frontend dev, and full build/test verification.
3. **Repository Hygiene:** Remove committed temporary/junk artifacts (`docs/report/.~lock.Laporan.docx#`, `web/tsconfig.tsbuildinfo`, `21stExample.md`) and harden `.gitignore`.
4. **Zero Regression:** Preserve 100% of existing CLI contracts, `/api/v1/*` JSON schemas, SQL Star Schema/views, visual UI behavior, and offline test parity.

### Non-Goals
- Moving `Cargo.toml` / `src/` into a `backend/` subdirectory or renaming `web/` to `frontend/`.
- Deleting or reorganizing agentic/superpowers/skills folders (`.agents/`, `.dsh/`, `.archify/`, `skills-lock.json`, `.impeccable.md`, `docs/superpowers/`, `openspec/`) or academic report/evidence artifacts (`docs/report/` except the lock file, `docs/assets/`, `samples/`, `status/`, `prototype/`).
- Changing any `/api/v1/*` endpoint URL, query parameter, JSON field name, HTTP status behavior, DuckDB schema, or UI visual theme/copy.
- Adding deployment infrastructure (Docker, cloud CI/CD, auth/login, systemd daemon unit for `serve`).

### Anti-Goals
- **Triggering a ~20-minute DuckDB C++ rebuild:** Any change that alters Cargo manifest paths or runs forbidden `cargo check`/`cargo run`/`--bin` commands instead of `./scripts/cargo.sh`.
- **Accidental deletion of user coursework or agentic setup:** Touching `docs/report/Laporan.docx`, `docs/assets/Baseline.docx`, `samples/`, `status/`, `prototype/`, `.agents/`, `.dsh/`, `openspec/`, or `docs/superpowers/`.
- **Breaking existing Rust or Vitest test suites** or making any live HTTP requests to `idx.co.id` or `api.co.id`.
- **Mixing agentic files into core `docs/*.md` files** in a way that complicates manual exclusion when zipping the project.

---

## 3. Hard Constraints

1. **Cargo Cache Discipline (`scripts/cargo.sh`):** All Rust builds and tests MUST use `./scripts/cargo.sh build --all-targets` and `./scripts/cargo.sh test`. Never run plain `cargo check`, `cargo run`, or `--bin`.
2. **Offline Verification Only:** Zero live network calls to `use.api.co.id` or `www.idx.co.id`. All tests run strictly against `wiremock` and `tests/fixtures/`.
3. **Zero Secret Exposure:** Never read, print, or commit `config/broksum.env`, `.env`, `DEV_API_KEY`, or `PROD_API_KEY`.
4. **API & CLI Backward Compatibility:** All 6 CLI subcommands (`preflight`, `capture`, `load`, `analyze`, `serve`, `seed-demo`) and all 10 `GET /api/v1/*` endpoints must retain exact existing contracts. Existing `config.toml` files without a `[web]` section must continue to parse without error.
5. **Existing `AppConfig` Struct Literals:** Six integration test files (`tests/config_tests.rs`, `tests/preflight_tests.rs`, `tests/integration_http.rs`, `tests/integration_dw.rs`, `tests/integration_analytics.rs`, `tests/integration_e2e.rs`) construct `AppConfig { ... }` literally; adding `web: WebConfig` requires updating those six test helper constructors.

---

## 4. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
|---|---|---|---|
| **Option 1: Logical Split (Keep Cargo at Root) + Docs Consolidation + Code Modularization** | Keep Rust crate at root and SPA in `web/`; consolidate docs into `docs/`; rewrite `README.md` + add `web/README.md`; split `src/web/queries.rs` and large React pages; add `[web]` config & `scripts/dev.sh`; clean junk & `.gitignore`. | Preserves warm DuckDB C++ build cache (0 rebuild penalty), keeps all existing paths/tests intact, yields a clean portfolio root and readable fullstack codebase. Compromise: Rust stays at root rather than `backend/`. | **Selected (Approved by User)** |
| **Option 2: Physical Monorepo Split (`backend/` + `frontend/`)** | Everything in Option 1, plus move `Cargo.toml`, `src/`, `sql/`, `tests/` to `backend/` and rename `web/` to `frontend/`. | Textbook `backend/` + `frontend/` root layout, but breaks Cargo unit hashes (forcing ~20-min OOM-prone DuckDB C++ rebuild) and requires rewriting paths across `scripts/cargo.sh`, `src/config.rs`, `tests/`, `demo_seed.rs`, and `deploy/systemd/`. | Rejected |
| **Option 3: Docs & Hygiene Only** | Reorganize docs, rewrite `README.md`, fix links, clean junk, and add dev script without touching `src/` or `web/src/`. | Lowest risk and fastest, but leaves 1,456-line `queries.rs`, 1,226-line `StockDashboardPage.tsx`, and missing `[web]` config unresolved, leaving the codebase still feeling bolted-on. | Rejected |

---

## 5. Detailed Design

### 5.1. Repository Layout & Hygiene

#### Files Removed or Untracked
- **Delete:** `docs/report/.~lock.Laporan.docx#` (stray LibreOffice lock file).
- **Untrack & Delete:** `web/tsconfig.tsbuildinfo` (TypeScript incremental build cache).
- **Delete:** `21stExample.md` (raw third-party `crypto-dashboard.tsx` prompt dump used temporarily during visual calibration; its distilled design rules already live in `docs/design.md`).
- **Move (via `git mv` where helpful):**
  - `PRD.md` → `docs/prd-pipeline.md`
  - `DESIGN.md` → `docs/design.md`
  - `catalog.md` → `docs/data-catalog.md`
- **Consolidate & Remove:**
  - `STACK.md` → content merged, updated, and expanded into `docs/architecture.md`; remove root `STACK.md`.

#### `.gitignore` Additions
Append patterns to prevent build/editor clutter from returning:
```gitignore
# TypeScript incremental build info
*.tsbuildinfo

# LibreOffice / Office lock files
**/.~lock.*#
```

#### Directories Explicitly Preserved Untouched
- **Agentic / Superpowers / Skills (for manual exclusion by user when archiving):** `.agents/`, `.dsh/`, `.archify/`, `skills-lock.json`, `.impeccable.md`, `docs/superpowers/`, `openspec/`, `.envrc`, `scripts/prototype`.
- **Exception for `AGENTS.md`:** Kept at repo root as the agentic guide, with ONLY its broken/moved document path references updated (`PRD.md` → `docs/prd-pipeline.md`, `DESIGN.md` → `docs/design.md`, `STACK.md` → `docs/architecture.md`, `catalog.md` → `docs/data-catalog.md`, `openspec/changes/idx-dw-pipeline/` → `openspec/changes/archive/2026-11-22-idx-dw-pipeline/`).
- **Coursework Report & Research Evidence:** `docs/report/` (all files except `.~lock.Laporan.docx#`), `docs/assets/`, `samples/`, `status/`, `prototype/`.

---

### 5.2. Documentation Architecture (Bahasa Indonesia & 100% Self-Contained)

**Decisions confirmed by user:**
- **Language:** All 6 newly written/rewritten documents (`README.md`, `web/README.md`, `docs/README.md`, `docs/architecture.md`, `docs/api.md`, `docs/operations.md`) are written in **Bahasa Indonesia**, uniform with `docs/prd-pipeline.md`, `docs/design.md`, `docs/data-catalog.md`, `docs/report/Laporan.docx`, and the Web UI copy.
- **100% Self-Contained Archive Rule:** `README.md`, `web/README.md`, and every file in `docs/*.md` MUST have **zero links and zero agentic workflow jargon** pointing to manually-excluded directories (`docs/superpowers/`, `.impeccable.md`, `openspec/`, `.agents/`, `.dsh/`, `.archify/`, `AGENTS.md`, "Tahap 2/3", "harness", "Worker"). When the user strips agentic directories before zipping, zero links break and no technical/product specification is lost.

#### Root `README.md` (Halaman Depan Portofolio — Bahasa Indonesia)
Rewritten cleanly (~180–240 lines, scannable) covering:
1. **Ringkasan & Sorotan Proyek:** Pipeline Data Warehouse mikrostruktur IDX (Rust + Embedded DuckDB Star Schema, mode Hybrid 3B / Fallback 3A) + Web Dashboard OLAP lokal (Axum Read-Only API + React/TypeScript SPA).
2. **Diagram Arsitektur Sistem (Mermaid):** Sumber Data (`S1`–`S4`) → Rust Capture CLI → Immutable Staging (`staging/`) → DuckDB Star Schema Pure-SQL (`warehouse/`) → Lapisan Presentasi Ganda (CLI `analyze` & Local Web API `serve` → React SPA `web/`).
3. **Quickstart Demo Offline 2 Menit (Tanpa API Key):** Menjalankan `demo_data/` + Web Dashboard melalui `./scripts/dev.sh demo` (beserta perintah manual ekuivalen `seed-demo` + `serve` agar transparan).
4. **Alur Pengembangan (Backend + Frontend):** Menjalankan `broksum-rs serve` bersamaan dengan Vite HMR (`./scripts/dev.sh dev`) dan verifikasi build/test penuh (`./scripts/dev.sh check`).
5. **Ringkasan Subcommand CLI:** Tabel lengkap seluruh **6** subcommand (`preflight`, `capture`, `load`, `analyze`, `serve`, `seed-demo`) dengan flag utama.
6. **Ringkasan REST API:** Tabel ringkas 10 endpoint `GET /api/v1/*` yang menunjuk ke `docs/api.md`.
7. **Struktur Repositori:** Peta folder bersih untuk kode inti (`src/`, `sql/`, `web/`, `config/`, `deploy/`, `scripts/`, `tests/`, `docs/`) dan folder bukti riset/prototipe (`samples/`, `status/`, `prototype/`). Tidak mencantumkan folder agentic.
8. **Indeks Dokumentasi:** Tautan langsung ke `docs/README.md`, `docs/architecture.md`, `docs/api.md`, `docs/operations.md`, `docs/design.md`, `docs/prd-pipeline.md`, `docs/data-catalog.md`, dan `web/README.md`.

#### `docs/` Structure (Dokumentasi Proyek Mandiri — Bahasa Indonesia)
- `docs/README.md`: Indeks utama dokumentasi proyek (Arsitektur & API, Operasional, Desain & Produk, Bukti Riset & Prototipe), 100% mandiri tanpa tautan ke direktori agentic.
- `docs/architecture.md`: Referensi arsitektur & tech stack terpadu (menggantikan `STACK.md`, ditulis dalam Bahasa Indonesia):
  - Lapisan Data Pipeline (Rust CLI, kontrak staging, Star Schema DuckDB 5 Dimensi + 4 Fakta, ETL Pure-SQL & view analitik 3B/3A).
  - Lapisan Web Presentation (`broksum-rs serve` berbasis Axum + `tower-http::ServeDir`, SPA React 19 + TypeScript 5.7 + Vite 6 + Tailwind CSS 4 + **visualisasi SVG kustom** — mengoreksi catatan lama tentang ECharts/Recharts).
  - Pemetaan modul backend (`pipeline` vs `web` vs `demo_seed`) dan modul frontend (`api`, `context`, `components/{stock,radar,market}`, `pages`, `utils`).
  - Strategi konkurensi DuckDB (*bidirectional lock-retry*: writer di `warehouse::connect` + koneksi *ephemeral* `AccessMode::ReadOnly` di `web::db::query_readonly`), isolasi mode/state, dan fallback freshness tanpa `_manifest.jsonl`.
  - Disiplin build cache (`scripts/cargo.sh` & catatan `duckdb` bundled).
- `docs/api.md`: Kontrak lengkap REST API *read-only* `GET /api/v1/*` dalam Bahasa Indonesia yang diverifikasi terhadap `src/web/routes.rs` & `src/web/dto.rs` (seluruh 10 endpoint, parameter query & default, struktur sentinel `RatioValue` untuk `999999.0` → `∞ (Offer 0)`, tagged union `WatchlistAnomaliesResponse` & `StockOverviewResponse`, format error `{ "error": "..." }`, respons `503 Retry-After: 1` saat lock, serta pemisahan SPA fallback vs JSON 404 pada `/api/v1/*`).
- `docs/operations.md`: Panduan operasional pipeline lengkap dalam Bahasa Indonesia (dimigrasi dari `README.md` lama): prasyarat, build & instalasi, resolusi `config.toml` (termasuk blok `[web]`), pengelolaan rahasia/env, gerbang *preflight* wajib 2-hit + tabel keputusan, jadwal 5 slot WIB, setup/disable/rollback `systemd --user`, referensi flag CLI lengkap untuk semua 6 subcommand, dan tabel troubleshooting. Seluruh referensi `openspec/changes/idx-dw-pipeline/` diganti dengan referensi mandiri ke `docs/architecture.md` & `src/main.rs`.
- `docs/design.md`: Dimigrasi dari `DESIGN.md` dan dirapikan agar 100% mandiri:
  - Status diubah menjadi **Terimplementasi (MVP Selesai)**.
  - Hapus semua tautan ke `docs/superpowers/specs/...`, `.impeccable.md`, dan `21stExample.md`, serta hilangkan framing agentic ("Tahap 1/2/3", "harness", "agent").
  - Arahkan referensi arsitektur & kontrak API ke `docs/architecture.md` dan `docs/api.md`.
  - Lipat (*fold*) detail produk non-agentic yang sebelumnya hanya ada di spec superpowers (kamus domain singkat untuk pembaca non-trader, tujuan/non-tujuan/anti-tujuan Web Dashboard, aturan kalimat *Plain-Language Insight* deterministik untuk 5 label, aturan adaptif 3B/3A/unverified/holiday/`FirmName = NULL`, serta tabel prinsip visual *do/don't* secara mandiri tanpa menyebut `21stExample.md`).
  - Perbarui tautan prototipe menjadi `../prototype/exports/...`.
- `docs/prd-pipeline.md`: Dimigrasi dari `PRD.md` dengan pembaruan header status menjadi **Terimplementasi — PRD Pipeline Data Warehouse Inti** (menjelaskan bahwa bagian *Out-of-Scope dashboard* pada dokumen historis ini kini telah direalisasikan pada lapisan Web Dashboard di `docs/architecture.md` & `docs/design.md`), serta membersihkan istilah "tim harness" di catatan header bila mengganggu keterbacaan sambil mempertahankan isi kebutuhan pipeline historis.
- `docs/data-catalog.md`: Dimigrasi dari `catalog.md` dengan tautan relatif disesuaikan (`../samples/...`, `../status/...`).
- `web/README.md`: Dokumentasi frontend khusus dalam Bahasa Indonesia (prasyarat Node.js/npm, perintah `dev`/`build`/`preview`/`test`, konfigurasi proxy `/api` di Vite dengan override `VITE_API_TARGET`, struktur folder hasil modularisasi, sistem token warna Light/Dark + tipografi, serta daftar penanganan kondisi tepi UI).

#### Code Comment & Auxiliary Link Cleanup
- Update top-level doc comments in `src/main.rs` (all 6 subcommands) and `src/lib.rs` (group modules into Pipeline, Web API/Demo, and CLI entrypoint).
- Fix `catalog.md` reference in `deploy/systemd/` / `docs/operations.md` where applicable.

---

### 5.3. Backend Modularization & Configuration (`src/`, `config/`)

#### 1. Add Optional `[web]` Config Section
- In `src/config.rs`:
  - Add public constants:
    - `DEFAULT_WEB_HOST: &str = "127.0.0.1"`
    - `DEFAULT_WEB_PORT: u16 = 8080`
    - `DEFAULT_WEB_STATIC_DIR: &str = "./web/dist"`
  - Add `#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]` `#[serde(deny_unknown_fields)]` `pub struct WebConfig`:
    - `#[serde(default = "default_web_host")] pub host: String`
    - `#[serde(default = "default_web_port")] pub port: u16`
    - `#[serde(default = "default_web_static_dir")] pub static_dir: PathBuf`
    - Implement `Default for WebConfig`.
  - Add `pub web: WebConfig` to `AppConfig` and `#[serde(default)] web: WebConfig` to `RawConfig`.
  - Validate in `AppConfig::validate()`:
    - `self.web.host.trim()` must not be empty.
    - `self.web.port` must be `> 0`.
  - Trim `web.host` in `AppConfig::from_raw`.
- In `config/config.example.toml`:
  - Add a clearly documented `[web]` section (`host = "127.0.0.1"`, `port = 8080`, `static_dir = "./web/dist"`).
- In `src/main.rs`:
  - Change `ServeArgs.host`, `ServeArgs.port`, `ServeArgs.static_dir` to `Option<String>`, `Option<u16>`, `Option<String>` (updating help text to indicate fallback to `config.toml` `[web]` defaults).
  - In `run_serve`: resolve `host = args.host.unwrap_or_else(|| cfg.web.host.clone())`, `port = args.port.unwrap_or(cfg.web.port)`, `static_dir = args.static_dir.map(PathBuf::from).unwrap_or_else(|| cfg.web.static_dir.clone())`.
- Update the 6 `AppConfig { ... }` literal helpers in `tests/` (`config_tests.rs`, `preflight_tests.rs`, `integration_http.rs`, `integration_dw.rs`, `integration_analytics.rs`, `integration_e2e.rs`) to include `web: WebConfig::default()`.
- Add unit tests in `tests/config_tests.rs` verifying:
  - Missing `[web]` section falls back to `127.0.0.1:8080` and `./web/dist`.
  - Explicit `[web]` section parses and trims cleanly.
  - Invalid `port = 0` or empty `host = ""` is rejected by validation.
  - *(Builder call from review)* Update the top-level key allowlist in `tests/config_tests.rs` to include `"web"` so the example-config completeness test passes with `[web]` present.

#### 2. Split `src/web/queries.rs` (1,456 lines) by Domain
Replace `src/web/queries.rs` with a directory module `src/web/queries/` preserving the **exact** public function signatures and re-exports at `broksum_rs::web::queries::*`:
- `src/web/queries/mod.rs`: declares submodules and `pub use` re-exports all public functions (`resolve_effective_mode`, `resolve_target_date`, `query_meta`, `query_dates`, `query_watchlist_anomalies`, `query_stock_overview`, `query_stock_orderbook`, `query_stock_brokers`, `query_stock_history`, `query_market_stocks`, `query_market_brokers`, `read_pipeline_and_quota`, `query_health_warehouse`).
- `src/web/queries/common.rs`: `resolve_effective_mode`, `resolve_target_date`, `compute_change_pct`, `DateSlotPresence`, `inspect_date_slots`, and shared date/slot helper queries.
- `src/web/queries/meta.rs`: `query_meta`, `query_dates`.
- `src/web/queries/watchlist.rs`: `query_watchlist_anomalies`.
- `src/web/queries/stock.rs`: `query_stock_overview`, `query_stock_orderbook`, `query_stock_brokers`, `query_stock_history`.
- `src/web/queries/market.rs`: `query_market_stocks`, `query_market_brokers`.
- `src/web/queries/health.rs`: `read_pipeline_and_quota`, `query_health_warehouse`.

No SQL logic, DTO shapes, or route handlers change — this is a pure structural decomposition verified by `integration_web_api` and `integration_web_e2e`.

---

### 5.4. Frontend Modularization (`web/src/`)

Decompose oversized page components into domain-scoped component folders while keeping every page's rendered DOM, CSS tokens, interactivity, and API calls unchanged:

1. **Stock Dashboard (`web/src/components/stock/`):**
   - `WatchlistSidebar.tsx`: desktop sidebar + mobile horizontal watchlist strip.
   - `StockHeaderPanel.tsx`: stock identity, OHLC/change KPIs, foreign flow, non-regular volume, anomaly badge & plain-language insight banner.
   - `OrderbookRatioChart.tsx`: 3-slot Bid/Offer ratio SVG bar chart with `0.5×`/`2.0×` thresholds & sentinel display.
   - `DepthLadderTable.tsx`: multi-level orderbook depth ladder with slot switcher & Top-10 / full depth toggle.
   - `BrokerAnalysisPanel.tsx`: `DivergingBrokerChart` + `BrokerCompactTable` + Lot/Value toggle.
   - `Pressure3aSection.tsx`: Fallback 3A S3 pressure section.
   - `MultiDayTrendChart.tsx`: interactive multi-day `ClosePrice` + `NetForeignFlow`/`Top3NetDiff` SVG chart with date cross-filtering.
   - `StockDashboardPage.tsx` becomes a concise orchestrator (~180–250 lines) managing route params, parallel API fetches, loading/error/empty states, and assembling the components above.

2. **Radar Anomali (`web/src/components/radar/`):**
   - `RadarCharts.tsx`: `Scatter3bChart`, `WatchlistComparisonBars`, `Scatter3aChart`, and `avgRatio` helper extracted from `RadarAnomaliPage.tsx`.

3. **Market Explorer (`web/src/components/market/`):**
   - `MarketCharts.tsx`: `ForeignTop10Panel` and `TopBrokersBar` extracted from `MarketExplorerPage.tsx`.

4. **Frontend Tests (`web/src/__tests__/`):**
   - Keep all existing tests in `format.test.ts` and `components.test.tsx` passing.
   - Add a focused render smoke test covering at least one extracted stock component (e.g., `OrderbookRatioChart` handling sentinel `∞ (Offer 0)` or `DepthLadderTable` empty/populated state) to confirm the extracted component boundary works cleanly in isolation.

---

### 5.5. Unified Dev, Demo & `up` Alias Scripts (`scripts/dev.sh`, `scripts/up`)

Create an executable bash helper `scripts/dev.sh` plus a short executable alias `scripts/up` (which integrates automatically with `.envrc`'s `PATH_add scripts`, just like `scripts/prototype`, so users can run `up` directly or `./scripts/up`) that bridges backend (`scripts/cargo.sh`) and frontend (`web/`) without touching any external API:

- `./scripts/up [--demo] [--mode auto|3b|3a] [--port 8080]` (thin wrapper forwarding to `./scripts/dev.sh up "$@"`; `up` and `dev` are equivalent subcommands):
  1. Ensures backend binary exists (via `./scripts/cargo.sh build --all-targets`).
  2. Automatically selects data source: if `--demo` is passed **or** `warehouse/idx_dw.duckdb` does not exist yet, ensures `demo_data/` is seeded (via `target/debug/broksum-rs seed-demo --out-dir demo_data`) and passes `--db demo_data/idx_dw.duckdb --warehouse-dir demo_data --staging-dir demo_data/staging`; otherwise uses the configured `warehouse/` directory.
  3. Ensures `web/node_modules` exists (`npm --prefix web install` only if missing).
  4. Starts `broksum-rs serve` in the background (with `--port <port>` and optional `--mode`) and `npm --prefix web run dev` in the foreground (Vite HMR on `http://localhost:5173`, passing `VITE_API_TARGET=http://127.0.0.1:<port>` so custom `--port` values proxy cleanly).
  5. *(Builder call from review)* Update `web/vite.config.ts` so the `/api` proxy target reads `process.env.VITE_API_TARGET ?? 'http://127.0.0.1:8080'`.
  6. Installs a `trap` on `EXIT INT TERM` to terminate the background `broksum-rs serve` process cleanly so no orphan server remains.
- `./scripts/dev.sh demo [--mode auto|3b|3a] [--port 8080] [--host 127.0.0.1] [--reseed] [--rebuild]`
  1. Ensures `target/debug/broksum-rs` exists (builds via `./scripts/cargo.sh build --all-targets` if missing or `--rebuild`).
  2. Ensures `demo_data/idx_dw.duckdb` exists (runs `target/debug/broksum-rs seed-demo --out-dir demo_data` if missing or `--reseed`).
  3. Ensures `web/dist/index.html` exists (runs `npm --prefix web install` if `node_modules` missing + `npm --prefix web run build` if missing or `--rebuild`).
  4. Launches `target/debug/broksum-rs serve --db demo_data/idx_dw.duckdb --warehouse-dir demo_data --staging-dir demo_data/staging --static-dir ./web/dist` with forwarded host/port/mode flags (single-port production-like offline demo).
- `./scripts/dev.sh check`
  1. Runs `./scripts/cargo.sh test` (full Rust offline suite).
  2. Runs `npm --prefix web test -- --run` (Vitest suite).
  3. Runs `npm --prefix web run build` (`tsc -b && vite build`).

---

## 6. Left to the Builder

The builder has freedom to decide:
- Exact internal private helper visibility (`pub(super)` vs `pub(crate)`) inside `src/web/queries/`.
- Exact prop interface names and internal state placement inside the extracted React components under `web/src/components/{stock,radar,market}/`, provided visible behavior and styling stay identical.
- Exact wording, table formatting, and Mermaid diagram styling in `README.md`, `web/README.md`, and `docs/*.md`, provided all technical facts match the code and zero links are broken.
- Exact flag-parsing mechanics inside `scripts/dev.sh` (using portable `bash` with `set -euo pipefail`).

---

## 7. Verification Plan

Before claiming completion:
1. Run `./scripts/dev.sh check` (executes `./scripts/cargo.sh test`, `npm --prefix web test -- --run`, and `npm --prefix web run build`) and confirm 100% pass.
2. Verify `target/debug/broksum-rs --help` and `target/debug/broksum-rs serve --help` reflect all 6 subcommands and `[web]` config fallback behavior.
3. Verify offline demo startup (`target/debug/broksum-rs seed-demo --out-dir /tmp/...` or existing `demo_data` + `serve` smoke check against `/api/v1/meta`) returns HTTP 200.
4. Run a markdown relative-link audit across `README.md`, `web/README.md`, `docs/*.md`, and `AGENTS.md` to confirm zero broken links.
5. Inspect `git status` and `git diff --stat` to confirm:
   - `docs/report/.~lock.Laporan.docx#`, `web/tsconfig.tsbuildinfo`, `21stExample.md`, root `PRD.md`, `STACK.md`, `DESIGN.md`, `catalog.md` are cleaned/moved as designed.
   - All preserved directories (`.agents/`, `.dsh/`, `.archify/`, `skills-lock.json`, `.impeccable.md`, `docs/superpowers/`, `openspec/`, `docs/report/Laporan.docx`, `docs/assets/`, `samples/`, `status/`, `prototype/`) remain intact.
