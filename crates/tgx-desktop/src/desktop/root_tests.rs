use std::collections::HashMap;

use tgx_core::model::{AccountId, Dialog, FolderId, Peer, PeerKind};

use super::*;
use crate::desktop::DesktopPaths;

#[test]
fn embedded_app_icon_decodes_to_window_icon() {
    let decoded = image::load_from_memory(APP_ICON_BYTES).unwrap().to_rgba8();
    assert_eq!(decoded.dimensions(), (256, 256));
    assert_eq!(decoded.get_pixel(128, 16).0, [0xE1, 0x1D, 0x48, 0xFF]);
    assert!(app_icon().is_some());
}

#[test]
fn window_settings_disable_auto_close_and_keep_min_size() {
    let settings = window_settings(WindowState {
        x: 12,
        y: 34,
        width: 700,
        height: 560,
        maximized: false,
    });
    assert!(!settings.exit_on_close_request);
    assert_eq!(settings.size, iced::Size::new(700.0, 560.0));
    assert_eq!(
        settings.min_size,
        Some(iced::Size::new(
            MIN_WINDOW_WIDTH as f32,
            MIN_WINDOW_HEIGHT as f32,
        ))
    );
    assert!(settings.icon.is_some());
}

fn app_with_chat(config_path: std::path::PathBuf) -> App {
    let mut app = App::new_booting(config_path);
    app.screen = Screen::Main;
    app.active_account = Some(AccountId("1".into()));
    let peer = Peer {
        id: PeerId(42),
        kind: PeerKind::User,
        username: Some("ada".into()),
        display_name: "Ada".into(),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    };
    let dialog = Dialog {
        peer_id: PeerId(42),
        folder_id: None,
        pinned: false,
        unread_count: 1,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        last_message_id: None,
        last_message_date: None,
        mute_until: None,
        sort_key: 1,
    };
    app.main.chat_list.apply_dialogs(vec![dialog], vec![peer]);
    app
}

fn test_root() -> Root {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let app = app_with_chat(config_path.clone());
    let paths = DesktopPaths {
        config_path,
        db_path: dir.path().join("store.db"),
        session_path: dir.path().join("session"),
        cache_root: None,
    };
    let main = Desktop::new_detached(app, paths, 720);
    Root {
        main,
        main_window: iced::window::Id::unique(),
        registry: WindowRegistry::new(WindowState {
            x: 100,
            y: 100,
            width: 1200,
            height: 800,
            maximized: false,
        }),
        secondary: HashMap::new(),
    }
}

#[test]
fn chat_list_search_tabs_and_debounce_tick_wire_through_desktop() {
    let mut root = test_root();
    let _ = root.main.update(Message::ChatSearch("ada".to_string()));
    assert_eq!(
        root.main.app().unwrap().main.chat_list.search().query(),
        "ada"
    );
    assert_eq!(
        root.main.app().unwrap().main.chat_list.search_tab(),
        tgx_desktop::chat_list::ChatSearchTab::Chats
    );
    assert!(root.main.needs_housekeeping_tick());

    let _ = root.main.update(Message::ChatSearchTab(
        tgx_desktop::chat_list::ChatSearchTab::Channels,
    ));
    assert_eq!(
        root.main.app().unwrap().main.chat_list.search_tab(),
        tgx_desktop::chat_list::ChatSearchTab::Channels
    );
    assert_eq!(root.main.app().unwrap().main.chat_list.row_count(), 0);

    let _ = root.main.update(Message::ChatSearchTab(
        tgx_desktop::chat_list::ChatSearchTab::Chats,
    ));
    assert_eq!(root.main.app().unwrap().main.chat_list.row_count(), 1);

    let _ = root.main.update(Message::ClearChatSearch);
    assert!(!root.main.needs_housekeeping_tick());
}

#[test]
fn opening_chat_row_in_new_window_creates_independent_window_and_dedupes() {
    let mut root = test_root();
    let _ = root.update(Message::OpenChatListContextMenu(PeerId(42), Some((20, 30))));
    assert!(root.main.app().unwrap().main.chat_list_menu.is_some());
    let _ = root.update(Message::OpenChatInNewWindow(PeerId(42)));
    assert_eq!(root.secondary.len(), 1);
    assert_eq!(root.registry.detached_count(), 1);
    assert!(root.main.app().unwrap().main.chat_list_menu.is_none());

    let (window_id, sw) = root.secondary.iter().next().unwrap();
    assert!(matches!(
        sw.role,
        WindowRole::DetachedChat {
            peer_id: PeerId(42),
            ..
        }
    ));
    assert_eq!(
        sw.desktop.app().unwrap().main.chat_pane.peer_id,
        Some(PeerId(42))
    );
    assert_eq!(sw.desktop.app().unwrap().main.chat_list_menu, None);
    assert_eq!(root.title(*window_id), "Ada — tgx");
    assert_eq!(
        sw.desktop.app().unwrap().window_role.peer_id(),
        Some(PeerId(42))
    );

    // Opening the same chat again focuses the existing window.
    let _ = root.update(Message::OpenChatInNewWindow(PeerId(42)));
    assert_eq!(root.secondary.len(), 1);
    let logical = root.registry.main_id();
    assert!(root.registry.focus(logical));

    // Closing the detached window removes it from the registry and map.
    let window_id = *root.secondary.keys().next().unwrap();
    let _ = root.update(Message::WindowCloseRequestedFor(window_id));
    assert!(root.secondary.is_empty());
    assert_eq!(root.registry.detached_count(), 0);
}

#[test]
fn detached_window_resize_and_close_keep_layout_and_registry_in_sync() {
    let mut root = test_root();
    let _ = root.update(Message::OpenChatInNewWindow(PeerId(42)));
    let (window_id, _) = root
        .secondary
        .iter()
        .next()
        .map(|(id, sw)| (*id, sw.logical_id))
        .unwrap();
    let logical = root.secondary.get(&window_id).unwrap().logical_id;
    let _ = root.update(Message::WindowResizedFor(window_id, 900, 640));
    let sw = root.secondary.get(&window_id).unwrap();
    assert_eq!(sw.geometry.width, 900);
    assert_eq!(sw.geometry.height, 640);
    assert_eq!(sw.desktop.app().unwrap().window.width, 900);
    assert_eq!(root.registry.get(logical).unwrap().geometry.width, 900);

    // Narrow detached chat windows route Back to closing the window.
    let _ = root.update(Message::WindowResizedFor(window_id, 500, 500));
    let _ = root.update(Message::Secondary(window_id, Box::new(Message::MainBack)));
    assert!(root.secondary.is_empty());
    assert_eq!(root.registry.detached_count(), 0);
}

#[test]
fn chat_list_menu_messages_open_close_and_run_actions() {
    let mut root = test_root();
    let _ = root
        .main
        .update(Message::OpenChatListContextMenu(PeerId(42), Some((10, 12))));
    let menu = root
        .main
        .app()
        .unwrap()
        .main
        .chat_list_menu
        .clone()
        .unwrap();
    assert_eq!(menu.peer_id, PeerId(42));
    assert_eq!(menu.anchor, Some((10, 12)));
    let _ = root.main.update(Message::RunChatContextAction(
        PeerId(42),
        tgx_desktop::chat_list::ChatContextAction::MarkRead,
    ));
    assert!(root.main.app().unwrap().main.chat_list_menu.is_none());
    let _ = root
        .main
        .update(Message::OpenChatListContextMenu(PeerId(42), None));
    let _ = root.main.update(Message::EscapePressed);
    assert!(root.main.app().unwrap().main.chat_list_menu.is_none());
}

#[test]
fn chat_list_folder_submenu_toggles_and_selection_closes_menu() {
    let mut root = test_root();
    let _ = root
        .main
        .update(Message::OpenChatListContextMenu(PeerId(42), Some((10, 12))));
    let _ = root.main.update(Message::ToggleChatListFolderSubmenu);
    assert!(
        root.main
            .app()
            .unwrap()
            .main
            .chat_list_menu
            .as_ref()
            .unwrap()
            .folder_menu_open
    );
    let _ = root.main.update(Message::ToggleChatListFolderSubmenu);
    assert!(
        !root
            .main
            .app()
            .unwrap()
            .main
            .chat_list_menu
            .as_ref()
            .unwrap()
            .folder_menu_open
    );
    let _ = root.main.update(Message::ToggleChatListFolderSubmenu);
    let _ = root
        .main
        .update(Message::ToggleChatListFolder(PeerId(42), FolderId(2)));
    assert!(root.main.app().unwrap().main.chat_list_menu.is_none());
}
