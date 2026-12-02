# Arsitektur Sistem & Tech Stack (`broksum-rs`)

Dokumen ini menjelaskan arsitektur menyeluruh **broksum-rs**: pipeline *data capture* ke Data Warehouse DuckDB serta lapisan presentasi Web Dashboard OLAP lokal.

---

## 1. Gambaran Besar Arsitektur

`broksum-rs` menggabungkan **pipeline batch Data Warehouse** (*zero-daemon*, digerakkan `systemd --user` atau CLI manual) dengan **server API read-only lokal + SPA React** untuk eksplorasi analitik.

```mermaid
flowchart LR
    subgraph Sources["Sumber Data Eksternal"]
        S1["S1: api.co.id Orderbook (3x Intraday)"]
        S2["S2: api.co.id Broksum/Saham (EOD)"]
        S3["S3: IDX GetStockSummary (945 Emiten)"]
        S4["S4: IDX GetBrokerSummary (88 Broker)"]
    end

    subgraph Pipeline["Backend Pipeline (Rust CLI)"]
        CAP["capture / preflight"]
        STG["staging/YYYYMMDD/*.json + _manifest.jsonl"]
        ETL["load (Pure-SQL ETL)"]
        DW[("warehouse/idx_dw.duckdb\nStar Schema: 5 Dim + 4 Fact")]
        ANA["analyze (CLI Table / JSON)"]
    end

    subgraph Web["Lapisan Presentasi Web"]
        SRV["broksum-rs serve\n(Axum Read-Only API + ServeDir)"]
        SPA["web/ (React 19 + TS + Vite\nTailwind CSS 4 + SVG Kustom)"]
    end

    S1 & S2 & S3 & S4 --> CAP --> STG --> ETL --> DW
    DW --> ANA
    DW -->|"Ephemeral RO + Lock Retry"| SRV
    SRV -->|"GET /api/v1/* + Static SPA"| SPA
```

---

## 2. Lapisan Data Pipeline & Data Warehouse

### 2.1. Pengambilan Data & Staging (`src/http/`, `src/staging.rs`, `src/capture.rs`)
- **Mode Operasi Adaptif:**
  - **`hybrid_3b` (Opsi 3B):** Menggabungkan `S1` (orderbook hingga 48 level per emiten watchlist), `S2` (broker summary per emiten watchlist), `S3` (ringkasan 945 saham IDX + *foreign flow*), dan `S4` (ringkasan ~88 broker nasional IDX).
  - **`fallback_3a` (Opsi 3A — Pure IDX):** Aktif otomatis bila *preflight* 2-hit menerima `HTTP 401/403` dari `api.co.id`. Seluruh slot `S1`/`S2` dilewati dengan **0 request** ke `api.co.id`, sementara `S3` + `S4` tetap berjalan penuh.
- **Staging Imutabel (`staging/YYYYMMDD/`):**
  - Payload JSON mentah disimpan apa adanya sebelum transformasi (`idx_public/stock_summary_eod.json`, `idx_public/broker_summary_eod.json`, `api_co_id/orderbook_<slot>_<SYMBOL>.json`, `api_co_id/broker_summary_eod_<SYMBOL>.json`).
  - Setiap capture mencatat metadata ke `staging/YYYYMMDD/_manifest.jsonl`.
  - Karena staging bersifat *immutable*, file `warehouse/idx_dw.duckdb` dapat dihapus dan dibangun ulang kapan saja tanpa kehilangan data.

### 2.2. Star Schema DuckDB (`sql/00_schema.sql`, `sql/10..13_etl_*.sql`)
Embedded single-file OLAP database (`warehouse/idx_dw.duckdb`) memakai model Star Schema:
- **5 Tabel Dimensi:** `Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`.
- **4 Tabel Fakta:** `Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`.
- **Normalisasi Pure-SQL & Idempoten:**
  - Satuan saham mentah dibagi `100.0` menjadi **Lot** (`DOUBLE`, menjaga presisi *odd-lot* pada `NonRegularVolume`).
  - Penanganan typo hulu IDX `TradebleShares` → `TradableShares`.
  - Seluruh timestamp dinormalisasi ke zona waktu `Asia/Jakarta` (WIB, UTC+7).
  - Upsert idempoten (`ON CONFLICT` / `MERGE`) menjamin eksekusi `broksum-rs load` berulang tidak menggandakan baris.

### 2.3. View Analitik (`sql/20_analytics_3b.sql`, `sql/21_analytics_3a.sql`)
- **`vw_orderbook_ratio_3b`:** Menghitung rasio Bid/Offer Top-5 level per slot (`PRE_OPEN`, `MID_DAY`, `PRE_CLOSE`). Bila `OfferVolumeLot = 0` dan `BidVolumeLot > 0`, SQL menghasilkan nilai sentinel `999999.0`.
- **`vw_daily_anomaly_3b`:** Mengklasifikasikan setiap emiten watchlist menjadi 5 label (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`).
- **`vw_daily_market_3a`:** Korelasi pasar murni IDX (`S3` + `S4`) untuk mode `fallback_3a`.

---

## 3. Lapisan Presentasi Web (`broksum-rs serve` & `web/`)

### 3.1. Backend API Lokal (`src/web/`, `src/demo_seed.rs`)
- **Framework:** `axum 0.8` + `tower-http 0.6` (`fs`, `cors`, `trace`), default bind `127.0.0.1:8080` (dikonfigurasi lewat `[web]` di `config.toml` atau flag `--host`/`--port`/`--static-dir`).
- **Aset SPA Runtime (`ServeDir`):** Aset statis `./web/dist` disajikan saat runtime melalui `tower-http::services::ServeDir` dengan *SPA history fallback* ke `index.html`, dan rute `/api/v1/*` yang tidak cocok tetap mengembalikan JSON `404` (bukan HTML). Tidak memakai `rust-embed` agar iterasi frontend tidak memicu rebuild C++ DuckDB.
- **Konkurensi DuckDB (Bidirectional Lock-Retry):**
  - DuckDB adalah database single-file yang tidak mengizinkan lock write dan read-only secara bersamaan antar-proses.
  - Sisi penulis (`src/warehouse.rs::connect`) memakai *bounded lock-retry* (hingga 10× / ~5 detik) serta mematerialisasi view `vw_*` saat `load`.
  - Sisi pembaca (`src/web/db.rs::query_readonly`) menjalankan query di `tokio::task::spawn_blocking` dengan koneksi **ephemeral `AccessMode::ReadOnly`** (*open → query → drop* per request) dan retry hingga 8× (~3 detik); jika masih terkunci, mengembalikan `HTTP 503` + header `Retry-After: 1`.
- **Nol Panggilan Eksternal & Demo Seeder:** Semua endpoint `GET /api/v1/*` murni *read-only* terhadap DuckDB dan state JSON lokal. Subcommand `broksum-rs seed-demo --out-dir <dir>` membangun bundle demo terisolasi dari `tests/fixtures/` dengan 0 kuota API (dan menolak path `warehouse` / `staging` produksi).

### 3.2. Frontend SPA (`web/`)
- **Tech Stack:** React 19, TypeScript 5.9, Vite 8 (Rolldown), Tailwind CSS 4, React Router 7 (`react-router`), Vitest 5 + React Testing Library.
- **Visualisasi SVG Kustom:** Seluruh grafik analitik (Rasio Bid/Offer 3 slot, *Orderbook Depth Ladder*, *Diverging Broker Chart*, *Multi-Day Trend Chart*, *Scatter Quadrant*, *Foreign Top-10*, dan *Top Brokers Bar*) dibangun langsung dengan **SVG kustom & HTML/CSS** tanpa library charting eksternal, sehingga ukuran bundle ringan dan kontrol token warna Light/Dark presisi.

---

## 4. Peta Modul Kode Sumber

### Backend Rust (`src/`)

| Modul | Peran |
|---|---|
| `src/main.rs` | Entrypoint CLI (`preflight`, `capture`, `load`, `analyze`, `serve`, `seed-demo`) |
| `src/lib.rs` | Permukaan library publik (lapisan pipeline & web) |
| `src/config.rs` | Loader `config.toml` (termasuk `[web]`), proteksi secret env, ledger kuota |
| `src/preflight.rs` | Gerbang verifikasi 2-hit `api.co.id` & persistensi `pipeline_state.json` |
| `src/http/{idx,api_co_id}.rs` | Klien HTTP IDX (plain-first, cookie `__cf_bm` 1× pada 403, cache 300s) & `api.co.id` |
| `src/staging.rs` | Penulisan atomik payload mentah + `_manifest.jsonl` |
| `src/capture.rs` | Orkestrator 5 slot harian (`pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx`) |
| `src/warehouse.rs` | Koneksi DuckDB ber-retry & eksekusi ETL Pure-SQL (`sql/00..13`) |
| `src/analytics.rs` | Materialisasi view `vw_*` & eksekusi query `analyze` (tabel/JSON) |
| `src/demo_seed.rs` | Pembangun bundle demo offline terisolasi dari `tests/fixtures/` |
| `src/web/mod.rs` & `routes.rs` | Server Axum, router `/api/v1/*`, CORS, dan runtime `ServeDir` |
| `src/web/db.rs` | Koneksi *ephemeral* `AccessMode::ReadOnly` + bidirectional lock-retry |
| `src/web/dto.rs` | DTO JSON, konversi sentinel `RatioValue`, dan kalimat kesimpulan awam |
| `src/web/queries/` | Query DuckDB terparameterisasi per domain (`common`, `meta`, `watchlist`, `stock`, `market`, `health`) |

### Frontend SPA (`web/src/`)

| Direktori / File | Peran |
|---|---|
| `api/{client,types}.ts` | Klien HTTP `/api/v1/*` (dengan auto-retry 503) & tipe DTO TypeScript |
| `context/OlapContext.tsx` | State OLAP global (`selectedDate`, `range`, `theme`, pintasan `⌘K`) |
| `components/{TopBar,QuickSearchModal,AnomalyBadge,EmptyStates}.tsx` | Shell navigasi, pencarian cepat `⌘K`, badge 5 label, dan state kosong/libur |
| `components/stock/` | Panel & grafik Halaman 1 (`WatchlistSidebar`, `StockHeaderPanel`, `OrderbookRatioChart`, `DepthLadderTable`, `BrokerAnalysisPanel`, `Pressure3aSection`, `MultiDayTrendChart`) |
| `components/radar/RadarCharts.tsx` | Grafik Scatter 3B/3A & perbandingan 15 emiten |
| `components/market/MarketCharts.tsx` | Grafik Top-10 Foreign Flow & Top-15 Broker Nasional |
| `pages/` | 4 halaman utama (`StockDashboardPage`, `RadarAnomaliPage`, `MarketExplorerPage`, `PipelineHealthPage`) |
| `styles/tokens.css` & `utils/format.ts` | Token warna semantik Light/Dark, utilitas format Rupiah/Lot/persentase/fallback `FirmName` |

---

## 5. Disiplin Build Cache (`scripts/cargo.sh`)

Crate `duckdb` menggunakan fitur `bundled` (mengompilasi C++ DuckDB dari sumber). Di lingkungan dengan RAM terbatas, `cargo check`, `cargo build --bin`, dan `cargo run` menghasilkan *unit hash* berbeda dari `cargo test` / `cargo build --all-targets` dan memicu kompilasi ulang C++ (~20 menit).

Oleh karena itu, seluruh build dan test Rust selalu dijalankan lewat:
- `./scripts/cargo.sh build --all-targets`
- `./scripts/cargo.sh test`
- Atau runner terpadu `./scripts/dev.sh check` / `./scripts/up`.
