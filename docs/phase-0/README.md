# Phase 0 — Discovery and Decisions

Companion index for plan Phase 0 (`ISSUES.md` TD-001 through TD-012).
Offline note: this host cannot resolve crates.io/Telegram; items requiring
`iced` or live Telegram credentials remain explicitly open below.

## Artifacts

- `docs/adr/0001-iced-version-and-upgrade-policy.md` — TD-001 (proposed until
  `cargo fetch` updates `Cargo.lock`)
- `docs/phase-0/grammers-capability-matrix.md` — TD-002
- `docs/phase-0/auth-spike.md` — TD-003 (harness compiled; live run blocked)
- `docs/phase-0/update-reconnect-spike.md` — TD-004
- `docs/phase-0/virtual-list-spike.md` — TD-005 (math test done; iced widget
  blocked)
- `docs/phase-0/platform-integration.md` — TD-006
- `docs/phase-0/scope-parity-matrix.md` — TD-007
- `docs/adr/0002-workspace-boundaries-and-cli-compat.md` — TD-008
- `docs/phase-0/threat-model.md` — TD-009
- `docs/adr/0003-design-tokens-and-fluent-localization.md` — TD-010
- `docs/phase-0/fake-telegram-api-contract.md` — TD-011
- `docs/phase-0/ci-baseline.md` — TD-012 (workspace/iced validation blocked)

## Spike code/tests

- `src/bin/phase0_login.rs` — `AppClient` login harness outside CLI.
- `tests/phase0_update_spike.rs` — scripted normalized update idempotency.
- `tests/phase0_fake_api.rs` — deterministic fake `TelegramApi` contract.
- `tests/phase0_virtual_list_spike.rs` — range/anchor math for 10,000 rows.

## Blockers

1. `iced` is not present in the local cargo cache/index and crates.io DNS is
   unavailable; TD-001/TD-005/TD-012 and the `tgx-desktop` shell need
   `cargo fetch` on a networked machine.
2. No Telegram network/test account is available; live TD-003 sign-in and
   raw-TL QR/email/signup spikes need a manual networked run.
