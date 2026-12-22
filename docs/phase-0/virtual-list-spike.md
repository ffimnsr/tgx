# Phase 0 — Virtualized Message List Spike

- **Phase:** 0 (TD-005)
- **Status:** **Blocked for iced widget/benchmark**; pure range/anchor math
  prototype and test implemented (`tests/phase0_virtual_list_spike.rs`).

## What is implemented

`VirtualList` math model:

- fixed/estimated row height input;
- viewport height and scroll offset;
- `visible_range(total_rows, overscan)` clamps to valid bounds and returns a
  bounded window;
- `anchor` is a row index + pixel offset; `preserve_anchor_after_prepend`
  adjusts scroll offset when older rows are inserted above, keeping the same
  visible row at the same viewport position;
- unit test covers 10,000 rows at several offsets and prepends 100 rows.

## What remains blocked

TD-005 requires a prototype `iced` widget and benchmark notes showing acceptable
scroll behavior. `iced` is not present in the local cargo cache/index and this
host has no DNS access to crates.io, so the widget cannot be compiled or
benchmarked here.

## Planned iced widget design (after fetch)

- `VirtualList<Message>` widget receives row count, row height estimate,
  viewport height, scroll offset, and range callback.
- Renders only visible range + overscan; reuses row `Element` construction via
  cache keyed by message ID.
- On prepend, computes anchor delta from the math model and applies scroll
  correction in the same frame.
- Benchmark target: 10,000 rows at 60fps scroll, bounded allocations, no
  full-list re-layout on single message update.
- Test protocol: scroll top/middle/bottom, jump-to-bottom, prepend 100 older
  messages, ensure anchor row and offset stay stable.

## Next step

After `cargo fetch` succeeds, implement the widget prototype in
`tgx-desktop`, run the benchmark, record numbers here, and tick TD-005.
