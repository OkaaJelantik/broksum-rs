import type {
  DatesResponse,
  HealthWarehouseResponse,
  MarketBrokersResponse,
  MarketStocksResponse,
  MetaResponse,
  StockBrokersResponse,
  StockHistoryResponse,
  StockOrderbookResponse,
  StockOverviewResponse,
  WatchlistAnomaliesResponse,
} from './types';

async function fetchJson<T>(url: string, retries = 1): Promise<T> {
  const res = await fetch(url);
  if (res.status === 503 && retries > 0) {
    await new Promise((r) => setTimeout(r, 800));
    return fetchJson<T>(url, retries - 1);
  }
  if (!res.ok) {
    let msg = `HTTP ${res.status}`;
    try {
      const body = await res.json();
      if (body?.error) msg = body.error;
    } catch {
      // ignore non-json error
    }
    throw new Error(msg);
  }
  return res.json() as Promise<T>;
}

function qs(params: Record<string, string | number | undefined | null>): string {
  const sp = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== null && v !== '') {
      sp.set(k, String(v));
    }
  }
  const s = sp.toString();
  return s ? `?${s}` : '';
}

export const api = {
  getMeta: () => fetchJson<MetaResponse>('/api/v1/meta'),
  getDates: (limit = 60) => fetchJson<DatesResponse>(`/api/v1/dates${qs({ limit })}`),
  getWatchlistAnomalies: (date?: number | null) =>
    fetchJson<WatchlistAnomaliesResponse>(`/api/v1/watchlist/anomalies${qs({ date })}`),
  getStockOverview: (code: string, date?: number | null) =>
    fetchJson<StockOverviewResponse>(`/api/v1/stocks/${encodeURIComponent(code)}/overview${qs({ date })}`),
  getStockOrderbook: (code: string, date?: number | null, slot = 'PRE_CLOSE', levels = 48) =>
    fetchJson<StockOrderbookResponse>(
      `/api/v1/stocks/${encodeURIComponent(code)}/orderbook${qs({ date, slot, levels })}`
    ),
  getStockBrokers: (code: string, date?: number | null, top = 10, sort = 'net_lot') =>
    fetchJson<StockBrokersResponse>(
      `/api/v1/stocks/${encodeURIComponent(code)}/brokers${qs({ date, top, sort })}`
    ),
  getStockHistory: (code: string, endDate?: number | null, days = 5) =>
    fetchJson<StockHistoryResponse>(
      `/api/v1/stocks/${encodeURIComponent(code)}/history${qs({ end_date: endDate, days })}`
    ),
  getMarketStocks: (opts: {
    date?: number | null;
    q?: string;
    filter?: string;
    sort?: string;
    dir?: string;
    page?: number;
    page_size?: number;
  }) => fetchJson<MarketStocksResponse>(`/api/v1/market/stocks${qs(opts)}`),
  getMarketBrokers: (opts: {
    date?: number | null;
    q?: string;
    sort?: string;
    dir?: string;
  }) => fetchJson<MarketBrokersResponse>(`/api/v1/market/brokers${qs(opts)}`),
  getHealthWarehouse: (days = 14) =>
    fetchJson<HealthWarehouseResponse>(`/api/v1/health/warehouse${qs({ days })}`),
};
