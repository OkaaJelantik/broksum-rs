import { NavLink } from 'react-router-dom';
import { useOlap, type RangeOption } from '../context/OlapContext';
import { fmtDateKeyShort } from '../utils/format';

const TABS = [
  { to: '/', label: 'Dashboard Saham', end: true },
  { to: '/radar', label: 'Radar Anomali', end: false },
  { to: '/market', label: 'Market Explorer', end: false },
  { to: '/health', label: 'DW Health', end: false },
];

const RANGES: RangeOption[] = ['5H', '10H', '30H', 'Semua'];

export function TopBar() {
  const {
    meta,
    dates,
    selectedDate,
    setSelectedDate,
    range,
    setRange,
    theme,
    toggleTheme,
    setSearchOpen,
  } = useOlap();

  const mode = meta?.mode ?? 'unverified';
  const freshnessTime = meta?.freshness?.last_captured_wib
    ? meta.freshness.last_captured_wib.slice(11, 16)
    : '—';
  const slotsStr = meta?.freshness
    ? `${meta.freshness.slots_present}/${meta.freshness.slots_total} slot`
    : '0/5 slot';

  const modeBadgeStyle =
    mode === 'hybrid_3b'
      ? {
          bg: 'var(--valid-bg)',
          border: 'var(--valid-border)',
          ink: 'var(--valid-ink)',
          text: 'HYBRID 3B',
        }
      : mode === 'fallback_3a'
        ? {
            bg: 'var(--fake-offer-bg)',
            border: 'var(--fake-offer-border)',
            ink: 'var(--fake-offer-ink)',
            text: '△ FALLBACK 3A',
          }
        : {
            bg: 'var(--incomplete-bg)',
            border: 'var(--incomplete-border)',
            ink: 'var(--incomplete-ink)',
            text: '— UNVERIFIED',
          };

  return (
    <header
      className="sticky top-0 z-30 flex flex-wrap items-center justify-between gap-3 px-4 lg:px-5 min-h-[56px]"
      style={{
        backgroundColor: 'var(--bg-surface)',
        borderBottom: '1px solid var(--border-subtle)',
      }}
    >
      {/* Left: Brand + 4 Tabs */}
      <div className="flex items-center gap-4 min-w-0">
        <NavLink to="/" className="flex items-center gap-2 no-underline shrink-0">
          <span
            className="inline-flex items-end gap-[2px] justify-center w-5 h-5 rounded-[5px] p-[3px]"
            style={{ backgroundColor: 'var(--accent-primary)' }}
            aria-hidden="true"
          >
            <span className="w-[3px] h-[6px] rounded-[1px]" style={{ backgroundColor: 'var(--bg-surface)' }} />
            <span className="w-[3px] h-[10px] rounded-[1px]" style={{ backgroundColor: 'var(--bg-surface)' }} />
            <span className="w-[3px] h-[12px] rounded-[1px]" style={{ backgroundColor: 'var(--bg-surface)' }} />
          </span>
          <span
            className="font-mono-code text-sm font-bold tracking-tight"
            style={{ color: 'var(--text-primary)' }}
          >
            broksum-rs
          </span>
        </NavLink>

        <nav className="flex items-center gap-1 overflow-x-auto" aria-label="Navigasi utama">
          {TABS.map((tab) => (
            <NavLink
              key={tab.to}
              to={tab.to}
              end={tab.end}
              className="px-3 py-1.5 rounded-[6px] text-xs font-medium whitespace-nowrap btn-transition no-underline"
              style={({ isActive }) => ({
                backgroundColor: isActive ? 'var(--accent-soft)' : 'transparent',
                color: isActive ? 'var(--accent-primary)' : 'var(--text-secondary)',
                fontWeight: isActive ? 600 : 500,
              })}
            >
              {tab.label}
            </NavLink>
          ))}
        </nav>
      </div>

      {/* Right: Search, Date, Range, Mode Badge, Freshness, Theme */}
      <div className="flex items-center gap-2 flex-wrap">
        <button
          type="button"
          onClick={() => setSearchOpen(true)}
          className="flex items-center justify-between gap-3 px-2.5 h-[30px] rounded-[6px] text-xs btn-transition cursor-pointer"
          style={{
            backgroundColor: 'var(--bg-subtle)',
            border: '1px solid var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          <span>Cari saham...</span>
          <kbd
            className="font-mono-code text-[11px] px-1.5 py-0.5 rounded-[4px]"
            style={{
              backgroundColor: 'var(--bg-surface)',
              border: '1px solid var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            ⌘K
          </kbd>
        </button>

        <select
          aria-label="Pilih tanggal fokus"
          value={selectedDate ?? ''}
          onChange={(e) => setSelectedDate(Number(e.target.value))}
          className="h-[30px] px-2.5 rounded-[6px] text-xs font-medium tnum cursor-pointer"
          style={{
            backgroundColor: 'var(--bg-surface)',
            border: '1px solid var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        >
          {dates.length === 0 ? (
            <option value="">Belum ada tanggal</option>
          ) : (
            dates.map((d) => (
              <option key={d.date_key} value={d.date_key}>
                {fmtDateKeyShort(d.date_key)} {d.is_trading_day ? '' : '(Libur)'}
              </option>
            ))
          )}
        </select>

        <div
          className="hidden sm:flex items-center p-[2px] rounded-[6px] h-[30px]"
          style={{
            backgroundColor: 'var(--bg-subtle)',
            border: '1px solid var(--border-subtle)',
          }}
          role="group"
          aria-label="Rentang historis"
        >
          {RANGES.map((r) => {
            const active = range === r;
            return (
              <button
                key={r}
                type="button"
                onClick={() => setRange(r)}
                className="px-2.5 h-[24px] rounded-[4px] text-xs btn-transition cursor-pointer"
                style={{
                  backgroundColor: active ? 'var(--bg-surface)' : 'transparent',
                  border: active ? '1px solid var(--border-subtle)' : '1px solid transparent',
                  color: active ? 'var(--accent-primary)' : 'var(--text-secondary)',
                  fontWeight: active ? 600 : 500,
                }}
              >
                {r}
              </button>
            );
          })}
        </div>

        <span
          className="inline-flex items-center px-2.5 h-[26px] rounded-full text-[11px] font-bold whitespace-nowrap"
          style={{
            backgroundColor: modeBadgeStyle.bg,
            border: `1px solid ${modeBadgeStyle.border}`,
            color: modeBadgeStyle.ink,
          }}
          title="Mode analitik aktif dari warehouse/pipeline_state.json"
        >
          {modeBadgeStyle.text}
        </span>

        <span
          className="hidden md:inline-block text-[11px] tnum whitespace-nowrap"
          style={{ color: 'var(--text-muted)' }}
        >
          {freshnessTime} WIB · {slotsStr}
        </span>

        <button
          type="button"
          onClick={toggleTheme}
          aria-label={theme === 'light' ? 'Aktifkan mode gelap' : 'Aktifkan mode terang'}
          className="w-[30px] h-[30px] rounded-[6px] flex items-center justify-center text-sm btn-transition cursor-pointer"
          style={{
            backgroundColor: 'var(--bg-surface)',
            border: '1px solid var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          {theme === 'light' ? '◐' : '○'}
        </button>
      </div>
    </header>
  );
}
