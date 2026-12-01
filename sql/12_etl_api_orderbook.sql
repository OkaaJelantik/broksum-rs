-- ============================================================================
-- broksum-rs — sql/12_etl_api_orderbook.sql
-- S1 (api.co.id /idx/v2/orderbook/{symbol}) -> Dim_Date, Dim_Stock,
--                                              Fact_OrderbookSnapshot
--
-- Inputs (temp objects created by `src/warehouse.rs`):
--   stage_s1_raw(filename, is_success, data JSON, meta JSON)
--     -- created with `filename = true`, so `slot` and `symbol` are derived from
--        staging/YYYYMMDD/api_co_id/orderbook_<slot>_<SYMBOL>.json
--   cfg_run(RunDateKey INTEGER, RunDate DATE)
--   cfg_watchlist(StockCode VARCHAR)
--
-- ---------------------------------------------------------------------------
-- FIELD MAPPING — REAL PATH FIRST (design.md Decision 4, reconciled 2026-11-22)
-- ---------------------------------------------------------------------------
-- VERIFIED live payload (2-hit preflight 2026-11-22 07:43 WIB; evidence
-- `status/2026-11-22/preflight-live-real/NOTES.md` and
-- `tests/fixtures/api_co_id_orderbook_live.json`, 5763 bytes):
--
--   {"is_success":true,"message":"Success","data":{
--      "message":"Successfully retrieved orderbook",
--      "data":{
--        "symbol":"BBCA","last":5550.0,
--        "bids":[{"price":5575.0,"lot":30641,"frequency":123,"change_pct":-1.33}, ...], -- 17
--        "asks":[{"price":5600.0,"lot":1735, "frequency": 23,"change_pct":-0.88}, ...]}, -- 48
--      "meta":{"count":1,"cursor":null,"as_of":"2026-11-22T07:43:04.306357+07:00"}}}
--
--   symbol        data.data.symbol
--   levels        data.data.bids[] / data.data.asks[]  (one level deeper than
--                 the provisional docs assumed; the ask side is `asks`, NOT
--                 `offers`)
--   level price   .price
--   level volume  .lot             -- ALREADY LOTS: no /100 conversion
--   captured at   data.meta.as_of  -- ISO-8601 with a `+07:00` (WIB) offset
--
-- PROVISIONAL FALLBACK. The earlier offline mocks
-- (`tests/fixtures/api_co_id_orderbook_response.json`) are still loadable: the
-- real path is COALESCE'd first and these aliases are consulted only for fields
-- the real path does not provide (documented so the fallback can be deleted
-- once no provisional payload is ever staged again):
--   symbol        data.symbol                  (fallback: file-name suffix)
--   captured at   data.as_of | data.asOf
--   volume unit   data.volume_unit | data.volumeUnit
--   bid levels    data.bids[]
--   offer levels  data.offers[] | data.offer[]
--   level price   .price | .bid_price | .offer_price
--   level volume  .volume | .bid_volume | .offer_volume  (shares -> /100.0)
--
-- Depth is asymmetric in the live capture (17 bids vs 48 asks): one row per
-- price level up to GREATEST(bid depth, ask depth) with NULL padding on the
-- shorter side, PriceLevel 1..N. The shallower side is NOT extrapolated.
--
-- TIMEZONE. `as_of` is converted to the same instant in Asia/Jakarta (WIB):
--   * `Z`/`z` suffix (provisional mocks) or no zone at all -> treated as UTC,
--     i.e. +7 hours;
--   * explicit numeric offset (`+07:00`, `-05:00`, `+0700`) -> the stated offset
--     is subtracted before the fixed UTC+7 shift, so a WIB-offset clock keeps
--     its wall clock (`2026-11-22T07:43:04+07:00` -> `2026-11-22 07:43:04`).
--     Applying a bare `+ INTERVAL 7 HOUR` to an offset-bearing string would
--     double-shift it; hence the explicit offset split in `scoped` below.
--   Sub-second precision is truncated (stable TIMESTAMP comparisons).
--
-- NUANCES (schema unchanged by design, see the reconciliation report):
--   * `slot` and `symbol` are derived from the staged file name; the payload
--     may carry its own symbol (real path) which wins over the file suffix.
--   * `data.meta.as_of` is the capture clock only — the loaded run date stays
--     the fact DateKey.
--   * `RawVolumeUnit` records the observed unit: 'lot' for the verified live
--     payload, 'shares' for a provisional (pre-/100) mock.
--
-- SourceKey 1 = Dim_Source(api.co.id, orderbook).
-- ============================================================================

CREATE OR REPLACE TEMP TABLE stg_s1_levels AS
WITH raw_files AS (
    SELECT
        filename,
        regexp_extract(
            filename,
            '(?i)orderbook_(pre[-_]?open|mid[-_]?day|pre[-_]?close|eod)_([A-Za-z0-9.]+)\.json$', 1
        ) AS slot_label,
        -- Real path first: verified live levels live at data.data.{bids,asks}.
        COALESCE(
            json_extract(data, '$.data.bids'),
            json_extract(data, '$.bids'),
            json_extract(data, '$.bid')
        ) AS bids_json,
        COALESCE(
            json_extract(data, '$.data.asks'),
            json_extract(data, '$.offers'),
            json_extract(data, '$.offer')
        ) AS asks_json,
        COALESCE(
            NULLIF(trim(COALESCE(json_extract_string(data, '$.data.symbol'), '')), ''),
            NULLIF(trim(COALESCE(json_extract_string(data, '$.symbol'), '')), ''),
            regexp_extract(
                filename,
                '(?i)orderbook_(pre[-_]?open|mid[-_]?day|pre[-_]?close|eod)_([A-Za-z0-9.]+)\.json$', 2
            )
        ) AS raw_symbol,
        -- Real path first: the verified capture clock is data.meta.as_of.
        COALESCE(
            json_extract_string(data, '$.meta.as_of'),
            json_extract_string(data, '$.as_of'),
            json_extract_string(data, '$.asOf')
        ) AS as_of_raw,
        COALESCE(
            json_extract_string(data, '$.volume_unit'),
            json_extract_string(data, '$.volumeUnit')
        ) AS volume_unit_raw
    FROM stage_s1_raw
),
scoped AS (
    SELECT
        *,
        normalize_ticker(raw_symbol) AS stock_code,
        -- Slot label comes from the staged file name; both `pre_open` and
        -- `pre-open` spellings map to the same Dim_TimeSlot key.
        CASE replace(lower(COALESCE(slot_label, '')), '-', '_')
            WHEN 'pre_open'  THEN 1
            WHEN 'mid_day'   THEN 2
            WHEN 'pre_close' THEN 3
            WHEN 'eod'       THEN 4
        END AS slot_key,
        -- Unit: explicit payload metadata first, then the presence of the
        -- verified `lot` key on a depth level, else the provisional default.
        CASE
            WHEN COALESCE(trim(volume_unit_raw), '') <> '' THEN lower(trim(volume_unit_raw))
            WHEN json_extract(bids_json, '$[0].lot') IS NOT NULL
              OR json_extract(asks_json, '$[0].lot') IS NOT NULL THEN 'lot'
            ELSE 'shares'
        END AS volume_unit,
        CAST(GREATEST(
            CAST(COALESCE(json_array_length(bids_json), 0) AS BIGINT),
            CAST(COALESCE(json_array_length(asks_json), 0) AS BIGINT)
        ) AS BIGINT) AS max_level,
        -- Split `2026-11-22T07:43:04.306357+07:00` into its wall clock and its
        -- numeric zone offset (seconds east of UTC; 0 for `Z`/naive).
        regexp_replace(
            regexp_replace(COALESCE(as_of_raw, ''), '[Zz]$', ''),
            '[+-][0-9]{2}:?[0-9]{2}$', ''
        ) AS naive_ts_raw,
        CASE
            WHEN regexp_matches(COALESCE(as_of_raw, ''), '[+-][0-9]{2}:?[0-9]{2}$')
            THEN (
                CAST(regexp_extract(as_of_raw, '[+-]([0-9]{2}):?[0-9]{2}$', 1) AS BIGINT) * 3600
                + CAST(regexp_extract(as_of_raw, '[+-][0-9]{2}:?([0-9]{2})$', 1) AS BIGINT) * 60
            ) * CASE
                    WHEN regexp_extract(as_of_raw, '([+-])[0-9]{2}:?[0-9]{2}$', 1) = '-' THEN -1
                    ELSE 1
                END
            ELSE 0
        END AS offset_seconds
    FROM raw_files
),
timed AS (
    SELECT
        *,
        -- WIB = (wall clock - stated offset) + 7h. `utc_to_wib` already strips
        -- fractional seconds and applies the +7h; the offset subtraction makes
        -- an explicit `+07:00` a no-op instead of a double shift.
        CASE
            WHEN trim(COALESCE(naive_ts_raw, '')) = '' THEN NULL
            ELSE CAST(utc_to_wib(replace(trim(naive_ts_raw), ' ', 'T')) AS TIMESTAMP)
                 - to_seconds(offset_seconds)
        END AS captured_at_wib
    FROM scoped
),
expanded AS (
    SELECT
        t.*,
        gs.generate_series AS level_i,
        json_extract(t.bids_json, '$[' || CAST(gs.generate_series - 1 AS VARCHAR) || ']') AS bid_elem,
        json_extract(t.asks_json, '$[' || CAST(gs.generate_series - 1 AS VARCHAR) || ']') AS offer_elem
    FROM timed t,
         generate_series(1, t.max_level) AS gs
),
measured AS (
    SELECT
        stock_code,
        slot_key,
        volume_unit,
        CAST(level_i AS INTEGER) AS price_level,
        TRY_CAST(COALESCE(
            json_extract(bid_elem, '$.price'),
            json_extract(bid_elem, '$.bid_price')
        ) AS DOUBLE) AS bid_price,
        -- Real path first: `.lot` (already lots); then provisional `.volume`
        -- (shares) / `.bid_volume`.
        TRY_CAST(COALESCE(
            json_extract(bid_elem, '$.lot'),
            json_extract(bid_elem, '$.volume'),
            json_extract(bid_elem, '$.bid_volume')
        ) AS DOUBLE) AS bid_volume,
        TRY_CAST(COALESCE(
            json_extract(offer_elem, '$.price'),
            json_extract(offer_elem, '$.offer_price')
        ) AS DOUBLE) AS offer_price,
        TRY_CAST(COALESCE(
            json_extract(offer_elem, '$.lot'),
            json_extract(offer_elem, '$.volume'),
            json_extract(offer_elem, '$.offer_volume')
        ) AS DOUBLE) AS offer_volume,
        captured_at_wib
    FROM expanded
)
SELECT
    stock_code,
    slot_key,
    price_level,
    bid_price,
    CASE WHEN volume_unit IN ('lot', 'lots') THEN bid_volume ELSE bid_volume / 100.0 END AS bid_volume_lot,
    offer_price,
    CASE WHEN volume_unit IN ('lot', 'lots') THEN offer_volume ELSE offer_volume / 100.0 END AS offer_volume_lot,
    captured_at_wib,
    CASE WHEN volume_unit IN ('lot', 'lots') THEN 'lot' ELSE 'shares' END AS raw_volume_unit
FROM measured
WHERE slot_key IS NOT NULL
  AND stock_code <> '';

-- Dim_Date (never flips IsTradingDay after an IDX S3/S4 verdict) -------------

INSERT INTO Dim_Date (DateKey, FullDate, DayOfWeek, IsTradingDay, Month, Quarter, Year)
SELECT
    r.RunDateKey,
    r.RunDate,
    strftime(r.RunDate, '%A'),
    TRUE,
    CAST(month(r.RunDate) AS INTEGER),
    CAST(quarter(r.RunDate) AS INTEGER),
    CAST(year(r.RunDate) AS INTEGER)
FROM cfg_run r
WHERE EXISTS (SELECT 1 FROM stg_s1_levels)
ON CONFLICT (DateKey) DO UPDATE SET
    FullDate  = excluded.FullDate,
    DayOfWeek = excluded.DayOfWeek,
    Month     = excluded.Month,
    Quarter   = excluded.Quarter,
    Year      = excluded.Year;

-- Dim_Stock (only fills the code/watchlist flag; never clobbers S3 measures) --

INSERT INTO Dim_Stock (StockKey, StockCode, StockName, ListedShares, TradableShares, IsWatchlist)
SELECT
    surrogate_key(c.stock_code),
    c.stock_code,
    NULL,
    NULL,
    NULL,
    bool_or(w.StockCode IS NOT NULL)
FROM (SELECT DISTINCT stock_code FROM stg_s1_levels) c
LEFT JOIN cfg_watchlist w ON w.StockCode = c.stock_code
GROUP BY c.stock_code
ON CONFLICT (StockKey) DO UPDATE SET
    StockCode   = excluded.StockCode,
    IsWatchlist = excluded.IsWatchlist;

-- Fact_OrderbookSnapshot (grain keeps each slot's levels side by side) -------

INSERT INTO Fact_OrderbookSnapshot (
    DateKey, TimeSlotKey, StockKey, SourceKey, PriceLevel,
    BidPrice, BidVolumeLot, OfferPrice, OfferVolumeLot, CapturedAtWIB, RawVolumeUnit
)
SELECT
    r.RunDateKey,
    l.slot_key,
    surrogate_key(l.stock_code),
    1,
    l.price_level,
    l.bid_price,
    l.bid_volume_lot,
    l.offer_price,
    l.offer_volume_lot,
    l.captured_at_wib,
    l.raw_volume_unit
FROM stg_s1_levels l
CROSS JOIN cfg_run r
ON CONFLICT (DateKey, TimeSlotKey, StockKey, SourceKey, PriceLevel) DO UPDATE SET
    BidPrice      = excluded.BidPrice,
    BidVolumeLot  = excluded.BidVolumeLot,
    OfferPrice    = excluded.OfferPrice,
    OfferVolumeLot = excluded.OfferVolumeLot,
    CapturedAtWIB = excluded.CapturedAtWIB,
    RawVolumeUnit = excluded.RawVolumeUnit;
