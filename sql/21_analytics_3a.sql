-- ============================================================================
-- broksum-rs — sql/21_analytics_3a.sql
-- Fallback Mode (3A) analytics: Pure IDX correlation.
--
-- Creates (idempotent `CREATE OR REPLACE`):
--   vw_daily_market_3a   one row per stock per trading date, combining
--                        per-stock daily pressure from S3
--                        (`Fact_StockDailySummary`, SourceKey 3) with
--                        market-wide broker turnover concentration from S4
--                        (`Fact_MarketBrokerSummary`, SourceKey 4).
--
-- This view exists for Option 3A deployments: `api.co.id` is denied/unusable,
-- so `Fact_OrderbookSnapshot` (S1) and `Fact_StockBrokerSummary` (S2) are
-- EMPTY. Nothing here reads those two tables, therefore 3A analytics keep
-- working with only IDX public data, and a `recordsTotal: 0` day (which produces
-- no fact rows at all) simply yields no rows instead of an error.
--
-- ---------------------------------------------------------------------------
-- COLUMNS
-- ---------------------------------------------------------------------------
--   DateKey, FullDate, StockCode, StockName, IsWatchlist
--   PreviousPrice, ClosePrice, BestBid, BestBidVolumeLot, BestOffer,
--   BestOfferVolumeLot
--   BidOfferPressureRatio   top-of-book imbalance, zero-safe:
--                           offer volume = 0 AND bid volume > 0 -> 999999.0
--                           offer volume = 0 AND bid volume = 0 -> NULL
--                           otherwise bid volume / offer volume
--   NetForeignFlow          ForeignBuyLot - ForeignSellLot
--   NonRegularVolumeLot
--   MarketTopBrokerIDFirm / MarketTopBrokerFirmName / MarketTopBrokerTotalValue
--                           the S4 broker with the largest TotalValue that day
--   MarketBrokerCount       S4 broker rows that day
--   MarketTotalValue        SUM(TotalValue) over all S4 brokers that day (0 when
--                           no S4 payload exists for the date)
--   MarketTopBrokerSharePct 100 * MarketTopBrokerTotalValue / MarketTotalValue
--                           (NULL when the market total is 0/absent)
--
-- The market-wide columns repeat on every stock row of the same date: the view
-- is deliberately denormalised so one query produces the whole "per-stock
-- pressure + market context" table.
--
-- S3/S4 each have exactly one producer in this warehouse, so no SourceKey filter
-- is applied (see the note in sql/20_analytics_3b.sql).
-- ============================================================================

CREATE OR REPLACE VIEW vw_daily_market_3a AS
WITH stock_daily AS (
    -- S3 grain is (DateKey, StockKey, SourceKey); one row per stock-date. The
    -- aggregates keep the view well-defined if a future load ever yields more
    -- than one row for the pair.
    SELECT
        f.DateKey,
        f.StockKey,
        MAX(f.PreviousPrice)      AS PreviousPrice,
        MAX(f.ClosePrice)         AS ClosePrice,
        MAX(f.BestBid)            AS BestBid,
        MAX(f.BestBidVolumeLot)   AS BestBidVolumeLot,
        MAX(f.BestOffer)          AS BestOffer,
        MAX(f.BestOfferVolumeLot) AS BestOfferVolumeLot,
        MAX(COALESCE(f.ForeignBuyLot, 0) - COALESCE(f.ForeignSellLot, 0)) AS NetForeignFlow,
        MAX(f.NonRegularVolumeLot) AS NonRegularVolumeLot
    FROM Fact_StockDailySummary f
    GROUP BY f.DateKey, f.StockKey
),
market_brokers AS (
    -- S4 grain is (DateKey, BrokerKey, SourceKey); rank the brokers of each
    -- date by turnover so the top broker and the market total are available
    -- once per date. `BrokerKey` breaks ties deterministically.
    SELECT
        m.DateKey,
        m.BrokerKey,
        COALESCE(m.TotalValue, 0) AS TotalValue,
        ROW_NUMBER() OVER (
            PARTITION BY m.DateKey
            ORDER BY COALESCE(m.TotalValue, 0) DESC, m.BrokerKey
        ) AS BrokerRank,
        COUNT(*) OVER (PARTITION BY m.DateKey) AS MarketBrokerCount,
        SUM(COALESCE(m.TotalValue, 0)) OVER (PARTITION BY m.DateKey) AS MarketTotalValue
    FROM Fact_MarketBrokerSummary m
),
market_top AS (
    SELECT
        DateKey,
        BrokerKey AS TopBrokerKey,
        MarketBrokerCount,
        MarketTotalValue,
        TotalValue AS MarketTopBrokerTotalValue,
        CASE
            WHEN MarketTotalValue > 0
                THEN 100.0 * TotalValue / MarketTotalValue
            ELSE NULL
        END AS MarketTopBrokerSharePct
    FROM market_brokers
    WHERE BrokerRank = 1
)
SELECT
    d.DateKey,
    d.FullDate,
    s.StockCode,
    s.StockName,
    COALESCE(s.IsWatchlist, FALSE) AS IsWatchlist,
    sd.PreviousPrice,
    sd.ClosePrice,
    sd.BestBid,
    sd.BestBidVolumeLot,
    sd.BestOffer,
    sd.BestOfferVolumeLot,
    -- Zero-safe top-of-book pressure (same 999999.0 sentinel as the 3B ratios).
    CASE
        WHEN COALESCE(sd.BestOfferVolumeLot, 0) = 0
             AND COALESCE(sd.BestBidVolumeLot, 0) > 0 THEN 999999.0
        WHEN COALESCE(sd.BestOfferVolumeLot, 0) = 0 THEN NULL
        ELSE sd.BestBidVolumeLot / sd.BestOfferVolumeLot
    END AS BidOfferPressureRatio,
    sd.NetForeignFlow,
    sd.NonRegularVolumeLot,
    b.IDFirm   AS MarketTopBrokerIDFirm,
    b.FirmName AS MarketTopBrokerFirmName,
    COALESCE(mt.MarketTopBrokerTotalValue, 0) AS MarketTopBrokerTotalValue,
    COALESCE(mt.MarketBrokerCount, 0)         AS MarketBrokerCount,
    COALESCE(mt.MarketTotalValue, 0)          AS MarketTotalValue,
    mt.MarketTopBrokerSharePct
FROM stock_daily sd
JOIN Dim_Date  d ON d.DateKey = sd.DateKey
JOIN Dim_Stock s ON s.StockKey = sd.StockKey
LEFT JOIN market_top mt ON mt.DateKey = sd.DateKey
LEFT JOIN Dim_Broker b  ON b.BrokerKey = mt.TopBrokerKey;
