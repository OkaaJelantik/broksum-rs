# Katalog Sumber Data Orderbook & Broker Summary (IDX)

Referensi teknis hasil probing (2026-11-18 21:51 WIB & uji ulang hari libur 2026-11-22) memakai `curl` + Lightpanda, tanpa bypass auth/CAPTCHA, jeda 1–2s. Bukti mentah: [`../samples/`](../samples/README.md) · uji ulang: [`../status/2026-11-22/REPORT.md`](../status/2026-11-22/REPORT.md).

**Kesimpulan inti:** Tidak ada sumber publik tanpa kredensial yang menyediakan orderbook >1 level atau broksum per emiten. Publik resmi IDX hanya menyediakan **best bid/offer 1 level** (`S3`) dan **broksum harian market-wide** (`S4`). Depth multi-level + broksum per saham wajib lewat API berkuota (`api.co.id`, `S1`/`S2`).

---

## 1. Sumber Aktif (`S1–S4`)

| ID | Sumber & Endpoint | Data & Granularitas | Auth & Proteksi | Perilaku & Catatan Teknis |
|---|---|---|---|---|
| **S1** | `api.co.id` · `GET https://use.api.co.id/idx/v2/orderbook/{symbol}` | Orderbook multi-level per emiten (terverifikasi 48 level saat preflight) | Wajib `x-api-co-id` atau `Authorization: Bearer` (tanpa key → `401`). Free: 500 hit/bln, 30 req/mnt; Starter: 10k hit, 60 req/mnt. | Envelope JSON `is_success`/`data`/`meta`. Endpoint terkait (tidak dipakai MVP): `/order-queue/{symbol}`, `/broker-distribution/{symbol}`, `/running-trade/{symbol}`. |
| **S2** | `api.co.id` · `GET https://use.api.co.id/idx/v2/broker-summary/{symbol}` | Broksum EOD per emiten | Sama dengan S1. | Mengembalikan list broker (`broker_code`, `side`, `net_value`, `net_volume`, `net_lot`, `avg_price`, `frequency`). |
| **S3** | IDX · `GET https://www.idx.co.id/primary/TradingSummary/GetStockSummary?date=YYYYMMDD` | 1-level best bid/offer + OHLC + `ForeignBuy`/`ForeignSell` + `NonRegular*` + `ListedShares`/`TradebleShares` (typo hulu). **945 emiten/hari**, EOD (±628 KB). | Tanpa login. Cloudflare tidak konsisten (kadang `403` tanpa cookie). `cache-control: public, max-age=300`. `robots.txt` → 404. | Tersedia hari sama pasca-tutup (terbukti 21:51 WIB). 31 field JSON rapi. |
| **S4** | IDX · `GET https://www.idx.co.id/primary/TradingSummary/GetBrokerSummary?length=9999&start=0&date=YYYYMMDD` | Broksum harian **market-wide** (~88 broker). Parameter `code=` **diabaikan** (respons identik byte-per-byte). | Sama dengan S3. 6 burst req → semua `200` (`cf-cache-status: HIT` mulai req ke-2). | 8 field (`No, IDBrokerSummary, Date, IDFirm, FirmName, Volume, Value, Frequency`) + `draw/recordsTotal/recordsFiltered`. Master `Dim_Broker` diekstrak langsung dari sini. |

**Bentuk payload minimal IDX:**
- S3: `{"recordsTotal":945,"data":[{"StockCode":"AADI","Date":"2026-11-17T00:00:00","Close":10175.0,"Bid":10175.0,"BidVolume":108300.0,"Offer":10200.0,"OfferVolume":24400.0,"ForeignBuy":2094700.0,"ForeignSell":1972200.0}]}`
- S4: `{"recordsTotal":88,"data":[{"IDFirm":"AD","FirmName":"Sukadana Prima Sekuritas","Volume":74317800.0,"Value":4702760100.0,"Frequency":138.0}]}`
- Hari libur / tanggal masa depan (S3 & S4): `HTTP 200` dengan `{"recordsTotal":0,"data":[]}` (**bukan error, dilarang retry**).

---

## 2. Sumber Ditolak / Tidak Digunakan

| Sumber | Skor | Alasan Penolakan |
|---|---|---|
| IDX `GetTradingInfoDaily?code=` | 2 | `BestBidPrice/Volume` & `BestOfferPrice/Volume` **bernilai `0.0`** setelah sesi tutup. |
| `idx.id` Broker Summary (HTML) | 2 | Mirror Nuxt SSR (161 KB); tabel kosong di HTML awal, data tetap via XHR ke S4. |
| Stockbit (`exodus.stockbit.com`) | 2 | Login wajib (`401 UNAUTHORIZED`), broksum khusus **PRO**, `robots.txt` restriktif. |
| RTI (`rti.co.id`, `vtrade.rti.co.id`) | 2 | Klien berlangganan/simulasi (refresh manual), tanpa REST publik; `robots.txt` tidak stabil (`Disallow: /` → 404). |
| BandarMetrics | 2 | Market overview pakai widget TradingView; broksum berbayar, `robots.txt` melarang `/api`. |
| TradingView Scanner | 1 | `bid`/`ask` selalu `null` (0 depth), tanpa broksum, **ToS melarang eksplisit scraping**. |
| IPOT / IndoPremier | 1 | Jalur lama `brokerSummary.php` mati (`301` ke root); `api.indopremier.com` DNS tidak resolve. |
| Ajaib Terminal | 1 | `terminal.ajaib.co.id` DNS tidak resolve; seluruh data di balik login. |
| Pasardana | 1 | Tidak menyediakan orderbook maupun broksum. |
| Kandidat lain (gagal awal) | — | IDX `/primary/OrderBook/*` & `/MarketData/*` (`302`), IDNFinancials `/broker-summary` (`404`), RTI `/broker-summary` (`404`), `laboon.id`/`invezto.id` (DNS gagal), RapidAPI/IDX Data Service (berbayar/institusional). |

---

## 3. Aturan Implementasi & Monitoring Status

- **Cloudflare IDX:** Kirim request polos terlebih dahulu; hanya saat `HTTP 403` ("Just a moment"), `GET` homepage `idx.co.id` untuk cookie `__cf_bm` lalu retry **1×**. Jangan bypass challenge.
- **Cache IDX:** Hormati `max-age=300` (jangan poll <5 menit); simpan payload mentah per `date` di `staging/`.
- **Uji ulang berkala:** `bash status/probe_status.sh <run-date> <last-trading-date>` (lihat [`../status/probe_status.sh`](../status/probe_status.sh)).

| Pola Respons | Arti | Tindakan Klien |
|---|---|---|
| `200` + `recordsTotal > 0` | Normal | Simpan & lanjut ETL |
| `200` + `recordsTotal: 0` | Non-bursa / belum terbit | Catat `IsTradingDay=false`, **exit 0 tanpa retry** |
| `403` + "Just a moment" | Cloudflare | Ambil `__cf_bm` dari homepage, retry 1× |
| `302` ke `/` (IDX) | Endpoint berubah | Fail jelas, audit ulang path |
| `401` (`api.co.id`) | Key/kuota/paket ditolak | Hard-stop, jangan bypass |
| `429` / `5xx` / timeout | Gangguan sementara | Exponential backoff terbatas |
