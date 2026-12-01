# preflight-and-config Specification

## Purpose
Manages environment-separated configuration, API quota budgeting, and the mandatory preflight verification gate that selects between Hybrid Mode (Option 3B) and Pure IDX Fallback Mode (Option 3A).

## Requirements

### Requirement: Environment-separated credential loading
The system SHALL load `api.co.id` credentials exclusively from environment variables (`DEV_API_KEY` for development and `PROD_API_KEY` for production) according to the active runtime environment, and SHALL never hardcode credentials in source files or emit raw key values in logs or staging artifacts.

#### Scenario: Production key loaded from environment
- **WHEN** the pipeline runs with environment set to `prod` and `PROD_API_KEY` is defined
- **THEN** outbound `api.co.id` requests include the credential in the `x-api-co-id` header and logs redact the key value

#### Scenario: Missing credential in hybrid mode
- **WHEN** a command requiring `api.co.id` runs without the corresponding environment key set
- **THEN** the command fails fast with an actionable configuration error before making any HTTP request

### Requirement: Mandatory two-hit preflight verification gate
The system SHALL provide a preflight command that executes exactly two probe requests—one to `S1` (`/idx/v2/orderbook/{symbol}`) and one to `S2` (`/idx/v2/broker-summary/{symbol}`)—before enabling full pipeline operation, persists the verification outcome and observed metadata (HTTP statuses, WIB timestamp, observed orderbook depth level count), and determines the active operating mode.

#### Scenario: Preflight succeeds on both endpoints (Hybrid Option 3B)
- **WHEN** both `S1` and `S2` return `HTTP 200` with valid JSON payloads
- **THEN** the system records the preflight audit log, saves the raw probe responses as local fixtures, and sets the active operating mode to `hybrid_3b`

#### Scenario: Preflight encounters authentication or entitlement denial (Fallback Option 3A)
- **WHEN** either `S1` or `S2` returns `HTTP 401` or `HTTP 403`
- **THEN** the system records the denial status without attempting any bypass, and automatically switches the active operating mode to `fallback_3a` (Pure IDX `S3` + `S4` only)

#### Scenario: Preflight encounters transient transport or server failure
- **WHEN** either `S1` or `S2` fails with a network timeout or `HTTP 5xx`
- **THEN** the system reports an inconclusive preflight, exits with a non-zero status, and does not overwrite the previously verified operating mode

### Requirement: Watchlist and free-tier quota budgeting
The system SHALL load a configurable stock watchlist and enforce a monthly `api.co.id` request budget (defaulting below the 500 hits/month Free tier ceiling, e.g., 10–15 stocks across sectors at 4 hits/stock/day = up to 300 hits over 5 trading days) so automated runs cannot silently exhaust the account quota.

#### Scenario: Default wide watchlist stays within quota budget
- **WHEN** the watchlist is configured with 15 issuers under standard daily slots (3× `S1` + 1× `S2`)
- **THEN** the calculated 5-day consumption (300 hits) is accepted within the configured monthly budget cap with operational buffer preserved

#### Scenario: Quota budget cap reached
- **WHEN** an `api.co.id` capture run would exceed the configured monthly hit cap
- **THEN** the system halts before dispatching excess `api.co.id` requests and reports a quota-guardrail warning while leaving IDX public (`S3`/`S4`) captures unaffected
