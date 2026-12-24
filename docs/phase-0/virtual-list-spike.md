# Phase 0 — Virtualized Message List Spike

- **Phase:** 0 (TD-005)
- **Status:** **Complete** — pure range/anchor math prototype, iced widget
  prototype, and 10,000-row benchmark test implemented.
- **Code:**
  - `crates/tgx-desktop/src/message_list/virtualize.rs` (`VirtualList` math,
    `offset_for`, `anchor`, `prepend`)
  - `crates/tgx-desktop/src/widgets/virtual_list.rs` (iced view prototype)
  - `crates/tgx-cli/tests/phase0_virtual_list_spike.rs` (spike math coverage)

## What is implemented

- `VirtualList` math model with fixed/estimated row heights, viewport height,
  scroll offset, overscan range, and anchor preservation across prepends.
- `widgets::virtual_list::view` builds an iced `scrollable` containing only the
  visible row range plus overscan, with top/bottom spacer heights derived from
  `offset_for` so content height stays stable while rows are recycled.
- The desktop shell wires the prototype into the chat history pane and uses
  `iced::widget::operation::scroll_to` to restore the model's scroll offset
  after chat switches, appends, and older-history prepends.
- Tests cover the 10,000-row window at top/middle/bottom, prepend anchor
  preservation, invalid geometry, and a 600-frame widget view benchmark.

## Benchmark notes

Run with `cargo test --quiet -p tgx-desktop widgets::virtual_list -- --nocapture`.
The benchmark test (`ten_thousand_row_widget_window_benchmark`) scrolls a
10,000-row fixed-height list through 600 deterministic offsets, builds the iced
view each frame, and records the maximum rendered row count.

Observed on the Phase 0 Linux host (debug test build, `rustc 1.100.0`):

- 600 frames rendered, maximum **20 rows/frame** (16-row viewport + overscan
  4), never more than 24 rows;
- total **5.522 ms** for 600 element-construction frames (~0.009 ms/frame);
- anchor/prepend math tests keep the anchored row and pixel offset stable while
  adding 100 rows above.

This validates bounded per-frame row construction and scroll-anchor math. GPU
present/layout timing is covered by the desktop binary smoke run; a visual
60fps manual pass remains part of platform QA.

## Remaining follow-up (post-Phase 0)

- Measure real GPU layout/draw timing and variable-height message reflow in the
  Phase 6 rendering polish pass.
