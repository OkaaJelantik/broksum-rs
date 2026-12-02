# Desain Produk & Sistem Visual Web Dashboard (`broksum-rs`)

**Status:** Terimplementasi (`src/web/` & `web/`).  
**Referensi terkait:** [`architecture.md`](architecture.md) · [`api.md`](api.md) · Prototipe `1440×900`: [`../prototype/exports/`](../prototype/exports/) (`01_Dashboard_Per_Saham` s.d. `05_State_Fallback_3A`).

---

## 1. Prinsip Produk & Template Kesimpulan Deterministik

Lapisan presentasi **OLAP & Analitik Anomali** (*additive*, read-only, 0 panggilan eksternal, batch 5 slot/hari). Menyajikan kontras **Niat (Orderbook S1)** vs **Realisasi (Broksum S2 & Foreign Flow S3)** dengan degradasi bersih untuk `fallback_3a`, `unverified`, hari libur (`IsTradingDay = false`), sentinel `999999.0`, dan DB kosong.

### Template Kalimat Awam (Deterministik dari Backend `src/web/dto.rs`)
- **`VALID_ACCUMULATION`:** *"Antrean beli (Bid) dominan di {BidDominantSlots}/3 sesi intraday, selaras dengan Top-3 broker yang akumulasi bersih (+{Top3NetBuy} lot vs -{Top3NetSell} lot) dan harga tutup menguat/stabil."*
- **`POTENTIAL_FAKE_BID`:** *"Antrean beli (Bid) sempat menebal di {BidDominantSlots}/3 sesi, tetapi realisasi menunjukkan distribusi Top-3 broker atau harga tutup melemah—indikasi potensi fake bid."*
- **`POTENTIAL_FAKE_OFFER`:** *"Antrean jual (Offer) sempat menekan di {OfferDominantSlots}/3 sesi, namun Top-3 broker justru mencatat akumulasi bersih lebih besar (+{Top3NetBuy} lot vs -{Top3NetSell} lot)—indikasi potensi fake offer."*
- **`INCOMPLETE_DATA`:** *"Data belum lengkap untuk klasifikasi penuh ({SnapshotSlots}/3 snapshot orderbook, {BrokerRows} baris broker). Data tetap disimpan sesuai prinsip non-volatile."*
- **`NEUTRAL`:** *"Data lengkap (3/3 sesi & broksum EOD), namun tidak ditemukan ketimpangan antrean maupun konsentrasi anomali yang melewati ambang batas."*

---

## 2. Arsitektur Informasi (Global Shell + 4 Halaman)

- **Top Bar (`56px`):** Brand `broksum-rs` + 4 tab navigasi + Quick Search `⌘K` + Pemilih Tanggal (`Dim_Date` + penanda libur) + Rentang (`5H|10H|30H|Semua`) + Mode Badge (`HYBRID 3B` / `FALLBACK 3A`) + Freshness (`HH:MM WIB · X/5`) + Toggle Light/Dark.

| Rute | Halaman | Mode `hybrid_3b` | Degradasi `fallback_3a` |
|---|---|---|---|
| `/` · `/stocks/:code` | **Dashboard Saham** | Sidebar 15 watchlist (default: anomali non-netral pertama, fallback `BBCA`); Header OHLC + Foreign + NonReg + Insight Banner; **A:** Bar rasio 3 slot (`0.5×`/`2.0×`) + Depth Ladder (Top-10/48 lv); **B:** KPI Top-3 + Diverging Bar Broker (Lot/Rp) + tabel; **C:** Tren multi-hari `ClosePrice` vs `NetForeignFlow` (*cross-filtering*). | Banner amber `FALLBACK 3A`; panel A+B diganti **Tekanan EOD & Arus Asing (S3)** (`BidOfferPressureRatio`, Foreign, NonReg) + kartu **Konteks Broker Pasar Terbesar (S4)**. |
| `/radar` | **Radar Anomali** | 5 KPI filter label + total `NetForeignFlow` → Scatter Quadrant (`X=BidOfferRatio`, `Y=Top3NetDiff`) → Bar 15 saham → Tabel `vw_daily_anomaly_3b`. | *Watchlist Pressure & Flow (3A)*: KPI Bid/Offer-Dominant + NetForeign + Scatter `BidOfferPressureRatio` vs `NetForeignFlow` + tabel `vw_daily_market_3a` (**0 label anomali sintetis**). |
| `/market` | **Market Explorer** | **Tab ~945 Emiten (S3):** Top-10 Foreign Buy/Sell + screener (search/sort/paginasi 50/hal, filter `Semua\|Watchlist\|Foreign Inflow\|Non-Reg Tinggi`, klik non-watchlist → drawer tren S3). **Tab ~88 Broker (S4):** KPI konsentrasi Top-1/5/10% + Bar Top-15 (`Value\|Volume\|Freq`) + tabel 88 broker. | Sama penuh (murni S3 + S4). |
| `/health` | **DW & Pipeline Health** | Status `pipeline_state.json`, gauge kuota `quota_state.json` (`used/450` cap vs `500`), matriks kelengkapan 5 slot & hari libur (`_manifest.jsonl` / fallback DuckDB), audit row count 9 tabel Star Schema + ukuran DB. | Sama penuh (menunjukkan mode `fallback_3a` & 0 kuota terpakai). |

---

## 3. Sistem Visual & Design Tokens (`web/src/styles/tokens.css`)

- **Estetika:** Minimalis institusional — permukaan matte polos, border hairline `1px`, **anti-candy** (60% netral · 30% tinta/garis · 10% sinyal data). Default: **Clean Daylight Light Mode** + **Calm Obsidian Dark Mode** (tinta Mineral Pine-Graphite `hue 195°`, chroma `0.002–0.011`, tanpa `#000`/neon).

### Token Permukaan, Tinta & Aksen
| Token | Light (Hex / OKLCH) | Dark (Hex / OKLCH) | Peran |
|---|---|---|---|
| `--bg-canvas` | `#F7F8F8` · `oklch(98.0% 0.003 195)` | `#111616` · `oklch(19.5% 0.007 195)` | Latar halaman polos |
| `--bg-surface` | `#FDFEFE` · `oklch(99.5% 0.002 195)` | `#171D1D` · `oklch(22.5% 0.007 195)` | Panel, sidebar, tabel, drawer |
| `--bg-subtle` | `#EFF2F2` · `oklch(95.5% 0.005 195)` | `#1F2727` · `oklch(26.5% 0.007 195)` | Header tabel, segmen tab, hover |
| `--border-subtle` | `#E2E7E7` · `oklch(92.0% 0.005 195)` | `#293333` · `oklch(31.5% 0.008 195)` | Border `1px` & divider |
| `--border-strong` | `#C7D0D0` · `oklch(84.5% 0.007 195)` | `#3A4747` · `oklch(39.0% 0.009 195)` | Input aktif, sumbu chart |
| `--text-primary` | `#141A1A` · `oklch(20.5% 0.009 195)` | `#ECF1F1` · `oklch(95.2% 0.005 195)` | Judul, harga, angka utama (AAA) |
| `--text-secondary` | `#4B5757` · `oklch(44.5% 0.011 195)` | `#A7B4B4` · `oklch(75.5% 0.009 195)` | Nama emiten, teks insight |
| `--text-muted` | `#627070` · `oklch(53.0% 0.010 195)` | `#839292` · `oklch(64.5% 0.009 195)` | Timestamp WIB, sumbu (≥4.5:1 AA) |
| `--accent-primary` | `#0F5C5E` · `oklch(43.5% 0.075 198)` | `#59AEB0` · `oklch(71.0% 0.075 198)` | Nav aktif, emiten terpilih, fokus |
| `--accent-soft` | `#E8F3F3` · `oklch(95.0% 0.015 198)` | `#162E2F` · `oklch(28.0% 0.025 198)` | Latar item aktif & pill filter |

### Token 5 Label Anomali (Wajib Warna + Simbol + Teks)
| Label / Status | Simbol & Teks UI | Light (`Ink / BG / Border / Chart`) | Dark (`Ink / BG / Border / Chart`) |
|---|---|---|---|
| `VALID_ACCUMULATION` / Bid / Net Buy / Inflow | `✓ Akumulasi Valid` | `#116149 / #EAF5F0 / #BFE0D1 / #1B7F60` | `#5CC9A4 / #122B23 / #1F4A3C / #38A883` |
| `POTENTIAL_FAKE_BID` / Offer / Net Sell / Outflow | `! Potensi Fake Bid` | `#9E2A3B / #FBEEF0 / #ECC2C8 / #C23B4E` | `#F08A96 / #30161A / #57252C / #D95B6B` |
| `POTENTIAL_FAKE_OFFER` / `FALLBACK 3A` | `△ Potensi Fake Offer` | `#8C5311 / #FBF3E6 / #E8D0A8 / #C47B1B` | `#E6AE5C / #2E2212 / #543D1E / #D99636` |
| `INCOMPLETE_DATA` / Hari Libur | `— Data Tidak Lengkap` | `#4A5557 / #EEF1F2 / #D3DBDD / #7A878A` | `#A5B1B4 / #212728 / #374143 / #6E7B7E` |
| `NEUTRAL` | `○ Netral` | `#2C5473 / #EDF3F8 / #C4D7E6 / #457396` | `#85B2D4 / #152533 / #264159 / #5E8FB5` |

### Tipografi, Spasi, Grafik & Larangan Visual
- **Font:** `Schibsted Grotesk` (UI/heading/KPI, wajib `tabular-nums` pada angka) + `JetBrains Mono` **khusus** `StockCode`, `IDFirm`, *Depth Ladder*, `⌘K`, dan CLI.
- **Skala tetap (`rem`):** `xs` 12px/1.35 · `sm` 14px/1.45 · `base` 16px/1.55 (dark 1.62, `max-w: 68ch`) · `lg` 20px/1.30 (600) · `xl` 28px/1.15 (700, `-0.02em`).
- **Spasi & Radius:** Skala `4pt` (`4/8/12/16/24/32px`, pakai `gap`). Radius berjenjang: panel `10px`, kontrol `6px`, pill `9999px`, bar ujung `3px`. Light mode border `1px` (shadow hanya tooltip/popover `0 4px 12px rgba(20,26,26,0.06)`), dark mode tanpa drop-shadow.
- **Grafik SVG:** Gridline horizontal `stroke-dasharray: 2 4` (`--border-subtle`), garis vertikal hanya ambang domain (`0.5×`, `2.0×`, `0`), stroke seri ≤`2px` (tanpa glow), area fill ≤`8%`, tooltip datar + crosshair `1px`.
- **5 Larangan Keras:** (1) Nol `border-left/right > 1px` sebagai aksen warna; (2) Nol `bg-clip-text` / pola latar / gradien / `backdrop-blur`; (3) Nol *card-inside-card* (pisahkan dengan divider `1px` / gap `16–24px`); (4) Nol label *ALL-CAPS* dekoratif (pakai *Sentence Case*); (5) Transisi hover maks `150ms ease-out` pada warna/border saja (tanpa scale/bounce).

---

## 4. Kontrak Edge-Case Data

- **Sentinel `999999.0` (`Offer = 0`):** Backend kirim `{ value: null, is_infinite_bid: true, display: "∞ (Offer 0)" }` → UI cap bar di atap visual chart + label `∞ (Offer 0)`.
- **Nullable `FirmName`:** Fallback ke `IDFirm` (jangan pernah tampilkan `"null"`/`"undefined"`).
- **Libur (`IsTradingDay = false`) & DB Kosong:** Empty state informatif + petunjuk CLI (`broksum-rs load` / `seed-demo`), bukan error merah.
- **Batas Skema:** Jangan tampilkan `Sector` (tidak ada di `Dim_Stock`) atau `investor_group` (tidak disimpan di `Fact_StockBrokerSummary`).
