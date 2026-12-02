import type { WatchlistAnomaliesResponse, WatchlistAnomaly3bItem, WatchlistMarket3aItem } from '../../api/types';
import { ANOMALY_DISPLAY, fmtDateKeyShort, fmtInt, fmtPct } from '../../utils/format';

interface WatchlistSidebarProps {
  mode: WatchlistAnomaliesResponse['mode'] | undefined;
  items: (WatchlistAnomaly3bItem | WatchlistMarket3aItem)[];
  selectedDate: number | null;
  activeCode: string;
  filter: string;
  onFilterChange: (value: string) => void;
  onSelectStock: (code: string) => void;
}

export function WatchlistSidebar({
  mode,
  items,
  selectedDate,
  activeCode,
  filter,
  onFilterChange,
  onSelectStock,
}: WatchlistSidebarProps) {
  return (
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
        value={filter}
        onChange={(e) => onFilterChange(e.target.value)}
        placeholder="Filter emiten..."
        className="w-full px-2.5 h-[30px] rounded-[6px] text-xs outline-none"
        style={{
          backgroundColor: 'var(--bg-subtle)',
          border: '1px solid var(--border-subtle)',
          color: 'var(--text-primary)',
        }}
      />

      <div className="flex lg:flex-col gap-1 overflow-x-auto lg:overflow-y-auto pb-1">
        {mode === 'hybrid_3b' &&
          (items as WatchlistAnomaly3bItem[]).map((r) => {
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
                onClick={() => onSelectStock(r.stock_code)}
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

        {mode === 'fallback_3a' &&
          (items as WatchlistMarket3aItem[]).map((r) => {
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
                onClick={() => onSelectStock(r.stock_code)}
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
  );
}
