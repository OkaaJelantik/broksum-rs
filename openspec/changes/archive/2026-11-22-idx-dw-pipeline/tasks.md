# Tasks

## 1. Project Scaffolding & Offline Fixtures

- [x] 1.1 Initialize the Rust binary crate (`Cargo.toml` with `tokio`, `reqwest`, `serde`, `serde_json`, `chrono`, `chrono-tz`, `clap`, `duckdb` bundled, `toml`, `anyhow`, `tracing`, plus `wiremock`/`tempfile` dev-dependencies) and `.gitignore` (excluding `staging/`, `warehouse/`, `.env`, `target/`), and verify `cargo check` succeeds once the Rust toolchain is available
- [x] 1.2 Create `config/config.example.toml` (default 15-stock cross-sector watchlist, monthly quota cap 450, mode `unverified`, staging/warehouse paths) and `config/broksum.env.example` (`DEV_API_KEY`, `PROD_API_KEY`), and verify config parsing via a unit test
- [x] 1.3 Seed `tests/fixtures/` with verified IDX payloads copied from `samples/idx-stocksummary-json/response.body`, `samples/idx-broksum-json/response.body`, and `status/2026-11-22/idx-broksum-20261121-sabtu/response.body`, plus provisional `api.co.id` S1/S2 mock fixtures and an `api.co.id` 401 fixture, and verify fixture files are valid JSON via a test helper

## 2. Config, Quota Ledger & Preflight Gate (`preflight-and-config`)

- [x] 2.1 Implement `src/config.rs` to load TOML config, resolve `DEV_API_KEY` or `PROD_API_KEY` strictly from environment variables (with log redaction), validate watchlist size against quota caps, and persist monthly hit counts in `warehouse/quota_state.json`, and verify with unit tests covering missing keys, key redaction, and quota ceiling rejection
- [x] 2.2 Implement `src/preflight.rs` and CLI `preflight` subcommand executing exactly 2 probes (`S1` and `S2`), logging HTTP status + WIB timestamp + observed depth levels, saving fixtures when `--save-fixtures` is passed, and automatically toggling active mode to `hybrid_3b` (HTTP 200 valid JSON) or `fallback_3a` (HTTP 401/403) while failing non-zero on 5xx/timeout without mutating mode, and verify with `wiremock` integration tests for 200/401/403/500 paths

## 3. Multi-Source HTTP Capture & Raw Staging (`data-capture`)

- [x] 3.1 Implement `src/staging.rs` for atomic raw JSON persistence (`staging/YYYYMMDD/<source>/<endpoint>_<slot>.json` and per-symbol S1/S2 paths), `_manifest.jsonl` metadata logging (`captured_at_wib`, `http_status`, `records_total`, `raw_volume_unit`), non-destructive multi-slot coexistence, and 300-second IDX cache freshness detection, and verify with unit tests
- [x] 3.2 Implement `src/http/idx.rs` for `S3` (`GetStockSummary?date=YYYYMMDD`) and `S4` (`GetBrokerSummary?length=9999&start=0&date=YYYYMMDD`) enforcing plain-first cookie-free requests, single `__cf_bm` homepage fetch + single retry on `HTTP 403`, clean zero-retry exit on `HTTP 200` + `recordsTotal: 0`, explicit error on `HTTP 302`, and exclusion of `GetTradingInfoDaily`, and verify all response branches using `wiremock` tests
- [x] 3.3 Implement `src/http/api_co_id.rs` for `S1` (`/idx/v2/orderbook/{symbol}`) and `S2` (`/idx/v2/broker-summary/{symbol}`) enforcing 2–3s inter-request throttling, bounded exponential backoff on `429`/`5xx`, immediate hard-stop + alert log on `401`, and quota ledger accounting, and verify with `wiremock` tests (including fast clock/configurable delay in tests)
- [x] 3.4 Implement `src/capture.rs` and CLI `capture --slot <slot>` subcommand orchestrating `pre-open`, `mid-day`, `pre-close`, `eod-broksum`, and `eod-idx` with `fallback_3a` zero-call skipping for S1/S2 and optional `--and-load` chaining, and verify slot dispatch behavior with offline mock tests

## 4. Embedded DuckDB Star Schema & Idempotent ETL (`warehouse-etl`)

- [x] 4.1 Author `sql/00_schema.sql` creating all 5 Dimensions (`Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`) and 4 Facts (`Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`) with composite unique constraints and idempotent reference seeds, and verify schema creation via an embedded Rust `duckdb` test
- [x] 4.2 Author `sql/10_etl_idx_stock.sql` and `sql/11_etl_idx_broker.sql` transforming verified IDX `S3`/`S4` raw staging JSON into normalized warehouse rows (ticker uppercase/prefix-suffix cleanup, `TradebleShares` → `TradableShares`, shares ÷ 100.0 → Lot with fractional preservation for `NonRegularVolume`, auto-upsert `Dim_Broker` from `S4`, and `IsTradingDay = false` when `recordsTotal: 0`), and verify against real IDX fixtures in `tests/fixtures/`
- [x] 4.3 Author `sql/12_etl_api_orderbook.sql` and `sql/13_etl_api_broksum.sql` transforming `S1`/`S2` staged JSON into `Fact_OrderbookSnapshot` (UTC→WIB timestamp conversion, non-overwriting slots) and `Fact_StockBrokerSummary`, and verify against S1/S2 fixtures with unit/integration tests
- [x] 4.4 Implement `src/warehouse.rs` and CLI `load` subcommand using the embedded Rust `duckdb` crate to run `00_schema.sql` and applicable ETL scripts transactionally, and verify double-execution idempotency (zero duplicate rows, preserved multi-slot snapshots) via `cargo test`

## 5. Anomaly Analytics Views & Query Runner (`anomaly-analytics`)

- [x] 5.1 Author `sql/20_analytics_3b.sql` (`vw_daily_anomaly_3b`) joining `Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, and `Fact_StockDailySummary` via `Dim_Date` and `Dim_Stock` to calculate Top-5 `BidOfferRatio` (zero-offer safe), Top-3 Buyer vs. Seller Net Flow, `NetForeignFlow`, and daily labels (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`), and verify every classification branch with deterministic DuckDB test fixtures
- [x] 5.2 Author `sql/21_analytics_3a.sql` (`vw_daily_market_3a`) joining `Fact_StockDailySummary` and `Fact_MarketBrokerSummary` via `Dim_Date` and `Dim_Stock` for Option 3A fallback analytics, and verify query output with S3+S4-only fixtures
- [x] 5.3 Implement `src/analytics.rs` and CLI `analyze [--mode auto|3b|3a] [--date YYYYMMDD] [--format table|json]` subcommand, and verify both table and JSON output formats via CLI integration tests

## 6. Market Scheduling & Operations (`market-scheduling`)

- [x] 6.1 Create `deploy/systemd/broksum-capture@.service` (oneshot, `EnvironmentFile`, invokes `broksum-rs capture --slot %i --env prod --and-load`) and five weekday `Asia/Jakarta` timers (`08:55`, `12:00`, `15:55`, `16:30`, `21:55` WIB), and verify unit syntax with `systemd-analyze verify` (or parser check if systemd-analyze is unavailable)
- [x] 6.2 Document installation, environment setup, preflight workflow, and `systemd --user` enable/rollback steps in `README.md` (or `docs/operations.md`), and verify every documented CLI flag matches `broksum-rs --help`

## 7. Cross-Cutting Integration & Live Preflight Gate

- [x] 7.1 Implement an end-to-end offline pipeline test (`tests/integration_e2e.rs`) exercising mock HTTP capture across all 5 slots + holiday empty payload → raw staging → double `load` into embedded DuckDB → `analyze` for both Option 3B and Option 3A modes, and verify the entire `cargo test` suite passes cleanly
- [x] 7.2 Execute the live 2-hit preflight gate (`broksum-rs preflight --env dev --save-fixtures`) with a real `DEV_API_KEY`, archive the HTTP status log proving the 3B vs. 3A decision, and if Option 3B returns HTTP 200, reconcile `sql/12_etl_api_orderbook.sql` and `sql/13_etl_api_broksum.sql` field names and volume units against the captured live fixtures and re-run `cargo test`
