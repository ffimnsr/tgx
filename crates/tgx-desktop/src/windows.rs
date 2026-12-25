//! Multi-window state and detached window models (TD-412).
//!
//! Pure, deterministic window registry with stable logical window ids,
//! role tracking (main, detached chat, detached account), focus handling,
//! cascade geometry, deduplication, and an app fork helper used by the iced
//! desktop shell to host an independent window state.

use std::collections::BTreeMap;
use std::path::PathBuf;

use tgx_core::model::{AccountId, PeerId};
use tgx_runtime::RuntimeHandle;
use tgx_store::actor::StoreHandle;

use crate::app::{App, BootStatus, ConfigForm, LogoutPrompt, Screen};
use crate::auth::AuthFlow;
use crate::bookmarks::{BookmarkState, BOOKMARK_FILE_NAME};
use crate::local_folders::{LocalFoldersState, LOCAL_FOLDER_FILE_NAME};
use crate::main_state::MainState;
use crate::message_list::ChatHeaderState;
use crate::passcode::PasscodeState;
use crate::platform::PlatformServices;
use crate::settings::{PasscodeEntryState, ProfileEditorState, SettingsState};
use crate::toast::ToastQueue;
use crate::window::{WindowState, MIN_HEIGHT, MIN_WIDTH};

pub const MAX_DETACHED_WINDOWS: usize = 8;
pub const DETACHED_CHAT_WIDTH: u32 = 760;
pub const DETACHED_CHAT_HEIGHT: u32 = 620;
const CASCADE_STEP: i32 = 32;
const CASCADE_BASE: i32 = 40;

/// Stable logical window identifier independent from the windowing backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(pub u64);

/// What a window hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowRole {
    /// Primary application shell with full navigation.
    Main,
    /// Detached chat area bound to one account and peer.
    DetachedChat {
        account_id: Option<AccountId>,
        peer_id: PeerId,
    },
    /// Detached account window with the full main shell for one account.
    DetachedAccount { account_id: AccountId },
}

impl WindowRole {
    pub fn is_main(&self) -> bool {
        matches!(self, Self::Main)
    }

    pub fn is_detached_chat(&self) -> bool {
        matches!(self, Self::DetachedChat { .. })
    }

    pub fn peer_id(&self) -> Option<PeerId> {
        match self {
            Self::Main | Self::DetachedAccount { .. } => None,
            Self::DetachedChat { peer_id, .. } => Some(*peer_id),
        }
    }

    pub fn account_id(&self) -> Option<&AccountId> {
        match self {
            Self::Main => None,
            Self::DetachedChat { account_id, .. } => account_id.as_ref(),
            Self::DetachedAccount { account_id } => Some(account_id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowEntry {
    pub id: WindowId,
    pub role: WindowRole,
    pub geometry: WindowState,
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenWindowOutcome {
    Opened(WindowId),
    Focused(WindowId),
    LimitReached,
}

/// Tracks all application windows and their roles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRegistry {
    main_id: WindowId,
    entries: BTreeMap<WindowId, WindowEntry>,
    focused: WindowId,
    next_id: u64,
}

impl WindowRegistry {
    pub fn new(main_geometry: WindowState) -> Self {
        let main_id = WindowId(1);
        let mut entries = BTreeMap::new();
        entries.insert(
            main_id,
            WindowEntry {
                id: main_id,
                role: WindowRole::Main,
                geometry: main_geometry,
                focused: true,
            },
        );
        Self {
            main_id,
            entries,
            focused: main_id,
            next_id: 2,
        }
    }

    pub fn main_id(&self) -> WindowId {
        self.main_id
    }

    pub fn focused(&self) -> WindowId {
        self.focused
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn detached_count(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| !entry.role.is_main())
            .count()
    }

    pub fn entries(&self) -> impl Iterator<Item = &WindowEntry> {
        self.entries.values()
    }

    pub fn get(&self, id: WindowId) -> Option<&WindowEntry> {
        self.entries.get(&id)
    }

    pub fn role(&self, id: WindowId) -> Option<&WindowRole> {
        self.entries.get(&id).map(|entry| &entry.role)
    }

    pub fn focus(&mut self, id: WindowId) -> bool {
        if !self.entries.contains_key(&id) {
            return false;
        }
        if self.focused == id {
            return true;
        }
        for entry in self.entries.values_mut() {
            entry.focused = entry.id == id;
        }
        self.focused = id;
        true
    }

    /// Close a detached window. The main window is managed by app shutdown.
    pub fn close(&mut self, id: WindowId) -> bool {
        if id == self.main_id {
            return false;
        }
        let Some(removed) = self.entries.remove(&id) else {
            return false;
        };
        if removed.focused || self.focused == id {
            self.focus(self.main_id);
        }
        true
    }

    pub fn update_geometry(&mut self, id: WindowId, geometry: WindowState) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        entry.geometry = geometry;
        true
    }

    /// Defaultcascade geometry for the next detached window.
    pub fn next_detached_geometry(&self) -> WindowState {
        let index = self.detached_count();
        let main = self
            .entries
            .get(&self.main_id)
            .map(|entry| entry.geometry)
            .unwrap_or_default();
        detached_geometry(main, index)
    }

    pub fn detached_chat_window(
        &self,
        account_id: Option<&AccountId>,
        peer_id: PeerId,
    ) -> Option<WindowId> {
        self.entries.values().find_map(|entry| match &entry.role {
            WindowRole::DetachedChat {
                account_id: existing_account,
                peer_id: existing_peer,
            } if *existing_peer == peer_id && existing_account.as_ref() == account_id => {
                Some(entry.id)
            }
            _ => None,
        })
    }

    pub fn detached_account_window(&self, account_id: &AccountId) -> Option<WindowId> {
        self.entries.values().find_map(|entry| match &entry.role {
            WindowRole::DetachedAccount {
                account_id: existing,
            } if existing == account_id => Some(entry.id),
            _ => None,
        })
    }

    pub fn open_detached_chat(
        &mut self,
        account_id: Option<AccountId>,
        peer_id: PeerId,
        geometry: Option<WindowState>,
    ) -> OpenWindowOutcome {
        if let Some(existing) = self.detached_chat_window(account_id.as_ref(), peer_id) {
            self.focus(existing);
            return OpenWindowOutcome::Focused(existing);
        }
        if self.detached_count() >= MAX_DETACHED_WINDOWS {
            return OpenWindowOutcome::LimitReached;
        }
        let geometry = geometry
            .unwrap_or_else(|| self.next_detached_geometry())
            .sanitized();
        let id = self.allocate_id();
        self.insert_detached(
            id,
            WindowRole::DetachedChat {
                account_id,
                peer_id,
            },
            geometry,
        );
        OpenWindowOutcome::Opened(id)
    }

    pub fn open_detached_account(
        &mut self,
        account_id: AccountId,
        geometry: Option<WindowState>,
    ) -> OpenWindowOutcome {
        if let Some(existing) = self.detached_account_window(&account_id) {
            self.focus(existing);
            return OpenWindowOutcome::Focused(existing);
        }
        if self.detached_count() >= MAX_DETACHED_WINDOWS {
            return OpenWindowOutcome::LimitReached;
        }
        let geometry = geometry
            .unwrap_or_else(|| self.next_detached_geometry())
            .sanitized();
        let id = self.allocate_id();
        self.insert_detached(id, WindowRole::DetachedAccount { account_id }, geometry);
        OpenWindowOutcome::Opened(id)
    }

    fn allocate_id(&mut self) -> WindowId {
        let id = WindowId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn insert_detached(&mut self, id: WindowId, role: WindowRole, geometry: WindowState) {
        for entry in self.entries.values_mut() {
            entry.focused = false;
        }
        self.entries.insert(
            id,
            WindowEntry {
                id,
                role,
                geometry,
                focused: true,
            },
        );
        self.focused = id;
    }
}

/// Compute cascade geometry for a detached window based on the main window.
pub fn detached_geometry(main: WindowState, index: usize) -> WindowState {
    let offset = CASCADE_BASE + CASCADE_STEP * index as i32;
    WindowState {
        x: main.x.saturating_add(offset),
        y: main.y.saturating_add(offset),
        width: DETACHED_CHAT_WIDTH,
        height: DETACHED_CHAT_HEIGHT,
        maximized: false,
    }
    .sanitized()
}

impl WindowState {
    fn sanitized(self) -> Self {
        Self {
            width: self.width.max(MIN_WIDTH),
            height: self.height.max(MIN_HEIGHT),
            ..self
        }
    }
}

struct ForkWindowSpec {
    role: WindowRole,
    window: WindowState,
    runtime: Option<RuntimeHandle>,
    store: Option<StoreHandle>,
    session_path: Option<PathBuf>,
    active_account: Option<AccountId>,
    copy_chat_list: bool,
}

impl App {
    /// Fork an independent app state for a detached chat window bound to the
    /// current account and sharing the same runtime/store handles.
    pub fn fork_detached_chat(
        &self,
        account_id: Option<AccountId>,
        peer_id: PeerId,
        window: WindowState,
    ) -> App {
        let account_id = account_id.or_else(|| self.active_account.clone());
        let role = WindowRole::DetachedChat {
            account_id: account_id.clone(),
            peer_id,
        };
        self.fork_window_inner(ForkWindowSpec {
            role,
            window,
            runtime: self.runtime.clone(),
            store: self.store.clone(),
            session_path: self.session_path.clone(),
            active_account: account_id,
            copy_chat_list: true,
        })
    }

    /// Fork an independent app state for a detached account window. The
    /// caller resolves the target account's runtime/store/session handles.
    pub fn fork_detached_account(
        &self,
        account_id: AccountId,
        runtime: RuntimeHandle,
        store: StoreHandle,
        session_path: Option<PathBuf>,
        window: WindowState,
        copy_chat_list: bool,
    ) -> App {
        let role = WindowRole::DetachedAccount {
            account_id: account_id.clone(),
        };
        self.fork_window_inner(ForkWindowSpec {
            role,
            window,
            runtime: Some(runtime),
            store: Some(store),
            session_path,
            active_account: Some(account_id),
            copy_chat_list,
        })
    }

    pub fn window_role(&self) -> &WindowRole {
        &self.window_role
    }

    fn fork_window_inner(&self, spec: ForkWindowSpec) -> App {
        let ForkWindowSpec {
            role,
            window,
            runtime,
            store,
            session_path,
            active_account,
            copy_chat_list,
        } = spec;
        let same_account = active_account == self.active_account;
        let mut main = MainState::new(window.width);
        main.apply_width(window.width);
        if copy_chat_list {
            main.chat_list = self.main.chat_list.clone();
            main.history_cache = self.main.history_cache.clone();
            main.downloads = self.main.downloads.clone();
            main.folder_id = self.main.folder_id;
        }
        if let Some(self_peer_id) = self.self_peer.as_ref().map(|peer| peer.id).or_else(|| {
            active_account
                .as_ref()
                .and_then(|id| id.0.parse::<i64>().ok())
                .map(PeerId)
        }) {
            main.chat_pane.set_self_peer_id(self_peer_id);
        }
        main.header = ChatHeaderState::default();
        main.composer.clear_peer();

        let mut accounts = self.accounts.clone();
        for record in &mut accounts {
            record.is_active = active_account
                .as_ref()
                .is_some_and(|id| record.account_id.to_string() == id.0);
        }
        let mut app = App {
            screen: Screen::Main,
            boot_status: BootStatus::Ready,
            config_path: self.config_path.clone(),
            quick_settings_path: self.quick_settings_path.clone(),
            passcode_path: self.passcode_path.clone(),
            passcode: PasscodeState::new(self.passcode_path.clone()),
            screen_after_unlock: None,
            account_manager: None,
            account_switcher: self.account_switcher.clone(),
            boot_started_at: std::time::Instant::now(),
            first_cached_paint_at: self.first_cached_paint_at,
            config: self.config.clone(),
            config_form: ConfigForm::default(),
            intro: self.intro.clone(),
            auth: AuthFlow::new(),
            runtime,
            store,
            accounts,
            active_account,
            session_path,
            session_revoked_notice: self.session_revoked_notice,
            logout: LogoutPrompt::default(),
            last_request_id: None,
            main,
            theme: self.theme.clone(),
            window,
            window_state_path: self.window_state_path.clone(),
            recovery: None,
            should_quit: false,
            cache_root: self.cache_root.clone(),
            media_cache: self.media_cache.clone(),
            settings_state: SettingsState::new(),
            profile: if same_account {
                self.profile.clone()
            } else {
                ProfileEditorState::default()
            },
            appearance: self.appearance.clone(),
            notification_settings: self.notification_settings.clone(),
            notification_dispatcher: self.notification_dispatcher.clone(),
            storage: self.storage.clone(),
            bookmarks: BookmarkState::load(self.config_path.with_file_name(BOOKMARK_FILE_NAME)),
            local_folders: LocalFoldersState::load(
                self.config_path.with_file_name(LOCAL_FOLDER_FILE_NAME),
            ),
            locale_catalog: self.locale_catalog.clone(),
            toasts: ToastQueue::default(),
            platform: PlatformServices::default(),
            sessions: if same_account {
                self.sessions.clone()
            } else {
                Vec::new()
            },
            pending_session_termination: None,
            passcode_entry: PasscodeEntryState::default(),
            self_peer: if same_account {
                self.self_peer.clone()
            } else {
                None
            },
            pending_external_link: None,
            pending_link_resolution: None,
            deep_link_notice: None,
            window_role: role,
        };
        app.sync_account_switcher();
        app.sync_local_folders_to_chat_list();
        app
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{Dialog, Peer, PeerKind};

    fn main_geometry() -> WindowState {
        WindowState {
            x: 100,
            y: 120,
            width: 1200,
            height: 800,
            maximized: false,
        }
    }

    fn app_with_chat() -> App {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new_booting(dir.path().join("config.toml"));
        app.screen = Screen::Main;
        app.active_account = Some(AccountId("7".into()));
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

    #[test]
    fn detached_chat_deduplicates_and_uses_cascade_geometry() {
        let mut registry = WindowRegistry::new(main_geometry());
        let geometry = registry.next_detached_geometry();
        assert_eq!(geometry.width, DETACHED_CHAT_WIDTH);
        assert_eq!(geometry.height, DETACHED_CHAT_HEIGHT);
        assert_eq!(geometry.x, 140);
        assert_eq!(geometry.y, 160);

        let opened = registry.open_detached_chat(Some(AccountId("1".into())), PeerId(10), None);
        let OpenWindowOutcome::Opened(first_id) = opened else {
            panic!("expected opened window");
        };
        assert_eq!(registry.detached_count(), 1);
        assert_eq!(registry.focused(), first_id);
        assert_eq!(
            registry.role(first_id),
            Some(&WindowRole::DetachedChat {
                account_id: Some(AccountId("1".into())),
                peer_id: PeerId(10),
            })
        );

        let second = registry.open_detached_chat(Some(AccountId("1".into())), PeerId(10), None);
        assert_eq!(second, OpenWindowOutcome::Focused(first_id));
        assert_eq!(registry.detached_count(), 1);

        // Another account detaching the same peer is a distinct window.
        let other_account =
            registry.open_detached_chat(Some(AccountId("2".into())), PeerId(10), None);
        assert!(matches!(other_account, OpenWindowOutcome::Opened(_)));
        assert_eq!(registry.detached_count(), 2);
    }

    #[test]
    fn detached_account_deduplicates_and_close_refocuses_main() {
        let mut registry = WindowRegistry::new(main_geometry());
        let opened = registry.open_detached_account(AccountId("1".into()), None);
        let OpenWindowOutcome::Opened(id) = opened else {
            panic!("expected opened account window");
        };
        assert_eq!(
            registry.open_detached_account(AccountId("1".into()), None),
            OpenWindowOutcome::Focused(id)
        );
        assert_eq!(registry.detached_count(), 1);
        assert!(!registry.close(registry.main_id()));
        assert!(registry.close(id));
        assert_eq!(registry.focused(), registry.main_id());
        assert_eq!(registry.detached_count(), 0);
        assert!(!registry.close(id));
    }

    #[test]
    fn detached_window_limit_is_enforced() {
        let mut registry = WindowRegistry::new(main_geometry());
        for index in 0..MAX_DETACHED_WINDOWS {
            assert!(matches!(
                registry.open_detached_chat(None, PeerId(index as i64 + 1), None),
                OpenWindowOutcome::Opened(_)
            ));
        }
        assert_eq!(
            registry.open_detached_chat(None, PeerId(999), None),
            OpenWindowOutcome::LimitReached
        );
        assert_eq!(
            registry.open_detached_account(AccountId("9".into()), None),
            OpenWindowOutcome::LimitReached
        );
        assert_eq!(registry.len(), MAX_DETACHED_WINDOWS + 1);
    }

    #[test]
    fn focus_and_geometry_tracking_update_registry() {
        let mut registry = WindowRegistry::new(main_geometry());
        let OpenWindowOutcome::Opened(first) = registry.open_detached_chat(None, PeerId(1), None)
        else {
            panic!("expected opened window");
        };
        let OpenWindowOutcome::Opened(second) = registry.open_detached_chat(None, PeerId(2), None)
        else {
            panic!("expected opened window");
        };
        assert!(registry.focus(first));
        assert_eq!(registry.focused(), first);
        assert!(matches!(
            registry.get(first),
            Some(WindowEntry { focused: true, .. })
        ));
        assert!(matches!(
            registry.get(second),
            Some(WindowEntry { focused: false, .. })
        ));
        let geometry = WindowState {
            x: 10,
            y: 20,
            width: 700,
            height: 500,
            maximized: false,
        };
        assert!(registry.update_geometry(second, geometry));
        assert_eq!(registry.get(second).unwrap().geometry, geometry);
        assert!(!registry.update_geometry(WindowId(999), geometry));
    }

    #[test]
    fn fork_detached_chat_has_independent_state_and_shared_storage() {
        let base = app_with_chat();
        let window = detached_geometry(main_geometry(), 0);
        let mut fork = base.fork_detached_chat(Some(AccountId("7".into())), PeerId(42), window);
        assert_eq!(fork.screen, Screen::Main);
        assert_eq!(fork.window, window);
        assert_eq!(
            fork.window_role,
            WindowRole::DetachedChat {
                account_id: Some(AccountId("7".into())),
                peer_id: PeerId(42),
            }
        );
        assert!(fork.main.chat_list.dialog(PeerId(42)).is_some());
        assert_eq!(fork.active_account, base.active_account);
        assert_eq!(fork.store.is_some(), base.store.is_some());
        assert_eq!(fork.runtime.is_some(), base.runtime.is_some());

        // Mutating the forked chat state must not affect the base window.
        fork.main.chat_pane.select(PeerId(42));
        assert!(base.main.chat_pane.peer_id.is_none());
        assert!(fork.main.chat_pane.peer_id == Some(PeerId(42)));
    }

    #[test]
    fn detached_account_fork_can_start_with_fresh_main_state() {
        let base = app_with_chat();
        let window = detached_geometry(main_geometry(), 1);
        let fork = base.fork_window_inner(ForkWindowSpec {
            role: WindowRole::DetachedAccount {
                account_id: AccountId("8".into()),
            },
            window,
            runtime: None,
            store: None,
            session_path: Some(PathBuf::from("/tmp/session-8")),
            active_account: Some(AccountId("8".into())),
            copy_chat_list: false,
        });
        assert!(fork.main.chat_list.dialog(PeerId(42)).is_none());
        assert_eq!(fork.active_account, Some(AccountId("8".into())));
        assert!(fork.self_peer.is_none());
        assert_eq!(
            fork.window_role,
            WindowRole::DetachedAccount {
                account_id: AccountId("8".into())
            }
        );
    }
}
