import { useEffect, useState } from 'react';
import { api } from '../api/client';
import type { HealthWarehouseResponse } from '../api/types';
import { EmptyWarehouseState } from '../components/EmptyStates';
import { fmtBytes, fmtDateKeyShort, fmtDecimal, fmtInt } from '../utils/format';

export function PipelineHealthPage() {
  const [health, setHealth] = useState<HealthWarehouseResponse | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let active = true;
    api
      .getHealthWarehouse(14)
      .then((res) => {
        if (active) setHealth(res);
      })
      .catch(() => {
        if (active) setHealth(null);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, []);

  if (loading) {
    return (
      <div className="p-8 text-sm" style={{ color: 'var(--text-muted)' }}>
        Memuat audit Data Warehouse...
      </div>
    );
  }

  if (!health) {
    return <EmptyWarehouseState />;
  }

  const dims = health.table_counts.filter((t) => t.category === 'Dimensi');
  const facts = health.table_counts.filter((t) => t.category === 'Fakta');
  const capPct = Math.min(100, (health.quota.used_hits / Math.max(1, health.quota.free_tier_ceiling)) * 100);
  const capTickPct = Math.min(100, (health.quota.operational_cap / Math.max(1, health.quota.free_tier_ceiling)) * 100);

  return (
    <main className="p-5 space-y-4 max-w-[1440px] mx-auto">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-xl font-bold m-0" style={{ color: 'var(--text-primary)' }}>
          Data Warehouse &amp; Pipeline Health
        </h1>
        <span className="text-xs" style={{ color: 'var(--text-muted)' }}>
          Audit kepatuhan kuota api.co.id, kelengkapan 5 slot harian, hari libur bursa, dan Star Schema DuckDB
        </span>
      </div>

      {!health.warehouse_ready && <EmptyWarehouseState />}

      {/* Top Row: Mode & Preflight + Linear Quota Bar */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <section className="p-4 panel-surface space-y-3">
          <div className="flex items-start justify-between gap-2">
            <div>
              <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                Status Mode &amp; Preflight
              </h2>
              <div className="text-[11px] font-mono-code mt-0.5" style={{ color: 'var(--text-muted)' }}>
                pipeline_state.json
              </div>
            </div>
            <span
              className="px-2.5 py-0.5 rounded-full text-[11px] font-bold"
              style={{
                backgroundColor:
                  health.pipeline.mode === 'hybrid_3b'
                    ? 'var(--valid-bg)'
                    : health.pipeline.mode === 'fallback_3a'
                      ? 'var(--fake-offer-bg)'
                      : 'var(--incomplete-bg)',
                border: `1px solid ${
                  health.pipeline.mode === 'hybrid_3b'
                    ? 'var(--valid-border)'
                    : health.pipeline.mode === 'fallback_3a'
                      ? 'var(--fake-offer-border)'
                      : 'var(--incomplete-border)'
                }`,
                color:
                  health.pipeline.mode === 'hybrid_3b'
                    ? 'var(--valid-ink)'
                    : health.pipeline.mode === 'fallback_3a'
                      ? 'var(--fake-offer-ink)'
                      : 'var(--incomplete-ink)',
              }}
            >
              {health.pipeline.mode.toUpperCase()}
            </span>
          </div>

          <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

          <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 text-xs">
            <div>
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Terverifikasi
              </div>
              <div className="font-semibold mt-0.5 tnum">
                {health.pipeline.verified_at_wib ? health.pipeline.verified_at_wib.slice(0, 16).replace('T', ' ') : '—'}
              </div>
            </div>
            <div>
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Kedalaman S1
              </div>
              <div className="font-semibold mt-0.5 tnum">
                {health.pipeline.orderbook_depth_levels ? `${health.pipeline.orderbook_depth_levels} level` : '—'}
              </div>
            </div>
            <div>
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Probe S1 &amp; S2
              </div>
              <div className="font-semibold mt-0.5 tnum" style={{ color: 'var(--valid-ink)' }}>
                S1 {health.pipeline.s1_status ?? '—'} · S2 {health.pipeline.s2_status ?? '—'}
              </div>
            </div>
            <div>
              <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                Koneksi Web DB
              </div>
              <div className="font-semibold mt-0.5" style={{ color: 'var(--accent-primary)' }}>
                Ephemeral RO
              </div>
            </div>
          </div>

          <div style={{ borderTop: '1px solid var(--border-subtle)' }} />
          <div className="text-xs" style={{ color: 'var(--text-secondary)' }}>
            {health.pipeline.reason ?? 'Nol panggilan API eksternal dari web server.'}
          </div>
        </section>

        <section className="p-4 panel-surface space-y-3">
          <div className="flex items-start justify-between gap-2">
            <div>
              <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
                Kuota Bulanan api.co.id ({health.quota.month_key})
              </h2>
              <div className="text-[11px] font-mono-code mt-0.5" style={{ color: 'var(--text-muted)' }}>
                quota_state.json · Free tier ceiling {health.quota.free_tier_ceiling} hit/bln
              </div>
            </div>
            <div className="text-sm font-bold tnum" style={{ color: 'var(--text-primary)' }}>
              {health.quota.used_hits} / {health.quota.operational_cap} cap ({fmtDecimal(health.quota.pct_used, 1)}%)
            </div>
          </div>

          <div className="relative pt-1 pb-2">
            <div
              className="h-4 rounded-[4px] overflow-hidden"
              style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
            >
              <div
                className="h-full"
                style={{ width: `${capPct}%`, backgroundColor: 'var(--accent-primary)' }}
              />
            </div>
            <div
              className="absolute top-0 bottom-1 w-0.5"
              style={{ left: `${capTickPct}%`, backgroundColor: 'var(--fake-offer-ink)' }}
              title={`Operational Cap ${health.quota.operational_cap}`}
            />
            <div className="flex justify-between text-[11px] mt-1 tnum" style={{ color: 'var(--text-muted)' }}>
              <span>0</span>
              <span style={{ color: 'var(--accent-primary)', fontWeight: 600 }}>
                {health.quota.used_hits} terpakai
              </span>
              <span style={{ color: 'var(--fake-offer-ink)', fontWeight: 600 }}>
                Cap {health.quota.operational_cap}
              </span>
              <span>{health.quota.free_tier_ceiling}</span>
            </div>
          </div>

          <div style={{ borderTop: '1px solid var(--border-subtle)' }} />
          <div className="flex flex-wrap justify-between gap-2 text-xs tnum">
            <span style={{ color: 'var(--text-primary)', fontWeight: 600 }}>
              Estimasi sisa: {health.quota.remaining_hits} hit (~{fmtDecimal(health.quota.estimated_trading_days_left, 1)}{' '}
              hari bursa · {health.quota.hits_per_trading_day} hit/hari)
            </span>
            <span style={{ color: 'var(--text-muted)' }}>Buffer aman: +50 hit manual</span>
          </div>
        </section>
      </div>

      {/* Bottom Row: Slot Matrix (60%) + 9-Table Audit (40%) */}
      <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
        <section className="xl:col-span-7 p-4 panel-surface space-y-3">
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
              Matriks Kelengkapan 5 Slot &amp; Hari Libur
            </h2>
            <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
              Dim_Date + _manifest.jsonl (fallback fakta DuckDB)
            </span>
          </div>

          <div className="overflow-x-auto">
            <table className="w-full text-xs border-collapse tnum">
              <thead>
                <tr style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}>
                  <th className="text-left px-2.5 py-2">Tanggal (WIB)</th>
                  <th className="text-left px-2.5 py-2">Status Bursa</th>
                  <th className="text-center px-2 py-2">08:55 S1</th>
                  <th className="text-center px-2 py-2">12:00 S1</th>
                  <th className="text-center px-2 py-2">15:55 S1</th>
                  <th className="text-center px-2 py-2">16:30 S2</th>
                  <th className="text-center px-2 py-2">21:55 S3+4</th>
                </tr>
              </thead>
              <tbody>
                {health.slot_matrix.map((row) => (
                  <tr key={row.date_key} style={{ borderBottom: '1px solid var(--border-subtle)' }}>
                    <td className="px-2.5 py-2 font-medium">
                      {fmtDateKeyShort(row.date_key)} ({row.day_of_week.slice(0, 3)})
                    </td>
                    <td className="px-2.5 py-2">
                      {row.is_trading_day ? (
                        <span
                          className="px-2 py-0.5 rounded-full text-[11px] font-semibold"
                          style={{
                            backgroundColor: 'var(--valid-bg)',
                            border: '1px solid var(--valid-border)',
                            color: 'var(--valid-ink)',
                          }}
                        >
                          Hari Bursa
                        </span>
                      ) : (
                        <span
                          className="px-2 py-0.5 rounded-full text-[11px] font-semibold"
                          style={{
                            backgroundColor: 'var(--incomplete-bg)',
                            border: '1px solid var(--incomplete-border)',
                            color: 'var(--incomplete-ink)',
                          }}
                        >
                          — Hari Libur / Non-Bursa
                        </span>
                      )}
                    </td>
                    {[row.pre_open, row.mid_day, row.pre_close, row.eod_broksum, row.eod_idx].map((st, idx) => (
                      <td key={idx} className="px-2 py-2 text-center">
                        {st === 'ok' ? (
                          <span style={{ color: 'var(--valid-ink)' }}>●</span>
                        ) : st === 'holiday' ? (
                          <span style={{ color: 'var(--text-muted)' }}>—</span>
                        ) : st === 'skipped_3a' ? (
                          <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                            3A
                          </span>
                        ) : (
                          <span className="text-[11px] font-semibold" style={{ color: 'var(--fake-offer-ink)' }}>
                            ○ N/A
                          </span>
                        )}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>

        <section className="xl:col-span-5 p-4 panel-surface space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
              Audit 9 Tabel Star Schema
            </h2>
            <span
              className="px-2.5 py-1 rounded-[6px] font-mono-code text-[11px] font-semibold tnum"
              style={{
                backgroundColor: 'var(--bg-subtle)',
                border: '1px solid var(--border-subtle)',
                color: 'var(--accent-primary)',
              }}
            >
              idx_dw.duckdb · {fmtBytes(health.db_size_bytes)}
            </span>
          </div>

          <div className="space-y-2">
            <div className="text-xs font-semibold" style={{ color: 'var(--text-secondary)' }}>
              5 Tabel Dimensi
            </div>
            <table className="w-full text-xs border-collapse tnum">
              <tbody>
                {dims.map((t) => (
                  <tr key={t.table_name} style={{ borderBottom: '1px solid var(--border-subtle)' }}>
                    <td className="py-1.5 font-mono-code font-semibold">{t.table_name}</td>
                    <td className="py-1.5 text-right font-bold">{fmtInt(t.row_count)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <div className="space-y-2 pt-1">
            <div className="text-xs font-semibold" style={{ color: 'var(--text-secondary)' }}>
              4 Tabel Fakta (Satuan Lot)
            </div>
            <table className="w-full text-xs border-collapse tnum">
              <tbody>
                {facts.map((t) => (
                  <tr key={t.table_name} style={{ borderBottom: '1px solid var(--border-subtle)' }}>
                    <td className="py-1.5 font-mono-code font-semibold">{t.table_name}</td>
                    <td className="py-1.5 text-right font-bold">{fmtInt(t.row_count)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <div className="pt-1 font-mono-code text-[11px] space-y-1" style={{ color: 'var(--valid-ink)' }}>
            <div>✓ vw_orderbook_ratio_3b</div>
            <div>✓ vw_daily_anomaly_3b</div>
            <div>✓ vw_daily_market_3a</div>
          </div>
        </section>
      </div>
    </main>
  );
}
