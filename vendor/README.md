# Vendored grammers patches

These crates are local copies of grammers 0.12.0 with the API schema updated to
Telegram layer 237 (matching `examples/tdesktop`).

Without the updated schema the client declares layer 222, which lacks the
Telegram News `feed.*` methods, and cannot deserialize layer-237 payloads.

Local changes on top of upstream 0.12.0:

- `grammers-tl-types`: replaced `tl/api.tl` with the layer-237 schema and fixed
  the `walletStakingInfo`/`walletStakingPrepared` return types so grammers'
  code generator groups them correctly.
- `grammers-session`: added the layer-237 `topics` fields to update-difference
  conversions.
- `grammers-client`: added `for_news: false` to the layer-237
  `channels.joinChannel` request.

Upstream grammers is licensed under MIT OR Apache-2.0.
