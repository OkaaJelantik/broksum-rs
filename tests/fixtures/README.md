# `tests/fixtures/` — offline payload fixtures

Every test in this repository is **offline**. Nothing in here may be fetched at
test time; HTTP behaviour is simulated with `wiremock` and these files are the
only payload sources. Do not add a fixture that was captured without the user's
explicit approval of the 2-hit live preflight (see `AGENTS.md` §4).

## Verified IDX Public REST payloads (`S3` / `S4`)

| File | Source | Notes |
|---|---|---|
| `idx_stock_summary_eod.json` | `samples/idx-stocksummary-json/response.body` | `GetStockSummary` (`S3`), `recordsTotal: 945`. Fields include the upstream typo `TradebleShares` (missing `a`), `NonRegularVolume` odd lots (e.g. `828767.0`), all volume/value fields are `f64` in **shares**. |
| `idx_broker_summary_eod.json` | `samples/idx-broksum-json/response.body` | `GetBrokerSummary` (`S4`), `recordsTotal: 88`. Rows: `No`, `IDBrokerSummary`, `Date`, `IDFirm`, `FirmName`, `Volume`, `Value`, `Frequency`. |
| `idx_broker_summary_holiday.json` | `status/2026-11-22/idx-broksum-20261121-sabtu/response.body` | Saturday (2026-11-21) non-trading day: `{"draw":0,"recordsTotal":0,"recordsFiltered":0,"data":[]}` — HTTP 200, zero retries. |
| `idx_stock_summary_holiday.json` | same empty envelope | `recordsTotal: 0` empty envelope for the `S3` holiday branch. |

## `api.co.id` payloads

| File | Status | Notes |
|---|---|---|
| `api_co_id_401_response.json` | **VERIFIED** | `samples/api-co-id-orderbook/response.body` — real 401 envelope: `{"is_success":false,"message":"API key required in x-api-co-id header or 'Authorization: Bearer' header"}`. |
| `api_co_id_orderbook_response.json` | **PROVISIONAL** | `S1` success mock: `{"is_success":true,"data":{...},"meta":{...}}`, `data.symbol="BBCA"`, `data.as_of="2026-11-20T07:42:11Z"`, `data.stale_seconds="3"`, `data.volume_unit="shares"`, 5 `bids` + 5 `offers` levels of `{"price":<f64>,"volume":<f64>}`. |
| `api_co_id_broksum_response.json` | **PROVISIONAL** | `S2` success mock: same envelope, `data.brokers` = 6 rows of `{id_firm, firm_name, buy_volume, buy_value, buy_avg_price, sell_volume, sell_value, sell_avg_price, net_volume}` plus `symbol`/`as_of`/`volume_unit`. |

> **PROVISIONAL warning (`S1`/`S2`).** `docs/data-catalog.md` and `openspec/changes/archive/2026-11-22-idx-dw-pipeline/design.md` Decision 4
> mark the `api.co.id` **success** payload shape as unverified: exact JSON paths,
> orderbook depth level count, and whether volumes are shares or lots are unknown.
> These two mocks follow the documented envelope only (`is_success` / `data` /
> `meta`, plus the documented `as_of` / `stale_seconds` fields). They MUST be
> reconciled against `tests/fixtures/api_co_id_orderbook_live.json` and
> `tests/fixtures/api_co_id_broksum_live.json` after the orchestrator's live
> 2-hit preflight (`broksum-rs preflight --env dev --save-fixtures`), and then
> `sql/12_etl_api_orderbook.sql` / `sql/13_etl_api_broksum.sql` must be re-verified.
> The 401 envelope above is verified and does not need reconciliation.

## Live preflight outputs (not committed until a live run happens)

`broksum-rs preflight --save-fixtures` writes into this directory (or into
`$BROKSUM_FIXTURES_DIR` when set):

- `api_co_id_orderbook_live.json` — raw `S1` body (only when both probes are `200`/valid JSON)
- `api_co_id_broksum_live.json` — raw `S2` body (only when both probes are `200`/valid JSON)
- `preflight_audit_live.json` — audit record: HTTP statuses, WIB timestamps,
  observed depth levels, decision (`hybrid_3b` / `fallback_3a`)

## ✅ Live preflight result (2026-11-22 — two runs, 4 hits burned)

Two live 2-hit preflight runs were made against `api.co.id` on 2026-11-22
(quota ledger `2026-11`: 2 + 2 = 4 hits; no further live calls are permitted).

| Run (WIB) | Outcome |
|---|---|
| 07:37 | **HTTP 200 on both probes, but a byte-identical generic demo stub** — `{"is_success":true,"data":{"symbol":"BBCA","price":9800,"change":50,"change_percent":0.51,"volume":12345600}}`. No `bids`/`offers` depth and no `brokers` rows, so the verdict stayed inconclusive. Evidence: `status/2026-11-22/preflight-live/NOTES.md`. |
| 07:43 (**decisive**) | **HTTP 200 on both probes with real microstructure** ⇒ verdict `hybrid_3b`. The bodies below were saved by this run and are now committed as read-only evidence. |

| File | Bytes | Contents |
|---|---|---|
| `api_co_id_orderbook_live.json` | 5763 | `S1` `/idx/v2/orderbook/BBCA`: **48** depth levels (`data.data.bids` 17 + `data.data.asks` 48) of `{price, lot, frequency, change_pct}`; `lot` is already lots; `data.meta.as_of = 2026-11-22T07:43:04.306357+07:00`. |
| `api_co_id_broksum_live.json` | 11187 | `S2` `/idx/v2/broker-summary/BBCA`: **68** long-form rows in `data.data[]` (50 `BUY` / 18 `SELL`) of `{broker_code, investor_group, side, net_value, net_volume, net_lot, avg_price, frequency}`; `data.symbol = "BBCA"`, `data.date = "2026-11-20"` (session date). |
| `preflight_audit_live.json` | – | audit record of the decisive run: statuses `[200, 200]`, `orderbook_depth_levels: 48`, decision `hybrid_3b`. |

**Mappings reconciled (2026-11-22).** `sql/12_etl_api_orderbook.sql` and
`sql/13_etl_api_broksum.sql` now read the verified schema **first**
(`data.data.bids` / `data.data.asks`, `data.data[]`, `lot` / `net_lot` as lots,
`data.meta.as_of` with its `+07:00` offset) and keep the earlier provisional
mocks loadable through a documented fallback only. `tests/integration_dw.rs`
covers both the real bodies (48 S1 rows, 68 S2 rows) and the old mocks, so the
provisional files above remain valid offline test inputs — no longer a contract.

Authoritative verified schema and sample values:
`status/2026-11-22/preflight-live-real/NOTES.md`.

The earlier demo-stub key is kept in the history above on purpose: it explains
why the first verdict was inconclusive, and it is **not** a valid contract — a
generic `{price, change, volume}` quote body is never market microstructure.

## Helpers

`tests/common/mod.rs` exposes `fixture_json(name) -> serde_json::Value`,
`fixture_text(name) -> String`, `fixture_path(name)` and `fixture_names()`.
`tests/fixture_tests.rs` asserts every `*.json` file in this directory parses.
