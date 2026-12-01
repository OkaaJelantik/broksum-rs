# broksum-rs

`broksum-rs` is a **zero-daemon Rust CLI** that captures Indonesian stock-exchange
market microstructure data into immutable local staging files and loads them into an
**embedded DuckDB data warehouse** with a star schema and anomaly-classification
views. It runs in one of two modes decided by a mandatory 2-hit preflight probe:

- **Opsi 3B — `hybrid_3b`**: IDX public REST (`S3` stock summary, `S4` broker
  summary) **plus** `api.co.id` orderbook (`S1`) and per-symbol broker summary
  (`S2`), enabling intraday bid/offer imbalance vs. broker net-flow analysis
  (`vw_daily_anomaly_3b`: `VALID_ACCUMULATION`, `POTENTIAL_FAKE_BID`,
  `POTENTIAL_FAKE_OFFER`, `INCOMPLETE_DATA`, `NEUTRAL`).
- **Opsi 3A — `fallback_3a`**: API-key tier does not grant the `api.co.id`
  endpoints (`HTTP 401/403`), so `S1`/`S2` capture is skipped with **zero
  `api.co.id` requests** and analysis falls back to pure-IDX correlation
  (`vw_daily_market_3a`) built from `S3` + `S4` only. EOD IDX capture keeps
  working in both modes.

Everything runs as short-lived `oneshot` invocations driven by `systemd --user`
timers — no server, no message broker, no external database daemon. Raw payloads
are written unmodified to `staging/YYYYMMDD/...` before any transformation, so the
warehouse (`warehouse/idx_dw.duckdb`) can be deleted and rebuilt from staging at
any time with zero data loss.

> Design, specs, and the full task breakdown live in
> [`openspec/changes/idx-dw-pipeline/`](openspec/changes/idx-dw-pipeline/).
> Tech stack: [`STACK.md`](STACK.md). Scraping/API catalog: [`catalog.md`](catalog.md).
> Product requirements: [`PRD.md`](PRD.md).

---

## 1. Data sources

| ID | Source | Endpoint | Captured at slot(s) | Staging path |
|----|--------|----------|---------------------|--------------|
| `S1` | `api.co.id` | `/idx/v2/orderbook/{symbol}` | `pre-open`, `mid-day`, `pre-close` | `staging/YYYYMMDD/api_co_id/orderbook_<slot>_<SYMBOL>.json` |
| `S2` | `api.co.id` | `/idx/v2/broker-summary/{symbol}` | `eod-broksum` | `staging/YYYYMMDD/api_co_id/broker_summary_eod_<SYMBOL>.json` |
| `S3` | IDX public REST | `GetStockSummary?date=YYYYMMDD` | `eod-idx` | `staging/YYYYMMDD/idx_public/stock_summary_eod.json` |
| `S4` | IDX public REST | `GetBrokerSummary?length=9999&start=0&date=YYYYMMDD` | `eod-idx` | `staging/YYYYMMDD/idx_public/broker_summary_eod.json` |

In staging paths the intraday slots are written with underscores
(`pre_open`, `mid_day`, `pre_close`), mirroring the on-disk contract.

Each capture also appends a metadata line to `staging/YYYYMMDD/_manifest.jsonl`
(`captured_at_wib`, `source`, `endpoint`, `slot`, `symbol`, `http_status`,
`records_total`, `raw_file`, `raw_volume_unit`).

Hard rules baked into the pipeline (documented here on purpose):

- **No `GetTradingInfoDaily`**, no CAPTCHA/Cloudflare challenge solving, no login
  scraping. IDX is called plain-first; a single `__cf_bm` homepage fetch + one
  retry is allowed **only** on `HTTP 403`, then the job fails loudly.
- **No IDX re-poll inside 300 s** (`cache-control: public, max-age=300`); a fresh
  staged payload for the same endpoint/date is reused instead.
- **`api.co.id` throttling**: ≥ 2 s between requests, bounded exponential backoff
  on `429`/`5xx`, immediate hard-stop on `401`, and a monthly quota ledger at
  `warehouse/quota_state.json` (default cap 450 of the 500-hit Free tier, keyed by
  `YYYY-MM` in WIB).
- **Holiday-safe**: a non-trading date returns `HTTP 200` with `recordsTotal: 0`;
  the job logs the non-trading day and **exits 0** so timers never enter `failed`.

---

## 2. Prerequisites

| Requirement | Why / notes |
|---|---|
| Linux with `systemd` **≥ 235** and a working `systemd --user` session | Timezone-qualified `OnCalendar=` (e.g. `… 08:55:00 Asia/Jakarta`) needs ≥ 235. Check: `systemctl --user show-environment`. |
| Rust toolchain (stable, edition 2021) | Global `cargo` and `rustc` on `PATH` (e.g. via `rustup` or your system package manager). |
| C/C++17 compiler (`g++`/`clang++`) | The `duckdb` crate is built with the `bundled` feature (DuckDB is compiled from C++ inside the build). Expect a slow first build (several minutes) and ~gigabytes of `target/`. |
| `~/.local/bin` on `PATH` (or use an absolute path) | Where the installed binary lives. |
| An `api.co.id` API key (Free tier) | Only needed for `preflight`, and for `S1`/`S2` capture in mode `hybrid_3b`. Mode `fallback_3a` needs none for daily operation. |
| Nothing else | No Postgres, no Airflow, no DuckDB CLI, no daemon. |

---

## 3. Build and install

```bash
cd ~/Projects/broksum-rs

# 1. Offline test suite (no live HTTP: everything runs against wiremock + fixtures)
./scripts/cargo.sh test

# 2. Release build and install the single binary
#    (release compiles DuckDB's C++ once — expect several minutes)
cargo build --release

install -Dm755 target/release/broksum-rs ~/.local/bin/broksum-rs

# 3. Smoke test
broksum-rs --help
broksum-rs --version
```

> **Why `scripts/cargo.sh` and not plain `cargo`?** The `duckdb` crate is built
> with `bundled`, so `libduckdb-sys` compiles DuckDB's C++ sources once *per
> cargo unit hash*. In a fresh checkout `cargo check`, `cargo build --bin` and
> `cargo run` resolve to different hashes than `cargo build --all-targets` /
> `cargo test` and silently trigger a full ~20-minute C++ rebuild every time.
> `scripts/cargo.sh` pins the two cache-warming command forms, serializes
> concurrent runs with `flock`, defaults to `CARGO_BUILD_JOBS=1` (parallel
> linkers have been OOM-killed on this box), and refuses the cache-busting
> invocations. It also builds `target/debug/broksum-rs`, which you can execute
> directly instead of `cargo run`.

Runtime directories are created lazily by the CLI, but for a clean install:

```bash
mkdir -p ~/.config/broksum-rs ~/.local/bin
mkdir -p staging warehouse   # relative to the WorkingDirectory of the systemd unit
```

> **Working directory matters.** `config.toml` defaults are repo-relative
> (`staging/`, `warehouse/`), so every invocation runs with
> `WorkingDirectory=%h/Projects/broksum-rs` (the systemd template unit's default).
> If you keep the checkout elsewhere or prefer `~/.local/share/broksum-rs`, either
> add a drop-in (`systemctl --user edit broksum-capture@.service`) or set absolute
> `staging_dir`/`db` paths in `config.toml`.

---

## 4. Configuration

### 4.1 `config.toml` (non-secret)

Configuration is resolved in this order (first hit wins):

1. `$BROKSUM_CONFIG` — explicit path; setting it to an unreadable path is an error;
2. `config/config.toml` — **where your real config goes** (gitignored);
3. `config/config.example.toml` — the tracked template, used as-is if you never copy it;
4. built-in defaults, with a warning.

```bash
cp config/config.example.toml config/config.toml   # gitignored
$EDITOR config/config.toml

# …or keep it outside the repo and point the CLI at it:
export BROKSUM_CONFIG="$HOME/.config/broksum-rs/config.toml"
```

The template (see [`config/config.example.toml`](config/config.example.toml)) documents
every key: the 15-stock cross-sector `watchlist`, `monthly_quota_limit` (`450` of
the Free tier's 500), `mode` (`unverified` until the preflight flips it to
`hybrid_3b` or `fallback_3a`), `staging_dir` (`staging`), `warehouse_dir`
(`warehouse`), `db_path` (`warehouse/idx_dw.duckdb`), the `api.co.id`/IDX base
URLs, `request_delay_ms` (`2500`, i.e. 2.5 s between `api.co.id` calls) and
`idx_cache_secs` (`300`).

Relative paths resolve against the **process working directory** — this is exactly
why the systemd unit pins `WorkingDirectory=` to the repo root. Watchlist sizing
follows from the quota: each symbol costs up to 4 hits per trading day (3× `S1`
intraday + 1× `S2` EOD), so 15 symbols ≈ 300 hits/month over 20 trading days,
comfortably under the 450 cap.

### 4.2 Secrets — env files, never committed

API keys are read **only** from the process environment: `DEV_API_KEY` for
`--env dev`, `PROD_API_KEY` for `--env prod`. They are never read from TOML or from
a file by the CLI itself, and a missing or empty key fails fast **before any HTTP
request**.

Interactive use — a repo-root `.env` (gitignored), as documented in the template:

```bash
cp config/broksum.env.example .env && chmod 600 .env
$EDITOR .env                       # DEV_API_KEY=..., PROD_API_KEY=...
set -a; . ./.env; set +a           # export the keys into the shell
```

`systemd` use — `EnvironmentFile=` with the same `KEY=VALUE` format:

```bash
mkdir -p ~/.config/broksum-rs
install -m600 config/broksum.env.example ~/.config/broksum-rs/prod.env
$EDITOR ~/.config/broksum-rs/prod.env     # fill PROD_API_KEY=...
chmod 600 ~/.config/broksum-rs/prod.env
```

| File | Keys | Used by |
|---|---|---|
| `.env` (repo root, gitignored) | `DEV_API_KEY`, `PROD_API_KEY` | interactive runs after `set -a; . ./.env; set +a` |
| `~/.config/broksum-rs/prod.env` (chmod 600) | `PROD_API_KEY` | the systemd units (`EnvironmentFile=` + `--env prod`) |

`DEV_API_KEY` is for the preflight gate and development; `PROD_API_KEY` is what
the timers use. Never cross them — the CLI reads only the variable matching
`--env`, so a wrong `--env` fails instead of silently spending prod quota.

**Never commit secrets.** `.gitignore` already excludes `.env`, `*.env`
(while keeping `*.env.example`), `config/config.toml`, `staging/`, `warehouse/`, and
`target/`. Do not paste a key into a ticket, a unit file, a
`README`, or shell history; the CLI keeps keys in a redacted wrapper type so
logs/errors can never print them.

WIB is used everywhere internally: `Asia/Jakarta` (UTC+07:00, no DST). All
`--date YYYYMMDD` values and all captured timestamps are WIB.

---

## 5. Mandatory preflight gate (2 hits maximum)

Run this **once** before enabling the timers, and again only after an explicit
decision to re-verify the account tier. It is the only place that decides between
Opsi 3B and Opsi 3A.

```bash
set -a; . ./.env; set +a          # DEV_API_KEY / PROD_API_KEY
broksum-rs preflight --env dev --save-fixtures
```

What it does: sends **exactly two** requests (`S1` orderbook + `S2` broker summary
for one symbol, default `BBCA`), logs HTTP status + WIB timestamp + observed
orderbook depth levels, persists the verdict as the active mode in
`warehouse/pipeline_state.json` (`hybrid_3b` / `fallback_3a`), and — with
`--save-fixtures` — persists the raw responses into `tests/fixtures/`.

Decision table:

| Preflight result | `warehouse/pipeline_state.json` | What to do next |
|---|---|---|
| Both `HTTP 200` with valid JSON | `hybrid_3b` | `--save-fixtures` output is now the reference: reconcile the `S1`/`S2` field mappings in `sql/12_etl_api_orderbook.sql` and `sql/13_etl_api_broksum.sql` against the real fixtures, then `cargo test`. Enable all five timers. |
| `HTTP 401` or `HTTP 403` | `fallback_3a` | Do nothing else. Enable all five timers: intraday/EOD-broksum slots become clean no-ops (zero `api.co.id` requests, exit 0), `eod-idx` keeps capturing `S3`+`S4`, `analyze` uses the 3A view. |
| `HTTP 5xx` / timeout / network error | **unchanged** | The gate fails with a non-zero exit and does **not** mutate the mode. Do not re-run in a loop: inspect `journalctl`/stderr, check the key and network, and retry later. Every attempt consumes quota. |
| `recordsTotal: 0` on a weekday | Treat as non-trading/unpublished | Not a tier verdict and not a failure — re-run on the next trading day. |

Budget discipline: the Free tier allows 500 hits/month; the ledger
(`warehouse/quota_state.json`, keyed by `YYYY-MM` in WIB) enforces the configured
cap (default 450) **before** dispatching, and the preflight consumes 2 hits.
Never automate repeated preflight runs.

---

## 6. Daily operations

### 6.1 Slots (WIB, Mon–Fri)

| Slot (`--slot`) | WIB | Sources | Timer | Notes |
|---|---|---|---|---|
| `pre-open` | 08:55 | `S1` | `broksum-pre-open.timer` | watchlist orderbook before the open |
| `mid-day` | 12:00 | `S1` | `broksum-mid-day.timer` | midday snapshot |
| `pre-close` | 15:55 | `S1` | `broksum-pre-close.timer` | third snapshot; completes the 3B snapshot set |
| `eod-broksum` | 16:30 | `S2` | `broksum-eod-broksum.timer` | after the 16:00 close |
| `eod-idx` | 21:55 | `S3` + `S4` | `broksum-eod-idx.timer` | runs in both modes; outside the IDX 300 s cache window |

Slots are scheduled Monday–Friday with an explicit `Asia/Jakarta` timezone. Timers
are **not** persistent: a missed slot is never replayed later (a stale intraday
snapshot is useless, and replaying EOD hours late is wrong). Weekday national
holidays are safe by construction: `S3`/`S4` return `recordsTotal: 0`, the job
records the non-trading day and exits 0. In `fallback_3a` mode the `S1`/`S2` slots
(08:55, 12:00, 15:55, 16:30) make **zero** `api.co.id` requests, log the skip and
exit 0 — so a whole week of healthy `inactive` units in `fallback_3a` is normal,
not a bug.

### 6.2 Manual commands

```bash
set -a; . ./.env; set +a          # DEV_API_KEY / PROD_API_KEY

# capture one slot for today (WIB), then immediately run the ETL
broksum-rs capture --slot eod-idx --and-load

# capture a specific date
broksum-rs capture --slot eod-idx --date 20261121 --env prod --and-load

# ETL only (idempotent; re-running never duplicates rows)
broksum-rs load --date 20261121
broksum-rs load --staging-dir /path/to/staging --db /path/to/idx_dw.duckdb

# analyse (mode auto follows the preflight decision)
broksum-rs analyze
broksum-rs analyze --date 20261121 --mode 3b --format json
```

Backfill the whole warehouse from immutable staging at any time:

```bash
for d in staging/*/; do broksum-rs load --date "$(basename "$d")" || exit 1; done
```

### 6.3 Logs

Journal only (no log files): every unit logs under
`SyslogIdentifier=broksum-rs-%i`.

```bash
systemctl --user list-timers 'broksum-*'            # next/last elapse per timer
journalctl --user -u broksum-capture@eod-idx.service -n 200 --no-pager
journalctl --user -u 'broksum-capture@*.service' --since today
journalctl --user -u broksum-capture@eod-broksum.service --since '1 week ago'
systemctl --user status broksum-capture@eod-idx.service
```

A unit in `failed` state always means a real error (unexpected HTTP status, path
error, unwritable staging, bad slot name) — holidays and `fallback_3a` skips exit
0. Clear it after fixing the cause: `systemctl --user reset-failed broksum-capture@eod-idx.service`.

---

## 7. Scheduling with `systemd --user`

The units live in [`deploy/systemd/`](deploy/systemd/): one template oneshot
service plus five weekday timers.

```
deploy/systemd/
├── broksum-capture@.service   # Type=oneshot; %i = slot name
├── broksum-pre-open.timer     # Mon-Fri 08:55:00 Asia/Jakarta → broksum-capture@pre-open.service
├── broksum-mid-day.timer      # Mon-Fri 12:00:00 Asia/Jakarta → broksum-capture@mid-day.service
├── broksum-pre-close.timer    # Mon-Fri 15:55:00 Asia/Jakarta → broksum-capture@pre-close.service
├── broksum-eod-broksum.timer  # Mon-Fri 16:30:00 Asia/Jakarta → broksum-capture@eod-broksum.service
└── broksum-eod-idx.timer      # Mon-Fri 21:55:00 Asia/Jakarta → broksum-capture@eod-idx.service
```

Each timer fires `broksum-capture@<slot>.service`, which runs:

```
%h/.local/bin/broksum-rs capture --slot %i --env prod --and-load
```

with `EnvironmentFile=%h/.config/broksum-rs/prod.env`,
`WorkingDirectory=%h/Projects/broksum-rs`, `Type=oneshot`, `Restart=no`,
`TimeoutStartSec=300`, and stdout/stderr to the journal. Instance names (`%i`) are
exactly the CLI slot values — a typo fails the unit instead of silently capturing
the wrong slot.

### 7.1 Enable

```bash
install -m644 deploy/systemd/*.service deploy/systemd/*.timer ~/.config/systemd/user/
systemctl --user daemon-reload

# verify scheduling correctness before enabling
systemd-analyze calendar 'Mon-Fri *-*-* 08:55:00 Asia/Jakarta'
systemd-analyze verify ~/.config/systemd/user/broksum-capture@.service

systemctl --user enable --now \
  broksum-pre-open.timer broksum-mid-day.timer broksum-pre-close.timer \
  broksum-eod-broksum.timer broksum-eod-idx.timer

systemctl --user list-timers 'broksum-*'
```

Run one slot by hand (identical code path to the timer, useful before the first
scheduled fire):

```bash
systemctl --user start broksum-capture@eod-idx.service
systemctl --user status broksum-capture@eod-idx.service
```

Make timers survive logout/reboot of a headless box (optional):

```bash
sudo loginctl enable-linger "$USER"
```

### 7.2 Disable / rollback

```bash
# stop scheduling immediately
systemctl --user disable --now \
  broksum-pre-open.timer broksum-mid-day.timer broksum-pre-close.timer \
  broksum-eod-broksum.timer broksum-eod-idx.timer
systemctl --user daemon-reload
```

Rollback is lossless because `staging/` holds the untouched raw responses and the
ETL is idempotent:

```bash
# rebuild the warehouse from staged JSON (quota ledger is preserved)
rm -f warehouse/idx_dw.duckdb
for d in staging/*/; do broksum-rs load --date "$(basename "$d")" || exit 1; done
broksum-rs analyze --date 20261121

# full reset of the derived state (also drops the preflight verdict + quota ledger)
rm -rf warehouse/            # idx_dw.duckdb + pipeline_state.json + quota_state.json
```

> `warehouse/` also holds `pipeline_state.json` (the persisted preflight verdict)
> and `quota_state.json` (the monthly `api.co.id` hit ledger). Deleting them means
> the mode reverts to the `mode` value in `config.toml` (`unverified` by default)
> and the hit counter restarts — do that only deliberately (a new month after a
> manual reconciliation), never as part of a routine rebuild, and **never** just to
> fix a mode: re-running the preflight costs 2 real hits. For a normal rebuild
> delete only `warehouse/idx_dw.duckdb`. Never delete `staging/`: it is the only
> copy of the raw data.

---

## 8. CLI reference

Frozen contract from
[`openspec/changes/idx-dw-pipeline/design.md`](openspec/changes/idx-dw-pipeline/design.md)
and [`src/main.rs`](src/main.rs). Values and defaults below match
`broksum-rs --help` / `broksum-rs <cmd> --help` exactly.

```text
Usage: broksum-rs <COMMAND>
```

Global flags: `-h, --help` (print help), `-V, --version` (print version). Clap also
provides `broksum-rs help [COMMAND]` as an equivalent of `<COMMAND> --help`.

### 8.1 `broksum-rs preflight`

Run the mandatory 2-hit `api.co.id` verification gate (`S1` + `S2`) and persist the
resulting mode.

| Flag | Value | Default | Description |
|---|---|---|---|
| `--env <ENV>` | `dev`, `prod` | `dev` | Credential environment to use |
| `--symbol <SYMBOL>` | string | `BBCA` | Symbol used for the two probes |
| `--save-fixtures` | flag | off | Persist the probe responses into `tests/fixtures/` |

```text
Usage: broksum-rs preflight [OPTIONS]
```

### 8.2 `broksum-rs capture`

Capture raw JSON for one market slot into `staging/`.

| Flag | Value | Default | Description |
|---|---|---|---|
| `--slot <SLOT>` | `pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx` | **required** | Market slot to capture |
| `--date <DATE>` | `YYYYMMDD` | today in `Asia/Jakarta` | Trading date |
| `--env <ENV>` | `dev`, `prod` | `dev` | Credential environment to use |
| `--and-load` | flag | off | Immediately run the warehouse ETL after a successful capture |

```text
Usage: broksum-rs capture [OPTIONS] --slot <SLOT>
```

### 8.3 `broksum-rs load`

Run idempotent embedded DuckDB ETL from `staging/` into the warehouse.

| Flag | Value | Default | Description |
|---|---|---|---|
| `--date <DATE>` | `YYYYMMDD` | today in `Asia/Jakarta` | Trading date |
| `--staging-dir <STAGING_DIR>` | path | config value (`staging/`) | Staging root directory override |
| `--db <DB>` | path | config value (`warehouse/idx_dw.duckdb`) | DuckDB database path override |

```text
Usage: broksum-rs load [OPTIONS]
```

### 8.4 `broksum-rs analyze`

Run the analytical classification view and print the result.

| Flag | Value | Default | Description |
|---|---|---|---|
| `--mode <MODE>` | `auto`, `3b`, `3a` | `auto` | Analytics mode; `auto` follows the persisted preflight verdict (`warehouse/pipeline_state.json`) |
| `--date <DATE>` | `YYYYMMDD` | today in `Asia/Jakarta` | Trading date |
| `--format <FORMAT>` | `table`, `json` | `table` | Output format |

```text
Usage: broksum-rs analyze [OPTIONS]
```

`--mode 3b` selects `vw_daily_anomaly_3b` (requires `S1`/`S2` data); `--mode 3a`
selects `vw_daily_market_3a` (works with `S3`+`S4` only).

---

## 9. Troubleshooting

| Symptom | Cause / fix |
|---|---|
| Unit failed with `EnvironmentFile … No such file or directory` | `~/.config/broksum-rs/prod.env` missing or not `chmod 600`; install it (section 4.2). |
| Unit failed with `Command … broksum-rs is not executable` | Binary not installed at `~/.local/bin/broksum-rs`; `install -Dm755 target/release/broksum-rs ~/.local/bin/broksum-rs`, or add a `WorkingDirectory`/`ExecStart` drop-in. |
| Unit failed with `invalid value '<x>' for '--slot …'` | The timer's `Unit=` uses a slot name that is not one of the five accepted values (`pre-open`, `mid-day`, `pre-close`, `eod-broksum`, `eod-idx`). |
| IDX `HTTP 403` / "Just a moment" | Cloudflare. The client does one `__cf_bm` homepage fetch + one retry, then exits non-zero; do not add a challenge solver or a retry loop, just wait for the next slot. |
| IDX `HTTP 302` | Endpoint path changed; the job fails non-zero on purpose and never stages HTML as JSON. Check `catalog.md`. |
| `api.co.id` `HTTP 401` | Key missing/invalid for that tier; hard-stop by design. Re-run preflight once (`--env dev`) and expect `fallback_3a`; intraday timers then no-op cleanly. |
| `recordsTotal: 0` on `eod-idx` | Non-trading day / not yet published; exit 0 is correct, no action. |
| `Blocking waiting for file lock on build directory` | Another `cargo` is building (DuckDB C++ is slow). Wait — never kill it. |
| Timer did not fire | `systemctl --user list-timers 'broksum-*'`; check the user session is alive and that `OnCalendar` normalized to `Mon..Fri … Asia/Jakarta` (`systemd-analyze calendar`). |
| Quota exhausted | Inspect `warehouse/quota_state.json`. Do not raise the cap — it protects the 500/month tier. Backfill from `staging/` instead of re-capturing. |

---

## 10. Repository layout

```
broksum-rs/
├── config/            # config.example.toml + broksum.env.example (templates only; real files untracked)
├── deploy/systemd/    # zero-daemon oneshot service + five weekday WIB timers
├── openspec/          # proposal, specs, design, tasks for the change
├── scripts/           # cargo.sh (cache-safe cargo wrapper)
├── sql/               # 00_schema, 10/11 IDX ETL, 12/13 api.co.id ETL, 20/21 analytics views
├── src/               # main.rs (CLI), config, preflight, staging, http/, capture, warehouse, analytics
├── tests/             # fixtures/ + offline integration tests (wiremock, DuckDB)
├── staging/           # runtime raw JSON (gitignored, immutable, never delete)
└── warehouse/         # runtime idx_dw.duckdb + pipeline_state.json + quota_state.json (gitignored, rebuildable)
```
