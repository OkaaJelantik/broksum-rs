# `web/` — Frontend SPA BroksumID

Antarmuka web OLAP _read-only_ untuk mengeksplorasi data warehouse IDX (**BroksumID** / `broksum-rs`), dibangun dengan **React 19 + TypeScript 5.9 + Vite 8 + Tailwind CSS 4** dan grafik **SVG kustom** tanpa library charting eksternal.

---

## 1. Prasyarat & Perintah Utama

Membutuhkan **Node.js `20.19+` atau `22.12+`** (syarat Vite 8 / Vitest 5).

```bash
cd web
npm install        # pasang dependensi pertama kali
npm run dev        # jalankan Vite dev server di http://localhost:5173
npm test -- --run  # jalankan unit test Vitest (sekali jalan)
npm run build      # cek tipe TypeScript (`tsc -b`) + build produksi ke `web/dist/`
```

Untuk menjalankan **backend API + frontend Vite** sekaligus dari root repo (otomatis memakai `demo_data/` bila `warehouse/idx_dw.duckdb` belum ada):

```bash
./scripts/up            # atau cukup `up` jika direnv (.envrc) aktif
./scripts/up --demo     # paksa mode demo offline
```

---

## 2. Integrasi Backend & Proxy Vite

- Seluruh panggilan data dilakukan melalui [`src/api/client.ts`](src/api/client.ts) ke `/api/v1/*` (10 endpoint _read-only_, **0 panggilan API eksternal** dari browser).
- Klien otomatis melakukan 1× retry (jeda 800 ms) apabila backend mengembalikan `HTTP 503` saat DuckDB sedang terkunci oleh proses `broksum-rs load`.
- Saat mode development (`vite dev`), [`vite.config.ts`](vite.config.ts) meneruskan permintaan `/api/*` ke `process.env.VITE_API_TARGET ?? 'http://127.0.0.1:8080'`.
- Saat mode produksi lokal (`broksum-rs serve`), binary Rust menyajikan isi `web/dist/` langsung pada port yang sama (`http://127.0.0.1:8080`).

---

## 3. Struktur Direktori (`web/src/`)

```text
web/src/
├── api/
│   ├── client.ts                  # Fetcher /api/v1/* + retry 503
│   └── types.ts                   # Tipe DTO TypeScript (selaras dengan src/web/dto.rs)
├── context/
│   └── OlapContext.tsx            # State OLAP global (tanggal fokus, rentang 5H/10H/30H/Semua, tema, ⌘K)
├── components/
│   ├── TopBar.tsx                 # Navigasi 4 halaman + pemilih tanggal + mode badge + freshness
│   ├── QuickSearchModal.tsx       # Modal pencarian cepat emiten/broker (⌘K / Ctrl+K)
│   ├── AnomalyBadge.tsx           # Pill status 5 label (simbol + warna + teks Indonesia)
│   ├── EmptyStates.tsx            # Panduan DB kosong, hari libur bursa, & banner unverified
│   ├── stock/                     # Komponen Halaman 1 (Dashboard Per Saham)
│   │   ├── WatchlistSidebar.tsx
│   │   ├── StockHeaderPanel.tsx
│   │   ├── OrderbookRatioChart.tsx
│   │   ├── DepthLadderTable.tsx
│   │   ├── BrokerAnalysisPanel.tsx
│   │   ├── Pressure3aSection.tsx
│   │   └── MultiDayTrendChart.tsx
│   ├── radar/RadarCharts.tsx      # Scatter 3B/3A & bar perbandingan watchlist
│   └── market/MarketCharts.tsx    # Top-10 Foreign Flow & Top-15 Broker Nasional
├── pages/                         # 4 Halaman Utama (/, /radar, /market, /health)
├── styles/tokens.css              # Token warna semantik Light/Dark & font
├── utils/format.ts                # Format Rupiah, Lot, persentase, sentinel, & fallback FirmName
└── __tests__/                     # Suite Vitest + React Testing Library
```

---

## 4. Sistem Desain & Ketahanan Kondisi Tepi

- **Tema Ganda:** **Clean Daylight Light Mode** sebagai default (`[data-theme="light"]`) dan **Calm Obsidian Dark Mode** (`[data-theme="dark"]`) melalui CSS custom properties di [`src/styles/tokens.css`](src/styles/tokens.css).
- **Tipografi:** `Schibsted Grotesk` (dengan `font-variant-numeric: tabular-nums` pada angka) dan `JetBrains Mono` khusus kode emiten/broker serta _orderbook depth ladder_.
- **Ketahanan Edge-Case:**
  - Sentinel rasio `999999.0` (_Offer = 0_) dirender sebagai `∞ (Offer 0)` dan dibatasi di atap grafik agar skala emiten lain tetap terbaca.
  - `FirmName = NULL` otomatis jatuh ke `IDFirm` (tidak pernah mencetak `"null"`).
  - Mode `fallback_3a`, `unverified`, hari libur (`IsTradingDay = false`), serta warehouse kosong tampil dengan layar panduan informatif.
