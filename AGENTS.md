# AGENTS.md — Panduan Tim Agentic Development (`broksum-rs` — Pola Orchestrator–Worker)

Dokumen ini adalah panduan resmi tim agentic dan blueprint operasional untuk mengeksekusi change OpenSpec [`idx-dw-pipeline`](openspec/changes/archive/2026-11-22-idx-dw-pipeline/proposal.md) menggunakan pola **Orchestrator–Worker** (misalnya lewat `swarm`, subagent, atau harness agentic).

Dokumen referensi proyek:
- Product Requirements (Pipeline DW): `docs/prd-pipeline.md`
- Product & UI/UX Handover (Web Dashboard): `docs/design.md`
- Aesthetic & Taste Design Context (Anti-Candy / Anti-Slop): `.impeccable.md` (lokal saja, di-gitignore; padanan publiknya ada di `docs/design.md`)
- Full Spec Web Dashboard (PRD/MVP, API Contract & Harness): `docs/superpowers/specs/2026-12-01-web-dashboard-prd-design.md`
- Tech Stack & Constraints: `docs/architecture.md`
- Scraping & API Catalog: `docs/data-catalog.md`
- OpenSpec Change (Pipeline DW, Archived): `openspec/changes/archive/2026-11-22-idx-dw-pipeline/` (`proposal.md`, `specs/`, `design.md`, `tasks.md`)

---

## 1. Arsitektur Tim & Batas Kepemilikan (File Ownership)

Agar tidak terjadi konflik edit antar-worker dan setiap worker dapat diverifikasi secara independen, kepemilikan file dibagi tegas per boundary modul:

```mermaid
flowchart TD
    O["Orchestrator (Lead / Integrator)"]
    W1["Worker 1: bootstrap-config\n(Scaffolding, Config, Quota, Preflight)"]
    W2["Worker 2: ingestor-http\n(IDX & api.co.id Clients, Staging, Capture)"]
    W3["Worker 3: warehouse-sql\n(DuckDB Crate, Star Schema, ETL SQL, Analytics)"]
    W4["Worker 4: ops-systemd\n(systemd Timers/Services, Ops Docs)"]
    W5["Worker 5: qa-verifier\n(Read-only / Test Audit, E2E & Spec Verification)"]

    O -->|"Wave 1: Scaffolding + Fixtures"| W1
    W1 -->|"Cargo.toml + Fixtures + Config traits"| O
    O -->|"Wave 2 (Paralel)"| W2
    O -->|"Wave 2 (Paralel)"| W3
    O -->|"Wave 2 (Paralel)"| W4
    W2 -->|"PR/Branch: HTTP + Staging"| O
    W3 -->|"PR/Branch: DuckDB + SQL + Analytics"| O
    W4 -->|"PR/Branch: systemd + Docs"| O
    O -->|"Wave 3: Wiring main.rs + E2E"| W5
    W5 -->|"Pass/Fail Report vs OpenSpec"| O
```

### Matriks Peran & Kepemilikan File

| Peran | Mode Workspace | File yang Dimiliki (Exclusive Write) | Tugas OpenSpec (`tasks.md`) |
|---|---|---|---|
| **Orchestrator** | `inherit` (repo utama) | `src/main.rs` (wiring akhir), merge/integrasi branch worker, update checkbox `tasks.md`, eksekusi *live preflight* bersama user | Koordinasi & Task `7.1`, `7.2` |
| **Worker 1 (`bootstrap-config`)** | `share` | `Cargo.toml`, `.gitignore`, `config/*`, `tests/fixtures/*`, `src/config.rs`, `src/preflight.rs` | Group `1` (`1.1–1.3`) & Group `2` (`2.1–2.2`) |
| **Worker 2 (`ingestor-http`)** | `share` | `src/staging.rs`, `src/http/idx.rs`, `src/http/api_co_id.rs`, `src/capture.rs`, `tests/integration_http.rs` | Group `3` (`3.1–3.4`) |
| **Worker 3 (`warehouse-sql`)** | `share` | `sql/*.sql`, `src/warehouse.rs`, `src/analytics.rs`, `tests/integration_dw.rs` | Group `4` (`4.1–4.4`) & Group `5` (`5.1–5.3`) |
| **Worker 4 (`ops-systemd`)** | `share` | `deploy/systemd/*`, `README.md` / `docs/operations.md` | Group `6` (`6.1–6.2`) |
| **Worker 5 (`qa-verifier`)** | `inherit` (read-only audit, atau `share` khusus `tests/integration_e2e.rs`) | Audit terhadap seluruh `specs/*/spec.md`, jalankan `cargo test`, validasi `systemd-analyze verify`, tulis `tests/integration_e2e.rs` | Verifikasi Gate & Task `7.1` |

> [!IMPORTANT]
> **Aturan Emas Kepemilikan:** Worker 2, 3, dan 4 **dilarang** mengubah `Cargo.toml` secara sepihak di Wave 2. Seluruh crate inti (`tokio`, `reqwest`, `serde`, `serde_json`, `chrono`, `chrono-tz`, `clap`, `duckdb` bundled, `toml`, `anyhow`, `tracing`, `wiremock`, `tempfile`) dikunci oleh Worker 1 di Wave 1 sebelum Wave 2 dimulai.

---

## 2. Alur Eksekusi Berfase (Waves & Gates)

```mermaid
sequenceDiagram
    participant U as User (API Key Owner)
    participant O as Orchestrator
    participant W1 as bootstrap-config
    participant W2 as ingestor-http
    participant W3 as warehouse-sql
    participant W4 as ops-systemd
    participant QA as qa-verifier

    Note over O,W1: Wave 1 — Foundation & Contracts
    O->>W1: Brief Group 1 & 2 (Cargo, Fixtures, Config, Preflight)
    W1-->>O: Done + cargo test config/preflight hijau
    O->>O: Land Wave 1 ke branch utama & verifikasi kontrak struct/path

    Note over O,W4: Wave 2 — Parallel Build (Zero-Conflict Shards)
    par Paralel di workspace terpisah (share)
        O->>W2: Brief Group 3 (HTTP IDX/api.co.id + Staging + Capture)
        O->>W3: Brief Group 4 & 5 (DuckDB Star Schema + SQL ETL + Analytics)
        O->>W4: Brief Group 6 (systemd timers/service + Ops Docs)
    end
    W2-->>O: Unit + wiremock tests hijau
    W3-->>O: DuckDB schema + idempotency + 3B/3A analytics tests hijau
    W4-->>O: systemd units + docs siap

    Note over O,QA: Wave 3 — Integration & Offline Verification
    O->>O: Merge W2, W3, W4 + wire src/main.rs CLI subcommands
    O->>QA: Jalankan audit terhadap 5 OpenSpec specs + tests/integration_e2e.rs
    QA-->>O: Laporan verifikasi (pass / list bug)

    Note over U,O: Wave 4 — Live Preflight Gate (2 Hits Only!)
    O->>U: Minta DEV_API_KEY di .env (jangan di-commit)
    U-->>O: Konfirmasi .env siap
    O->>O: Jalankan `broksum-rs preflight --env dev --save-fixtures` (maks 2 hit)
    alt HTTP 200 (Opsi 3B)
        O->>W3: Reconcile field mapping sql/12 & sql/13 sesuai fixture asli
        W3-->>O: cargo test hijau dengan real fixture
    else HTTP 401/403 (Opsi 3A)
        O->>O: Kunci mode fallback_3a, verifikasi E2E Pure IDX
    end
```

---

## 3. Kontrak Antarmuka Antar-Worker (Interface Contracts)

Agar Worker 2 (`ingestor-http`) dan Worker 3 (`warehouse-sql`) bisa bekerja paralel penuh di Wave 2 tanpa saling menunggu, Orchestrator menetapkan 3 kontrak statis di akhir Wave 1:

1. **Kontrak Path Staging (dari `openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md`):**
   - S3 (IDX Stock Summary): `staging/YYYYMMDD/idx_public/stock_summary_eod.json`
   - S4 (IDX Broker Summary): `staging/YYYYMMDD/idx_public/broker_summary_eod.json`
   - S1 (`api.co.id` Orderbook): `staging/YYYYMMDD/api_co_id/orderbook_<slot>_<SYMBOL>.json` (`slot` ∈ `pre_open`, `mid_day`, `pre_close`)
   - S2 (`api.co.id` Broker Summary): `staging/YYYYMMDD/api_co_id/broker_summary_eod_<SYMBOL>.json`
   - Manifest metadata: `staging/YYYYMMDD/_manifest.jsonl` dengan field JSON:
     `{"captured_at_wib":"...","source":"...","endpoint":"...","slot":"...","symbol":null,"http_status":200,"records_total":88,"raw_file":"...","raw_volume_unit":"shares"}`
2. **Kontrak CLI Subcommands (di-wire di `src/main.rs` dan dipakai Worker 4 di `systemd`):**
   - `broksum-rs preflight [--env dev|prod] [--symbol BBCA] [--save-fixtures]`
   - `broksum-rs capture --slot <pre-open|mid-day|pre-close|eod-broksum|eod-idx> [--date YYYYMMDD] [--env dev|prod] [--and-load]`
   - `broksum-rs load [--date YYYYMMDD] [--staging-dir <path>] [--db <path>]`
   - `broksum-rs analyze [--mode auto|3b|3a] [--date YYYYMMDD] [--format table|json]`
3. **Kontrak Schema Fixture Lokal (`tests/fixtures/`):**
   - Worker 1 menyalin JSON asli IDX dari [`samples/idx-stocksummary-json/response.body`](samples/idx-stocksummary-json/response.body), [`samples/idx-broksum-json/response.body`](samples/idx-broksum-json/response.body), dan [`status/2026-11-22/idx-broksum-20261121-sabtu/response.body`](status/2026-11-22/idx-broksum-20261121-sabtu/response.body) serta membuat fixture S1/S2 sementara (yang akan direkonsiliasi ulang di Wave 4 jika Opsi 3B aktif).

---

## 4. Guardrails Wajib untuk Semua Worker

> [!CAUTION]
> **Aturan Anti-Rate-Limit & Anti-Bypass (Hard Guardrails):**
> 1. **Nol Live Network Call di Wave 1–3:** Worker 1–5 **dilarang** melakukan `curl`/HTTP request ke `use.api.co.id` atau `idx.co.id` selama development & testing. Seluruh pengujian HTTP wajib memakai `wiremock` + `tests/fixtures/`.
> 2. **Live Preflight Eksklusif Milik Orchestrator (Wave 4):** Hanya Orchestrator—setelah persetujuan user—yang boleh mengeksekusi `broksum-rs preflight` (maksimal **2 hit** ke `api.co.id`).
> 3. **Dilarang Bypass:** Tidak ada kode solver Cloudflare/CAPTCHA, tidak ada login scraper (Stockbit/IPOT/RTI/Ajaib), tidak ada pemanggilan TradingView atau IDX `GetTradingInfoDaily`.
> 4. **Zero Hardcoded Secret:** Worker dilarang menuliskan API key di file mana pun atau mencetak header `x-api-co-id` di log/error.
> 5. **Verifikasi Mandiri Sebelum Lapor Selesai:** Setiap worker wajib melampirkan output perintah verifikasi (`cargo test <filter>`, `systemd-analyze verify`, dll.) saat melaporkan selesai ke Orchestrator.

---

## 5. Template Brief Siap Pakai (Copy-Paste untuk Orchestrator)

### Brief Worker 1 — `bootstrap-config` (Wave 1)
> **Owner:** Scaffolding crate, fixtures, config, quota ledger, preflight (`tasks.md` Group 1 & 2).  
> **Specs acuan:** `openspec/specs/preflight-and-config/spec.md`, `openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md`.  
> **Scope file:** `Cargo.toml`, `.gitignore`, `config/config.example.toml`, `config/broksum.env.example`, `tests/fixtures/*`, `src/config.rs`, `src/preflight.rs`, `src/lib.rs` (deklarasi modul publik).  
> **Aturan:** Pakai Rust `duckdb` crate (`bundled`). Jangan hubungi network asli; pakai `wiremock` untuk uji preflight (200→`hybrid_3b`, 401/403→`fallback_3a`, 500→non-zero tanpa ubah mode).  
> **Done criteria:** `cargo test config preflight` lulus 100%, semua fixture IDX tersalin valid dari `samples/` & `status/`.

### Brief Worker 2 — `ingestor-http` (Wave 2 — Paralel)
> **Owner:** HTTP clients (IDX & `api.co.id`), raw staging, capture orchestrator (`tasks.md` Group 3).  
> **Specs acuan:** `openspec/specs/data-capture/spec.md`, `openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md`.  
> **Scope file:** `src/staging.rs`, `src/http/idx.rs`, `src/http/api_co_id.rs`, `src/capture.rs`, `tests/integration_http.rs`. Jangan edit `Cargo.toml`.  
> **Aturan:** IDX wajib plain-first → retry 1× dengan `__cf_bm` hanya saat 403; `recordsTotal: 0` exit bersih tanpa retry; 302 gagal jelas; hormati cache 300s. `api.co.id` wajib delay 2–3s (configurable untuk test), backoff 429/5xx, hard-stop 401, dan catat quota ledger.  
> **Done criteria:** `cargo test integration_http` mencakup semua skenario di `data-capture/spec.md` dan lulus 100% tanpa akses internet.

### Brief Worker 3 — `warehouse-sql` (Wave 2 — Paralel)
> **Owner:** Star Schema DDL, Pure SQL ETL, embedded DuckDB runner, analytical views 3B & 3A (`tasks.md` Group 4 & 5).  
> **Specs acuan:** `openspec/specs/warehouse-etl/spec.md`, `openspec/specs/anomaly-analytics/spec.md`, `openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md`.  
> **Scope file:** `sql/00_schema.sql`, `sql/10_etl_idx_stock.sql`, `sql/11_etl_idx_broker.sql`, `sql/12_etl_api_orderbook.sql`, `sql/13_etl_api_broksum.sql`, `sql/20_analytics_3b.sql`, `sql/21_analytics_3a.sql`, `src/warehouse.rs`, `src/analytics.rs`, `tests/integration_dw.rs`. Jangan edit `Cargo.toml`.  
> **Aturan:** Perhatikan typo field asli IDX `TradebleShares` → `TradableShares`, konversi saham→Lot (`÷ 100.0`, `DOUBLE` agar `NonRegularVolume` odd-lot presisi), UTC→WIB, normalisasi ticker, auto-upsert `Dim_Broker` dari S4, serta idempotency saat `load` dijalankan 2×.  
> **Done criteria:** `cargo test integration_dw` lulus untuk: schema init, double-run idempotency, multi-slot non-overwrite, holiday `IsTradingDay=false`, semua label 3B (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`), dan view 3A.

### Brief Worker 4 — `ops-systemd` (Wave 2 — Paralel)
> **Owner:** `systemd` user timers/service & panduan operasional (`tasks.md` Group 6).  
> **Specs acuan:** `openspec/specs/market-scheduling/spec.md`, `openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md`.  
> **Scope file:** `deploy/systemd/broksum-capture@.service`, 5 file `.timer` (Mon–Fri `Asia/Jakarta`: `08:55`, `12:00`, `15:55`, `16:30`, `21:55`), `README.md`.  
> **Done criteria:** Seluruh unit memakai `EnvironmentFile`, `Type=oneshot`, timezone eksplisit `Asia/Jakarta`, lolos validasi sintaks, dan CLI flags di dokumentasi cocok 100% dengan kontrak di `design.md`.

### Brief Worker 5 — `qa-verifier` (Wave 3 — Verification Gate)
> **Owner:** Cross-cutting E2E test & audit kepatuhan terhadap seluruh 5 delta spec (`tasks.md` Task 7.1).  
> **Scope file:** `tests/integration_e2e.rs` (dan laporan temuan tanpa mengedit modul worker lain).  
> **Checklist verifikasi:**
> - Semua scenario di 5 file `openspec/specs/*/spec.md` ter-cover oleh automated test.
> - Tidak ada secret hardcoded, tidak ada pemanggilan `GetTradingInfoDaily`, tidak ada live HTTP call di `cargo test`.
> - Jalankan `cargo test` penuh dan `cargo clippy --all-targets`.  
> **Done criteria:** Laporan pass/fail terstruktur per capability; jika ada fail, kembalikan ke Orchestrator untuk di-route ke worker pemilik file terkait.

---

## 6. Kapan Cukup Pakai 1–2 Worker vs Tim Penuh 5 Worker?

- **Tim Penuh (1 Orchestrator + 4–5 Worker):** Ideal bila Anda ingin kecepatan paralel maksimal di Wave 2 (HTTP ingestor, DuckDB/SQL ETL+Analytics, dan `systemd` selesai bersamaan dalam 1 siklus paralel) serta review terpisah oleh `qa-verifier`.
- **Mode Ringkas (1 Orchestrator + 2 Worker):** Jika ingin hemat konteks/biaya token, gabungkan **Worker A** (`bootstrap-config` + `ingestor-http` + `ops-systemd`) dan **Worker B** (`warehouse-sql` + `analytics`), sementara Orchestrator merangkap integrasi dan verifikasi E2E.

---

## 7. Fase Lanjutan: Web Dashboard (Tahap 2 Prototyping & Tahap 3 Implementasi)

Pipeline `idx-dw-pipeline` telah selesai dan terverifikasi aktif di mode **`hybrid_3b`** (`warehouse/pipeline_state.json`). Pengembangan **Web Dashboard** bersifat *additive* (tidak menggantikan CLI/Star Schema existing) dengan arsitektur terpilih **Opsi 1** (`broksum-rs serve` + React/TypeScript SPA).

- **Acuan Utama:** [`docs/design.md`](docs/design.md) (ringkasan UI/UX, token warna/tipografi, & wireframe 5 frame FigCraft), `.impeccable.md` (lokal saja, di-gitignore — arah estetika minimalis, background bersih, anti-candy, & larangan *anti-slop*), dan [`docs/superpowers/specs/2026-12-01-web-dashboard-prd-design.md`](docs/superpowers/specs/2026-12-01-web-dashboard-prd-design.md) (PRD/MVP lengkap, kontrak API `/api/v1/*`, konkurensi DuckDB, & acceptance criteria).

### Tahap 2 — Prototyping UI (FigCraft)
- **Workspace:** `prototype/` menggunakan `scripts/prototype` (`figcraft --control 7979`) dan skill `figcraft-*`.
- **Deliverable:** 5 frame desktop `1440×900` (`01_Dashboard_Per_Saham`, `02_Radar_Anomali`, `03_Market_Explorer`, `04_DW_Pipeline_Health`, `05_State_Fallback_3A`) yang mematuhi token warna semantik, tipografi (`Schibsted Grotesk` + `JetBrains Mono`), background polos anti-candy, larangan *anti-slop*, & aturan edge-case di `docs/design.md` + `.impeccable.md` (lokal).
- **Gate:** Persetujuan user atas prototipe sebelum masuk Tahap 3 implementasi.

### Tahap 3 — Matriks Kepemilikan File Web Dashboard (Orchestrator–Worker)

| Peran | Mode Workspace | File yang Dimiliki (Exclusive Write) | Fokus Pekerjaan |
|---|---|---|---|
| **Orchestrator** | `inherit` | `Cargo.toml` (Wave 1 lock `axum`, `tower-http`), `src/main.rs` (wiring `serve` & `seed-demo`), merge | Kunci crate di Wave 1, siapkan kontrak DTO/mock, integrasikan `web/dist`. |
| **Worker A (`web-api-rust`)** | `share` | `src/web/*`, `src/demo_seed.rs`, update kecil `src/warehouse.rs` (lock-retry di `connect` + materialize views saat `load`), `tests/integration_web_api.rs` | `broksum-rs serve` (ephemeral RO DuckDB + retry, runtime `ServeDir`), 10 endpoint `GET /api/v1/*`, `seed-demo --out-dir`. |
| **Worker B (`web-ui-spa`)** | `share` | `web/**` (Vite + React + TypeScript + Tailwind + Charts + tests) | Implementasi 4 halaman sesuai prototipe `prototype/` & kontrak JSON spec. |
| **Worker C (`qa-web-verifier`)** | `inherit` / `share` | `tests/integration_web_e2e.rs`, laporan audit | Verifikasi 3B/3A/unverified, uji konkurensi `load` vs `serve`, holiday/sentinel `999999.0`, audit 0 live network & 0 secret leak. |

> [!CAUTION]
> **Guardrails Khusus Web Dashboard (Tambahan atas Bagian 4):**
> 1. **Wajib `./scripts/cargo.sh`:** Dilarang menjalankan `cargo check`, `cargo run`, atau `cargo build --bin` langsung (memicu rebuild C++ DuckDB ~20 menit & OOM). Gunakan hanya `./scripts/cargo.sh build --all-targets` dan `./scripts/cargo.sh test`.
> 2. **Tanpa `rust-embed` di MVP:** Layani `./web/dist` saat runtime via `tower-http::services::ServeDir` agar iterasi UI tidak pernah me-rebuild Rust/DuckDB.
> 3. **Nol Panggilan Eksternal dari Web:** Semua endpoint `/api/v1/*` bersifat `GET` *read-only* terhadap DuckDB & file state lokal.
> 4. **Isolasi Demo Bundle:** `seed-demo --out-dir <dir>` wajib menolak path `warehouse` / `staging` produksi.

