# ADR 0009 — Desktop platform adapter deferrals

## Status

Accepted (Phase 9; TD-258, TD-261, TD-265, TD-264).

## Context

The workspace is developed offline. Platform crates `notify-rust`, `rfd`, and
`arboard` are not available in the offline crate cache, and grammers does not
expose proxy configuration through the current adapter. Packaging artifacts and
OS registration are Phase 11 work.

## Decision

- **Notifications**: `notifications::NotificationDispatcher` implements
  enable/preview/sound/mute, active-chat suppression, grouping, and
  click-to-focus against a `NotificationBackend` trait. `FakeNotificationBackend`
  is used in tests; `UnsupportedNotificationBackend` is the headless fallback.
  OS `notify-rust` adapter is wired when the dependency is available and
  manually checked on each platform.
- **File dialogs/clipboard**: `platform::{FileDialog, Clipboard}` traits with
  `FakeFileDialog`/`FakeClipboard`; App pick/save/copy/paste flows use the
  interfaces. OS adapters (`rfd`, `arboard`) are deferred and manually checked.
- **Proxy/network**: `SettingsSection::Network` remains visible with an
  explanatory read-only row; no dead controls. Implementation waits for
  grammers capability work (TD-413).
- **Tray icon/unread badge**: deferred (TD-261); no tray controls are shown.
- **URL scheme/single instance**: `platform::url_scheme_descriptor()` and
  `SingleInstanceBridge`/`parse_launch_args()` define the contract. OS
  registration is performed by packaging artifacts; manual checks are listed
  below.

## Manual platform checklist (when adapters/packaging land)

1. Linux: `.desktop` file registers `x-scheme-handler/tg`; launching `tg://`
   focuses the existing instance and routes the link.
2. macOS: `Info.plist` `CFBundleURLSchemes` includes `tg`; single-instance
   forwarding sends the URL to the primary instance.
3. Windows: `HKCU\Software\Classes\tg` registration; second launch forwards args.
4. Notifications: active chat suppresses OS notification; muted chat does not
   notify; preview setting hides body; click focuses chat/message.
5. File dialog and clipboard: pick attachments, save a downloaded file, copy and
   paste text/files through native adapters.
6. Network: verify proxy section remains read-only until grammers support lands.

## Consequences

- Headless tests and UI state are fully wired without platform crates.
- No dead network/tray UI is exposed.
- Deferred items remain tracked in `ISSUES.md` (TD-258, TD-261, TD-264, TD-265,
  TD-413).
