import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { api } from '../api/client';
import type {
  MarketBrokersResponse,
  MarketStockItem,
  MarketStocksResponse,
  StockHistoryResponse,
} from '../api/types';
import { EmptyWarehouseState, HolidayEmptyState } from '../components/EmptyStates';
import { useOlap } from '../context/OlapContext';
import {
  fmtBrokerName,
  fmtCompactRp,
  fmtDateKeyShort,
  fmtDecimal,
  fmtInt,
  fmtPct,
  fmtSignedInt,
} from '../utils/format';

export function MarketExplorerPage() {
  const { meta, selectedDate, rangeDays, loadingMeta } = useOlap();
  const navigate = useNavigate();

  const [tab, setTab] = useState<'stocks' | 'brokers'>('stocks');
  const [search, setSearch] = useState('');
  const [filter, setFilter] = useState<'all' | 'watchlist' | 'foreign_inflow' | 'high_non_regular'>('all');
  const [sort, setSort] = useState('net_foreign');
  const [dir, setDir] = useState<'asc' | 'desc'>('desc');
  const [page, setPage] = useState(1);

  const [stocksData, setStocksData] = useState<MarketStocksResponse | null>(null);
  const [brokersData, setBrokersData] = useState<MarketBrokersResponse | null>(null);
  const [brokerSort, setBrokerSort] = useState<'value' | 'volume' | 'frequency'>('value');
  const [drawerStock, setDrawerStock] = useState<MarketStockItem | null>(null);
  const [drawerHistory, setDrawerHistory] = useState<StockHistoryResponse | null>(null);

  useEffect(() => {
    setPage(1);
  }, [search, filter, selectedDate]);

  useEffect(() => {
    if (!meta?.warehouse_ready || !selectedDate) return;
    let active = true;
    const t = setTimeout(() => {
      if (tab === 'stocks') {
        api
          .getMarketStocks({
            date: selectedDate,
            q: search,
            filter,
            sort,
            dir,
            page,
            page_size: 50,
          })
          .then((res) => {
            if (active) setStocksData(res);
          })
          .catch(() => {
            if (active) setStocksData(null);
          });
      } else {
        api
          .getMarketBrokers({
            date: selectedDate,
            q: search,
            sort: brokerSort,
            dir: 'desc',
          })
          .then((res) => {
            if (active) setBrokersData(res);
          })
          .catch(() => {
            if (active) setBrokersData(null);
          });
      }
    }, 100);
    return () => {
      active = false;
      clearTimeout(t);
    };
  }, [meta?.warehouse_ready, selectedDate, tab, search, filter, sort, dir, page, brokerSort]);

  useEffect(() => {
    if (!drawerStock || !selectedDate) {
      setDrawerHistory(null);
      return;
    }
    let active = true;
    api
      .getStockHistory(drawerStock.stock_code, selectedDate, rangeDays)
      .then((res) => {
        if (active) setDrawerHistory(res);
      })
      .catch(() => {
        if (active) setDrawerHistory(null);
      });
    return () => {
      active = false;
    };
  }, [drawerStock, selectedDate, rangeDays]);

  if (loadingMeta) {
    return (
      <div className="p-8 text-sm" style={{ color: 'var(--text-muted)' }}>
        Memuat Market Explorer...
      </div>
    );
  }
  if (meta && !meta.warehouse_ready) {
    return <EmptyWarehouseState />;
  }

  const isHoliday =
    (tab === 'stocks' && stocksData && !stocksData.is_trading_day) ||
    (tab === 'brokers' && brokersData && !brokersData.is_trading_day);

  const toggleSort = (col: string) => {
    if (sort === col) {
      setDir((d) => (d === 'desc' ? 'asc' : 'desc'));
    } else {
      setSort(col);
      setDir('desc');
    }
  };

  return (
    <main className="p-5 space-y-4 max-w-[1440px] mx-auto">
      {/* Segmented Tab + Search */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div
          className="flex p-[3px] rounded-[8px]"
          style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
        >
          <button
            type="button"
            onClick={() => setTab('stocks')}
            className="px-4 py-1.5 rounded-[6px] text-xs cursor-pointer btn-transition"
            style={{
              backgroundColor: tab === 'stocks' ? 'var(--bg-surface)' : 'transparent',
              color: tab === 'stocks' ? 'var(--accent-primary)' : 'var(--text-secondary)',
              fontWeight: tab === 'stocks' ? 600 : 500,
            }}
          >
            Emiten Pasar IDX ({stocksData?.total ?? '~945'})
          </button>
          <button
            type="button"
            onClick={() => setTab('brokers')}
            className="px-4 py-1.5 rounded-[6px] text-xs cursor-pointer btn-transition"
            style={{
              backgroundColor: tab === 'brokers' ? 'var(--bg-surface)' : 'transparent',
              color: tab === 'brokers' ? 'var(--accent-primary)' : 'var(--text-secondary)',
              fontWeight: tab === 'brokers' ? 600 : 500,
            }}
          >
            Broker Nasional ({brokersData?.market_broker_count ?? '~88'})
          </button>
        </div>

        <input
          type="text"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          placeholder={
            tab === 'stocks'
              ? 'Cari kode atau nama emiten di seluruh IDX...'
              : 'Cari IDFirm atau nama broker...'
          }
          className="px-3 h-[34px] rounded-[8px] text-xs outline-none w-full sm:w-80"
          style={{
            backgroundColor: 'var(--bg-surface)',
            border: '1px solid var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />
      </div>

      {isHoliday ? (
        <HolidayEmptyState dateLabel={fmtDateKeyShort(selectedDate)} />
      ) : tab === 'stocks' ? (
        <>
          {/* Top-10 Foreign Net Buy & Sell */}
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <ForeignTop10Panel
              title="Top-10 Foreign Net Buy (S3)"
              items={stocksData?.top_foreign_buy ?? []}
              isBuy
              onSelect={(code) => navigate(`/stocks/${code}`)}
            />
            <ForeignTop10Panel
              title="Top-10 Foreign Net Sell (S3)"
              items={stocksData?.top_foreign_sell ?? []}
              isBuy={false}
              onSelect={(code) => navigate(`/stocks/${code}`)}
            />
          </div>

          {/* Screener S3 Table */}
          <section className="p-4 panel-surface space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                Screener Emiten Pasar IDX (S3)
              </h2>
              <div className="flex flex-wrap items-center gap-1.5">
                {(
                  [
                    ['all', 'Semua'],
                    ['watchlist', 'Watchlist (15)'],
                    ['foreign_inflow', 'Foreign Inflow > 0'],
                    ['high_non_regular', 'Non-Regular Tinggi'],
                  ] as const
                ).map(([fk, flbl]) => {
                  const active = filter === fk;
                  return (
                    <button
                      key={fk}
                      type="button"
                      onClick={() => setFilter(fk)}
                      className="px-3 py-1 rounded-full text-[11px] font-medium cursor-pointer btn-transition"
                      style={{
                        backgroundColor: active ? 'var(--accent-soft)' : 'var(--bg-subtle)',
                        border: `1px solid ${active ? 'var(--accent-primary)' : 'var(--border-subtle)'}`,
                        color: active ? 'var(--accent-primary)' : 'var(--text-secondary)',
                        fontWeight: active ? 600 : 500,
                      }}
                    >
                      {flbl}
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="overflow-x-auto">
              <table className="w-full text-xs border-collapse tnum">
                <thead>
                  <tr style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}>
                    <th className="text-left px-2.5 py-2 cursor-pointer" onClick={() => toggleSort('stock_code')}>
                      Kode
                    </th>
                    <th className="text-left px-2.5 py-2">Nama Emiten</th>
                    <th className="text-left px-2.5 py-2">Tag</th>
                    <th className="text-right px-2.5 py-2 cursor-pointer" onClick={() => toggleSort('close_price')}>
                      Close
                    </th>
                    <th className="text-right px-2.5 py-2 cursor-pointer" onClick={() => toggleSort('change_pct')}>
                      % Chg
                    </th>
                    <th className="text-right px-2.5 py-2 cursor-pointer" onClick={() => toggleSort('pressure')}>
                      Pressure
                    </th>
                    <th className="text-right px-2.5 py-2 cursor-pointer" onClick={() => toggleSort('net_foreign')}>
                      Net Foreign
                    </th>
                    <th className="text-right px-2.5 py-2 cursor-pointer" onClick={() => toggleSort('non_regular')}>
                      Non-Reg Lot
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {(stocksData?.rows ?? []).map((r) => (
                    <tr
                      key={r.stock_code}
                      onClick={() => {
                        if (r.is_watchlist) navigate(`/stocks/${r.stock_code}`);
                        else setDrawerStock(r);
                      }}
                      className="cursor-pointer hover:opacity-90"
                      style={{ borderBottom: '1px solid var(--border-subtle)' }}
                    >
                      <td className="px-2.5 py-2 font-mono-code font-bold">{r.stock_code}</td>
                      <td className="px-2.5 py-2 truncate max-w-[240px]" style={{ color: 'var(--text-secondary)' }}>
                        {r.stock_name ?? '—'}
                      </td>
                      <td className="px-2.5 py-2">
                        {r.is_watchlist ? (
                          <span
                            className="px-2 py-0.5 rounded-full text-[11px] font-semibold"
                            style={{ backgroundColor: 'var(--accent-soft)', color: 'var(--accent-primary)' }}
                          >
                            Watchlist
                          </span>
                        ) : (
                          <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                            IDX Umum
                          </span>
                        )}
                      </td>
                      <td className="px-2.5 py-2 text-right font-semibold">{fmtInt(r.close_price)}</td>
                      <td
                        className="px-2.5 py-2 text-right font-semibold"
                        style={{ color: (r.change_pct ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)' }}
                      >
                        {fmtPct(r.change_pct)}
                      </td>
                      <td className="px-2.5 py-2 text-right">{r.bid_offer_pressure_ratio.display}</td>
                      <td
                        className="px-2.5 py-2 text-right font-semibold"
                        style={{
                          color: (r.net_foreign_flow ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
                        }}
                      >
                        {fmtSignedInt(r.net_foreign_flow)}
                      </td>
                      <td className="px-2.5 py-2 text-right" style={{ color: 'var(--text-secondary)' }}>
                        {fmtDecimal(r.non_regular_volume_lot)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>

            {/* Pagination */}
            {stocksData && (
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1 text-xs">
                <span style={{ color: 'var(--text-muted)' }} className="tnum">
                  Halaman {stocksData.page} dari {Math.max(1, Math.ceil(stocksData.total / stocksData.page_size))} · Total{' '}
                  {stocksData.total} emiten · Klik non-watchlist untuk drawer S3
                </span>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    disabled={page <= 1}
                    onClick={() => setPage((p) => Math.max(1, p - 1))}
                    className="px-3 py-1 rounded-[6px] cursor-pointer disabled:opacity-40"
                    style={{
                      backgroundColor: 'var(--bg-subtle)',
                      border: '1px solid var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    ‹ Prev
                  </button>
                  <button
                    type="button"
                    disabled={page * stocksData.page_size >= stocksData.total}
                    onClick={() => setPage((p) => p + 1)}
                    className="px-3 py-1 rounded-[6px] cursor-pointer disabled:opacity-40"
                    style={{
                      backgroundColor: 'var(--bg-subtle)',
                      border: '1px solid var(--border-subtle)',
                      color: 'var(--accent-primary)',
                      fontWeight: 600,
                    }}
                  >
                    Next ›
                  </button>
                </div>
              </div>
            )}
          </section>
        </>
      ) : (
        /* Tab 2: Broker Nasional (~88) */
        <div className="space-y-4">
          <div className="grid grid-cols-2 lg:grid-cols-5 gap-3">
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Total Turnover Pasar
              </div>
              <div className="text-base font-bold tnum mt-1" style={{ color: 'var(--text-primary)' }}>
                {fmtCompactRp(brokersData?.market_total_value)}
              </div>
            </div>
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Broker Aktif
              </div>
              <div className="text-base font-bold tnum mt-1" style={{ color: 'var(--text-primary)' }}>
                {brokersData?.market_broker_count ?? 0} anggota
              </div>
            </div>
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Top-1 Share
              </div>
              <div className="text-base font-bold tnum mt-1" style={{ color: 'var(--accent-primary)' }}>
                {fmtDecimal(brokersData?.top1_share_pct)}%
              </div>
            </div>
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Top-5 Share
              </div>
              <div className="text-base font-bold tnum mt-1" style={{ color: 'var(--accent-primary)' }}>
                {fmtDecimal(brokersData?.top5_share_pct)}%
              </div>
            </div>
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Top-10 Share
              </div>
              <div className="text-base font-bold tnum mt-1" style={{ color: 'var(--text-primary)' }}>
                {fmtDecimal(brokersData?.top10_share_pct)}%
              </div>
            </div>
          </div>

          <section className="p-4 panel-surface space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                Top-15 Broker Nasional (S4)
              </h2>
              <div
                className="flex p-[2px] rounded-[6px]"
                style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
              >
                {(
                  [
                    ['value', 'Value'],
                    ['volume', 'Volume'],
                    ['frequency', 'Freq'],
                  ] as const
                ).map(([s, lbl]) => (
                  <button
                    key={s}
                    type="button"
                    onClick={() => setBrokerSort(s)}
                    className="px-2.5 py-0.5 rounded-[4px] text-[11px] cursor-pointer btn-transition"
                    style={{
                      backgroundColor: brokerSort === s ? 'var(--bg-surface)' : 'transparent',
                      color: brokerSort === s ? 'var(--accent-primary)' : 'var(--text-secondary)',
                      fontWeight: brokerSort === s ? 600 : 500,
                    }}
                  >
                    {lbl}
                  </button>
                ))}
              </div>
            </div>

            <TopBrokersBar rows={(brokersData?.rows ?? []).slice(0, 15)} metric={brokerSort} />
          </section>

          <section className="p-4 panel-surface">
            <div className="overflow-x-auto">
              <table className="w-full text-xs border-collapse tnum">
                <thead>
                  <tr style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}>
                    <th className="text-left px-2.5 py-2">IDFirm</th>
                    <th className="text-left px-2.5 py-2">Nama Anggota Bursa</th>
                    <th className="text-right px-2.5 py-2">Total Value</th>
                    <th className="text-right px-2.5 py-2">Total Volume (Lot)</th>
                    <th className="text-right px-2.5 py-2">Frekuensi</th>
                    <th className="text-right px-2.5 py-2">Pangsa (%)</th>
                  </tr>
                </thead>
                <tbody>
                  {(brokersData?.rows ?? []).map((b) => (
                    <tr key={b.id_firm} style={{ borderBottom: '1px solid var(--border-subtle)' }}>
                      <td className="px-2.5 py-2 font-mono-code font-bold">{b.id_firm}</td>
                      <td className="px-2.5 py-2" style={{ color: 'var(--text-secondary)' }}>
                        {fmtBrokerName(b.id_firm, b.firm_name)}
                      </td>
                      <td className="px-2.5 py-2 text-right font-semibold">{fmtCompactRp(b.total_value)}</td>
                      <td className="px-2.5 py-2 text-right">{fmtInt(b.total_volume_lot)}</td>
                      <td className="px-2.5 py-2 text-right">{fmtInt(b.total_frequency)}</td>
                      <td className="px-2.5 py-2 text-right font-semibold" style={{ color: 'var(--accent-primary)' }}>
                        {fmtDecimal(b.market_share_pct)}%
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>
        </div>
      )}

      {/* Slide-Over Drawer for Non-Watchlist Stock S3 */}
      {drawerStock && (
        <div
          className="fixed inset-0 z-40 flex justify-end"
          style={{ backgroundColor: 'rgba(20, 26, 26, 0.35)' }}
          onClick={() => setDrawerStock(null)}
        >
          <div
            className="w-full max-w-md h-full p-5 overflow-y-auto space-y-4"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderLeft: '1px solid var(--border-strong)',
            }}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-start justify-between">
              <div>
                <div className="font-mono-code text-lg font-bold">{drawerStock.stock_code}</div>
                <div className="text-xs" style={{ color: 'var(--text-secondary)' }}>
                  {drawerStock.stock_name ?? '—'} · Ringkasan S3 Non-Watchlist
                </div>
              </div>
              <button
                type="button"
                onClick={() => setDrawerStock(null)}
                className="px-2.5 py-1 rounded-[6px] text-xs cursor-pointer"
                style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}
              >
                Tutup
              </button>
            </div>
            <div style={{ borderTop: '1px solid var(--border-subtle)' }} />
            <div className="grid grid-cols-2 gap-3 text-xs tnum">
              <div>
                <div style={{ color: 'var(--text-muted)' }}>Close</div>
                <div className="font-bold text-base">{fmtInt(drawerStock.close_price)}</div>
              </div>
              <div>
                <div style={{ color: 'var(--text-muted)' }}>Perubahan</div>
                <div
                  className="font-bold text-base"
                  style={{
                    color: (drawerStock.change_pct ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
                  }}
                >
                  {fmtPct(drawerStock.change_pct)}
                </div>
              </div>
              <div>
                <div style={{ color: 'var(--text-muted)' }}>Pressure Ratio</div>
                <div className="font-semibold">{drawerStock.bid_offer_pressure_ratio.display}</div>
              </div>
              <div>
                <div style={{ color: 'var(--text-muted)' }}>Net Foreign</div>
                <div className="font-semibold">{fmtSignedInt(drawerStock.net_foreign_flow)} lot</div>
              </div>
            </div>
            <div style={{ borderTop: '1px solid var(--border-subtle)' }} />
            <div>
              <h3 className="text-xs font-semibold mb-2" style={{ color: 'var(--text-secondary)' }}>
                Riwayat S3 Multi-Hari
              </h3>
              <div className="space-y-1 text-xs tnum">
                {(drawerHistory?.points ?? []).map((pt) => (
                  <div
                    key={pt.date_key}
                    className="flex justify-between py-1"
                    style={{ borderBottom: '1px solid var(--border-subtle)' }}
                  >
                    <span>{fmtDateKeyShort(pt.date_key)}</span>
                    <span>{fmtInt(pt.close_price)}</span>
                    <span
                      style={{
                        color: (pt.net_foreign_flow ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
                      }}
                    >
                      {fmtSignedInt(pt.net_foreign_flow)} lot
                    </span>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </div>
      )}
    </main>
  );
}

function ForeignTop10Panel({
  title,
  items,
  isBuy,
  onSelect,
}: {
  title: string;
  items: MarketStocksResponse['top_foreign_buy'];
  isBuy: boolean;
  onSelect: (code: string) => void;
}) {
  const maxAbs = Math.max(1, ...items.map((i) => Math.abs(i.net_foreign_flow)));
  const barColor = isBuy ? 'var(--valid-chart)' : 'var(--fake-bid-chart)';
  const inkColor = isBuy ? 'var(--valid-ink)' : 'var(--fake-bid-ink)';

  return (
    <section className="p-4 panel-surface space-y-2.5">
      <div className="flex items-baseline justify-between">
        <h2 className="text-sm font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
          {title}
        </h2>
        <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
          Satuan: Lot
        </span>
      </div>
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-x-4 gap-y-1.5">
        {items.map((item, idx) => {
          const pct = Math.max(5, Math.round((Math.abs(item.net_foreign_flow) / maxAbs) * 100));
          return (
            <button
              key={item.stock_code}
              type="button"
              onClick={() => onSelect(item.stock_code)}
              className="flex items-center gap-2 text-[11px] tnum cursor-pointer hover:opacity-85 text-left"
            >
              <span className="w-4" style={{ color: 'var(--text-muted)' }}>
                {idx + 1}.
              </span>
              <span className="w-11 font-mono-code font-bold" style={{ color: 'var(--text-primary)' }}>
                {item.stock_code}
              </span>
              <div className="flex-1 h-2.5 rounded-[3px]" style={{ backgroundColor: 'var(--bg-subtle)' }}>
                <div className="h-full rounded-[3px]" style={{ width: `${pct}%`, backgroundColor: barColor }} />
              </div>
              <span className="w-16 text-right font-semibold" style={{ color: inkColor }}>
                {fmtSignedInt(item.net_foreign_flow)}
              </span>
            </button>
          );
        })}
      </div>
    </section>
  );
}

function TopBrokersBar({
  rows,
  metric,
}: {
  rows: MarketBrokersResponse['rows'];
  metric: 'value' | 'volume' | 'frequency';
}) {
  const getVal = (r: MarketBrokersResponse['rows'][number]) =>
    metric === 'value' ? r.total_value : metric === 'volume' ? r.total_volume_lot : r.total_frequency;
  const maxVal = Math.max(1, ...rows.map(getVal));

  return (
    <div className="space-y-1.5">
      {rows.map((r) => {
        const val = getVal(r);
        const pct = Math.max(4, Math.round((val / maxVal) * 100));
        return (
          <div key={r.id_firm} className="flex items-center gap-3 text-xs tnum">
            <span className="w-8 font-mono-code font-bold">{r.id_firm}</span>
            <span className="w-44 truncate" style={{ color: 'var(--text-secondary)' }}>
              {fmtBrokerName(r.id_firm, r.firm_name)}
            </span>
            <div className="flex-1 h-3 rounded-[3px]" style={{ backgroundColor: 'var(--bg-subtle)' }}>
              <div className="h-full rounded-[3px]" style={{ width: `${pct}%`, backgroundColor: 'var(--accent-primary)' }} />
            </div>
            <span className="w-24 text-right font-semibold">
              {metric === 'value' ? fmtCompactRp(val) : fmtInt(val)}
            </span>
          </div>
        );
      })}
    </div>
  );
}
