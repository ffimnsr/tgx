# Phase 0 — Platform Integration Spike Notes

- **Phase:** 0 (TD-006)
- **Scope:** native file picker, drag-and-drop, clipboard, notifications, tray,
  URL scheme registration on Linux, macOS, and Windows.
- **Environment limitation:** this host is offline/headless; no live
  multi-OS/manual UI validation was possible. Notes below are the supported
  crate/API choices and known gaps to validate on each OS before Phase 9.

## Matrix

| Integration | Linux | macOS | Windows | Candidate crates / APIs | Gaps / risks |
|---|---|---|---|---|---|
| Native file picker | `xdg-desktop-portal` or GTK backend via `rfd` | Cocoa `NSOpenPanel` via `rfd` | Win32 common dialog via `rfd` | `rfd` async file dialogs | needs portal/GTK runtime on minimal Linux; verify feature flags after fetch |
| Drag-and-drop | iced window file-drop events | iced window file-drop events | iced window file-drop events | `iced` window events + path validation | verify DnD payload paths/URIs and Wayland/Windows behavior in TD-012 |
| Clipboard text | X11/Wayland via `arboard` or iced clipboard | Cocoa via `arboard`/iced | Win32 via `arboard`/iced | `arboard` (cached 3.7.0), iced clipboard | Wayland clipboard ownership/session differences; verify image clipboard |
| Notifications | D-Bus notification daemon via `notify-rust` | `NSUserNotification`/`UNUserNotificationCenter` wrapper (e.g. `mac-notification-sys`) | WinRT toast (e.g. `tauri-winrt-notification`) | platform adapters behind `platform/notifications.rs` | permissions, click action routing, notification grouping differ per OS |
| Tray icon | `libappindicator`/StatusNotifier via `tray-icon` | `NSStatusItem` via `tray-icon` | `Shell_NotifyIcon` via `tray-icon` | `tray-icon` candidate | Linux DE support varies; scope is platform-gated/deferred in MVP |
| URL scheme `tg://` / `t.me` | `.desktop` `MimeType=x-scheme-handler/tg;` + `xdg-mime` | `Info.plist` `CFBundleURLTypes` | registry `HKCU\Software\Classes\tg` | packaging scripts + single-instance forwarding | registration belongs to packaging; verify single-instance handoff |
| Single instance / deep-link forwarding | local socket/lock + desktop Exec `%u` | `NSApplication` open-URL delegate + socket | Windows WM_COPYDATA/loopback/named pipe | small platform adapter | avoid duplicate account/session locks; verify launch-from-link |

## Decisions

- Keep all native calls behind `tgx-desktop/src/platform/*`; views never call
  platform crates directly.
- File picker and clipboard are MVP; notifications are MVP with preview/privacy
  settings; tray is platform-gated (decide per OS in Phase 9).
- URL scheme registration is a packaging deliverable, not runtime code.
- External URL opening must validate scheme/host first; downloaded files are
  never auto-opened or executed.

## Gaps to close before Phase 9

- Verify `iced` 0.14 APIs for drag/drop, clipboard, and window events.
- Validate `rfd` backend behavior on Linux X11/Wayland, macOS, Windows.
- Confirm notification permission/click behavior for each OS.
- Decide tray support per OS and whether Linux appindicator is required.
- Verify single-instance forwarding for `tg://` links and `t.me` URLs.
- Record manual test results on Linux X11/Wayland, macOS, Windows.
