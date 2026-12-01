# market-scheduling Specification

## Purpose
Defines zero-daemon Mon–Fri WIB scheduling using `systemd` user timers and oneshot services so intraday and end-of-day capture and warehouse ETL jobs execute reliably without a resident orchestrator daemon.

## Requirements

### Requirement: Weekday WIB market schedule slots
The system SHALL provide `systemd` user timer and oneshot service units configured to run Monday through Friday in `Asia/Jakarta` (WIB) across all five operational slots: `08:55` (`PRE_OPEN` S1), `12:00` (`MID_DAY` S1), `15:55` (`PRE_CLOSE` S1), `16:30` (`EOD_BROKSUM` S2), and `21:55` (`EOD_IDX` S3 + S4).

#### Scenario: Scheduled slot execution sequence
- **WHEN** a scheduled timer fires for a given slot on a weekday
- **THEN** its paired oneshot service invokes the CLI capture for that slot followed by idempotent warehouse ETL loading and exits upon completion

### Requirement: Zero-daemon, environment-isolated, holiday-safe timer behavior
The system SHALL run scheduled jobs as non-persistent oneshot invocations without requiring a background server process, load secrets from an untracked environment file, and exit cleanly on holidays or mode-skipped slots so `systemd` does not enter a failed state.

#### Scenario: Market holiday during weekday timer run
- **WHEN** the `21:55 WIB` timer runs on a weekday national holiday and IDX returns `recordsTotal: 0`
- **THEN** the service logs the non-trading day and exits with code 0 so the unit remains healthy for the next trading day

#### Scenario: Intraday timer runs in Fallback Mode 3A
- **WHEN** an `08:55`, `12:00`, `15:55`, or `16:30` timer fires while the configuration is in `fallback_3a` mode
- **THEN** the service performs zero `api.co.id` requests and exits with code 0
