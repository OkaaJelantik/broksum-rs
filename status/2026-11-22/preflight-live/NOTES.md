# Live 2-hit preflight — 2026-11-22 07:37 WIB

**Command:** `broksum-rs preflight --env dev --save-fixtures` (symbol BBCA)
**Hits burned:** 2 (quota ledger `2026-11`: 2) — no further live calls made.
**HTTP result:** S1 `200`, S2 `200` → code verdict `hybrid_3b`.

## Finding: HTTP 200 but payload is a generic demo stub, not market microstructure

Both probes returned the **byte-identical** body:

```json
{"is_success": true, "message": "Success",
 "data": {"symbol": "BBCA", "price": 9800, "change": 50,
          "change_percent": 0.51, "volume": 12345600}}
```

Missing versus the documented/expected schema (`design.md` Decision 4, `catalog.md` §2.5):

| Expected | S1 orderbook | S2 broker summary |
|---|---|---|
| `data.bids[] / data.offers[]` depth levels | absent (depth = 0) | n/a |
| `data.as_of` / `data.stale_seconds` | absent | absent |
| `data.brokers[]` per-stock rows | n/a | absent |
| `price/change/volume` quote stub | present (not an orderbook) | present (not a broksum) |

`price: 9800`, `volume: 12345600` are placeholder-shaped values, and the two
* different endpoints returning identical bodies indicates a sandbox/demo
response rather than the required endpoints being served on this plan.

## Impact (proven offline, see below)

`sql/12_etl_api_orderbook.sql` / `sql/13_etl_api_broksum.sql` cannot derive
orderbook levels or broker rows from this payload, so a `hybrid_3b` deployment
would insert **zero** S1/S2 fact rows and every 3B classification would degrade
to `INCOMPLETE_DATA`. Option 3A (Pure IDX S3+S4) remains fully functional.

## Decision

The Free-tier response is functionally equivalent to "endpoints not served"
(the documented 3A fallback condition), despite the HTTP 200 status. The
preflight `200+valid JSON -> hybrid_3b` rule is too weak: it must also require
*usable microstructure* (orderbook levels for S1, broker rows for S2).

Operating mode must therefore be `fallback_3a` until the plan/endpoints serve
real microstructure (re-run `preflight` then; it costs 2 hits).

## Operator decision (2026-11-22)

Verdict kept **inconclusive**: the persisted pipeline state was reverted to
`unverified` (no spec/code change). The operator will first verify whether this
`api.co.id` plan/key is a sandbox/free-tier credential that does not serve
`/idx/v2/orderbook` and `/idx/v2/broker-summary` with real microstructure, or
whether a plan upgrade / key rotation is required. After that, re-run:

```bash
broksum-rs preflight --env dev --save-fixtures   # costs exactly 2 hits
```

If the endpoints then return real microstructure, reconcile
`sql/12_etl_api_orderbook.sql` / `sql/13_etl_api_broksum.sql` against the new
live fixtures and re-run `./scripts/cargo.sh test`.

Quota ledger keeps the 2 burned hits (`warehouse/quota_state.json`, month
`2026-11`: 2) — that is real usage and was not rolled back.
