# Panduan Operasional Pipeline & Referensi CLI (`broksum-rs`)

Dokumen ini berisi panduan operasional lengkap untuk menjalankan pipeline capture, ETL DuckDB, analisis CLI, server web lokal, dan penjadwalan `systemd --user`.

---

## 1. Sumber Data & Aturan Operasional

| ID | Sumber | Endpoint | Slot Capture | Path Staging |
|---|---|---|---|---|
| `S1` | `api.co.id` | `/idx/v2/orderbook/{symbol}` | `pre-open`, `mid-day`, `pre-close` | `staging/YYYYMMDD/api_co_id/orderbook_<slot>_<SYMBOL>.json` |
| `S2` | `api.co.id` | `/idx/v2/broker-summary/{symbol}` | `eod-broksum` | `staging/YYYYMMDD/api_co_id/broker_summary_eod_<SYMBOL>.json` |
| `S3` | IDX publik | `GetStockSummary?date=YYYYMMDD` | `eod-idx` | `staging/YYYYMMDD/idx_public/stock_summary_eod.json` |
| `S4` | IDX publik | `GetBrokerSummary?length=9999&start=0&date=YYYYMMDD` | `eod-idx` | `staging/YYYYMMDD/idx_public/broker_summary_eod.json` |

Pada path staging, slot intraday ditulis dengan garis bawah (`pre_open`, `mid_day`, `pre_close`). Setiap capture juga menambahkan satu baris metadata ke `staging/YYYYMMDD/_manifest.jsonl`.

Aturan baku yang tertanam di kode:
- **Tanpa `GetTradingInfoDaily`**, tanpa pemecah CAPTCHA/Cloudflare, tanpa scraping login. IDX dipanggil tanpa cookie terlebih dahulu; fetch halaman utama `__cf_bm` + 1× retry hanya dilakukan pada `HTTP 403`.
- **Tanpa re-poll IDX di bawah 300 detik** (`cache-control: public, max-age=300`); payload staging yang masih segar dipakai ulang.
- **Throttling `api.co.id`:** jeda ≥ 2 detik antar request (`request_delay_ms = 2500`), *exponential backoff* terbatas pada `429`/`5xx`, *hard-stop* pada `401`, serta ledger kuota bulanan di `warehouse/quota_state.json` (cap default `450` dari batas Free tier `500`, dikelompokkan per `YYYY-MM` WIB).
- **Aman terhadap hari libur:** tanggal non-bursa mengembalikan `HTTP 200` dengan `recordsTotal: 0`; job mencatat hari libur dan **keluar dengan status 0**.

---

## 2. Prasyarat & Instalasi

| Kebutuhan | Catatan |
|---|---|
| Linux + `systemd` ≥ 235 (`systemd --user`) | Dibutuhkan untuk `OnCalendar=` berzona waktu `Asia/Jakarta` (opsional jika hanya menjalankan CLI/demo manual). |
| Rust toolchain (stable, edition 2021) + compiler C/C++17 | Crate `duckdb` dikompilasi dari sumber C++ (`bundled`). |
| Node.js `20.19+` / `22.12+` + npm (untuk Web Dashboard) | Dibutuhkan untuk membangun SPA Vite 8 di `web/` (`npm --prefix web run build`). |
| API key `api.co.id` (Free tier) | Hanya dibutuhkan untuk `preflight` dan mode `hybrid_3b`. Mode demo offline (`seed-demo`) dan `fallback_3a` harian tidak membutuhkan key. |

```bash
# 1. Jalankan seluruh test offline (Rust + Frontend + build SPA)
./scripts/dev.sh check

# 2. Build rilis dan pasang binary tunggal (opsional untuk systemd)
cargo build --release
install -Dm755 target/release/broksum-rs ~/.local/bin/broksum-rs

# 3. Smoke test CLI
broksum-rs --help
broksum-rs --version
```

> **Catatan Working Directory:** Path default di `config.toml` bersifat relatif terhadap direktori kerja (`staging/`, `warehouse/`, `./web/dist`). Jalankan perintah dari root repositori atau atur path absolut di `config.toml`.

---

## 3. Konfigurasi (`config.toml` & Env Rahasia)

### 3.1. Urutan Resolusi `config.toml`
1. `$BROKSUM_CONFIG` (gagal bila diset tetapi file tidak terbaca);
2. `config/config.toml` (konfigurasi lokal Anda, di-gitignore);
3. `config/config.example.toml` (templat terlacak di git);
4. Nilai bawaan di dalam binary (dengan peringatan log).

```bash
cp config/config.example.toml config/config.toml
```

Kunci utama di [`config/config.example.toml`](../config/config.example.toml):
- `watchlist`: 15 emiten lintas sektor (`15 × 4 hit/hari × 5 hari = 300 hit/minggu`).
- `monthly_quota_limit`: batas bulanan (`450`), `mode`: default `unverified` sebelum `preflight`.
- `staging_dir`, `warehouse_dir`, `db_path`, `api_co_id_base_url`, `idx_base_url`, `request_delay_ms`, `idx_cache_secs`.
- `[web]`: `host = "127.0.0.1"`, `port = 8080`, `static_dir = "./web/dist"` (bisa ditimpa oleh flag `--host`, `--port`, `--static-dir` pada `broksum-rs serve`).

### 3.2. Rahasia (Environment Variables)
API key dibaca **hanya** dari environment process: `DEV_API_KEY` (`--env dev`) dan `PROD_API_KEY` (`--env prod`).

```bash
cp config/broksum.env.example .env && chmod 600 .env
# Isi DEV_API_KEY=... dan PROD_API_KEY=... lalu muat ke shell:
set -a; . ./.env; set +a
```

Untuk `systemd --user`:
```bash
mkdir -p ~/.config/broksum-rs
install -m600 config/broksum.env.example ~/.config/broksum-rs/prod.env
# Isi PROD_API_KEY=... di ~/.config/broksum-rs/prod.env
```

---

## 4. Gerbang Preflight Wajib (Maksimum 2 Hit)

Jalankan **satu kali** sebelum mengaktifkan timer otomatis untuk menentukan apakah akun `api.co.id` mendukung `hybrid_3b` atau jatuh ke `fallback_3a`:

```bash
set -a; . ./.env; set +a
broksum-rs preflight --env dev --save-fixtures
```

| Hasil Preflight | `warehouse/pipeline_state.json` | Tindakan Lanjutan |
|---|---|---|
| Keduanya `HTTP 200` + JSON valid | `hybrid_3b` | Pastikan mapping `sql/12` & `sql/13` cocok dengan fixture yang tersimpan, jalankan `./scripts/cargo.sh test`, lalu aktifkan timer. |
| `HTTP 401` atau `HTTP 403` | `fallback_3a` | Aktifkan timer: slot `S1`/`S2` otomatis keluar 0 tanpa request `api.co.id`, `eod-idx` tetap berjalan, dan `analyze`/`serve` memakai view 3A. |
| `HTTP 5xx` / timeout | **tidak berubah** | Keluar non-zero tanpa mengubah mode. Periksa koneksi/key sebelum mencoba lagi. |

---

## 5. Operasi Harian & Penjadwalan `systemd --user`

### 5.1. Jadwal 5 Slot (WIB, Senin–Jumat)

| Slot (`--slot`) | WIB | Sumber | Timer `systemd` |
|---|---|---|---|
| `pre-open` | 08:55 | `S1` | `broksum-pre-open.timer` |
| `mid-day` | 12:00 | `S1` | `broksum-mid-day.timer` |
| `pre-close` | 15:55 | `S1` | `broksum-pre-close.timer` |
| `eod-broksum` | 16:30 | `S2` | `broksum-eod-broksum.timer` |
| `eod-idx` | 21:55 | `S3` + `S4` | `broksum-eod-idx.timer` |

Unit tersedia di [`deploy/systemd/`](../deploy/systemd/):

```bash
install -m644 deploy/systemd/*.service deploy/systemd/*.timer ~/.config/systemd/user/
systemctl --user daemon-reload
systemd-analyze verify ~/.config/systemd/user/broksum-capture@.service

systemctl --user enable --now \
  broksum-pre-open.timer broksum-mid-day.timer broksum-pre-close.timer \
  broksum-eod-broksum.timer broksum-eod-idx.timer
```

Menjalankan satu slot manual atau menonaktifkan timer:
```bash
systemctl --user start broksum-capture@eod-idx.service
journalctl --user -u broksum-capture@eod-idx.service -n 100 --no-pager

# Nonaktifkan seluruh timer
systemctl --user disable --now \
  broksum-pre-open.timer broksum-mid-day.timer broksum-pre-close.timer \
  broksum-eod-broksum.timer broksum-eod-idx.timer
```

### 5.2. Rebuild Warehouse dari Staging (Lossless)
```bash
rm -f warehouse/idx_dw.duckdb
for d in staging/*/; do broksum-rs load --date "$(basename "$d")" || exit 1; done
broksum-rs analyze --date 20261121
```
*(Jangan hapus `warehouse/pipeline_state.json` atau `warehouse/quota_state.json` saat rebuild normal agar keputusan preflight & catatan kuota bulanan tetap terjaga.)*

---

## 6. Referensi Lengkap CLI (`broksum-rs`)

Kontrak sesuai [`src/main.rs`](../src/main.rs) (`broksum-rs --help`).

### 6.1. `broksum-rs preflight`
| Flag | Nilai | Default | Keterangan |
|---|---|---|---|
| `--env <ENV>` | `dev`, `prod` | `dev` | Lingkungan kredensial |
| `--symbol <SYMBOL>` | string | `BBCA` | Emiten uji probe |
| `--save-fixtures` | flag | off | Simpan respons probe ke `tests/fixtures/` |

### 6.2. `broksum-rs capture`
| Flag | Nilai | Default | Keterangan |
|---|---|---|---|
| `--slot <SLOT>` | `pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx` | **wajib** | Slot pasar |
| `--date <DATE>` | `YYYYMMDD` | hari ini (WIB) | Tanggal bursa |
| `--env <ENV>` | `dev`, `prod` | `dev` | Lingkungan kredensial |
| `--and-load` | flag | off | Langsung jalankan ETL setelah capture |

### 6.3. `broksum-rs load`
| Flag | Nilai | Default | Keterangan |
|---|---|---|---|
| `--date <DATE>` | `YYYYMMDD` | hari ini (WIB) | Tanggal bursa |
| `--staging-dir <DIR>` | path | `staging_dir` dari config | Override folder staging |
| `--db <DB>` | path | `db_path` dari config | Override file DuckDB |

### 6.4. `broksum-rs analyze`
| Flag | Nilai | Default | Keterangan |
|---|---|---|---|
| `--mode <MODE>` | `auto`, `3b`, `3a` | `auto` | Mengikuti `pipeline_state.json` saat `auto` |
| `--date <DATE>` | `YYYYMMDD` | hari ini (WIB) | Tanggal bursa |
| `--format <FORMAT>` | `table`, `json` | `table` | Format keluaran |

### 6.5. `broksum-rs serve`
| Flag | Nilai | Default | Keterangan |
|---|---|---|---|
| `--host <HOST>` | IP/host | `[web].host` (`127.0.0.1`) | Alamat bind HTTP |
| `--port <PORT>` | u16 | `[web].port` (`8080`) | Port HTTP |
| `--mode <MODE>` | `auto`, `3b`, `3a` | `auto` | Override mode analitik API |
| `--db <DB>` | path | `db_path` dari config | Override file DuckDB |
| `--warehouse-dir <DIR>` | path | `warehouse_dir` dari config | Override lokasi `pipeline_state.json` & `quota_state.json` |
| `--staging-dir <DIR>` | path | `staging_dir` dari config | Override lokasi `_manifest.jsonl` |
| `--static-dir <DIR>` | path | `[web].static_dir` (`./web/dist`) | Folder aset statis SPA |

### 6.6. `broksum-rs seed-demo`
| Flag | Nilai | Default | Keterangan |
|---|---|---|---|
| `--out-dir <DIR>` | path | `demo_data` | Folder tujuan bundle demo offline (menolak `warehouse`/`staging` produksi) |

---

## 7. Troubleshooting

| Gejala | Penyebab & Solusi |
|---|---|
| `EnvironmentFile … No such file or directory` | `~/.config/broksum-rs/prod.env` belum dibuat atau izin bukan `chmod 600`. |
| IDX `HTTP 403` / "Just a moment" | Blokade Cloudflare; klien hanya melakukan 1× fetch `__cf_bm` + 1× retry, tunggu slot berikutnya. |
| IDX `HTTP 302` | Path endpoint berubah; cek [`data-catalog.md`](data-catalog.md). |
| `api.co.id` `HTTP 401` | API key salah atau paket berubah; jalankan `preflight --env dev` sekali untuk beralih ke `fallback_3a`. |
| `recordsTotal: 0` pada `eod-idx` | Hari libur bursa atau data belum terbit; keluar 0 adalah perilaku normal. |
| Static SPA belum dibangun saat membuka `localhost:8080` | Jalankan `npm --prefix web run build` atau gunakan `./scripts/up` untuk mode dev Vite HMR (`localhost:5173`). |
| `Blocking waiting for file lock on build directory` | Proses `cargo` lain sedang mengompilasi DuckDB C++ — tunggu hingga selesai. |
