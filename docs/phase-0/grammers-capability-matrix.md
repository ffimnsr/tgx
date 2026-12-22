# Phase 0 — `grammers-client 0.9` Capability Matrix

- **Phase:** 0 (TD-002)
- **Verified against:** local cargo source
  `grammers-client-0.9.0`, `grammers-tl-types-0.9.0` (generated TL functions)
- **Verification method:** static source/API inspection on an offline host;
  no live Telegram calls were possible because DNS to crates.io/Telegram was
  unavailable in this session.

## Classification

- **High-level** — safe public method on `grammers_client::Client`, `Peer`,
  `Message`, or iterator types.
- **Raw TL** — callable through `Client::invoke` (`client/net.rs:95`) with
  generated types from `grammers_client::tl`; no convenience wrapper.
- **Unavailable** — not exposed by grammers 0.9 and cannot be invoked as a
  high-level method.

`grammers_client::Client` re-exports `tl` and exposes `Client::invoke` and
`Client::invoke_in_dc` (`src/client/net.rs:95`, `:114`). Any generated
`grammers_tl_types::functions::*` request is therefore reachable through raw
TL, subject to Telegram server policy and account permissions.

## Matrix

| Capability | grammers 0.9 level | Evidence / notes | MVP decision |
|---|---|---|---|
| Phone login code | High-level | `Client::request_login_code` (`client/auth.rs:242`), returns private `LoginToken` | Use high-level |
| Code sign-in | High-level | `Client::sign_in` (`client/auth.rs:339`); maps `SignInError::{InvalidCode, Expired, PasswordRequired, SignUpRequired}` | Use high-level |
| 2FA password | High-level | `Client::check_password` (`client/auth.rs:416`); `PasswordToken::hint()`; SRP handled internally | Use high-level |
| Session authorization check | High-level | `Client::is_authorized` (`client/auth.rs:103`) | Use high-level |
| Current user | High-level | `Client::get_me` (`client/chats.rs:515`) | Use high-level |
| Logout | High-level | `Client::sign_out` (`client/auth.rs:489`) | Use high-level |
| Signup | Unavailable high-level / raw TL exists | No `sign_up`; `SignInError::SignUpRequired` only. Source comment says third-party apps cannot register accounts. Raw `auth.signUp` exists (`generated_functions.rs:4416`) alongside `auth.sendCode` (`:4351`), but the hash from `LoginToken` is private | **Defer**; UI must say new accounts require official client. Keep raw TL adapter issue open |
| QR login | Raw TL | No client method. Generated `auth.exportLoginToken` (`:3937`), `auth.importLoginToken` (`:4054`), `auth.acceptLoginToken` (`:3733`) | **Defer** unless a live spike proves reliability; plan allows explicit deferral |
| Email verification/setup | Raw TL | `sign_in` sets `email_verification: None`; generated `account.sendVerifyEmailCode` (`:2729`), `account.verifyEmail` (`:3677`) | Raw TL only if needed; defer until proven |
| Dialog list | High-level | `Client::iter_dialogs` (`client/dialogs.rs:153`) | Use high-level; persist peers after login for update gap resolution |
| History / pagination | High-level | `Client::iter_messages` (`client/messages.rs:1001`) | Use high-level |
| In-chat search | High-level | `Client::search_messages` (`client/messages.rs:1023`) | Use high-level |
| Global search | High-level | `Client::search_all_messages` (`client/messages.rs:1045`) | Use high-level |
| Send/edit/delete text | High-level | `send_message` (`:507`), `edit_message` (`:761`), `delete_messages` (`:817`) | Use high-level |
| Albums | High-level | `send_album` (`client/messages.rs:659`) | Use high-level |
| Forward | High-level | `forward_messages` (`client/messages.rs:865`) | Use high-level |
| Typing/chat action | High-level-ish | `ActionSender::oneshot/repeat/cancel` (`peer/action.rs`) via `SetTyping` | Use helper |
| Download media | High-level | `Client::download_media` (`client/files.rs:204`), `iter_download` (`:157`) | Use high-level; reuse tgx resume/path logic |
| Upload file | High-level | `Client::upload_file` (`client/files.rs:496`), `upload_stream` (`:380`) | Use high-level |
| Update stream | High-level | `Client::stream_updates` (`client/updates.rs:298`); docs guarantee ordered updates and gap resolution if peers were persisted with `iter_dialogs` | Use high-level; add normalized reducer |
| Mark read | Partial high-level | `Client::mark_as_read` (`client/dialogs.rs:221`) marks whole dialog; generated raw `messages.readHistory` (`:12870`) and `messages.readMessageContents` (`:12925`) exist | Use high-level for MVP chat-level read; raw TL for precise message read if needed |
| Folders | Raw TL | No `iter_folders`; generated `messages.getDialogFilters` (`:10444`), `messages.updateDialogFilter` (`:15641`), `messages.updateDialogFiltersOrder` (`:15670`) | Read-only MVP via raw TL; editing deferred |
| Profile updates | Raw TL | `get_me` exists; no update method. Raw `account.updateProfile` (`:3460`), `account.updateUsername` (`:3562`), `photos.updateProfilePhoto` (`:18967`) | Raw TL adapter; profile editing stays minimal/deferred |
| Session list / terminate other sessions | Raw TL | No client method. Generated `account.getAuthorizations` (`:1135`), `account.resetAuthorization` (`:2322`), `account.resetAuthorizations` (`:4303`) | Raw TL; settings section in Phase 9/10 |
| Peer resolution | High-level | `resolve_username` (`client/chats.rs:408`), `resolve_peer` (`:726`), `iter_participants` (`:551`) | Use high-level; reuse `tgx::link` parsing |
| Proxy | High-level opt-in | `grammers-client` `proxy` feature; `grammers-mtsender` has proxy configuration | Defer to later phase; verify feature wiring |
| Calls / secret chats / stories / reactions / bots / wallets | Not in scope | Plan non-goals or Post-MVP | Deferred (TD-400+) |

## Consequences / Decisions

1. The MVP uses only high-level grammers APIs for phone, code, 2FA, dialogs,
   history, send/edit/delete, albums, forwards, uploads/downloads, updates, and
   basic search.
2. `tgx-core::api::raw_tl` is required for folders, mark-read precision, profile
   edits, session management, and any future QR/email flow. Raw calls stay
   behind that module; views never call `Client::invoke`.
3. **Signup is not in MVP** unless the raw TL path is re-verified with a real
   test account and Telegram permits it; the UI states the official-client
   limitation.
4. QR/email remain optional features gated by a live spike; no dead UI buttons.
5. A test account/network was unavailable in this offline Phase 0 host, so
   live smoke validation remains tracked as an explicit follow-up.
