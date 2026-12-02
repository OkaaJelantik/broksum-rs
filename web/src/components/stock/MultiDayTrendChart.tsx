import type { StockHistoryPoint } from '../../api/types';
import { ANOMALY_DISPLAY, fmtDateKeyShort, fmtInt, fmtPrice, fmtSignedInt } from '../../utils/format';
import { AnomalyBadge } from '../AnomalyBadge';

export function MultiDayTrendChart({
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
