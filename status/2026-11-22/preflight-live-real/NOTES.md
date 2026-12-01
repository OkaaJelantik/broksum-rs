# Live 2-hit preflight — DECISIVE run (2026-11-22 07:43 WIB)

**Command:** `broksum-rs preflight --env dev --save-fixtures` (symbol BBCA)
**Hits burned in this run:** 2 (quota ledger `2026-11`: 4 total — 2 for the
earlier demo-stub key, 2 for this one)
**HTTP result:** S1 `200`, S2 `200` → code verdict `hybrid_3b` (Option 3B).
**Decisive difference from the earlier run:** real microstructure, not a stub.

| Probe | Bytes | Depth levels | Meaning |
|---|---|---|---|
| S1 `/idx/v2/orderbook/BBCA` | 5763 | **48** | 17 bid levels + 48 ask levels |
| S2 `/idx/v2/broker-summary/BBCA` | 11187 | – | 68 per-broker rows (50 BUY / 18 SELL) |

## Verified schema (now binding for sql/12 + sql/13)

### S1 orderbook — `GET /idx/v2/orderbook/{symbol}`
```jsonc
{"is_success": true, "message": "...",
 "data": {
   "message": "Successfully retrieved orderbook",
   "data": {
     "symbol": "BBCA", "last": 5550.0,
     "bids": [{"price": 5575.0, "lot": 30641, "frequency": 123, "change_pct": -1.33}, ...],  // 17 levels
     "asks": [{"price": 5600.0, "lot": 1735,  "frequency": 23,  "change_pct": -0.88}, ...],  // 48 levels
     "total_bid": {...}, "total_offer": {...}, "bid_percent": 36.5,
     "by_board": [...], "auction": {...}, "has_active_corp_action": false
   },
   "meta": {"count": 1, "cursor": null, "as_of": "2026-11-22T07:43:04.306357+07:00"}
 }}
```
* Prices/volumes live at `data.data.bids|asks`, **not** `data.bids`.
* Volume field is `lot` — **already in lots**, no ÷100 conversion.
* `as_of` is ISO-8601 **with a `+07:00` offset** (WIB), not `Z`; convert to the
  same instant in Asia/Jakarta and do **not** add 7 hours again.
* `asks` depth > `bids` depth (48 vs 17) → level rows must be padded.

### S2 per-stock broker summary — `GET /idx/v2/broker-summary/{symbol}`
```jsonc
{"is_success": true, "message": "...",
 "data": {
   "message": "Successfully retrieved 68 broker(s)",
   "data": [                                        // 68 rows, one per broker
     {"broker_code": "AZ", "investor_group": "Local", "side": "BUY",
      "net_value": 45290477500.0, "net_volume": 8109700, "net_lot": 81097,
      "avg_price": 5584.915622978773, "frequency": 1175},
     {"broker_code": "KZ", "investor_group": "Foreign", "side": "SELL",
      "net_value": -142056967500.0, "net_volume": -25472000, "net_lot": -254720,
      "avg_price": 5577.090562986422, "frequency": 1862}
   ],
   "symbol": "BBCA", "date": "2026-11-20",
   "meta": {"count": 68, "cursor": null, "as_of": "2026-11-20T00:00:00+07:00"}
 }}
```
* Rows are long-form per `(broker_code, side)`; each broker appears exactly once
  with the side of its net activity (50 BUY / 18 SELL here).
* `net_lot` is in **lots** (signed; SELL is negative) and equals
  `net_volume / 100` exactly. Use `net_lot`; do not re-derive with integer math.
* S2 carries **no firm name** — only `broker_code`; `Dim_Broker.FirmName` stays
  NULL for codes first seen via S2 and must never be nulled once S4 has supplied
  a name.
* `data.date` is the **session date** (2026-11-20, the last trading day), while
  the preflight ran on 2026-11-22 (weekend). Fact keys remain the run date by
  design; noted as an operational nuance, not changed here.

## Decision

`hybrid_3b` is now functional and validated: real orderbook depth and per-stock
broker rows are available, so `sql/12_etl_api_orderbook.sql` and
`sql/13_etl_api_broksum.sql` were reconciled to the schema above and the test
suite re-run.
