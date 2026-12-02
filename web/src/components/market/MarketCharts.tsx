import type { MarketBrokersResponse, MarketStocksResponse } from '../../api/types';
import { fmtBrokerName, fmtCompactRp, fmtInt, fmtSignedInt } from '../../utils/format';

export function ForeignTop10Panel({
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

export function TopBrokersBar({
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
