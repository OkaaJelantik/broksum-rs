import { useMemo } from 'react';
import type { WatchlistAnomaly3bItem, WatchlistMarket3aItem } from '../../api/types';
import { ANOMALY_DISPLAY, fmtSignedInt } from '../../utils/format';
import { AnomalyBadge } from '../AnomalyBadge';

export function avgRatio(r: WatchlistAnomaly3bItem): { val: number; isInf: boolean } {
  const slots = [r.bid_offer_ratio_pre_open, r.bid_offer_ratio_mid_day, r.bid_offer_ratio_pre_close];
  if (slots.some((s) => s.is_infinite_bid)) return { val: 3.5, isInf: true };
  const nums = slots.map((s) => s.value).filter((v): v is number => v !== null);
  if (nums.length === 0) return { val: 1.0, isInf: false };
  return { val: Math.min(3.5, nums.reduce((a, b) => a + b, 0) / nums.length), isInf: false };
}

export function Scatter3bChart({
  rows,
  hoverCode,
  onHover,
  onSelect,
}: {
  rows: WatchlistAnomaly3bItem[];
  hoverCode: string | null;
  onHover: (c: string | null) => void;
  onSelect: (c: string) => void;
}) {
  const W = 760;
  const H = 260;
  const padL = 56;
  const padR = 26;
  const padT = 18;
  const padB = 26;

  const diffs = rows.map((r) => r.top3_net_diff);
  const minY = Math.min(-10000, ...diffs) * 1.15;
  const maxY = Math.max(10000, ...diffs) * 1.15;
  const spanY = Math.max(1, maxY - minY);

  const maxX = 3.6;
  const toX = (v: number) => padL + (Math.min(v, maxX) / maxX) * (W - padL - padR);
  const toY = (v: number) => H - padB - ((v - minY) / spanY) * (H - padT - padB);

  const yZero = toY(0);
  const x05 = toX(0.5);
  const x20 = toX(2.0);
  const xInf = toX(3.5);
  const hovered = rows.find((r) => r.stock_code === hoverCode);

  return (
    <div className="relative">
      <svg viewBox={`0 0 ${W} ${H}`} className="w-full h-[265px]" onMouseLeave={() => onHover(null)}>
        <line x1={padL} y1={yZero} x2={W - padR} y2={yZero} stroke="var(--border-strong)" />
        <line x1={padL} y1={H - padB} x2={W - padR} y2={H - padB} stroke="var(--border-strong)" />
        <line x1={x05} y1={padT} x2={x05} y2={H - padB} stroke="var(--border-strong)" strokeDasharray="4 3" />
        <line x1={x20} y1={padT} x2={x20} y2={H - padB} stroke="var(--valid-border)" strokeDasharray="4 3" />
        <line x1={xInf} y1={padT} x2={xInf} y2={H - padB} stroke="var(--fake-bid-border)" strokeDasharray="3 3" />

        <text x={padL - 8} y={padT + 6} textAnchor="end" fontSize="11" fill="var(--text-muted)" className="tnum">
          {fmtSignedInt(maxY)}
        </text>
        <text x={padL - 8} y={yZero + 4} textAnchor="end" fontSize="11" fontWeight="600" fill="var(--text-primary)">
          0
        </text>
        <text x={padL - 8} y={H - padB + 2} textAnchor="end" fontSize="11" fill="var(--text-muted)" className="tnum">
          {fmtSignedInt(minY)}
        </text>

        <text x={x05} y={H - 6} textAnchor="middle" fontSize="11" fill="var(--text-secondary)">
          0.5x
        </text>
        <text x={x20} y={H - 6} textAnchor="middle" fontSize="11" fontWeight="600" fill="var(--valid-ink)">
          2.0x
        </text>
        <text x={xInf - 10} y={H - 6} textAnchor="middle" fontSize="11" fontWeight="600" fill="var(--fake-bid-ink)">
          ∞ Cap
        </text>

        {rows.map((r) => {
          const { val, isInf } = avgRatio(r);
          const cx = isInf ? xInf : toX(val);
          const cy = toY(r.top3_net_diff);
          const disp = ANOMALY_DISPLAY[r.label] ?? ANOMALY_DISPLAY.NEUTRAL;
          const isHov = r.stock_code === hoverCode;
          return (
            <g
              key={r.stock_code}
              className="cursor-pointer"
              onMouseEnter={() => onHover(r.stock_code)}
              onClick={() => onSelect(r.stock_code)}
            >
              <circle
                cx={cx}
                cy={cy}
                r={isHov ? 6.5 : 5}
                fill={disp.chart}
                stroke="var(--bg-surface)"
                strokeWidth="1.5"
              />
              <text
                x={isInf ? cx - 34 : cx + 8}
                y={cy + 3}
                fontSize="11"
                fontWeight="600"
                fill="var(--text-primary)"
                className="font-mono-code"
              >
                {r.stock_code}
              </text>
            </g>
          );
        })}
      </svg>

      {hovered && (
        <div
          className="mt-1 flex flex-wrap items-center gap-3 px-3 py-1.5 rounded-[6px] text-xs tnum"
          style={{
            backgroundColor: 'var(--bg-surface)',
            border: '1px solid var(--border-strong)',
          }}
        >
          <span className="font-mono-code font-bold">{hovered.stock_code}</span>
          <AnomalyBadge label={hovered.label} compact />
          <span style={{ color: 'var(--text-secondary)' }}>
            Rasio: {hovered.bid_offer_ratio_pre_open.display} / {hovered.bid_offer_ratio_mid_day.display} /{' '}
            {hovered.bid_offer_ratio_pre_close.display}
          </span>
          <span style={{ color: 'var(--text-secondary)' }}>
            Top-3 Diff: <strong>{fmtSignedInt(hovered.top3_net_diff)} lot</strong>
          </span>
        </div>
      )}
    </div>
  );
}

export function WatchlistComparisonBars({
  rows,
  metric,
  onSelect,
}: {
  rows: WatchlistAnomaly3bItem[];
  metric: 'net_foreign' | 'top3_diff';
  onSelect: (code: string) => void;
}) {
  const sorted = useMemo(() => {
    return [...rows].sort((a, b) => {
      const va = metric === 'net_foreign' ? a.net_foreign_flow ?? 0 : a.top3_net_diff;
      const vb = metric === 'net_foreign' ? b.net_foreign_flow ?? 0 : b.top3_net_diff;
      return vb - va;
    });
  }, [rows, metric]);

  const maxAbs = Math.max(
    1,
    ...sorted.map((r) => Math.abs(metric === 'net_foreign' ? r.net_foreign_flow ?? 0 : r.top3_net_diff))
  );

  return (
    <div className="space-y-1">
      {sorted.map((r) => {
        const val = metric === 'net_foreign' ? r.net_foreign_flow ?? 0 : r.top3_net_diff;
        const pct = Math.max(3, Math.round((Math.abs(val) / maxAbs) * 100));
        const pos = val >= 0;
        return (
          <button
            key={r.stock_code}
            type="button"
            onClick={() => onSelect(r.stock_code)}
            className="w-full flex items-center gap-2 text-[11px] tnum py-0.5 px-1 rounded-[4px] cursor-pointer hover:opacity-85"
          >
            <span className="w-11 text-left font-mono-code font-bold" style={{ color: 'var(--text-primary)' }}>
              {r.stock_code}
            </span>
            <div className="flex-1 grid grid-cols-2 items-center">
              <div className="flex justify-end pr-0.5">
                {!pos && (
                  <div
                    className="h-2.5 rounded-l-[2px]"
                    style={{ width: `${pct}%`, backgroundColor: 'var(--fake-bid-chart)' }}
                  />
                )}
              </div>
              <div className="flex justify-start pl-0.5">
                {pos && (
                  <div
                    className="h-2.5 rounded-r-[2px]"
                    style={{ width: `${pct}%`, backgroundColor: 'var(--valid-chart)' }}
                  />
                )}
              </div>
            </div>
            <span
              className="w-20 text-right font-semibold"
              style={{ color: pos ? 'var(--valid-ink)' : 'var(--fake-bid-ink)' }}
            >
              {fmtSignedInt(val)}
            </span>
          </button>
        );
      })}
    </div>
  );
}

export function Scatter3aChart({
  rows,
  onSelect,
}: {
  rows: WatchlistMarket3aItem[];
  onSelect: (code: string) => void;
}) {
  const W = 900;
  const H = 200;
  const padL = 60;
  const padR = 24;
  const padT = 16;
  const padB = 24;

  const flows = rows.map((r) => r.net_foreign_flow ?? 0);
  const minY = Math.min(-10000, ...flows) * 1.15;
  const maxY = Math.max(10000, ...flows) * 1.15;
  const spanY = Math.max(1, maxY - minY);
  const toX = (v: number) => padL + (Math.min(v, 3.5) / 3.5) * (W - padL - padR);
  const toY = (v: number) => H - padB - ((v - minY) / spanY) * (H - padT - padB);
  const yZero = toY(0);

  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="w-full h-[210px]">
      <line x1={padL} y1={yZero} x2={W - padR} y2={yZero} stroke="var(--border-strong)" />
      <line x1={padL} y1={H - padB} x2={W - padR} y2={H - padB} stroke="var(--border-strong)" />
      <line x1={toX(0.5)} y1={padT} x2={toX(0.5)} y2={H - padB} stroke="var(--border-strong)" strokeDasharray="4 3" />
      <line x1={toX(2.0)} y1={padT} x2={toX(2.0)} y2={H - padB} stroke="var(--valid-border)" strokeDasharray="4 3" />
      <text x={toX(0.5)} y={H - 6} textAnchor="middle" fontSize="11" fill="var(--text-muted)">
        0.5x
      </text>
      <text x={toX(2.0)} y={H - 6} textAnchor="middle" fontSize="11" fill="var(--valid-ink)">
        2.0x
      </text>

      {rows.map((r) => {
        const xv = r.bid_offer_pressure_ratio.is_infinite_bid
          ? 3.4
          : Math.min(3.4, r.bid_offer_pressure_ratio.value ?? 1.0);
        const yv = r.net_foreign_flow ?? 0;
        const cx = toX(xv);
        const cy = toY(yv);
        const color = yv >= 0 ? 'var(--valid-chart)' : 'var(--fake-bid-chart)';
        return (
          <g key={r.stock_code} className="cursor-pointer" onClick={() => onSelect(r.stock_code)}>
            <circle cx={cx} cy={cy} r="4.5" fill={color} stroke="var(--bg-surface)" strokeWidth="1.5" />
            <text x={cx + 7} y={cy + 3} fontSize="11" fontWeight="600" fill="var(--text-primary)" className="font-mono-code">
              {r.stock_code}
            </text>
          </g>
        );
      })}
    </svg>
  );
}
