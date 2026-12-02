import { useMemo } from 'react';
import type { StockOrderbookResponse } from '../../api/types';
import { fmtInt } from '../../utils/format';

export function DepthLadderTable({ orderbook }: { orderbook: StockOrderbookResponse | null }) {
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
