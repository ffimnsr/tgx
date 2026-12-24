# Phase 0 — Discovery and Decisions

Companion index for plan Phase 0 (`ISSUES.md` TD-001 through TD-012). All
Phase 0 decisions and iced spikes are complete; the desktop binary target is
`crates/tgx-desktop/src/main.rs` (`tgx-desktop`).

## Artifacts

- `docs/adr/0001-iced-version-and-upgrade-policy.md` — TD-001 (accepted with
  pinned `iced 0.14.0` and feature flags)
- `docs/phase-0/grammers-capability-matrix.md` — TD-002
- `docs/phase-0/auth-spike.md` — TD-003 (harness implemented; live smoke needs
  operator Telegram credentials)
- `docs/phase-0/update-reconnect-spike.md` — TD-004
- `docs/phase-0/virtual-list-spike.md` — TD-005 (iced widget prototype and
  10,000-row benchmark notes)
- `docs/phase-0/platform-integration.md` — TD-006
- `docs/phase-0/scope-parity-matrix.md` — TD-007
- `docs/adr/0002-workspace-boundaries-and-cli-compat.md` — TD-008
- `docs/phase-0/threat-model.md` — TD-009
- `docs/adr/0003-design-tokens-and-fluent-localization.md` — TD-010
- `docs/phase-0/fake-telegram-api-contract.md` — TD-011
- `docs/phase-0/ci-baseline.md` — TD-012 (API/MSRV/CI verified)

## Spike code/tests

- `crates/tgx-cli/src/bin/phase0_login.rs` — `AppClient` login harness outside CLI.
- `crates/tgx-cli/tests/phase0_update_spike.rs` — scripted normalized update idempotency.
- `crates/tgx-cli/tests/phase0_fake_api.rs` — deterministic fake `TelegramApi` contract.
- `crates/tgx-cli/tests/phase0_virtual_list_spike.rs` — range/anchor math for 10,000 rows.
- `crates/tgx-desktop/src/widgets/virtual_list.rs` — iced virtualized-list view
  prototype and 10,000-row benchmark test.
- `crates/tgx-desktop/tests/phase0_iced_api.rs` — pinned iced API compile check.
- `crates/tgx-desktop/src/main.rs` + `crates/tgx-desktop/src/desktop/` —
  `tgx-desktop` iced application shell binary.

## Notes

1. `iced` 0.14.0 is resolved in `Cargo.lock`; see ADR 0001 for features and
   upgrade policy.
2. Live Telegram sign-in for TD-003 requires an operator-provided API ID/hash
   and test account; the harness and error paths are implemented and tested.
