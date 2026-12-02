import type { StockOverviewResponse } from '../../api/types';
import { ANOMALY_DISPLAY, fmtDecimal, fmtInt, fmtPct, fmtPrice, fmtSignedInt } from '../../utils/format';
import { AnomalyBadge } from '../AnomalyBadge';

export function StockHeaderPanel({ overview }: { overview: StockOverviewResponse }) {
  return (
    <>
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

      <div className="flex flex-wrap items-start justify-between gap-4">
        <div>
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="font-mono-code text-xl font-bold m-0" style={{ color: 'var(--text-primary)' }}>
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

      {overview.mode === 'hybrid_3b' && overview.detail_3b && (
        <div
          className="px-4 py-3 rounded-[8px] text-sm font-medium leading-relaxed"
          style={{
            backgroundColor: ANOMALY_DISPLAY[overview.detail_3b.label].bg,
            border: `1px solid ${ANOMALY_DISPLAY[overview.detail_3b.label].border}`,
            color: ANOMALY_DISPLAY[overview.detail_3b.label].ink,
          }}
        >
          <span className="font-bold mr-1.5">{ANOMALY_DISPLAY[overview.detail_3b.label].symbol}</span>
          {overview.detail_3b.plain_summary}
        </div>
      )}
    </>
  );
}
