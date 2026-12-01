-- ============================================================================
-- broksum-rs — sql/13_etl_api_broksum.sql
-- S2 (api.co.id /idx/v2/broker-summary/{symbol}) -> Dim_Date, Dim_Stock,
--                                                   Dim_Broker,
--                                                   Fact_StockBrokerSummary
--
-- Inputs (temp objects created by `src/warehouse.rs`):
--   stage_s2_raw(filename, is_success, data JSON, meta JSON)
--     -- created with `filename = true`, so `symbol` is derived from
--        staging/YYYYMMDD/api_co_id/broker_summary_eod_<SYMBOL>.json
--   cfg_run(RunDateKey INTEGER, RunDate DATE)
--   cfg_watchlist(StockCode VARCHAR)
--
-- ---------------------------------------------------------------------------
-- FIELD MAPPING — REAL PATH FIRST (design.md Decision 4, reconciled 2026-11-22)
-- ---------------------------------------------------------------------------
-- VERIFIED live payload (2-hit preflight 2026-11-22 07:43 WIB; evidence
-- `status/2026-11-22/preflight-live-real/NOTES.md` and
-- `tests/fixtures/api_co_id_broksum_live.json`, 11187 bytes):
--
--   {"is_success":true,"message":"Success","data":{
--      "message":"Successfully retrieved 68 broker(s)",
--      "data":[{"broker_code":"AZ","investor_group":"Local","side":"BUY",
--               "net_value":45290477500.0,"net_volume":8109700,"net_lot":81097,
--               "avg_price":5584.915622978773,"frequency":1175}, ...],  -- 68
--      "symbol":"BBCA","date":"2026-11-20",
--      "meta":{"count":68,"cursor":null,"as_of":"2026-11-20T00:00:00+07:00"}}}
--
--   broker rows   data.data[]                  (nested array, NOT data.brokers[])
--   broker code   .broker_code
--   side          .side ∈ {BUY, SELL}          (long-form: one row per broker)
--   net lots      .net_lot                     -- ALREADY LOTS, signed (SELL < 0)
--   net value     .net_value                   (signed), .avg_price the VWAP
--   symbol        data.symbol                  (fallback: file-name suffix)
--
-- Rows are LONG-FORM per `(broker_code, side)`: each broker appears exactly once
-- with the side of its net activity (50 BUY / 18 SELL in the capture). This file
-- PIVOTS them onto the existing Fact_StockBrokerSummary grain
-- `(DateKey, StockKey, BrokerKey, SourceKey)`:
--     side 'BUY'  -> BuyVolumeLot=net_lot, BuyValue=net_value,
--                    BuyAvgPrice=avg_price, Sell*=0
--     side 'SELL' -> SellVolumeLot=abs(net_lot), SellValue=abs(net_value),
--                    SellAvgPrice=avg_price, Buy*=0
--     NetVolumeLot = net_lot (negative for net sellers)
-- `net_lot` is used as-is; it is never re-derived from `net_volume` (which is
-- shares = lot x 100). `RawVolumeUnit` for this path is 'lot' — surfaced on the
-- staging row only, because `Fact_StockBrokerSummary` has no such column.
--
-- PROVISIONAL FALLBACK. The earlier offline mock
-- (`tests/fixtures/api_co_id_broksum_response.json`) is still loadable: the real
-- nested array is COALESCE'd first and the old aliases are consulted only for
-- fields the real path does not provide (documented so the fallback can be
-- deleted once no provisional payload is ever staged again):
--   broker rows    data.brokers[] (fallback: data.broker[])
--   firm id        .id_firm | .IDFirm | .idFirm      (real: .broker_code)
--   firm name      .firm_name | .FirmName | .firmName (real: absent — see below)
--   pre-split buy/sell volume/value/avg columns
--   volume unit    data.volume_unit | data.volumeUnit (default: shares)
-- Rows WITHOUT a `side` are treated as the wide (pre-split) shape; volumes
-- follow `volume_unit` ('shares' -> /100.0, 'lot'/'lots' -> as-is) and averages
-- are recomputed from value/volume when the payload omits them.
--
-- Dim_Broker. The verified S2 payload carries NO firm name — only
-- `broker_code`. The Dimension upsert therefore inserts the code with a NULL
-- FirmName when it is new, and only ever updates a name when the payload really
-- supplies one: an existing non-NULL FirmName (authoritative, from S4
-- `GetBrokerSummary`) is NEVER overwritten with NULL.
--
-- NUANCES (schema unchanged by design, see the reconciliation report):
--   * `data.date` (2026-11-20) is the SESSION date while the preflight ran on
--     2026-11-22; the fact stays keyed by the loaded run date (`cfg_run`), as
--     designed. The session date is not persisted (no schema column).
--   * `data.meta.as_of` / `investor_group` / `frequency` are not persisted
--     either: Fact_StockBrokerSummary has no timestamp, group or frequency
--     column, and `sql/00_schema.sql` is intentionally unchanged.
--   * `Fact_StockBrokerSummary` also has no `RawVolumeUnit` column (only
--     Fact_OrderbookSnapshot does), so the verified `lot` unit is implicit in
--     the lot measures here; `stg_s2_brokers.raw_volume_unit` keeps it visible
--     while the script runs.
--   * because the fact grain holds one row per broker, a broker that ever
--     reports both a BUY and a SELL row is aggregated (volumes/values summed,
--     the non-NULL side averages kept); the capture has exactly one row each.
--
-- SourceKey 2 = Dim_Source(api.co.id, broker-summary).
-- ============================================================================

CREATE OR REPLACE TEMP TABLE stg_s2_brokers AS
WITH raw_files AS (
    SELECT
        filename,
        -- Real path first: verified live rows are the nested data.data[] array.
        -- (`json_type` keeps a provisional `data.data` JSON object from being
        -- mistaken for the row array.)
        COALESCE(
            CASE WHEN json_type(data, '$.data') = 'ARRAY' THEN json_extract(data, '$.data') END,
            json_extract(data, '$.brokers'),
            json_extract(data, '$.broker')
        ) AS rows_json,
        COALESCE(
            NULLIF(trim(COALESCE(json_extract_string(data, '$.symbol'), '')), ''),
            regexp_extract(
                filename,
                '(?i)broker_summary_eod_([A-Za-z0-9.]+)\.json$', 1
            )
        ) AS raw_symbol,
        COALESCE(
            json_extract_string(data, '$.volume_unit'),
            json_extract_string(data, '$.volumeUnit')
        ) AS volume_unit_raw
    FROM stage_s2_raw
),
scoped AS (
    SELECT
        *,
        normalize_ticker(raw_symbol) AS stock_code,
        -- Unit: explicit payload metadata first, then the verified long-form
        -- keys (`side`/`net_lot` imply lots), else the provisional share default.
        CASE
            WHEN COALESCE(trim(volume_unit_raw), '') <> '' THEN lower(trim(volume_unit_raw))
            WHEN json_extract(rows_json, '$[0].net_lot') IS NOT NULL
              OR json_extract(rows_json, '$[0].side') IS NOT NULL THEN 'lot'
            ELSE 'shares'
        END AS volume_unit
    FROM raw_files
),
expanded AS (
    SELECT
        sc.*,
        elem AS broker_json
    FROM scoped sc,
         UNNEST(CAST(COALESCE(json_extract(sc.rows_json, '$[*]'), '[]'::JSON) AS JSON[])) AS u(elem)
),
parsed AS (
    SELECT
        stock_code,
        volume_unit,
        upper(trim(COALESCE(json_extract_string(broker_json, '$.side'), ''))) AS side,
        COALESCE(
            json_extract_string(broker_json, '$.broker_code'),
            json_extract_string(broker_json, '$.brokerCode'),
            json_extract_string(broker_json, '$.id_firm'),
            json_extract_string(broker_json, '$.IDFirm'),
            json_extract_string(broker_json, '$.idFirm')
        ) AS id_firm_raw,
        COALESCE(
            json_extract_string(broker_json, '$.firm_name'),
            json_extract_string(broker_json, '$.FirmName'),
            json_extract_string(broker_json, '$.firmName')
        ) AS firm_name_raw,
        -- Verified long-form measures (already in lots for `net_lot`).
        TRY_CAST(json_extract(broker_json, '$.net_lot') AS DOUBLE) AS net_lot_raw,
        TRY_CAST(json_extract(broker_json, '$.net_value') AS DOUBLE) AS net_value_raw,
        TRY_CAST(COALESCE(
            json_extract(broker_json, '$.avg_price'),
            json_extract(broker_json, '$.avgPrice')
        ) AS DOUBLE) AS avg_price_raw,
        -- Provisional wide measures (shares or lots, per `volume_unit`).
        TRY_CAST(COALESCE(
            json_extract(broker_json, '$.buy_volume'),
            json_extract(broker_json, '$.BuyVolume'),
            json_extract(broker_json, '$.buyVolume')
        ) AS DOUBLE) AS buy_volume_raw,
        TRY_CAST(COALESCE(
            json_extract(broker_json, '$.buy_value'),
            json_extract(broker_json, '$.BuyValue'),
            json_extract(broker_json, '$.buyValue')
        ) AS DOUBLE) AS buy_value_raw,
        TRY_CAST(COALESCE(
            json_extract(broker_json, '$.buy_avg_price'),
            json_extract(broker_json, '$.BuyAvgPrice'),
            json_extract(broker_json, '$.buyAvgPrice')
        ) AS DOUBLE) AS buy_avg_price_raw,
        TRY_CAST(COALESCE(
            json_extract(broker_json, '$.sell_volume'),
            json_extract(broker_json, '$.SellVolume'),
            json_extract(broker_json, '$.sellVolume')
        ) AS DOUBLE) AS sell_volume_raw,
        TRY_CAST(COALESCE(
            json_extract(broker_json, '$.sell_value'),
            json_extract(broker_json, '$.SellValue'),
            json_extract(broker_json, '$.sellValue')
        ) AS DOUBLE) AS sell_value_raw,
        TRY_CAST(COALESCE(
            json_extract(broker_json, '$.sell_avg_price'),
            json_extract(broker_json, '$.SellAvgPrice'),
            json_extract(broker_json, '$.sellAvgPrice')
        ) AS DOUBLE) AS sell_avg_price_raw
    FROM expanded
),
measured AS (
    SELECT
        stock_code,
        upper(trim(COALESCE(id_firm_raw, ''))) AS id_firm,
        NULLIF(trim(COALESCE(firm_name_raw, '')), '') AS firm_name,
        side,
        -- Long-form measures: `net_lot` is already lots and is used verbatim.
        net_lot_raw,
        net_value_raw,
        avg_price_raw,
        -- Provisional wide measures: shares -> lots unless already lots.
        CASE WHEN volume_unit IN ('lot', 'lots') THEN buy_volume_raw ELSE buy_volume_raw / 100.0 END AS buy_volume_lot,
        buy_value_raw AS buy_value,
        COALESCE(
            buy_avg_price_raw,
            buy_value_raw / NULLIF(CASE WHEN volume_unit IN ('lot', 'lots') THEN buy_volume_raw * 100.0 ELSE buy_volume_raw END, 0)
        ) AS buy_avg_price,
        CASE WHEN volume_unit IN ('lot', 'lots') THEN sell_volume_raw ELSE sell_volume_raw / 100.0 END AS sell_volume_lot,
        sell_value_raw AS sell_value,
        COALESCE(
            sell_avg_price_raw,
            sell_value_raw / NULLIF(CASE WHEN volume_unit IN ('lot', 'lots') THEN sell_volume_raw * 100.0 ELSE sell_volume_raw END, 0)
        ) AS sell_avg_price,
        CASE WHEN volume_unit IN ('lot', 'lots') THEN 'lot' ELSE 'shares' END AS raw_volume_unit
    FROM parsed
),
pivoted AS (
    -- Verified live long-form rows: one row per (broker_code, side).
    SELECT
        stock_code,
        id_firm,
        firm_name,
        CASE WHEN side = 'SELL' THEN 0.0 ELSE COALESCE(net_lot_raw, 0.0) END AS buy_volume_lot,
        CASE WHEN side = 'SELL' THEN 0.0 ELSE COALESCE(net_value_raw, 0.0) END AS buy_value,
        CASE WHEN side = 'SELL' THEN NULL ELSE avg_price_raw END AS buy_avg_price,
        CASE WHEN side = 'SELL' THEN abs(COALESCE(net_lot_raw, 0.0)) ELSE 0.0 END AS sell_volume_lot,
        CASE WHEN side = 'SELL' THEN abs(COALESCE(net_value_raw, 0.0)) ELSE 0.0 END AS sell_value,
        CASE WHEN side = 'SELL' THEN avg_price_raw ELSE NULL END AS sell_avg_price,
        COALESCE(net_lot_raw, 0.0) AS net_volume_lot,
        raw_volume_unit
    FROM measured
    WHERE side IN ('BUY', 'SELL')
      AND id_firm <> ''
    UNION ALL
    -- Provisional wide rows (no `side` key): pre-split buy/sell columns.
    SELECT
        stock_code,
        id_firm,
        firm_name,
        buy_volume_lot,
        buy_value,
        buy_avg_price,
        sell_volume_lot,
        sell_value,
        sell_avg_price,
        COALESCE(buy_volume_lot, 0.0) - COALESCE(sell_volume_lot, 0.0) AS net_volume_lot,
        raw_volume_unit
    FROM measured
    WHERE side = ''
      AND id_firm <> ''
)
SELECT
    stock_code,
    id_firm,
    MAX(firm_name) AS firm_name,
    SUM(COALESCE(buy_volume_lot, 0.0)) AS buy_volume_lot,
    SUM(COALESCE(buy_value, 0.0)) AS buy_value,
    MAX(buy_avg_price) AS buy_avg_price,
    SUM(COALESCE(sell_volume_lot, 0.0)) AS sell_volume_lot,
    SUM(COALESCE(sell_value, 0.0)) AS sell_value,
    MAX(sell_avg_price) AS sell_avg_price,
    SUM(COALESCE(net_volume_lot, 0.0)) AS net_volume_lot,
    MAX(raw_volume_unit) AS raw_volume_unit
FROM pivoted
WHERE stock_code <> ''
  AND id_firm <> ''
GROUP BY stock_code, id_firm;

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
WHERE EXISTS (SELECT 1 FROM stg_s2_brokers)
ON CONFLICT (DateKey) DO UPDATE SET
    FullDate  = excluded.FullDate,
    DayOfWeek = excluded.DayOfWeek,
    Month     = excluded.Month,
    Quarter   = excluded.Quarter,
    Year      = excluded.Year;

-- Dim_Stock ----------------------------------------------------------------

INSERT INTO Dim_Stock (StockKey, StockCode, StockName, ListedShares, TradableShares, IsWatchlist)
SELECT
    surrogate_key(c.stock_code),
    c.stock_code,
    NULL,
    NULL,
    NULL,
    bool_or(w.StockCode IS NOT NULL)
FROM (SELECT DISTINCT stock_code FROM stg_s2_brokers) c
LEFT JOIN cfg_watchlist w ON w.StockCode = c.stock_code
GROUP BY c.stock_code
ON CONFLICT (StockKey) DO UPDATE SET
    StockCode   = excluded.StockCode,
    IsWatchlist = excluded.IsWatchlist;

-- Dim_Broker (dynamic upsert; S4 names are authoritative when present) ------
-- S2 only carries `broker_code`, so a name this payload supplies is always
-- NULL for the verified live path. COALESCE keeps any name S4 already wrote.

INSERT INTO Dim_Broker (BrokerKey, IDFirm, FirmName)
SELECT
    surrogate_key(b.id_firm),
    b.id_firm,
    MAX(b.firm_name)
FROM stg_s2_brokers b
GROUP BY b.id_firm
ON CONFLICT (BrokerKey) DO UPDATE SET
    IDFirm   = excluded.IDFirm,
    FirmName = COALESCE(excluded.FirmName, Dim_Broker.FirmName);

-- Fact_StockBrokerSummary ---------------------------------------------------

INSERT INTO Fact_StockBrokerSummary (
    DateKey, StockKey, BrokerKey, SourceKey,
    BuyVolumeLot, BuyValue, BuyAvgPrice,
    SellVolumeLot, SellValue, SellAvgPrice, NetVolumeLot
)
SELECT
    (SELECT RunDateKey FROM cfg_run),
    surrogate_key(b.stock_code),
    surrogate_key(b.id_firm),
    2,
    b.buy_volume_lot,
    b.buy_value,
    b.buy_avg_price,
    b.sell_volume_lot,
    b.sell_value,
    b.sell_avg_price,
    b.net_volume_lot
FROM stg_s2_brokers b
ON CONFLICT (DateKey, StockKey, BrokerKey, SourceKey) DO UPDATE SET
    BuyVolumeLot  = excluded.BuyVolumeLot,
    BuyValue      = excluded.BuyValue,
    BuyAvgPrice   = excluded.BuyAvgPrice,
    SellVolumeLot = excluded.SellVolumeLot,
    SellValue     = excluded.SellValue,
    SellAvgPrice  = excluded.SellAvgPrice,
    NetVolumeLot  = excluded.NetVolumeLot;
