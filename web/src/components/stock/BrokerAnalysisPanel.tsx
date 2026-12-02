import type { StockBrokersResponse } from '../../api/types';
import { fmtBrokerName, fmtCompactRp, fmtInt, fmtPct, fmtSignedInt } from '../../utils/format';

interface BrokerAnalysisPanelProps {
  brokers: StockBrokersResponse | null;
  brokerUnit: 'net_lot' | 'net_value';
  onChangeUnit: (unit: 'net_lot' | 'net_value') => void;
  top3NetBuy?: number;
  top3NetSell?: number;
  top3NetDiff?: number;
}

export function BrokerAnalysisPanel({
  brokers,
  brokerUnit,
  onChangeUnit,
  top3NetBuy,
  top3NetSell,
  top3NetDiff,
}: BrokerAnalysisPanelProps) {
  const buy = top3NetBuy ?? brokers?.top3_net_buy;
  const sell = top3NetSell ?? brokers?.top3_net_sell;
  const diff = top3NetDiff ?? brokers?.top3_net_diff;

  return (
    <section className="xl:col-span-6 p-4 panel-surface flex flex-col gap-3">
      <div className="flex items-start justify-between gap-2">
        <div>
          <h2 className="text-base font-semibold m-0" style={{ color: 'var(--text-primary)' }}>
            Peta Broker EOD (S2)
          </h2>
          <p className="text-xs m-0 mt-0.5" style={{ color: 'var(--text-muted)' }}>
            Konsentrasi Top-3 &amp; diverging Top Buyers vs Sellers
          </p>
        </div>
        <div
          className="flex p-[2px] rounded-[6px]"
          style={{ backgroundColor: 'var(--bg-subtle)', border: '1px solid var(--border-subtle)' }}
        >
          {(
            [
              ['net_lot', 'Lot'],
              ['net_value', 'Nilai (Rp)'],
            ] as const
          ).map(([u, lbl]) => (
            <button
              key={u}
              type="button"
              onClick={() => onChangeUnit(u)}
              className="px-2.5 py-0.5 rounded-[4px] text-[11px] cursor-pointer btn-transition"
              style={{
                backgroundColor: brokerUnit === u ? 'var(--bg-surface)' : 'transparent',
                color: brokerUnit === u ? 'var(--accent-primary)' : 'var(--text-secondary)',
                fontWeight: brokerUnit === u ? 600 : 500,
              }}
            >
              {lbl}
            </button>
          ))}
        </div>
      </div>

      {/* Inline Top-3 KPI row (no nested cards) */}
      <div className="grid grid-cols-3 divide-x py-1" style={{ borderColor: 'var(--border-subtle)' }}>
        <div className="pr-3">
          <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            Top-3 Net Buy
          </div>
          <div className="text-base font-bold tnum" style={{ color: 'var(--valid-ink)' }}>
            +{fmtInt(buy)} lot
          </div>
        </div>
        <div className="px-3">
          <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            Top-3 Net Sell
          </div>
          <div className="text-base font-bold tnum" style={{ color: 'var(--fake-bid-ink)' }}>
            -{fmtInt(sell)} lot
          </div>
        </div>
        <div className="pl-3">
          <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            Top-3 Net Diff
          </div>
          <div
            className="text-base font-bold tnum"
            style={{
              color: (diff ?? 0) >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)',
            }}
          >
            {fmtSignedInt(diff)} lot
          </div>
        </div>
      </div>

      <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

      <DivergingBrokerChart brokers={brokers} unit={brokerUnit} />

      <div style={{ borderTop: '1px solid var(--border-subtle)' }} />

      <BrokerCompactTable brokers={brokers} />
    </section>
  );
}

function DivergingBrokerChart({
  brokers,
  unit,
}: {
  brokers: StockBrokersResponse | null;
  unit: 'net_lot' | 'net_value';
}) {
  const buyers = (brokers?.top_buyers ?? []).slice(0, 5);
  const sellers = (brokers?.top_sellers ?? []).slice(0, 5);
  const rows = Math.max(buyers.length, sellers.length);
  if (rows === 0) {
    return (
      <div className="text-xs py-3" style={{ color: 'var(--text-muted)' }}>
        Data broker summary S2 tidak tersedia.
      </div>
    );
  }

  const getVal = (b: StockBrokersResponse['top_buyers'][number]) =>
    unit === 'net_lot' ? Math.abs(b.net_volume_lot) : Math.abs(b.net_value);

  const maxAbs = Math.max(1, ...buyers.map(getVal), ...sellers.map(getVal));

  return (
    <div className="space-y-1.5">
      <div className="flex justify-between text-[11px] font-semibold">
        <span style={{ color: 'var(--fake-bid-ink)' }}>Top Net Sellers</span>
        <span style={{ color: 'var(--valid-ink)' }}>Top Net Buyers</span>
      </div>
      {Array.from({ length: rows }).map((_, i) => {
        const s = sellers[i];
        const b = buyers[i];
        const sw = s ? Math.max(6, Math.round((getVal(s) / maxAbs) * 100)) : 0;
        const bw = b ? Math.max(6, Math.round((getVal(b) / maxAbs) * 100)) : 0;
        return (
          <div key={i} className="grid grid-cols-2 gap-2 items-center text-[11px] tnum">
            <div className="flex items-center justify-end gap-2">
              {s && (
                <>
                  <span className="font-mono-code font-bold" style={{ color: 'var(--text-primary)' }}>
                    {s.id_firm}
                  </span>
                  <span style={{ color: 'var(--fake-bid-ink)' }}>
                    {unit === 'net_lot' ? fmtSignedInt(s.net_volume_lot) : fmtCompactRp(s.net_value)}
                  </span>
                  <div className="w-24 flex justify-end">
                    <div
                      className="h-3 rounded-l-[3px]"
                      style={{ width: `${sw}%`, backgroundColor: 'var(--fake-bid-chart)' }}
                    />
                  </div>
                </>
              )}
            </div>
            <div className="flex items-center justify-start gap-2">
              {b && (
                <>
                  <div className="w-24 flex justify-start">
                    <div
                      className="h-3 rounded-r-[3px]"
                      style={{ width: `${bw}%`, backgroundColor: 'var(--valid-chart)' }}
                    />
                  </div>
                  <span style={{ color: 'var(--valid-ink)' }}>
                    {unit === 'net_lot' ? fmtSignedInt(b.net_volume_lot) : fmtCompactRp(b.net_value)}
                  </span>
                  <span className="font-mono-code font-bold ml-auto" style={{ color: 'var(--text-primary)' }}>
                    {b.id_firm}
                  </span>
                </>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}

function BrokerCompactTable({ brokers }: { brokers: StockBrokersResponse | null }) {
  const rows = (brokers?.rows ?? []).slice(0, 6);
  if (rows.length === 0) return null;

  return (
    <div className="space-y-1">
      <div className="overflow-x-auto">
        <table className="w-full text-[11px] border-collapse tnum">
          <thead>
            <tr style={{ backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' }}>
              <th className="text-left px-2 py-1 rounded-l-[4px]">Kode</th>
              <th className="text-left px-2 py-1">Nama Broker</th>
              <th className="text-right px-2 py-1">Net Lot</th>
              <th className="text-right px-2 py-1">Avg Price</th>
              <th className="text-right px-2 py-1 rounded-r-[4px]">vs Close</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.id_firm} style={{ borderBottom: '1px solid var(--border-subtle)' }}>
                <td className="px-2 py-1 font-mono-code font-bold" style={{ color: 'var(--text-primary)' }}>
                  {r.id_firm}
                </td>
                <td className="px-2 py-1 truncate max-w-[160px]" style={{ color: 'var(--text-secondary)' }}>
                  {fmtBrokerName(r.id_firm, r.firm_name)}
                </td>
                <td
                  className="px-2 py-1 text-right font-semibold"
                  style={{ color: r.net_volume_lot >= 0 ? 'var(--valid-ink)' : 'var(--fake-bid-ink)' }}
                >
                  {fmtSignedInt(r.net_volume_lot)}
                </td>
                <td className="px-2 py-1 text-right" style={{ color: 'var(--text-primary)' }}>
                  {fmtInt(r.avg_price)}
                </td>
                <td className="px-2 py-1 text-right" style={{ color: 'var(--text-muted)' }}>
                  {fmtPct(r.avg_vs_close_pct)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
        Total {brokers?.total_brokers ?? rows.length} broker aktif pada tanggal ini
      </div>
    </div>
  );
}
