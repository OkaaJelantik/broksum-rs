# Desain Produk & Sistem Visual Web Dashboard (`broksum-rs`)

> **Arsitektur Teknis & Kontrak API:** [`architecture.md`](architecture.md) · [`api.md`](api.md)  
> **Ekspor Prototipe UI (`1440×900`):** [`../prototype/exports/`](../prototype/exports/)  
> **Status:** Terimplementasi (MVP Selesai — `src/web/` & `web/`)

Dokumen ini mendefinisikan desain produk, kamus domain, sistem warna/tipografi, dan blueprint layar untuk lapisan Web Dashboard `broksum-rs`.

---

## 1. Tujuan & Prinsip Produk

Web Dashboard adalah lapisan presentasi **OLAP & Analitik Anomali** (*additive*, bukan pengganti CLI `broksum-rs` yang sudah berjalan). Audiens utamanya mencakup **pengguna non-trader dan dosen penguji Data Warehouse**, sehingga setiap layar wajib:
1. Langsung menyajikan **grafik visual per saham (emiten)** saat pertama dibuka—bukan sekadar tabel mentah.
2. Menceritakan kontras **"Niat (Orderbook Intraday S1)" vs. "Realisasi (Broker Summary S2 & Arus Asing S3)"** dalam bahasa Indonesia sehari-hari.
3. Jujur terhadap sifat data **batch 5 slot/hari** (bukan *real-time streaming*) dan **nol panggilan API eksternal** dari web.
4. Degradasi mulus di semua kondisi tepi: mode **Fallback 3A** (Pure IDX), mode `unverified`, hari libur (`IsTradingDay = false`), sentinel `999999.0` (*Offer = 0*), dan database kosong.

### Kamus Domain Singkat (untuk Pembaca Non-Trader & Copy UI)
- **Emiten / Saham (`StockCode`):** Perusahaan tercatat di IDX (contoh: `BBCA`, `BBRI`, `TLKM`).
- **Orderbook / Antrean (S1):** Daftar antrean beli (*Bid*) dan antrean jual (*Offer*) di berbagai level harga (hingga 48 level) yang ditangkap pada 3 slot intraday (`08:55`, `12:00`, `15:55` WIB).
- **Bid/Offer Ratio:** Perbandingan total lot antrean beli vs jual di Top-5 level harga. Rasio `>= 2.0` berarti antrean beli dominan (tebal); `<= 0.5` berarti antrean jual dominan.
- **Broker Summary / Broksum (S2 & S4):** Rekap transaksi akhir hari (EOD) per anggota bursa/broker (`IDFirm` 2 huruf seperti `AZ`, `CP`, `YP`), memperlihatkan pembeli bersih (*Net Buyer*) dan penjual bersih (*Net Seller*) terbesar.
- **Foreign Flow (S3):** Selisih beli vs jual investor asing (`ForeignBuyLot - ForeignSellLot`).
- **Non-Regular Volume (S3):** Volume transaksi di luar pasar reguler (pasar negosiasi/*crossing*).

### Template Kalimat Kesimpulan Awam (Deterministik dari Backend)
- **`VALID_ACCUMULATION`:** *"Antrean beli (Bid) dominan di {BidDominantSlots}/3 sesi intraday, selaras dengan Top-3 broker yang akumulasi bersih (+{Top3NetBuy} lot vs -{Top3NetSell} lot) dan harga tutup menguat/stabil."*
- **`POTENTIAL_FAKE_BID`:** *"Antrean beli (Bid) sempat menebal di {BidDominantSlots}/3 sesi, tetapi realisasi menunjukkan distribusi Top-3 broker atau harga tutup melemah—indikasi potensi fake bid."*
- **`POTENTIAL_FAKE_OFFER`:** *"Antrean jual (Offer) sempat menekan di {OfferDominantSlots}/3 sesi, namun Top-3 broker justru mencatat akumulasi bersih lebih besar (+{Top3NetBuy} lot vs -{Top3NetSell} lot)—indikasi potensi fake offer."*
- **`INCOMPLETE_DATA`:** *"Data belum lengkap untuk klasifikasi penuh ({SnapshotSlots}/3 snapshot orderbook, {BrokerRows} baris broker). Data tetap disimpan sesuai prinsip non-volatile."*
- **`NEUTRAL`:** *"Data lengkap (3/3 sesi & broksum EOD), namun tidak ditemukan ketimpangan antrean maupun konsentrasi anomali yang melewati ambang batas."*

---

## 2. Arsitektur Informasi (4 Halaman + Global Shell)

### Global Navigation Shell (Semua Halaman)
- **Navigasi 4 Halaman:**
  1. `Dashboard Saham` (`/` dan `/stocks/:code`) — **Halaman Pembuka**
  2. `Radar Anomali` (`/radar`)
  3. `Market Explorer` (`/market`)
  4. `DW & Pipeline Health` (`/health`)
- **Kontrol OLAP Global:** Pemilih Tanggal Fokus (`Dim_Date`, menandai hari libur), Rentang Historis (`5H` | `10H` | `30H` | `Semua`), Badge Mode (`HYBRID 3B` / `FALLBACK 3A`), dan Indikator Kesegaran Data (`Update terakhir: HH:MM WIB • X/5 slot`).

### Peta 4 Halaman MVP
1. **Halaman 1 — Dashboard Per Saham (`/`):**
   - **Watchlist Switcher (Sidebar Kiri / Strip Mobile):** 15 emiten `IsWatchlist = TRUE` dengan `% Change` + titik warna anomali (3B) atau arah *Foreign Flow* (3A). Default terpilih: saham pertama berlabel anomali non-netral pada tanggal terbaru (fallback `BBCA`).
   - **Header Emiten + Plain-Language Insight Banner:** `StockCode`, `StockName`, `ClosePrice`, `% Change`, range `Low–High`, `NetForeignFlow`, `NonRegularVolumeLot`, Badge Anomali, dan **1 kalimat kesimpulan awam deterministik** dari API.
   - **Chart A — Antrean Intraday (S1):** (A1) Bar/column chart `BidOfferRatio` 3 slot (`08:55 PRE_OPEN`, `12:00 MID_DAY`, `15:55 PRE_CLOSE`) dengan garis ambang `2.0x` & `0.5x`; (A2) *Orderbook Depth Ladder* horizontal (switcher slot, default Top-10, expand hingga 48 level).
   - **Chart B — Peta Broker EOD (S2):** KPI `Top-3 Net Buy` vs `Top-3 Net Sell`, *diverging bar chart* Top Buyers (hijau) vs Top Sellers (merah) dengan toggle `Lot` / `Nilai (Rp)`, + tabel ringkas (`IDFirm`, `FirmName` fallback `IDFirm`, `NetVolumeLot`, `AvgPrice vs ClosePrice`).
   - **Chart C — Tren Historis Multi-Hari:** Grafik kombinasi `ClosePrice` + penanda label anomali harian vs batang `NetForeignFlow` / `Top3NetDiff`; klik tanggal memindahkan `date` aktif (*cross-filtering*).
2. **Halaman 2 — Radar Anomali & Komparasi 15 Saham (`/radar`):**
   - **Mode 3B:** 5 KPI Card distribusi label (klik untuk filter tabel) + total `NetForeignFlow` watchlist → Scatter Quadrant *"Niat vs Realisasi"* (`X = BidOfferRatio`, `Y = Top3NetBuy - Top3NetSell`, klik titik → Halaman 1) → Bar perbandingan 15 saham → Tabel OLAP lengkap `vw_daily_anomaly_3b`.
   - **Mode 3A:** Tetap aktif sebagai *Watchlist Pressure & Flow (3A)* (`Bid-Dominant` count, `Offer-Dominant` count, `NetForeignFlow`, Scatter `BidOfferPressureRatio` vs `NetForeignFlow`, tabel `vw_daily_market_3a`) — **tanpa label anomali sintetis**.
3. **Halaman 3 — Market Explorer (`/market`):**
   - **Tab ~945 Emiten (S3):** Top-10 Foreign Net Buy vs Net Sell bar chart + tabel screener (*search*, *sort*, *pagination*, filter cepat `Semua | Watchlist | Foreign Inflow | Non-Regular Tinggi`). Klik non-watchlist membuka *slide-over drawer* tren S3.
   - **Tab ~88 Broker Nasional (S4):** KPI konsentrasi pasar (`Top-1`, `Top-5`, `Top-10` share `%`) + Bar Top-15 Broker (toggle `Value` / `Volume` / `Frequency`) + tabel 88 broker.
4. **Halaman 4 — DW & Pipeline Health (`/health`):**
   - Status mode & verifikasi preflight (`pipeline_state.json`), Gauge kuota `api.co.id` (`used / 450` cap vs `500` Free tier + estimasi sisa hari bursa), Kalender Hari Bursa/Libur & Matriks Kelengkapan 5 Slot (`Dim_Date` + `_manifest.jsonl` / fallback fakta DuckDB), serta Audit Row Count 9 Tabel Star Schema (5 Dimensi + 4 Fakta).

---

## 3. Sistem Visual, Design Tokens & Blueprint Layout

### 3.1. Arah Estetika & Disiplin Referensi
- **Kepribadian Visual:** **Tenang, klinis, tegas** — minimalis institusional ala laporan riset bursa, dengan **background polos & bersih**, permukaan matte datar, border hairline `1px`, dan **anti-candy** (warna hanya dipakai untuk sinyal data, bukan hiasan latar).
- **Tema Default:** **Clean Daylight Light Mode** (optimal untuk proyektor sidang & pembacaan angka panjang siang hari) + **Calm Obsidian Dark Mode** lengkap (bukan inversi mentah, tanpa hitam murni `#000` atau neon).
- **Prinsip Tata Letak & Grafik (Adopsi vs Hindari):**

| Aspek | **ADOPSI (Pertahankan)** | **HINDARI (Jangan Dipakai)** |
|---|---|---|
| **Latar Belakang** | Permukaan monokrom sangat bersih & tenang | Pola grid/plus/titik dekoratif (`BackgroundPlus`), tekstur, gradien latar |
| **Kartu & Panel** | Border tipis `1px`, sudut rapi (`8–12px`), isi terstruktur & lega | `backdrop-blur` glassmorphism, bayangan tebal seragam, kartu di dalam kartu |
| **Tipografi & Header** | Hierarki tegas: identitas kiri, harga + delta `↗`/`↘` rata kanan | Hero marketing rata tengah (`text-6xl`), teks gradasi (`bg-clip-text`) |
| **Grafik & Interaksi** | Gridline horizontal putus-putus halus (`2 4`), crosshair presisi, tooltip datar tajam, pintasan `⌘K` | Filter SVG `glow` (`feGaussianBlur`), titik animasi berdenyut, *hover scale/bounce* |

---

### 3.2. Token Warna (Light & Dark Mode — OKLCH + Hex)

Semua warna netral diberi tinta **Mineral Pine-Graphite** sangat halus (`hue 195°`, chroma `0.002–0.011`) agar menyatu tanpa terlihat berwarna dan tidak kaku seperti abu-abu mati. Proporsi bobot visual: **60% permukaan netral · 30% tinta teks & garis · 10% aksen & sinyal anomali**.

#### A. Permukaan, Tinta & Aksen Utama
| Token Semantik | Light Mode (Hex / OKLCH) | Dark Mode (Hex / OKLCH) | Peran Penggunaan |
|---|---|---|---|
| `--bg-canvas` | `#F7F8F8` · `oklch(98.0% 0.003 195)` | `#111616` · `oklch(19.5% 0.007 195)` | Latar belakang halaman polos (100% bersih) |
| `--bg-surface` | `#FDFEFE` · `oklch(99.5% 0.002 195)` | `#171D1D` · `oklch(22.5% 0.007 195)` | Panel utama, sidebar, tabel, modal/drawer |
| `--bg-subtle` | `#EFF2F2` · `oklch(95.5% 0.005 195)` | `#1F2727` · `oklch(26.5% 0.007 195)` | Header tabel, segmen tab, baris hover, inset kontrol |
| `--border-subtle` | `#E2E7E7` · `oklch(92.0% 0.005 195)` | `#293333` · `oklch(31.5% 0.008 195)` | Garis hairline `1px` panel & pemisah antar-bagian |
| `--border-strong` | `#C7D0D0` · `oklch(84.5% 0.007 195)` | `#3A4747` · `oklch(39.0% 0.009 195)` | Border input aktif, garis sumbu chart, hover kontrol |
| `--text-primary` | `#141A1A` · `oklch(20.5% 0.009 195)` | `#ECF1F1` · `oklch(95.2% 0.005 195)` | Judul, harga utama, angka tabel utama (WCAG AAA) |
| `--text-secondary` | `#4B5757` · `oklch(44.5% 0.011 195)` | `#A7B4B4` · `oklch(75.5% 0.009 195)` | Nama emiten, teks kesimpulan awam, label kontrol |
| `--text-muted` | `#627070` · `oklch(53.0% 0.010 195)` | `#839292` · `oklch(64.5% 0.009 195)` | Timestamp WIB, sumbu grafik, placeholder (≥ 4.5:1 AA) |
| `--accent-primary` | `#0F5C5E` · `oklch(43.5% 0.075 198)` | `#59AEB0` · `oklch(71.0% 0.075 198)` | Nav aktif, emiten terpilih, fokus keyboard, tombol aktif |
| `--accent-soft` | `#E8F3F3` · `oklch(95.0% 0.015 198)` | `#162E2F` · `oklch(28.0% 0.025 198)` | Latar item aktif di sidebar & pill filter aktif |

#### B. Token Warna Semantik 5 Label Anomali (Terdesaturasi / Non-Candy + Redundansi Ikon)
Setiap label **wajib** memadukan warna + simbol/ikon + teks Indonesia eksplisit (tidak pernah mengandalkan warna saja).

| Label / Status | Simbol & Teks UI | Light (`Ink` / `Pill BG` / `Border` / `Chart`) | Dark (`Ink` / `Pill BG` / `Border` / `Chart`) |
|---|---|---|---|
| `VALID_ACCUMULATION` / Bid / Net Buy / Foreign Inflow | `✓ Akumulasi Valid` | `#116149` / `#EAF5F0` / `#BFE0D1` / `#1B7F60` | `#5CC9A4` / `#122B23` / `#1F4A3C` / `#38A883` |
| `POTENTIAL_FAKE_BID` / Offer / Net Sell / Foreign Outflow | `! Potensi Fake Bid` | `#9E2A3B` / `#FBEEF0` / `#ECC2C8` / `#C23B4E` | `#F08A96` / `#30161A` / `#57252C` / `#D95B6B` |
| `POTENTIAL_FAKE_OFFER` / Mode `FALLBACK 3A` | `△ Potensi Fake Offer` | `#8C5311` / `#FBF3E6` / `#E8D0A8` / `#C47B1B` | `#E6AE5C` / `#2E2212` / `#543D1E` / `#D99636` |
| `INCOMPLETE_DATA` / Hari Libur | `— Data Tidak Lengkap` | `#4A5557` / `#EEF1F2` / `#D3DBDD` / `#7A878A` | `#A5B1B4` / `#212728` / `#374143` / `#6E7B7E` |
| `NEUTRAL` | `○ Netral` | `#2C5473` / `#EDF3F8` / `#C4D7E6` / `#457396` | `#85B2D4` / `#152533` / `#264159` / `#5E8FB5` |

---

### 3.3. Tipografi, Skala Ruang & Disiplin Visual

- **Pasangan Font (Bebas Monokultur / Non-Refleks):**
  - **Utama (UI, Heading, Teks Awam, Angka KPI):** `Schibsted Grotesk` (Google Fonts; fallback `ui-sans-serif, system-ui, sans-serif`) dengan `font-variant-numeric: tabular-nums` di seluruh angka harga, lot, rasio, dan persentase.
  - **Sekunder (Peran Sempit — Kode & Ladder):** `JetBrains Mono` **hanya** untuk `StockCode` (`BBCA`), `IDFirm` (`AZ`), angka *Orderbook Depth Ladder*, `⌘K`, dan potongan perintah CLI. Jangan gunakan monospace untuk *eyebrow* atau label prosa.
- **Skala Tipografi Tetap (`rem`, 5 langkah, rasio ≥ 1.25 — tanpa `clamp()` untuk UI dashboard):**
  - `--text-xs`: `0.75rem` (12px / lh `1.35`) — sumbu chart, timestamp WIB, catatan kaki.
  - `--text-sm`: `0.875rem` (14px / lh `1.45`) — label kontrol, baris tabel, item watchlist.
  - `--text-base`: `1rem` (16px / lh `1.55`, dark mode `1.62`) — teks kesimpulan awam (*Plain-Language Insight*, `max-width: 68ch`).
  - `--text-lg`: `1.25rem` (20px / lh `1.30`, weight `600`) — judul panel/chart, angka KPI kartu.
  - `--text-xl`: `1.75rem` (28px / lh `1.15`, weight `700`, tracking `-0.02em`) — harga tutup emiten aktif & judul halaman.
- **Skala Spasi `4pt` & Hierarki Radius:**
  - Spasi semantik: `--space-1: 4px`, `--space-2: 8px`, `--space-3: 12px`, `--space-4: 16px`, `--space-6: 24px`, `--space-8: 32px`. Gunakan `gap` (bukan margin berantai) dan variasikan kerapatan (rapat `8–12px` dalam kelompok metrik, lega `24px` antar-zona utama).
  - Radius berjenjang (bukan satu nilai untuk semua): panel utama `10px`, kontrol/tombol/input `6px`, badge/pill status `9999px` (atau `6px` untuk kode ticker), bar grafik `3px` di ujung luar.
  - Elevasi: Light mode mengandalkan border `1px solid --border-subtle` (bayangan hanya untuk tooltip/popover: `0 4px 12px rgba(20, 26, 26, 0.06)`). Dark mode memakai permukaan berjenjang tanpa *drop-shadow*.
- **Aturan Grafik (*Data Visualization Discipline*):**
  - Gridline horizontal halus (`stroke-dasharray: 2 4`, `--border-subtle`), tanpa garis grid vertikal kecuali garis ambang batas domain (`0.5×`, `2.0×`, `0`).
  - Garis seri maksimal `2px` solid (tanpa filter glow); isi area opsional maksimal opacity `8%` datar.
  - Tooltip hover datar (`--bg-surface` + `1px solid --border-strong`) dengan crosshair putus-putus `1px` dan angka `tabular-nums` rata kanan.
- **Larangan Keras Visual (Wajib Patuh di FigCraft & React):**
  1. **Nol `border-left` / `border-right` > `1px`** sebagai garis aksen warna pada banner insight, kartu KPI, alert, atau baris watchlist (ganti dengan `1px` border penuh + latar tint lembut + badge/simbol di awal).
  2. **Nol teks gradasi** (`bg-clip-text`) dan **nol pola/gradien latar belakang**.
  3. **Nol kartu bersarang** (*no card-inside-card*): pisahkan sub-bagian di dalam panel dengan garis pemisah `1px` atau jarak `16–24px`.
  4. **Nol label *ALL-CAPS* dekoratif** di atas judul panel — gunakan *Sentence Case* lugas (`Antrean Intraday (S1)`, bukan `INTRADAY ORDERBOOK`).
  5. **Gerak tertahan:** Transisi hover `150ms ease-out` pada warna border/latar saja; tidak ada *scale*, *bounce*, atau *staggered fade-in* berlebihan.

---

### 3.4. Blueprint 5 Frame Wajib FigCraft (`1440×900` Desktop)

Seluruh frame berbagi **Global Top Bar (`56px`)**: Kiri = Brand `broksum-rs` + 4 tab navigasi (`Dashboard Saham`, `Radar Anomali`, `Market Explorer`, `DW Health`); Kanan = Tombol cari cepat `⌘K`, Pemilih Tanggal (`Dim_Date` + penanda hari libur), Segmen Rentang (`5H | 10H | 30H | Semua`), Badge Mode (`HYBRID 3B` / `FALLBACK 3A`), Freshness (`21:55 WIB · 5/5`), dan Toggle Light/Dark.

#### Frame 1 — `01_Dashboard_Per_Saham` (Kondisi Hybrid 3B — Fokus: Verdict Awam + Niat vs Realisasi)
```text
+---------------------------------------------------------------------------------------------------+
| Top Bar (56px): broksum-rs | [Dashboard Saham*] Radar Anomali Market Explorer DW Health | ⌘K Date |
+------------------+--------------------------------------------------------------------------------+
| Watchlist (248px)| Header Emiten (Rata Kiri + Harga Rata Kanan)                                     |
| Cari emiten...   |  BBCA  Bank Central Asia Tbk        [! Potensi Fake Bid]     Rp 9.450  ↘ -1,05%|
| ---------------- |  Low 9.400 – High 9.625  |  Net Foreign -48.200 lot  |  Non-Reg 8.287,67 lot   |
| ● BBCA*  -1,05%  | ------------------------------------------------------------------------------ |
| ● BBRI   +1,42%  | Insight Banner (Full 1px border + soft tint, max 68ch, NO border-left stripe):  |
| ● BMRI   +0,80%  |  ! Antrean beli (Bid) sempat menebal di 2/3 sesi, tetapi Top-3 broker justru   |
| ● TLKM   -0,35%  |    distribusi bersih dan harga tutup melemah—indikasi potensi fake bid.        |
| ● ASII   +0,00%  | ------------------------------------------------------------------------------ |
| ... (15 emiten)  | +--- Panel A: Antrean Intraday (S1) [52%] ---+ +-- Panel B: Broker EOD (S2) --+|
|                  | | A1: Bar Rasio 3 Slot (08:55|12:00|15:55)   | | KPI Top-3 Buy vs Top-3 Sell  ||
|                  | |     garis ambang 2.0x & 0.5x + cap ∞       | | Diverging Bar Top-5 (Lot/Rp) ||
|                  | | ------------------------------------------ | | ---------------------------- ||
|                  | | A2: Depth Ladder [08:55|12:00|15:55*]      | | Tabel Ringkas Broker:        ||
|                  | |     [Top 10* | 48 Lv]  Bid | Harga | Offer | | IDFirm  NetLot  Avg vs Close ||
|                  | +--------------------------------------------+ +------------------------------+|
|                  | +--- Panel C: Tren Historis Multi-Hari (100% lebar, 220px) -------------------+|
|                  | | Garis ClosePrice + penanda label harian vs Batang NetForeignFlow / Top3Diff ||
|                  | | (Klik titik tanggal untuk cross-filtering)                                  ||
|                  | +-----------------------------------------------------------------------------+|
+------------------+--------------------------------------------------------------------------------+
```

#### Frame 2 — `02_Radar_Anomali` (Komparasi 15 Watchlist — Fokus: Scatter Quadrant Niat vs Realisasi)
```text
+---------------------------------------------------------------------------------------------------+
| Top Bar (56px)                                                                                    |
+---------------------------------------------------------------------------------------------------+
| KPI Filter Strip (6 kolom kompak, tanpa kartu berat — klik untuk filter tabel):                   |
| [✓ Valid: 4] [! Fake Bid: 2] [△ Fake Offer: 1] [○ Netral: 7] [— Belum Lengkap: 1] [Foreign: +142k]|
+-----------------------------------------------------------+---------------------------------------+
| Panel Utama (62%): Scatter Quadrant "Niat vs Realisasi"   | Panel Samping (38%):                  |
|   Y: Top3NetBuy - Top3NetSell (garis 0 horizontal)        |   Bar Horizontal 15 Watchlist         |
|   X: BidOfferRatio (garis 0.5x & 2.0x; sentinel ∞ di-cap) |   Toggle: [Net Foreign* | Top-3 Diff] |
|   Label kuadran halus di sudut (Akumulasi / Fake Bid dll) |   Klik baris -> Halaman 1             |
+-----------------------------------------------------------+---------------------------------------+
| Tabel OLAP Lengkap (`vw_daily_anomaly_3b`, 15 baris, header sticky, angka tabular-nums rata kanan)|
| Emiten | 08:55 | 12:00 | 15:55 | Top3 Buy | Top3 Sell | Net Foreign | Close | % Chg | Label       |
+---------------------------------------------------------------------------------------------------+
```

#### Frame 3 — `03_Market_Explorer` (Tab ~945 Saham S3 & Tab ~88 Broker S4)
```text
+---------------------------------------------------------------------------------------------------+
| Top Bar (56px)                                                                                    |
+---------------------------------------------------------------------------------------------------+
| Segmen Tab: [Emiten Pasar IDX (~945)*]  [Broker Nasional (~88)]      | Cari kode / nama...        |
+-------------------------------------------------+-------------------------------------------------+
| Top-10 Foreign Net Buy (Emerald bar datar)      | Top-10 Foreign Net Sell (Crimson bar datar)     |
+-------------------------------------------------+-------------------------------------------------+
| Filter Cepat: [Semua 945*] [Watchlist 15] [Foreign Inflow > 0] [Non-Regular Tinggi]               |
| Tabel Screener (Paginasi server-side, 50/hal, klik non-watchlist -> Slide-over Drawer S3 di kanan)|
| *(Sertakan inset / varian panel Tab 2 Broker Nasional: KPI Top-1/5/10 Share + Bar Top-15 Broker)* |
+---------------------------------------------------------------------------------------------------+
```

#### Frame 4 — `04_DW_Pipeline_Health` (Audit Star Schema, Kuota & Matriks 5 Slot)
```text
+---------------------------------------------------------------------------------------------------+
| Top Bar (56px)                                                                                    |
+-------------------------------------------------+-------------------------------------------------+
| Status Mode & Preflight (`pipeline_state.json`) | Kuota api.co.id (`quota_state.json`)            |
| Badge HYBRID 3B · Terverifikasi 22 Nov 2026     | Bar horizontal linear: 300 / 450 cap (500 max)  |
| Depth S1: 48 level · S1 200 OK · S2 200 OK      | Sisa 150 hit (~2,5 hari bursa · 15×4 hit/hari)  |
+-------------------------------------------------+-------------------------------------------------+
| Matriks Kelengkapan 5 Slot & Hari Libur (60%)   | Audit 9 Tabel Star Schema (40%)                 |
| Tanggal     Status   08:55 12:00 15:55 16:30 21 | 5 Dimensi (Dim_Date..Dim_Source) + row count    |
| 01 Des (Se) Bursa      ●     ●     ●     ●    ● | 4 Fakta (Fact_Orderbook..MarketBroker) + count  |
| 30 Nov (Mi) Libur      —     —     —     —    — | Ukuran DB: idx_dw.duckdb (18,4 MB)              |
+-------------------------------------------------+-------------------------------------------------+
```

#### Frame 5 — `05_State_Fallback_3A` (Degradasi Bersih Mode Pure IDX 3A)
```text
+---------------------------------------------------------------------------------------------------+
| Top Bar (56px): ... Mode Badge berubah ke [△ FALLBACK 3A] (Amber terdesaturasi)                   |
+---------------------------------------------------------------------------------------------------+
| Banner Informasi Amber Tenang (1px border penuh):                                                 |
|  △ Mode Fallback 3A (Pure IDX) aktif — orderbook multi-level & broksum per saham tidak tersedia.  |
+------------------+--------------------------------------------------------------------------------+
| Watchlist (248px)| Panel Pengganti Chart A+B: Pure IDX EOD Pressure & Flow (S3 + S4)              |
| Tanpa titik 3B,  |  - Best Bid vs Best Offer Pressure Ratio (dengan garis 0.5x & 2.0x)            |
| hanya %Chg &     |  - Foreign Buy vs Foreign Sell + Non-Regular Volume Lot                        |
| arah Foreign     |  - Kartu Konteks Broker Pasar Terbesar Hari Ini (IDFirm & Market Share %)      |
|                  | ------------------------------------------------------------------------------ |
|                  | Ringkasan Varian Radar 3A (Inset Bawah):                                       |
|                  |  KPI Bid-Dominant / Offer-Dominant / Net Foreign + Scatter Pressure vs Foreign |
|                  |  (0 label anomali sintetis, 0 chart kosong rusak)                              |
+------------------+--------------------------------------------------------------------------------+
```

---

### 3.5. Aturan Edge-Case Data (Kontrak Wajib FigCraft & React)
- **Sentinel `999999.0` (`OfferVolumeLot = 0`):** Backend mengirim `{ value: null, is_infinite_bid: true, display: "∞ (Offer 0)" }`. UI meng-cap tinggi bar pada batas atas visual chart (dengan arsiran/garis putus-putus di ujung atas bar) dan menampilkan label `∞ (Offer 0)`.
- **Nullable `FirmName`:** Bila `Dim_Broker.FirmName` bernilai `NULL`, tampilkan `IDFirm` (2 huruf) tanpa memunculkan teks `"null"` atau `"undefined"`.
- **Hari Libur (`IsTradingDay = false`) & DB Kosong:** Tampilkan empty state terarah yang menjelaskan status hari non-bursa atau perintah CLI (`broksum-rs load` / `broksum-rs seed-demo`) secara langsung tanpa error merah.
- **Jangan tampilkan metrik di luar skema:** Tidak ada filter `Sector` (belum ada di `Dim_Stock`) dan tidak ada `investor_group` (tidak disimpan di `Fact_StockBrokerSummary`).

---

## 4. Kontrak Integrasi Backend ↔ Frontend

- **Arsitektur:** `broksum-rs serve` (Rust Axum + `tower-http::ServeDir` menyajikan `./web/dist` saat runtime, default `127.0.0.1:8080`) + SPA React/TypeScript/Vite di `web/`.
- **Endpoint Read-Only:** 10 endpoint `GET /api/v1/*` (`meta`, `dates`, `watchlist/anomalies`, `stocks/{code}/overview|orderbook|brokers|history`, `market/stocks|brokers`, `health/warehouse`) — detail lengkap di [`api.md`](api.md).
- **Demo Offline (0 Kuota API):** `./scripts/up --demo` atau `broksum-rs seed-demo --out-dir demo_data` → `broksum-rs serve --db demo_data/idx_dw.duckdb --warehouse-dir demo_data --staging-dir demo_data/staging [--mode 3a]`.
- **Guardrail Build Rust:** Wajib `./scripts/cargo.sh build --all-targets` & `./scripts/cargo.sh test` (dilarang `cargo check`/`cargo run`/`--bin`).
