-- ============================================================================
-- broksum-rs — sql/00_schema.sql
-- Embedded DuckDB Star Schema: 5 dimensions + 4 grain-separated facts.
--
-- Idempotent by construction: every statement is `CREATE ... IF NOT EXISTS`
-- and every reference seed is `INSERT ... ON CONFLICT DO NOTHING`, so the file
-- can be executed on every `broksum-rs load` (and by `analytics`) without
-- duplicating rows and without touching previously loaded history.
--
-- Grain (openspec/changes/idx-dw-pipeline/design.md, Decision 3):
--   Dim_Date        (DateKey = YYYYMMDD integer)
--   Dim_TimeSlot    (1=PRE_OPEN, 2=MID_DAY, 3=PRE_CLOSE, 4=EOD)  seeded here
--   Dim_Stock       (StockKey = surrogate_key(normalized StockCode))
--   Dim_Broker      (BrokerKey = surrogate_key(IDFirm))
--   Dim_Source      (1=api.co.id/orderbook, 2=api.co.id/broker-summary,
--                    3=IDX_Public/GetStockSummary, 4=IDX_Public/GetBrokerSummary)
--   Fact_OrderbookSnapshot    UNIQUE (DateKey, TimeSlotKey, StockKey, SourceKey, PriceLevel)
--   Fact_StockBrokerSummary   UNIQUE (DateKey, StockKey, BrokerKey, SourceKey)
--   Fact_StockDailySummary    UNIQUE (DateKey, StockKey, SourceKey)
--   Fact_MarketBrokerSummary  UNIQUE (DateKey, BrokerKey, SourceKey)
--
-- Surrogate keys are DETERMINISTIC (`hash(natural_key) // 2`), never
-- row_number()/random(), so a re-run always resolves to the same key.
--
-- Temporary inputs created by `src/warehouse.rs` (not persisted in the file):
--   cfg_run(RunDateKey INTEGER, RunDate DATE)  -- the date being loaded
--   cfg_watchlist(StockCode VARCHAR)           -- configured watchlist symbols
--   stage_s3_raw / stage_s4_raw / stage_s1_raw / stage_s2_raw
--                                              -- typed views over staged JSON
-- ============================================================================

-- ---------------------------------------------------------------------------
-- Dimensions
-- ---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS Dim_Date (
    DateKey      INTEGER PRIMARY KEY,
    FullDate     DATE,
    DayOfWeek    VARCHAR,
    IsTradingDay BOOLEAN,
    Month        INTEGER,
    Quarter      INTEGER,
    Year         INTEGER
);

CREATE TABLE IF NOT EXISTS Dim_TimeSlot (
    TimeSlotKey      INTEGER PRIMARY KEY,
    SlotName         VARCHAR UNIQUE,
    ScheduledTimeWIB VARCHAR
);

CREATE TABLE IF NOT EXISTS Dim_Stock (
    StockKey       BIGINT PRIMARY KEY,
    StockCode      VARCHAR UNIQUE,
    StockName      VARCHAR,
    ListedShares   DOUBLE,
    TradableShares DOUBLE,
    IsWatchlist    BOOLEAN
);

CREATE TABLE IF NOT EXISTS Dim_Broker (
    BrokerKey BIGINT PRIMARY KEY,
    IDFirm    VARCHAR UNIQUE,
    FirmName  VARCHAR
);

CREATE TABLE IF NOT EXISTS Dim_Source (
    SourceKey    INTEGER PRIMARY KEY,
    SourceName   VARCHAR,
    EndpointName VARCHAR,
    UNIQUE (SourceName, EndpointName)
);

-- ---------------------------------------------------------------------------
-- Facts (one explicit UNIQUE grain each; no synthetic keys, no deletes)
-- ---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS Fact_OrderbookSnapshot (
    DateKey        INTEGER NOT NULL,
    TimeSlotKey    INTEGER NOT NULL,
    StockKey       BIGINT  NOT NULL,
    SourceKey      INTEGER NOT NULL,
    PriceLevel     INTEGER NOT NULL,
    BidPrice       DOUBLE,
    BidVolumeLot   DOUBLE,
    OfferPrice     DOUBLE,
    OfferVolumeLot DOUBLE,
    CapturedAtWIB  TIMESTAMP,
    RawVolumeUnit  VARCHAR,
    UNIQUE (DateKey, TimeSlotKey, StockKey, SourceKey, PriceLevel)
);

CREATE TABLE IF NOT EXISTS Fact_StockBrokerSummary (
    DateKey       INTEGER NOT NULL,
    StockKey      BIGINT  NOT NULL,
    BrokerKey     BIGINT  NOT NULL,
    SourceKey     INTEGER NOT NULL,
    BuyVolumeLot  DOUBLE,
    BuyValue      DOUBLE,
    BuyAvgPrice   DOUBLE,
    SellVolumeLot DOUBLE,
    SellValue     DOUBLE,
    SellAvgPrice  DOUBLE,
    NetVolumeLot  DOUBLE,
    UNIQUE (DateKey, StockKey, BrokerKey, SourceKey)
);

CREATE TABLE IF NOT EXISTS Fact_StockDailySummary (
    DateKey             INTEGER NOT NULL,
    StockKey            BIGINT  NOT NULL,
    SourceKey           INTEGER NOT NULL,
    PreviousPrice       DOUBLE,
    OpenPrice           DOUBLE,
    HighPrice           DOUBLE,
    LowPrice            DOUBLE,
    ClosePrice          DOUBLE,
    BestBid             DOUBLE,
    BestBidVolumeLot    DOUBLE,
    BestOffer           DOUBLE,
    BestOfferVolumeLot  DOUBLE,
    ForeignBuyLot       DOUBLE,
    ForeignSellLot      DOUBLE,
    NonRegularVolumeLot DOUBLE,
    RawVolumeUnit       VARCHAR,
    UNIQUE (DateKey, StockKey, SourceKey)
);

CREATE TABLE IF NOT EXISTS Fact_MarketBrokerSummary (
    DateKey        INTEGER NOT NULL,
    BrokerKey      BIGINT  NOT NULL,
    SourceKey      INTEGER NOT NULL,
    TotalVolumeLot DOUBLE,
    TotalValue     DOUBLE,
    TotalFrequency BIGINT,
    RawVolumeUnit  VARCHAR,
    UNIQUE (DateKey, BrokerKey, SourceKey)
);

-- ---------------------------------------------------------------------------
-- Idempotent reference seeds
-- ---------------------------------------------------------------------------

INSERT INTO Dim_TimeSlot (TimeSlotKey, SlotName, ScheduledTimeWIB) VALUES
    (1, 'PRE_OPEN',  '08:55'),
    (2, 'MID_DAY',   '12:00'),
    (3, 'PRE_CLOSE', '15:55'),
    (4, 'EOD',       '16:30/21:55')
ON CONFLICT DO NOTHING;

INSERT INTO Dim_Source (SourceKey, SourceName, EndpointName) VALUES
    (1, 'api.co.id',  'orderbook'),
    (2, 'api.co.id',  'broker-summary'),
    (3, 'IDX_Public', 'GetStockSummary'),
    (4, 'IDX_Public', 'GetBrokerSummary')
ON CONFLICT DO NOTHING;

-- ---------------------------------------------------------------------------
-- Deterministic helper macros shared by the ETL scripts
-- ---------------------------------------------------------------------------

-- Ticker normalization: trim, strip embedded whitespace, drop the `IDX:` prefix
-- and the `.JK` suffix, upper-case. `BBCA.JK`, `IDX:BBCA`, ` bbca ` -> `BBCA`.
CREATE OR REPLACE MACRO normalize_ticker(raw) AS
    upper(regexp_replace(
        regexp_replace(
            regexp_replace(trim(COALESCE(raw, '')), '\s+', '', 'g'),
            '^IDX:', '', 'i'),
        '\.JK$', '', 'i'));

-- Deterministic 63-bit surrogate key. `hash()` is a stable DuckDB hash function;
-- `// 2` keeps the unsigned 64-bit result inside the signed BIGINT range (a
-- direct UBIGINT->BIGINT cast raises "out of range" for half of all values).
CREATE OR REPLACE MACRO surrogate_key(raw) AS
    CAST(hash(raw) // 2 AS BIGINT);

-- ISO-8601 UTC timestamp -> Asia/Jakarta (WIB = fixed UTC+7, no DST).
-- `Z`/`z` suffix and fractional seconds are tolerated; an omitted zone is
-- treated as UTC (the api.co.id contract). Wall-clock offsets (`+07:00`) are not
-- re-based: the S1/S2 contract is UTC `Z` only.
CREATE OR REPLACE MACRO utc_to_wib(raw) AS
    COALESCE(
        try_strptime(
            regexp_replace(
                regexp_replace(COALESCE(raw, ''), '\.[0-9]+', ''),
                '[Zz]$', ''),
            '%Y-%m-%dT%H:%M:%S'),
        try_strptime(
            regexp_replace(COALESCE(raw, ''), '\.[0-9]+', ''),
            '%Y-%m-%dT%H:%M:%S')
    ) + INTERVAL 7 HOUR;
