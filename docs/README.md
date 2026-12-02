# Dokumentasi Proyek `broksum-rs`

Indeks referensi teknis untuk pipeline Data Warehouse mikrostruktur IDX & Web Dashboard OLAP lokal.

| Kategori | Dokumen | Fokus |
|---|---|---|
| **Arsitektur & API** | [`architecture.md`](architecture.md) | Alur `S1–S4`, Star Schema DuckDB, Axum `ServeDir` + lock-retry, SPA SVG kustom, peta modul, cache `cargo.sh` |
| | [`api.md`](api.md) | Kontrak 10 endpoint `GET /api/v1/*`, sentinel `RatioValue`, tagged union 3B/3A, error/503 |
| | [`web/README.md`](../web/README.md) | Prasyarat Node.js, skrip Vite 8/Vitest 5, proxy `/api`, struktur komponen & tema |
| **Operasional** | [`operations.md`](operations.md) | Build, `config.toml`, env rahasia, preflight 2-hit, 5 timer `systemd`, referensi CLI, troubleshooting |
| | [`config/config.example.toml`](../config/config.example.toml) | Templat konfigurasi lengkap |
| **Desain & Data** | [`design.md`](design.md) | Template kesimpulan awam, peta 4 halaman (3B/3A), token OKLCH/Hex, tipografi, edge-case UI |
| | [`prd-pipeline.md`](prd-pipeline.md) | Aturan bisnis pipeline, budget kuota, ETL normalisasi, klasifikasi 5 label, Star Schema |
| | [`data-catalog.md`](data-catalog.md) | Hasil probing `S1–S4`, alasan penolakan sumber lain, matriks respons HTTP & skrip probe |
| **Artefak & Bukti** | [`samples/`](../samples/README.md) · [`status/2026-11-22/REPORT.md`](../status/2026-11-22/REPORT.md) | Sampel mentah & uji ulang status sumber |
| | [`prototype/exports/`](../prototype/exports/) · `docs/report/Laporan.docx` | 5 frame prototipe `1440×900` & laporan akademik |
