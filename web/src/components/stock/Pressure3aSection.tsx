import type { StockOverviewResponse } from '../../api/types';
import { fmtDecimal, fmtInt } from '../../utils/format';

export function Pressure3aSection({
  header,
  detail,
}: {
  header: StockOverviewResponse['header'];
  detail: NonNullable<Extract<StockOverviewResponse, { mode: 'fallback_3a' }>['detail_3a']>;
}) {
  const ratioVal = detail.bid_offer_pressure_ratio.is_infinite_bid
    ? 4.0
    : Math.min(detail.bid_offer_pressure_ratio.value ?? 0, 4.0);
  const pctFill = Math.max(4, Math.min(100, (ratioVal / 4.0) * 100));
  const fbuy = header.foreign_buy_lot ?? 0;
  const fsell = header.foreign_sell_lot ?? 0;
  const nonreg = header.non_regular_volume_lot ?? 0;
  const maxBar = Math.max(1, fbuy, fsell, nonreg);

  return (
    <div className="space-y-4">
      <div>
        <div className="flex items-center justify-between text-xs mb-1.5">
          <span className="font-semibold" style={{ color: 'var(--text-secondary)' }}>
            BidOfferPressureRatio (Best Bid / Best Offer)
          </span>
          <span className="font-bold tnum" style={{ color: 'var(--valid-ink)' }}>
            {detail.bid_offer_pressure_ratio.display}
          </span>
        </div>
        <div
          className="relative h-5 rounded-[4px] overflow-hidden"
          style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
        >
          <div className="h-full" style={{ width: `${pctFill}%`, backgroundColor: 'var(--valid-chart)' }} />
          <div className="absolute top-0 bottom-0 w-px" style={{ left: '12.5%', backgroundColor: 'var(--border-strong)' }} />
          <div className="absolute top-0 bottom-0 w-px" style={{ left: '50%', backgroundColor: 'var(--valid-ink)' }} />
        </div>
        <div className="flex justify-between text-[11px] mt-1 tnum" style={{ color: 'var(--text-muted)' }}>
          <span>Best Bid {fmtInt(detail.best_bid)}</span>
          <span>0.5x · 2.0x</span>
          <span>Best Offer {fmtInt(detail.best_offer)}</span>
        </div>
      </div>

      <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

      <div className="space-y-2 text-xs tnum">
        <div className="flex items-center gap-3">
          <span className="w-24" style={{ color: 'var(--text-secondary)' }}>
            Foreign Buy
          </span>
          <div className="flex-1 h-3 rounded-[3px]" style={{ backgroundColor: 'var(--bg-subtle)' }}>
            <div
              className="h-full rounded-[3px]"
              style={{ width: `${(fbuy / maxBar) * 100}%`, backgroundColor: 'var(--valid-chart)' }}
            />
          </div>
          <span className="w-28 text-right font-semibold" style={{ color: 'var(--valid-ink)' }}>
            {fmtInt(fbuy)} lot
          </span>
        </div>
        <div className="flex items-center gap-3">
          <span className="w-24" style={{ color: 'var(--text-secondary)' }}>
            Foreign Sell
          </span>
          <div className="flex-1 h-3 rounded-[3px]" style={{ backgroundColor: 'var(--bg-subtle)' }}>
            <div
              className="h-full rounded-[3px]"
              style={{ width: `${(fsell / maxBar) * 100}%`, backgroundColor: 'var(--fake-bid-chart)' }}
            />
          </div>
          <span className="w-28 text-right font-semibold" style={{ color: 'var(--fake-bid-ink)' }}>
            {fmtInt(fsell)} lot
          </span>
        </div>
        <div className="flex items-center gap-3">
          <span className="w-24" style={{ color: 'var(--text-secondary)' }}>
            Non-Regular
          </span>
          <div className="flex-1 h-3 rounded-[3px]" style={{ backgroundColor: 'var(--bg-subtle)' }}>
            <div
              className="h-full rounded-[3px]"
              style={{ width: `${(nonreg / maxBar) * 100}%`, backgroundColor: 'var(--neutral-chart)' }}
            />
          </div>
          <span className="w-28 text-right font-semibold" style={{ color: 'var(--text-primary)' }}>
            {fmtDecimal(nonreg)} lot
          </span>
        </div>
      </div>
    </div>
  );
}
