# Kontrak REST API Web Dashboard (`/api/v1/*`)

Semua endpoint disajikan oleh `broksum-rs serve` (`src/web/routes.rs`) dalam format `application/json`, bersifat **GET read-only**, dan **tidak pernah** memanggil jaringan eksternal.

---

## 1. Perilaku Umum, Sentinel & Error

### 1.1. Representasi Rasio Sentinel (`RatioValue`)
Untuk mencegah nilai sentinel SQL `999999.0` (saat `OfferVolumeLot = 0` dan `BidVolumeLot > 0`) merusak skala grafik, seluruh field rasio diserialisasi sebagai objek `RatioValue`:
```json
{
  "value": 2.45,
  "is_infinite_bid": false,
  "display": "2.45x"
}
```
- Jika nilai mentah `>= 999998.5` atau non-finite → `{"value": null, "is_infinite_bid": true, "display": "∞ (Offer 0)"}`.
- Jika `NULL` → `{"value": null, "is_infinite_bid": false, "display": "N/A"}`.

### 1.2. Format Error & Lock Concurrency
- **400 Bad Request** (mis. format `date` bukan 8 digit `YYYYMMDD`): `{"error": "..."}`
- **404 Not Found** (mis. saham tidak ada di `Dim_Stock` atau rute `/api/v1/*` tidak dikenal): `{"error": "..."}` (rute non-`/api/*` diarahkan ke `index.html` untuk SPA routing).
- **503 Service Unavailable**:
  - Jika DuckDB belum ada saat endpoint selain `/meta`, `/dates`, `/watchlist/anomalies`, dan `/health/warehouse` dipanggil → `{"error": "Warehouse DuckDB belum tersedia..."}`.
  - Jika DuckDB sedang terkunci oleh `broksum-rs load` melebihi 8× retry (~3 detik) → status `503` dengan header **`Retry-After: 1`** dan `{"error": "..."}`.

---

## 2. Daftar 10 Endpoint (`GET /api/v1/*`)

| # | Endpoint | Query Params (Default) | Deskripsi |
|---|---|---|---|
| 1 | `/api/v1/meta` | — | Mode efektif (`hybrid_3b` / `fallback_3a` / `unverified`), `warehouse_ready`, `latest_trading_date`, daftar `watchlist`, dan indikator `freshness` (`_manifest.jsonl` atau fallback fakta DuckDB). Tetap HTTP 200 dengan `warehouse_ready: false` bila DB belum dibuat. |
| 2 | `/api/v1/dates` | `limit` (`60`) | Daftar tanggal dari `Dim_Date` (`date_key`, `full_date`, `day_of_week`, `is_trading_day`, `has_s1..has_s4`) urut terbaru. |
| 3 | `/api/v1/watchlist/anomalies` | `date` (latest trading day) | **Tagged union** berdasarkan `mode`: `hybrid_3b` (`rows_3b` dari `vw_daily_anomaly_3b`, `label_counts`, `default_stock`), `fallback_3a` (`rows_3a` dari `vw_daily_market_3a`, `summary_3a`, `default_stock`), atau `unverified` (`rows: []`, `notice`). |
| 4 | `/api/v1/stocks/{code}/overview` | `date` (latest trading day) | Header OHLC/foreign/non-regular (`StockHeader`) + blok adaptif `mode`: `detail_3b` (label, `plain_summary`, rasio 3 slot, Top-3 broker) & `detail_3a` (S3 pressure + top market broker S4), atau `notice` jika `unverified`. |
| 5 | `/api/v1/stocks/{code}/orderbook` | `date`, `slot` (`PRE_CLOSE`), `levels` (`48`) | Ringkasan rasio 3 slot (`slot_ratios`) dan *depth ladder* (`levels`) dari `Fact_OrderbookSnapshot`. |
| 6 | `/api/v1/stocks/{code}/brokers` | `date`, `top` (`10`), `sort` (`net_lot` \| `net_value`) | Top Net Buyers, Top Net Sellers, KPI Top-3 (`top3_net_buy`, `top3_net_sell`, `top3_net_diff`), dan daftar broker dari `Fact_StockBrokerSummary`. `display_name` otomatis fallback ke `id_firm` bila `firm_name` bernilai `null`. |
| 7 | `/api/v1/stocks/{code}/history` | `end_date` (latest), `days` (`10`) | Seri waktu multi-hari (`points`) berisi `close_price`, `previous_price`, `net_foreign_flow`, `top3_net_*`, `label` (3B), dan `bid_offer_pressure_ratio`. |
| 8 | `/api/v1/market/stocks` | `date`, `q`, `filter` (`all`), `sort` (`net_foreign`), `dir` (`desc`), `page` (`1`), `page_size` (`50`) | Screener ~945 emiten S3 (`filter`: `all` \| `watchlist` \| `foreign_inflow` \| `high_non_regular`) beserta daftar `top_foreign_buy` & `top_foreign_sell` (Top 10). |
| 9 | `/api/v1/market/brokers` | `date`, `q`, `sort` (`value`), `dir` (`desc`) | Daftar ~88 broker nasional S4 (`sort`: `value` \| `volume` \| `frequency`) dan KPI konsentrasi pasar (`top1_share_pct`, `top5_share_pct`, `top10_share_pct`). |
| 10 | `/api/v1/health/warehouse` | `days` (`14`) | Status `pipeline_state.json`, kuota `quota_state.json` (tanpa secret), ukuran file DB, jumlah baris 9 tabel Star Schema (`table_counts`), dan matriks kelengkapan 5 slot harian (`slot_matrix`). |

---

## 3. Contoh Tagged Union & Fallback

### `GET /api/v1/watchlist/anomalies`
- Saat `mode == "hybrid_3b"`:
  ```json
  {
    "mode": "hybrid_3b",
    "date_key": 20261201,
    "is_trading_day": true,
    "default_stock": "BBCA",
    "label_counts": { "VALID_ACCUMULATION": 4, "POTENTIAL_FAKE_BID": 2 },
    "rows_3b": [ ... ]
  }
  ```
- Saat `mode == "fallback_3a"`:
  ```json
  {
    "mode": "fallback_3a",
    "date_key": 20261201,
    "is_trading_day": true,
    "default_stock": "BBCA",
    "summary_3a": {
      "bid_dominant_count": 6,
      "offer_dominant_count": 2,
      "net_foreign_total": 125000.0,
      "market_top_broker_id_firm": "YP",
      "market_top_broker_share_pct": 12.4
    },
    "rows_3a": [ ... ]
  }
  ```
- Saat `mode == "unverified"` atau DB belum ada:
  ```json
  {
    "mode": "unverified",
    "date_key": null,
    "is_trading_day": false,
    "rows": [],
    "notice": "..."
  }
  ```
