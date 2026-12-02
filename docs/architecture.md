# Arsitektur Sistem & Tech Stack (BroksumID)

Arsitektur menyeluruh **BroksumID** (binary CLI `broksum-rs`): pipeline batch Data Warehouse (*zero-daemon*, `systemd --user` / CLI) + server REST API read-only lokal (`axum`) & SPA React.

```mermaid
flowchart LR
    subgraph Sources["Sumber Eksternal"]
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
        SPA["web/ (React 19 + TS 5.9 + Vite 8\nTailwind CSS 4 + SVG Kustom)"]
    end

    S1 & S2 & S3 & S4 --> CAP --> STG --> ETL --> DW
    DW --> ANA
    DW -->|"Ephemeral RO + Lock Retry"| SRV
    SRV -->|"GET /api/v1/* + Static SPA"| SPA
```

---

## 1. Lapisan Pipeline & Data Warehouse

- **Mode Adaptif:**
  - `hybrid_3b`: S1 (orderbook 48 level/emiten watchlist) + S2 (broksum/emiten) + S3 (945 emiten + foreign flow) + S4 (~88 broker nasional).
  - `fallback_3a`: Aktif otomatis bila preflight 2-hit menerima `401/403` dari `api.co.id`; S1/S2 di-skip (**0 request**), hanya S3+S4.
- **Staging Imutabel (`staging/YYYYMMDD/`):** Raw JSON disimpan apa adanya + metadata ke `_manifest.jsonl`. `warehouse/idx_dw.duckdb` dapat dihapus dan di-rebuild lossless kapan saja.
- **Star Schema DuckDB (`sql/00_schema.sql`, `sql/10..13_etl_*.sql`):**
  - **5 Dimensi:** `Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`.
  - **4 Fakta:** `Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`.
  - **Transformasi Pure-SQL Idempoten:** Saham → Lot (`÷ 100.0`, `DOUBLE` untuk presisi odd-lot `NonRegularVolume`), typo IDX `TradebleShares` → `TradableShares`, UTC → WIB (`Asia/Jakarta`), upsert `ON CONFLICT`/`MERGE`.
- **View Analitik (`sql/20_analytics_3b.sql`, `sql/21_analytics_3a.sql`):**
  - `vw_orderbook_ratio_3b` (rasio Top-5 per slot; sentinel `999999.0` bila `Offer=0` & `Bid>0`), `vw_daily_anomaly_3b` (5 label), `vw_daily_market_3a` (korelasi S3+S4).

---

## 2. Lapisan Presentasi Web (`broksum-rs serve` & `web/`)

- **Backend API (`src/web/`, `src/demo_seed.rs`):**
  - `axum 0.8` + `tower-http 0.6` (`fs`, `cors`, `trace`), default `127.0.0.1:8080`.
  - Runtime `ServeDir` menyajikan `./web/dist` dengan SPA fallback ke `index.html`; `/api/v1/*` tak dikenal tetap JSON `404`. **Tanpa `rust-embed`** agar iterasi UI tidak me-rebuild C++ DuckDB.
  - **Konkurensi DuckDB (Bidirectional Lock-Retry):** Writer (`src/warehouse.rs::connect`) retry hingga 9 attempt dengan backoff `[50,100,150,250,400,500,650,800,1000]` ms + jitter (~4,05s) & materialisasi `vw_*` saat `load`. Reader (`src/web/db.rs::query_readonly`) memakai `spawn_blocking` + koneksi **ephemeral `AccessMode::ReadOnly`** (*open → query → drop*) dengan retry hingga 8× (~3s); bila masih terkunci → `HTTP 503` + `Retry-After: 1`.
  - 10 endpoint `GET /api/v1/*` murni read-only (0 panggilan eksternal). `seed-demo --out-dir <dir>` membangun bundle offline dari `tests/fixtures/` (menolak path `warehouse`/`staging` produksi).
- **Frontend SPA (`web/`):**
  - **Tech Stack:** React 19, TypeScript 5.9, Vite 8 (Rolldown), Tailwind CSS 4, React Router 7 (`react-router`), Vitest 5 + React Testing Library.
  - Seluruh grafik dibangun dengan **SVG kustom & HTML/CSS** (tanpa library charting eksternal).

---

## 3. Peta Modul Kode Sumber

### Backend Rust (`src/`)
| Modul | Peran |
|---|---|
| `main.rs` / `lib.rs` | Entrypoint CLI (`preflight`, `capture`, `load`, `analyze`, `serve`, `seed-demo`) & permukaan library |
| `config.rs` / `preflight.rs` | Loader `config.toml` (`[web]`), proteksi env secret, ledger kuota, gerbang preflight 2-hit |
| `http/{idx,api_co_id}.rs` | Klien IDX (plain-first, `__cf_bm` 1× pada 403, cache 300s) & `api.co.id` (delay 2.5s, backoff) |
| `staging.rs` / `capture.rs` | Penulisan atomik payload + `_manifest.jsonl`; orkestrator 5 slot harian |
| `warehouse.rs` / `analytics.rs` | Koneksi DuckDB ber-retry, ETL Pure-SQL (`sql/00..13`), materialisasi `vw_*`, query `analyze` |
| `demo_seed.rs` | Builder bundle demo offline terisolasi dari `tests/fixtures/` |
| `web/{mod,routes,db,dto}.rs` | Server Axum, router `/api/v1/*` + `ServeDir`, ephemeral RO lock-retry, DTO & `RatioValue` |
| `web/queries/` | Query DuckDB terparameterisasi (`common`, `meta`, `watchlist`, `stock`, `market`, `health`) |

### Frontend SPA (`web/src/`)
| Modul | Peran |
|---|---|
| `api/{client,types}.ts` | Fetcher `/api/v1/*` (auto-retry 503) & tipe DTO TypeScript |
| `context/OlapContext.tsx` | State OLAP global (`selectedDate`, `range`, `theme`, `⌘K`) |
| `components/{TopBar,QuickSearchModal,AnomalyBadge,EmptyStates}.tsx` | Shell navigasi, modal `⌘K`, badge 5 label, empty/holiday states |
| `components/{stock,radar,market}/` | Komponen panel & grafik SVG per domain (Halaman 1–3) |
| `pages/` | 4 halaman (`StockDashboardPage`, `RadarAnomaliPage`, `MarketExplorerPage`, `PipelineHealthPage`) |
| `styles/tokens.css` & `utils/format.ts` | Token Light/Dark & utilitas format Rupiah/Lot/persen/fallback `FirmName` |

---

## 4. Disiplin Build Cache (`scripts/cargo.sh`)

`duckdb` (`bundled`) mengompilasi C++ dari sumber. Menjalankan `cargo check`, `cargo build --bin`, atau `cargo run` langsung menghasilkan *unit hash* berbeda dari `cargo test` dan memicu rebuild C++ (~20 menit). Selalu gunakan:
- `./scripts/cargo.sh build --all-targets` / `./scripts/cargo.sh test` (atau `./scripts/dev.sh check` / `./scripts/up [--release]`).
