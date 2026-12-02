# Panduan Operasional & Referensi CLI (BroksumID / `broksum-rs`)

Referensi operasional untuk capture pipeline, ETL DuckDB, server web lokal, dan penjadwalan `systemd --user`.

---

## 1. Prasyarat & Build

- **Runtime/Build:** Linux + `systemd` ≥235 (`OnCalendar=` `Asia/Jakarta`), Rust stable (edition 2021) + compiler C++17 (`duckdb` bundled), Node.js `20.19+` / `22.12+` (Vite 8), API key `api.co.id` (opsional untuk `fallback_3a`/demo).
- **Working directory:** Path default (`staging/`, `warehouse/`, `./web/dist`) relatif terhadap CWD — jalankan dari root repo atau atur path absolut di `config.toml`.

```bash
./scripts/dev.sh check                                 # Rust test + Vitest + tsc/vite build
./scripts/cargo.sh build --release --all-targets       # Build release (opsional untuk systemd)
install -Dm755 target/release/broksum-rs ~/.local/bin/broksum-rs
./scripts/up [--demo] [--release]                      # Backend API + Vite HMR (localhost:5173)
./scripts/dev.sh demo [--release]                      # Mode 1 port demo offline (127.0.0.1:8080)
```

---

## 2. Konfigurasi, Staging & Env Rahasia

- **Resolusi `config.toml`:** `$BROKSUM_CONFIG` (fail jika tak terbaca) → `config/config.toml` → [`config/config.example.toml`](../config/config.example.toml) → default binary.
- **Kunci utama:** `watchlist` (15 emiten), `monthly_quota_limit` (`450` vs Free `500`), `mode` (`unverified`), `staging_dir`, `warehouse_dir`, `db_path`, `request_delay_ms` (`2500`), `idx_cache_secs` (`300`), `[web]` (`host = "127.0.0.1"`, `port = 8080`, `static_dir = "./web/dist"`).
- **Path Staging (`staging/YYYYMMDD/` + `_manifest.jsonl`):**
  - `S1`: `api_co_id/orderbook_<pre_open|mid_day|pre_close>_<SYMBOL>.json`
  - `S2`: `api_co_id/broker_summary_eod_<SYMBOL>.json`
  - `S3`/`S4`: `idx_public/stock_summary_eod.json` · `idx_public/broker_summary_eod.json`
- **Secret env (`DEV_API_KEY` / `PROD_API_KEY`):** Dibaca hanya dari env process (0 secret di repo):
  ```bash
  cp config/broksum.env.example config/broksum.env && chmod 600 config/broksum.env
  set -a && source config/broksum.env && set +a
  # Untuk systemd --user:
  install -Dm600 config/broksum.env.example ~/.config/broksum-rs/prod.env
  ```

---

## 3. Preflight (Maks 2 Hit) & Penjadwalan `systemd --user`

Jalankan sekali sebelum mengaktifkan timer untuk menetapkan mode di `warehouse/pipeline_state.json`:
```bash
broksum-rs preflight --env dev --save-fixtures
```
- `200` + JSON valid → `hybrid_3b` (verifikasi mapping `sql/12` & `sql/13` lalu `./scripts/cargo.sh test`).
- `401`/`403` → `fallback_3a` (slot S1/S2 skip dengan 0 request; hanya `eod-idx` aktif).
- `5xx`/timeout → exit non-zero tanpa mengubah mode.

### Jadwal 5 Slot (Senin–Jumat, WIB) & Unit [`deploy/systemd/`](../deploy/systemd/)
| Slot (`--slot`) | WIB | Sumber | Timer |
|---|---|---|---|
| `pre-open` · `mid-day` · `pre-close` | `08:55` · `12:00` · `15:55` | `S1` | `broksum-{pre-open,mid-day,pre-close}.timer` |
| `eod-broksum` | `16:30` | `S2` | `broksum-eod-broksum.timer` |
| `eod-idx` | `21:55` | `S3` + `S4` | `broksum-eod-idx.timer` |

```bash
install -m644 deploy/systemd/*.service deploy/systemd/*.timer ~/.config/systemd/user/
systemctl --user daemon-reload
systemd-analyze verify ~/.config/systemd/user/broksum-capture@.service
systemctl --user enable --now broksum-{pre-open,mid-day,pre-close,eod-broksum,eod-idx}.timer
# Manual run / log / disable:
systemctl --user start broksum-capture@eod-idx.service
journalctl --user -u broksum-capture@eod-idx.service -n 100 --no-pager
systemctl --user disable --now broksum-{pre-open,mid-day,pre-close,eod-broksum,eod-idx}.timer
```

### Rebuild Warehouse Lossless dari Staging
```bash
rm -f warehouse/idx_dw.duckdb   # jangan hapus pipeline_state.json / quota_state.json
for d in staging/*/; do broksum-rs load --date "$(basename "$d")" || exit 1; done
```

---

## 4. Referensi CLI (`src/main.rs`)

| Subcommand | Flags & Default |
|---|---|
| `preflight` | `--env <dev\|prod>` (`dev`), `--symbol <SYM>` (`BBCA`), `--save-fixtures` |
| `capture` | `--slot <pre-open\|mid-day\|pre-close\|eod-broksum\|eod-idx>` (**wajib**), `--date <YYYYMMDD>` (hari ini WIB), `--env <dev\|prod>` (`dev`), `--and-load` |
| `load` | `--date <YYYYMMDD>` (hari ini WIB), `--staging-dir <DIR>`, `--db <DB>` |
| `analyze` | `--mode <auto\|3b\|3a>` (`auto`), `--date <YYYYMMDD>` (hari ini WIB), `--format <table\|json>` (`table`) |
| `serve` | `--host` (`127.0.0.1`), `--port` (`8080`), `--mode <auto\|3b\|3a>` (`auto`), `--db`, `--warehouse-dir`, `--staging-dir`, `--static-dir` (`./web/dist`) |
| `seed-demo` | `--out-dir <DIR>` (`demo_data`; menolak path `warehouse`/`staging` produksi) |

---

## 5. Troubleshooting

| Gejala | Penyebab & Solusi |
|---|---|
| `EnvironmentFile … No such file` | `~/.config/broksum-rs/prod.env` belum ada atau izin bukan `chmod 600`. |
| IDX `403` / "Just a moment" | Cloudflare; klien hanya 1× fetch `__cf_bm` + 1× retry, tunggu slot berikutnya. |
| IDX `302` | Endpoint berubah; audit ulang di [`data-catalog.md`](data-catalog.md). |
| `api.co.id` `401` | Key salah / paket berubah; jalankan `preflight --env dev` sekali untuk fallback 3A. |
| `recordsTotal: 0` (`eod-idx`) | Hari libur / data belum terbit; exit 0 adalah perilaku normal. |
| SPA kosong di `localhost:8080` | Build SPA (`npm --prefix web run build`) atau pakai `./scripts/up` (`localhost:5173`). |
| `Blocking waiting for file lock` | Proses `cargo` lain sedang compile DuckDB C++ — tunggu selesai. |
