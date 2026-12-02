import type { AnomalyLabel, RatioValue } from '../api/types';

export function fmtPrice(val: number | null | undefined): string {
  if (val === null || val === undefined || !Number.isFinite(val)) return '—';
  return `Rp ${Math.round(val).toLocaleString('id-ID')}`;
}

export function fmtInt(val: number | null | undefined): string {
  if (val === null || val === undefined || !Number.isFinite(val)) return '—';
  return Math.round(val).toLocaleString('id-ID');
}

export function fmtSignedInt(val: number | null | undefined): string {
  if (val === null || val === undefined || !Number.isFinite(val)) return '—';
  const rounded = Math.round(val);
  const abs = Math.abs(rounded).toLocaleString('id-ID');
  if (rounded > 0) return `+${abs}`;
  if (rounded < 0) return `-${abs}`;
  return '0';
}

export function fmtDecimal(val: number | null | undefined, digits = 2): string {
  if (val === null || val === undefined || !Number.isFinite(val)) return '—';
  return val.toLocaleString('id-ID', {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

export function fmtPct(val: number | null | undefined): string {
  if (val === null || val === undefined || !Number.isFinite(val)) return '—';
  const sign = val > 0 ? '+' : '';
  return `${sign}${val.toFixed(2).replace('.', ',')}%`;
}

export function fmtCompactRp(val: number | null | undefined): string {
  if (val === null || val === undefined || !Number.isFinite(val)) return '—';
  const abs = Math.abs(val);
  const sign = val < 0 ? '-' : '';
  if (abs >= 1e12) return `${sign}Rp ${(abs / 1e12).toFixed(2).replace('.', ',')} T`;
  if (abs >= 1e9) return `${sign}Rp ${(abs / 1e9).toFixed(1).replace('.', ',')} M`;
  if (abs >= 1e6) return `${sign}Rp ${(abs / 1e6).toFixed(1).replace('.', ',')} Jt`;
  return `${sign}Rp ${Math.round(abs).toLocaleString('id-ID')}`;
}

export function fmtRatio(r: RatioValue | null | undefined): string {
  if (!r) return 'N/A';
  return r.display;
}

export function fmtBrokerName(idFirm: string, firmName: string | null | undefined): string {
  const trimmed = firmName?.trim();
  return trimmed && trimmed.length > 0 ? trimmed : idFirm;
}

export function fmtDateKeyShort(dateKey: number | null | undefined): string {
  if (!dateKey) return '—';
  const s = String(dateKey);
  if (s.length !== 8) return s;
  const months = ['Jan', 'Feb', 'Mar', 'Apr', 'Mei', 'Jun', 'Jul', 'Agu', 'Sep', 'Okt', 'Nov', 'Des'];
  const m = Number(s.slice(4, 6)) - 1;
  const d = s.slice(6, 8);
  const y = s.slice(0, 4);
  return `${d} ${months[m] ?? s.slice(4, 6)} ${y}`;
}

export function fmtBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1).replace('.', ',')} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${bytes} B`;
}

export const ANOMALY_DISPLAY: Record<
  AnomalyLabel,
  { symbol: string; text: string; shortText: string; ink: string; bg: string; border: string; chart: string }
> = {
  VALID_ACCUMULATION: {
    symbol: '✓',
    text: 'Akumulasi Valid',
    shortText: 'Valid',
    ink: 'var(--valid-ink)',
    bg: 'var(--valid-bg)',
    border: 'var(--valid-border)',
    chart: 'var(--valid-chart)',
  },
  POTENTIAL_FAKE_BID: {
    symbol: '!',
    text: 'Potensi Fake Bid',
    shortText: 'Fake Bid',
    ink: 'var(--fake-bid-ink)',
    bg: 'var(--fake-bid-bg)',
    border: 'var(--fake-bid-border)',
    chart: 'var(--fake-bid-chart)',
  },
  POTENTIAL_FAKE_OFFER: {
    symbol: '△',
    text: 'Potensi Fake Offer',
    shortText: 'Fake Offer',
    ink: 'var(--fake-offer-ink)',
    bg: 'var(--fake-offer-bg)',
    border: 'var(--fake-offer-border)',
    chart: 'var(--fake-offer-chart)',
  },
  INCOMPLETE_DATA: {
    symbol: '—',
    text: 'Data Tidak Lengkap',
    shortText: 'Belum Lengkap',
    ink: 'var(--incomplete-ink)',
    bg: 'var(--incomplete-bg)',
    border: 'var(--incomplete-border)',
    chart: 'var(--incomplete-chart)',
  },
  NEUTRAL: {
    symbol: '○',
    text: 'Netral',
    shortText: 'Netral',
    ink: 'var(--neutral-ink)',
    bg: 'var(--neutral-bg)',
    border: 'var(--neutral-border)',
    chart: 'var(--neutral-chart)',
  },
};
