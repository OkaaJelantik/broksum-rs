# Dokumentasi Proyek `broksum-rs`

Indeks dokumentasi utama untuk Data Warehouse mikrostruktur IDX & Web Dashboard OLAP lokal.

---

## Arsitektur & Kontrak API
- [**Arsitektur Sistem & Tech Stack**](architecture.md) — Alur data `S1–S4`, Star Schema DuckDB, backend `broksum-rs serve`, frontend SPA SVG kustom, konkurensi DuckDB, dan peta modul.
- [**Kontrak REST API (`/api/v1/*`)**](api.md) — Spesifikasi 10 endpoint *read-only*, parameter query, representasi sentinel `RatioValue`, *tagged union* 3B/3A, dan penanganan lock/error.
- [**Dokumentasi Frontend (`web/README.md`)**](../web/README.md) — Prasyarat Node.js, skrip Vite/Vitest, proxy `/api`, struktur komponen hasil modularisasi, dan sistem tema Light/Dark.

## Operasional & Pengembangan
- [**Panduan Operasional & Referensi CLI**](operations.md) — Instalasi, konfigurasi `config.toml` (termasuk blok `[web]`), env rahasia, gerbang preflight, jadwal 5 slot `systemd --user`, dan seluruh flag 6 subcommand CLI.
- [**Konfigurasi Contoh (`config/config.example.toml`)**](../config/config.example.toml) — Templat konfigurasi lengkap.

## Desain Produk & Data
- [**Desain Produk & Sistem Visual Web Dashboard**](design.md) — Prinsip produk, kamus domain, peta 4 halaman MVP, template kalimat awam deterministik, sistem warna semantik, tipografi, dan tangkapan layar prototipe.
- [**PRD Pipeline Data Warehouse Inti**](prd-pipeline.md) — Dokumen kebutuhan asli untuk *data capture*, kuota, aturan bisnis, dan model Star Schema.
- [**Katalog Sumber Data IDX**](data-catalog.md) — Skor dan catatan hasil probing 12 sumber data bursa.

## Bukti Riset, Prototipe & Laporan
- [**Bukti Probing Mentah (`samples/`)**](../samples/README.md) — Sampel request/response hasil probing awal.
- [**Verifikasi Status Sumber (`status/2026-11-22/REPORT.md`)**](../status/2026-11-22/REPORT.md) — Laporan verifikasi ulang sumber & hari non-bursa.
- [**Ekspor Prototipe UI (`prototype/exports/`)**](../prototype/exports/) — 5 frame visual desktop (`1440×900`) untuk 4 halaman + state `fallback_3a`.
- **Laporan Akademik (`docs/report/Laporan.docx`)** — Dokumen laporan tugas kuliah beserta aset grafiknya.
