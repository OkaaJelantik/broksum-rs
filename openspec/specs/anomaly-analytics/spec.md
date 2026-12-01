# anomaly-analytics Specification

## Purpose
Provides analytical SQL views and queries over the Star Schema to correlate intraday orderbook imbalance with EOD broker execution and foreign flow, classifying daily stock anomalies in Hybrid Mode (3B) and market-wide broker pressure in Fallback Mode (3A).

## Requirements

### Requirement: Orderbook imbalance and broker net-flow calculation
The system SHALL compute per-snapshot `BidOfferRatio` over the top 5 bid/offer price levels from `Fact_OrderbookSnapshot`, Top-3 Buyer Net Buy vs. Top-3 Seller Net Sell concentration from `Fact_StockBrokerSummary`, and `NetForeignFlow` (`ForeignBuyLot - ForeignSellLot`) from `Fact_StockDailySummary`.

#### Scenario: Bid-dominant and offer-dominant snapshot evaluation
- **WHEN** a stock snapshot has top-5 total bid volume at least 2.0× top-5 total offer volume
- **THEN** the analytical view flags that snapshot as bid-dominant (`BidOfferRatio >= 2.0`); when `<= 0.5`, it flags the snapshot as offer-dominant; when total offer volume is zero, division-by-zero is avoided safely

### Requirement: Hybrid Mode (3B) daily anomaly classification
The system SHALL join `Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, and `Fact_StockDailySummary` via `Dim_Date` and `Dim_Stock` to assign a deterministic daily classification label (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, or `NEUTRAL`) for every watchlist stock.

#### Scenario: Valid accumulation classification
- **WHEN** a watchlist stock has all 3 intraday snapshots (`PRE_OPEN`, `MID_DAY`, `PRE_CLOSE`) plus EOD broker summary, is bid-dominant in at least 2 of 3 snapshots, AND EOD broker summary shows concentrated net-buy accumulation
- **THEN** the analytical query labels the stock-date as `VALID_ACCUMULATION`

#### Scenario: Potential fake bid classification
- **WHEN** a watchlist stock has complete snapshots, is bid-dominant in intraday snapshots, AND EOD broker summary shows concentrated net-sell distribution OR closing price weakens relative to prior close
- **THEN** the analytical query labels the stock-date as `POTENTIAL_FAKE_BID`

#### Scenario: Potential fake offer classification
- **WHEN** a watchlist stock has complete snapshots, is offer-dominant in intraday snapshots, AND EOD broker summary shows strong net-buy accumulation
- **THEN** the analytical query labels the stock-date as `POTENTIAL_FAKE_OFFER`

#### Scenario: Incomplete data retention
- **WHEN** one or more crucial intraday snapshots (`PRE_OPEN`, `MID_DAY`, `PRE_CLOSE`) or the EOD broker summary is missing for a watchlist stock on a trading day
- **THEN** the analytical query retains the stock-date record with label `INCOMPLETE_DATA` rather than discarding it

### Requirement: Fallback Mode (3A) market-wide correlation view
The system SHALL provide a fallback analytical SQL view operating exclusively on `Fact_StockDailySummary` (`S3`) and `Fact_MarketBrokerSummary` (`S4`) joined through `Dim_Date` and `Dim_Stock` so Option 3A deployments still deliver actionable daily insights.

#### Scenario: Pure IDX fallback analytical query
- **WHEN** the pipeline operates in `fallback_3a` mode (with empty `S1` and `S2` fact tables)
- **THEN** the Option 3A analytical view returns daily per-stock best bid/offer pressure (`BestBidVolumeLot` vs. `BestOfferVolumeLot`) and `NetForeignFlow` alongside market-wide top broker turnover concentration from `Fact_MarketBrokerSummary`
