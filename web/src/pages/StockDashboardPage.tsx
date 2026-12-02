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
import { EmptyWarehouseState, HolidayEmptyState, UnverifiedBanner } from '../components/EmptyStates';
import { BrokerAnalysisPanel } from '../components/stock/BrokerAnalysisPanel';
import { DepthLadderTable } from '../components/stock/DepthLadderTable';
import { MultiDayTrendChart } from '../components/stock/MultiDayTrendChart';
import { OrderbookRatioChart } from '../components/stock/OrderbookRatioChart';
import { Pressure3aSection } from '../components/stock/Pressure3aSection';
import { StockHeaderPanel } from '../components/stock/StockHeaderPanel';
import { WatchlistSidebar } from '../components/stock/WatchlistSidebar';
import { useOlap } from '../context/OlapContext';
import { fmtBrokerName, fmtCompactRp, fmtDateKeyShort, fmtDecimal } from '../utils/format';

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
      <WatchlistSidebar
        mode={wlData?.mode}
        items={filteredWatchlist}
        selectedDate={selectedDate}
        activeCode={activeCode}
        filter={wlFilter}
        onFilterChange={setWlFilter}
        onSelectStock={handleSelectStock}
      />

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
            <StockHeaderPanel overview={overview} />

            {overview.mode === 'hybrid_3b' ? (
              <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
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

                  <OrderbookRatioChart overview={overview} />

                  <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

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

                <BrokerAnalysisPanel
                  brokers={brokers}
                  brokerUnit={brokerUnit}
                  onChangeUnit={setBrokerUnit}
                />
              </div>
            ) : (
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
