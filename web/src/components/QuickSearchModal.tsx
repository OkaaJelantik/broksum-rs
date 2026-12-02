import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { api } from '../api/client';
import type { MarketStockItem } from '../api/types';
import { useOlap } from '../context/OlapContext';
import { fmtPct, fmtPrice } from '../utils/format';

export function QuickSearchModal() {
  const { searchOpen, setSearchOpen, selectedDate, meta } = useOlap();
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<MarketStockItem[]>([]);
  const [loading, setLoading] = useState(false);
  const navigate = useNavigate();

  useEffect(() => {
    if (!searchOpen) {
      setQuery('');
      return;
    }
    const handleEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setSearchOpen(false);
    };
    window.addEventListener('keydown', handleEsc);
    return () => window.removeEventListener('keydown', handleEsc);
  }, [searchOpen, setSearchOpen]);

  useEffect(() => {
    if (!searchOpen || !meta?.warehouse_ready) return;
    let active = true;
    setLoading(true);
    const timer = setTimeout(() => {
      api
        .getMarketStocks({
          date: selectedDate,
          q: query,
          filter: query.trim() ? 'all' : 'watchlist',
          page: 1,
          page_size: 15,
        })
        .then((res) => {
          if (active) setResults(res.rows);
        })
        .catch(() => {
          if (active) setResults([]);
        })
        .finally(() => {
          if (active) setLoading(false);
        });
    }, 120);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [searchOpen, query, selectedDate, meta?.warehouse_ready]);

  if (!searchOpen) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-20 px-4"
      style={{ backgroundColor: 'rgba(20, 26, 26, 0.35)' }}
      onClick={() => setSearchOpen(false)}
    >
      <div
        className="w-full max-w-lg rounded-[10px] overflow-hidden"
        style={{
          backgroundColor: 'var(--bg-surface)',
          border: '1px solid var(--border-strong)',
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="flex items-center gap-2 px-4 py-3"
          style={{ borderBottom: '1px solid var(--border-subtle)' }}
        >
          <input
            autoFocus
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Ketik kode atau nama emiten IDX (contoh: BBCA, BREN)..."
            className="w-full bg-transparent text-sm outline-none"
            style={{ color: 'var(--text-primary)' }}
          />
          <button
            type="button"
            onClick={() => setSearchOpen(false)}
            className="text-xs px-2 py-1 rounded-[4px] cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            Esc
          </button>
        </div>
        <div className="max-h-80 overflow-y-auto divide-y" style={{ borderColor: 'var(--border-subtle)' }}>
          {loading ? (
            <div className="p-4 text-xs" style={{ color: 'var(--text-muted)' }}>
              Mencari emiten...
            </div>
          ) : results.length === 0 ? (
            <div className="p-4 text-xs" style={{ color: 'var(--text-muted)' }}>
              Tidak ada emiten yang cocok.
            </div>
          ) : (
            results.map((item) => (
              <button
                key={item.stock_code}
                type="button"
                onClick={() => {
                  setSearchOpen(false);
                  navigate(`/stocks/${item.stock_code}`);
                }}
                className="w-full flex items-center justify-between px-4 py-2.5 text-left btn-transition cursor-pointer hover:opacity-90"
                style={{ backgroundColor: 'var(--bg-surface)' }}
              >
                <div className="flex items-center gap-3 min-w-0">
                  <span
                    className="font-mono-code text-xs font-bold w-12 shrink-0"
                    style={{ color: 'var(--accent-primary)' }}
                  >
                    {item.stock_code}
                  </span>
                  <span className="text-xs truncate" style={{ color: 'var(--text-secondary)' }}>
                    {item.stock_name ?? '—'}
                  </span>
                  {item.is_watchlist && (
                    <span
                      className="text-[10px] px-1.5 py-0.5 rounded-full font-medium"
                      style={{
                        backgroundColor: 'var(--accent-soft)',
                        color: 'var(--accent-primary)',
                      }}
                    >
                      Watchlist
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-3 tnum text-xs shrink-0">
                  <span style={{ color: 'var(--text-primary)' }}>{fmtPrice(item.close_price)}</span>
                  <span
                    style={{
                      color:
                        (item.change_pct ?? 0) > 0
                          ? 'var(--valid-ink)'
                          : (item.change_pct ?? 0) < 0
                            ? 'var(--fake-bid-ink)'
                            : 'var(--text-muted)',
                    }}
                  >
                    {fmtPct(item.change_pct)}
                  </span>
                </div>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
