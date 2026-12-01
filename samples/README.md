# samples/ — bukti mentah hasil probing

Setiap folder = satu probe. Isinya:

| File | Arti |
|---|---|
| `request.txt` | metode, URL asli, header penting, status respons, waktu capture, catatan Auth |
| `response.headers` | header HTTP mentah (untuk membaca `cf-cache-status`, `Location`, dll.) |
| `response.body` | body apa adanya (tidak dimodifikasi, tidak di-prettify) |
| `observed-render.md` | (khusus halaman ber-JS) hasil render Lightpanda, karena body HTML tidak memuat isi final |

Semua capture: **2026-11-18, 20:51–21:05 WITA**. Tidak ada kredensial yang dipakai atau tersimpan.

| Folder | Membuktikan |
|---|---|
| `idx-broksum-json/` | IDX broker summary JSON, 200, 88 record, sesi 2026-11-17 |
| `idx-broksum-today/` | Data sesi 2026-11-18 **sudah tersedia hari itu** (21:51 WIB) → EOD T+0 |
| `idx-broksum-code-filter/` | Parameter `code=BBCA` **diabaikan** — kedua respons identik byte-per-byte (sha256 sama) → broksum IDX market-wide, bukan per saham |
| `idx-stocksummary-json/` | 945 emiten + `Bid/BidVolume/Offer/OfferVolume` → orderbook 1 level |
| `idx-stocksummary-today/` | Sesi 2026-11-18: BBCA bid 5725 / offer 5750 → 1 level tersedia EOD |
| `idx-tradinginfodaily/` | `BestBidPrice: 0.0` setelah sesi tutup → endpoint ini tidak berguna untuk orderbook EOD |
| `idx-robots/` | `https://www.idx.co.id/robots.txt` → **404** (tidak ada file robots) |
| `idx-nocookie-behaviour/` | Tanpa cookie: **403** "Just a moment..." (20:54), lalu **200** (21:00) → proteksi Cloudflare tidak konsisten |
| `idx-burst-6req/` | 6 request beruntun → semua **200**, tanpa 429, `cf-cache-status: HIT` |
| `idx-id-robots/` | `https://idx.id/robots.txt` → **404** |
| `idx-id-broksum-html/` | Mirror HTML `idx.id` (Nuxt SSR, 161 KB); tabel kosong di HTML awal → dirender klien |
| `api-co-id-orderbook/` | `401 API key required in x-api-co-id header` → komersial, butuh key |
| `stockbit-orderbook-page/` | Halaman orderbook jatuh ke form login (lihat `observed-render.md`) |
| `stockbit-exodus/` | API internal tanpa token → `401 {"error_type":"UNAUTHORIZED"}` |
| `stockbit-pro-evidence/` | Kutipan halaman bantuan resmi: broksum "hanya tersedia untuk User Stockbit PRO" |
| `stockbit-robots/` | robots.txt restriktif (`/charting/`, `/build/`, `/company/indexes/`, …) |
| `ipot-web-broksum/` | URL lama setelah `-L` → berakhir di homepage (5.574 byte) |
| `ipot-web-broksum-301/` | Bukti tanpa `-L`: **301** `Location: https://www.indopremier.com` → jalur publik mati |
| `rti-co-id/` | Situs RTI hanya halaman marketing; tidak ada endpoint data publik |
| `ajaib-home/` | Situs utama 200 (marketing); `terminal.ajaib.co.id` tidak resolve |
| `tradingview-scanner/` | Scanner publik berhasil, tetapi `bid` & `ask` = `null` → tidak ada depth |
| `bandarmetrics-market/` | Market overview publik, data dari widget TradingView |
| `bandarmetrics-robots/` | `Disallow: /api` `/export` `/app` `/embed` `/s/` |
| `pasardana-stock/` | Halaman saham Pasardana tanpa orderbook/broksum |
| `rti-robots/` | `Disallow: /` → RTI melarang seluruh situs di-crawl |
| `ajaib-robots/` | `Allow: /` kecuali `/forex`, `/indeks`, `/komoditas`, `/cdn-cgi/` |
| `ipot-robots/` | **404** (nginx) — tidak ada aturan crawl eksplisit |
| `api-co-id-robots/` | Hanya boilerplate *content signals* (search/ai-input/ai-train), tanpa `Disallow` |
| `tradingview-tos/` | Kutipan ToS: larangan eksplisit robot/scraper/crawler |
