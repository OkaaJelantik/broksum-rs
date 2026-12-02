import { describe, expect, it } from 'vitest';
import {
  ANOMALY_DISPLAY,
  fmtBrokerName,
  fmtCompactRp,
  fmtDateKeyShort,
  fmtPct,
  fmtPrice,
  fmtRatio,
  fmtSignedInt,
} from '../utils/format';

describe('format utilities', () => {
  it('formats Indonesian prices, percentages, and signed lots', () => {
    expect(fmtPrice(9450)).toBe('Rp 9.450');
    expect(fmtPrice(null)).toBe('—');
    expect(fmtPct(-1.05)).toBe('-1,05%');
    expect(fmtPct(1.65)).toBe('+1,65%');
    expect(fmtSignedInt(84600)).toBe('+84.600');
    expect(fmtSignedInt(-48200)).toBe('-48.200');
    expect(fmtCompactRp(2_440_000_000_000)).toBe('Rp 2,44 T');
    expect(fmtDateKeyShort(20261201)).toBe('01 Des 2026');
  });

  it('handles sentinel infinite bid ratio and N/A cleanly', () => {
    expect(fmtRatio({ value: null, is_infinite_bid: true, display: '∞ (Offer 0)' })).toBe('∞ (Offer 0)');
    expect(fmtRatio({ value: 2.64, is_infinite_bid: false, display: '2.64x' })).toBe('2.64x');
    expect(fmtRatio(null)).toBe('N/A');
  });

  it('falls back nullable FirmName to IDFirm without printing null', () => {
    expect(fmtBrokerName('ZZ', null)).toBe('ZZ');
    expect(fmtBrokerName('ZZ', '   ')).toBe('ZZ');
    expect(fmtBrokerName('CC', 'MANDIRI SEKURITAS')).toBe('MANDIRI SEKURITAS');
  });

  it('maps all 5 anomaly labels with non-color symbols', () => {
    expect(ANOMALY_DISPLAY.VALID_ACCUMULATION.symbol).toBe('✓');
    expect(ANOMALY_DISPLAY.POTENTIAL_FAKE_BID.symbol).toBe('!');
    expect(ANOMALY_DISPLAY.POTENTIAL_FAKE_OFFER.symbol).toBe('△');
    expect(ANOMALY_DISPLAY.INCOMPLETE_DATA.symbol).toBe('—');
    expect(ANOMALY_DISPLAY.NEUTRAL.symbol).toBe('○');
  });
});
