# Design

## Context

See [proposal.md](proposal.md) for motivation and capability boundaries.

`broksum-rs` is a greenfield Rust CLI + embedded DuckDB Data Warehouse pipeline designed around empirical findings in `catalog.md`, `samples/`, and `status/2026-11-22/REPORT.md`:
- **Verified IDX payloads (`samples/idx-broksum-json/`, `samples/idx-stocksummary-json/`)**:
  - `GetBrokerSummary` (`S4`) returns `{"draw", "recordsTotal", "recordsFiltered", "data": [...]}` with 88 rows per trading day (`No`, `IDBrokerSummary`, `Date`, `IDFirm`, `FirmName`, `Volume`, `Value`, `Frequency`). Parameter `code=` is ignored server-side.
  - `GetStockSummary` (`S3`) returns 945 rows per trading day (~628 KB) including `StockCode`, `StockName`, `Close`, `Previous`, `Bid`, `BidVolume`, `Offer`, `OfferVolume`, `ForeignBuy`, `ForeignSell`, `ListedShares`, **`TradebleShares`** (note upstream typo missing `a`), `NonRegularVolume`, `NonRegularValue`, `NonRegularFrequency`.
  - All IDX volume/value fields are JSON floats (`f64`) denominated in **shares (lembar)**, and `NonRegularVolume` can contain odd lots (e.g., `828767.0`).
  - Non-trading dates and future dates return `HTTP 200` with `{"draw":0,"recordsTotal":0,"recordsFiltered":0,"data":[]}`.
  - Cloudflare protection is intermittent (2026-11-18 saw `403` without cookie; 2026-11-22 succeeded `200` without cookie). `cache-control: public, max-age=300` is returned on IDX JSON endpoints.
- **Unverified `api.co.id` success schema (`samples/api-co-id-orderbook/`)**:
  - Confirmed `401` envelope without key: `{"is_success":false,"message":"API key required in x-api-co-id header or 'Authorization: Bearer' header"}`.
  - Exact JSON paths for `S1` (`/idx/v2/orderbook/{symbol}`) and `S2` (`/idx/v2/broker-summary/{symbol}`) success payloads, depth level count, and whether volumes are shares or lots MUST be verified during the 2-hit preflight step before locking the S1/S2 SQL/JSON field mappings.
- **Toolchain note**: The current workspace environment does not have `cargo`/`rustc` on default `PATH` (Nix profile is present at `~/.nix-profile/bin`); implementation should include a reproducible Rust toolchain setup note/check (`rustup` or Nix `devShell`) and verify C/C++ toolchain availability for building `duckdb` bundled.

## Goals / Non-Goals

**Goals:**
- Single lightweight Rust CLI binary (`broksum-rs`) executing preflight, capture, embedded DuckDB ETL, and analytical queries with zero resident daemons.
- Strict separation between **Ingestor** (Rust HTTP → raw JSON staging) and **Warehouse/ETL** (Pure SQL executed via Rust `duckdb` crate → `warehouse/idx_dw.duckdb`), allowing future DW swaps without touching capture code.
- Deterministic offline testing using local fixtures (`tests/fixtures/` seeded from `samples/` for S3/S4 and 2-hit preflight captures for S1/S2).
- Safe quota, rate-limit, Cloudflare, and holiday behavior by construction.

**Non-Goals:**
- Real-time streaming/WebSocket ingestion or sub-5-minute polling.
- Distributed orchestrators (Airflow/Prefect) or database server daemons (PostgreSQL/MySQL).
- Automated bypass of authentication walls, Cloudflare JS challenges, or CAPTCHAs.

## Architecture & Module Layout

```
broksum-rs/
├── Cargo.toml
├── config/
│   ├── config.example.toml          # Watchlist, quota cap, mode, paths
│   └── broksum.env.example          # DEV_API_KEY / PROD_API_KEY template (untracked .env in runtime)
├── sql/
│   ├── 00_schema.sql                # 5 Dimensions + 4 Facts + indexes/unique constraints + seeds
│   ├── 10_etl_idx_stock.sql         # S3 -> Dim_Date, Dim_Stock, Fact_StockDailySummary
│   ├── 11_etl_idx_broker.sql        # S4 -> Dim_Date, Dim_Broker, Fact_MarketBrokerSummary
│   ├── 12_etl_api_orderbook.sql     # S1 -> Dim_Date, Dim_Stock, Fact_OrderbookSnapshot
│   ├── 13_etl_api_broksum.sql       # S2 -> Dim_Date, Dim_Stock, Dim_Broker, Fact_StockBrokerSummary
│   ├── 20_analytics_3b.sql          # Hybrid anomaly classification view (vw_daily_anomaly_3b)
│   └── 21_analytics_3a.sql          # Fallback Pure IDX correlation view (vw_daily_market_3a)
├── src/
│   ├── main.rs                      # CLI entrypoint (clap subcommands)
│   ├── config.rs                    # TOML + env loader, state/mode persistence, quota ledger
│   ├── http/
│   │   ├── idx.rs                   # Plain-first IDX client, 403 -> __cf_bm single retry, 302/empty handling
│   │   └── api_co_id.rs             # Header auth, 2-3s throttling, 429/5xx exp backoff, 401 hard-stop
│   ├── staging.rs                   # Staging path layout, 300s cache check, atomic write + metadata manifest
│   ├── preflight.rs                 # 2-hit S1/S2 probe, fixture capture, auto 3B/3A mode toggle
│   ├── capture.rs                   # Slot orchestration (pre-open, mid-day, pre-close, eod-broksum, eod-idx)
│   ├── warehouse.rs                 # Embedded Rust `duckdb` connection, schema init, Pure SQL ETL runner
│   └── analytics.rs                 # Query runner outputting classification tables (JSON/table)
├── deploy/systemd/
│   ├── broksum-capture@.service     # Template oneshot service for slot %i
│   ├── broksum-pre-open.timer       # Mon-Fri 08:55 Asia/Jakarta
│   ├── broksum-mid-day.timer        # Mon-Fri 12:00 Asia/Jakarta
│   ├── broksum-pre-close.timer      # Mon-Fri 15:55 Asia/Jakarta
│   ├── broksum-eod-broksum.timer    # Mon-Fri 16:30 Asia/Jakarta
│   └── broksum-eod-idx.timer        # Mon-Fri 21:55 Asia/Jakarta
├── tests/
│   ├── fixtures/                    # S3/S4 copied from samples/ + S1/S2 synthetic & preflight fixtures
│   └── integration_*.rs             # Offline tests: HTTP resilience (wiremock), ETL idempotency, analytics
├── staging/                         # Runtime raw payloads (gitignored)
└── warehouse/                       # Runtime idx_dw.duckdb (gitignored)
```

### CLI Surface (`broksum-rs`)

- `broksum-rs preflight [--env dev|prod] [--symbol BBCA] [--save-fixtures]`
  - Executes 2 hits (`S1`, `S2`), logs HTTP statuses + observed depth level count, updates active mode (`hybrid_3b` or `fallback_3a`) in runtime state/config, optionally writes fixtures to `tests/fixtures/`.
- `broksum-rs capture --slot <pre-open|mid-day|pre-close|eod-broksum|eod-idx> [--date YYYYMMDD] [--env dev|prod] [--and-load]`
  - Executes the slot capture with mode awareness, writes raw JSON to staging, and when `--and-load` is passed immediately executes embedded DuckDB ETL for that date/slot.
- `broksum-rs load [--date YYYYMMDD] [--staging-dir <path>] [--db <path>]`
  - Runs idempotent Pure SQL DDL + ETL from staged JSON files into `warehouse/idx_dw.duckdb`.
- `broksum-rs analyze [--mode auto|3b|3a] [--date YYYYMMDD] [--format table|json]`
  - Executes the analytical classification view (`vw_daily_anomaly_3b` or `vw_daily_market_3a`) and prints results.

## Decisions

### Decision 1: Embedded DuckDB via Rust `duckdb` Crate (`bundled` feature)
- **Choice**: Embed DuckDB directly inside the `broksum-rs` binary using the Rust `duckdb` crate (with `bundled` feature) to execute Pure SQL scripts stored in `sql/` (embedded via `include_str!` or loaded from path).
- **Rationale**: User explicitly chose Rust-based execution ("pake rust"). Eliminates external `duckdb` CLI runtime dependency under `systemd --user`, ensures atomic single-binary deployment, and allows Rust integration tests to spin up in-memory or temporary DuckDB instances directly in `cargo test`.
- **Alternatives considered**:
  - *External `duckdb` CLI via `std::process::Command`*: Faster Rust compilation, but introduces runtime PATH/version coupling and harder error propagation. Rejected per user preference.
  - *SQLite*: Lighter compile, but lacks native `read_json_auto` and columnar OLAP window/aggregation ergonomics specified in `STACK.md`.

### Decision 2: Decoupled Raw Staging Layout with Manifest Metadata
- **Choice**: Persist exact unmodified response bytes at:
  - IDX S3: `staging/YYYYMMDD/idx_public/stock_summary_eod.json`
  - IDX S4: `staging/YYYYMMDD/idx_public/broker_summary_eod.json`
  - `api.co.id` S1: `staging/YYYYMMDD/api_co_id/orderbook_<slot>_<SYMBOL>.json` (slots: `pre_open`, `mid_day`, `pre_close`)
  - `api.co.id` S2: `staging/YYYYMMDD/api_co_id/broker_summary_eod_<SYMBOL>.json`
  - Plus sidecar/directory manifest `staging/YYYYMMDD/_manifest.jsonl` recording `{captured_at_wib, source, endpoint, slot, symbol, http_status, records_total, raw_file, raw_volume_unit}`.
- **Rationale**: Matches `STACK.md` (`staging/YYYYMMDD/<source>/<endpoint>_<slot>.json`) while preventing per-symbol overwrites for S1/S2. The manifest cleanly supplies `CapturedAtWIB`, non-trading-day status (`records_total == 0`), and volume-unit audit metadata without mutating raw payloads.
- **Alternatives considered**:
  - *Wrapping raw JSON inside a custom envelope*: Violates `STACK.md`'s requirement that staging stores "raw, unmodified API responses".

### Decision 3: Star Schema Grain & Natural-Key Idempotency in DuckDB
- **Choice**: Use surrogate integer keys (`BIGINT` sequences/hashes) OR deterministic natural-key `UNIQUE` constraints + `INSERT ... ON CONFLICT (...) DO UPDATE` / `MERGE` across all 5 dimensions and 4 facts:
  - `Dim_Date(DateKey INTEGER PRIMARY KEY, FullDate DATE, DayOfWeek VARCHAR, IsTradingDay BOOLEAN, Month INTEGER, Quarter INTEGER, Year INTEGER)`
  - `Dim_TimeSlot(TimeSlotKey INTEGER PRIMARY KEY, SlotName VARCHAR UNIQUE, ScheduledTimeWIB VARCHAR)` — seeded with `1=PRE_OPEN (08:55)`, `2=MID_DAY (12:00)`, `3=PRE_CLOSE (15:55)`, `4=EOD (16:30/21:55)`.
  - `Dim_Stock(StockKey BIGINT PRIMARY KEY, StockCode VARCHAR UNIQUE, StockName VARCHAR, ListedShares DOUBLE, TradableShares DOUBLE, IsWatchlist BOOLEAN)`
  - `Dim_Broker(BrokerKey BIGINT PRIMARY KEY, IDFirm VARCHAR UNIQUE, FirmName VARCHAR)`
  - `Dim_Source(SourceKey INTEGER PRIMARY KEY, SourceName VARCHAR, EndpointName VARCHAR, UNIQUE(SourceName, EndpointName))`
  - `Fact_OrderbookSnapshot`: unique grain `(DateKey, TimeSlotKey, StockKey, SourceKey, PriceLevel)`; measures `BidPrice DOUBLE, BidVolumeLot DOUBLE, OfferPrice DOUBLE, OfferVolumeLot DOUBLE, CapturedAtWIB TIMESTAMP, RawVolumeUnit VARCHAR`.
  - `Fact_StockBrokerSummary`: unique grain `(DateKey, StockKey, BrokerKey, SourceKey)`; measures `BuyVolumeLot DOUBLE, BuyValue DOUBLE, BuyAvgPrice DOUBLE, SellVolumeLot DOUBLE, SellValue DOUBLE, SellAvgPrice DOUBLE, NetVolumeLot DOUBLE`.
  - `Fact_StockDailySummary`: unique grain `(DateKey, StockKey, SourceKey)`; measures `PreviousPrice DOUBLE, OpenPrice DOUBLE, HighPrice DOUBLE, LowPrice DOUBLE, ClosePrice DOUBLE, BestBid DOUBLE, BestBidVolumeLot DOUBLE, BestOffer DOUBLE, BestOfferVolumeLot DOUBLE, ForeignBuyLot DOUBLE, ForeignSellLot DOUBLE, NonRegularVolumeLot DOUBLE, RawVolumeUnit VARCHAR`.
  - `Fact_MarketBrokerSummary`: unique grain `(DateKey, BrokerKey, SourceKey)`; measures `TotalVolumeLot DOUBLE, TotalValue DOUBLE, TotalFrequency BIGINT, RawVolumeUnit VARCHAR`.
- **Rationale**: Using `DOUBLE` for lot measures preserves exact values for IDX odd-lot non-regular trades (`828767 / 100.0 = 8287.67`) while maintaining precision for standard 100-share lots. Including `PreviousPrice` on `Fact_StockDailySummary` (already present in verified IDX `S3` JSON) enables `POTENTIAL_FAKE_BID`'s "closing price weakens" check (`ClosePrice < PreviousPrice`) without requiring a lag over missing holiday dates.
- **Alternatives considered**:
  - *Integer-only lot columns*: Would truncate odd-lot `NonRegularVolume` values observed in `samples/idx-stocksummary-json/response.body`.

### Decision 4: Two-Stage S1/S2 Schema Binding (Preflight-First Contract)
- **Choice**: Implement S3/S4 ETL SQL immediately against the verified `samples/` schemas, and structure S1/S2 parsers/SQL with a dedicated adapter contract (`sql/12_etl_api_orderbook.sql`, `sql/13_etl_api_broksum.sql`) validated against `tests/fixtures/api_co_id_*.json`. During implementation, Task 1 runs the 2-hit preflight (or verifies against user-supplied preflight fixture) to lock exact field names and volume units (`shares` vs `lots`) for S1/S2.
- **Rationale**: `catalog.md` explicitly marks `api.co.id` success payload structure and depth count as **unverified**. Isolating S1/S2 field extraction ensures S3/S4 and core architecture never block on `api.co.id`, and prevents guessing unverified JSON keys.

**Verified 2026-11-22 (live 2-hit preflight, `--env dev`, symbol `BBCA`).** Both probes returned `HTTP 200` with real microstructure (evidence: `status/2026-11-22/preflight-live-real/NOTES.md`; an earlier key only returned a generic demo stub, recorded in `status/2026-11-22/preflight-live/`):
- `S1` `GET /idx/v2/orderbook/{symbol}` → `data.data.bids[]` / `data.data.asks[]`, periods of `{price, lot, frequency, change_pct}`; level counts are asymmetric (17 bids vs 48 asks in the capture, so rows are padded); volumes are reported in **lot** (`lot` field), not shares; `data.meta.as_of` is ISO-8601 with a `+07:00` (WIB) offset.
- `S2` `GET /idx/v2/broker-summary/{symbol}` → `data.data[]`, one long-form row per `(broker_code, side ∈ {BUY, SELL})` with signed `net_lot`/`net_volume`/`net_value`, `avg_price`, `frequency`; 68 broker rows in the capture; `data.symbol` / `data.date` (session date) and `data.meta.as_of` at the `data` level. There is **no firm name** in `S2` — `Dim_Broker.FirmName` is supplied by `S4`.
`sql/12_etl_api_orderbook.sql` and `sql/13_etl_api_broksum.sql` were reconciled to this schema (real-path-first, with a documented fallback for the earlier provisional mocks so offline tests remain valid).

### Decision 5: Quota Ledger & Throttling Enforcement
- **Choice**: Track monthly `api.co.id` request counts in a small local JSON state file (`warehouse/quota_state.json`, keyed by `YYYY-MM` in WIB), incremented on every outbound `api.co.id` HTTP attempt (including preflight and retries), checked prior to dispatching requests against `monthly_quota_limit` (default `450` out of `500` Free-tier cap, reserving 50 hits for manual verification). Enforce `tokio::time::sleep(Duration::from_millis(2500))` between `api.co.id` requests.
- **Rationale**: Keeps throughput at ~24 req/min max (safely under 30 req/min) and prevents accidental runaway loops from burning the monthly Free quota.

### Decision 6: Analytics Classification Thresholds & Edge Cases
- **Choice**:
  - `BidOfferRatio` per `(DateKey, TimeSlotKey, StockKey)` = `CASE WHEN SUM(OfferVolumeLot) = 0 AND SUM(BidVolumeLot) > 0 THEN 999999.0 WHEN SUM(OfferVolumeLot) = 0 THEN NULL ELSE SUM(BidVolumeLot) / SUM(OfferVolumeLot) END` over `PriceLevel <= 5`.
  - Top-3 Broker Concentration (S2):
    - `Top3NetBuy = SUM(NetVolumeLot)` of top 3 brokers where `NetVolumeLot > 0`.
    - `Top3NetSell = SUM(ABS(NetVolumeLot))` of top 3 brokers where `NetVolumeLot < 0`.
    - Concentrated accumulation: `Top3NetBuy > Top3NetSell` (and positive net top-3 flow); concentrated distribution: `Top3NetSell > Top3NetBuy`.
  - Classification precedence:
    1. `INCOMPLETE_DATA`: fewer than 3 intraday snapshots (`PRE_OPEN`, `MID_DAY`, `PRE_CLOSE`) OR missing S2 rows for that stock-date.
    2. `POTENTIAL_FAKE_BID`: `BidDominantSlots >= 1` (or `>= 2` when conflicting with valid accumulation) AND (`Top3NetSell > Top3NetBuy` OR `ClosePrice < PreviousPrice`). Specifically, evaluate `VALID_ACCUMULATION` when `BidDominantSlots >= 2 AND Top3NetBuy > Top3NetSell AND ClosePrice >= PreviousPrice`, and `POTENTIAL_FAKE_BID` when `BidDominantSlots >= 1 AND (Top3NetSell > Top3NetBuy OR ClosePrice < PreviousPrice)`.
    3. `POTENTIAL_FAKE_OFFER`: `OfferDominantSlots >= 1` AND `Top3NetBuy > Top3NetSell`.
    4. `NEUTRAL`: complete data meeting none of the above.
- **Rationale**: Deterministic precedence prevents overlapping rules when a stock has bid dominance with weakening close price.

## Risks / Trade-offs

- **[Risk] `duckdb` Rust crate (`bundled`) has long initial C++ compilation time (~2–5 min) and requires C++17 compiler (`g++`/`clang++`)** → Mitigation: Enable Cargo incremental caching and workspace/dev-shell tooling; keep SQL in external/included `.sql` files so SQL iteration needs minimal recompilation; verify toolchain early in Task 1.
- **[Risk] `api.co.id` Free tier may gate `/idx/v2/orderbook` or `/idx/v2/broker-summary` outside its 12 reference endpoints** → Mitigation: Preflight gate runs first (2 hits) and automatically flips config to Option 3A (`fallback_3a`), where S3 + S4 + `vw_daily_market_3a` remain 100% functional.
- **[Risk] `api.co.id` live JSON schema differs from documentation assumptions (field names or volume units)** → Mitigation: Raw response is staged unmodified first; preflight saves raw JSON fixtures so `12_etl_api_orderbook.sql` / `13_etl_api_broksum.sql` are verified against real fixtures before production scheduling.
- **[Risk] IDX Cloudflare intermittently enforces challenge even after homepage `__cf_bm` cookie fetch** → Mitigation: Plain-first + single `__cf_bm` retry only; fail loudly with non-zero exit and journal alert rather than infinite retries or forbidden challenge bypassing.
- **[Risk] System clock timezone mismatch on Linux host when running `systemd` timers** → Mitigation: Explicitly specify `Asia/Jakarta` timezone in `OnCalendar=` directives (supported in systemd ≥ 235) and compute all internal trading dates/timestamps via `chrono-tz::Asia::Jakarta`.

## Migration / Deployment Plan

1. **Bootstrap & Preflight**: Initialize Rust crate, populate `.env` with `DEV_API_KEY`, run `broksum-rs preflight --env dev --save-fixtures` (2 hits max). Confirm `hybrid_3b` vs `fallback_3a`.
2. **Offline Verification**: Seed `tests/fixtures/` from `samples/` (IDX S3/S4 + non-trading day empty payload) and preflight captures (or mock fixtures if 3A). Run full `cargo test` suite (HTTP mock tests, ETL idempotency tests, analytics classification tests).
3. **Production Install**: Build `--release` binary, install `~/.config/broksum-rs/config.toml` and chmod-600 `~/.config/broksum-rs/prod.env` (`PROD_API_KEY`), install `deploy/systemd/*.{service,timer}` into `~/.config/systemd/user/`, run `systemctl --user daemon-reload && systemctl --user enable --now broksum-*.timer`.
4. **Rollback**: Disable timers (`systemctl --user disable --now broksum-*.timer`). Because `staging/` stores immutable raw JSON files, `warehouse/idx_dw.duckdb` can be deleted and cleanly rebuilt at any time via `broksum-rs load` with zero data loss.
