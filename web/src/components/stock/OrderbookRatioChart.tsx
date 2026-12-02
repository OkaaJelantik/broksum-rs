import type { StockOverviewResponse } from '../../api/types';

export function OrderbookRatioChart({
  overview,
}: {
  overview: Extract<StockOverviewResponse, { mode: 'hybrid_3b' }>;
}) {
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
