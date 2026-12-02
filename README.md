# BroksumID

**Pipeline Data Warehouse Mikrostruktur IDX & Web Dashboard OLAP Lokal**

**BroksumID** (CLI binary: `broksum-rs`) menggabungkan **pipeline *data capture* Rust + Embedded DuckDB Star Schema** (*zero-daemon*, Pure-SQL ETL idempoten) dengan **server REST API *read-only* lokal (`axum`) dan SPA React/TypeScript** untuk menganalisis kontras antara **"Niat (Antrean Orderbook Intraday)"** dan **"Realisasi (Broker Summary & Arus Asing EOD)"** di Bursa Efek Indonesia (IDX).

- **Mode Adaptif Ganda:**
  - **`hybrid_3b` (Opsi 3B):** Mengintegrasikan orderbook intraday multi-level hingga 48 level (`S1`) + broker summary per saham (`S2`) dari `api.co.id` dengan ringkasan 945 emiten (`S3`) + 88 broker nasional (`S4`) dari IDX publik → menghasilkan 5 klasifikasi anomali (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`).
  - **`fallback_3a` (Opsi 3A — Pure IDX):** Otomatis aktif bila API key tidak mencakup endpoint berbayar (`HTTP 401/403`) dengan **0 request `api.co.id`**, lalu menganalisis tekanan *best bid/offer*, *foreign flow*, dan konsentrasi broker pasar murni dari `S3 + S4`.
- **Imutabel & Reproducible:** Seluruh payload mentah disimpan apa adanya di `staging/YYYYMMDD/`, sehingga `warehouse/idx_dw.duckdb` dapat dibangun ulang kapan saja secara lossless.

---

## 1. Arsitektur Sistem

```mermaid
flowchart LR
    EXT["Sumber Data\nS1/S2 api.co.id · S3/S4 IDX"] --> CLI["broksum-rs CLI\npreflight · capture · load · analyze\n(serve · seed-demo)"]
    CLI --> STG["staging/YYYYMMDD/\nRaw JSON + _manifest.jsonl"]
    STG --> DW[("warehouse/idx_dw.duckdb\nStar Schema: 5 Dim + 4 Fact")]
    DW --> ANA["CLI: broksum-rs analyze\n(Table / JSON)"]
    DW -->|"Ephemeral RO + Lock Retry"| API["Web API: broksum-rs serve\n(Axum /api/v1/* + ServeDir)"]
    API --> SPA["Frontend SPA (web/)\nReact 19 · TS · Tailwind · SVG"]
```

Detail lengkap Star Schema, konkurensi DuckDB, dan pemetaan modul tersedia di [`docs/architecture.md`](docs/architecture.md).

---

## 2. Quickstart Demo Offline (2 Menit, Tanpa API Key)

Seluruh fitur Web Dashboard dapat langsung dicoba menggunakan dataset demo offline dari `tests/fixtures/` (0 panggilan internet, 0 kuota API):

### Cara Cepat (1 Perintah)
```bash
# Menyalakan API backend + Vite HMR (http://localhost:5173)
# Otomatis memakai demo_data/ jika warehouse/idx_dw.duckdb belum ada
./scripts/up --demo
# (atau cukup `up --demo` jika direnv/.envrc aktif)
```

Atau jalankan versi **satu port** (build produksi `web/dist` disajikan langsung oleh Rust di `http://127.0.0.1:8080`):
```bash
./scripts/dev.sh demo
```

### Cara Manual Ekuivalen
```bash
./scripts/cargo.sh build --all-targets
target/debug/broksum-rs seed-demo --out-dir demo_data
npm --prefix web install && npm --prefix web run build
target/debug/broksum-rs serve \
  --db demo_data/idx_dw.duckdb \
  --warehouse-dir demo_data \
  --staging-dir demo_data/staging
```

---

## 3. Alur Pengembangan & Verifikasi

```bash
# Jalankan backend + frontend Vite HMR secara bersamaan (Ctrl+C menghentikan keduanya bersih)
./scripts/up

# Jalankan seluruh verifikasi offline: Rust tests + Vitest + TypeScript/Vite build
./scripts/dev.sh check
```

> **Catatan Build Rust:** Proyek ini memakai `duckdb` dengan fitur `bundled` (kompilasi C++). Gunakan selalu `./scripts/cargo.sh build --all-targets` atau `./scripts/cargo.sh test` (bukan `cargo check`/`cargo run`/`--bin`) agar cache C++ tetap hangat.

---

## 4. Ringkasan Subcommand CLI

| Subcommand | Fungsi | Contoh Penggunaan |
|---|---|---|
| `preflight` | Uji 2-hit `api.co.id` (`S1`+`S2`) dan kunci mode `hybrid_3b` / `fallback_3a` | `broksum-rs preflight --env dev --save-fixtures` |
| `capture` | Ambil payload mentah 1 slot (`pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx`) | `broksum-rs capture --slot eod-idx --and-load` |
| `load` | Jalankan ETL Pure-SQL idempoten dari `staging/` ke DuckDB | `broksum-rs load --date 20261201` |
| `analyze` | Query view analitik (`vw_daily_anomaly_3b` / `vw_daily_market_3a`) ke terminal | `broksum-rs analyze --format json` |
| `serve` | Nyalakan Web API lokal + SPA statis (`[web]` di `config.toml` / override flag) | `broksum-rs serve --port 8080` |
| `seed-demo` | Bangun bundle demo terisolasi dari `tests/fixtures/` (0 kuota API) | `broksum-rs seed-demo --out-dir demo_data` |

Panduan flag lengkap, penjadwalan `systemd --user`, dan konfigurasi rahasia ada di [`docs/operations.md`](docs/operations.md).

---

## 5. Ringkasan REST API (`/api/v1/*`)

Seluruh endpoint bersifat **GET read-only** terhadap DuckDB lokal:

- `GET /api/v1/meta` — Mode aktif, status kesiapan warehouse, watchlist, dan *freshness* slot.
- `GET /api/v1/dates` — Daftar tanggal bursa & hari libur dari `Dim_Date`.
- `GET /api/v1/watchlist/anomalies` — Ringkasan 15 emiten watchlist (adaptif `hybrid_3b` / `fallback_3a` / `unverified`).
- `GET /api/v1/stocks/{code}/overview` — Header harga/arus asing + *plain-language insight* deterministik.
- `GET /api/v1/stocks/{code}/orderbook` — Rasio 3 slot & *depth ladder* hingga 48 level (`S1`).
- `GET /api/v1/stocks/{code}/brokers` — Top Net Buyers vs Sellers & KPI Top-3 (`S2`).
- `GET /api/v1/stocks/{code}/history` — Seri waktu multi-hari untuk grafik tren & *cross-filtering*.
- `GET /api/v1/market/stocks` — Screener ~945 emiten IDX & Top-10 Foreign Inflow/Outflow (`S3`).
- `GET /api/v1/market/brokers` — Peringkat ~88 broker nasional & konsentrasi pasar (`S4`).
- `GET /api/v1/health/warehouse` — Audit 9 tabel Star Schema, kuota `api.co.id`, dan matriks 5 slot.

Spesifikasi kontrak JSON lengkap (termasuk sentinel `RatioValue` untuk `999999.0` → `∞ (Offer 0)`) tersedia di [`docs/api.md`](docs/api.md).

---

## 6. Struktur Repositori

```text
broksum-rs/
├── src/
│   ├── main.rs            # Entrypoint CLI (6 subcommand)
│   ├── lib.rs             # Permukaan library publik
│   ├── config.rs          # Loader config.toml ([web], watchlist, quota, env)
│   ├── preflight.rs       # Verifikasi 2-hit api.co.id
│   ├── http/              # Klien HTTP IDX (S3/S4) & api.co.id (S1/S2)
│   ├── staging.rs         # Staging JSON atomik + _manifest.jsonl
│   ├── capture.rs         # Orkestrasi 5 slot bursa WIB
│   ├── warehouse.rs       # DuckDB embedded ETL runner (sql/00..13)
│   ├── analytics.rs       # Runner view analitik (sql/20..21)
│   ├── demo_seed.rs       # Generator bundle demo offline
│   └── web/               # Axum API (routes, db, dto, queries/{meta,watchlist,stock,market,health})
├── sql/                   # DDL Star Schema, Pure-SQL ETL, & view analitik
├── web/                   # Frontend SPA (React 19 + TS + Vite + Tailwind + SVG kustom)
├── config/                # Templat config.example.toml & broksum.env.example
├── deploy/systemd/        # Unit template oneshot & 5 timer weekday WIB
├── scripts/               # cargo.sh, dev.sh, & alias singkat `up`
├── tests/                 # Fixtures lokal & integration tests (offline, wiremock, DuckDB)
├── docs/                  # Dokumentasi terpadu, katalog data, & laporan akademik
├── samples/               # Bukti mentah probing sumber data bursa
├── status/                # Laporan verifikasi ulang sumber & hari libur
├── openspec/              # Spesifikasi kapabilitas & change pipeline DW (archived)
└── prototype/             # Desain visual & ekspor layar (1440×900)
```

---

## 7. Indeks Dokumentasi

- [**`docs/README.md`**](docs/README.md) — Indeks dokumentasi lengkap.
- [**`docs/architecture.md`**](docs/architecture.md) — Arsitektur fullstack, Star Schema DuckDB, & peta modul.
- [**`docs/api.md`**](docs/api.md) — Kontrak REST API `/api/v1/*`.
- [**`docs/operations.md`**](docs/operations.md) — Panduan operasional CLI, `config.toml`, & `systemd --user`.
- [**`docs/design.md`**](docs/design.md) — Desain produk 4 halaman, token visual Light/Dark, & aturan edge-case.
- [**`docs/prd-pipeline.md`**](docs/prd-pipeline.md) — PRD asli pipeline Data Warehouse.
- [**`docs/data-catalog.md`**](docs/data-catalog.md) — Katalog & skor 12 sumber data IDX.
- [**`web/README.md`**](web/README.md) — Panduan pengembangan frontend SPA.
