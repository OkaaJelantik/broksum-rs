-- ============================================================================
-- broksum-rs — sql/10_etl_idx_stock.sql
-- S3 (IDX_Public/GetStockSummary) -> Dim_Date, Dim_Stock, Fact_StockDailySummary
--
-- Inputs (temp objects created by `src/warehouse.rs`):
--   stage_s3_raw(filename, draw, recordsTotal, recordsFiltered, data JSON)
--   cfg_run(RunDateKey INTEGER, RunDate DATE)
--   cfg_watchlist(StockCode VARCHAR)
--
-- Normalization required by openspec/changes/idx-dw-pipeline/specs/
-- warehouse-etl/spec.md:
--   * ticker upper-cased, `IDX:` prefix / `.JK` suffix stripped
--   * upstream typo `TradebleShares` -> Dim_Stock.TradableShares
--   * IDX volumes are SHARES: Lot = shares / 100.0 (DOUBLE keeps odd lots,
--     e.g. NonRegularVolume 828767.0 -> 8287.67), RawVolumeUnit = 'shares'
--   * recordsTotal = 0 (non-trading day): IsTradingDay = FALSE and ZERO
--     synthetic fact rows, without deleting previously loaded history
--
-- SourceKey 3 = Dim_Source(IDX_Public, GetStockSummary).
-- ============================================================================

-- Raw rows + source envelope metadata ----------------------------------------

CREATE OR REPLACE TEMP TABLE stg_s3_meta AS
SELECT COALESCE(MAX(CAST(recordsTotal AS BIGINT)), 0) AS records_total
FROM stage_s3_raw;

CREATE OR REPLACE TEMP TABLE stg_s3_rows AS
WITH flattened AS (
    SELECT elem AS row_json
    FROM stage_s3_raw s,
         UNNEST(CAST(json_extract(s.data, '$[*]') AS JSON[])) AS u(elem)
)
SELECT
    normalize_ticker(json_extract_string(row_json, '$.StockCode')) AS stock_code,
    NULLIF(trim(json_extract_string(row_json, '$.StockName')), '') AS stock_name,
    TRY_CAST(json_extract(row_json, '$.ListedShares') AS DOUBLE) AS listed_shares,
    -- Upstream typo first, then the corrected spelling if a payload carries it.
    COALESCE(
        TRY_CAST(json_extract(row_json, '$.TradebleShares') AS DOUBLE),
        TRY_CAST(json_extract(row_json, '$.TradableShares') AS DOUBLE)
    ) AS tradable_shares,
    TRY_CAST(json_extract(row_json, '$.Previous') AS DOUBLE) AS previous_price,
    TRY_CAST(json_extract(row_json, '$.OpenPrice') AS DOUBLE) AS open_price,
    TRY_CAST(json_extract(row_json, '$.High') AS DOUBLE) AS high_price,
    TRY_CAST(json_extract(row_json, '$.Low') AS DOUBLE) AS low_price,
    TRY_CAST(json_extract(row_json, '$.Close') AS DOUBLE) AS close_price,
    TRY_CAST(json_extract(row_json, '$.Bid') AS DOUBLE) AS best_bid,
    TRY_CAST(json_extract(row_json, '$.BidVolume') AS DOUBLE) AS bid_volume_shares,
    TRY_CAST(json_extract(row_json, '$.Offer') AS DOUBLE) AS best_offer,
    TRY_CAST(json_extract(row_json, '$.OfferVolume') AS DOUBLE) AS offer_volume_shares,
    TRY_CAST(json_extract(row_json, '$.ForeignBuy') AS DOUBLE) AS foreign_buy_shares,
    TRY_CAST(json_extract(row_json, '$.ForeignSell') AS DOUBLE) AS foreign_sell_shares,
    TRY_CAST(json_extract(row_json, '$.NonRegularVolume') AS DOUBLE) AS non_regular_volume_shares
FROM flattened
WHERE normalize_ticker(json_extract_string(row_json, '$.StockCode')) <> '';

-- Dim_Date ------------------------------------------------------------------

INSERT INTO Dim_Date (DateKey, FullDate, DayOfWeek, IsTradingDay, Month, Quarter, Year)
SELECT
    r.RunDateKey,
    r.RunDate,
    strftime(r.RunDate, '%A'),
    (
        (SELECT m.records_total FROM stg_s3_meta m) > 0
        OR (SELECT COUNT(*) FROM stg_s3_rows) > 0
    ),
    CAST(month(r.RunDate) AS INTEGER),
    CAST(quarter(r.RunDate) AS INTEGER),
    CAST(year(r.RunDate) AS INTEGER)
FROM cfg_run r
ON CONFLICT (DateKey) DO UPDATE SET
    FullDate     = excluded.FullDate,
    DayOfWeek    = excluded.DayOfWeek,
    IsTradingDay = excluded.IsTradingDay,
    Month        = excluded.Month,
    Quarter      = excluded.Quarter,
    Year         = excluded.Year;

-- Dim_Stock (NULL-safe upsert: never erases a known name/measure with NULL) --

INSERT INTO Dim_Stock (StockKey, StockCode, StockName, ListedShares, TradableShares, IsWatchlist)
SELECT
    surrogate_key(s.stock_code),
    s.stock_code,
    MAX(s.stock_name),
    MAX(s.listed_shares),
    MAX(s.tradable_shares),
    bool_or(w.StockCode IS NOT NULL)
FROM stg_s3_rows s
LEFT JOIN cfg_watchlist w ON w.StockCode = s.stock_code
GROUP BY s.stock_code
ON CONFLICT (StockKey) DO UPDATE SET
    StockCode      = excluded.StockCode,
    StockName      = COALESCE(excluded.StockName, Dim_Stock.StockName),
    ListedShares   = COALESCE(excluded.ListedShares, Dim_Stock.ListedShares),
    TradableShares = COALESCE(excluded.TradableShares, Dim_Stock.TradableShares),
    IsWatchlist    = excluded.IsWatchlist;

-- Fact_StockDailySummary ----------------------------------------------------

INSERT INTO Fact_StockDailySummary (
    DateKey, StockKey, SourceKey,
    PreviousPrice, OpenPrice, HighPrice, LowPrice, ClosePrice,
    BestBid, BestBidVolumeLot, BestOffer, BestOfferVolumeLot,
    ForeignBuyLot, ForeignSellLot, NonRegularVolumeLot, RawVolumeUnit
)
SELECT
    r.RunDateKey,
    surrogate_key(s.stock_code),
    3,
    s.previous_price,
    s.open_price,
    s.high_price,
    s.low_price,
    s.close_price,
    s.best_bid,
    s.bid_volume_shares / 100.0,
    s.best_offer,
    s.offer_volume_shares / 100.0,
    s.foreign_buy_shares / 100.0,
    s.foreign_sell_shares / 100.0,
    s.non_regular_volume_shares / 100.0,
    'shares'
FROM stg_s3_rows s
CROSS JOIN cfg_run r
ON CONFLICT (DateKey, StockKey, SourceKey) DO UPDATE SET
    PreviousPrice       = excluded.PreviousPrice,
    OpenPrice           = excluded.OpenPrice,
    HighPrice           = excluded.HighPrice,
    LowPrice            = excluded.LowPrice,
    ClosePrice          = excluded.ClosePrice,
    BestBid             = excluded.BestBid,
    BestBidVolumeLot    = excluded.BestBidVolumeLot,
    BestOffer           = excluded.BestOffer,
    BestOfferVolumeLot  = excluded.BestOfferVolumeLot,
    ForeignBuyLot       = excluded.ForeignBuyLot,
    ForeignSellLot      = excluded.ForeignSellLot,
    NonRegularVolumeLot = excluded.NonRegularVolumeLot,
    RawVolumeUnit       = excluded.RawVolumeUnit;
