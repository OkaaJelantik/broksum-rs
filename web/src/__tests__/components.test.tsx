import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { AnomalyBadge } from '../components/AnomalyBadge';
import { EmptyWarehouseState, HolidayEmptyState, UnverifiedBanner } from '../components/EmptyStates';

describe('UI components', () => {
  it('renders AnomalyBadge with both symbol and Indonesian text', () => {
    render(<AnomalyBadge label="POTENTIAL_FAKE_BID" />);
    expect(screen.getByText('!')).toBeInTheDocument();
    expect(screen.getByText('Potensi Fake Bid')).toBeInTheDocument();
  });

  it('renders actionable empty states without crashing', () => {
    render(
      <>
        <EmptyWarehouseState />
        <HolidayEmptyState dateLabel="28 Nov 2026" />
        <UnverifiedBanner notice="Jalankan preflight" />
      </>
    );
    expect(screen.getByText(/broksum-rs seed-demo/i)).toBeInTheDocument();
    expect(screen.getByText(/28 Nov 2026/)).toBeInTheDocument();
    expect(screen.getByText(/Jalankan preflight/)).toBeInTheDocument();
  });
});
