# BroksumID (`broksum-rs`)

[![Release](https://img.shields.io/github/v/release/OkaaJelantik/broksum-rs?include_prereleases&label=release)](https://github.com/OkaaJelantik/broksum-rs/releases)
[![Release Workflow](https://img.shields.io/github/actions/workflow/status/OkaaJelantik/broksum-rs/release.yml?label=release%20build)](https://github.com/OkaaJelantik/broksum-rs/actions/workflows/release.yml)
[![Version](https://img.shields.io/badge/version-0.1.0-blue)](Cargo.toml)
[![Rust](https://img.shields.io/badge/Rust-2021%20(stable)-orange?logo=rust)](Cargo.toml)
[![React](https://img.shields.io/badge/React-19%20%2B%20TS%205.9-61DAFB?logo=react)](web/package.json)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](Cargo.toml)

**IDX Market Microstructure Data Warehouse Pipeline & Local OLAP Web Dashboard**

**BroksumID** (CLI binary: `broksum-rs`) combines a **Rust data-capture pipeline + Embedded DuckDB Star Schema** (*zero-daemon*, idempotent Pure-SQL ETL) with a **local read-only REST API server (`axum`) and React/TypeScript SPA** to analyze the contrast between **"Intent (Intraday Orderbook Queue)"** and **"Realization (EOD Broker Summary & Foreign Flow)"** on the Indonesia Stock Exchange (IDX).

---

## Table of Contents

- [Key Features](#key-features)
- [Technology Stack](#technology-stack)
- [Project Architecture](#project-architecture)
- [Getting Started](#getting-started)
- [Project Structure](#project-structure)
- [Development Workflow](#development-workflow)
- [Coding Standards](#coding-standards)
- [Testing](#testing)
- [Contributing](#contributing)
- [Documentation Index](#documentation-index)
- [License](#license)

---

## Key Features

- **Dual Adaptive Modes (`hybrid_3b` / `fallback_3a`):**
  - **`hybrid_3b` (Option 3B):** Combines intraday multi-level orderbook snapshots up to 48 levels (`S1`) + per-stock broker summaries (`S2`) from `api.co.id` with IDX public summaries covering ~945 issuers (`S3`) and ~88 national brokers (`S4`), classifying stocks into 5 anomaly states (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`).
  - **`fallback_3a` (Option 3A — Pure IDX):** Activates automatically if the 2-hit preflight receives `HTTP 401/403` from `api.co.id` (**0 `api.co.id` requests**), analyzing best bid/offer pressure, foreign flow, and market-wide broker concentration purely from `S3 + S4`.
- **Immutable Staging & Lossless Rebuild:** Raw JSON payloads are persisted verbatim in `staging/YYYYMMDD/` alongside `_manifest.jsonl`, allowing `warehouse/idx_dw.duckdb` to be dropped and deterministically rebuilt at any time.
- **DuckDB Star Schema & Idempotent Pure-SQL ETL:** 5 Dimension tables + 4 Fact tables with automatic shares-to-lot conversion (`÷ 100.0`, `DOUBLE` for odd-lot precision), IDX field typo normalization (`TradebleShares` → `TradableShares`), UTC → WIB (`Asia/Jakarta`) timestamp conversion, and exchange holiday tracking (`IsTradingDay = false`).
- **4-Page OLAP Web Dashboard (`broksum-rs serve`):** 10 read-only `GET /api/v1/*` endpoints, **custom SVG charts** (zero external charting libraries), dual themes (*Clean Daylight Light* & *Calm Obsidian Dark*), `⌘K`/`Ctrl+K` quick search, and built-in edge-case resilience (ratio sentinel `999999.0` → `∞ (Offer 0)`, `FirmName = NULL` fallback to `IDFirm`).
- **Zero-Quota Offline Demo:** `seed-demo` and `./scripts/up --demo` spin up a complete local dataset from `tests/fixtures/` with zero API keys and zero network calls.
- **Zero-Daemon Scheduling:** 5 `systemd --user` timers scheduled Monday–Friday in explicit `Asia/Jakarta` (WIB) time.

---

## Technology Stack

### Backend, CLI & Data Warehouse (`Cargo.toml`)
| Layer | Technology & Version | Role |
|---|---|---|
| Language & Runtime | **Rust** (Edition 2021, stable), **Tokio** `1` (`full`) | Async CLI, HTTP ingestion, & web server |
| OLAP Warehouse | **DuckDB** `1` (`bundled` C++17) | Embedded Star Schema & Pure-SQL ETL |
| Web Server & Middleware | **Axum** `0.8`, **tower-http** `0.6` (`fs`, `cors`, `trace`) | Read-only `/api/v1/*` API & runtime `ServeDir` |
| HTTP Client | **reqwest** `0.12` (`json`, `rustls-tls`, `cookies`, `gzip`) | `S1–S4` ingestion (IDX & `api.co.id`) |
| CLI & Configuration | **clap** `4` (`derive`), **toml** `0.8`, **serde** / **serde_json** `1` | 6 CLI subcommands & `config.toml` loader |
| Time & Observability | **chrono** `0.4`, **chrono-tz** `0.10`, **tracing** `0.1`, **anyhow** `1` | WIB (`Asia/Jakarta`) handling & structured logs |
| Dev / Testing | **wiremock** `0.6`, **tempfile** `3`, **tower** `0.5` | Offline HTTP mocking & isolated DuckDB tests |

### Frontend SPA (`web/package.json`)
| Layer | Technology & Version | Role |
|---|---|---|
| UI Framework & Language | **React** `19`, **TypeScript** `5.9` | 4-page OLAP SPA & strict API DTO types |
| Routing & Styling | **React Router** `7.18+`, **Tailwind CSS** `4.3+` (`@tailwindcss/vite`) | Client-side routing & Light/Dark design tokens |
| Build & Charts | **Vite** `8.4+` (Rolldown), **Custom SVG + HTML/CSS** | Fast bundling without third-party chart libraries |
| Testing | **Vitest** `5.1+`, **React Testing Library** `16.2+`, **jsdom** `26` | Frontend unit & component tests |

### Scheduling & CI/CD
| Layer | Technology | Role |
|---|---|---|
| Local Scheduler | **systemd --user** (≥235, `OnCalendar=` `Asia/Jakarta`) | 5 weekday capture slots (`08:55`–`21:55` WIB) |
| Release Pipeline | **GitHub Actions** (`.github/workflows/release.yml`) | `linux-x86_64` release archive & `SHA256SUMS.txt` |

---

## Project Architecture

```mermaid
flowchart LR
    subgraph Sources["External Sources"]
        S1["S1: api.co.id Orderbook (3x Intraday)"]
        S2["S2: api.co.id Broksum/Stock (EOD)"]
        S3["S3: IDX GetStockSummary (945 Stocks)"]
        S4["S4: IDX GetBrokerSummary (88 Brokers)"]
    end

    subgraph Pipeline["Backend Pipeline (Rust CLI)"]
        CAP["preflight / capture"]
        STG["staging/YYYYMMDD/*.json\n+ _manifest.jsonl"]
        ETL["load (Pure-SQL ETL)"]
        DW[("warehouse/idx_dw.duckdb\nStar Schema: 5 Dim + 4 Fact")]
        ANA["analyze (CLI Table / JSON)"]
    end

    subgraph Web["Web Presentation Layer"]
        SRV["broksum-rs serve\n(Axum /api/v1/* + ServeDir)"]
        SPA["web/ (React 19 + TS 5.9 + Vite 8\nTailwind CSS 4 + Custom SVG)"]
    end

    S1 & S2 & S3 & S4 --> CAP --> STG --> ETL --> DW
    DW --> ANA
    DW -->|"Ephemeral RO + Lock Retry"| SRV
    SRV -->|"GET /api/v1/* + Static SPA"| SPA
```

- **Star Schema (`sql/00_schema.sql`):** 5 Dimension tables (`Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`), 4 Fact tables (`Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`), and 3 analytical views (`vw_orderbook_ratio_3b`, `vw_daily_anomaly_3b`, `vw_daily_market_3a`).
- **DuckDB Concurrency (Bidirectional Lock-Retry):** Writers (`src/warehouse.rs::connect`) retry up to 9 attempts (~4.05s with jittered backoff) and materialize views during `load`, while web readers (`src/web/db.rs::query_readonly`) open **ephemeral `AccessMode::ReadOnly`** connections (*open → query → drop*) inside `spawn_blocking` with up to 8 retries (~3s), returning `HTTP 503` + `Retry-After: 1` if still locked.
- **No `rust-embed`:** `broksum-rs serve` serves `./web/dist` at runtime via `tower-http::services::ServeDir` so frontend iterations never trigger a DuckDB C++ rebuild.

See [`docs/architecture.md`](docs/architecture.md) for full architectural details and module mappings.

---

## Getting Started

### Prerequisites

- **OS:** Linux (`systemd` ≥235 if enabling automated `Asia/Jakarta` timers).
- **Rust:** `stable` toolchain (Edition 2021) + C++17 compiler (for bundled `duckdb`).
- **Node.js:** `20.19+` or `22.12+` (required by Vite 8 / Vitest 5).
- **`api.co.id` API Key:** *Optional* — not required for the offline demo or `fallback_3a` mode.

### 2-Minute Offline Demo Quickstart (No API Key)

```bash
# Start backend API + Vite HMR (http://localhost:5173)
# Automatically uses demo_data/ if warehouse/idx_dw.duckdb does not exist
./scripts/up --demo
# (or simply `up --demo` if direnv/.envrc is active)
```

Or run the **single-port** production build (Rust serves `web/dist` directly at `http://127.0.0.1:8080`):

```bash
./scripts/dev.sh demo
```

<details>
<summary>Equivalent manual steps (without helper scripts)</summary>

```bash
./scripts/cargo.sh build --all-targets
target/debug/broksum-rs seed-demo --out-dir demo_data
npm --prefix web install && npm --prefix web run build
target/debug/broksum-rs serve \
  --db demo_data/idx_dw.duckdb \
  --warehouse-dir demo_data \
  --staging-dir demo_data/staging
```

</details>

### Configuration & Production Setup

1. **Create config & secret env files** (never commit API keys):
   ```bash
   cp config/config.example.toml config/config.toml
   cp config/broksum.env.example config/broksum.env && chmod 600 config/broksum.env
   set -a && source config/broksum.env && set +a
   ```
2. **Run Preflight (max 2 `api.co.id` hits)** to persist the active mode in `warehouse/pipeline_state.json`:
   ```bash
   target/debug/broksum-rs preflight --env dev --save-fixtures
   ```
3. **CLI Subcommands:**

   | Subcommand | Purpose | Example |
   |---|---|---|
   | `preflight` | Run 2-hit `api.co.id` probe (`S1`+`S2`) & lock `hybrid_3b` / `fallback_3a` | `broksum-rs preflight --env dev --save-fixtures` |
   | `capture` | Fetch raw JSON for 1 slot (`pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx`) | `broksum-rs capture --slot eod-idx --and-load` |
   | `load` | Run idempotent Pure-SQL ETL from `staging/` into DuckDB | `broksum-rs load --date 20261201` |
   | `analyze` | Query analytical views (`vw_daily_anomaly_3b` / `vw_daily_market_3a`) | `broksum-rs analyze --format json` |
   | `serve` | Start local Web API (`/api/v1/*`) + static SPA server | `broksum-rs serve --port 8080` |
   | `seed-demo` | Build an isolated offline demo bundle from `tests/fixtures/` (0 quota) | `broksum-rs seed-demo --out-dir demo_data` |

4. **Read-Only REST API (`/api/v1/*`):**
   - `GET /api/v1/meta` · `GET /api/v1/dates` · `GET /api/v1/watchlist/anomalies`
   - `GET /api/v1/stocks/{code}/{overview,orderbook,brokers,history}`
   - `GET /api/v1/market/{stocks,brokers}` · `GET /api/v1/health/warehouse`

For full CLI flags, `systemd --user` timer setup, and troubleshooting, see [`docs/operations.md`](docs/operations.md). For full JSON contracts, see [`docs/api.md`](docs/api.md).

---

## Project Structure

```text
broksum-rs/
├── src/
│   ├── main.rs            # CLI entrypoint (6 subcommands)
│   ├── lib.rs             # Public library surface
│   ├── config.rs          # config.toml loader ([web], watchlist, quota, env)
│   ├── preflight.rs       # 2-hit api.co.id probe & pipeline mode state
│   ├── http/              # IDX (S3/S4) & api.co.id (S1/S2) HTTP clients
│   ├── staging.rs         # Atomic JSON staging + _manifest.jsonl
│   ├── capture.rs         # 5-slot WIB market capture orchestrator
│   ├── warehouse.rs       # Embedded DuckDB ETL runner (sql/00..13) + lock-retry
│   ├── analytics.rs       # Analytical view runner (sql/20..21)
│   ├── demo_seed.rs       # Isolated offline demo bundle generator
│   └── web/               # Axum API (routes, db, dto, queries/{meta,watchlist,stock,market,health})
├── sql/                   # Star Schema DDL (00), Pure-SQL ETL (10..13), & views (20..21)
├── web/                   # Frontend SPA (React 19 + TS 5.9 + Vite 8 + Tailwind CSS 4 + custom SVG)
│   └── src/               # api/, context/, components/, pages/, styles/, utils/, __tests__/
├── config/                # config.example.toml & broksum.env.example templates
├── deploy/systemd/        # Oneshot service template & 5 weekday WIB timers
├── scripts/               # cargo.sh (cache-safe), dev.sh, up, & prototype helpers
├── tests/                 # Local fixtures & 9 offline integration test suites
├── docs/                  # Architecture, API contract, operations, UI design, & data catalog
├── openspec/              # Capability specifications & archived DW pipeline change
├── prototype/             # Visual UI prototypes (5 desktop frames, 1440×900)
├── samples/ & status/     # Raw source-probing evidence & holiday verification logs
└── .github/workflows/     # GitHub Actions release pipeline (release.yml)
```

---

## Development Workflow

### Daily Development
```bash
# Run backend API + Vite HMR together (Ctrl+C cleanly stops both)
./scripts/up

# Run full offline verification gate (Rust tests + Vitest + TypeScript/Vite build)
./scripts/dev.sh check
```

### Rust Build Cache Discipline (`scripts/cargo.sh`)
> **Important:** Because `duckdb` uses the `bundled` feature (compiled from C++ source), running `cargo check`, `cargo run`, or `cargo build --bin` directly produces a different *unit hash* than `cargo test` and triggers a ~20-minute C++ rebuild. Always use:
> - `./scripts/cargo.sh build --all-targets`
> - `./scripts/cargo.sh test`
> - Dev/test profiles disable `debuginfo` (`debug = 0` in `Cargo.toml`) to keep `target/` compact. Re-enable temporarily with `CARGO_PROFILE_DEV_DEBUG=2 ./scripts/cargo.sh test`.

### Collaboration & Release Flow
- **Orchestrator–Worker Boundaries:** Cross-cutting backend, SQL, and frontend work follows the module ownership and verification gates documented in [`AGENTS.md`](AGENTS.md).
- **Automated Releases (`.github/workflows/release.yml`):** Pushing a `v*` tag (or running `workflow_dispatch` for a dry run) runs `npm test` + `npm run build` in `web/`, builds `cargo build --release --locked`, and publishes `BroksumID-<tag>-linux-x86_64.tar.gz` with `SHA256SUMS.txt` to GitHub Releases.

---

## Coding Standards

- **Zero Hardcoded Secrets:** API keys (`DEV_API_KEY` / `PROD_API_KEY`) are read strictly from process environment variables and must never be logged or committed.
- **100% Offline Tests:** All unit and integration tests must run without live internet calls, using `wiremock` and `tests/fixtures/`.
- **Ethical Rate-Limiting & No Bypass:** No Cloudflare/CAPTCHA solvers or login scrapers. IDX clients use plain-first requests (max 1× `__cf_bm` retry on `403`, respecting the 300s cache); `api.co.id` clients enforce 2–3s delays, `429/5xx` backoff, hard-stop on `401`, and quota ledger tracking.
- **Idempotent Pure-SQL & Unit Precision:** ETL scripts (`sql/10..13`) must be safe to re-run (`ON CONFLICT`/`MERGE`), store volumes in Lots (`DOUBLE`), and handle source anomalies (`TradebleShares`, `Offer = 0`, `FirmName = NULL`).
- **Demo Bundle Isolation:** `seed-demo --out-dir` must refuse to overwrite production `warehouse/` or `staging/` paths.
- **UI Design System (`docs/design.md`):** `Schibsted Grotesk` (`tabular-nums`) + `JetBrains Mono` typography, semantic Light/Dark CSS custom properties (`web/src/styles/tokens.css`), and zero external API calls from the browser.

---

## Testing

All test suites run **100% offline** with no API key required:

```bash
# Full verification gate (Rust tests + Vitest + TypeScript/Vite build)
./scripts/dev.sh check

# Rust backend only
./scripts/cargo.sh test

# Frontend SPA only (Vitest 5 + React Testing Library)
npm --prefix web test -- --run

# Rust lint & systemd unit verification
./scripts/cargo.sh clippy --all-targets
systemd-analyze verify deploy/systemd/broksum-capture@.service
```

### Test Suite Coverage
- **Rust Backend (`tests/`):**
  - `config_tests.rs`, `preflight_tests.rs`, `fixture_tests.rs` — `config.toml` validation, quota ledger, 2-hit preflight transitions (`200`→`hybrid_3b`, `401/403`→`fallback_3a`, `500`→error), and fixture integrity.
  - `integration_http.rs` — `wiremock`-backed IDX & `api.co.id` HTTP client tests (`403` retry, `302`, `recordsTotal: 0`, `429/5xx` backoff, atomic staging).
  - `integration_dw.rs` & `integration_analytics.rs` — Isolated `tempfile` DuckDB Star Schema initialization, double-run `load` idempotency, holiday handling, all 5 `3B` anomaly labels, `999999.0` sentinel, and `3A` views.
  - `integration_web_api.rs`, `integration_web_e2e.rs`, `integration_e2e.rs` — All 10 `/api/v1/*` contracts, SPA fallback, `load` vs `serve` concurrency, and cross-module E2E flows.
- **Frontend SPA (`web/src/__tests__/`):**
  - `format.test.ts`, `components.test.tsx`, `stock_components.test.tsx` — Rupiah/Lot/sentinel formatting, `FirmName` fallback, `3B`/`3A` rendering, and empty/holiday states.

---

## Contributing

Contributions are welcome! Before opening a Pull Request:

1. **Review project docs & guardrails:** Read [`AGENTS.md`](AGENTS.md), [`docs/architecture.md`](docs/architecture.md), [`docs/api.md`](docs/api.md), and [`docs/design.md`](docs/design.md).
2. **Follow existing code exemplars:**
   - Parameterized DuckDB queries & Axum handlers: `src/web/routes.rs`, `src/web/db.rs`, and `src/web/queries/`
   - Offline mock-driven HTTP tests: `tests/integration_http.rs`
   - Frontend API client & domain components: `web/src/api/client.ts` and `web/src/components/stock/`
3. **Ensure all quality checks pass:**
   ```bash
   ./scripts/dev.sh check
   ./scripts/cargo.sh clippy --all-targets
   ```
4. **Keep commits clean:** Never commit runtime state (`warehouse/`, `staging/`, `config/broksum.env`) or secrets.

---

## Documentation Index

- [**`docs/README.md`**](docs/README.md) — Complete documentation index.
- [**`docs/architecture.md`**](docs/architecture.md) — Fullstack architecture, DuckDB Star Schema, & module map.
- [**`docs/api.md`**](docs/api.md) — `/api/v1/*` REST API contract & JSON schemas.
- [**`docs/operations.md`**](docs/operations.md) — CLI reference, `config.toml`, & `systemd --user` operations guide.
- [**`docs/design.md`**](docs/design.md) — 4-page product design, Light/Dark visual tokens, & UI edge-case rules.
- [**`docs/prd-pipeline.md`**](docs/prd-pipeline.md) — Original Data Warehouse pipeline PRD.
- [**`docs/data-catalog.md`**](docs/data-catalog.md) — IDX data source probing catalog & scoring.
- [**`web/README.md`**](web/README.md) — Frontend SPA development guide.
- [**`AGENTS.md`**](AGENTS.md) — Agentic workflow, module ownership boundaries, & guardrails.

---

## License

This project is licensed under the **MIT License** (see `license = "MIT"` in [`Cargo.toml`](Cargo.toml)).
