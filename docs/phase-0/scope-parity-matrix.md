# Phase 0 — MVP Scope Freeze and tdesktop Parity Matrix

- **Phase:** 0 (TD-007)
- **Reference:** `examples/tdesktop` behavior areas; plan `docs/PLAN-telegram-desktop.md`
  sections 2.2 and 2.3; root `ISSUES.md` Post-MVP section (`TD-400`+).
- **Decision:** Freeze the MVP boundary below. Deferred features stay in
  `ISSUES.md` under the desktop Post-MVP backlog, not hidden in MVP code.

## Scope rules

1. MVP is a daily-use messaging client: onboarding, cached chats, history,
   text send/edit/delete/reply, media thumbnails and file transfer, settings,
   themes, notifications, and deep links.
2. Deferred features are not partially wired into MVP screens. Missing
   capabilities are explicit UI copy or compile/runtime absence, not dead
   buttons.
3. Security, session-lock, path-safety, redaction, and account-isolation
   requirements are MVP gates, not post-MVP.
4. New scope enters only by editing this matrix and the plan/issue backlog.

## Parity matrix against tdesktop

| Area | tdesktop reference area | MVP status | Notes |
|---|---|---|---|
| Startup / process boot | `core/launcher.cpp`, `core/application.cpp` | **MVP** | Config, logging, window shell, domain/account boot |
| Multi-account domain | `main/main_domain.cpp`, `main/main_account.cpp` | **MVP** | Account registry + isolation; switching UI in Phase 10 |
| Auth: phone/code/2FA | `intro/intro_phone.cpp`, `intro_code.cpp`, `intro_password_check.cpp` | **MVP** | High-level grammers path; flood waits, errors, cancel |
| Auth: signup | `intro/intro_signup.cpp` | **Deferred** | grammers 0.9 says third-party apps cannot register; explicit official-client copy |
| Auth: QR login | `intro/intro_qr.cpp` | **Deferred unless spike passes** | Raw TL adapter only if reliable; otherwise no MVP screen |
| Auth: email setup/verification | `intro/intro_email.cpp` | **Deferred** | Raw TL exists; gate on live spike |
| First-run config | `my.telegram.org` credentials | **MVP** | Shared `config.toml` schema |
| Chat list / dialog list | `dialogs/`, `window/window_columns.cpp` | **MVP** | Virtualized; unread/pinned/mute/last preview |
| Folders | tdesktop folder tabs/rail | **MVP read-only** | Raw TL read; folder editing deferred |
| Chat history / pagination | `history/` | **MVP** | Offline cache + live updates + gap reconciliation |
| Service messages / replies / albums / forwards | `history/` message items | **MVP** | Render model + safe text/entities |
| Composer / drafts | `chat_helpers/` | **MVP** | Multiline, reply/edit, attach, drop, paste, optimistic send |
| Send/edit/delete/retry | `apiwrap/`, `history/` | **MVP** | Pending/failed reconciliation |
| Photo thumbnails + basic viewer | `history/` media, `media/view` | **MVP** | Offline decode limits, fit/zoom/pan basic |
| Document download/save/resume | download manager / storage | **MVP** | Reuse tgx collision/resume/path safety |
| Uploads / albums | uploader | **MVP** | Progress/cancel/retry |
| Streaming audio/video playback | media player | **Deferred** (TD-400+) | Metadata/thumbnails may show |
| Calls | `calls/` | **Implemented** (TD-405) | 1:1 calls, group calls, screen sharing, GStreamer WebRTC |
| Secret chats / encrypted chats | `data/` encrypted | **Deferred** (TD-400+) | Non-goal |
| Stories | stories widgets | **Deferred** (TD-400+) | Non-goal |
| Bots / inline keyboards / webviews | bots/webview | **Deferred** (TD-400+) | Non-goal |
| Wallet / Stars / payments / Premium | wallet/ | **Deferred** (TD-400+) | Non-goal |
| Stickers/Lottie/GIF animation | chat_helpers/emoji | **Deferred** (TD-400–408) | Static placeholders only |
| Settings framework | `settings/` | **MVP basics** | Account, appearance, notifications, privacy/security, storage, language, about |
| Themes / wallpapers / design tokens | `window/themes/`, style system | **MVP** | Light/dark/system; tokens; no hardcoded dimensions |
| Localization / RTL | `tr::` | **MVP** | Fluent `.ftl` + `unic-langid`; English fallback |
| Notifications | `window/notifications_manager.cpp` | **MVP** | Native backend with preview/privacy controls |
| Deep links `t.me` / `tg://` | `core/links/` | **MVP** | Validated in-app routing |
| Native file picker / drag-drop / clipboard | platform integration | **MVP** | via `rfd`, iced events, `arboard`/iced clipboard |
| Tray icon | platform tray | **Deferred/platform-gated** | Spike notes only; decide per OS before Phase 9 |
| URL scheme registration | packaging | **MVP packaging** | `.desktop` / `Info.plist` / Windows registry |
| Auto-update | tdesktop updater | **Deferred** | Signed manifest design only if added |
| Proxy support | network settings | **Deferred** | grammers proxy feature; verify later |
| Local cache/FTS search | local storage | **MVP local search** | FTS5 or documented `LIKE` fallback |
| Multi-account switch UI | domain switcher | **Phase 10** | Storage isolation is MVP |
| Passcode lock | lock screen | **Beta gate** | Argon2id + AEAD design; not MVP blocker |
| Accessibility / reduced motion | platform accessibility | **MVP baseline** | Focus order, labels, reduced-motion token |

## Backlog review evidence

- `ISSUES.md` desktop section has Phase 0–11 items and a Post-MVP group with
  stable IDs (`TD-400`+).
- `docs/PLAN-telegram-desktop.md` section 2.3 lists non-goals and section 2.2
  lists the MVP boundary.
- This matrix freezes the boundary; no plan/ISSUES edits were needed beyond
  keeping deferred items in Post-MVP.
