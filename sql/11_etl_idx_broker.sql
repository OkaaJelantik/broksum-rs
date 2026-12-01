-- ============================================================================
-- broksum-rs — sql/11_etl_idx_broker.sql
-- S4 (IDX_Public/GetBrokerSummary) -> Dim_Date, Dim_Broker,
--                                   Fact_MarketBrokerSummary
--
-- Inputs (temp objects created by `src/warehouse.rs`):
--   stage_s4_raw(filename, draw, recordsTotal, recordsFiltered, data JSON)
--   cfg_run(RunDateKey INTEGER, RunDate DATE)
--
-- S4 rows are {No, IDBrokerSummary, Date, IDFirm, FirmName, Volume, Value,
-- Frequency}; Volume is SHARES so Lot = Volume / 100.0 (RawVolumeUnit =
-- 'shares') and TotalFrequency comes straight from `Frequency`.
-- Dim_Broker is populated dynamically here — there is no static broker seed.
--
-- recordsTotal = 0 (non-trading day): IsTradingDay = FALSE and ZERO synthetic
-- fact rows, without deleting previously loaded history.
--
-- SourceKey 4 = Dim_Source(IDX_Public, GetBrokerSummary).
-- ============================================================================

CREATE OR REPLACE TEMP TABLE stg_s4_meta AS
SELECT COALESCE(MAX(CAST(recordsTotal AS BIGINT)), 0) AS records_total
FROM stage_s4_raw;

CREATE OR REPLACE TEMP TABLE stg_s4_brokers AS
WITH flattened AS (
    SELECT elem AS row_json
    FROM stage_s4_raw s,
         UNNEST(CAST(json_extract(s.data, '$[*]') AS JSON[])) AS u(elem)
)
SELECT
    upper(trim(json_extract_string(row_json, '$.IDFirm'))) AS id_firm,
    NULLIF(trim(json_extract_string(row_json, '$.FirmName')), '') AS firm_name,
    TRY_CAST(json_extract(row_json, '$.Volume') AS DOUBLE) AS volume_shares,
    TRY_CAST(json_extract(row_json, '$.Value') AS DOUBLE) AS value_rupiah,
    TRY_CAST(json_extract(row_json, '$.Frequency') AS DOUBLE) AS frequency
FROM flattened
WHERE upper(trim(json_extract_string(row_json, '$.IDFirm'))) <> '';

-- Dim_Date ------------------------------------------------------------------

INSERT INTO Dim_Date (DateKey, FullDate, DayOfWeek, IsTradingDay, Month, Quarter, Year)
SELECT
    r.RunDateKey,
    r.RunDate,
    strftime(r.RunDate, '%A'),
    (
        (SELECT m.records_total FROM stg_s4_meta m) > 0
        OR (SELECT COUNT(*) FROM stg_s4_brokers) > 0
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

-- Dim_Broker (automatic upsert / rename detection) ---------------------------

INSERT INTO Dim_Broker (BrokerKey, IDFirm, FirmName)
SELECT
    surrogate_key(s.id_firm),
    s.id_firm,
    MAX(s.firm_name)
FROM stg_s4_brokers s
GROUP BY s.id_firm
ON CONFLICT (BrokerKey) DO UPDATE SET
    IDFirm   = excluded.IDFirm,
    FirmName = COALESCE(excluded.FirmName, Dim_Broker.FirmName);

-- Fact_MarketBrokerSummary ---------------------------------------------------

INSERT INTO Fact_MarketBrokerSummary (
    DateKey, BrokerKey, SourceKey, TotalVolumeLot, TotalValue, TotalFrequency, RawVolumeUnit
)
SELECT
    r.RunDateKey,
    surrogate_key(s.id_firm),
    4,
    s.volume_shares / 100.0,
    s.value_rupiah,
    CAST(COALESCE(s.frequency, 0.0) AS BIGINT),
    'shares'
FROM stg_s4_brokers s
CROSS JOIN cfg_run r
ON CONFLICT (DateKey, BrokerKey, SourceKey) DO UPDATE SET
    TotalVolumeLot = excluded.TotalVolumeLot,
    TotalValue     = excluded.TotalValue,
    TotalFrequency = excluded.TotalFrequency,
    RawVolumeUnit  = excluded.RawVolumeUnit;
