-- ============================================================================
-- broksum-rs — sql/20_analytics_3b.sql
-- Hybrid Mode (3B) anomaly analytics over the Star Schema.
--
-- Creates (both `CREATE OR REPLACE`, so re-running is idempotent):
--   vw_orderbook_ratio_3b   per (DateKey, StockKey, intraday TimeSlot) top-5
--                           bid/offer imbalance, i.e. the raw `BidOfferRatio`
--                           computation of design.md Decision 6.
--   vw_daily_anomaly_3b     one row per watchlist stock per trading date with
--                           the per-slot ratios rolled up, Top-3 broker net-flow
--                           concentration, foreign flow, prices and the final
--                           deterministic `Label`.
--
-- Inputs: the persistent Star Schema only (no temp `stage_*`/`cfg_*` objects),
-- so these views can be queried at any time by `broksum-rs analyze`.
--
-- ---------------------------------------------------------------------------
-- GRAIN & DATA RETENTION
-- ---------------------------------------------------------------------------
-- `vw_daily_anomaly_3b` is built from `Dim_Date x Dim_Stock (IsWatchlist)` and
-- LEFT-JOINs the fact roll-ups, so a watchlist stock-date is RETAINED even when
-- S1 (orderbook) or S2 (broker summary) rows are missing; those rows surface as
-- `Label = 'INCOMPLETE_DATA'` instead of disappearing.
-- `Dim_Date` rows explicitly marked `IsTradingDay = FALSE` (holiday / IDX
-- `recordsTotal: 0`) are excluded because no facts can exist for them.
--
-- ---------------------------------------------------------------------------
-- THRESHOLDS (design.md Decision 6 — exact, do not drift)
-- ---------------------------------------------------------------------------
-- BidOfferRatio (per snapshot) = SUM(BidVolumeLot) / SUM(OfferVolumeLot) over
-- `PriceLevel <= 5`, with
--   offer volume = 0 AND bid volume > 0  ->  999999.0  (no division by zero)
--   offer volume = 0 AND bid volume = 0  ->  NULL
--   BidOfferRatio >= 2.0  -> bid-dominant snapshot
--   BidOfferRatio <= 0.5  -> offer-dominant snapshot
-- Top-3 concentration (S2 `Fact_StockBrokerSummary`):
--   Top3NetBuy  = SUM(NetVolumeLot) of the 3 largest positive net buyers
--   Top3NetSell = SUM(ABS(NetVolumeLot)) of the 3 largest net sellers
-- Label precedence (first match wins):
--   1. INCOMPLETE_DATA         SnapshotSlots < 3  OR  no S2 rows for the stock-date
--   2. VALID_ACCUMULATION      BidDominantSlots >= 2 AND Top3NetBuy > Top3NetSell
--                              AND ClosePrice >= PreviousPrice
--   3. POTENTIAL_FAKE_BID      BidDominantSlots >= 1 AND
--                              (Top3NetSell > Top3NetBuy OR ClosePrice < PreviousPrice)
--   4. POTENTIAL_FAKE_OFFER    OfferDominantSlots >= 1 AND Top3NetBuy > Top3NetSell
--   5. NEUTRAL                 complete data matching none of the above
-- A missing `PreviousPrice`/`ClosePrice` makes the price comparisons NULL (not
-- true), so such a row can only fall through to a later rule — never to
-- VALID_ACCUMULATION by accident.
--
-- `Fact_OrderbookSnapshot` (SourceKey 1) / `Fact_StockBrokerSummary`
-- (SourceKey 2) / `Fact_StockDailySummary` (SourceKey 3) each have exactly one
-- producer in this warehouse, so the facts are aggregated without a SourceKey
-- filter (the UNIQUE grains include SourceKey; a future second source would
-- need an explicit filter here).
-- ============================================================================

-- ---------------------------------------------------------------------------
-- vw_orderbook_ratio_3b — the per-snapshot BidOfferRatio computation
-- ---------------------------------------------------------------------------

CREATE OR REPLACE VIEW vw_orderbook_ratio_3b AS
WITH snapshot_levels AS (
    -- Top-5 price levels only (`PriceLevel <= 5`); the three intraday slots
    -- (1=PRE_OPEN, 2=MID_DAY, 3=PRE_CLOSE) — EOD (4) is not an intraday
    -- imbalance snapshot.
    SELECT
        f.DateKey,
        f.StockKey,
        f.TimeSlotKey,
        SUM(COALESCE(f.BidVolumeLot, 0))   AS BidVolumeLot,
        SUM(COALESCE(f.OfferVolumeLot, 0)) AS OfferVolumeLot
    FROM Fact_OrderbookSnapshot f
    WHERE f.PriceLevel <= 5
      AND f.TimeSlotKey IN (1, 2, 3)
    GROUP BY f.DateKey, f.StockKey, f.TimeSlotKey
),
snapshot_ratios AS (
    SELECT
        DateKey,
        StockKey,
        TimeSlotKey,
        BidVolumeLot,
        OfferVolumeLot,
        CASE
            WHEN OfferVolumeLot = 0 AND BidVolumeLot > 0 THEN 999999.0
            WHEN OfferVolumeLot = 0 THEN NULL
            ELSE BidVolumeLot / OfferVolumeLot
        END AS BidOfferRatio
    FROM snapshot_levels
)
SELECT
    r.DateKey,
    d.FullDate,
    r.StockKey,
    s.StockCode,
    s.StockName,
    r.TimeSlotKey,
    t.SlotName,
    r.BidVolumeLot,
    r.OfferVolumeLot,
    r.BidOfferRatio,
    (r.BidOfferRatio >= 2.0) AS IsBidDominant,
    (r.BidOfferRatio <= 0.5) AS IsOfferDominant
FROM snapshot_ratios r
JOIN Dim_Date     d ON d.DateKey = r.DateKey
JOIN Dim_Stock    s ON s.StockKey = r.StockKey
JOIN Dim_TimeSlot t ON t.TimeSlotKey = r.TimeSlotKey
WHERE COALESCE(s.IsWatchlist, FALSE);

-- ---------------------------------------------------------------------------
-- vw_daily_anomaly_3b — one row per watchlist stock per trading date
-- ---------------------------------------------------------------------------

CREATE OR REPLACE VIEW vw_daily_anomaly_3b AS
WITH base AS (
    -- The retention grain: every watchlist stock x every known trading date,
    -- regardless of whether any S1/S2/S3 payload exists for that pair.
    SELECT
        d.DateKey,
        d.FullDate,
        s.StockKey,
        s.StockCode,
        s.StockName
    FROM Dim_Date d
    CROSS JOIN Dim_Stock s
    WHERE COALESCE(s.IsWatchlist, FALSE)
      AND d.IsTradingDay IS DISTINCT FROM FALSE
),
snapshot_rollup AS (
    SELECT
        DateKey,
        StockKey,
        COUNT(DISTINCT TimeSlotKey) AS SnapshotSlots,
        COUNT(DISTINCT CASE WHEN IsBidDominant THEN TimeSlotKey END)   AS BidDominantSlots,
        COUNT(DISTINCT CASE WHEN IsOfferDominant THEN TimeSlotKey END) AS OfferDominantSlots,
        MAX(CASE WHEN SlotName = 'PRE_OPEN'  THEN BidOfferRatio END)   AS BidOfferRatioPreOpen,
        MAX(CASE WHEN SlotName = 'MID_DAY'   THEN BidOfferRatio END)   AS BidOfferRatioMidDay,
        MAX(CASE WHEN SlotName = 'PRE_CLOSE' THEN BidOfferRatio END)   AS BidOfferRatioPreClose
    FROM vw_orderbook_ratio_3b
    GROUP BY DateKey, StockKey
),
broker_ranks AS (
    -- Rank the positive net buyers (largest first) and the net sellers (most
    -- negative first) inside each stock-date. `BrokerKey` breaks ties
    -- deterministically so a re-run always produces the same Top-3 sets.
    SELECT
        DateKey,
        StockKey,
        NetVolumeLot,
        CASE WHEN NetVolumeLot > 0 THEN
            ROW_NUMBER() OVER (
                PARTITION BY DateKey, StockKey
                ORDER BY NetVolumeLot DESC, BrokerKey
            )
        END AS BuyRank,
        CASE WHEN NetVolumeLot < 0 THEN
            ROW_NUMBER() OVER (
                PARTITION BY DateKey, StockKey
                ORDER BY NetVolumeLot ASC, BrokerKey
            )
        END AS SellRank
    FROM Fact_StockBrokerSummary
    WHERE NetVolumeLot IS NOT NULL
),
broker_rollup AS (
    SELECT
        DateKey,
        StockKey,
        COUNT(*) AS BrokerRows,
        COALESCE(SUM(CASE WHEN BuyRank <= 3 THEN NetVolumeLot END), 0)     AS Top3NetBuy,
        COALESCE(SUM(CASE WHEN SellRank <= 3 THEN ABS(NetVolumeLot) END), 0) AS Top3NetSell
    FROM broker_ranks
    GROUP BY DateKey, StockKey
),
daily_rollup AS (
    SELECT
        DateKey,
        StockKey,
        MAX(PreviousPrice) AS PreviousPrice,
        MAX(ClosePrice)    AS ClosePrice,
        MAX(COALESCE(ForeignBuyLot, 0) - COALESCE(ForeignSellLot, 0)) AS NetForeignFlow
    FROM Fact_StockDailySummary
    GROUP BY DateKey, StockKey
),
enriched AS (
    SELECT
        b.DateKey,
        b.FullDate,
        b.StockCode,
        b.StockName,
        sr.BidOfferRatioPreOpen,
        sr.BidOfferRatioMidDay,
        sr.BidOfferRatioPreClose,
        COALESCE(sr.BidDominantSlots, 0)   AS BidDominantSlots,
        COALESCE(sr.OfferDominantSlots, 0) AS OfferDominantSlots,
        COALESCE(sr.SnapshotSlots, 0)      AS SnapshotSlots,
        COALESCE(br.Top3NetBuy, 0)         AS Top3NetBuy,
        COALESCE(br.Top3NetSell, 0)        AS Top3NetSell,
        COALESCE(br.BrokerRows, 0)         AS BrokerRows,
        dr.NetForeignFlow,
        dr.ClosePrice,
        dr.PreviousPrice
    FROM base b
    LEFT JOIN snapshot_rollup sr ON sr.DateKey = b.DateKey AND sr.StockKey = b.StockKey
    LEFT JOIN broker_rollup   br ON br.DateKey = b.DateKey AND br.StockKey = b.StockKey
    LEFT JOIN daily_rollup    dr ON dr.DateKey = b.DateKey AND dr.StockKey = b.StockKey
)
SELECT
    DateKey,
    FullDate,
    StockCode,
    StockName,
    BidOfferRatioPreOpen,
    BidOfferRatioMidDay,
    BidOfferRatioPreClose,
    BidDominantSlots,
    OfferDominantSlots,
    SnapshotSlots,
    Top3NetBuy,
    Top3NetSell,
    BrokerRows,
    NetForeignFlow,
    ClosePrice,
    PreviousPrice,
    -- Deterministic precedence, design.md Decision 6 (first match wins).
    CASE
        WHEN SnapshotSlots < 3 OR BrokerRows = 0
            THEN 'INCOMPLETE_DATA'
        WHEN BidDominantSlots >= 2
             AND Top3NetBuy > Top3NetSell
             AND ClosePrice >= PreviousPrice
            THEN 'VALID_ACCUMULATION'
        WHEN BidDominantSlots >= 1
             AND (Top3NetSell > Top3NetBuy OR ClosePrice < PreviousPrice)
            THEN 'POTENTIAL_FAKE_BID'
        WHEN OfferDominantSlots >= 1
             AND Top3NetBuy > Top3NetSell
            THEN 'POTENTIAL_FAKE_OFFER'
        ELSE 'NEUTRAL'
    END AS Label
FROM enriched;
