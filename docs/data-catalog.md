# Katalog Sumber Data Orderbook & Broker Summary (IDX)

**Tanggal probing:** 2026-11-18, 20:51–21:05 WITA (Rabu; 21:51–22:05 WIB) — sesi bursa 2026-11-18 sudah tutup. Diuji ulang **Minggu 2026-11-22** (lihat §6).
**Metode:** probing langsung dengan `curl` (HTTP mentah) + Lightpanda (headless browser) untuk halaman ber-JS.
**Aturan yang dipatuhi:** hanya akses terbuka publik, tanpa kredensial, tanpa bypass autentikasi, rate rendah (jeda 1–2 s antar request; burst maksimum 6 request). Apa pun yang tidak berhasil dibuktikan ditandai **tidak terverifikasi**.

Semua bukti request/response tersimpan di [`../samples/`](../samples/) — satu folder per sumber, lihat [../samples/README.md](../samples/README.md).

---

## 1. Ringkasan skor

| # | Sumber | Jenis | Akses | Login? | Skor | Catatan singkat |
|---|---|---|---|---|---|---|
| 1 | IDX `GetBrokerSummary` | broksum | REST JSON | tidak | **4** | Resmi, JSON rapi, harian, **market-wide** (bukan per saham) |
| 2 | IDX `GetStockSummary` | orderbook (1 level) | REST JSON | tidak | **3** | 945 saham, best bid/offer + foreign flow, harian |
| 3 | IDX `GetTradingInfoDaily` | orderbook (1 level) | REST JSON | tidak | **2** | Per saham, tapi bid/offer = 0 setelah sesi tutup |
| 4 | idx.id Broker Summary | broksum | HTML (SSR) | tidak | **2** | Mirror HTML IDX; tabel dirender via XHR ke API yang sama |
| 5 | api.co.id | orderbook + broksum | REST JSON | **ya (API key)** | **3** | Multi-level + broksum per saham, tapi komersial/berkuota |
| 6 | Stockbit | orderbook + broksum | REST (internal) | **ya + PRO** | **2** | Kualitas terbaik, tapi tertutup login & langganan |
| 7 | IPOT / IndoPremier | orderbook + broksum | HTML/Web | **ya** | **1** | Jalur publik lama sudah mati (301 ke root) |
| 8 | RTI (`rti.co.id`, `vtrade.rti.co.id`) | orderbook + broksum | klien desktop/web | **ya** | **2** | 10 level bid/offer, tapi lewat klien berlangganan |
| 9 | Ajaib Terminal | orderbook + broksum | web app | **ya** | **1** | Tidak terverifikasi (domain terminal tidak resolve) |
| 10 | TradingView scanner | — | REST JSON | tidak | **1** | Publik & rapi, tapi **tidak ada depth** (bid/ask = null) |
| 11 | BandarMetrics | broksum (gated) | HTML | sebagian | **2** | Market overview publik, bandarmologi berbayar, `/api` dilarang robots |
| 12 | Pasardana | — | HTML | tidak | **1** | Tidak menyediakan orderbook/broksum |

**Kesimpulan inti:** tidak ada satu pun sumber publik tanpa kredensial yang memberi orderbook **lebih dari 1 level**. Kedalaman penuh (10 level) dan broksum **per saham** selalu berada di balik login broker (Stockbit, IPOT, RTI, Ajaib) atau API berbayar (api.co.id). Yang benar-benar terbuka: **best bid/offer 1 level** dan **broksum harian market-wide** dari IDX.

---

## 2. Entri katalog

### 2.1 IDX — Broker Summary (JSON)

| Field | Isi |
|---|---|
| **Nama + URL** | Bursa Efek Indonesia — Broker Summary · https://www.idx.co.id/primary/TradingSummary/GetBrokerSummary |
| **Jenis data** | broksum |
| **Metode akses** | REST, `GET`, `application/json` |
| **Endpoint asli** | `https://www.idx.co.id/primary/TradingSummary/GetBrokerSummary?length=9999&start=0&date=YYYYMMDD` |
| **Login/token** | Tidak. Tidak ada kredensial sama sekali. Cloudflare **tidak konsisten**: 2026-11-18 tanpa cookie sempat **403** ("Just a moment..."), lalu **200**; 2026-11-22 request pertama **tanpa cookie jar langsung 200**. Cookie `__cf_bm` (dari `GET` homepage biasa, bukan solve challenge) tetap hasilkan 200. **Strategi: kirim request polos dulu, ambil cookie + retry hanya bila kena 403.** |
| **Kedalaman / granularitas** | broksum **harian**, agregat **seluruh pasar per broker** (88 anggota bursa). **Bukan per saham** — parameter `code=BBCA` diabaikan: `recordsTotal` tetap 88 dan kedua respons **identik byte-per-byte** (sha256 sama). |
| **Delay & frekuensi** | Data EOD. Probe 21:51 WIB: tanggal **2026-11-18 sudah terisi lengkap** (88 record) → tersedia di hari yang sama setelah sesi tutup. **Tanggal non-bursa / masa depan tidak error:** 2026-11-21 (Sab) dan 2026-11-23 (Sen) → `HTTP 200` dengan `{"recordsTotal":0,"data":[]}`. Perilaku intraday **tidak terverifikasi**. |
| **Rate limit / proteksi** | 6 request beruntun → semua **200**, tanpa 429. `cache-control: public, max-age=300`; Cloudflare `cf-cache-status: HIT` mulai request ke-2. Jadi beban riil per detik rendah. |
| **Stabilitas** | **JSON rapi**, tidak di-obfuscate. 8 field: `No, IDBrokerSummary, Date, IDFirm, FirmName, Volume, Value, Frequency` + pembungkus `draw/recordsTotal/recordsFiltered`. |
| **ToS / robots** | `https://www.idx.co.id/robots.txt` → **404** (tidak ada file robots). Halaman ToS tidak ditemukan pada path yang dicoba. Data dipublikasikan IDX sebagai data pasar publik, tetapi tidak ada lisensi eksplisit untuk redistribusi — perlu ditinjau sebelum dipakai komersial. |

Contoh request:

```bash
curl -s 'https://www.idx.co.id/primary/TradingSummary/GetBrokerSummary?length=9999&start=0&date=20261117' \
  -H 'User-Agent: Mozilla/5.0 ... Chrome/131' -b cookies.txt
```

Contoh response (dipotong):

```json
{"draw":0,"recordsTotal":88,"recordsFiltered":88,"data":[
 {"No":1,"IDBrokerSummary":966987,"Date":"2026-11-17T00:00:00","IDFirm":"AD",
  "FirmName":"Sukadana Prima Sekuritas","Volume":74317800.0,"Value":4702760100.0,"Frequency":138.0}]}
```

Sampel: `samples/idx-broksum-json/`, `samples/idx-broksum-today/`, `samples/idx-robots/`,
`samples/idx-broksum-code-filter/` (bukti `code=` diabaikan: sha256 kedua respons identik),
`samples/idx-nocookie-behaviour/` (403 dingin vs 200 tanpa cookie), `samples/idx-burst-6req/` (6 request beruntun tanpa 429).

**Skor 4/5.** Resmi, tanpa auth, JSON stabil, cepat (~0,5 s). Dikurangi 1 karena cakupannya market-wide harian — tidak bisa dipakai untuk broksum per emiten, dan ada ketergantungan pada cookie Cloudflare.

---

### 2.2 IDX — Stock Summary (best bid/offer per saham)

| Field | Isi |
|---|---|
| **Nama + URL** | IDX — Stock Summary · https://www.idx.co.id/primary/TradingSummary/GetStockSummary |
| **Jenis data** | orderbook (hanya **1 level**: best bid & best offer) |
| **Metode akses** | REST, `GET`, JSON |
| **Endpoint asli** | `https://www.idx.co.id/primary/TradingSummary/GetStockSummary?date=YYYYMMDD` |
| **Login/token** | Tidak (cookie Cloudflare sama seperti 2.1) |
| **Kedalaman / granularitas** | **1 level** (`Bid`, `BidVolume`, `Offer`, `OfferVolume`). Satu baris per emiten — **945 emiten** per tanggal. Plus `ForeignBuy`/`ForeignSell`, `NonRegularVolume/Value/Frequency`, `ListedShares`, `TradebleShares`. |
| **Delay & frekuensi** | EOD, tersedia hari yang sama setelah tutup. Probe 2026-11-18 21:51 WIB → data hari itu ada dan bid/offer terisi (BBCA: bid 5725 / offer 5750). |
| **Rate limit / proteksi** | Cloudflare + cache 300 s; respons ±628 KB per hari, jadi hematkan dengan cache lokal. Tidak ada 429 saat probing. |
| **Stabilitas** | JSON rapi, konsisten, 31 field. |
| **ToS / robots** | Sama seperti 2.1 (robots.txt 404). |

Contoh response (dipotong):

```json
{"draw":0,"recordsTotal":945,"data":[
 {"StockCode":"AADI","Date":"2026-11-17T00:00:00","Close":10175.0,
  "Bid":10175.0,"BidVolume":108300.0,"Offer":10200.0,"OfferVolume":24400.0,
  "ForeignBuy":2094700.0,"ForeignSell":1972200.0}]}
```

Sampel: `samples/idx-stocksummary-json/`, `samples/idx-stocksummary-today/`

**Skor 3/5.** Satu-satunya orderbook publik resmi, tapi hanya puncak buku (1 level), bukan kedalaman. Berguna untuk snapshot best bid/offer seluruh pasar, tidak untuk analisis antrean.

---

### 2.3 IDX — Trading Info Daily (per saham)

| Field | Isi |
|---|---|
| **Nama + URL** | IDX — Trading Info Daily · https://www.idx.co.id/primary/ListedCompany/GetTradingInfoDaily |
| **Jenis data** | orderbook (1 level, nominal) |
| **Metode akses** | REST, `GET`, JSON |
| **Endpoint asli** | `https://www.idx.co.id/primary/ListedCompany/GetTradingInfoDaily?code=BBCA` |
| **Login/token** | Tidak |
| **Kedalaman / granularitas** | 1 level via `BestBidPrice/BestBidVolume/BestOfferPrice/BestOfferVolume` — **tetapi bernilai 0 setelah sesi tutup** (BBCA: `BestBidPrice: 0.0`). Praktis tidak berguna untuk orderbook EOD. |
| **Delay & frekuensi** | Snapshot harian per emiten; field `DTCreate` ada di payload. |
| **Rate limit / proteksi** | Cloudflare, sama seperti endpoint IDX lain. |
| **Stabilitas** | JSON rapi, objek tunggal (bukan array), ±473 byte. |
| **ToS / robots** | Sama seperti 2.1 |

Contoh response:

```json
{"IDStocksSummary":11529512,"SecurityCode":"BBCA","BoardCode":"RG",
 "PreviousPrice":5500.0,"ClosingPrice":5750.0,"TradedVolume":367781800.0,
 "BestBidPrice":0.0,"BestBidVolume":0.0,"BestOfferPrice":0.0,...}
```

Sampel: `samples/idx-tradinginfodaily/`

**Skor 2/5.** Rapi dan resmi, tetapi justru field orderbook-nya kosong di luar jam bursa — tidak bisa diandalkan untuk capture EOD.

---

### 2.4 idx.id — Broker Summary (HTML)

| Field | Isi |
|---|---|
| **Nama + URL** | IDX (mirror) — Broker Summary · https://idx.id/en/market-data/trading-summary/broker-summary |
| **Jenis data** | broksum (harian, market-wide) |
| **Metode akses** | HTML (Nuxt SSR) |
| **Endpoint asli** | Halaman HTML; data tabel diambil runtime via XHR ke `https://www.idx.co.id/primary/TradingSummary/GetBrokerSummary` (API 2.1). Tanpa parameter tanggal, halaman menampilkan **sesi terakhir** (diverifikasi 2026-11-22: angka baris 1 = API `date=20261120`). |
| **Login/token** | Tidak |
| **Kedalaman / granularitas** | Sama dengan 2.1 (harian, per broker, seluruh pasar) |
| **Delay & frekuensi** | Sama dengan 2.1 |
| **Rate limit / proteksi** | Cloudflare; halaman 161 KB |
| **Stabilitas** | HTML besar, isi tabel **tidak ada di HTML awal** (dirender klien) → butuh browser/JS atau langsung pakai API-nya. Markup Nuxt mudah berubah. |
| **ToS / robots** | `https://idx.id/robots.txt` → **404** (tidak ada file robots) |

Sampel: `samples/idx-id-broksum-html/` (judul halaman "Broker Summary", 161.137 byte, tabel kosong di HTML)

**Skor 2/5.** Tidak ada nilai tambah dibanding API 2.1, dan parsing HTML jauh lebih rapuh. Hanya berguna sebagai fallback bila API JSON diblokir.

---

### 2.5 api.co.id — API Saham Indonesia (komersial)

| Field | Isi |
|---|---|
| **Nama + URL** | api.co.id — API Saham Indonesia · https://api.co.id/api-saham-indonesia |
| **Jenis data** | **keduanya**: orderbook multi-level + broksum per saham |
| **Metode akses** | REST, `GET`, JSON, header `x-api-co-id` |
| **Endpoint asli** | `https://use.api.co.id/idx/v2/orderbook/{symbol}`; broksum: `https://use.api.co.id/idx/v2/broker-summary/{symbol}`; terkait: `/idx/v2/order-queue/{symbol}`, `/idx/v2/broker-activity/{code}`, `/idx/v2/broker-distribution/{symbol}`, `/idx/v2/running-trade/{symbol}` |
| **Login/token** | **Ya — API key wajib.** Tanpa key: `401 {"is_success":false,"message":"API key required in x-api-co-id header or 'Authorization: Bearer' header"}`. Tidak dicoba bypass. |
| **Kedalaman / granularitas** | Docs: "kedalaman bid dan ask beserta volume tiap level harga" — **jumlah level tidak disebutkan** → **tidak terverifikasi**. Broksum: per saham (dokumentasi menyebut `as_of` + `stale_seconds`, mengesankan intraday). |
| **Delay & frekuensi** | Docs memakai contoh `"as_of":"2026-10-15T07:42:11Z","stale_seconds":"3"` → mengesankan near-realtime, **tidak terverifikasi**. Sumber data pihak ketiga (laboon.id), bukan resmi IDX. |
| **Rate limit / proteksi** | Terdokumentasi: Free **500 hit/bulan, 30 req/menit, 12 endpoint referensi**; Starter Rp149.000/bln (10.000 hit, 60 req/menit); Business 300 req/menit. |
| **Stabilitas** | JSON konsisten (`is_success`, `data`, `meta`) — dinilai dari dokumentasi, respons sukses **tidak terverifikasi**. |
| **ToS / robots** | Komersial, berlangganan. `robots.txt` hanya memuat boilerplate *content signals* (search / ai-input / ai-train) tanpa aturan `Disallow`; akses API tetap terikat kontrak & API key. |

Sampel: `samples/api-co-id-orderbook/` (request + 401), `samples/api-co-id-robots/`

**Skor 3/5.** Satu-satunya jalur "resmi-untuk-developer" yang menjanjikan orderbook berkedalaman + broksum per saham sekaligus, tapi berbayar/berkuota dan endpoint suksesnya belum bisa dibuktikan tanpa key.

---

### 2.6 Stockbit

| Field | Isi |
|---|---|
| **Nama + URL** | Stockbit · https://stockbit.com/symbol/BBCA/orderbook |
| **Jenis data** | **keduanya** (orderbook + broksum/bandar detector) |
| **Metode akses** | REST internal (SPA) |
| **Endpoint asli** | Halaman web butuh sesi; API internal `https://exodus.stockbit.com/...` (contoh yang diprobe: `/marketdetectors/BBCA`) |
| **Login/token** | **Ya.** Halaman orderbook → redirect ke form login (`/login`: email/username + password, Google, Facebook). API internal tanpa token → `401 {"error_type":"UNAUTHORIZED"}`. **Tidak dilewati.** Broksum/Bandar Detector = fitur **Stockbit PRO** (berbayar). |
| **Kedalaman / granularitas** | Klaim pihak ketiga: 10 level bid/ask + broksum intraday. **Tidak terverifikasi** (tidak bisa diakses tanpa akun). |
| **Delay & frekuensi** | Realtime (klaim vendor). **Tidak terverifikasi.** |
| **Rate limit / proteksi** | Login + sesi; `robots.txt` melarang `/charting/`, `/build/`, `/assets/`, `/company/...` dll. |
| **Stabilitas** | JSON rapi (terlihat dari bentuk error 401), tapi tidak berdokumentasi & bisa berubah sewaktu-waktu. |
| **ToS / robots** | `robots.txt` restriktif (`Disallow: /charting/`, `/build/`, `/assets/`, `/company/...`). Halaman ToS tidak ditemukan pada `/tos` (404) → isi ToS **tidak terverifikasi**; akses otomatis tanpa akun tetap berisiko. |

Sampel: `samples/stockbit-orderbook-page/` (HTML shell + `observed-render.md`), `samples/stockbit-exodus/` (401), `samples/stockbit-robots/`, `samples/stockbit-pro-evidence/` (kutipan halaman bantuan resmi soal fitur PRO).

**Skor 2/5.** Kualitas data terbaik di kelasnya, tetapi sepenuhnya tertutup: login + langganan PRO. Hanya layak jika proyek memang berencana memakai akun pengguna sendiri.

---

### 2.7 IPOT / IndoPremier

| Field | Isi |
|---|---|
| **Nama + URL** | IndoPremier (IPOT) · https://www.indopremier.com |
| **Jenis data** | orderbook + broksum |
| **Metode akses** | Web app / HTML |
| **Endpoint asli** | Web: `https://indopremier.com/app` (login). Jalur publik lama `https://www.indopremier.com/ipotnews/brokerSummary.php` → **301 ke `https://www.indopremier.com`** (mati). `api.indopremier.com` → **DNS tidak resolve**. |
| **Login/token** | **Ya** (IPOT Web). Tidak dilewati. |
| **Kedalaman / granularitas** | Orderbook & broksum per saham di aplikasi. **Tidak terverifikasi.** |
| **Delay & frekuensi** | Realtime di aplikasi. **Tidak terverifikasi.** |
| **Rate limit / proteksi** | nginx; seluruh path lama dialihkan ke root |
| **Stabilitas** | n/a (tidak ada jalur publik) |
| **ToS / robots** | `robots.txt` → **404** (nginx), tidak ada aturan crawl eksplisit |

Sampel: `samples/ipot-web-broksum/` (hasil ikut redirect → 200 homepage), `samples/ipot-web-broksum-301/` (bukti 301), `samples/ipot-robots/` (404)

**Skor 1/5.** Jalur broksum publik yang dulu sering dirujuk (dan masih dikutip banyak repo) **sudah tidak ada**; yang tersisa hanya aplikasi ber-login.

---

### 2.8 RTI (RTI Infokom)

| Field | Isi |
|---|---|
| **Nama + URL** | RTI · https://www.rti.co.id · simulasi: https://vtrade.rti.co.id |
| **Jenis data** | orderbook + broksum |
| **Metode akses** | Klien desktop/web (bukan REST publik) |
| **Endpoint asli** | Tidak ada endpoint HTTP publik yang ditemukan; `https://www.rti.co.id/?m_id=10` hanya halaman marketing/produk |
| **Login/token** | **Ya** (akun RTI / akun simulasi) |
| **Kedalaman / granularitas** | User guide `vtrade.rti.co.id`: "Order Book Show Market Depth **10-level Bid / Offer Price**" → 10 level, tetapi di **akun simulasi**; bukan data orderbook live tanpa login. |
| **Delay & frekuensi** | Tombol "Refresh" manual di panduan → bukan streaming. **Tidak terverifikasi.** |
| **Rate limit / proteksi** | n/a (klien) |
| **Stabilitas** | n/a |
| **ToS / robots** | Tidak stabil: 2026-11-18 → **200** `User-agent: *` / `Disallow: /` (menolak seluruh crawl); 2026-11-22 → **404** (file hilang, server Apache sama). Karena kebijakan bisa berubah tanpa pemberitahuan, perlakukan RTI sebagai **tertutup**. |

Sampel: `samples/rti-co-id/`

**Skor 2/5.** 10 level ada, tapi lewat klien berlangganan; `robots.txt` sempat `Disallow: /` lalu 404 — tidak stabil dan tidak memenuhi aturan "terbuka publik".

---

### 2.9 Ajaib Terminal

| Field | Isi |
|---|---|
| **Nama + URL** | Ajaib · https://ajaib.co.id (Terminal: login) |
| **Jenis data** | orderbook + broksum |
| **Metode akses** | Web app |
| **Endpoint asli** | `https://terminal.ajaib.co.id` → **DNS tidak resolve** saat diprobe; situs utama 200 (marketing) |
| **Login/token** | **Ya** |
| **Kedalaman / granularitas** | **Tidak terverifikasi** |
| **Delay & frekuensi** | Tidak terverifikasi |
| **Rate limit / proteksi** | n/a |
| **Stabilitas** | n/a |
| **ToS / robots** | `robots.txt`: `Allow: /`, `Disallow: /forex`, `/indeks`, `/komoditas`, `/cdn-cgi/` — halaman publik boleh diakses; data orderbook tetap di balik akun. |

Sampel: `samples/ajaib-home/`, `samples/ajaib-robots/`

**Skor 1/5.** Tidak ada bukti jalur publik; seluruh data di balik akun.

---

### 2.10 TradingView (charting publik)

| Field | Isi |
|---|---|
| **Nama + URL** | TradingView · https://www.tradingview.com/markets/stocks-indonesia/ · scanner: `https://scanner.tradingview.com/indonesia/scan` |
| **Jenis data** | **tidak ada** orderbook & **tidak ada** broksum (hanya quote/OHLC) |
| **Metode akses** | REST `POST` JSON (scanner), publik tanpa key |
| **Endpoint asli** | `POST https://scanner.tradingview.com/indonesia/scan` dengan `{"symbols":{"tickers":["IDX:BBCA"]},"columns":["name","close","bid","ask","volume"]}` |
| **Login/token** | Tidak (scanner publik) |
| **Kedalaman / granularitas** | **0 level** — `bid` dan `ask` dikembalikan `null`. Tidak ada broksum sama sekali. |
| **Delay & frekuensi** | Feed IDX di TradingView umumnya delayed; **tidak terverifikasi** besarannya |
| **Rate limit / proteksi** | Tanpa key; ada pembatasan tak terdokumentasi; scanner berbagi kuota |
| **Stabilitas** | JSON rapi tapi tidak berdokumentasi resmi (API internal situs) |
| **ToS / robots** | ToS resmi (`/policies/`, dibuka 200) **melarang eksplisit**: "you must not ... use any robot, spider, scraper, crawler ... to access, monitor, copy, collect, or extract any content, data, or market data". → **tidak boleh dipakai produksi**. |

Contoh response:

```json
{"totalCount":2,"data":[
 {"s":"IDX:BBCA","d":["BBCA",5750,null,null,367781800,4.5454]},
 {"s":"IDX:BBRI","d":["BBRI",3040,null,null,314157200,-1.9354]}]}
```

Sampel: `samples/tradingview-scanner/`, `samples/tradingview-tos/observed.md` (kutipan ToS)

**Skor 1/5.** Publik dan rapi, tetapi tidak menyediakan apa pun yang dicari (depth maupun broksum), plus ToS melarang scraping.

---

### 2.11 BandarMetrics

| Field | Isi |
|---|---|
| **Nama + URL** | BandarMetrics · https://bandarmetrics.com/market-overview |
| **Jenis data** | broksum/bandarmologi (sebagian berbayar) |
| **Metode akses** | HTML (Next.js) |
| **Endpoint asli** | `https://bandarmetrics.com/market-overview` (publik, tanpa login) |
| **Login/token** | Market overview **tidak** perlu login; fitur bandarmologi/PRO **perlu** login |
| **Kedalaman / granularitas** | Tidak ada orderbook. Bandarmologi/broksum ada di produk berbayar → **tidak terverifikasi** granularitasnya |
| **Delay & frekuensi** | "Live · IDX", tetapi seluruh angka berasal dari **widget TradingView** (chart, movers, heatmap), bukan feed broksum sendiri |
| **Rate limit / proteksi** | `robots.txt`: `Allow: /` tetapi **`Disallow: /api`, `/export`, `/app`, `/embed`, `/s/`** → scraping halaman publik diizinkan, API tidak |
| **Stabilitas** | HTML Next.js 53 KB; tidak ada endpoint JSON publik yang terlihat (30 resource, **nol** request ke `/api` atau `*.json` saat render) |
| **ToS / robots** | Ada halaman Terms of Service & **Data Terms** terpisah; robots membatasi `/api` |

Sampel: `samples/bandarmetrics-market/`, `samples/bandarmetrics-robots/`

**Skor 2/5.** Publik untuk ringkasan pasar, tetapi bukan sumber broksum yang bisa dipakai; data intinya di balik langganan dan widget pihak ketiga.

---

### 2.12 Pasardana

| Field | Isi |
|---|---|
| **Nama + URL** | Pasardana · https://pasardana.id/stock/BBCA |
| **Jenis data** | **tidak ada** (tidak ditemukan orderbook/broksum) |
| **Metode akses** | HTML |
| **Endpoint asli** | `https://pasardana.id/stock/BBCA` |
| **Login/token** | Tidak |
| **Kedalaman / granularitas** | 0 — halaman 78 KB tanpa tabel bid/offer maupun broksum |
| **Delay & frekuensi** | n/a |
| **Rate limit / proteksi** | Tidak terlihat |
| **Stabilitas** | HTML biasa |
| **ToS / robots** | `robots.txt`: `Disallow: /testing/` saja — halaman saham boleh diakses; kebetulan datanya memang tidak relevan |

Sampel: `samples/pasardana-stock/`

**Skor 1/5.** Tidak relevan untuk kebutuhan orderbook/broksum.

---

### 2.13 Kandidat lain yang dievaluasi (tanpa sampel, gagal di tahap awal)

| Sumber | Hasil |
|---|---|
| rapidapi.com — "Indonesia Stock Exchange (IDX)" | Marketplace berbayar; butuh subscribe + key. Tidak diprobe lebih jauh. |
| `api.indopremier.com` (dikutip repo pihak ketiga) | **DNS tidak resolve** — klaim di repo tersebut tidak benar saat diuji. |
| `idx.co.id` WebSocket / IDX Data Service | Berlangganan (institutional feed); tidak ada endpoint publik. **Tidak terverifikasi.** |
| `laboon.id` (penyedia di balik api.co.id) | **DNS tidak resolve**. |
| `www.invezto.id` | **DNS tidak resolve**. |
| IDX OrderBook depth (`/primary/OrderBook/...`, `/primary/MarketData/...`) | Semua path → **302** (redirect), bukan data. Tidak ada endpoint depth >1 level yang ditemukan. |
| IDNFinancials broker-summary | `https://www.idnfinancials.com/broker-summary` → **404**. |
| RTI `/broker-summary` | **404**. |

---

## 3. Matriks detail

| Sumber | Level depth | Broksum per saham | Broksum market-wide | Realtime | Auth | Format | Skor |
|---|---|---|---|---|---|---|---|
| IDX GetBrokerSummary | — | ❌ | ✅ harian | ❌ EOD | — | JSON rapi | 4 |
| IDX GetStockSummary | **1** | ❌ | ❌ | ❌ EOD | — | JSON rapi | 3 |
| IDX GetTradingInfoDaily | 1 (0 saat tutup) | ❌ | ❌ | ❌ | — | JSON rapi | 2 |
| idx.id HTML | — | ❌ | ✅ harian | ❌ | — | HTML/JS | 2 |
| api.co.id | ? (multi-level) | ✅ | ✅ | klaim | key | JSON rapi | 3 |
| Stockbit | ? (10 level, klaim) | ✅ | ✅ | klaim | login+PRO | JSON | 2 |
| IPOT | ? | ✅ | ✅ | klaim | login | web | 1 |
| RTI | 10 (klaim, simulasi) | ✅ | ✅ | manual refresh | login | web | 2 |
| TradingView | 0 | ❌ | ❌ | ❌ | — | JSON rapi | 1 |
| BandarMetrics | 0 | gated | gated | widget | partial | HTML | 2 |
| Pasardana | 0 | ❌ | ❌ | ❌ | — | HTML | 1 |

---

## 4. Implikasi untuk proyek `broksum-rs`

1. **Broksum yang bisa dibangun tanpa kredensial** hanya versi **market-wide harian** (IDX 2.1). Untuk broksum **per emiten**, satu-satunya jalur legal-terbuka adalah API berbayar (api.co.id) — bukan scraping broker.
2. **Orderbook publik maksimum 1 level.** Jika kebutuhan produk menuntut kedalaman, itu harus datang dari akun broker pengguna (model "bring your own session", mis. Stockbit/RTI) — bukan dari sumber publik.
3. **Arsitektur cache wajib:** IDX memakai `max-age=300` dan Cloudflare; polling lebih sering dari 5 menit hanya menambah request tanpa data baru. Simpan `date` sebagai kunci.
4. **Cloudflare:** kirim request polos dulu (pada 2026-11-22 berhasil tanpa cookie). Bila 403, ambil `__cf_bm` lewat `GET` homepage biasa lalu retry — jangan pernah mencoba melewati challenge.
5. **Kode broker → nama** bisa diambil dari response broksum itu sendiri (`IDFirm` + `FirmName`), tidak perlu tabel statis.

---

## 5. Batasan pengujian

- Probing dilakukan **di luar jam bursa** (21:51 WIB). Perilaku data **saat sesi berjalan** tidak diuji → semua klaim "intraday/parsial" ditandai tidak terverifikasi.
- Sumber ber-login hanya dibuktikan **dindingnya** (login page / 401), bukan isi datanya.
- Kedalaman orderbook Stockbit/IPOT/RTI/api.co.id adalah **klaim vendor/dokumentasi**, bukan hasil hitung level dari respons nyata.
- Tidak ada bypass autentikasi, CAPTCHA, atau rate limit yang dilakukan.
- Uji ulang dilakukan pada **Minggu 2026-11-22** pukul 01:49 WITA (hari bursa libur); hasil, perubahan, dan bukti ada di [`../status/2026-11-22/REPORT.md`](../status/2026-11-22/REPORT.md).

---

## 6. Pemantauan status (uji ulang)

Skrip uji ulang ada di [`../status/probe_status.sh`](../status/probe_status.sh). Ia mem-probe semua sumber,
menyimpan `request.txt` / `response.headers` / `response.body` per sumber, dan mencetak satu baris status.

```bash
bash status/probe_status.sh 2026-11-25 20261124   # <tanggal-run> <tanggal-sesi-bursa-terakhir>
```

Aturan baca hasil:

| Pola respons | Arti | Tindakan |
|---|---|---|
| `HTTP 200` + `recordsTotal > 0` | Normal, ada data | pakai |
| `HTTP 200` + `recordsTotal: 0` | Tanggal non-bursa / belum terbit | **jangan retry**, bukan error |
| `HTTP 403` + "Just a moment" | Challenge Cloudflare | ambil cookie homepage, retry sekali |
| `HTTP 302` ke `/` (IDX) | Path API salah / endpoint dipindah | cek ulang endpoint |
| `HTTP 401` | Butuh key/token (api.co.id, Stockbit) | tandai gated, jangan bypass |
| `HTTP 5xx` / timeout | Gangguan sementara | backoff |

Riwayat run:

| Run | Waktu (WITA) | Hari | Hasil |
|---|---|---|---|
| #1 | 2026-11-18 20:51 | **Rabu** | katalog awal, 12 sumber |
| #2 | 2026-11-22 01:49 | **Minggu** | 13/14 sumber sama; RTI `robots.txt` 200→404 |

Jarak antar-run: 3 hari 4 jam 58 menit. Run #2 jatuh di **hari libur bursa**, jadi tanggal sesi
yang diuji adalah **Jumat 2026-11-20** (sesi terakhir).
