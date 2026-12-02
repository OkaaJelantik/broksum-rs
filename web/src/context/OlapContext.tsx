import React, { createContext, useContext, useEffect, useState } from 'react';
import { api } from '../api/client';
import type { DateItem, MetaResponse } from '../api/types';

export type RangeOption = '5H' | '10H' | '30H' | 'Semua';

interface OlapState {
  meta: MetaResponse | null;
  dates: DateItem[];
  selectedDate: number | null;
  setSelectedDate: (dk: number) => void;
  range: RangeOption;
  setRange: (r: RangeOption) => void;
  rangeDays: number;
  theme: 'light' | 'dark';
  toggleTheme: () => void;
  searchOpen: boolean;
  setSearchOpen: (v: boolean) => void;
  loadingMeta: boolean;
  metaError: string | null;
}

const OlapContext = createContext<OlapState | null>(null);

export function OlapProvider({ children }: { children: React.ReactNode }) {
  const [meta, setMeta] = useState<MetaResponse | null>(null);
  const [dates, setDates] = useState<DateItem[]>([]);
  const [selectedDate, setSelectedDate] = useState<number | null>(null);
  const [range, setRange] = useState<RangeOption>('5H');
  const [theme, setTheme] = useState<'light' | 'dark'>('light');
  const [searchOpen, setSearchOpen] = useState(false);
  const [loadingMeta, setLoadingMeta] = useState(true);
  const [metaError, setMetaError] = useState<string | null>(null);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
  }, [theme]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setSearchOpen((prev) => !prev);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  useEffect(() => {
    let active = true;
    setLoadingMeta(true);
    Promise.all([api.getMeta(), api.getDates(60)])
      .then(([m, d]) => {
        if (!active) return;
        setMeta(m);
        setDates(d.dates);
        if (m.latest_trading_date) {
          setSelectedDate(m.latest_trading_date);
        } else if (d.dates.length > 0) {
          setSelectedDate(d.dates[0].date_key);
        }
        setMetaError(null);
      })
      .catch((err: Error) => {
        if (!active) return;
        setMetaError(err.message);
      })
      .finally(() => {
        if (active) setLoadingMeta(false);
      });
    return () => {
      active = false;
    };
  }, []);

  const rangeDays = range === '5H' ? 5 : range === '10H' ? 10 : range === '30H' ? 30 : 365;
  const toggleTheme = () => setTheme((t) => (t === 'light' ? 'dark' : 'light'));

  return (
    <OlapContext.Provider
      value={{
        meta,
        dates,
        selectedDate,
        setSelectedDate,
        range,
        setRange,
        rangeDays,
        theme,
        toggleTheme,
        searchOpen,
        setSearchOpen,
        loadingMeta,
        metaError,
      }}
    >
      {children}
    </OlapContext.Provider>
  );
}

export function useOlap(): OlapState {
  const ctx = useContext(OlapContext);
  if (!ctx) throw new Error('useOlap must be used inside OlapProvider');
  return ctx;
}
