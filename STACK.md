## Tech Stack & Architecture Specification (`broksum-rs`)

### 1. Core Stack (Locked — Minimal / Zero-Daemon)
- **Ingestor / Data Capture:** Rust (`broksum-rs`)
  - Crates: `tokio` (async runtime), `reqwest` (HTTP client + optional cookie jar), `serde` / `serde_json` (deserialization), `chrono` / `chrono-tz` (timestamp normalization to `Asia/Jakarta` WIB, UTC+7).
  - Compiled as a single lightweight CLI binary with subcommands (e.g., `preflight`, `capture --slot <slot>`, `load`).
- **Staging / Raw Layer (Decoupled):** Local Filesystem (`staging/YYYYMMDD/<source>/<endpoint>_<slot>.json`)
  - Stores raw, unmodified API responses per date/slot.
  - Serves dual purpose: local cache (honoring IDX `cache-control: public, max-age=300`) and offline fixture storage for *Capture Once, Mock Locally* during development.
  - Guarantees modularity: swapping the DW engine later (e.g., to MySQL/PostgreSQL) requires zero changes to the Rust ingestor.
- **Data Warehouse (OLAP DB):** DuckDB (embedded single-file `warehouse/idx_dw.duckdb`)
  - Zero background server/daemon; native JSON/Parquet ingestion (`read_json_auto`).
  - Implements Star Schema (5 Dimensions: `Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`; 4 Facts: `Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`).
- **Transformation / ETL Layer:** Pure SQL (idempotent scripts)
  - Executed via DuckDB CLI or Rust `duckdb` crate immediately after staging write.
  - Uses `INSERT ... ON CONFLICT` / `MERGE` for idempotent upserts and deduplication (`DateKey`, `TimeSlotKey`, `StockKey`, `SourceKey`).
- **Scheduler:** `systemd` user timers (`*.timer` + `*.service`)
  - Runs Mon–Fri in WIB: `08:55` (S1), `12:00` (S1), `15:55` (S1), `16:30` (S2), `21:55` (S3 & S4).
  - No heavy workflow orchestrators (no Airflow/Prefect).

### 2. Runtime & Operational Constraints (For Harness Workers)
- **Environment Separation:** Load `DEV_API_KEY` / `PROD_API_KEY` (`x-api-co-id` header) from environment variables; never hardcode credentials.
- **Preflight Gate:** Worker MUST execute 2-hit preflight on `api.co.id` (`/idx/v2/orderbook/{symbol}` & `/idx/v2/broker-summary/{symbol}`) first. If `401`/`403` (outside Free tier), automatically toggle config to **Fallback Mode (Opsi 3A: Pure IDX S3 + S4)**.
- **HTTP & Resilience Rules:**
  - **IDX (`S3`, `S4`):** Send plain request first without cookies; only fetch `__cf_bm` from homepage and retry once if `HTTP 403`. On `HTTP 200` with `recordsTotal: 0`, treat as non-trading day and exit cleanly (no retry). Never poll faster than 5 minutes.
  - **`api.co.id` (`S1`, `S2`):** Enforce 2–3s delay between requests (stay well under 30 req/min); exponential backoff on `429`/`5xx`; hard-stop on `401`.
- **Dev Workflow:** Capture 1–2 real payloads into `tests/fixtures/` and run all parser, ETL, and DuckDB schema tests strictly against local fixtures.

### 3. Web Presentation Layer (Additive — Approved Option 1)
- **Local OLAP API Server:** Rust `broksum-rs serve` (`axum` + `tower-http` `fs`/`cors`/`trace`, default bind `127.0.0.1:8080`)
  - Opens `warehouse/idx_dw.duckdb` using ephemeral `AccessMode::ReadOnly` connections (`open → query → close` in `spawn_blocking`) with bounded bidirectional lock-retry alongside `warehouse::connect`, ensuring `systemd` scheduled `load` jobs are never blocked.
  - Serves static SPA assets at runtime from `--static-dir` (default `./web/dist`) via `tower-http::services::ServeDir` (no compile-time `rust-embed`, protecting the `./scripts/cargo.sh` DuckDB build cache).
- **Frontend SPA (`web/`):** React + TypeScript + Vite + Tailwind CSS + charting library (Apache ECharts / Recharts). Reads strictly from `/api/v1/*` (zero direct external API calls).
- **Offline Demo Seeder:** `broksum-rs seed-demo --out-dir <dir>` builds an isolated demo bundle strictly from `tests/fixtures/` for zero-quota development, prototyping, and demos.
- **Full Spec & UI Handover:** See `DESIGN.md` and `docs/superpowers/specs/2026-12-01-web-dashboard-prd-design.md`.
