import { useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { api } from '../api/client';
import type { AnomalyLabel, WatchlistAnomaliesResponse } from '../api/types';
import { AnomalyBadge } from '../components/AnomalyBadge';
import { EmptyWarehouseState, HolidayEmptyState, UnverifiedBanner } from '../components/EmptyStates';
import {
  Scatter3aChart,
  Scatter3bChart,
  WatchlistComparisonBars,
} from '../components/radar/RadarCharts';
import { useOlap } from '../context/OlapContext';
import { ANOMALY_DISPLAY, fmtDateKeyShort, fmtDecimal, fmtInt, fmtPct, fmtSignedInt } from '../utils/format';

export function RadarAnomaliPage() {
  const { meta, selectedDate, loadingMeta } = useOlap();
  const navigate = useNavigate();

  const [data, setData] = useState<WatchlistAnomaliesResponse | null>(null);
  const [labelFilter, setLabelFilter] = useState<AnomalyLabel | 'ALL'>('ALL');
  const [barMetric, setBarMetric] = useState<'net_foreign' | 'top3_diff'>('net_foreign');
  const [search, setSearch] = useState('');
  const [hoverCode, setHoverCode] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!meta?.warehouse_ready || !selectedDate) return;
    let active = true;
    setLoading(true);
    api
      .getWatchlistAnomalies(selectedDate)
      .then((res) => {
        if (active) setData(res);
      })
      .catch(() => {
        if (active) setData(null);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [meta?.warehouse_ready, selectedDate]);

  const filtered3b = useMemo(() => {
    if (data?.mode !== 'hybrid_3b') return [];
    const q = search.trim().toLowerCase();
    return data.rows_3b.filter((r) => {
      if (labelFilter !== 'ALL' && r.label !== labelFilter) return false;
      if (q && !r.stock_code.toLowerCase().includes(q) && !(r.stock_name ?? '').toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
  }, [data, labelFilter, search]);

  const filtered3a = useMemo(() => {
    if (data?.mode !== 'fallback_3a') return [];
    const q = search.trim().toLowerCase();
    return data.rows_3a.filter(
      (r) =>
        !q || r.stock_code.toLowerCase().includes(q) || (r.stock_name ?? '').toLowerCase().includes(q)
    );
  }, [data, search]);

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
  if (data && 'is_trading_day' in data && !data.is_trading_day) {
    return <HolidayEmptyState dateLabel={fmtDateKeyShort(selectedDate)} />;
  }

  return (
    <main className="p-5 space-y-4 max-w-[1440px] mx-auto">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-xl font-bold m-0" style={{ color: 'var(--text-primary)' }}>
          {data?.mode === 'fallback_3a'
            ? 'Watchlist Pressure & Flow (Mode 3A)'
            : 'Radar Anomali Watchlist (15 Saham)'}
        </h1>
        <span className="text-xs" style={{ color: 'var(--text-muted)' }}>
          {data?.mode === 'fallback_3a'
            ? 'Sumber: vw_daily_market_3a · Tanpa label anomali sintetis'
            : 'Klasifikasi deterministik vw_daily_anomaly_3b · Klik badge atau titik untuk menyaring & membuka detail saham'}
        </span>
      </div>

      {data?.mode === 'unverified' && <UnverifiedBanner notice={data.notice} />}

      {loading && !data && (
        <div className="p-6 panel-surface text-sm" style={{ color: 'var(--text-muted)' }}>
          Memuat radar anomali...
        </div>
      )}

      {/* Mode 3B */}
      {data?.mode === 'hybrid_3b' && (
        <>
          {/* 6-col KPI Filter Strip */}
          <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-3">
            {(
              [
                'VALID_ACCUMULATION',
                'POTENTIAL_FAKE_BID',
                'POTENTIAL_FAKE_OFFER',
                'NEUTRAL',
                'INCOMPLETE_DATA',
              ] as AnomalyLabel[]
            ).map((lbl) => {
              const disp = ANOMALY_DISPLAY[lbl];
              const active = labelFilter === lbl;
              const cnt = data.label_counts[lbl] ?? 0;
              return (
                <button
                  key={lbl}
                  type="button"
                  onClick={() => setLabelFilter((cur) => (cur === lbl ? 'ALL' : lbl))}
                  className="p-3 rounded-[8px] text-left cursor-pointer btn-transition"
                  style={{
                    backgroundColor: active ? disp.bg : 'var(--bg-surface)',
                    border: `1px solid ${active ? disp.border : 'var(--border-subtle)'}`,
                  }}
                >
                  <div className="text-[11px] font-semibold" style={{ color: disp.ink }}>
                    {disp.symbol} {disp.text}
                  </div>
                  <div className="flex items-baseline justify-between mt-1">
                    <span className="text-lg font-bold tnum" style={{ color: 'var(--text-primary)' }}>
                      {cnt}
                    </span>
                    <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                      emiten
                    </span>
                  </div>
                </button>
              );
            })}

            <div className="p-3 panel-surface">
              <div className="text-[11px] font-semibold" style={{ color: 'var(--text-secondary)' }}>
                Net Foreign Watchlist
              </div>
              <div className="flex items-baseline justify-between mt-1">
                <span
                  className="text-lg font-bold tnum"
                  style={{ color: data.net_foreign_total >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)' }}
                >
                  {fmtSignedInt(data.net_foreign_total)}
                </span>
                <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                  lot
                </span>
              </div>
            </div>
          </div>

          {/* Middle Row: Scatter Quadrant (62%) + 15-stock bar (38%) */}
          <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
            <section className="xl:col-span-7 p-4 panel-surface space-y-2">
              <div>
                <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                  Kuadran Niat vs. Realisasi
                </h2>
                <p className="text-[11px] m-0 mt-0.5" style={{ color: 'var(--text-muted)' }}>
                  X: Rata-rata Bid/Offer Ratio (0.5x &amp; 2.0x · sentinel ∞ di-cap) · Y: Top3NetBuy − Top3NetSell (lot)
                </p>
              </div>
              <Scatter3bChart
                rows={data.rows_3b}
                hoverCode={hoverCode}
                onHover={setHoverCode}
                onSelect={(code) => navigate(`/stocks/${code}`)}
              />
            </section>

            <section className="xl:col-span-5 p-4 panel-surface space-y-3">
              <div className="flex items-center justify-between gap-2">
                <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                  Perbandingan 15 Watchlist
                </h2>
                <div
                  className="flex p-[2px] rounded-[6px]"
                  style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
                >
                  {(
                    [
                      ['net_foreign', 'Net Foreign'],
                      ['top3_diff', 'Top-3 Diff'],
                    ] as const
                  ).map(([m, lbl]) => (
                    <button
                      key={m}
                      type="button"
                      onClick={() => setBarMetric(m)}
                      className="px-2 py-0.5 rounded-[4px] text-[11px] cursor-pointer btn-transition"
                      style={{
                        backgroundColor: barMetric === m ? 'var(--bg-surface)' : 'transparent',
                        color: barMetric === m ? 'var(--accent-primary)' : 'var(--text-secondary)',
                        fontWeight: barMetric === m ? 600 : 500,
                      }}
                    >
                      {lbl}
                    </button>
                  ))}
                </div>
              </div>

              <WatchlistComparisonBars
                rows={data.rows_3b}
                metric={barMetric}
                onSelect={(code) => navigate(`/stocks/${code}`)}
              />
            </section>
          </div>

          {/* Full OLAP Table vw_daily_anomaly_3b */}
          <section className="p-4 panel-surface space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-3">
                <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                  Tabel OLAP Lengkap (<span className="font-mono-code text-sm">vw_daily_anomaly_3b</span>)
                </h2>
                {labelFilter !== 'ALL' && (
                  <button
                    type="button"
                    onClick={() => setLabelFilter('ALL')}
                    className="text-xs px-2 py-0.5 rounded-[4px] cursor-pointer"
                    style={{
                      backgroundColor: 'var(--accent-soft)',
                      color: 'var(--accent-primary)',
                    }}
                  >
                    Reset Filter
                  </button>
                )}
              </div>
              <input
                type="text"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="Cari kode/nama di watchlist..."
                className="px-3 h-[30px] rounded-[6px] text-xs outline-none w-56"
                style={{
                  backgroundColor: 'var(--bg-subtle)',
                  border: '1px solid var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>

            <div className="overflow-x-auto">
              <table className="w-full text-xs border-collapse tnum">
                <thead>
                  <tr style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}>
                    <th className="text-left px-2.5 py-2">Emiten</th>
                    <th className="text-right px-2.5 py-2">08:55</th>
                    <th className="text-right px-2.5 py-2">12:00</th>
                    <th className="text-right px-2.5 py-2">15:55</th>
                    <th className="text-right px-2.5 py-2">Top-3 Buy</th>
                    <th className="text-right px-2.5 py-2">Top-3 Sell</th>
                    <th className="text-right px-2.5 py-2">Net Foreign</th>
                    <th className="text-right px-2.5 py-2">Close</th>
                    <th className="text-right px-2.5 py-2">% Chg</th>
                    <th className="text-left px-2.5 py-2">Label Anomali</th>
                    <th className="text-left px-2.5 py-2">Ringkasan</th>
                  </tr>
                </thead>
                <tbody>
                  {filtered3b.map((r) => (
                    <tr
                      key={r.stock_code}
                      onClick={() => navigate(`/stocks/${r.stock_code}`)}
                      className="cursor-pointer hover:opacity-90"
                      style={{ borderBottom: '1px solid var(--border-subtle)' }}
                    >
                      <td className="px-2.5 py-2 font-mono-code font-bold" style={{ color: 'var(--text-primary)' }}>
                        {r.stock_code}
                      </td>
                      <td
                        className="px-2.5 py-2 text-right font-semibold"
                        style={{
                          color: r.bid_offer_ratio_pre_open.is_infinite_bid
                            ? 'var(--fake-bid-ink)'
                            : 'var(--text-primary)',
                        }}
                      >
                        {r.bid_offer_ratio_pre_open.display}
                      </td>
                      <td className="px-2.5 py-2 text-right" style={{ color: 'var(--text-primary)' }}>
                        {r.bid_offer_ratio_mid_day.display}
                      </td>
                      <td className="px-2.5 py-2 text-right" style={{ color: 'var(--text-primary)' }}>
                        {r.bid_offer_ratio_pre_close.display}
                      </td>
                      <td className="px-2.5 py-2 text-right" style={{ color: 'var(--valid-ink)' }}>
                        +{fmtInt(r.top3_net_buy)}
                      </td>
                      <td className="px-2.5 py-2 text-right" style={{ color: 'var(--fake-bid-ink)' }}>
                        -{fmtInt(r.top3_net_sell)}
                      </td>
                      <td
                        className="px-2.5 py-2 text-right font-semibold"
                        style={{
                          color: (r.net_foreign_flow ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
                        }}
                      >
                        {fmtSignedInt(r.net_foreign_flow)}
                      </td>
                      <td className="px-2.5 py-2 text-right font-semibold" style={{ color: 'var(--text-primary)' }}>
                        {fmtInt(r.close_price)}
                      </td>
                      <td
                        className="px-2.5 py-2 text-right font-semibold"
                        style={{
                          color:
                            (r.change_pct ?? 0) > 0
                              ? 'var(--valid-ink)'
                              : (r.change_pct ?? 0) < 0
                                ? 'var(--fake-bid-ink)'
                                : 'var(--text-muted)',
                        }}
                      >
                        {fmtPct(r.change_pct)}
                      </td>
                      <td className="px-2.5 py-2">
                        <AnomalyBadge label={r.label} />
                      </td>
                      <td className="px-2.5 py-2 max-w-[260px] truncate" style={{ color: 'var(--text-secondary)' }}>
                        {r.plain_summary}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>
        </>
      )}

      {/* Mode 3A Adaptive View */}
      {data?.mode === 'fallback_3a' && (
        <>
          <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Bid-Dominant (≥ 2.0x)
              </div>
              <div className="text-lg font-bold tnum mt-1" style={{ color: 'var(--valid-ink)' }}>
                {data.summary_3a.bid_dominant_count} emiten
              </div>
            </div>
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Offer-Dominant (≤ 0.5x)
              </div>
              <div className="text-lg font-bold tnum mt-1" style={{ color: 'var(--fake-bid-ink)' }}>
                {data.summary_3a.offer_dominant_count} emiten
              </div>
            </div>
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Net Foreign Watchlist
              </div>
              <div
                className="text-lg font-bold tnum mt-1"
                style={{
                  color: data.summary_3a.net_foreign_total >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
                }}
              >
                {fmtSignedInt(data.summary_3a.net_foreign_total)} lot
              </div>
            </div>
            <div className="p-3 panel-surface">
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Market Top Broker Share
              </div>
              <div className="text-lg font-bold tnum mt-1" style={{ color: 'var(--text-primary)' }}>
                {fmtDecimal(data.summary_3a.market_top_broker_share_pct)}% (
                <span className="font-mono-code">{data.summary_3a.market_top_broker_id_firm ?? '—'}</span>)
              </div>
            </div>
          </div>

          <section className="p-4 panel-surface space-y-2">
            <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
              Scatter 3A: BidOfferPressureRatio (X) vs NetForeignFlow (Y)
            </h2>
            <Scatter3aChart
              rows={data.rows_3a}
              onSelect={(code) => navigate(`/stocks/${code}`)}
            />
          </section>

          <section className="p-4 panel-surface space-y-3">
            <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
              Tabel Watchlist 3A (<span className="font-mono-code text-sm">vw_daily_market_3a</span>)
            </h2>
            <div className="overflow-x-auto">
              <table className="w-full text-xs border-collapse tnum">
                <thead>
                  <tr style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}>
                    <th className="text-left px-2.5 py-2">Kode</th>
                    <th className="text-right px-2.5 py-2">Close</th>
                    <th className="text-right px-2.5 py-2">% Chg</th>
                    <th className="text-right px-2.5 py-2">Pressure Ratio</th>
                    <th className="text-right px-2.5 py-2">Net Foreign</th>
                    <th className="text-right px-2.5 py-2">Non-Reg Lot</th>
                  </tr>
                </thead>
                <tbody>
                  {filtered3a.map((r) => (
                    <tr
                      key={r.stock_code}
                      onClick={() => navigate(`/stocks/${r.stock_code}`)}
                      className="cursor-pointer hover:opacity-90"
                      style={{ borderBottom: '1px solid var(--border-subtle)' }}
                    >
                      <td className="px-2.5 py-2 font-mono-code font-bold">{r.stock_code}</td>
                      <td className="px-2.5 py-2 text-right font-semibold">{fmtInt(r.close_price)}</td>
                      <td
                        className="px-2.5 py-2 text-right font-semibold"
                        style={{
                          color: (r.change_pct ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
                        }}
                      >
                        {fmtPct(r.change_pct)}
                      </td>
                      <td className="px-2.5 py-2 text-right font-semibold">
                        {r.bid_offer_pressure_ratio.display}
                      </td>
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
          </section>
        </>
      )}
    </main>
  );
}
