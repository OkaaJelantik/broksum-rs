export interface RatioValue {
  value: number | null;
  is_infinite_bid: boolean;
  display: string;
}

export type AnomalyLabel =
  | 'VALID_ACCUMULATION'
  | 'POTENTIAL_FAKE_BID'
  | 'POTENTIAL_FAKE_OFFER'
  | 'INCOMPLETE_DATA'
  | 'NEUTRAL';

export interface FreshnessInfo {
  date_key: number | null;
  last_captured_wib: string | null;
  slots_present: number;
  slots_total: number;
  source: string;
}

export interface MetaResponse {
  mode: 'hybrid_3b' | 'fallback_3a' | 'unverified';
  warehouse_ready: boolean;
  latest_trading_date: number | null;
  latest_trading_full_date: string | null;
  watchlist: string[];
  freshness: FreshnessInfo;
}

export interface DateItem {
  date_key: number;
  full_date: string;
  day_of_week: string;
  is_trading_day: boolean;
  has_s1: boolean;
  has_s2: boolean;
  has_s3: boolean;
  has_s4: boolean;
}

export interface DatesResponse {
  dates: DateItem[];
}

export interface WatchlistAnomaly3bItem {
  date_key: number;
  full_date: string | null;
  stock_code: string;
  stock_name: string | null;
  label: AnomalyLabel;
  plain_summary: string;
  bid_offer_ratio_pre_open: RatioValue;
  bid_offer_ratio_mid_day: RatioValue;
  bid_offer_ratio_pre_close: RatioValue;
  bid_dominant_slots: number;
  offer_dominant_slots: number;
  snapshot_slots: number;
  top3_net_buy: number;
  top3_net_sell: number;
  top3_net_diff: number;
  net_foreign_flow: number | null;
  close_price: number | null;
  previous_price: number | null;
  change_pct: number | null;
}

export interface WatchlistMarket3aItem {
  date_key: number;
  full_date: string | null;
  stock_code: string;
  stock_name: string | null;
  close_price: number | null;
  previous_price: number | null;
  change_pct: number | null;
  best_bid_volume_lot: number | null;
  best_offer_volume_lot: number | null;
  bid_offer_pressure_ratio: RatioValue;
  net_foreign_flow: number | null;
  non_regular_volume_lot: number | null;
  market_top_broker_id_firm: string | null;
  market_top_broker_firm_name: string | null;
  market_top_broker_share_pct: number | null;
}

export interface Summary3a {
  bid_dominant_count: number;
  offer_dominant_count: number;
  net_foreign_total: number;
  market_top_broker_id_firm: string | null;
  market_top_broker_share_pct: number | null;
}

export type WatchlistAnomaliesResponse =
  | {
      mode: 'hybrid_3b';
      date_key: number;
      is_trading_day: boolean;
      rows_3b: WatchlistAnomaly3bItem[];
      label_counts: Record<string, number>;
      net_foreign_total: number;
      default_stock: string;
    }
  | {
      mode: 'fallback_3a';
      date_key: number;
      is_trading_day: boolean;
      rows_3a: WatchlistMarket3aItem[];
      summary_3a: Summary3a;
      default_stock: string;
    }
  | {
      mode: 'unverified';
      date_key: number | null;
      is_trading_day: boolean;
      rows: unknown[];
      notice: string;
    };

export interface StockHeader {
  stock_code: string;
  stock_name: string | null;
  is_watchlist: boolean;
  date_key: number;
  full_date: string | null;
  is_trading_day: boolean;
  previous_price: number | null;
  open_price: number | null;
  high_price: number | null;
  low_price: number | null;
  close_price: number | null;
  change: number | null;
  change_pct: number | null;
  foreign_buy_lot: number | null;
  foreign_sell_lot: number | null;
  net_foreign_flow: number | null;
  non_regular_volume_lot: number | null;
}

export interface Overview3bDetail {
  label: AnomalyLabel;
  plain_summary: string;
  bid_offer_ratio_pre_open: RatioValue;
  bid_offer_ratio_mid_day: RatioValue;
  bid_offer_ratio_pre_close: RatioValue;
  bid_dominant_slots: number;
  offer_dominant_slots: number;
  snapshot_slots: number;
  top3_net_buy: number;
  top3_net_sell: number;
  top3_net_diff: number;
}

export interface Overview3aDetail {
  best_bid: number | null;
  best_bid_volume_lot: number | null;
  best_offer: number | null;
  best_offer_volume_lot: number | null;
  bid_offer_pressure_ratio: RatioValue;
  market_top_broker_id_firm: string | null;
  market_top_broker_firm_name: string | null;
  market_top_broker_total_value: number;
  market_broker_count: number;
  market_total_value: number;
  market_top_broker_share_pct: number | null;
}

export type StockOverviewResponse =
  | { mode: 'hybrid_3b'; header: StockHeader; detail_3b: Overview3bDetail | null; detail_3a: Overview3aDetail | null }
  | { mode: 'fallback_3a'; header: StockHeader; detail_3a: Overview3aDetail | null }
  | { mode: 'unverified'; header: StockHeader; notice: string };

export interface OrderbookSlotSummary {
  slot_name: string;
  bid_volume_lot: number;
  offer_volume_lot: number;
  ratio: RatioValue;
  is_bid_dominant: boolean;
  is_offer_dominant: boolean;
}

export interface OrderbookLevelItem {
  price_level: number;
  bid_price: number | null;
  bid_volume_lot: number | null;
  offer_price: number | null;
  offer_volume_lot: number | null;
}

export interface StockOrderbookResponse {
  stock_code: string;
  date_key: number;
  slot: string;
  captured_at_wib: string | null;
  total_levels: number;
  slot_ratios: OrderbookSlotSummary[];
  levels: OrderbookLevelItem[];
}

export interface StockBrokerItem {
  id_firm: string;
  firm_name: string | null;
  display_name: string;
  buy_volume_lot: number;
  buy_value: number;
  buy_avg_price: number | null;
  sell_volume_lot: number;
  sell_value: number;
  sell_avg_price: number | null;
  net_volume_lot: number;
  net_value: number;
  avg_price: number | null;
  avg_vs_close_pct: number | null;
}

export interface StockBrokersResponse {
  stock_code: string;
  date_key: number;
  close_price: number | null;
  total_brokers: number;
  top3_net_buy: number;
  top3_net_sell: number;
  top3_net_diff: number;
  top_buyers: StockBrokerItem[];
  top_sellers: StockBrokerItem[];
  rows: StockBrokerItem[];
}

export interface StockHistoryPoint {
  date_key: number;
  full_date: string;
  close_price: number | null;
  previous_price: number | null;
  net_foreign_flow: number | null;
  top3_net_buy: number | null;
  top3_net_sell: number | null;
  top3_net_diff: number | null;
  label: AnomalyLabel | null;
  bid_offer_pressure_ratio: RatioValue | null;
}

export interface StockHistoryResponse {
  stock_code: string;
  mode: string;
  points: StockHistoryPoint[];
}

export interface MarketStockItem {
  stock_code: string;
  stock_name: string | null;
  is_watchlist: boolean;
  close_price: number | null;
  previous_price: number | null;
  change_pct: number | null;
  best_bid: number | null;
  best_offer: number | null;
  bid_offer_pressure_ratio: RatioValue;
  net_foreign_flow: number | null;
  non_regular_volume_lot: number | null;
}

export interface ForeignMoverItem {
  stock_code: string;
  stock_name: string | null;
  net_foreign_flow: number;
  close_price: number | null;
  change_pct: number | null;
}

export interface MarketStocksResponse {
  date_key: number;
  is_trading_day: boolean;
  total: number;
  page: number;
  page_size: number;
  top_foreign_buy: ForeignMoverItem[];
  top_foreign_sell: ForeignMoverItem[];
  rows: MarketStockItem[];
}

export interface MarketBrokerItem {
  id_firm: string;
  firm_name: string | null;
  display_name: string;
  total_volume_lot: number;
  total_value: number;
  total_frequency: number;
  market_share_pct: number;
}

export interface MarketBrokersResponse {
  date_key: number;
  is_trading_day: boolean;
  market_total_value: number;
  market_total_volume_lot: number;
  market_total_frequency: number;
  market_broker_count: number;
  top1_share_pct: number;
  top5_share_pct: number;
  top10_share_pct: number;
  rows: MarketBrokerItem[];
}

export interface HealthWarehouseResponse {
  warehouse_ready: boolean;
  db_path: string;
  db_size_bytes: number;
  pipeline: {
    mode: string;
    verified_at_wib: string | null;
    orderbook_depth_levels: number | null;
    s1_status: number | null;
    s2_status: number | null;
    reason: string | null;
  };
  quota: {
    month_key: string;
    used_hits: number;
    operational_cap: number;
    free_tier_ceiling: number;
    remaining_hits: number;
    pct_used: number;
    estimated_trading_days_left: number;
    hits_per_trading_day: number;
  };
  table_counts: Array<{ table_name: string; category: string; row_count: number }>;
  slot_matrix: Array<{
    date_key: number;
    full_date: string;
    day_of_week: string;
    is_trading_day: boolean;
    pre_open: string;
    mid_day: string;
    pre_close: string;
    eod_broksum: string;
    eod_idx: string;
    source: string;
  }>;
}
