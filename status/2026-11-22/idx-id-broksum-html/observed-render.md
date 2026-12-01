# Render 2026-11-22 02:0x WITA — Lightpanda (selector: table)

URL: `https://idx.id/en/market-data/trading-summary/broker-summary`

Tabel **dirender klien** (body HTML awal kosong), dan menampilkan **sesi terakhir
tanpa parameter tanggal**:

| # | Code | Name | Volume | Value | Frequency |
|---|---|---|---|---|---|
| 1 | AD | Sukadana Prima Sekuritas | 79,531,500 | 2,555,854,200 | 22 |
| 2 | AF | Harita Kencana Sekuritas | 3,160,800 | 1,281,641,500 | 162 |
| 3 | AG | Kiwoom Sekuritas Indonesia | 390,496,800 | 69,305,681,700 | 7,446 |

Angka baris 1 identik dengan `idx-broksum-sesi` (date=20261120) → halaman ini
memakai API `GetBrokerSummary` yang sama dan default ke sesi terakhir.
