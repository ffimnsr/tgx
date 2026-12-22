# `tgx-desktop` UI Reference (`UI_REFS.md`)

Canonical ASCII wireframe and component-ID map for `tgx-desktop` (Telegram Desktop / `tdesktop` layout).
Reference any `[TAG]` below (e.g., `"fix [CHATLIST-03]"` or `"adjust padding on [BUBBLE-01]"`) to pinpoint the exact widget and Rust source function.

---

## 1. Main Shell Layout & Breakpoints

### 1.1 Wide Mode (`width >= 1100px`)

Edge-to-edge docked panes (`0px` window margin, `1px` hairline dividers).

```text
┌─────────┬────────────────────────────────┬────────────────────────────────────────────────────────┬────────────────────────────┐
│ [RAIL]  │          [CHATLIST]            │                        [CHAT]                          │          [INFO]            │
│  72px   │            320px               │                     Flex (Fill)                      │    300px (toggleable)      │
├─────────┼────────────────────────────────┼────────────────────────────────────────────────────────┼────────────────────────────┤
│[RAIL-01]│ [CHATLIST-01]                  │ [CHAT-01]  Header (52px)                               │ [INFO-01] Header (52px)  ✕ │
│    ≡    │ ┌──────────────────────┐  ↻    │ ╭──╮ Alice Chen                           🔍  ◫  ↻   │                            │
│         │ │ 🔍 Search          ✕ │       │ │AC│ online / @user / last seen recently               │                            │
│         │ └──────────────────────┘       ├────────────────────────────────────────────────────────┼────────────────────────────┤
│[RAIL-02]│ [CHATLIST-02] Connection Banner│ [CHAT-02] In-Chat Search (when 🔍 toggled)             │ [INFO-02] Profile Card     │
│  ┌────┐ │ [⚠ Connecting / Offline [Retry]]│ 🔍 Search in chat...            1 / 12  ▲  ▼  ✕       │       ╭──────────╮         │
│ ┃│ 🗨  │ ├────────────────────────────────┼────────────────────────────────────────────────────────┤       │  Avatar  │         │
│ ┃│All │ │ [CHATLIST-03] Chat Row (72px)  │ [CHAT-03] Chat Canvas (wallpaper / tinted bg)          │       │  (76px)  │         │
│  └────┘ │ ╭────╮ Alice Chen        14:22 │                                                        │       ╰──────────╯         │
│         │ │ AC │ Sounds good!       ( 2 )│               ╭──────────────────╮                     │        Alice Chen          │
│    📁   │ ╰────╯                         │               │ [BUBBLE-05] Date │                     │     last seen recently     │
│   Work  │ ██████████████████████████████ │               ╰──────────────────╯                     ├────────────────────────────┤
│   (12)  │ █╭────╮ Rust Team    ✓✓  14:18█│                                                        │ [INFO-03] Metadata Rows    │
│         │ █│ RT │ Shipped v0.2       📌 █│  ╭─────────────────────────────────╮                   │ ℹ  @alice_chen             │
│         │ █╰────╯                       █│  │ [BUBBLE-01] Incoming Bubble     │                   │    Username                │
│         │ ██████████████████████████████ │  │ Hey! Check the new build  14:20 │                   │ 👤 +63 917 ...             │
│         │ ╭────╮ Release Bot 🔇    11:40 │  ╰─────────────────────────────────╯                   │    Phone                   │
│         │ │ RB │ Build passed      (14)  │                                                        │ 🔔 Notifications On        │
│         │ ╰────╯                         │                    ╭─────────────────────────────────╮ ├────────────────────────────┤
│         │                                │                    │ [BUBBLE-02] Outgoing Bubble     │ │ [INFO-04] Shared Tabs      │
│         │                                │                    │ Looks clean! Pushing now  14:22✓✓│ │  Media │ Files │ Links   │
│         │                                │                    ╰─────────────────────────────────╯ │ ━━━━━━━                    │
│         │                                │                                             ╭────╮     │ [INFO-05] Shared List      │
│         │                                │                                             │ ↓  │     │ 🖼 Photo #12 · 240 KB      │
│         │                                │                                    [CHAT-04]╰────╯     │ 🖼 Photo #11 · 180 KB      │
│         │                                ├────────────────────────────────────────────────────────┤                            │
│[RAIL-03]│                                │ [COMPOSER-01] Reply / Edit Context Strip (optional)    │                            │
│    ⚙    │                                │ [COMPOSER-02] Attachment Chips Strip (optional)        │                            │
│ Settings│                                │ [COMPOSER-03] 📎 │ Write a message...             │ ➤ │                            │
└─────────┴────────────────────────────────┴────────────────────────────────────────────────────────┴────────────────────────────┘
```

### 1.2 Medium Mode (`760px <= width <= 1099px`) & Narrow Mode (`width < 760px`)

```text
MEDIUM (760–1099px): [RAIL] hidden; ≡ moves into [CHATLIST-01]; [RAIL-04] horizontal folder tabs; [INFO] overlays right over scrim.
┌──────────────────────────────┬──────────────────────────────────────────────────────┐
│ [CHATLIST-01] ≡ [🔍 Search] ↻│ [CHAT-01]  ╭──╮ Alice Chen                 🔍  ◫  ↻  │
│ [RAIL-04] All (2) │ Work (12)├──────────────────────────────────────────────────────┤
├──────────────────────────────┤                    [CHAT-03]                         │
│ [CHATLIST-03] Chat Rows      │                                                      │
│ ...                          ├──────────────────────────────────────────────────────┤
│                              │ [COMPOSER-03] 📎 │ Write a message...            │ ➤ │
└──────────────────────────────┴──────────────────────────────────────────────────────┘

NARROW (< 760px): Single pane stack (ChatList -> Chat -> Info) with ← Back in [CHAT-01].
┌──────────────────────────────────────┐    ┌──────────────────────────────────────┐
│ [CHATLIST-01] ≡ [ 🔍 Search... ]  ↻  │    │ [CHAT-01] ← ╭──╮ Alice Chen    🔍  ◫ │
│ [RAIL-04] All (2) │ Work │ Channels  │ -> ├──────────────────────────────────────┤
├──────────────────────────────────────┤    │             [CHAT-03]                │
│ [CHATLIST-03] Chat Rows              │    ├──────────────────────────────────────┤
│ ...                                  │    │ [COMPOSER-03] 📎 Write a msg...   ➤  │
└──────────────────────────────────────┘    └──────────────────────────────────────┘
```

---

## 2. Detailed Component Wireframes

### 2.1 Chat List Rows (`[CHATLIST-03]`, height `72px`)

```text
Normal + Unread (unmuted — accent badge)
┌──────────────────────────────────────────────────────────┐
│ ╭────╮  Alice Chen                                14:22  │
│ │ 46 │  Sounds good! See you at 3pm               ( 2 )  │
│ ╰────╯  (GPU-clipped circular avatar or initials)        │
└──────────────────────────────────────────────────────────┘

Active / Selected (full-bleed chat_active fill, white text & inverted pill)
┌──────────────────────────────────────────────────────────┐
│██████████████████████████████████████████████████████████│
│█╭────╮  Rust Core Team                            14:18 █│
│█│ 46 │  Shipped v0.2 desktop build                  📌  █│
│█╰────╯                                                  █│
│██████████████████████████████████████████████████████████│
└──────────────────────────────────────────────────────────┘

Muted + Unread (mute icon + muted grey badge)
┌──────────────────────────────────────────────────────────┐
│ ╭────╮  Release Bot 🔇                            11:40  │
│ │ 46 │  Build #412 passed                         ( 14 ) │
│ ╰────╯                                                   │
└──────────────────────────────────────────────────────────┘

Typing State (preview text in accent color)
┌──────────────────────────────────────────────────────────┐
│ ╭────╮  Design Sync                               09:15  │
│ │ 46 │  typing...                                        │
│ ╰────╯                                                   │
└──────────────────────────────────────────────────────────┘
```

### 2.2 Message Bubbles (`[BUBBLE-*]`, `max_width: 460px`)

```text
[BUBBLE-01] Incoming — Direct Chat / Channel (no redundant avatar or sender title)
  ╭───────────────────────────────────────╮
  │ Sounds good!             14:20 ↩      │  <- inline compact timestamp (<= 40 chars, 1 line)
  ╰───────────────────────────────────────╯
  ^ 4px bottom-left corner (12px on other 3 corners)

[BUBBLE-01G] Incoming — Group Chat (32px sender avatar + peer-colored sender name)
         ╭───────────────────────────────────────────╮
         │ Alice Chen                                │
         │ ┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓ │  <- [BUBBLE-06] Reply quote (3px accent bar)
         │ ┃ Bob                                   ┃ │
         │ ┃ Did you test the cached reload?       ┃ │
         │ ┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛ │
  ╭────╮ │ Yep! Outbound stays on the right now.     │
  │ AC │ │                            edited 14:21 ↩ │
  ╰────╯ └───────────────────────────────────────────╯

[BUBBLE-02] Outgoing — Right-aligned (`bubble_outgoing` fill, 4px bottom-right corner)
                                  ╭───────────────────────────────────────────╮
                                  │ Forwarded from Rust Weekly                │  <- optional forward
                                  │ Nice, pushing the wireframe docs next.    │
                                  │                                14:22 ✓✓ ↩ │  <- ⏱ pending / ✓✓ sent / err
                                  ╰───────────────────────────────────────────┘

[BUBBLE-03] Media / Document Card (inside incoming or outgoing bubble)
  ╭───────────────────────────────────────────╮
  │  ╭────╮  report-v2.pdf                    │  <- 38px accent circle icon button
  │  │ ↓  │  2.4 MB · 64%                     │     (click: PhotoViewer for photo, Download for doc)
  │  ╰────╯                                   │
  │  Check section 2 for details.      14:23  │
  ╰───────────────────────────────────────────╯

[BUBBLE-04] Album Grid (2-column tiles, 140×88px each)
  ╭──────────────────┬──────────────────╮
  │    [ Photo 1 ]   │    [ Photo 2 ]   │
  ├──────────────────┼──────────────────┤
  │    [ Photo 3 ]   │    [ Photo 4 ]   │
  │  Album caption            14:25 ✓✓  │
  ╰──────────────────┴──────────────────╯

[BUBBLE-05] Date Separator / Service Pill / Empty Chat Pill
                    ╭─────────────────╮
                    │   December 22   │   (translucent dark pill, white text)
                    ╰─────────────────╯
```

### 2.3 Composer (`[COMPOSER-*]`)

```text
┌────────────────────────────────────────────────────────────────────────────┐
│ [COMPOSER-01] ↩  ┃  Reply / Edit message                                ✕  │ <- Esc cancels
│                  ┃  Preview of original message...                         │
├────────────────────────────────────────────────────────────────────────────┤
│ [COMPOSER-02] [ 📄 file.pdf ✕ ]  [ 📄 screenshot.png ✕ ]                   │ <- Attachment chips
├────────────────────────────────────────────────────────────────────────────┤
│ [COMPOSER-03]  📎  │ Write a message...                      [offline] │ ➤ │
└────────────────────┴───────────────────────────────────────────────────┴───┘
```

---

## 3. Overlays, Drawer & Modals

### 3.1 Left Navigation Drawer (`[DRAWER-*]`, `280px` over dimmed scrim)

```text
┌──────────────────────────────┬────────────────────────────────────────
│ [DRAWER-01] Header           │  Dimmed Scrim (click or Esc to close)
│  ╭──────╮                  ✕ │
│  │  52  │  (self avatar)     │
│  ╰──────╯                    │
│  Display Name            [⌄] │ <- toggles [DRAWER-02] account list
│  @username / phone           │
├──────────────────────────────┤
│ [DRAWER-02] Accounts (toggle)│
│  ╭──╮ Account 1            ✓ │
│  ╭──╮ Account 2              │
├──────────────────────────────┤
│ [DRAWER-03] Nav Items        │
│  👤  Profile                 │
│  ⚙   Settings                │
│  🌙  Night Mode        [ ● ] │ <- live Day/Night switch
├──────────────────────────────┤
│  🗑  Clear cache             │
│  ℹ   About                   │
│  ↪   Log out                 │
├──────────────────────────────┤
│ [DRAWER-04] Footer           │
│  tgx · v0.2.2                │
└──────────────────────────────┴────────────────────────────────────────
```

### 3.2 Centered Settings Modal (`[SETTINGS-*]`, `420px` wide, `max_height: 600px`)

```text
               ┌──────────────────────────────────────────────┐
               │ [SETTINGS-01] ← Settings                   ✕ │
               ├──────────────────────────────────────────────┤
               │ [SETTINGS-02] Profile Card (Home view)       │
               │   ╭──────╮  Display Name                     │
               │   │  54  │  @username / online               │
               │   ╰──────╯                                   │
               ├──────────────────────────────────────────────┤
               │ [SETTINGS-03] Section List (Home view)       │
               │  👤  Account                              ›  │
               │  🔔  Notifications                        ›  │
               │  🔒  Privacy & Security                   ›  │
               │  🎨  Appearance                    dark   ›  │
               │  💾  Data & Storage                       ›  │
               │  🌐  Language                        en   ›  │
               │  🔌  Network                              ›  │
               │  ℹ   About                       v0.2.2   ›  │
               └──────────────────────────────────────────────┘

Sub-pages (`[SETTINGS-04]`):
- Appearance:    Theme cards [System | Day | Night], 6 Accent Swatches,
                 4 Wallpaper Presets [Default | Sage | Sky | Sand],
                 Font Scale [90% | 100% | 115% | 130%], Reduced Motion switch.
- Notifications: Toggles for Enabled, Message Previews, Sound, Mute All.
- Privacy:       Passcode status + inline error display.
- Data/Storage:  Cache dir, download dir, retention days, limit, Clear Cache button.
- Language:      Live Fluent locale picker with active checkmark.
- Account:       Account label, connection state, session path, Log Out danger button.
- About:         Version, log path, license, known limitations list.
```

### 3.3 Confirmation Modals, Photo Lightbox & Toasts (`[OVERLAY-*]`)

```text
[OVERLAY-01] Confirm Logout / Clear Cache (380px centered modal over scrim)
               ┌──────────────────────────────────────┐
               │ Log out of this account?             │
               │ [✓] Also clear local cache & data    │
               │                  [ Cancel ] [Logout] │
               └──────────────────────────────────────┘

[OVERLAY-02] Photo Viewer Lightbox (full-window dark scrim)
┌──────────────────────────────────────────────────────────────────────┐
│ 1 / 4                                     100%   🔍-   🔍+    ✕      │
│   ‹                    [ Decoded Image ]                         ›   │
└──────────────────────────────────────────────────────────────────────┘

[OVERLAY-03] Toast Stack (bottom-center floating dark pills)
                    ╭────────────────────────────────╮
                    │  Local cache cleared        ✕  │
                    ╰────────────────────────────────╯
```

### 3.4 Boot, Config, Intro, Auth, Lock & Recovery (`[AUTH-*]`)

```text
[AUTH-01] Intro (borderless centered surface)          [AUTH-02] Phone / Code / 2FA (360px column)
┌────────────────────────────────────────────┐         ┌────────────────────────────────────────────┐
│                                  🌙   🌐   │         │ ← Back                                     │
│                 ╭────────╮                 │         │                                            │
│                 │   ➤    │ (84px accent)   │         │             Your Phone Number              │
│                 ╰────────╯                 │         │     Enter your phone number to continue    │
│                tgx Desktop                 │         │     [ error + raw error_detail caption ]   │
│      Fast, native Rust Telegram client.    │         │                                            │
│       ┌────────────────────────────┐       │         │     ┌────────────────────────────────┐     │
│       │     Continue with phone    │       │         │     │ Philippines               +63 ⌄│     │ <- clickable + auto-detects +prefix
│       └────────────────────────────┘       │         │     └────────────────────────────────┘     │
│                                            │         │     ┌────────────────────────────────┐     │
└────────────────────────────────────────────┘         │     │ +63917...                      │     │
                                                       │     └────────────────────────────────┘     │
[AUTH-03] Config (API_ID / API_HASH form)              │     ┌────────────────────────────────┐     │
[AUTH-04] Passcode Lock (72px lock badge + input)      │     │            Continue            │     │
[AUTH-05] Startup Recovery (error box + Retry/Clear)   └────────────────────────────────────────────┘
[AUTH-06] QR Login (`216px` crisp SVG card, countdown, Refresh QR, fallback phone)
[AUTH-07] Email Verification (2-step email address -> email code submit)
```

### 3.5 Post-MVP Chat Enhancements (`[RICH-*]`, `[SCHED-*]`, `[BOT-*]`, `[PLAYER-*]`)

```text
[PLAYER-01] Docked Mini-Player Bar (top of [CHAT-03] when audio/video active)
┌─────────────────────────────────────────────────────────────────────────┐
│ ▶/❚❚  Track Title [████████░░░░░░░░]  01:12 / 03:45     [Vol] [Open] ✕ │
└─────────────────────────────────────────────────────────────────────────┘

[SCHED-01] Scheduled Messages Panel (clock toggle in [CHAT-01])
┌─────────────────────────────────────────────────────────────────────────┐
│ 🕒 Scheduled Messages (2)                                      ↻    ✕   │
│  ┌───────────────────────────────────────────────────────────────────┐  │
│  │ Reminder note · 2026-12-23 09:00 UTC              [Send Now]  ✕  │  │
│  └───────────────────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────────────────┘

[BUBBLE-07] Inline Bot Keyboard (below [BUBBLE-01]/[BUBBLE-02] body)
  ┌─────────────────────┬─────────────────────┐
  │    Approve          │    Docs ↗           │
  └─────────────────────┴─────────────────────┘

[BOT-01..03] Composer Bot Overlays (above [COMPOSER-01])
  • Callback Alert Banner (`callback_alert_banner`)
  • Inline Results Popup (`@bot query` -> `inline_results_popup`)
  • Slash Commands Popup (`/cmd` -> `bot_commands_popup`)
  • Custom Reply Keyboard (`reply_keyboard_view`)

[RICH-01] Formatting Toolbar (`Aa` toggle above [COMPOSER-01])
  [ B ] [ I ] [ U ] [ S ] [ </> ] [ { } ] [ || ] [ > ] [ Link ]   [🕒 Scheduled]

[SCHED-02] Schedule Picker Strip (clock toggle in [COMPOSER-01])
  🕒 Schedule send:  [+15m]  [+1h]  [Tomorrow 09:00]  [mins] [Set]        ✕

[PLAYER-02] Media Viewer Video/Audio Overlay (full-window dark scrim)
┌─────────────────────────────────────────────────────────────────────────┐
│ video.mp4                                           Buffered 84%    ✕   │
│                     [ Live RGBA Video Frame ]                           │
│           [████████████░░░░░░░░░░░░░░░░░░░░] (20-seg scrubber)          │
│     [-10s]   [ Play/Pause ]   [+10s]   00:18 / 01:40   [Vol-] 100% [+]  │
└─────────────────────────────────────────────────────────────────────────┘
```

---

## 4. Design Tokens & Metrics

Defined in [`crates/tgx-desktop/src/theme.rs`](crates/tgx-desktop/src/theme.rs) and [`crates/tgx-desktop/src/desktop/style.rs`](crates/tgx-desktop/src/desktop/style.rs).

| Token | Day Classic (Light) | Night (Dark) | Role |
| --- | --- | --- | --- |
| `rail_background` | `#293A4C` | `#0E1621` | `[RAIL]` background |
| `rail_icon` / `rail_active` | `#8FA1B3` / `#5EB5F7` | `#6C7883` / `#5EB5F7` | `[RAIL]` icons & labels |
| `surface` | `#FFFFFF` | `#17212B` | Sidebars, headers, composer, modals |
| `surface_alt` | `#F1F3F5` | `#242F3D` | Search pill, secondary inputs |
| `surface_hover` | `#F4F5F7` | `#202B36` | Hover states |
| `background` | `#E6EBEE` | `#0E1621` | `[CHAT-03]` canvas default |
| `border` | `#E4E7EB` | `#1F2C3A` | `1px` pane & header dividers |
| `text_primary` / `text_secondary` | `#111827` / `#5B6773` | `#F5F5F5` / `#8A9AA9` | Text hierarchy (WCAG AA `>= 4.5`) |
| `accent` | `#2481CC` | `#5EB5F7` | Links, send button, badges, toggles |
| `chat_active` | `#419FD9` | `#2B5278` | Selected `[CHATLIST-03]` fill |
| `bubble_incoming` / `bubble_outgoing` | `#FFFFFF` / `#EFFDDE` | `#182533` / `#2B5278` | `[BUBBLE-01]` / `[BUBBLE-02]` fill |
| `badge_muted` | `#BFC6CC` | `#3E546A` | Muted unread pill |

| Metric | Value |
| --- | --- |
| `RAIL_WIDTH` | `72px` |
| `CHAT_LIST_WIDTH_WIDE` / `MEDIUM` | `320px` / `280px` |
| `INFO_PANEL_WIDTH` | `300px` |
| `HEADER_HEIGHT` | `52px` |
| `DEFAULT_ROW_HEIGHT` (`[CHATLIST-03]`) | `72px` (`46px` avatar) |
| `MAX_BUBBLE_WIDTH` | `460px` (`12px` / `4px` tail corner radius) |
| `DRAWER_WIDTH` / `SETTINGS_MODAL_WIDTH` | `280px` / `420px` |

---

## 5. Component-ID to Source Code Map

| Tag | Source File | Function(s) |
| --- | --- | --- |
| `[ROOT]` | `crates/tgx-desktop/src/desktop/view.rs` | `view`, `loading_view`, `loading_card` |
| `[MAIN]` | `crates/tgx-desktop/src/desktop/views_main.rs` | `main_view` |
| `[RAIL-01..03]` | `crates/tgx-desktop/src/desktop/views_rail.rs` | `folder_rail`, `rail_folder_item` |
| `[RAIL-04]` | `crates/tgx-desktop/src/desktop/views_rail.rs` | `compact_folder_strip` |
| `[CHATLIST-01..03]` | `crates/tgx-desktop/src/desktop/views_chat_list.rs` | `chat_list_pane`, `chat_row` |
| `[CHAT-01]` | `crates/tgx-desktop/src/desktop/views_chat.rs` | `chat_header` |
| `[CHAT-02]` | `crates/tgx-desktop/src/desktop/views_chat.rs` | `in_chat_search_bar` |
| `[CHAT-03..04]` | `crates/tgx-desktop/src/desktop/views_chat.rs` | `chat_pane`, `message_item` |
| `[BUBBLE-01..06]` | `crates/tgx-desktop/src/desktop/views_chat.rs` | `bubble_row`, `align_bubble`, `bubble_footer`, `album_row` |
| `[BUBBLE-07]` | `crates/tgx-desktop/src/desktop/views_bots.rs` | `inline_keyboard_view` |
| `[RICH-01]` | `crates/tgx-desktop/src/desktop/views_rich_text.rs`, `views_scheduled.rs` | `rich_message_body`, `formatting_toolbar` |
| `[SCHED-01..02]` | `crates/tgx-desktop/src/desktop/views_scheduled.rs` | `scheduled_messages_panel`, `schedule_picker_strip` |
| `[BOT-01..03]` | `crates/tgx-desktop/src/desktop/views_bots.rs` | `composer_bot_overlays`, `bot_commands_popup`, `inline_results_popup`, `reply_keyboard_view`, `callback_alert_banner` |
| `[PLAYER-01..02]` | `crates/tgx-desktop/src/desktop/views_player.rs` | `bubble_media_card`, `mini_player_bar`, `media_viewer_overlay` |
| `[CTX-MENU]` / `[SELECT-TEXT]` | `crates/tgx-desktop/src/desktop/views_context_menu.rs` | `selection_action_bar`, `message_context_menu_overlay`, `select_text_modal`, `forward_picker_modal`, `delete_confirm_modal` |
| `[COMPOSER-01..03]` | `crates/tgx-desktop/src/desktop/views_chat.rs` | `composer_area`, `context_strip` |
| `[INFO-01..05]` | `crates/tgx-desktop/src/desktop/views_info.rs` | `info_panel`, `meta_row`, `tab_button`, `shared_tab_content` |
| `[DRAWER-01..04]` | `crates/tgx-desktop/src/desktop/views_drawer.rs` | `drawer_overlay`, `drawer_row`, `night_mode_row` |
| `[SETTINGS-01..04]` | `crates/tgx-desktop/src/desktop/views_settings.rs` | `settings_modal`, `settings_home_body`, `settings_section_body` |
| `[OVERLAY-01..03]` | `crates/tgx-desktop/src/desktop/views_overlays.rs` | `logout_modal`, `clear_cache_modal`, `photo_viewer_overlay`, `toast_overlay` |
| `[AUTH-01..07]` | `crates/tgx-desktop/src/desktop/views_auth.rs`, `src/qr.rs` | `intro_view`, `auth_view`, `config_view`, `locked_view`, `recovery_view`, `encode_qr_svg` |
| `[ICONS]` | `crates/tgx-desktop/src/desktop/icons.rs` | `Icon`, `icon` |
| `[STYLE]` | `crates/tgx-desktop/src/desktop/style.rs` | `avatar_widget`, `bubble`, `chat_row_button`, `search_pill`, `thin_scrollable` |
| `[ACTIONS]` | `crates/tgx-desktop/src/desktop/actions.rs` | `Desktop::handle_sync_message` |
| `[TASKS]` | `crates/tgx-desktop/src/desktop/tasks.rs` | `bootstrap`, `open_chat`, `send_composer`, `select_folder`, `download_media` |
| `[AVATARS]` | `crates/tgx-runtime/src/avatars.rs` | `cached_avatar_path`, `spawn_avatar_downloads` |
