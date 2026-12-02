import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { StockBrokersResponse, StockOrderbookResponse, StockOverviewResponse } from '../api/types';
import { BrokerAnalysisPanel } from '../components/stock/BrokerAnalysisPanel';
import { DepthLadderTable } from '../components/stock/DepthLadderTable';
import { OrderbookRatioChart } from '../components/stock/OrderbookRatioChart';

describe('extracted stock components', () => {
  it('renders sentinel infinite bid ratio cleanly without raw 999999', () => {
    const overview: Extract<StockOverviewResponse, { mode: 'hybrid_3b' }> = {
      mode: 'hybrid_3b',
      header: {
        stock_code: 'BBCA',
        stock_name: 'Bank Central Asia Tbk',
        date_key: 20261201,
        full_date: '2026-12-01',
        is_trading_day: true,
        is_watchlist: true,
        close_price: 9450,
        previous_price: 9550,
        open_price: 9500,
        high_price: 9600,
        low_price: 9400,
        change: -100,
        change_pct: -1.05,
        foreign_buy_lot: 10000,
        foreign_sell_lot: 35000,
        net_foreign_flow: -25000,
        non_regular_volume_lot: 1200,
      },
      detail_3b: {
        label: 'POTENTIAL_FAKE_BID',
        plain_summary: 'Indikasi potensi fake bid.',
        bid_offer_ratio_pre_open: { value: null, is_infinite_bid: true, display: '∞ (Offer 0)' },
        bid_offer_ratio_mid_day: { value: 2.3, is_infinite_bid: false, display: '2.30x' },
        bid_offer_ratio_pre_close: { value: 1.15, is_infinite_bid: false, display: '1.15x' },
        bid_dominant_slots: 2,
        offer_dominant_slots: 0,
        snapshot_slots: 3,
        top3_net_buy: 12000,
        top3_net_sell: 45000,
        top3_net_diff: -33000,
      },
      detail_3a: null,
    };

    render(<OrderbookRatioChart overview={overview} />);
    expect(screen.getByText('∞ (Offer 0)')).toBeInTheDocument();
    expect(screen.queryByText(/999999/)).not.toBeInTheDocument();
  });

  it('renders DepthLadderTable levels and empty state', () => {
    const { rerender } = render(<DepthLadderTable orderbook={null} />);
    expect(screen.getByText(/Tidak ada snapshot orderbook pada slot ini/i)).toBeInTheDocument();

    const populated: StockOrderbookResponse = {
      stock_code: 'BBCA',
      date_key: 20261201,
      slot: 'PRE_CLOSE',
      captured_at_wib: '2026-12-01T15:55:00+07:00',
      total_levels: 48,
      slot_ratios: [],
      levels: [
        {
          price_level: 1,
          bid_price: 9450,
          bid_volume_lot: 1200,
          offer_price: 9475,
          offer_volume_lot: 800,
        },
      ],
    };
    rerender(<DepthLadderTable orderbook={populated} />);
    expect(screen.getByText('9.450')).toBeInTheDocument();
    expect(screen.getByText(/Menampilkan 1 dari 48 level/i)).toBeInTheDocument();
  });

  it('renders BrokerAnalysisPanel with FirmName NULL falling back to IDFirm', () => {
    const brokers: StockBrokersResponse = {
      stock_code: 'BBCA',
      date_key: 20261201,
      close_price: 9450,
      total_brokers: 2,
      top3_net_buy: 5000,
      top3_net_sell: 1000,
      top3_net_diff: 4000,
      top_buyers: [
        {
          id_firm: 'ZZ',
          firm_name: null,
          display_name: 'ZZ',
          buy_volume_lot: 5000,
          buy_value: 4_725_000_000,
          buy_avg_price: 9450,
          sell_volume_lot: 0,
          sell_value: 0,
          sell_avg_price: null,
          net_volume_lot: 5000,
          net_value: 4_725_000_000,
          avg_price: 9450,
          avg_vs_close_pct: 0,
        },
      ],
      top_sellers: [],
      rows: [
        {
          id_firm: 'ZZ',
          firm_name: null,
          display_name: 'ZZ',
          buy_volume_lot: 5000,
          buy_value: 4_725_000_000,
          buy_avg_price: 9450,
          sell_volume_lot: 0,
          sell_value: 0,
          sell_avg_price: null,
          net_volume_lot: 5000,
          net_value: 4_725_000_000,
          avg_price: 9450,
          avg_vs_close_pct: 0,
        },
      ],
    };

    render(
      <BrokerAnalysisPanel
        brokers={brokers}
        brokerUnit="net_lot"
        onChangeUnit={vi.fn()}
        top3NetBuy={5000}
        top3NetSell={1000}
        top3NetDiff={4000}
      />
    );
    expect(screen.getAllByText('ZZ').length).toBeGreaterThanOrEqual(2);
    expect(screen.queryByText(/\bnull\b/i)).not.toBeInTheDocument();
  });
});
