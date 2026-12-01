# Proposal

## Why

Analyzing Indonesia Stock Exchange (IDX) market microstructure requires correlating intraday orderbook intent (Bid/Offer queues) with end-of-day broker execution (Broker Summary) and market-wide foreign flow in a single, historical, non-volatile Data Warehouse. Probing in `catalog.md` confirmed that no unauthenticated public source provides multi-level orderbook depth or per-stock broker summaries—only IDX's official public REST APIs provide 1-level EOD best bid/offer (`GetStockSummary`, 945 issuers) and daily market-wide broker summary (`GetBrokerSummary`, 88 brokers), while `api.co.id` is the only open developer API offering multi-level orderbook and per-stock broker summary behind a metered API key (Free tier: 500 hits/month, 30 req/min, with success schema still unverified pending a live key). Building `broksum-rs` now establishes a minimal, zero-daemon hybrid capture-to-warehouse pipeline (Option 3B with automatic Option 3A fallback) that stays strictly within free-tier quotas, public access rules, and Cloudflare/cache constraints.

## What Changes

- Introduce a greenfield Rust CLI (`broksum-rs`) for preflight endpoint verification, scheduled multi-source HTTP data capture, raw filesystem staging, and embedded DuckDB Star Schema ETL (via the Rust `duckdb` crate).
- Implement a mandatory 2-hit preflight gate against `api.co.id` (`S1` orderbook and `S2` per-stock broker summary) that locks the pipeline into **Hybrid Mode (Option 3B)** on valid `HTTP 200` payloads or automatically switches to **Pure IDX Fallback Mode (Option 3A: `S3` + `S4`)** on `HTTP 401`/`403`.
- Establish a decoupled local raw staging layer (`staging/YYYYMMDD/<source>/<endpoint>_<slot>.json`) that acts as both a local cache honoring IDX's 300-second cache header and an offline fixture source (*Capture Once, Mock Locally*).
- Build an embedded DuckDB Data Warehouse (`warehouse/idx_dw.duckdb`) implementing a Star Schema (5 Dimensions, 4 Facts) populated by idempotent Pure SQL ETL scripts executed from Rust.
- Provide analytical SQL views/queries for intraday-vs-EOD anomaly classification (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`) in Hybrid Mode (3B) and market-wide broker vs. best bid/offer & foreign flow correlation in Fallback Mode (3A).
- Deliver `systemd` user timer and service units to run Mon–Fri WIB capture and load slots (`08:55`, `12:00`, `15:55`, `16:30`, `21:55` WIB) without a long-running orchestrator daemon.

### Out of Scope

- BI dashboards, UI, or visualization layers.
- Automated order execution or trading bots.
- Scraping login-gated platforms (Stockbit, IPOT, RTI, Ajaib) or ToS-prohibited sources (TradingView), and any authentication/CAPTCHA/Cloudflare challenge bypass.
- IDX `GetTradingInfoDaily` (verified to return `BestBidPrice: 0.0` after market close).

## Capabilities

### New Capabilities

- `preflight-and-config`: Environment-separated configuration (`DEV_API_KEY`/`PROD_API_KEY`, watchlist, quota budgeting, active mode), 2-hit `api.co.id` preflight verification gate, and automatic Option 3B / Option 3A fallback mode selection.
- `data-capture`: Multi-source HTTP capture for `api.co.id` (`S1`, `S2`) and IDX Public (`S3`, `S4`) with throttling, exponential backoff, plain-first Cloudflare `__cf_bm` single retry, 5-minute cache protection, graceful non-trading-day exit (`recordsTotal: 0`), and raw JSON staging persistence.
- `warehouse-etl`: Embedded DuckDB (Rust `duckdb` crate) Star Schema DDL (5 Dimensions, 4 Facts) and idempotent Pure SQL ETL transforming raw staged JSON into normalized, non-volatile warehouse records (ticker normalization, UTC-to-WIB conversion, share-to-lot conversion, automatic `Dim_Broker` upsert).
- `anomaly-analytics`: Analytical SQL views and queries correlating orderbook `BidOfferRatio`, broker net flow, and foreign flow to classify daily stock status (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`) plus Option 3A fallback analytics.
- `market-scheduling`: Zero-daemon `systemd` user timers and services orchestrating Mon–Fri WIB capture/load slots (`PRE_OPEN`, `MID_DAY`, `PRE_CLOSE`, `EOD_BROKSUM`, `EOD_IDX`) in alignment with the active pipeline mode.

### Modified Capabilities

<!-- None: greenfield project with no existing specifications. -->

## Impact

- **Repository structure**: Creates a new Rust binary crate (`Cargo.toml`, `src/`), SQL schema/ETL/analytics assets (`sql/`), runtime config templates (`config/`), `systemd` unit templates (`deploy/systemd/`), local fixture test suite (`tests/fixtures/`), and git-ignored runtime data directories (`staging/`, `warehouse/`).
- **External APIs**: Consumes `https://use.api.co.id/idx/v2/orderbook/{symbol}` (`S1`), `https://use.api.co.id/idx/v2/broker-summary/{symbol}` (`S2`), `https://www.idx.co.id/primary/TradingSummary/GetStockSummary` (`S3`), and `https://www.idx.co.id/primary/TradingSummary/GetBrokerSummary` (`S4`).
- **Dependencies & Environment**: Requires Rust toolchain (`cargo`/`rustc`), `tokio`, `reqwest`, `serde`/`serde_json`, `chrono`/`chrono-tz`, `clap`, and `duckdb` (embedded Rust crate, bundled or system libduckdb), plus `systemd --user` for production scheduling on Linux.
