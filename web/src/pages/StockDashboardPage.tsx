import { useEffect, useMemo, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { api } from '../api/client';
import type {
  StockBrokersResponse,
  StockHistoryPoint,
  StockHistoryResponse,
  StockOrderbookResponse,
  StockOverviewResponse,
  WatchlistAnomaliesResponse,
} from '../api/types';
import { AnomalyBadge } from '../components/AnomalyBadge';
import { EmptyWarehouseState, HolidayEmptyState, UnverifiedBanner } from '../components/EmptyStates';
import { useOlap } from '../context/OlapContext';
import {
  ANOMALY_DISPLAY,
  fmtBrokerName,
  fmtCompactRp,
  fmtDateKeyShort,
  fmtDecimal,
  fmtInt,
  fmtPct,
  fmtPrice,
  fmtSignedInt,
} from '../utils/format';

export function StockDashboardPage() {
  const { code: routeCode } = useParams<{ code?: string }>();
  const navigate = useNavigate();
  const { meta, selectedDate, setSelectedDate, rangeDays, range, loadingMeta } = useOlap();

  const [wlData, setWlData] = useState<WatchlistAnomaliesResponse | null>(null);
  const [wlFilter, setWlFilter] = useState('');
  const [activeCode, setActiveCode] = useState<string>(routeCode?.toUpperCase() || 'BBCA');

  const [overview, setOverview] = useState<StockOverviewResponse | null>(null);
  const [orderbook, setOrderbook] = useState<StockOrderbookResponse | null>(null);
  const [brokers, setBrokers] = useState<StockBrokersResponse | null>(null);
  const [history, setHistory] = useState<StockHistoryResponse | null>(null);

  const [obSlot, setObSlot] = useState<'PRE_OPEN' | 'MID_DAY' | 'PRE_CLOSE'>('PRE_CLOSE');
  const [obLevels, setObLevels] = useState<10 | 48>(10);
  const [brokerUnit, setBrokerUnit] = useState<'net_lot' | 'net_value'>('net_lot');
  const [hoverPoint, setHoverPoint] = useState<StockHistoryPoint | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (routeCode) {
      setActiveCode(routeCode.toUpperCase());
    }
  }, [routeCode]);

  useEffect(() => {
    if (!meta?.warehouse_ready || !selectedDate) return;
    let active = true;
    api
      .getWatchlistAnomalies(selectedDate)
      .then((res) => {
        if (!active) return;
        setWlData(res);
        if (!routeCode && (res.mode === 'hybrid_3b' || res.mode === 'fallback_3a')) {
          setActiveCode(res.default_stock);
        }
      })
      .catch(() => {
        if (active) setWlData(null);
      });
    return () => {
      active = false;
    };
  }, [meta?.warehouse_ready, selectedDate, routeCode]);

  useEffect(() => {
    if (!meta?.warehouse_ready || !selectedDate || !activeCode) return;
    let active = true;
    setLoading(true);
    Promise.all([
      api.getStockOverview(activeCode, selectedDate),
      api.getStockHistory(activeCode, selectedDate, rangeDays),
      meta.mode === 'hybrid_3b'
        ? api.getStockOrderbook(activeCode, selectedDate, obSlot, obLevels)
        : Promise.resolve(null),
      meta.mode === 'hybrid_3b'
        ? api.getStockBrokers(activeCode, selectedDate, 10, brokerUnit)
        : Promise.resolve(null),
    ])
      .then(([ov, hist, ob, br]) => {
        if (!active) return;
        setOverview(ov);
        setHistory(hist);
        setOrderbook(ob);
        setBrokers(br);
      })
      .catch(() => {
        if (active) setOverview(null);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [meta?.warehouse_ready, meta?.mode, selectedDate, activeCode, rangeDays, obSlot, obLevels, brokerUnit]);

  const filteredWatchlist = useMemo(() => {
    const q = wlFilter.trim().toLowerCase();
    if (!wlData) return [];
    if (wlData.mode === 'hybrid_3b') {
      return wlData.rows_3b.filter(
        (r) =>
          !q ||
          r.stock_code.toLowerCase().includes(q) ||
          (r.stock_name ?? '').toLowerCase().includes(q)
      );
    }
    if (wlData.mode === 'fallback_3a') {
      return wlData.rows_3a.filter(
        (r) =>
          !q ||
          r.stock_code.toLowerCase().includes(q) ||
          (r.stock_name ?? '').toLowerCase().includes(q)
      );
    }
    return [];
  }, [wlData, wlFilter]);

  if (loadingMeta) {
    return (
      <div className="p-8 text-sm" style={{ color: 'var(--text-muted)' }}>
        Memuat konfigurasi Data Warehouse...
      </div>
    );
  }

  if (meta && !meta.warehouse_ready) {
    return <EmptyWarehouseState />;
  }

  const handleSelectStock = (code: string) => {
    setActiveCode(code);
    navigate(`/stocks/${code}`);
  };

  const isHoliday =
    (wlData && 'is_trading_day' in wlData && !wlData.is_trading_day) ||
    (overview && !overview.header.is_trading_day);

  return (
    <div className="flex flex-col lg:flex-row min-h-[calc(100vh-56px)]">
      {/* Watchlist Switcher: Sidebar 248px on desktop, horizontal strip on mobile */}
      <aside
        className="w-full lg:w-[248px] shrink-0 p-3 flex flex-col gap-2"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderRight: '1px solid var(--border-subtle)',
          borderBottom: '1px solid var(--border-subtle)',
        }}
      >
        <div className="flex items-center justify-between px-1">
          <span className="text-sm font-semibold" style={{ color: 'var(--text-primary)' }}>
            Watchlist (15)
          </span>
          <span className="text-[11px] tnum" style={{ color: 'var(--text-muted)' }}>
            {fmtDateKeyShort(selectedDate)}
          </span>
        </div>

        <input
          type="text"
          value={wlFilter}
          onChange={(e) => setWlFilter(e.target.value)}
          placeholder="Filter emiten..."
          className="w-full px-2.5 h-[30px] rounded-[6px] text-xs outline-none"
          style={{
            backgroundColor: 'var(--bg-subtle)',
            border: '1px solid var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />

        <div className="flex lg:flex-col gap-1 overflow-x-auto lg:overflow-y-auto pb-1">
          {wlData?.mode === 'hybrid_3b' &&
            filteredWatchlist.map((item) => {
              const r = item as typeof wlData.rows_3b[number];
              const isSel = r.stock_code === activeCode;
              const disp = ANOMALY_DISPLAY[r.label] ?? ANOMALY_DISPLAY.NEUTRAL;
              const chgColor =
                (r.change_pct ?? 0) > 0
                  ? 'var(--valid-ink)'
                  : (r.change_pct ?? 0) < 0
                    ? 'var(--fake-bid-ink)'
                    : 'var(--text-muted)';
              return (
                <button
                  key={r.stock_code}
                  type="button"
                  onClick={() => handleSelectStock(r.stock_code)}
                  className="min-w-[148px] lg:min-w-0 w-full flex items-center justify-between px-2.5 py-2 rounded-[6px] text-left btn-transition cursor-pointer"
                  style={{
                    backgroundColor: isSel ? 'var(--accent-soft)' : 'transparent',
                    border: isSel ? '1px solid var(--border-subtle)' : '1px solid transparent',
                  }}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span
                      className="w-2 h-2 rounded-full shrink-0"
                      style={{ backgroundColor: disp.chart }}
                      title={disp.text}
                    />
                    <div className="min-w-0">
                      <div
                        className="font-mono-code text-xs font-bold"
                        style={{ color: isSel ? 'var(--accent-primary)' : 'var(--text-primary)' }}
                      >
                        {r.stock_code}
                      </div>
                      <div className="text-[11px] truncate max-w-[108px]" style={{ color: 'var(--text-muted)' }}>
                        {r.stock_name ?? '—'}
                      </div>
                    </div>
                  </div>
                  <div className="text-right tnum shrink-0">
                    <div className="text-xs font-semibold" style={{ color: 'var(--text-primary)' }}>
                      {fmtInt(r.close_price)}
                    </div>
                    <div className="text-[11px] font-semibold" style={{ color: chgColor }}>
                      {fmtPct(r.change_pct)}
                    </div>
                  </div>
                </button>
              );
            })}

          {wlData?.mode === 'fallback_3a' &&
            filteredWatchlist.map((item) => {
              const r = item as typeof wlData.rows_3a[number];
              const isSel = r.stock_code === activeCode;
              const inflow = (r.net_foreign_flow ?? 0) >= 0;
              const chgColor =
                (r.change_pct ?? 0) > 0
                  ? 'var(--valid-ink)'
                  : (r.change_pct ?? 0) < 0
                    ? 'var(--fake-bid-ink)'
                    : 'var(--text-muted)';
              return (
                <button
                  key={r.stock_code}
                  type="button"
                  onClick={() => handleSelectStock(r.stock_code)}
                  className="min-w-[148px] lg:min-w-0 w-full flex items-center justify-between px-2.5 py-2 rounded-[6px] text-left btn-transition cursor-pointer"
                  style={{
                    backgroundColor: isSel ? 'var(--accent-soft)' : 'transparent',
                    border: isSel ? '1px solid var(--border-subtle)' : '1px solid transparent',
                  }}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span
                      className="text-xs font-bold shrink-0"
                      style={{ color: inflow ? 'var(--valid-ink)' : 'var(--fake-bid-ink)' }}
                      title={inflow ? 'Foreign Inflow' : 'Foreign Outflow'}
                    >
                      {inflow ? '↗' : '↘'}
                    </span>
                    <div className="min-w-0">
                      <div
                        className="font-mono-code text-xs font-bold"
                        style={{ color: isSel ? 'var(--accent-primary)' : 'var(--text-primary)' }}
                      >
                        {r.stock_code}
                      </div>
                      <div className="text-[11px] truncate max-w-[108px]" style={{ color: 'var(--text-muted)' }}>
                        {r.stock_name ?? '—'}
                      </div>
                    </div>
                  </div>
                  <div className="text-right tnum shrink-0">
                    <div className="text-xs font-semibold" style={{ color: 'var(--text-primary)' }}>
                      {fmtInt(r.close_price)}
                    </div>
                    <div className="text-[11px] font-semibold" style={{ color: chgColor }}>
                      {fmtPct(r.change_pct)}
                    </div>
                  </div>
                </button>
              );
            })}
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 p-5 space-y-4 min-w-0">
        {wlData?.mode === 'unverified' && <UnverifiedBanner notice={wlData.notice} />}

        {isHoliday ? (
          <HolidayEmptyState dateLabel={fmtDateKeyShort(selectedDate)} />
        ) : !overview ? (
          <div className="p-6 panel-surface text-sm" style={{ color: 'var(--text-muted)' }}>
            {loading ? `Memuat data ${activeCode}...` : `Pilih emiten untuk melihat detail.`}
          </div>
        ) : (
          <>
            {/* Mode 3A Notice Banner */}
            {overview.mode === 'fallback_3a' && (
              <div
                className="px-4 py-2.5 rounded-[8px] text-xs font-semibold"
                style={{
                  backgroundColor: 'var(--fake-offer-bg)',
                  border: '1px solid var(--fake-offer-border)',
                  color: 'var(--fake-offer-ink)',
                }}
              >
                △ Mode Fallback 3A (Pure IDX) aktif — data orderbook multi-level (S1) &amp; broksum per saham (S2) tidak tersedia. Analitik berjalan dengan data resmi IDX (S3 + S4) tanpa label anomali sintetis.
              </div>
            )}

            {/* Stock Header */}
            <div className="flex flex-wrap items-start justify-between gap-4">
              <div>
                <div className="flex flex-wrap items-center gap-2.5">
                  <h1
                    className="font-mono-code text-xl font-bold m-0"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    {overview.header.stock_code}
                  </h1>
                  <span className="text-base font-medium" style={{ color: 'var(--text-secondary)' }}>
                    {overview.header.stock_name ?? '—'}
                  </span>
                  {overview.mode === 'hybrid_3b' && overview.detail_3b ? (
                    <AnomalyBadge label={overview.detail_3b.label} />
                  ) : (
                    <span
                      className="inline-flex items-center px-2.5 py-0.5 rounded-full text-xs font-semibold"
                      style={{
                        backgroundColor: 'var(--bg-subtle)',
                        border: '1px solid var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      Pure IDX (S3 + S4)
                    </span>
                  )}
                </div>
                <div className="mt-1 text-xs tnum flex flex-wrap gap-x-3 gap-y-1" style={{ color: 'var(--text-muted)' }}>
                  <span>
                    Low {fmtInt(overview.header.low_price)} – High {fmtInt(overview.header.high_price)}
                  </span>
                  <span>·</span>
                  <span>Prev {fmtInt(overview.header.previous_price)}</span>
                  <span>·</span>
                  <span>Net Foreign {fmtSignedInt(overview.header.net_foreign_flow)} lot</span>
                  <span>·</span>
                  <span>Non-Regular {fmtDecimal(overview.header.non_regular_volume_lot)} lot</span>
                </div>
              </div>

              <div className="text-right tnum">
                <div
                  className="text-[28px] font-bold leading-tight tracking-tight"
                  style={{ color: 'var(--text-primary)' }}
                >
                  {fmtPrice(overview.header.close_price)}
                </div>
                <div
                  className="text-xs font-semibold mt-0.5"
                  style={{
                    color:
                      (overview.header.change_pct ?? 0) > 0
                        ? 'var(--valid-ink)'
                        : (overview.header.change_pct ?? 0) < 0
                          ? 'var(--fake-bid-ink)'
                          : 'var(--text-muted)',
                  }}
                >
                  {(overview.header.change ?? 0) > 0
                    ? '↗'
                    : (overview.header.change ?? 0) < 0
                      ? '↘'
                      : '—'}{' '}
                  {fmtSignedInt(overview.header.change)} ({fmtPct(overview.header.change_pct)})
                </div>
              </div>
            </div>

            {/* Plain-Language Insight Banner (3B only, full 1px border, NO border-left accent) */}
            {overview.mode === 'hybrid_3b' && overview.detail_3b && (
              <div
                className="px-4 py-3 rounded-[8px] text-sm font-medium leading-relaxed"
                style={{
                  backgroundColor: ANOMALY_DISPLAY[overview.detail_3b.label].bg,
                  border: `1px solid ${ANOMALY_DISPLAY[overview.detail_3b.label].border}`,
                  color: ANOMALY_DISPLAY[overview.detail_3b.label].ink,
                }}
              >
                <span className="font-bold mr-1.5">
                  {ANOMALY_DISPLAY[overview.detail_3b.label].symbol}
                </span>
                {overview.detail_3b.plain_summary}
              </div>
            )}

            {/* Middle Row: Mode 3B (Panel A S1 + Panel B S2) vs Mode 3A (S3 + S4) */}
            {overview.mode === 'hybrid_3b' ? (
              <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
                {/* Panel A: Antrean Intraday (S1) - 52% (~6 cols) */}
                <section className="xl:col-span-6 p-4 panel-surface flex flex-col gap-4">
                  <div className="flex items-start justify-between gap-2">
                    <div>
                      <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                        Antrean Intraday (S1)
                      </h2>
                      <p className="text-xs m-0 mt-0.5" style={{ color: 'var(--text-muted)' }}>
                        Rasio Bid/Offer Top-5 level &amp; Depth Ladder ({orderbook?.total_levels ?? 0} level)
                      </p>
                    </div>
                    <div className="flex items-center gap-3 text-[11px]" style={{ color: 'var(--text-secondary)' }}>
                      <span className="inline-flex items-center gap-1">
                        <span className="w-2.5 h-2.5 rounded-[2px]" style={{ backgroundColor: 'var(--fake-bid-chart)' }} />
                        ≥2.0x Bid
                      </span>
                      <span className="inline-flex items-center gap-1">
                        <span className="w-2.5 h-2.5 rounded-[2px]" style={{ backgroundColor: 'var(--neutral-chart)' }} />
                        Normal
                      </span>
                    </div>
                  </div>

                  {/* A1: 3-Slot Bid/Offer Ratio Chart (SVG) */}
                  <OrderbookRatioChart overview={overview} />

                  <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

                  {/* A2: Orderbook Depth Ladder */}
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-sm font-semibold" style={{ color: 'var(--text-primary)' }}>
                      Orderbook Depth Ladder
                    </span>
                    <div className="flex items-center gap-2">
                      <div
                        className="flex p-[2px] rounded-[6px]"
                        style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
                      >
                        {(
                          [
                            ['PRE_OPEN', '08:55'],
                            ['MID_DAY', '12:00'],
                            ['PRE_CLOSE', '15:55'],
                          ] as const
                        ).map(([val, lbl]) => (
                          <button
                            key={val}
                            type="button"
                            onClick={() => setObSlot(val)}
                            className="px-2 py-0.5 rounded-[4px] text-[11px] cursor-pointer btn-transition"
                            style={{
                              backgroundColor: obSlot === val ? 'var(--bg-surface)' : 'transparent',
                              color: obSlot === val ? 'var(--accent-primary)' : 'var(--text-secondary)',
                              fontWeight: obSlot === val ? 600 : 500,
                            }}
                          >
                            {lbl}
                          </button>
                        ))}
                      </div>
                      <div
                        className="flex p-[2px] rounded-[6px]"
                        style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
                      >
                        {([10, 48] as const).map((lv) => (
                          <button
                            key={lv}
                            type="button"
                            onClick={() => setObLevels(lv)}
                            className="px-2 py-0.5 rounded-[4px] text-[11px] cursor-pointer btn-transition"
                            style={{
                              backgroundColor: obLevels === lv ? 'var(--bg-surface)' : 'transparent',
                              color: obLevels === lv ? 'var(--accent-primary)' : 'var(--text-secondary)',
                              fontWeight: obLevels === lv ? 600 : 500,
                            }}
                          >
                            {lv === 10 ? 'Top 10' : '48 Lv'}
                          </button>
                        ))}
                      </div>
                    </div>
                  </div>

                  <DepthLadderTable orderbook={orderbook} />
                </section>

                {/* Panel B: Peta Broker EOD (S2) - 48% (~6 cols) */}
                <section className="xl:col-span-6 p-4 panel-surface flex flex-col gap-3">
                  <div className="flex items-start justify-between gap-2">
                    <div>
                      <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                        Peta Broker EOD (S2)
                      </h2>
                      <p className="text-xs m-0 mt-0.5" style={{ color: 'var(--text-muted)' }}>
                        Konsentrasi Top-3 &amp; diverging Top Buyers vs Sellers
                      </p>
                    </div>
                    <div
                      className="flex p-[2px] rounded-[6px]"
                      style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
                    >
                      {(
                        [
                          ['net_lot', 'Lot'],
                          ['net_value', 'Nilai (Rp)'],
                        ] as const
                      ).map(([u, lbl]) => (
                        <button
                          key={u}
                          type="button"
                          onClick={() => setBrokerUnit(u)}
                          className="px-2.5 py-0.5 rounded-[4px] text-[11px] cursor-pointer btn-transition"
                          style={{
                            backgroundColor: brokerUnit === u ? 'var(--bg-surface)' : 'transparent',
                            color: brokerUnit === u ? 'var(--accent-primary)' : 'var(--text-secondary)',
                            fontWeight: brokerUnit === u ? 600 : 500,
                          }}
                        >
                          {lbl}
                        </button>
                      ))}
                    </div>
                  </div>

                  {/* Inline Top-3 KPI row (no nested cards) */}
                  <div className="grid grid-cols-3 divide-x py-1" style={{ borderColor: 'var(--border-subtle)' }}>
                    <div className="pr-3">
                      <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                        Top-3 Net Buy
                      </div>
                      <div className="text-base font-bold tnum" style={{ color: 'var(--valid-ink)' }}>
                        +{fmtInt(brokers?.top3_net_buy)} lot
                      </div>
                    </div>
                    <div className="px-3">
                      <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                        Top-3 Net Sell
                      </div>
                      <div className="text-base font-bold tnum" style={{ color: 'var(--fake-bid-ink)' }}>
                        -{fmtInt(brokers?.top3_net_sell)} lot
                      </div>
                    </div>
                    <div className="pl-3">
                      <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                        Top-3 Net Diff
                      </div>
                      <div
                        className="text-base font-bold tnum"
                        style={{
                          color:
                            (brokers?.top3_net_diff ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
                        }}
                      >
                        {fmtSignedInt(brokers?.top3_net_diff)} lot
                      </div>
                    </div>
                  </div>

                  <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

                  <DivergingBrokerChart brokers={brokers} unit={brokerUnit} />

                  <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

                  <BrokerCompactTable brokers={brokers} />
                </section>
              </div>
            ) : (
              /* Mode 3A Adaptive Panels (S3 + S4) */
              <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
                <section className="xl:col-span-7 p-4 panel-surface space-y-4">
                  <div>
                    <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                      Tekanan EOD &amp; Arus Asing (S3)
                    </h2>
                    <p className="text-xs m-0 mt-0.5" style={{ color: 'var(--text-muted)' }}>
                      Pengganti Panel S1+S2 · Top-of-book Best Bid vs Offer &amp; Foreign Flow
                    </p>
                  </div>
                  <div style={{ borderTop: '1px solid var(--border-subtle)' }} />
                  {overview.mode === 'fallback_3a' && overview.detail_3a ? (
                    <Pressure3aSection header={overview.header} detail={overview.detail_3a} />
                  ) : (
                    <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
                      Data S3 belum tersedia untuk tanggal ini.
                    </div>
                  )}
                </section>

                <section className="xl:col-span-5 p-4 panel-surface space-y-3">
                  <div>
                    <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                      Konteks Broker Pasar Nasional (S4)
                    </h2>
                    <p className="text-xs m-0 mt-0.5" style={{ color: 'var(--text-muted)' }}>
                      Broker pasar terbesar hari ini (bukan per saham)
                    </p>
                  </div>
                  <div style={{ borderTop: '1px solid var(--border-subtle)' }} />
                  {overview.mode === 'fallback_3a' && overview.detail_3a ? (
                    <div className="space-y-3">
                      <div className="grid grid-cols-2 gap-3">
                        <div>
                          <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                            Top Market Broker
                          </div>
                          <div className="text-sm font-bold" style={{ color: 'var(--text-primary)' }}>
                            <span className="font-mono-code">
                              {overview.detail_3a.market_top_broker_id_firm ?? '—'}
                            </span>{' '}
                            ·{' '}
                            {fmtBrokerName(
                              overview.detail_3a.market_top_broker_id_firm ?? '—',
                              overview.detail_3a.market_top_broker_firm_name
                            )}
                          </div>
                        </div>
                        <div>
                          <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                            Pangsa Pasar S4
                          </div>
                          <div className="text-sm font-bold tnum" style={{ color: 'var(--accent-primary)' }}>
                            {fmtDecimal(overview.detail_3a.market_top_broker_share_pct)}% (
                            {fmtCompactRp(overview.detail_3a.market_top_broker_total_value)})
                          </div>
                        </div>
                      </div>
                      <div className="text-xs tnum" style={{ color: 'var(--text-secondary)' }}>
                        Total nilai pasar IDX: {fmtCompactRp(overview.detail_3a.market_total_value)} ·{' '}
                        {overview.detail_3a.market_broker_count} broker aktif tercatat.
                      </div>
                    </div>
                  ) : (
                    <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
                      Data S4 belum tersedia.
                    </div>
                  )}
                </section>
              </div>
            )}

            {/* Panel C: Tren Historis Multi-Hari */}
            <section className="p-4 panel-surface space-y-2 relative">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-baseline gap-3">
                  <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                    Tren Historis Multi-Hari — {overview.header.stock_code} ({range})
                  </h2>
                  <span className="text-xs" style={{ color: 'var(--text-muted)' }}>
                    Garis ClosePrice + penanda status harian · Batang NetForeignFlow
                  </span>
                </div>
                <span className="text-[11px]" style={{ color: 'var(--accent-primary)' }}>
                  Klik titik tanggal untuk pindah fokus
                </span>
              </div>

              <MultiDayTrendChart
                points={history?.points ?? []}
                activeDate={selectedDate}
                hoverPoint={hoverPoint}
                onHover={setHoverPoint}
                onSelectDate={(dk) => setSelectedDate(dk)}
              />
            </section>
          </>
        )}
      </main>
    </div>
  );
}

function OrderbookRatioChart({ overview }: { overview: Extract<StockOverviewResponse, { mode: 'hybrid_3b' }> }) {
  const d = overview.detail_3b;
  const slots = [
    { label: '08:55 PRE_OPEN', ratio: d?.bid_offer_ratio_pre_open },
    { label: '12:00 MID_DAY', ratio: d?.bid_offer_ratio_mid_day },
    { label: '15:55 PRE_CLOSE', ratio: d?.bid_offer_ratio_pre_close },
  ];

  const maxCap = 4.0;
  const yBase = 98;
  const yTop = 14;
  const toY = (v: number) => yBase - (Math.min(v, maxCap) / maxCap) * (yBase - yTop);
  const y20 = toY(2.0);
  const y05 = toY(0.5);

  return (
    <svg viewBox="0 0 560 124" className="w-full h-[128px] overflow-visible" aria-label="Rasio Bid/Offer 3 Slot">
      <text x="36" y={yTop + 4} textAnchor="end" fontSize="11" fill="var(--text-muted)" className="tnum">
        4.0x
      </text>
      <text x="36" y={y20 + 4} textAnchor="end" fontSize="11" fontWeight="600" fill="var(--valid-ink)" className="tnum">
        2.0x
      </text>
      <text x="36" y={y05 + 4} textAnchor="end" fontSize="11" fill="var(--text-muted)" className="tnum">
        0.5x
      </text>

      <line x1="44" y1={yTop} x2="548" y2={yTop} stroke="var(--border-subtle)" strokeDasharray="2 4" />
      <line x1="44" y1={y20} x2="548" y2={y20} stroke="var(--valid-border)" strokeDasharray="4 3" />
      <line x1="44" y1={y05} x2="548" y2={y05} stroke="var(--border-strong)" strokeDasharray="4 3" />
      <line x1="44" y1={yBase} x2="548" y2={yBase} stroke="var(--border-strong)" />

      {slots.map((s, idx) => {
        const cx = 128 + idx * 162;
        const barW = 64;
        const isInf = s.ratio?.is_infinite_bid ?? false;
        const val = s.ratio?.value ?? 0;
        const hasVal = isInf || s.ratio?.value !== null;
        const barY = isInf ? yTop + 2 : toY(val);
        const barH = hasVal ? Math.max(3, yBase - barY) : 0;
        const fill =
          isInf || val >= 2.0
            ? 'var(--fake-bid-chart)'
            : val <= 0.5
              ? 'var(--fake-offer-chart)'
              : 'var(--neutral-chart)';

        return (
          <g key={s.label}>
            {hasVal && (
              <>
                <rect x={cx - barW / 2} y={barY} width={barW} height={barH} rx="3" fill={fill} />
                {isInf && (
                  <line
                    x1={cx - barW / 2}
                    y1={barY + 2}
                    x2={cx + barW / 2}
                    y2={barY + 2}
                    stroke="var(--bg-surface)"
                    strokeWidth="2.5"
                    strokeDasharray="4 3"
                  />
                )}
              </>
            )}
            <text
              x={cx}
              y={hasVal ? barY - 6 : yBase - 8}
              textAnchor="middle"
              fontSize="11"
              fontWeight="700"
              fill={isInf ? 'var(--fake-bid-ink)' : 'var(--text-primary)'}
              className="tnum"
            >
              {s.ratio?.display ?? 'N/A'}
            </text>
            <text x={cx} y="116" textAnchor="middle" fontSize="11" fill="var(--text-secondary)">
              {s.label}
            </text>
          </g>
        );
      })}
    </svg>
  );
}

function DepthLadderTable({ orderbook }: { orderbook: StockOrderbookResponse | null }) {
  const levels = orderbook?.levels ?? [];
  const maxVol = useMemo(() => {
    let m = 1;
    for (const l of levels) {
      if ((l.bid_volume_lot ?? 0) > m) m = l.bid_volume_lot ?? 0;
      if ((l.offer_volume_lot ?? 0) > m) m = l.offer_volume_lot ?? 0;
    }
    return m;
  }, [levels]);

  if (levels.length === 0) {
    return (
      <div className="text-xs py-4" style={{ color: 'var(--text-muted)' }}>
        Tidak ada snapshot orderbook pada slot ini.
      </div>
    );
  }

  return (
    <div className="space-y-1">
      <div
        className="grid grid-cols-4 text-[11px] font-semibold px-2 py-1 rounded-[4px]"
        style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}
      >
        <span className="text-right">Bid Lot</span>
        <span className="text-right pr-3">Bid Price</span>
        <span className="text-left pl-3">Offer Price</span>
        <span className="text-left">Offer Lot</span>
      </div>
      <div className="max-h-[210px] overflow-y-auto space-y-0.5">
        {levels.map((lv) => {
          const bw = Math.round(((lv.bid_volume_lot ?? 0) / maxVol) * 100);
          const ow = Math.round(((lv.offer_volume_lot ?? 0) / maxVol) * 100);
          return (
            <div
              key={lv.price_level}
              className="grid grid-cols-4 items-center text-[11px] font-mono-code tnum px-2 py-0.5"
            >
              <div className="relative text-right pr-1">
                <div
                  className="absolute right-0 top-0 bottom-0 rounded-[2px]"
                  style={{ width: `${bw}%`, backgroundColor: 'var(--valid-bg)' }}
                />
                <span className="relative z-10" style={{ color: 'var(--text-primary)' }}>
                  {fmtInt(lv.bid_volume_lot)}
                </span>
              </div>
              <span className="text-right pr-3 font-semibold" style={{ color: 'var(--valid-ink)' }}>
                {fmtInt(lv.bid_price)}
              </span>
              <span className="text-left pl-3 font-semibold" style={{ color: 'var(--fake-bid-ink)' }}>
                {fmtInt(lv.offer_price)}
              </span>
              <div className="relative text-left pl-1">
                <div
                  className="absolute left-0 top-0 bottom-0 rounded-[2px]"
                  style={{ width: `${ow}%`, backgroundColor: 'var(--fake-bid-bg)' }}
                />
                <span className="relative z-10" style={{ color: 'var(--text-primary)' }}>
                  {fmtInt(lv.offer_volume_lot)}
                </span>
              </div>
            </div>
          );
        })}
      </div>
      <div className="text-[11px] pt-1 tnum" style={{ color: 'var(--text-muted)' }}>
        Menampilkan {levels.length} dari {orderbook?.total_levels ?? levels.length} level
        {orderbook?.captured_at_wib ? ` · Captured ${orderbook.captured_at_wib.slice(11, 19)} WIB` : ''}
      </div>
    </div>
  );
}

function DivergingBrokerChart({
  brokers,
  unit,
}: {
  brokers: StockBrokersResponse | null;
  unit: 'net_lot' | 'net_value';
}) {
  const buyers = (brokers?.top_buyers ?? []).slice(0, 5);
  const sellers = (brokers?.top_sellers ?? []).slice(0, 5);
  const rows = Math.max(buyers.length, sellers.length);
  if (rows === 0) {
    return (
      <div className="text-xs py-3" style={{ color: 'var(--text-muted)' }}>
        Data broker summary S2 tidak tersedia.
      </div>
    );
  }

  const getVal = (b: StockBrokersResponse['top_buyers'][number]) =>
    unit === 'net_lot' ? Math.abs(b.net_volume_lot) : Math.abs(b.net_value);

  const maxAbs = Math.max(
    1,
    ...buyers.map(getVal),
    ...sellers.map(getVal)
  );

  return (
    <div className="space-y-1.5">
      <div className="flex justify-between text-[11px] font-semibold">
        <span style={{ color: 'var(--fake-bid-ink)' }}>Top Net Sellers</span>
        <span style={{ color: 'var(--valid-ink)' }}>Top Net Buyers</span>
      </div>
      {Array.from({ length: rows }).map((_, i) => {
        const s = sellers[i];
        const b = buyers[i];
        const sw = s ? Math.max(6, Math.round((getVal(s) / maxAbs) * 100)) : 0;
        const bw = b ? Math.max(6, Math.round((getVal(b) / maxAbs) * 100)) : 0;
        return (
          <div key={i} className="grid grid-cols-2 gap-2 items-center text-[11px] tnum">
            {/* Seller left */}
            <div className="flex items-center justify-end gap-2">
              {s && (
                <>
                  <span className="font-mono-code font-bold" style={{ color: 'var(--text-primary)' }}>
                    {s.id_firm}
                  </span>
                  <span style={{ color: 'var(--fake-bid-ink)' }}>
                    {unit === 'net_lot' ? fmtSignedInt(s.net_volume_lot) : fmtCompactRp(s.net_value)}
                  </span>
                  <div className="w-24 flex justify-end">
                    <div
                      className="h-3 rounded-l-[3px]"
                      style={{ width: `${sw}%`, backgroundColor: 'var(--fake-bid-chart)' }}
                    />
                  </div>
                </>
              )}
            </div>
            {/* Buyer right */}
            <div className="flex items-center justify-start gap-2">
              {b && (
                <>
                  <div className="w-24 flex justify-start">
                    <div
                      className="h-3 rounded-r-[3px]"
                      style={{ width: `${bw}%`, backgroundColor: 'var(--valid-chart)' }}
                    />
                  </div>
                  <span style={{ color: 'var(--valid-ink)' }}>
                    {unit === 'net_lot' ? fmtSignedInt(b.net_volume_lot) : fmtCompactRp(b.net_value)}
                  </span>
                  <span className="font-mono-code font-bold ml-auto" style={{ color: 'var(--text-primary)' }}>
                    {b.id_firm}
                  </span>
                </>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}

function BrokerCompactTable({ brokers }: { brokers: StockBrokersResponse | null }) {
  const rows = (brokers?.rows ?? []).slice(0, 6);
  if (rows.length === 0) return null;

  return (
    <div className="space-y-1">
      <div className="overflow-x-auto">
        <table className="w-full text-[11px] border-collapse tnum">
          <thead>
            <tr style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}>
              <th className="text-left px-2 py-1 rounded-l-[4px]">Kode</th>
              <th className="text-left px-2 py-1">Nama Broker</th>
              <th className="text-right px-2 py-1">Net Lot</th>
              <th className="text-right px-2 py-1">Avg Price</th>
              <th className="text-right px-2 py-1 rounded-r-[4px]">vs Close</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.id_firm} style={{ borderBottom: '1px solid var(--border-subtle)' }}>
                <td className="px-2 py-1 font-mono-code font-bold" style={{ color: 'var(--text-primary)' }}>
                  {r.id_firm}
                </td>
                <td className="px-2 py-1 truncate max-w-[160px]" style={{ color: 'var(--text-secondary)' }}>
                  {fmtBrokerName(r.id_firm, r.firm_name)}
                </td>
                <td
                  className="px-2 py-1 text-right font-semibold"
                  style={{ color: r.net_volume_lot >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)' }}
                >
                  {fmtSignedInt(r.net_volume_lot)}
                </td>
                <td className="px-2 py-1 text-right" style={{ color: 'var(--text-primary)' }}>
                  {fmtInt(r.avg_price)}
                </td>
                <td className="px-2 py-1 text-right" style={{ color: 'var(--text-muted)' }}>
                  {fmtPct(r.avg_vs_close_pct)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
        Total {brokers?.total_brokers ?? rows.length} broker aktif pada tanggal ini
      </div>
    </div>
  );
}

function Pressure3aSection({
  header,
  detail,
}: {
  header: StockOverviewResponse['header'];
  detail: NonNullable<Extract<StockOverviewResponse, { mode: 'fallback_3a' }>['detail_3a']>;
}) {
  const ratioVal = detail.bid_offer_pressure_ratio.is_infinite_bid
    ? 4.0
    : Math.min(detail.bid_offer_pressure_ratio.value ?? 0, 4.0);
  const pctFill = Math.max(4, Math.min(100, (ratioVal / 4.0) * 100));
  const fbuy = header.foreign_buy_lot ?? 0;
  const fsell = header.foreign_sell_lot ?? 0;
  const nonreg = header.non_regular_volume_lot ?? 0;
  const maxBar = Math.max(1, fbuy, fsell, nonreg);

  return (
    <div className="space-y-4">
      <div>
        <div className="flex items-center justify-between text-xs mb-1.5">
          <span className="font-semibold" style={{ color: 'var(--text-secondary)' }}>
            BidOfferPressureRatio (Best Bid / Best Offer)
          </span>
          <span className="font-bold tnum" style={{ color: 'var(--valid-ink)' }}>
            {detail.bid_offer_pressure_ratio.display}
          </span>
        </div>
        <div
          className="relative h-5 rounded-[4px] overflow-hidden"
          style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
        >
          <div className="h-full" style={{ width: `${pctFill}%`, backgroundColor: 'var(--valid-chart)' }} />
          <div className="absolute top-0 bottom-0 w-px" style={{ left: '12.5%', backgroundColor: 'var(--border-strong)' }} />
          <div className="absolute top-0 bottom-0 w-px" style={{ left: '50%', backgroundColor: 'var(--valid-ink)' }} />
        </div>
        <div className="flex justify-between text-[11px] mt-1 tnum" style={{ color: 'var(--text-muted)' }}>
          <span>Best Bid {fmtInt(detail.best_bid)}</span>
          <span>0.5x · 2.0x</span>
          <span>Best Offer {fmtInt(detail.best_offer)}</span>
        </div>
      </div>

      <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

      <div className="space-y-2 text-xs tnum">
        <div className="flex items-center gap-3">
          <span className="w-24" style={{ color: 'var(--text-secondary)' }}>
            Foreign Buy
          </span>
          <div className="flex-1 h-3 rounded-[3px]" style={{ backgroundColor: 'var(--bg-subtle)' }}>
            <div
              className="h-full rounded-[3px]"
              style={{ width: `${(fbuy / maxBar) * 100}%`, backgroundColor: 'var(--valid-chart)' }}
            />
          </div>
          <span className="w-28 text-right font-semibold" style={{ color: 'var(--valid-ink)' }}>
            {fmtInt(fbuy)} lot
          </span>
        </div>
        <div className="flex items-center gap-3">
          <span className="w-24" style={{ color: 'var(--text-secondary)' }}>
            Foreign Sell
          </span>
          <div className="flex-1 h-3 rounded-[3px]" style={{ backgroundColor: 'var(--bg-subtle)' }}>
            <div
              className="h-full rounded-[3px]"
              style={{ width: `${(fsell / maxBar) * 100}%`, backgroundColor: 'var(--fake-bid-chart)' }}
            />
          </div>
          <span className="w-28 text-right font-semibold" style={{ color: 'var(--fake-bid-ink)' }}>
            {fmtInt(fsell)} lot
          </span>
        </div>
        <div className="flex items-center gap-3">
          <span className="w-24" style={{ color: 'var(--text-secondary)' }}>
            Non-Regular
          </span>
          <div className="flex-1 h-3 rounded-[3px]" style={{ backgroundColor: 'var(--bg-subtle)' }}>
            <div
              className="h-full rounded-[3px]"
              style={{ width: `${(nonreg / maxBar) * 100}%`, backgroundColor: 'var(--neutral-chart)' }}
            />
          </div>
          <span className="w-28 text-right font-semibold" style={{ color: 'var(--text-primary)' }}>
            {fmtDecimal(nonreg)} lot
          </span>
        </div>
      </div>
    </div>
  );
}

function MultiDayTrendChart({
  points,
  activeDate,
  hoverPoint,
  onHover,
  onSelectDate,
}: {
  points: StockHistoryPoint[];
  activeDate: number | null;
  hoverPoint: StockHistoryPoint | null;
  onHover: (p: StockHistoryPoint | null) => void;
  onSelectDate: (dk: number) => void;
}) {
  if (points.length === 0) {
    return (
      <div className="text-xs py-6" style={{ color: 'var(--text-muted)' }}>
        Belum ada riwayat multi-hari untuk rentang ini.
      </div>
    );
  }

  const W = 1040;
  const H = 152;
  const padL = 56;
  const padR = 54;
  const padT = 18;
  const padB = 26;

  const prices = points.map((p) => p.close_price).filter((v): v is number => v !== null);
  const minP = prices.length ? Math.min(...prices) * 0.99 : 0;
  const maxP = prices.length ? Math.max(...prices) * 1.01 : 100;
  const spanP = Math.max(1, maxP - minP);

  const flows = points.map((p) => Math.abs(p.net_foreign_flow ?? 0));
  const maxF = Math.max(1, ...flows);

  const toX = (i: number) =>
    points.length === 1 ? W / 2 : padL + (i / (points.length - 1)) * (W - padL - padR);
  const toY = (p: number) => H - padB - ((p - minP) / spanP) * (H - padT - padB);
  const yMid = (padT + H - padB) / 2;

  const polyPath = points
    .map((p, i) => (p.close_price !== null ? `${i === 0 ? 'M' : 'L'} ${toX(i)} ${toY(p.close_price)}` : ''))
    .filter(Boolean)
    .join(' ');

  const displayPoint = hoverPoint ?? points.find((p) => p.date_key === activeDate) ?? points[points.length - 1];

  return (
    <div className="relative">
      <svg viewBox={`0 0 ${W} ${H}`} className="w-full h-[160px]" onMouseLeave={() => onHover(null)}>
        <text x={padL - 8} y={padT + 4} textAnchor="end" fontSize="11" fill="var(--text-muted)" className="tnum">
          {fmtInt(maxP)}
        </text>
        <text x={padL - 8} y={yMid + 4} textAnchor="end" fontSize="11" fill="var(--text-muted)" className="tnum">
          {fmtInt((minP + maxP) / 2)}
        </text>
        <text x={padL - 8} y={H - padB + 4} textAnchor="end" fontSize="11" fill="var(--text-muted)" className="tnum">
          {fmtInt(minP)}
        </text>

        <line x1={padL} y1={padT} x2={W - padR} y2={padT} stroke="var(--border-subtle)" strokeDasharray="2 4" />
        <line x1={padL} y1={yMid} x2={W - padR} y2={yMid} stroke="var(--border-subtle)" strokeDasharray="2 4" />
        <line x1={padL} y1={H - padB} x2={W - padR} y2={H - padB} stroke="var(--border-strong)" />

        {points.map((p, i) => {
          const x = toX(i);
          const f = p.net_foreign_flow ?? 0;
          const bh = Math.min(42, Math.round((Math.abs(f) / maxF) * 42));
          return (
            <g key={p.date_key}>
              {f !== 0 && (
                <rect
                  x={x - 10}
                  y={f >= 0 ? yMid - bh : yMid}
                  width={20}
                  height={Math.max(2, bh)}
                  rx="2"
                  fill={f >= 0 ? 'var(--valid-bg)' : 'var(--fake-bid-bg)'}
                  stroke={f >= 0 ? 'var(--valid-border)' : 'var(--fake-bid-border)'}
                />
              )}
              <text
                x={x}
                y={H - 6}
                textAnchor="middle"
                fontSize="11"
                fontWeight={p.date_key === activeDate ? '600' : '400'}
                fill={p.date_key === activeDate ? 'var(--text-primary)' : 'var(--text-muted)'}
              >
                {fmtDateKeyShort(p.date_key).slice(0, 6)}
              </text>
            </g>
          );
        })}

        {polyPath && <path d={polyPath} fill="none" stroke="var(--accent-primary)" strokeWidth="2" />}

        {points.map((p, i) => {
          if (p.close_price === null) return null;
          const x = toX(i);
          const y = toY(p.close_price);
          const color = p.label ? ANOMALY_DISPLAY[p.label].chart : 'var(--accent-primary)';
          const isFocus = p.date_key === displayPoint?.date_key;
          return (
            <g
              key={`pt-${p.date_key}`}
              className="cursor-pointer"
              onMouseEnter={() => onHover(p)}
              onClick={() => onSelectDate(p.date_key)}
            >
              {isFocus && (
                <line x1={x} y1={padT} x2={x} y2={H - padB} stroke="var(--border-strong)" strokeDasharray="3 3" />
              )}
              <circle cx={x} cy={y} r={isFocus ? 5.5 : 4} fill={color} stroke="var(--bg-surface)" strokeWidth="2" />
            </g>
          );
        })}
      </svg>

      {displayPoint && (
        <div
          className="mt-1 flex flex-wrap items-center gap-4 px-3 py-1.5 rounded-[6px] text-xs tnum"
          style={{
            backgroundColor: 'var(--bg-subtle)',
            border: '1px solid var(--border-subtle)',
          }}
        >
          <span className="font-semibold" style={{ color: 'var(--text-primary)' }}>
            {fmtDateKeyShort(displayPoint.date_key)}
          </span>
          {displayPoint.label && <AnomalyBadge label={displayPoint.label} compact />}
          <span style={{ color: 'var(--text-secondary)' }}>
            Close: <strong style={{ color: 'var(--text-primary)' }}>{fmtPrice(displayPoint.close_price)}</strong>
          </span>
          <span style={{ color: 'var(--text-secondary)' }}>
            Net Foreign:{' '}
            <strong
              style={{
                color: (displayPoint.net_foreign_flow ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
              }}
            >
              {fmtSignedInt(displayPoint.net_foreign_flow)} lot
            </strong>
          </span>
          {displayPoint.top3_net_diff !== null && (
            <span style={{ color: 'var(--text-secondary)' }}>
              Top-3 Diff:{' '}
              <strong
                style={{
                  color: displayPoint.top3_net_diff >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
                }}
              >
                {fmtSignedInt(displayPoint.top3_net_diff)} lot
              </strong>
            </span>
          )}
        </div>
      )}
    </div>
  );
}
