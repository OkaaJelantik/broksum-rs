# data-capture Specification

## Purpose
Captures raw market microstructure data from `api.co.id` (`S1`, `S2`) and IDX Public REST endpoints (`S3`, `S4`) with source-specific resilience rules and persists unmodified JSON payloads to a decoupled local staging layer.

## Requirements

### Requirement: Multi-source slot-based capture
The system SHALL support capturing raw JSON payloads for four verified/planned sources—`S1` (`api.co.id` orderbook per watchlist stock), `S2` (`api.co.id` broker summary per watchlist stock), `S3` (IDX `GetStockSummary` by `YYYYMMDD`), and `S4` (IDX `GetBrokerSummary` by `YYYYMMDD`)—and SHALL NOT call IDX `GetTradingInfoDaily`.

#### Scenario: Intraday S1 capture in Hybrid Mode
- **WHEN** capture is invoked for an intraday slot (`PRE_OPEN`, `MID_DAY`, or `PRE_CLOSE`) in `hybrid_3b` mode
- **THEN** the system fetches `S1` for every symbol in the watchlist and writes each unmodified payload to staging under the target trading date and slot

#### Scenario: Intraday S1 or S2 capture in Fallback Mode
- **WHEN** capture is invoked for `S1` or `S2` slots while the active mode is `fallback_3a`
- **THEN** the system makes zero `api.co.id` requests, logs that the slot is skipped due to `fallback_3a`, and exits cleanly with status 0

#### Scenario: EOD IDX capture in any mode
- **WHEN** capture is invoked for the `EOD_IDX` slot with date `YYYYMMDD`
- **THEN** the system fetches `S3` (`GetStockSummary?date=YYYYMMDD`) and `S4` (`GetBrokerSummary?length=9999&start=0&date=YYYYMMDD`) and writes both raw JSON responses to staging

### Requirement: IDX Cloudflare handling, cache discipline, and holiday exit
The system SHALL send plain cookie-free requests to IDX endpoints first, fetch `__cf_bm` via a single standard homepage `GET` only on `HTTP 403`, enforce a minimum 5-minute cooldown matching IDX `cache-control: public, max-age=300`, and exit cleanly without retrying on non-trading days.

#### Scenario: Plain IDX request succeeds without cookies
- **WHEN** an IDX `S3` or `S4` request returns `HTTP 200` with `recordsTotal > 0`
- **THEN** the system accepts and stages the payload without requesting the IDX homepage

#### Scenario: IDX returns Cloudflare HTTP 403
- **WHEN** an IDX `S3` or `S4` request returns `HTTP 403` (e.g., `"Just a moment"`)
- **THEN** the system performs a single `GET` to the IDX homepage to obtain `__cf_bm`, retries the API request at most once, and fails clearly without challenge-solving if the retry also returns `403`

#### Scenario: IDX returns empty payload on holiday or non-trading date
- **WHEN** an IDX `S3` or `S4` request returns `HTTP 200` with `recordsTotal: 0` and `data: []`
- **THEN** the system classifies the date as a non-trading day or unpublished session, performs zero retries, records the non-trading status, and exits cleanly with status 0

#### Scenario: IDX returns HTTP 302 redirect
- **WHEN** an IDX endpoint responds with `HTTP 302` redirecting away from the JSON API
- **THEN** the system treats the response as an endpoint path error, does not persist HTML as staged JSON, and exits non-zero

#### Scenario: Cache protection prevents rapid IDX re-polling
- **WHEN** a valid staged IDX payload for the same endpoint and date already exists within the 300-second cache window
- **THEN** the system reuses the staged file and skips making a redundant network request to IDX

### Requirement: api.co.id throttling and error handling
The system SHALL enforce a minimum 2–3 second delay between consecutive `api.co.id` requests, apply exponential backoff on transient `HTTP 429` or `5xx` responses, and immediately hard-stop on `HTTP 401`.

#### Scenario: Throttled watchlist loop
- **WHEN** capturing `S1` or `S2` across multiple watchlist symbols
- **THEN** consecutive requests are spaced by at least 2 seconds so effective throughput stays strictly below 30 requests/minute

#### Scenario: Rate limit or server error backoff
- **WHEN** `api.co.id` responds with `HTTP 429` or `HTTP 5xx`
- **THEN** the system retries with bounded exponential backoff and records partial failures without losing already-staged symbols

#### Scenario: Unauthorized response hard-stop
- **WHEN** `api.co.id` responds with `HTTP 401`
- **THEN** the system immediately aborts remaining `api.co.id` requests in the job, emits an alert log, and exits non-zero without attempting bypass

### Requirement: Decoupled non-destructive raw staging and offline fixture support
The system SHALL persist unmodified raw responses in a date-, source-, endpoint-, and slot-scoped staging directory structure (`staging/YYYYMMDD/<source>/<endpoint>_<slot>.json` or per-symbol equivalents) without overwriting prior time slots, and SHALL support deterministic offline execution against local fixture files.

#### Scenario: Multiple intraday slots coexist without overwrite
- **WHEN** `PRE_OPEN`, `MID_DAY`, and `PRE_CLOSE` captures run on the same trading date
- **THEN** each slot is stored in a distinct file path and earlier staged payloads remain untouched

#### Scenario: Offline development and testing via fixtures
- **WHEN** capture or downstream processing is exercised in fixture/offline mode
- **THEN** the system reads local fixture payloads without making any external HTTP calls
