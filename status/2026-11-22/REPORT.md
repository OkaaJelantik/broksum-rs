# Laporan Status Katalog — 2026-11-22

**Waktu uji:** 2026-11-22, 01:49–02:05 WITA — **Minggu** dini hari (00:49–01:05 WIB). Hari bursa libur.
**Run sebelumnya:** 2026-11-18, 20:51 WITA — **Rabu** (jarak 3 hari 4 jam 58 menit).
**Sesi bursa terakhir:** Jumat **2026-11-20** (Sabtu 21 & Minggu 22 libur, Senin 23 belum terjadi).
**Metode:** `bash status/probe_status.sh` (curl mentah, cookie jar baru) + Lightpanda untuk dua halaman ber-JS.
**Rate:** jeda 1,5 s antar request, total 19 request.

Ringkasan: **13 dari 14 sumber berperilaku persis seperti katalog**; 1 sumber berubah
(RTI `robots.txt`), dan 2 perilaku baru berhasil didokumentasikan (akses IDX tanpa
cookie, respons tanggal non-bursa).

---

## 1. Hasil per sumber

| Sumber | Ekspektasi (katalog 2026-11-18) | Hasil 2026-11-22 | Status |
|---|---|---|---|
| IDX `GetBrokerSummary` | 200 dengan cookie, 403 tanpa cookie | **200 tanpa cookie sama sekali**, 88 record untuk 2026-11-20 | ✅ lebih longgar |
| IDX broksum — tanggal non-bursa | belum diuji | 2026-11-21 (Sab) & 2026-11-23 (Sen, masa depan) → **200 + `recordsTotal: 0`** | ℹ️ baru |
| IDX `GetStockSummary` | 200, 945 emiten | 200, 945 emiten; BBCA bid 5.550 / offer 5.575 | ✅ |
| IDX `GetTradingInfoDaily` | `BestBidPrice: 0` di luar sesi | `BestBidPrice: 0`, `BestOfferPrice: 5.600` | ✅ sama |
| IDX `robots.txt` | 404 | 404 | ✅ |
| idx.id Broker Summary (HTML) | tabel dirender klien | render sukses, menampilkan **sesi terakhir** (AD 79.531.500 / 2.555.854.200 / 22 — identik API) | ✅ + detail baru |
| api.co.id `/orderbook` | 401 tanpa key | 401, pesan identik | ✅ |
| Stockbit orderbook | dinding login | dinding login (render ulang) | ✅ |
| Stockbit API internal | 401 | 401 `UNAUTHORIZED` | ✅ |
| IPOT jalur publik lama | 301 → root | 301 → `https://www.indopremier.com` | ✅ tetap mati |
| RTI situs | 200 | 200 (46.214 B) | ✅ |
| **RTI `robots.txt`** | **200 + `Disallow: /`** | **404** (halaman 404 Apache, 776 B) | ⚠️ **berubah** |
| Ajaib | 200 | 200 | ✅ |
| TradingView scanner | `bid`/`ask` = null | `null` (BBCA 5.550, BBRI 3.080) | ✅ |
| BandarMetrics | 200 | 200 (54.154 B) | ✅ |
| Pasardana | 200 | 200 | ✅ |

Latensi semua endpoint IDX: **0,18–0,46 s**. Tidak ada 429 pada seluruh run.

---

## 2. Temuan yang mengubah/menambah katalog

### 2.1 IDX kini bisa diakses tanpa cookie
Pada 2026-11-18, request tanpa cookie `__cf_bm` sempat **403** ("Just a moment...").
Hari ini request **pertama, tanpa cookie jar, langsung 200** dengan JSON valid.
Kesimpulan operasional: jangan anggap cookie wajib — **kirim request dulu**, dan baru
ambil cookie homepage + retry bila benar-benar kena 403. Naikkan juga kewaspadaan:
proteksi ini bisa muncul-tenggelap, jadi retry dengan backoff lebih penting daripada
manajemen cookie.

### 2.2 Tanggal non-bursa / masa depan → HTTP 200 + array kosong
```
20261121 (Sabtu)      -> {"draw":0,"recordsTotal":0,"recordsFiltered":0,"data":[]}
20261123 (Senin, future)-> {"draw":0,"recordsTotal":0,"recordsFiltered":0,"data":[]}
```
Implikasi untuk capture: **`recordsTotal: 0` bukan error** — jangan retry, jangan
anggap sumber mati. Bedakan "kosong" (200 + data `[]`) dari "diblokir" (403/302) dan
dari "error" (5xx). Ini penting karena akhir pekan akan selalu kosong.

### 2.3 idx.id default ke sesi terakhir
Halaman HTML `idx.id/.../broker-summary` tanpa parameter tanggal menampilkan sesi
terakhir. Cocok sebagai cek cepat "apakah data Jumat sudah terbit" tanpa memilih tanggal.

### 2.4 RTI `robots.txt` hilang (200 → 404)
Masih server Apache yang sama, tetapi `robots.txt` yang pada 11-18 berisi
`User-agent: *` / `Disallow: /` sekarang **404**. Dua kemungkinan: file dihapus, atau
konfigurasi vhost berubah. Apa pun sebabnya, **kebijakan crawl RTI tidak stabil** →
jangan jadikan dasar keputusan hukum; perlakukan RTI sebagai tertutup (data tetap di
balik akun berlangganan).

---

## 3. Yang masih belum terverifikasi

- **Perilaku intraday** (sesi berjalan) — pengujian tetap dilakukan di luar jam bursa.
  Belum diketahui apakah broksum harian terisi parsial saat sesi berlangsung.
- **Isi data sumber ber-login** — api.co.id (butuh key), Stockbit (login + PRO),
  IPOT/Ajaib/RTI (akun). Hanya dindingnya yang dibuktikan.
- **Kedalaman orderbook** Stockbit/RTI/api.co.id — masih klaim vendor.
- **Lightpanda** tersedia lagi hari ini, tetapi render hanya dipakai untuk dua halaman
  (Stockbit, idx.id); halaman lain diverifikasi lewat HTTP saja.

---

## 4. Cara mengulang

```bash
bash status/probe_status.sh 2026-11-25 20261124   # <tanggal-run> <tanggal-sesi-terakhir>
```

Skrip menulis bukti ke `status/<tanggal-run>/<slug>/{request.txt,response.headers,response.body}`
dan mencetak satu baris status per sumber. Set `D` (argumen ke-2) ke sesi bursa terakhir
supaya perbandingan antar-hari tetap apple-to-apple.
