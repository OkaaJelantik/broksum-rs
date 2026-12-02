import type { AnomalyLabel } from '../api/types';
import { ANOMALY_DISPLAY } from '../utils/format';

interface AnomalyBadgeProps {
  label: AnomalyLabel;
  compact?: boolean;
}

export function AnomalyBadge({ label, compact = false }: AnomalyBadgeProps) {
  const cfg = ANOMALY_DISPLAY[label] ?? ANOMALY_DISPLAY.NEUTRAL;
  return (
    <span
      className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-semibold whitespace-nowrap"
      style={{
        backgroundColor: cfg.bg,
        color: cfg.ink,
        border: `1px solid ${cfg.border}`,
      }}
    >
      <span aria-hidden="true">{cfg.symbol}</span>
      <span>{compact ? cfg.shortText : cfg.text}</span>
    </span>
  );
}
