# Product Requirements Document (PRD): Multi-Source IDX Orderbook & Broker Summary Data Capture (Data Warehouse Pipeline)

**Status:** Terimplementasi — PRD Pipeline Data Warehouse Inti *(lapisan Web Dashboard yang saat penulisan PRD ini berada di luar cakupan telah direalisasikan secara terpisah pada [`architecture.md`](architecture.md) dan [`design.md`](design.md))*

**Pendekatan:** Opsi 3B — Hybrid Multi-Source (`api.co.id` + IDX Publik) dengan Fallback Opsi 3A (Pure IDX)

**Target Deliverable:** Sistem *Data Capture*, Normalisasi, dan Penyimpanan hingga Lapisan Database (Data Warehouse)

---

## 1. Ringkasan Eksekutif & Tujuan

Proyek ini membangun sistem pengambilan data (*data capture*) otomatis dari berbagai sumber untuk menangkap dinamika antrean pasar (**Orderbook**) dan realisasi transaksi anggota bursa (**Broker Summary / Broksum**) di Bursa Efek Indonesia (IDX). Sistem dirancang khusus untuk memenuhi empat pilar Data Warehouse (**Integrated, Time-Variant, Non-Volatile, Subject-Oriented**).

### Tujuan Utama

1. **Integrasi Multi-Sumber:** Menggabungkan data mikro per emiten (orderbook multi-level & broksum per saham dari `api.co.id`) dengan data makro resmi pasar (ringkasan saham, *foreign flow*, dan broksum *market-wide* dari IDX) ke dalam satu skema database yang seragam.


2. **Analisis Korelasi Niat vs. Realisasi:** Menyediakan data historis terstruktur untuk mengkorelasikan antrean *Bid/Offer* selama jam bursa dengan hasil eksekusi broker di akhir hari (mendeteksi anomali seperti indikasi *fake bid/offer*).
3. **Efisiensi Kuota & Reliabilitas:** Mengelola batas kuota API gratis dan proteksi anti-bot secara aman tanpa melakukan *bypass* autentikasi atau melanggar batasan layanan.



### Batasan Ruang Lingkup (Scope)

* **In-Scope:** *Preflight verification* endpoint, penjadwalan *capture* (intraday & EOD), *error handling* (Cloudflare, hari libur bursa, *rate limit*), normalisasi data, aturan klasifikasi analitik, dan pemodelan database (*Staging* hingga skema *Data Warehouse*).
* **Out-of-Scope (Fase Saat Ini):** Pembangunan *dashboard* BI/visualisasi, eksekusi *trading* otomatis, dan *scraping* terhadap platform tertutup/ber-login (Stockbit, IPOT, RTI, Ajaib) maupun situs yang melarang *scraping* di ToS (TradingView).



---

## 2. Arsitektur Sumber Data & Strategi Fallback

| ID | Sumber & Endpoint | Jenis Data | Granularitas | Autentikasi & Batasan | Peran di DW |
| --- | --- | --- | --- | --- | --- |
| **S1** | `api.co.id` — `GET /idx/v2/orderbook/{symbol}`

 | Orderbook

 | Multi-level per emiten (jumlah level perlu diverifikasi saat *preflight*)

 | Wajib API Key (`x-api-co-id` atau `Authorization: Bearer`); kuota Free 500 hit/bln, 30 req/menit

 | Fakta *snapshot* antrean intraday |
| **S2** | `api.co.id` — `GET /idx/v2/broker-summary/{symbol}`

 | Broker Summary

 | Per emiten

 | Sama dengan S1

 | Fakta realisasi broker per saham |
| **S3** | IDX — `GET /primary/TradingSummary/GetStockSummary?date=YYYYMMDD`

 | Orderbook 1 level + *Foreign Flow*

 | 945 emiten/hari (EOD): `Bid`, `BidVolume`, `Offer`, `OfferVolume`, `ForeignBuy`, `ForeignSell`

 | Tanpa login; Cloudflare; cache 300 detik; payload ±628 KB/hari

 | Konteks harian seluruh saham & validasi *best bid/offer* |
| **S4** | IDX — `GET /primary/TradingSummary/GetBrokerSummary?length=9999&start=0&date=YYYYMMDD`

 | Broker Summary

 | Harian *market-wide* (88 broker); parameter `code=` diabaikan oleh server

 | Tanpa login; Cloudflare; cache 300 detik

 | Fakta aktivitas broker nasional & master data `Dim_Broker` |

> **Catatan:** Endpoint `IDX GetTradingInfoDaily` **tidak digunakan** karena mengembalikan nilai `0.0` pada *Best Bid/Offer* setelah sesi bursa tutup.
> 
> 

### Aturan Preflight Check & Fallback (Wajib Dieksekusi Pertama)

Karena respons sukses `api.co.id` belum terverifikasi dan paket Free dibatasi pada 12 *endpoint* referensi, tim pengembang wajib menjalankan **2 hit uji coba** ke **S1** dan **S2** menggunakan API key gratis sebelum menulis *pipeline* penuh:

* **Jika HTTP 200 & payload valid:** Lanjutkan arsitektur penuh (**Opsi 3B — Hybrid**).
* **Jika HTTP 401/403 (terkunci di luar paket Free):** Aktifkan **Fallback Opsi 3A (Pure IDX Zero-Auth)**. Sistem hanya menggunakan **S3** dan **S4**, dengan fokus analitik bergeser ke korelasi *Aktivitas Broker Market-Wide vs. Tekanan Best Bid/Offer & Foreign Flow per Emiten*.

---

## 3. Business Rules & Logic Pengambilan Data

### 3.1. Watchlist & Budgeting Kuota (`api.co.id`)

Untuk menjaga konsumsi di bawah batas **500 hit/bulan** (dengan *buffer* operasional), pemantauan S1 dan S2 dibatasi pada *watchlist* tetap selama jendela pengumpulan data tugas (**5 hari bursa**):

* **Konfigurasi Default (Strategi Lebar — Lintas Sektor):** 10–15 emiten terpilih (misal: perwakilan sektor perbankan, energi, telco, *consumer*).
* **Estimasi:** 15 emiten × 4 hit/hari (3x S1 + 1x S2) = 60 hit/hari → **300 hit untuk 5 hari bursa** (sisa 200 hit untuk cadangan).


* **Alternatif (Strategi Dalam):** 5 emiten *blue chip* (misal: BBCA, BBRI, BMRI, TLKM, ASII) dengan frekuensi *snapshot* S1 lebih rapat atau penambahan *endpoint* pendukung (`/idx/v2/order-queue/{symbol}`, `/idx/v2/broker-distribution/{symbol}`).



### 3.2. Jadwal Pengambilan Data (Market Hours — WIB)

Sistem hanya berjalan pada hari kerja (Senin–Jumat) sesuai jadwal berikut:

1. **Snapshot Orderbook 1 (Pre-Opening):** `08:55 WIB` → Ambil **S1** untuk seluruh emiten di *watchlist*.
2. **Snapshot Orderbook 2 (Akhir Sesi 1):** `12:00 WIB` → Ambil **S1** untuk seluruh emiten di *watchlist*.
3. **Snapshot Orderbook 3 (Pre-Closing):** `15:55 WIB` → Ambil **S1** untuk seluruh emiten di *watchlist*.
4. **Capture Broksum Per Saham (EOD):** `16:30 WIB` → Ambil **S2** untuk seluruh emiten di *watchlist*.
5. **Capture IDX Publik (EOD Market-Wide):** `21:55 WIB` (data hari yang sama terverifikasi lengkap pada 21:51 WIB) → Ambil **S3** dan **S4** masing-masing 1 kali untuk tanggal sesi tersebut.



### 3.3. Aturan Proteksi, Cache, & Penanganan Error

Tim pengembang wajib mengimplementasikan matriks respons berikut:

* **Hari Libur / Tanggal Non-Bursa (IDX):** Jika S3 atau S4 mengembalikan `HTTP 200` dengan `recordsTotal: 0` dan `data: []`, tandai sebagai *non-trading day* atau data belum terbit; **dilarang melakukan retry**.


* **Penanganan Cloudflare (IDX):** Kirim *request* polos terlebih dahulu tanpa *cookie*. Hanya jika menerima `HTTP 403` ("Just a moment"), lakukan `GET` ke homepage `idx.co.id` untuk mengambil cookie `__cf_bm`, lalu *retry* **maksimal 1 kali**.


* **Poling & Cache IDX:** Dilarang melakukan *polling* ke endpoint IDX lebih cepat dari 5 menit karena header `cache-control: public, max-age=300`. Simpan *raw payload* per `date` di penyimpanan lokal/staging.


* **Rate Limit (`api.co.id`):** Terapkan *throttling* minimal jeda 2–3 detik antar *request* agar selalu jauh di bawah batas 30 req/menit. Jika menerima `HTTP 429` atau `5xx`, lakukan *exponential backoff*. Jika `HTTP 401`, hentikan *job* dan kirim *alert* (jangan *bypass*).



### 3.4. Aturan Penyeragaman & Integrasi (ETL / Staging → DW)

Sebelum data masuk ke tabel Data Warehouse, aturan transformasi berikut wajib diterapkan:

* **Kode Emiten (`StockCode`):** Hapus sufiks bursa jika ada (misal `BBCA.JK` atau `IDX:BBCA` diseragamkan menjadi `BBCA`, huruf kapital).
* **Zona Waktu:** Seluruh *timestamp* dari `api.co.id` (yang mungkin berformat UTC seperti `as_of` berakhiran `Z`) wajib dikonversi ke **WIB (UTC+7)**.


* **Satuan Volume:** Seluruh angka volume diseragamkan ke satuan **Lot** (1 Lot = 100 lembar saham). Jika sumber mengirimkan satuan lembar, bagi dengan 100 dan catat metadatanya.
* **Master Data Otomatis (`Dim_Broker`):** Tidak perlu membuat tabel statis manual; ekstrak pasangan `IDFirm` dan `FirmName` langsung dari payload **S4** (`GetBrokerSummary`) dengan mekanisme *upsert*.


* **Non-Volatile & Deduplikasi:** Data *snapshot* baru tidak boleh menimpa *snapshot* jam sebelumnya. Gunakan *composite key* (`Date`, `SnapshotSlot`, `StockCode`, `SourceID`) untuk mencegah duplikasi jika *job* dijalankan ulang.

---

## 4. Logic Analitik (Klasifikasi Anomali)

Setelah data *snapshot* Orderbook (S1) dan Broksum Akhir Hari (S2) terintegrasi berdasarkan `Date` + `StockCode`, sistem (atau *view* analitik di DW) menghitung indikator dan memberikan label status harian:

* **Metrik Orderbook (Imbalance Ratio):**

$$\text{BidOfferRatio} = \frac{\sum \text{BidVolume (Top 5 Levels)}}{\sum \text{OfferVolume (Top 5 Levels)}}$$


* *Bid Dominan (Tebal):* $\text{BidOfferRatio} \ge 2.0$
* *Offer Dominan (Tebal):* $\text{BidOfferRatio} \le 0.5$


* **Metrik Broksum (Net Flow Top 3 Broker):**
Bandingkan total *Net Buy* dari Top 3 Buyer terhadap total *Net Sell* dari Top 3 Seller di S2 (didukung juga oleh *Net Foreign Flow* = `ForeignBuy - ForeignSell` dari S3).


* **Aturan Klasifikasi:**
* `VALID_ACCUMULATION`: Bid dominan pada minimal 2 dari 3 *snapshot* intraday **DAN** Broksum EOD menunjukkan akumulasi (*net buy* terkonsentrasi).
* `POTENTIAL_FAKE_BID`: Bid dominan pada *snapshot* intraday, **TETAPI** Broksum EOD menunjukkan distribusi (*net sell* terkonsentrasi) atau harga tutup melemah.
* `POTENTIAL_FAKE_OFFER`: Offer dominan pada *snapshot* intraday, **TETAPI** Broksum EOD menunjukkan akumulasi kuat.
* `INCOMPLETE_DATA`: Jika salah satu *snapshot* krusial gagal tertangkap (data tetap disimpan di DW dengan label ini, tidak dibuang).



---

## 5. Desain Konseptual Database (Data Warehouse)

Untuk menjaga integritas analitik, data dengan *grain* berbeda **wajib dipisahkan** ke dalam tabel fakta terpisah dalam arsitektur *Star Schema*:

### Tabel Dimensi (Dimensions)

1. **`Dim_Date`**: `DateKey (YYYYMMDD)`, `FullDate`, `DayOfWeek`, `IsTradingDay`, `Month`, `Quarter`, `Year`.
2. **`Dim_TimeSlot`**: `TimeSlotKey`, `SlotName` (`PRE_OPEN`, `MID_DAY`, `PRE_CLOSE`, `EOD`), `ScheduledTimeWIB`.
3. **`Dim_Stock`**: `StockKey`, `StockCode`, `ListedShares`, `TradableShares`, `IsWatchlist` (diperkaya dari S3).


4. **`Dim_Broker`**: `BrokerKey`, `IDFirm` (kode 2 huruf, misal `AD`), `FirmName` (diekstrak otomatis dari S4).


5. **`Dim_Source`**: `SourceKey`, `SourceName` (`api.co.id`, `IDX_Public`), `EndpointName`.

### Tabel Fakta (Facts)

1. **`Fact_OrderbookSnapshot`** *(Grain: 1 baris per Tanggal × TimeSlot × Emiten × Level Harga — dari S1)*
* Foreign Keys: `DateKey`, `TimeSlotKey`, `StockKey`, `SourceKey`
* Measures: `PriceLevel (1..N)`, `BidPrice`, `BidVolumeLot`, `OfferPrice`, `OfferVolumeLot`, `CapturedAtWIB`


2. **`Fact_StockBrokerSummary`** *(Grain: 1 baris per Tanggal × Emiten × Broker — dari S2)*
* Foreign Keys: `DateKey`, `StockKey`, `BrokerKey`, `SourceKey`
* Measures: `BuyVolumeLot`, `BuyValue`, `BuyAvgPrice`, `SellVolumeLot`, `SellValue`, `SellAvgPrice`, `NetVolumeLot`


3. **`Fact_StockDailySummary`** *(Grain: 1 baris per Tanggal × Emiten — dari S3)*


* Foreign Keys: `DateKey`, `StockKey`, `SourceKey`
* Measures: `ClosePrice`, `BestBid`, `BestBidVolumeLot`, `BestOffer`, `BestOfferVolumeLot`, `ForeignBuyLot`, `ForeignSellLot`, `NonRegularVolumeLot`




4. **`Fact_MarketBrokerSummary`** *(Grain: 1 baris per Tanggal × Broker — dari S4)*


* Foreign Keys: `DateKey`, `BrokerKey`, `SourceKey`
* Measures: `TotalVolumeLot`, `TotalValue`, `TotalFrequency`





---

## 6. Panduan Development, Testing & Acceptance Criteria

### Aturan Development (Anti Rate-Limit)

* **Pemisahan Environment:** Gunakan kredensial/konfigurasi terpisah (`DEV_API_KEY` dan `PROD_API_KEY`) melalui *environment variables*, tidak pernah di-*hardcode* di repositori.
* **Capture Once, Mock Locally:** Pada awal *development*, tim pengembang cukup memanggil S1 dan S2 **1–2 kali** untuk menyimpan contoh JSON asli sebagai *local fixture*. Seluruh pengembangan *parser*, transformasi, dan *loading* ke database wajib menggunakan *fixture* lokal tersebut.

### Acceptance Criteria (Definisi Selesai untuk Handoff)

1. *Preflight check* S1 dan S2 tereksekusi dengan bukti log status HTTP dan keputusan jalur (3B atau *fallback* 3A).
2. *Pipeline* mampu menangkap data S1–S4 sesuai jadwal tanpa error pada hari bursa, dan berhenti dengan bersih (*graceful exit*) tanpa *retry* saat `recordsTotal: 0` di hari libur.


3. Seluruh data masuk ke lapisan *Staging* (raw) terlebih dahulu, lalu tertransformasi ke 5 Tabel Dimensi dan 4 Tabel Fakta tanpa duplikasi saat dijalankan ulang (*idempotent*).
4. Tersedia minimal satu *SQL analytical query* yang berhasil melakukan *join* antar tabel fakta melalui `Dim_Date` dan `Dim_Stock` untuk menghasilkan klasifikasi `VALID_ACCUMULATION` / `POTENTIAL_FAKE_BID`.
