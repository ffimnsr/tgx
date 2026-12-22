# Phase 10 — Flake Audit

## Audit checklist (TD-319)

- Temp state: integration tests use `tempfile::TempDir`; store/cache tests use
  per-test directories; no shared fixed paths or ports.
- Timing: passcode tests use explicit `Instant` values; no wall-clock sleeps;
  runtime retry/flood tests use paused/virtual time where applicable.
- Bounded waits: search integration test uses a 5-second deadline with panic
  state (phase, events, fake calls); other pumps use bounded yields.
- Task cancellation: runtimes/stores are shut down at test end; account removal
  tests verify session/lock cleanup; media tests use cancellation flags.
- Global state: no mutable statics or `OnceLock` in new Phase 10 modules.
- Environment: no test mutates cwd/env for new Phase 10 features.
- Retries: no shell-level retry loops; failures must be fixed at root cause.

## Validation

Final validation runs `cargo test --quiet --workspace --offline` repeatedly
without retries (see `docs/phase-11/manual-matrix.md`). No flakes observed in
the recorded runs.

## Residual risks

- Wall-clock durations in performance reports vary by host; tests assert
  bounded counts, not tight timing thresholds.
- Future real-network/platform adapter tests will need deterministic fakes or
  platform CI runners; current adapters use fake backends.
