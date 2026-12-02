# PRD / MVP & Design Specification: `broksum-rs` Web Dashboard (OLAP & Anomaly Analytics)

**Tanggal:** 2026-12-01  
**Status:** Approved (Tahap 1 Planning ACC — siap untuk Tahap 2 Prototyping FigCraft & Tahap 3 Implementasi)  
**Basis Sistem:** `broksum-rs` (Rust + Embedded DuckDB Star Schema, terverifikasi aktif di mode **Hybrid 3B** dengan fallback **Pure IDX 3A**)  
**Arsitektur Terpilih:** **Opsi 1** — Rust Local Read-Only API (`broksum-rs serve` / Axum) + React/TypeScript SPA (`web/`)

---

## 1. Ringkasan Eksekutif & Tujuan (*Intent & Why*)

`broksum-rs` saat ini telah memiliki pipeline *data capture* terjadwal (S1–S4), penyimpanan *raw staging*, ETL *Pure SQL* idempoten ke Star Schema DuckDB (`warehouse/idx_dw.duckdb`), serta perintah CLI `analyze`. Namun hasil olahan Data Warehouse tersebut baru bisa dibaca melalui tabel teks/JSON di terminal.

**Web Dashboard** ini hadir sebagai **lapisan presentasi dan analitik OLAP tambahan** (*additive*, bukan pengganti pipeline maupun CLI yang sudah ada) dengan dua tujuan utama:

1. **Mengubah Star Schema menjadi Insight Analitik yang Langsung Terbaca:** Membantu pengguna—termasuk audiens non-trader dan dosen penguji—memahami dinamika pasar Bursa Efek Indonesia (IDX) lewat perbandingan **"Niat (Antrean Orderbook Intraday)" vs. "Realisasi (Broker Summary & Arus Asing EOD)"**, serta mendeteksi anomali seperti *Valid Accumulation*, *Potential Fake Bid*, dan *Potential Fake Offer*.
2. **Membuktikan Nilai Data Warehouse & OLAP Secara Nyata:** Memungkinkan eksplorasi multidimensi (*slice & dice* per tanggal, rentang hari bursa, emiten, slot waktu, dan broker) serta transparansi audit pipeline (kelengkapan 5 slot capture, deteksi hari libur, kepatuhan batas kuota `api.co.id`, dan jumlah baris 5 Dimensi + 4 Fakta).

### Kamus Domain Singkat (untuk Pembaca Non-Trader & Copy UI)
- **Emiten / Saham (`StockCode`):** Perusahaan tercatat di IDX (contoh: `BBCA`, `BBRI`, `TLKM`).
- **Orderbook / Antrean (S1):** Daftar antrean beli (*Bid*) dan antrean jual (*Offer*) di berbagai level harga (hingga 48 level) yang ditangkap pada 3 slot intraday (`08:55`, `12:00`, `15:55` WIB).
- **Bid/Offer Ratio:** Perbandingan total lot antrean beli vs jual di Top-5 level harga. Rasio `>= 2.0` berarti antrean beli dominan (tebal); `<= 0.5` berarti antrean jual dominan.
- **Broker Summary / Broksum (S2 & S4):** Rekap transaksi akhir hari (EOD) per anggota bursa/broker (`IDFirm` 2 huruf seperti `AZ`, `CP`, `YP`), memperlihatkan siapa pembeli bersih (*Net Buyer*) dan penjual bersih (*Net Seller*) terbesar.
- **Foreign Flow (S3):** Selisih beli vs jual investor asing (`ForeignBuyLot - ForeignSellLot`).
- **Non-Regular Volume (S3):** Volume transaksi di luar pasar reguler (pasar negosiasi/*crossing* bernilai besar).

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals (Target MVP)
- **G1 — Dashboard Visual Per Saham sebagai Halaman Pembuka:** Begitu dibuka, pengguna langsung melihat visualisasi grafik lengkap untuk satu emiten aktif (default saham paling menarik/anomali pada tanggal bursa terbaru, fallback `BBCA`), dengan *Watchlist Switcher* 1-klik untuk berpindah antar 15 saham pantauan.
- **G2 — Seluruh Analitik OLAP Tetap Utuh (4 Halaman Lengkap):**
  1. *Dashboard Per Saham* (Niat vs Realisasi + Tren Multi-Hari)
  2. *Radar Anomali & Komparasi 15 Watchlist*
  3. *Market Explorer* (~945 Saham & ~88 Broker Nasional IDX)
  4. *DW & Pipeline Health* (Audit Star Schema, Kuota, Slot, & Hari Libur)
- **G3 — Ramah Awam (*Plain-Language Insight*):** Setiap status anomali dilengkapi 1 kalimat ringkasan deterministik dalam bahasa Indonesia sehari-hari berdasarkan metrik yang memicu aturan klasifikasi.
- **G4 — Adaptif Mode 3B & Fallback 3A:** Bekerja penuh pada mode `hybrid_3b` (aktif saat ini) dan otomatis beradaptasi tanpa error pada mode `fallback_3a` (Pure IDX S3+S4) atau ketika sebagian slot S1/S2 belum terisi.
- **G5 — Nol Panggilan API Eksternal dari Web:** Seluruh data dibaca 100% dari DuckDB lokal & file state lokal (`pipeline_state.json`, `quota_state.json`, `_manifest.jsonl`).

### Non-Goals (Di Luar Ruang Lingkup MVP)
- Streaming harga *real-time* / WebSocket *tick-by-tick* (tidak sesuai arsitektur snapshot 5×/hari & batas 500 hit/bln).
- Fitur autentikasi/login multi-user, manajemen portofolio, *alert* Telegram/email, atau eksekusi order trading.
- Pengelompokan sektor saham (*Sector Filter*) secara otomatis di DuckDB—karena `Dim_Stock` saat ini belum memiliki kolom `Sector` (skema Star Schema existing dipertahankan stabil).
- Mengubah perilaku, kontrak CLI, maupun skema Star Schema dari subcommand yang sudah berjalan (`preflight`, `capture`, `load`, `analyze`) maupun jadwal `systemd` *(catatan: hardening internal minimal pada `warehouse::connect` untuk lock-retry dan materialisasi view tetap diizinkan agar aman berdampingan dengan `serve`)*.
- Menjalankan capture `api.co.id` atau `idx.co.id` dari tombol di web UI (mencegah pembakaran kuota tidak sengaja).

### Anti-Goals (Kegagalan Meski Secara Teknis Berjalan)
- **AG1 — Membentrokkan Lock DuckDB dengan `systemd`:** Web server menahan *file lock* DuckDB sehingga `broksum-rs capture --and-load` terjadwal gagal menulis data harian.
- **AG2 — Grafik Rusak oleh Sentinel `999999.0` atau Data Kosong:** Nilai sentinel `999999.0` (saat `OfferVolumeLot = 0` & `BidVolumeLot > 0`) digambar mentah pada sumbu grafik sehingga rasio saham lain (`0.5–5.0`) gepeng tak terbaca; atau halaman crash saat hari libur (`IsTradingDay = false`) maupun saat DB belum berisi data.
- **AG3 — Metrik Fiktif / Tidak Cocok dengan SQL View:** Menghitung ulang label anomali secara terpisah di frontend dengan ambang batas berbeda dari `sql/20_analytics_3b.sql`, sehingga hasil Web berbeda dari CLI `broksum-rs analyze`.
- **AG4 — Kebocoran Rahasia:** Menampilkan isi `.env`, `DEV_API_KEY`, `PROD_API_KEY`, atau ekspos bind publik `0.0.0.0` secara default tanpa perintah eksplisit.

---

## 3. Batasan Arsitektur & Integrasi dengan Sistem Existing (`broksum-rs`)

Seluruh desain dashboard tunduk pada arsitektur yang sudah berjalan di repositori ini:

| Komponen Existing | Fakta & Batasan Sistem Saat Ini | Implikasi ke Web Dashboard |
|---|---|---|
| **Sumber Data & Jadwal** (`PRD.md`, `deploy/systemd/`) | 5 slot/hari bursa (Sen–Jum WIB): `08:55`, `12:00`, `15:55` (S1 Orderbook), `16:30` (S2 Broksum), `21:55` (S3+S4 IDX). Kuota `api.co.id` 500 hit/bln (cap config 450). | Dashboard menampilkan *timestamp* kesegaran data terakhir (WIB) dan tidak boleh memicu *HTTP fetch* eksternal. |
| **Mode Aktif** (`warehouse/pipeline_state.json`) | Terverifikasi `hybrid_3b` (2026-11-22, S1 depth 48 level, S2 ~68 broker/saham), dengan fallback `fallback_3a`. | API `/api/v1/meta` membaca mode efektif dari `AppConfig::effective_mode()`; UI menyesuaikan tata letak otomatis. |
| **Star Schema DuckDB** (`sql/00_schema.sql`) | 5 Dimensi (`Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`) + 4 Fakta (`Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`). Satuan volume = **Lot** (`DOUBLE`). | Semua query web membaca langsung dari tabel & view ini. **Single source of truth** label anomali tetap `vw_daily_anomaly_3b` (`sql/20_analytics_3b.sql`) & `vw_daily_market_3a` (`sql/21_analytics_3a.sql`). |
| **Nuansa Payload S2** (`sql/13_etl_api_broksum.sql`) | `Fact_StockBrokerSummary` menyimpan `Buy/SellVolumeLot`, `Buy/SellValue`, `Buy/SellAvgPrice`, `NetVolumeLot` (tidak menyimpan `investor_group`/`frequency`). `Dim_Broker.FirmName` bisa `NULL` jika S4 belum dimuat. | UI memakai `IDFirm` (2 huruf) sebagai label utama dan fallback ke `IDFirm` bila `FirmName` bernilai `NULL`. Jangan tampilkan metrik `investor_group` di MVP. |
| **Konkurensi File DuckDB** | DuckDB adalah embedded single-file DB; proses *read-write* (`broksum-rs load` di `systemd` dengan `Restart=no`) langsung gagal bila proses lain menahan lock `ReadOnly`. | **Keputusan arsitektur (bidirectional retry):** (1) `warehouse::connect` diberi *bounded lock-retry* (hingga 10× / ~5 detik) + materialisasi view `vw_*` saat `load`; (2) `broksum-rs serve` memakai koneksi **ephemeral read-only per request** (`open → query → close` di `spawn_blocking`) dengan retry hingga 8× (~3 detik) + fallback `503 Retry-After: 1`. |
| **Build & Cache Constraint** (`scripts/cargo.sh`) | `duckdb` bundled mengompilasi C++ ~20 menit bila unit hash berubah; RAM terbatas (`CARGO_BUILD_JOBS=1`, `debug = 0`). | Semua build/test Rust **wajib** memakai `./scripts/cargo.sh build --all-targets` dan `./scripts/cargo.sh test` (dilarang `cargo check`/`cargo run`/`--bin`). |

---

## 4. Pendekatan yang Dipertimbangkan & Keputusan Arsitektur (*Approaches*)

Sebelum menyusun spesifikasi ini, tiga pendekatan arsitektur dievaluasi:

| Opsi | Deskripsi Singkat | Trade-off | Status |
|---|---|---|---|
| **Opsi 1: Rust Local API (`broksum-rs serve`) + React/TypeScript SPA (`web/`)** | Tambah subcommand `serve` (Axum) di binary Rust untuk melayani `/api/v1/*` langsung dari DuckDB (*ephemeral read-only*) dan menyajikan aset static SPA React+Vite+Tailwind+Charts dari `./web/dist` via `tower-http::ServeDir`. | Butuh proses lokal (`localhost:8080`) atau VPS/tunnel bila ingin diakses publik; menambah crate web ringan (`axum`, `tower-http`). **Keunggulan:** OLAP *slice-and-dice* penuh langsung ke DuckDB, 100% cocok untuk implementasi desain kustom FigCraft, tanpa runtime Python/Node saat produksi, dan iterasi build frontend tidak memicu rebuild C++ DuckDB. | **Dipilih (ACC User)** |
| **Opsi 2: Zero-Daemon Static Export (`broksum-rs export-web`) + Static SPA** | CLI mengekspor JSON/Parquet statis setelah `load` untuk di-host di GitHub Pages/Vercel tanpa backend. | Nol lock contention & mudah online gratis, tetapi filter rentang tanggal bebas lebih kaku (kecuali memuat DuckDB-WASM ~4–5 MB di browser). | Ditolak untuk MVP *(kontrak JSON Opsi 1 dijaga tetap bersih agar adapter ekspor statis bisa ditambah nanti jika butuh link publik)* |
| **Opsi 3: BI Instan (Streamlit / Evidence.dev)** | Menempelkan framework BI berbasis Python/Markdown langsung ke DuckDB. | Cepat untuk tabel standar, tetapi menambah ekosistem runtime baru dan terlalu kaku untuk menerjemahkan UI kustom hasil prototyping FigCraft (Watchlist Switcher + 48-level Orderbook Ladder). | Ditolak |

---

## 5. Spesifikasi Produk MVP (4 Halaman & Aturan Fungsional)

### 5.1. Global Navigation Shell & Kontrol OLAP
Muncul konsisten di seluruh halaman:
- **Brand & Navigasi 4 Halaman:**
  1. `Dashboard Saham` (route `/`, alias `/stocks/:code`)
  2. `Radar Anomali` (route `/radar`)
  3. `Market Explorer` (route `/market`)
  4. `DW & Pipeline Health` (route `/health`)
- **Kontrol Dimensi Waktu (Global OLAP Filter):**
  - **Tanggal Fokus (`date`):** Dropdown/picker berisi daftar tanggal yang ada di `Dim_Date` (menandai hari libur `IsTradingDay = false` dengan label non-bursa, default = tanggal bursa terakhir yang memiliki data).
  - **Rentang Historis (`range`):** Pilihan cepat `5H` (5 hari bursa — jendela default tugas), `10H`, `30H`, atau `Semua` untuk grafik *time-series* multi-hari.
- **Indikator Status Global:**
  - **Mode Badge:** `HYBRID 3B` (hijau/biru) atau `FALLBACK 3A` (amber) + tooltip penjelasan singkat.
  - **Data Freshness:** Waktu capture terakhir (WIB) dari tanggal aktif (contoh: `Update terakhir: 21:55 WIB • 5/5 slot`).

---

### 5.2. Halaman 1 — Dashboard Per Saham *(Landing Page / Utama)*

Dirancang agar begitu dibuka, audiens langsung melihat visualisasi analitik per emiten lengkap dengan konteks anomali.

#### Tata Letak & Komponen
1. **Watchlist Switcher (Sidebar Kiri di Desktop / Horizontal Strip di Mobile):**
   - Menampilkan seluruh saham `IsWatchlist = TRUE` (15 emiten) untuk `date` terpilih.
   - Setiap item menampilkan: `StockCode`, persentase perubahan harga (`(Close - Previous) / Previous * 100%`), dan indikator warna status `Label` anomali.
   - Klik item langsung mengganti saham aktif tanpa reload halaman (sinkron dengan URL `/stocks/:code`).
   - **Aturan Default Emiten Aktif saat `/` dibuka:** Pilih emiten pertama yang memiliki label anomali non-netral (`POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, atau `VALID_ACCUMULATION`) pada tanggal terpilih; jika semua `NEUTRAL`/`INCOMPLETE_DATA`, fallback ke `BBCA` (atau emiten pertama di watchlist).
2. **Header Emiten & Plain-Language Insight Banner:**
   - Identitas: `StockCode` + `StockName`, harga penutupan (`ClosePrice`), selisih & `%` vs `PreviousPrice`, range harian (`LowPrice – HighPrice`), `NetForeignFlow` (Lot), `NonRegularVolumeLot`, serta **Badge Label Anomali**.
   - **Kalimat Kesimpulan Awam (Deterministik dari Backend/DTO):**
     - `VALID_ACCUMULATION`: *"Antrean beli (Bid) dominan di {BidDominantSlots}/3 sesi intraday, selaras dengan Top-3 broker yang akumulasi bersih (+{Top3NetBuy} lot vs -{Top3NetSell} lot) dan harga tutup menguat/stabil."*
     - `POTENTIAL_FAKE_BID`: *"Antrean beli (Bid) sempat menebal di {BidDominantSlots}/3 sesi, tetapi realisasi menunjukkan distribusi Top-3 broker atau harga tutup melemah—indikasi potensi fake bid."*
     - `POTENTIAL_FAKE_OFFER`: *"Antrean jual (Offer) sempat menekan di {OfferDominantSlots}/3 sesi, namun Top-3 broker justru mencatat akumulasi bersih lebih besar—indikasi potensi fake offer."*
     - `INCOMPLETE_DATA`: *"Data belum lengkap untuk klasifikasi penuh ({SnapshotSlots}/3 snapshot orderbook, {BrokerRows} baris broker). Data tetap disimpan sesuai prinsip non-volatile."*
     - `NEUTRAL`: *"Data lengkap (3/3 sesi & broksum EOD), namun tidak ditemukan ketimpangan antrean maupun konsentrasi anomali yang melewati ambang batas."*
3. **Chart A — Niat Intraday: Orderbook Imbalance & Depth Ladder (S1):**
   - **Sub-chart A1 (Tren Rasio 3 Slot):** Bar/column chart membandingkan `BidOfferRatio` pada slot `PRE_OPEN (08:55)`, `MID_DAY (12:00)`, dan `PRE_CLOSE (15:55)`, dilengkapi 2 garis referensi ambang batas (`2.0× Bid Dominan` dan `0.5× Offer Dominan`).
     - *Penanganan Sentinel `999999.0`:* Jika `OfferVolumeLot = 0` & `BidVolumeLot > 0`, tinggi bar di-*cap* pada batas visual atas chart dan diberi label `∞ (Offer 0)` agar skala rasio slot lain tidak hancur.
   - **Sub-chart A2 (Orderbook Depth Ladder):** Visualisasi horizontal *Bid vs Offer* per level harga (`PriceLevel 1..N`), dengan switcher slot (`08:55` | `12:00` | `15:55`) dan toggle kedalaman (`Top 10` default | `Semua 48 Level`). Menampilkan `BidVolumeLot`, `BidPrice`, `OfferPrice`, `OfferVolumeLot`, serta `CapturedAtWIB`.
4. **Chart B — Realisasi EOD: Peta Broker Summary (S2):**
   - **KPI Konsentrasi Top-3:** Perbandingan cepat `Top-3 Net Buy` vs `Top-3 Net Sell` (Lot) dan selisih bersih (`Top3NetDiff`).
   - **Diverging Horizontal Bar Chart:** Top-5 (bisa diperluas ke Top-10) *Net Buyers* (kanan/hijau) vs *Net Sellers* (kiri/merah), dengan toggle satuan `Volume (Lot)` vs `Nilai (Rp)`.
   - **Tabel Detail Broker Ringkas:** `IDFirm`, `FirmName` (fallback `IDFirm`), `NetVolumeLot`, `NetValue`, `AvgPrice`, dan indikator selisih `AvgPrice vs ClosePrice` (memperlihatkan apakah rata-rata harga broker berada di bawah/atas harga tutup).
5. **Chart C — Tren Historis Multi-Hari (OLAP Time-Variant):**
   - Grafik gabungan lintas hari bursa sesuai filter `range` (`5H` / `10H` / `30H` / `Semua`):
     - Garis `ClosePrice` (sumbu Y kiri) + penanda titik berwarna sesuai `Label` harian.
     - Batang `NetForeignFlow` (Lot) dan/atau `Top3NetDiff` (`Top3NetBuy - Top3NetSell`, sumbu Y kanan).
   - Klik salah satu titik tanggal pada grafik → langsung memindahkan tanggal fokus (`date`) ke hari tersebut (*cross-filtering*).

#### Perilaku Adaptif saat Mode `fallback_3a` atau `unverified` *(Keputusan Arsitektur)*
- **Mode `fallback_3a` (atau S1/S2 belum ada):**
  - *Watchlist Switcher* tetap menampilkan 15 emiten dengan `% Change` dan indikator arah *Foreign Flow* (tanpa titik label anomali 3B, karena `vw_daily_market_3a` tidak membuat label sintetis—menjaga AG3). Default emiten aktif memilih saham watchlist dengan `|NetForeignFlow|` terbesar (fallback `BBCA`).
  - Chart A dan Chart B digantikan secara rapi oleh **Panel Pure IDX EOD Pressure & Flow (S3)**: visualisasi `BestBidVolumeLot` vs `BestOfferVolumeLot` (`BidOfferPressureRatio`), komparasi `ForeignBuyLot` vs `ForeignSellLot`, `NonRegularVolumeLot`, serta kartu konteks broker pasar terbesar hari itu (`MarketTopBrokerIDFirm`, `MarketTopBrokerSharePct`), disertai banner *"Mode Fallback 3A (Pure IDX) aktif — data orderbook multi-level & broksum per saham tidak tersedia."*
- **Mode `unverified` (belum ada `pipeline_state.json` dan tidak ada flag `--mode 3b|3a`):**
  - Selaras dengan `broksum-rs analyze` (`src/analytics.rs`): Halaman 1 dan Halaman 2 menampilkan layar panduan *"Pipeline belum diverifikasi — jalankan `broksum-rs preflight --env dev` atau buka server dengan `--mode 3b|3a` untuk inspeksi manual"*, sementara Halaman 3 (jika S3/S4 tersedia) dan Halaman 4 (*DW & Pipeline Health*) tetap bisa dibuka untuk audit.

---

### 5.3. Halaman 2 — Radar Anomali & Komparasi Watchlist (15 Saham)

Mempertahankan dan memperkuat seluruh analitik klasifikasi lintas-emiten:
1. **KPI Strip Distribusi Anomali (Mode 3B):** 5 kartu angka (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `NEUTRAL`, `INCOMPLETE_DATA`) yang berfungsi sebagai **filter klik** untuk tabel di bawahnya, ditambah total `NetForeignFlow` gabungan 15 saham watchlist.
2. **Chart Quadrant "Niat vs. Realisasi" (Scatter Plot — Mode 3B):**
   - Sumbu X: Rata-rata (atau maksimum) `BidOfferRatio` intraday (skala logaritmik / di-*cap* rapi untuk sentinel `∞`), garis vertikal di `0.5` dan `2.0`.
   - Sumbu Y: `Top3NetBuy - Top3NetSell` (Lot), garis horizontal di `0`.
   - Setiap titik mewakili 1 saham watchlist, diwarnai sesuai `Label`. Hover menunjukkan ringkasan metrik; klik titik langsung menuju Halaman 1 untuk saham tersebut.
3. **Chart Perbandingan Arus Modal Watchlist:** Bar chart horizontal membandingkan 15 saham berdasarkan `NetForeignFlow` atau `Top3NetDiff` (toggle metrik).
4. **Tabel OLAP Anomali Lengkap:** Menampilkan seluruh kolom `vw_daily_anomaly_3b` (rasio `08:55`, `12:00`, `15:55`, `Top3NetBuy`, `Top3NetSell`, `NetForeignFlow`, `ClosePrice`, `% Change`, `Label`), mendukung pencarian, pengurutan kolom, filter badge, dan klik baris → Halaman 1.
5. **Tata Letak Adaptif Mode `fallback_3a` *(Keputusan Arsitektur)*:** Halaman `/radar` tetap aktif dengan tampilan **Watchlist Pressure & Flow (3A)** berbasis `vw_daily_market_3a` (tanpa label anomali sintetis):
   - KPI Strip 3A: jumlah watchlist `Bid-Dominant` (`BidOfferPressureRatio >= 2.0`), `Offer-Dominant` (`<= 0.5`), total `NetForeignFlow` watchlist, dan `MarketTopBrokerSharePct`.
   - Scatter Quadrant 3A: `X = BidOfferPressureRatio` vs `Y = NetForeignFlow`.
   - Tabel 15 saham watchlist dari kolom `vw_daily_market_3a` (klik baris → Halaman 1).

---

### 5.4. Halaman 3 — Market Explorer (Seluruh Pasar IDX — S3 & S4)

Menjawab konteks makro bursa di luar 15 emiten watchlist (~945 saham & ~88 broker):
- **Tab 1 — Emiten Pasar IDX (S3, ~945 Saham):**
  - **Top Movers Chart:** 2 bar chart berdampingan: *Top-10 Foreign Net Buy* vs *Top-10 Foreign Net Sell* di seluruh IDX hari itu.
  - **Tabel Screener IDX (Server-side Pagination, Sort & Search):** Kolom `StockCode`, `StockName`, badge `Watchlist`, `ClosePrice`, `% Change`, `BestBid` / `BestOffer`, `BidOfferPressureRatio`, `NetForeignFlow`, `NonRegularVolumeLot`.
  - Filter cepat: `Semua (~945)` | `Watchlist (15)` | `Foreign Inflow > 0` | `Non-Regular Tinggi`.
  - Klik saham *watchlist* → Halaman 1; klik saham *non-watchlist* → membuka *slide-over drawer* berisi ringkasan S3 & grafik tren harga + *foreign flow* multi-harinya.
- **Tab 2 — Broker Nasional IDX (S4, ~88 Broker):**
  - **KPI Konsentrasi Pasar:** Total nilai transaksi pasar (`MarketTotalValue`), jumlah broker aktif (`MarketBrokerCount`), pangsa pasar *Top-1*, *Top-5*, dan *Top-10* broker (`%`).
  - **Bar Chart Top-15 Broker Nasional:** Toggle urutan berdasarkan `TotalValue (Rp)`, `TotalVolumeLot`, atau `TotalFrequency`.
  - **Tabel Lengkap ~88 Broker:** Search berdasarkan `IDFirm` / `FirmName`, sort per kolom, beserta persentase pangsa pasar harian.

---

### 5.5. Halaman 4 — Data Warehouse & Pipeline Health (Audit & Observability)

Halaman khusus untuk membuktikan kepatuhan operasional dan kualitas Data Warehouse:
1. **Status Mode & Preflight (`warehouse/pipeline_state.json`):** Mode aktif (`hybrid_3b` / `fallback_3a` / `unverified`), waktu verifikasi WIB, kedalaman level orderbook terverifikasi (`48`), serta status HTTP probe S1 & S2.
2. **Gauge Kuota `api.co.id` (`warehouse/quota_state.json`):** Pemakaian bulan berjalan vs *operational cap* (`450`) dan *Free tier ceiling* (`500`), persentase terpakai, serta estimasi sisa hari bursa (`remaining_hits / (watchlist_len * 4)`).
3. **Kalender Hari Bursa & Matriks Kelengkapan Slot (`Dim_Date` + `staging/YYYYMMDD/_manifest.jsonl`):** Tabel kronologis per tanggal menampilkan `IsTradingDay` (badge `Hari Libur / Non-Bursa` bila `false`) dan status 5 slot harian (`08:55`, `12:00`, `15:55`, `16:30`, `21:55` — terisi / tidak ada / skip mode 3A).
4. **Audit Row Count Star Schema:** Daftar langsung 5 Tabel Dimensi (`Dim_Date`, `Dim_TimeSlot`, `Dim_Stock`, `Dim_Broker`, `Dim_Source`) dan 4 Tabel Fakta (`Fact_OrderbookSnapshot`, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`, `Fact_MarketBrokerSummary`) beserta jumlah baris aktual di `idx_dw.duckdb` dan ukuran file DB.

---

## 6. Arsitektur Teknis & Kontrak API (`broksum-rs serve`)

### 6.1. CLI Subcommand Baru
```bash
broksum-rs serve \
  [--host 127.0.0.1] \
  [--port 8080] \
  [--mode auto|3b|3a] \
  [--db <path>] \
  [--warehouse-dir <path>] \
  [--staging-dir <path>] \
  [--static-dir ./web/dist]
```
- **Default keamanan:** Bind ke `127.0.0.1:8080` (lokal saja). Memerlukan `--host 0.0.0.0` eksplisit bila ingin dibuka ke jaringan/LAN.
- **Isolasi Mode & State *(Keputusan Arsitektur)*:**
  - `--mode auto|3b|3a` (default `auto`, konsisten dengan `broksum-rs analyze --mode`): memungkinkan preview/QA mode `3a` secara instan tanpa mengubah `warehouse/pipeline_state.json`.
  - `--warehouse-dir <path>`: mengarahkan pembacaan `pipeline_state.json` & `quota_state.json` ke direktori terisolasi (misal saat demo) agar tidak tercampur dengan state produksi.
- **Penyajian Frontend via Runtime `ServeDir` *(Keputusan Arsitektur — tanpa `rust-embed`)*:**
  - Untuk menjaga agar Wave 1 build (`./scripts/cargo.sh build --all-targets`) tidak terblokir absennya `web/dist` dan perubahan UI frontend tidak pernah memicu rebuild C++ DuckDB (~20 menit), `serve` melayani aset static SPA di **runtime** dari `--static-dir` (default `./web/dist`) menggunakan `tower-http::services::ServeDir` dengan *SPA history fallback* ke `index.html`.
  - Jika folder `--static-dir` belum dibangun (misal saat dev frontend pakai `vite dev` proxy), `serve` tetap berjalan normal melayani `/api/v1/*` dan mengembalikan pesan informatif di `/` agar menjalankan `npm run dev` atau `npm run build` di `web/`.

### 6.2. Strategi Konkurensi & Keamanan DuckDB (Kritis)
1. **Persist Views saat ETL (`warehouse::load`):** `warehouse::load` (dan `init_schema`) memastikan `sql/20_analytics_3b.sql` serta `sql/21_analytics_3a.sql` selalu tereksekusi saat write, sehingga view `vw_orderbook_ratio_3b`, `vw_daily_anomaly_3b`, dan `vw_daily_market_3a` sudah tersimpan permanen di `idx_dw.duckdb`.
   - *Backward compatibility:* Saat `broksum-rs serve` start pada file DB lama yang belum memiliki view `vw_*`, lakukan 1× pengecekan; bila belum ada, inisialisasi view sekali sebelum masuk mode read-only penuh.
2. **Bidirectional Lock Retry + Ephemeral Read-Only Connection *(Keputusan Arsitektur)*:**
   - **Sisi Writer (`src/warehouse.rs::connect`):** Ditambahkan *bounded lock-retry* hingga **10× (~5 detik total)** dengan backoff eksponensial + jitter khusus untuk error file-lock DuckDB, agar `systemd` (`Restart=no`) selalu berhasil mengambil write lock begitu koneksi baca singkat selesai.
   - **Sisi Reader (`broksum-rs serve`):** Setiap handler API menjalankan query di `tokio::task::spawn_blocking`, membuka `Connection::open_with_flags(&db_path, Config::default().access_mode(AccessMode::ReadOnly)?)`, menjalankan query terparameterisasi (~5–50ms), lalu langsung me-drop `Connection`. Jika `load` sedang menulis, reader melakukan retry hingga **8× (~3 detik total)** dengan backoff + jitter; bila masih terkunci, kembalikan `HTTP 503` + `Retry-After: 1` agar UI retry otomatis.
3. **Graceful Empty / Uninitialized Warehouse:** Jika file `idx_dw.duckdb` belum ada saat `serve` dijalankan, server **tetap menyala** (`HTTP 200` pada `/api/v1/meta` dengan `warehouse_ready: false`) dan UI menampilkan layar panduan menjalankan `broksum-rs load` atau demo seeder—bukan crash 500.
4. **Fallback Freshness & Kelengkapan Slot Tanpa `_manifest.jsonl` *(Keputusan Arsitektur)*:** Jika `staging/YYYYMMDD/_manifest.jsonl` tidak ditemukan (misal DB di-copy standalone), `/api/v1/meta` dan `/api/v1/health/warehouse` otomatis menurunkan status kelengkapan 5 slot dari keberadaan baris di tabel fakta DuckDB (`Fact_OrderbookSnapshot.TimeSlotKey` 1/2/3, `Fact_StockBrokerSummary`, `Fact_StockDailySummary`/`Fact_MarketBrokerSummary`) serta `MAX(CapturedAtWIB)` sebagai indikator kesegaran.

### 6.3. Kontrak REST API JSON (`/api/v1/*`)

Seluruh endpoint bersifat **GET read-only**, mengembalikan `Content-Type: application/json`, dan **tidak pernah** menyentuh jaringan eksternal.

| Endpoint | Query Params | Kegunaan & Sumber Data |
|---|---|---|
| `GET /api/v1/meta` | — | Mode efektif (`hybrid_3b`/`fallback_3a`/`unverified`), `warehouse_ready`, tanggal bursa terakhir, daftar `watchlist`, dan *freshness* slot terakhir (dari `_manifest.jsonl` atau fallback DuckDB). |
| `GET /api/v1/dates` | `limit` (default `60`) | Daftar tanggal dari `Dim_Date` (`DateKey`, `FullDate`, `DayOfWeek`, `IsTradingDay`, `has_s1`, `has_s2`, `has_s3`, `has_s4`) urut terbaru. |
| `GET /api/v1/watchlist/anomalies` | `date` (`YYYYMMDD`, opsional → latest trading day) | **Tagged union** berdasarkan `mode`: (`"hybrid_3b"` → `rows_3b` dari `vw_daily_anomaly_3b` + `label_counts` + `plain_summary`; `"fallback_3a"` → `rows_3a` subset watchlist dari `vw_daily_market_3a` + `summary_3a`; `"unverified"` → `rows: []` + `notice`). Melayani Halaman 1 (sidebar) & Halaman 2. |
| `GET /api/v1/stocks/{code}/overview` | `date` | Ringkasan Header Halaman 1 (identitas emiten, harga OHLC, `% change`, foreign flow, non-regular volume, dan blok adaptif `mode`: 3B anomaly label + `plain_summary` + rasio 3 slot + Top-3 broker KPI, atau 3A S3 pressure & top market broker). |
| `GET /api/v1/stocks/{code}/orderbook` | `date`, `slot` (`PRE_OPEN`\|`MID_DAY`\|`PRE_CLOSE`, default `PRE_CLOSE`), `levels` (default `48`) | Data Chart A2 (*Depth Ladder* dari `Fact_OrderbookSnapshot`) + ringkasan rasio 3 slot dari `vw_orderbook_ratio_3b`. |
| `GET /api/v1/stocks/{code}/brokers` | `date`, `top` (default `10`, max `100`), `sort` (`net_lot`\|`net_value`) | Data Chart B (Top Buyers, Top Sellers, Top-3 concentration, avg price vs close) dari `Fact_StockBrokerSummary JOIN Dim_Broker`. |
| `GET /api/v1/stocks/{code}/history` | `end_date`, `days` (default `10`, max `365`) | Data Chart C (*Time-Series* multi-hari): `DateKey`, `FullDate`, `ClosePrice`, `PreviousPrice`, `NetForeignFlow`, `Top3NetBuy`, `Top3NetSell`, `Label` (untuk watchlist 3B) atau `BidOfferPressureRatio` (3A / non-watchlist). |
| `GET /api/v1/market/stocks` | `date`, `q`, `filter` (`all`\|`watchlist`\|`foreign_inflow`\|`high_non_regular`), `sort`, `dir`, `page`, `page_size` (default `50`) | Data Halaman 3 Tab Emiten (~945 saham S3) + ringkasan Top-10 Foreign Inflow & Outflow. |
| `GET /api/v1/market/brokers` | `date`, `q`, `sort` (`value`\|`volume`\|`frequency`), `dir` | Data Halaman 3 Tab Broker (~88 broker S4) + KPI konsentrasi pasar Top-1 / Top-5 / Top-10. |
| `GET /api/v1/health/warehouse` | `days` (default `14`) | Data Halaman 4: isi `pipeline_state.json`, `quota_state.json` (tanpa secret), row counts 9 tabel Star Schema, ukuran file DB, dan matriks kelengkapan slot dari `Dim_Date` + `_manifest.jsonl` (dengan fallback dari fakta DuckDB). |

#### Kontrak Khusus Representasi Rasio Sentinel (`RatioValue`)
Untuk mencegah `999999.0` merusak grafik, setiap field rasio (`bid_offer_ratio_*`, `bid_offer_pressure_ratio`) diserialisasi terstruktur:
```json
{
  "value": 2.45,
  "is_infinite_bid": false,
  "display": "2.45x"
}
```
Ketika DuckDB mengembalikan `999999.0`, backend mengubahnya menjadi `{"value": null, "is_infinite_bid": true, "display": "∞ (Offer 0)"}`. Ketika `NULL`, menjadi `{"value": null, "is_infinite_bid": false, "display": "N/A"}`.

### 6.4. Offline Demo & Dev Seeder Bundle (Zero API Quota) *(Keputusan Arsitektur)*
Karena `staging/` pada lingkungan dev bisa kosong dan `warehouse/pipeline_state.json` produksi tidak boleh ditimpa, disediakan subcommand dev/demo terisolasi:
```bash
broksum-rs seed-demo --out-dir demo_data
```
- **Guardrail keras:** Menolak secara eksplisit jika `--out-dir` menunjuk ke direktori produksi (`warehouse` atau `staging`).
- **Output bundle terisolasi** (dibangun 100% dari `tests/fixtures/`, 0 live HTTP call):
  - `demo_data/idx_dw.duckdb` — 5 hari bursa + 1 hari libur (`IsTradingDay = false`) untuk seluruh 15 saham watchlist + ~945 saham IDX + ~88 broker, sengaja mencakup kelima label (`VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`, `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`) serta 1 kasus sentinel `OfferVolumeLot = 0`.
  - `demo_data/pipeline_state.json` & `demo_data/quota_state.json` (kuota simulasi realistis, misal `300/450`).
  - `demo_data/staging/YYYYMMDD/_manifest.jsonl` — manifest 5 slot lengkap agar Halaman 4 & indikator freshness tampil utuh.
- Dapat langsung dijalankan offline untuk demo & QA (baik 3B maupun 3A):
  ```bash
  broksum-rs serve --db demo_data/idx_dw.duckdb --warehouse-dir demo_data --staging-dir demo_data/staging [--mode 3a]
  ```

---

## 7. Handoff ke Tahap 2 — Prototyping (FigCraft Context)

Setelah dokumen ini disetujui, Tahap 2 akan membuat prototipe visual interaktif di `prototype/` menggunakan **FigCraft** (`scripts/prototype`) sebelum masuk ke coding Tahap 3. Konteks rasa desain, palet OKLCH/Hex, tipografi, kalibrasi referensi (`21stExample.md`), wireframe 5 frame, dan larangan *anti-slop* terkunci di **[`.impeccable.md`](../../../.impeccable.md)** dan **[`DESIGN.md`](../../../DESIGN.md) (Bagian 3)**:

- **Arah Visual & Tema:** Minimalis institusional (*tenang, klinis, tegas*), **Clean Daylight Light Mode** sebagai tema default (`#F7F8F8` canvas polos bersih, `#FDFEFE` surface matte, `#E2E7E7` border `1px`, aksen `#0F5C5E` mineral teal) + pasangan **Calm Obsidian Dark Mode** (`#111616` / `#171D1D`). **Anti-candy:** nol pola latar (`BackgroundPlus`), nol *glow* SVG, nol teks gradasi, nol *backdrop-blur*, nol `border-left` aksen > `1px`, dan nol kartu bersarang.
- **Tipografi:** `Schibsted Grotesk` (UI, judul, angka `tabular-nums`, skala tetap `rem` 5 langkah) + `JetBrains Mono` khusus kode emiten/broker (`BBCA`/`AZ`), *depth ladder*, `⌘K`, dan potongan CLI.
- **Layar Wajib di Prototipe (4 Frame Desktop `1440×900` + 1 Contoh Adaptive Fallback 3A):**
  1. `01_Dashboard_Per_Saham` (Watchlist sidebar `248px` + Header + Plain-Language Verdict + Chart A Orderbook 3-slot & Depth Ladder + Chart B Top Buyer/Seller Broker + Chart C Multi-Day Trend).
  2. `02_Radar_Anomali` (KPI Filter Strip + Scatter Quadrant Niat vs Realisasi + Bar 15 Saham + Tabel `vw_daily_anomaly_3b`).
  3. `03_Market_Explorer` (Tab ~945 Saham dengan Top-10 Foreign Inflow/Outflow + Tab ~88 Broker Nasional).
  4. `04_DW_Pipeline_Health` (Mode Badge + Linear Quota Bar `X/450` + Slot Completeness Matrix Calendar + 9-Table Star Schema Row Counts).
  5. `05_State_Fallback_3A` (Varian Halaman 1 & Halaman 2 saat `fallback_3a` aktif — membuktikan degradasi visual yang bersih tanpa label anomali sintetis).
- **Sistem Warna Semantik Anomali (Terdesaturasi / Non-Candy + Redundansi Simbol & Teks):**
  - `VALID_ACCUMULATION` → `✓ Akumulasi Valid` (Muted Emerald `#116149` / `#EAF5F0` | Dark `#5CC9A4` / `#122B23`)
  - `POTENTIAL_FAKE_BID` → `! Potensi Fake Bid` (Muted Crimson `#9E2A3B` / `#FBEEF0` | Dark `#F08A96` / `#30161A`)
  - `POTENTIAL_FAKE_OFFER` → `△ Potensi Fake Offer` (Muted Ochre `#8C5311` / `#FBF3E6` | Dark `#E6AE5C` / `#2E2212`)
  - `INCOMPLETE_DATA` → `— Data Tidak Lengkap` (Mineral Slate `#4A5557` / `#EEF1F2` | Dark `#A5B1B4` / `#212728`)
  - `NEUTRAL` → `○ Netral` (Muted Steel Blue `#2C5473` / `#EDF3F8` | Dark `#85B2D4` / `#152533`)
  - Angka keuangan & harga wajib memakai `tabular-nums` agar tabel & *depth ladder* rata vertikal presisi.

---

## 8. Harness Context & Blueprint Tim Agentic (Tahap 3 — Implementasi)

Bagian ini melengkapi `AGENTS.md` agar eksekusi implementasi oleh tim agentic (*Orchestrator–Worker*) berjalan paralel tanpa konflik file dan tanpa melanggar batasan sistem.

### 8.1. Batas Kepemilikan File (*File Ownership Matrix*)

| Peran Worker | Mode Workspace | Kepemilikan File Eksklusif | Tanggung Jawab Utama |
|---|---|---|---|
| **Orchestrator** | `inherit` | `Cargo.toml` (Wave 1 lock deps), `src/main.rs` (wiring `serve` & `seed-demo`), integrasi & merge | Kunci dependency crate di Wave 1 (`axum`, `tower-http` dengan fitur `fs`, `cors`, `trace`), review kontrak DTO, merge akhir. |
| **Worker A: `web-api-rust`** | `share` | `src/web/` (`mod.rs`, `db.rs`, `dto.rs`, `queries.rs`, `routes.rs`), `src/demo_seed.rs`, update kecil `src/warehouse.rs` (lock-retry di `connect` + materialize views saat `load`), `tests/integration_web_api.rs` | Implementasi `broksum-rs serve` & `seed-demo`, bidirectional lock retry + ephemeral RO DuckDB, seluruh endpoint `/api/v1/*` (termasuk tagged union 3B/3A/unverified), konversi sentinel `999999.0`, kalimat awam deterministik, dan integration test. |
| **Worker B: `web-ui-spa`** | `share` | `web/` (`package.json`, `vite.config.ts`, `tsconfig.json`, `src/**`, `tests/**`) | Implementasi 4 halaman React+TypeScript+Tailwind+Charts sesuai prototipe FigCraft Tahap 2 & kontrak JSON Bagian 6.3, lengkap dengan mock JSON fixtures & unit/component tests. |
| **Worker C: `qa-web-verifier`** | `inherit` / `share` (`tests/integration_web_e2e.rs`) | `tests/integration_web_e2e.rs`, audit kepatuhan | Verifikasi E2E: kontrak API 3B & 3A, concurrent `load` vs `serve` read-only lock test, holiday & empty DB handling, sentinel `999999.0` test, audit 0 live network call & 0 secret leak, serta smoke test UI di browser. |

### 8.2. Alur Gelombang (*Waves*)
1. **Wave 1 (Contract & Dependency Lock — Orchestrator):** Kunci crate web di `Cargo.toml`, buat kerangka modul `src/web/mod.rs` & JSON fixture sampel untuk setiap endpoint `/api/v1/*`, pastikan `./scripts/cargo.sh build --all-targets` hijau (1× kompilasi cache-safe).
2. **Wave 2 (Parallel Build):** `web-api-rust` dan `web-ui-spa` berjalan paralel penuh menggunakan kontrak JSON Bagian 6.3 dan desain prototipe Tahap 2.
3. **Wave 3 (Integration & QA Gate):** Orchestrator mengintegrasikan `web/dist` ke `broksum-rs serve`, lalu `qa-web-verifier` menjalankan seluruh suite test Rust + frontend + uji konkurensi DuckDB + verifikasi visual.

### 8.3. Guardrails Wajib untuk Semua Worker
1. **Wajib `./scripts/cargo.sh`:** Dilarang keras menjalankan `cargo check`, `cargo run`, atau `cargo build --bin` secara langsung (menghindari rebuild C++ DuckDB 20 menit & OOM). Gunakan hanya `./scripts/cargo.sh build --all-targets` dan `./scripts/cargo.sh test`.
2. **Nol Live Network Call:** Tidak ada test maupun endpoint web yang boleh menghubungi `use.api.co.id` atau `www.idx.co.id`.
3. **Zero Secret Exposure:** `broksum-rs serve` tidak boleh membaca/mengembalikan isi `config/broksum.env`, `DEV_API_KEY`, atau `PROD_API_KEY`.
4. **Jangan Sentuh `sql/00_schema.sql` & Logika Klasifikasi `sql/20_analytics_3b.sql`:** Skema Star Schema dan ambang batas klasifikasi (`>= 2.0`, `<= 0.5`, urutan presedensi 5 label) adalah kontrak terkunci; frontend tidak boleh menduplikasi logika klasifikasi.
5. **Demo Bundle Terpisah:** `broksum-rs seed-demo --out-dir <dir>` wajib menolak target direktori produksi (`warehouse` atau `staging`) dan menulis bundle demo ke direktori terisolasi (misal `demo_data/`, ditambahkan ke `.gitignore`).

---

## 9. Hal yang Diserahkan ke Builder (*Left to the Builder*)

Untuk memberi ruang keputusan teknis terbaik tanpa perlu bolak-balik bertanya, keputusan berikut secara eksplisit diserahkan ke tim implementasi:
- Pemilihan pustaka grafik frontend (**Apache ECharts** vs **Recharts** — keduanya baik; ECharts unggul untuk *Orderbook Depth Ladder* & *Scatter Quadrant* besar, Recharts lebih ringan).
- Pilihan paket komponen UI/CSS (misal Tailwind CSS v4 + shadcn/ui atau komponen ringan kustom) selama sesuai hasil prototipe FigCraft Tahap 2.
- Struktur internal sub-modul di dalam `src/web/` dan `web/src/` selama kontrak URL & skema JSON di Bagian 6.3 terpenuhi.
- Strategi caching HTTP ringan di browser (misal `ETag` atau TanStack Query `staleTime`) untuk mempercepat perpindahan antar emiten.

---

## 10. Acceptance Criteria (Definisi Selesai MVP Web Dashboard)

1. Menjalankan `broksum-rs serve` pada DB berisi data demo/asli membuka **Halaman 1 (Dashboard Per Saham)** di `http://127.0.0.1:8080` dengan *Watchlist Switcher* 15 saham, kalimat kesimpulan awam, Orderbook 3-slot + Depth Ladder, Peta Broker Top Buyer/Seller, dan Tren Multi-Hari yang interaktif.
2. **Halaman 2 (Radar Anomali)** menampilkan distribusi 5 label yang angkanya **100% identik** dengan output CLI `broksum-rs analyze --format json` untuk tanggal yang sama.
3. **Halaman 3 (Market Explorer)** mampu mencari, mengurutkan, dan mem-paginasi ~945 saham IDX (S3) dan ~88 broker nasional (S4) dengan respons cepat (< 300ms lokal).
4. **Halaman 4 (DW & Pipeline Health)** menampilkan mode aktif, meter kuota `api.co.id`, kalender hari bursa/libur + kelengkapan 5 slot, serta jumlah baris 9 tabel Star Schema secara akurat.
5. **Mode Fallback 3A, Hari Libur, Sentinel `999999.0`, dan DB Kosong** semuanya tampil bersih tanpa error console maupun grafik rusak.
6. **Uji Konkurensi DuckDB Lulus:** Menjalankan `broksum-rs load` saat `broksum-rs serve` aktif melayani request bersamaan tidak menyebabkan korupsi DB atau kegagalan permanen pada kedua proses.
7. Seluruh test existing (`./scripts/cargo.sh test`) tetap hijau 100% plus integration test baru untuk API web dan build frontend lulus tanpa error.
