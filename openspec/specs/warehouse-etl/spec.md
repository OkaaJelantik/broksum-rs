# warehouse-etl Specification

## Purpose
Defines the embedded Data Warehouse Star Schema (5 Dimensions, 4 Facts) and idempotent Pure SQL ETL transformations from raw staged JSON files into normalized, non-volatile analytical tables.

## Requirements

### Requirement: Star Schema with separated fact grains
The system SHALL initialize and maintain an embedded Data Warehouse containing five dimension tables (`Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`) and four grain-separated fact tables (`Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`).

#### Scenario: Warehouse schema initialization
- **WHEN** the warehouse initialization or load command runs against a new database file
- **THEN** all 5 dimension tables, 4 fact tables, and their uniqueness/primary constraints are created and reference dimensions (`Dim_TimeSlot`, `Dim_Source`) are seeded idempotently

### Requirement: Data normalization during Staging-to-DW ETL
The system SHALL normalize all staged records before or during loading into the warehouse: stripping exchange prefixes/suffixes to uppercase `StockCode`, converting UTC timestamps to WIB (UTC+7), standardizing share-denominated volumes to Lot (1 Lot = 100 shares) with unit metadata recorded, and dynamically upserting `Dim_Broker` from `S4`.

#### Scenario: Ticker symbol normalization
- **WHEN** a source payload provides `BBCA.JK`, `IDX:BBCA`, or lowercase `bbca`
- **THEN** the warehouse stores `StockCode` as `BBCA` in `Dim_Stock` and links all related fact rows to the same `StockKey`

#### Scenario: UTC timestamp conversion to WIB
- **WHEN** an `api.co.id` payload contains an ISO-8601 UTC timestamp (e.g., `2026-10-15T07:42:11Z`)
- **THEN** `Fact_OrderbookSnapshot.CapturedAtWIB` stores the equivalent `Asia/Jakarta` (UTC+7) timestamp (`2026-10-15 14:42:11`)

#### Scenario: Share-to-Lot volume conversion
- **WHEN** an IDX `S3` or `S4` payload reports volumes in shares (e.g., `BidVolume: 108300.0`, `NonRegularVolume: 828767.0`)
- **THEN** the warehouse stores lot-standardized quantities (`1083.0`, `8287.67`) and records the source unit conversion metadata

#### Scenario: Automatic Dim_Broker upsert from S4
- **WHEN** `S4` (`GetBrokerSummary`) is loaded containing `IDFirm` and `FirmName` pairs (e.g., `AD` / `Sukadana Prima Sekuritas`)
- **THEN** `Dim_Broker` automatically inserts new brokers and updates changed firm names without requiring any static manual broker seed table

#### Scenario: IDX StockSummary schema quirks handled accurately
- **WHEN** `S3` (`GetStockSummary`) is loaded with the upstream field name `TradebleShares`
- **THEN** the ETL maps `TradebleShares` to `Dim_Stock.TradableShares` and populates `ListedShares` and `IsWatchlist`

### Requirement: Non-volatile and idempotent ETL loading
The system SHALL preserve historical snapshots across slots and guarantee zero duplicate rows when ETL is re-executed for any previously loaded date, slot, or source.

#### Scenario: Repeated ETL execution produces identical row counts
- **WHEN** the ETL load command is executed twice consecutively against the same staged payloads for a date
- **THEN** row counts and measure values across all 5 dimensions and 4 fact tables remain identical with zero duplicate composite keys

#### Scenario: New intraday slot preserves previous slots
- **WHEN** `MID_DAY` orderbook data is loaded after `PRE_OPEN` for the same date and stock
- **THEN** `Fact_OrderbookSnapshot` retains all `PRE_OPEN` price-level rows alongside the newly inserted `MID_DAY` rows

#### Scenario: Non-trading day staging does not pollute fact tables
- **WHEN** ETL encounters a staged `S3` or `S4` payload with `recordsTotal: 0`
- **THEN** `Dim_Date` marks `IsTradingDay = false` for that date and zero synthetic fact rows are inserted
