# Kontrak REST API Web Dashboard (`/api/v1/*`)

Disajikan oleh `broksum-rs serve` (`src/web/routes.rs`) dalam `application/json`, **GET read-only**, **0 panggilan eksternal**.

---

## 1. Sentinel `RatioValue` & Error

- **`RatioValue`:** Mengamankan sentinel SQL `999999.0` (`OfferVolumeLot = 0` & `BidVolumeLot > 0`):
  - Normal: `{"value": 2.45, "is_infinite_bid": false, "display": "2.45x"}`
  - Sentinel (`>= 999998.5` / non-finite): `{"value": null, "is_infinite_bid": true, "display": "∞ (Offer 0)"}`
  - `NULL`: `{"value": null, "is_infinite_bid": false, "display": "N/A"}`
- **Status Error:**
  - `400`: parameter invalid (mis. `date` bukan `YYYYMMDD`) → `{"error": "..."}`.
  - `404`: emiten tidak ditemukan atau rute `/api/v1/*` tak dikenal → `{"error": "..."}` (rute non-`/api/*` fallback ke `index.html`).
  - `503`: DuckDB belum tersedia (kecuali `/meta`, `/dates`, `/watchlist/anomalies`, `/health/warehouse`) atau terkunci oleh `load` melebihi 8× retry (~3s) → header **`Retry-After: 1`** + `{"error": "..."}`.

---

## 2. 10 Endpoint (`GET /api/v1/*`)

| # | Endpoint | Query Params (Default) | Respons Utama |
|---|---|---|---|
| 1 | `/api/v1/meta` | — | `mode` (`hybrid_3b\|fallback_3a\|unverified`), `warehouse_ready`, `latest_trading_date`, `watchlist`, `freshness` (`_manifest.jsonl` / fallback DuckDB). Tetap `200` saat DB belum ada. |
| 2 | `/api/v1/dates` | `limit` (`60`) | Daftar `Dim_Date` urut terbaru (`date_key`, `full_date`, `day_of_week`, `is_trading_day`, `has_s1..has_s4`). |
| 3 | `/api/v1/watchlist/anomalies` | `date` (latest) | **Tagged union `mode`:** `hybrid_3b` (`rows_3b`, `label_counts`, `default_stock`) · `fallback_3a` (`rows_3a`, `summary_3a`, `default_stock`) · `unverified` (`rows: []`, `notice`). |
| 4 | `/api/v1/stocks/{code}/overview` | `date` (latest) | `StockHeader` (OHLC/foreign/non-reg) + blok adaptif `mode`: `detail_3b` (`label`, `plain_summary`, rasio 3 slot, Top-3 broker) / `detail_3a` (S3 pressure + top market broker S4) / `notice`. |
| 5 | `/api/v1/stocks/{code}/orderbook` | `date`, `slot` (`PRE_CLOSE`), `levels` (`48`) | `slot_ratios` (3 slot) & *depth ladder* `levels` dari `Fact_OrderbookSnapshot`. |
| 6 | `/api/v1/stocks/{code}/brokers` | `date`, `top` (`10`), `sort` (`net_lot\|net_value`) | Top Net Buyers/Sellers, KPI Top-3 (`top3_net_buy/sell/diff`), list broker S2 (`display_name` fallback ke `id_firm` bila `firm_name` null). |
| 7 | `/api/v1/stocks/{code}/history` | `end_date` (latest), `days` (`10`) | `points` multi-hari: `close_price`, `previous_price`, `net_foreign_flow`, `top3_net_*`, `label` (3B), `bid_offer_pressure_ratio`. |
| 8 | `/api/v1/market/stocks` | `date`, `q`, `filter` (`all`), `sort` (`net_foreign`), `dir` (`desc`), `page` (`1`), `page_size` (`50`) | Screener ~945 emiten S3 (`filter`: `all\|watchlist\|foreign_inflow\|high_non_regular`) + `top_foreign_buy`/`top_foreign_sell` (Top 10). |
| 9 | `/api/v1/market/brokers` | `date`, `q`, `sort` (`value`), `dir` (`desc`) | ~88 broker nasional S4 (`sort`: `value\|volume\|frequency`) + `top1/5/10_share_pct`. |
| 10 | `/api/v1/health/warehouse` | `days` (`14`) | `pipeline_state.json`, `quota_state.json` (tanpa secret), ukuran DB, `table_counts` (9 tabel), `slot_matrix` 5 slot/hari. |

---

## 3. Bentuk Tagged Union (`/api/v1/watchlist/anomalies`)

```json
// mode == "hybrid_3b"
{ "mode": "hybrid_3b", "date_key": 20261201, "is_trading_day": true, "default_stock": "BBCA", "label_counts": { "VALID_ACCUMULATION": 4 }, "rows_3b": [] }

// mode == "fallback_3a"
{ "mode": "fallback_3a", "date_key": 20261201, "is_trading_day": true, "default_stock": "BBCA", "summary_3a": { "bid_dominant_count": 6, "offer_dominant_count": 2, "net_foreign_total": 125000.0, "market_top_broker_id_firm": "YP", "market_top_broker_share_pct": 12.4 }, "rows_3a": [] }

// mode == "unverified" (atau DB belum ada)
{ "mode": "unverified", "date_key": null, "is_trading_day": false, "rows": [], "notice": "..." }
```
