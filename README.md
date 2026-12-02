# BroksumID (`broksum-rs`)

[![Release](https://img.shields.io/github/v/release/OkaaJelantik/broksum-rs?include_prereleases&label=release)](https://github.com/OkaaJelantik/broksum-rs/releases)
[![Release Workflow](https://github.com/OkaaJelantik/broksum-rs/actions/workflows/release.yml/badge.svg)](https://github.com/OkaaJelantik/broksum-rs/actions/workflows/release.yml)
[![Version](https://img.shields.io/badge/version-0.1.0-blue)](Cargo.toml)
[![Rust](https://img.shields.io/badge/Rust-2021%20(stable)-orange?logo=rust)](Cargo.toml)
[![React](https://img.shields.io/badge/React-19%20%2B%20TS%205.9-61DAFB?logo=react)](web/package.json)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](Cargo.toml)

**Pipeline Data Warehouse Mikrostruktur IDX & Web Dashboard OLAP Lokal**

**BroksumID** (CLI binary: `broksum-rs`) menggabungkan **pipeline *data capture* Rust + Embedded DuckDB Star Schema** (*zero-daemon*, Pure-SQL ETL idempoten) dengan **server REST API *read-only* lokal (`axum`) dan SPA React/TypeScript** untuk menganalisis kontras antara **"Niat (Antrean Orderbook Intraday)"** dan **"Realisasi (Broker Summary & Arus Asing EOD)"** di Bursa Efek Indonesia (IDX).

---

## Daftar Isi

- [Fitur Utama](#fitur-utama)
- [Technology Stack](#technology-stack)
- [Arsitektur Proyek](#arsitektur-proyek)
- [Memulai (Getting Started)](#memulai-getting-started)
- [Struktur Proyek](#struktur-proyek)
- [Alur Pengembangan (Development Workflow)](#alur-pengembangan-development-workflow)
- [Standar Kode & Guardrails (Coding Standards)](#standar-kode--guardrails-coding-standards)
- [Pengujian (Testing)](#pengujian-testing)
- [Berkontribusi (Contributing)](#berkontribusi-contributing)
- [Indeks Dokumentasi](#indeks-dokumentasi)
- [Lisensi (License)](#lisensi-license)

---

## Fitur Utama

- **Mode Adaptif Ganda (`hybrid_3b` / `fallback_3a`):**
  - **`hybrid_3b` (Opsi 3B):** Mengintegrasikan orderbook intraday multi-level hingga 48 level (`S1`) + broker summary per saham (`S2`) dari `api.co.id` dengan ringkasan ~945 emiten (`S3`) + ~88 broker nasional (`S4`) dari IDX publik → menghasilkan 5 klasifikasi anomali (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`).
  - **`fallback_3a` (Opsi 3A — Pure IDX):** Otomatis aktif apabila preflight 2-hit menerima `HTTP 401/403` dari `api.co.id` (**0 request `api.co.id`**), lalu menganalisis tekanan *best bid/offer*, *foreign flow*, dan konsentrasi broker pasar murni dari `S3 + S4`.
- **Staging Imutabel & Rebuild Lossless:** Seluruh payload mentah disimpan apa adanya di `staging/YYYYMMDD/` beserta `_manifest.jsonl`, sehingga `warehouse/idx_dw.duckdb` dapat dihapus dan dibangun ulang kapan saja secara deterministik.
- **Star Schema DuckDB & Pure-SQL ETL Idempoten:** 5 tabel Dimensi + 4 tabel Fakta dengan konversi otomatis saham → Lot (`÷ 100.0`, `DOUBLE` untuk presisi odd-lot), normalisasi typo IDX (`TradebleShares` → `TradableShares`), konversi UTC → WIB (`Asia/Jakarta`), serta penandaan hari libur (`IsTradingDay = false`).
- **Web Dashboard OLAP 4 Halaman (`broksum-rs serve`):** 10 endpoint `GET /api/v1/*` *read-only* dengan grafik **SVG kustom**, tema ganda (*Clean Daylight Light* & *Calm Obsidian Dark*), pencarian cepat `⌘K`/`Ctrl+K`, serta ketahanan *edge-case* (sentinel `999999.0` → `∞ (Offer 0)`, `FirmName = NULL` fallback ke `IDFirm`).
- **Demo Offline 0 Kuota:** Perintah `seed-demo` dan `./scripts/up --demo` membangun dataset lokal dari `tests/fixtures/` tanpa API key maupun panggilan internet.
- **Penjadwalan Tanpa Daemon:** 5 unit timer `systemd --user` (Senin–Jumat, zona waktu eksplisit `Asia/Jakarta`).

---

## Technology Stack

### Backend, CLI & Data Warehouse (`Cargo.toml`)
| Komponen | Teknologi & Versi | Peran |
|---|---|---|
| Bahasa & Runtime | **Rust** (Edition 2021, stable), **Tokio** `1` (`full`) | CLI async, HTTP capture, & web server |
| OLAP Warehouse | **DuckDB** `1` (`bundled` C++17) | Embedded Star Schema & Pure-SQL ETL |
| Web Server & Middleware | **Axum** `0.8`, **tower-http** `0.6` (`fs`, `cors`, `trace`) | REST API `/api/v1/*` & static `ServeDir` |
| HTTP Client | **reqwest** `0.12` (`json`, `rustls-tls`, `cookies`, `gzip`) | Capture `S1–S4` (IDX & `api.co.id`) |
| CLI & Konfigurasi | **clap** `4` (`derive`), **toml** `0.8`, **serde** / **serde_json** `1` | 6 subcommand CLI & parsing `config.toml` |
| Waktu & Observabilitas | **chrono** `0.4`, **chrono-tz** `0.10`, **tracing** `0.1`, **anyhow** `1` | Konversi WIB (`Asia/Jakarta`) & structured logging |
| Dev / Testing | **wiremock** `0.6`, **tempfile** `3`, **tower** `0.5` | Mock HTTP offline & sandbox DuckDB |

### Frontend SPA (`web/package.json`)
| Komponen | Teknologi & Versi | Peran |
|---|---|---|
| UI Framework & Bahasa | **React** `19`, **TypeScript** `5.9` | SPA OLAP 4 halaman & tipe DTO ketat |
| Routing & Styling | **React Router** `7.18+`, **Tailwind CSS** `4.3+` (`@tailwindcss/vite`) | Navigasi client-side & token Light/Dark |
| Build & Visualisasi | **Vite** `8.4+` (Rolldown), **SVG kustom + HTML/CSS** | Bundling cepat tanpa library charting eksternal |
| Testing | **Vitest** `5.1+`, **React Testing Library** `16.2+`, **jsdom** `26` | Unit & component test frontend |

### Orkestrasi & CI/CD
| Komponen | Teknologi | Peran |
|---|---|---|
| Penjadwalan Lokal | **systemd --user** (≥235, `OnCalendar=` `Asia/Jakarta`) | 5 slot capture weekday (`08:55`–`21:55` WIB) |
| CI/CD Release | **GitHub Actions** (`.github/workflows/release.yml`) | Build & package `linux-x86_64` + `SHA256SUMS.txt` |

---

## Arsitektur Proyek

```mermaid
flowchart LR
    subgraph Sources["Sumber Eksternal"]
        S1["S1: api.co.id Orderbook (3x Intraday)"]
        S2["S2: api.co.id Broksum/Saham (EOD)"]
        S3["S3: IDX GetStockSummary (945 Emiten)"]
        S4["S4: IDX GetBrokerSummary (88 Broker)"]
    end

    subgraph Pipeline["Backend Pipeline (Rust CLI)"]
        CAP["preflight / capture"]
        STG["staging/YYYYMMDD/*.json\n+ _manifest.jsonl"]
        ETL["load (Pure-SQL ETL)"]
        DW[("warehouse/idx_dw.duckdb\nStar Schema: 5 Dim + 4 Fact")]
        ANA["analyze (CLI Table / JSON)"]
    end

    subgraph Web["Lapisan Presentasi Web"]
        SRV["broksum-rs serve\n(Axum /api/v1/* + ServeDir)"]
        SPA["web/ (React 19 + TS 5.9 + Vite 8\nTailwind CSS 4 + SVG Kustom)"]
    end

    S1 & S2 & S3 & S4 --> CAP --> STG --> ETL --> DW
    DW --> ANA
    DW -->|"Ephemeral RO + Lock Retry"| SRV
    SRV -->|"GET /api/v1/* + Static SPA"| SPA
```

- **Star Schema (`sql/00_schema.sql`):** 5 tabel dimensi (`Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`), 4 tabel fakta (`Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`), dan 3 view analitik (`vw_orderbook_ratio_3b`, `vw_daily_anomaly_3b`, `vw_daily_market_3a`).
- **Konkurensi DuckDB (Bidirectional Lock-Retry):** Proses writer (`src/warehouse.rs::connect`) melakukan retry hingga 9× (~4,05 dtk) dan mematerialisasi view saat `load`, sementara server web (`src/web/db.rs::query_readonly`) membuka koneksi **ephemeral `AccessMode::ReadOnly`** (*open → query → drop*) di `spawn_blocking` dengan retry hingga 8× (~3 dtk) dan mengembalikan `HTTP 503` + `Retry-After: 1` bila sedang terkunci.
- **Tanpa `rust-embed`:** `broksum-rs serve` menyajikan `./web/dist` saat runtime lewat `tower-http::services::ServeDir` agar iterasi UI tidak pernah memicu rebuild C++ DuckDB.

Detail arsitektur lengkap tersedia di [`docs/architecture.md`](docs/architecture.md).

---

## Memulai (Getting Started)

### Prasyarat

- **OS:** Linux (`systemd` ≥235 bila mengaktifkan penjadwalan otomatis `Asia/Jakarta`).
- **Rust:** Toolchain `stable` (Edition 2021) + compiler C++17 (untuk `duckdb` `bundled`).
- **Node.js:** `20.19+` atau `22.12+` (syarat Vite 8 / Vitest 5).
- **API Key `api.co.id`:** *Opsional* — tidak dibutuhkan untuk mode demo offline maupun mode `fallback_3a`.

### Quickstart Demo Offline (2 Menit, Tanpa API Key)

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

<details>
<summary>Langkah manual ekuivalen (tanpa skrip helper)</summary>

```bash
./scripts/cargo.sh build --all-targets
target/debug/broksum-rs seed-demo --out-dir demo_data
npm --prefix web install && npm --prefix web run build
target/debug/broksum-rs serve \
  --db demo_data/idx_dw.duckdb \
  --warehouse-dir demo_data \
  --staging-dir demo_data/staging
```

</details>

### Konfigurasi & Mode Produksi

1. **Siapkan konfigurasi & secret environment** (jangan pernah commit API key ke repo):
   ```bash
   cp config/config.example.toml config/config.toml
   cp config/broksum.env.example config/broksum.env && chmod 600 config/broksum.env
   set -a && source config/broksum.env && set +a
   ```
2. **Jalankan Preflight (maksimal 2 hit `api.co.id`)** untuk menetapkan mode di `warehouse/pipeline_state.json`:
   ```bash
   target/debug/broksum-rs preflight --env dev --save-fixtures
   ```
3. **Ringkasan Subcommand CLI:**

   | Subcommand | Fungsi | Contoh |
   |---|---|---|
   | `preflight` | Uji 2-hit `api.co.id` (`S1`+`S2`) & kunci mode `hybrid_3b` / `fallback_3a` | `broksum-rs preflight --env dev --save-fixtures` |
   | `capture` | Ambil payload 1 slot (`pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx`) | `broksum-rs capture --slot eod-idx --and-load` |
   | `load` | Jalankan ETL Pure-SQL idempoten dari `staging/` ke DuckDB | `broksum-rs load --date 20261201` |
   | `analyze` | Query view analitik (`vw_daily_anomaly_3b` / `vw_daily_market_3a`) ke terminal | `broksum-rs analyze --format json` |
   | `serve` | Nyalakan Web API lokal (`/api/v1/*`) + SPA statis | `broksum-rs serve --port 8080` |
   | `seed-demo` | Bangun bundle demo terisolasi dari `tests/fixtures/` (0 kuota API) | `broksum-rs seed-demo --out-dir demo_data` |

4. **Ringkasan REST API (`GET /api/v1/*`, Read-Only):**
   - `GET /api/v1/meta` · `GET /api/v1/dates` · `GET /api/v1/watchlist/anomalies`
   - `GET /api/v1/stocks/{code}/{overview,orderbook,brokers,history}`
   - `GET /api/v1/market/{stocks,brokers}` · `GET /api/v1/health/warehouse`

Panduan flag lengkap, penjadwalan 5 timer `systemd --user`, dan troubleshooting tersedia di [`docs/operations.md`](docs/operations.md); kontrak JSON lengkap tersedia di [`docs/api.md`](docs/api.md).

---

## Struktur Proyek

```text
broksum-rs/
├── src/
│   ├── main.rs            # Entrypoint CLI (6 subcommand)
│   ├── lib.rs             # Permukaan library publik
│   ├── config.rs          # Loader config.toml ([web], watchlist, quota, env)
│   ├── preflight.rs       # Verifikasi 2-hit api.co.id & state mode
│   ├── http/              # Klien HTTP IDX (S3/S4) & api.co.id (S1/S2)
│   ├── staging.rs         # Penulisan JSON atomik + _manifest.jsonl
│   ├── capture.rs         # Orkestrasi 5 slot bursa WIB
│   ├── warehouse.rs       # DuckDB embedded ETL runner (sql/00..13) + lock-retry
│   ├── analytics.rs       # Runner view analitik (sql/20..21)
│   ├── demo_seed.rs       # Generator bundle demo offline terisolasi
│   └── web/               # Axum API (routes, db, dto, queries/{meta,watchlist,stock,market,health})
├── sql/                   # DDL Star Schema (00), Pure-SQL ETL (10..13), & view analitik (20..21)
├── web/                   # Frontend SPA (React 19 + TS 5.9 + Vite 8 + Tailwind CSS 4 + SVG kustom)
│   └── src/               # api/, context/, components/, pages/, styles/, utils/, __tests__/
├── config/                # Templat config.example.toml & broksum.env.example
├── deploy/systemd/        # Unit template oneshot & 5 timer weekday WIB
├── scripts/               # cargo.sh (cache-safe), dev.sh, up, & prototype
├── tests/                 # Fixtures lokal & 9 suite integration test offline
├── docs/                  # Dokumentasi terpadu, desain UI/UX, katalog data, & laporan akademik
├── openspec/              # Spesifikasi kapabilitas & change pipeline DW (archived)
├── prototype/             # Prototipe visual 5 frame desktop (1440×900)
├── samples/ & status/     # Bukti mentah probing sumber data & uji hari libur
└── .github/workflows/     # Pipeline GitHub Actions (release.yml)
```

---

## Alur Pengembangan (Development Workflow)

### Pengembangan Harian
```bash
# Jalankan backend API + frontend Vite HMR secara bersamaan (Ctrl+C menghentikan keduanya bersih)
./scripts/up

# Jalankan seluruh gerbang verifikasi offline (Rust tests + Vitest + TypeScript/Vite build)
./scripts/dev.sh check
```

### Disiplin Build Cache Rust (`scripts/cargo.sh`)
> **Penting:** Proyek ini menggunakan `duckdb` dengan fitur `bundled` (kompilasi C++ dari sumber). Menjalankan `cargo check`, `cargo run`, atau `cargo build --bin` langsung menghasilkan *unit hash* berbeda dari `cargo test` dan dapat memicu rebuild C++ (~20 menit). Selalu gunakan:
> - `./scripts/cargo.sh build --all-targets`
> - `./scripts/cargo.sh test`
> - Profile `dev`/`test` menonaktifkan `debuginfo` (`debug = 0` di `Cargo.toml`) agar ukuran `target/` tetap ringkas; aktifkan sementara bila perlu lewat `CARGO_PROFILE_DEV_DEBUG=2 ./scripts/cargo.sh test`.

### Alur Kerja Kolaboratif & Rilis
- **Orchestrator–Worker & Batas Modul:** Perubahan lintas backend/SQL/frontend mengikuti pembagian kepemilikan file dan gerbang verifikasi di [`AGENTS.md`](AGENTS.md).
- **Rilis Otomatis (`.github/workflows/release.yml`):** Push tag `v*` (atau `workflow_dispatch` untuk dry-run) menjalankan `npm test` + `npm run build` di `web/`, `cargo build --release --locked`, lalu memaketkan `BroksumID-<tag>-linux-x86_64.tar.gz` beserta `SHA256SUMS.txt` ke GitHub Releases.

---

## Standar Kode & Guardrails (Coding Standards)

- **Nol Secret di Repositori:** API key (`DEV_API_KEY` / `PROD_API_KEY`) hanya dibaca dari environment process dan dilarang dicetak di log maupun pesan error.
- **Nol Live Network di Pengujian:** Seluruh unit dan integration test wajib berjalan 100% offline menggunakan `wiremock` dan `tests/fixtures/`.
- **Anti-Bypass & Rate-Limit Etis:** Dilarang menambahkan solver Cloudflare/CAPTCHA atau scraping login. Klien IDX memakai *plain-first* (maksimal 1× retry `__cf_bm` saat `403`, hormati cache 300 dtk); klien `api.co.id` mematuhi jeda 2–3 dtk, backoff `429/5xx`, hard-stop `401`, dan pencatatan ledger kuota.
- **Pure-SQL Idempoten & Presisi Unit:** Transformasi ETL (`sql/10..13`) wajib aman dijalankan berulang kali (`ON CONFLICT`/`MERGE`), menyimpan volume dalam satuan Lot (`DOUBLE`), dan menangani anomali skema sumber (`TradebleShares`, `Offer = 0`, `FirmName = NULL`).
- **Isolasi Demo Bundle:** `seed-demo --out-dir` wajib menolak menimpa direktori produksi `warehouse/` atau `staging/`.
- **Sistem Desain UI (`docs/design.md`):** Tipografi `Schibsted Grotesk` (`tabular-nums`) + `JetBrains Mono`, warna semantik Light/Dark via CSS custom properties (`web/src/styles/tokens.css`), dan 0 panggilan API eksternal dari browser.

---

## Pengujian (Testing)

Seluruh suite pengujian berjalan **100% offline** tanpa API key maupun akses internet:

```bash
# Gerbang verifikasi penuh (Rust + Vitest + TypeScript/Vite build)
./scripts/dev.sh check

# Hanya backend Rust (semua integration & unit tests)
./scripts/cargo.sh test

# Hanya frontend SPA (Vitest 5 + React Testing Library)
npm --prefix web test -- --run

# Validasi lint Rust & unit systemd
./scripts/cargo.sh clippy --all-targets
systemd-analyze verify deploy/systemd/broksum-capture@.service
```

### Cakupan Suite Pengujian
- **Backend Rust (`tests/`):**
  - `config_tests.rs`, `preflight_tests.rs`, `fixture_tests.rs` — Validasi `config.toml`, kuota, gerbang preflight 2-hit (`200`→`hybrid_3b`, `401/403`→`fallback_3a`, `500`→error), & integritas fixture.
  - `integration_http.rs` — Pengujian klien HTTP IDX & `api.co.id` menggunakan `wiremock` (retry `403`, `302`, `recordsTotal: 0`, backoff `429/5xx`, staging atomik).
  - `integration_dw.rs` & `integration_analytics.rs` — Inisialisasi Star Schema DuckDB (`tempfile`), idempotency `load` 2×, hari libur, 5 label anomali 3B, sentinel `999999.0`, dan view 3A.
  - `integration_web_api.rs`, `integration_web_e2e.rs`, `integration_e2e.rs` — Kontrak 10 endpoint `/api/v1/*`, SPA fallback, uji konkurensi `load` vs `serve`, & alur E2E lintas modul.
- **Frontend SPA (`web/src/__tests__/`):**
  - `format.test.ts`, `components.test.tsx`, `stock_components.test.tsx` — Utilitas format Rupiah/Lot/sentinel/fallback `FirmName`, render komponen 3B/3A, dan empty/holiday states.

---

## Berkontribusi (Contributing)

Kontribusi sangat diterima! Sebelum membuka Pull Request:

1. **Pahami arsitektur & aturan proyek:** Baca [`AGENTS.md`](AGENTS.md), [`docs/architecture.md`](docs/architecture.md), [`docs/api.md`](docs/api.md), dan [`docs/design.md`](docs/design.md).
2. **Ikuti contoh pola kode (*code exemplars*) yang sudah ada:**
   - Endpoint & query DuckDB terparameterisasi: `src/web/routes.rs`, `src/web/db.rs`, dan `src/web/queries/`
   - Integrasi HTTP berbasis mock: `tests/integration_http.rs`
   - Komponen & klien API frontend: `web/src/api/client.ts` dan `web/src/components/stock/`
3. **Pastikan semua gerbang kualitas hijau** sebelum commit/PR:
   ```bash
   ./scripts/dev.sh check
   ./scripts/cargo.sh clippy --all-targets
   ```
4. **Jaga cakupan perubahan tetap fokus:** Jangan sertakan file state runtime (`warehouse/`, `staging/`, `config/broksum.env`) atau secret ke dalam commit.

---

## Indeks Dokumentasi

- [**`docs/README.md`**](docs/README.md) — Indeks dokumentasi lengkap.
- [**`docs/architecture.md`**](docs/architecture.md) — Arsitektur fullstack, Star Schema DuckDB, & peta modul.
- [**`docs/api.md`**](docs/api.md) — Kontrak REST API `/api/v1/*`.
- [**`docs/operations.md`**](docs/operations.md) — Panduan operasional CLI, `config.toml`, & `systemd --user`.
- [**`docs/design.md`**](docs/design.md) — Desain produk 4 halaman, token visual Light/Dark, & aturan edge-case.
- [**`docs/prd-pipeline.md`**](docs/prd-pipeline.md) — PRD asli pipeline Data Warehouse.
- [**`docs/data-catalog.md`**](docs/data-catalog.md) — Katalog & skor 12 sumber data IDX.
- [**`web/README.md`**](web/README.md) — Panduan pengembangan frontend SPA.
- [**`AGENTS.md`**](AGENTS.md) — Panduan orkestrasi, batas kepemilikan modul, & guardrails pengembangan.

---

## Lisensi (License)

Proyek ini dilisensikan di bawah **MIT License** (lihat field `license = "MIT"` di [`Cargo.toml`](Cargo.toml)).
