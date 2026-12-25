//! Multi-window root shell for the iced daemon: owns the primary window,
//! detached chat/account windows, per-window runtime event routing, and
//! window-close/resize/focus handling (TD-412).

use std::collections::HashMap;
use std::time::Instant;

use iced::keyboard::key::Named;
use iced::keyboard::{Event as KeyEvent, Key};
use iced::{Element, Subscription, Task, Theme};

use tgx_core::api::ConnectionState;
use tgx_core::model::{AccountId, PeerId};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::{VirtualList, DEFAULT_MESSAGE_ESTIMATE};
use tgx_desktop::theme::SystemTheme;
use tgx_desktop::window::WindowState;
use tgx_desktop::windows::{
    OpenWindowOutcome, WindowId as LogicalWindowId, WindowRegistry, WindowRole,
    MAX_DETACHED_WINDOWS,
};
use tgx_desktop::{App, Screen};

use super::{
    subscriptions, views_main, Desktop, DesktopPaths, InfoTab, Message, WindowKey,
    HOUSEKEEPING_INTERVAL, MESSAGE_OVERSCAN, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
};

const APP_ICON_BYTES: &[u8] = include_bytes!("../../assets/tgx.png");

pub(crate) fn app_icon() -> Option<iced::window::Icon> {
    let decoded = image::load_from_memory(APP_ICON_BYTES).ok()?.into_rgba8();
    let (width, height) = decoded.dimensions();
    iced::window::icon::from_rgba(decoded.into_raw(), width, height).ok()
}

fn window_settings(geometry: WindowState) -> iced::window::Settings {
    iced::window::Settings {
        size: iced::Size::new(geometry.width as f32, geometry.height as f32),
        min_size: Some(iced::Size::new(
            MIN_WINDOW_WIDTH as f32,
            MIN_WINDOW_HEIGHT as f32,
        )),
        position: iced::window::Position::Specific(iced::Point::new(
            geometry.x as f32,
            geometry.y as f32,
        )),
        icon: app_icon(),
        exit_on_close_request: false,
        #[cfg(target_os = "linux")]
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: "tgx".to_string(),
            ..Default::default()
        },
        ..Default::default()
    }
}

struct SecondaryWindow {
    desktop: Box<Desktop>,
    logical_id: LogicalWindowId,
    role: WindowRole,
    geometry: WindowState,
}

pub struct Root {
    main: Desktop,
    main_window: iced::window::Id,
    registry: WindowRegistry,
    secondary: HashMap<iced::window::Id, SecondaryWindow>,
}

impl Root {
    pub fn boot() -> (Self, Task<Message>) {
        let (main, main_task) = Desktop::boot();
        let geometry = main.app.as_ref().map(|app| app.window).unwrap_or_default();
        let (main_window, open_task) = iced::window::open(window_settings(geometry));
        let registry = WindowRegistry::new(geometry);
        let state = Self {
            main,
            main_window,
            registry,
            secondary: HashMap::new(),
        };
        let task = Task::batch([open_task.map(|_| Message::Noop), main_task]);
        (state, task)
    }

    pub fn title(&self, window: iced::window::Id) -> String {
        if window == self.main_window {
            return self.main.title();
        }
        let Some(sw) = self.secondary.get(&window) else {
            return "tgx".to_string();
        };
        match &sw.role {
            WindowRole::Main => self.main.title(),
            WindowRole::DetachedChat { peer_id, .. } => {
                let name = sw
                    .desktop
                    .app
                    .as_ref()
                    .and_then(|app| {
                        app.main
                            .chat_list
                            .peer(*peer_id)
                            .map(|peer| peer.display_name.clone())
                            .or_else(|| {
                                (!app.main.header.title.is_empty())
                                    .then(|| app.main.header.title.clone())
                            })
                    })
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| format!("Chat {}", peer_id.0));
                format!("{name} — tgx")
            }
            WindowRole::DetachedAccount { account_id } => {
                let label = sw
                    .desktop
                    .app
                    .as_ref()
                    .and_then(|app| {
                        app.accounts
                            .iter()
                            .find(|account| account.account_id.to_string() == account_id.0)
                            .map(|account| account.label.clone())
                    })
                    .filter(|label| !label.trim().is_empty())
                    .unwrap_or_else(|| format!("Account {}", account_id.0));
                format!("{label} — tgx")
            }
        }
    }

    pub fn theme(&self, window: iced::window::Id) -> Theme {
        if window == self.main_window {
            return self.main.theme();
        }
        self.secondary
            .get(&window)
            .map(|sw| sw.desktop.theme())
            .unwrap_or_else(|| self.main.theme())
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = Vec::new();
        let mut runtimes: HashMap<usize, tgx_runtime::RuntimeHandle> = HashMap::new();
        if let Some(runtime) = self.main.app.as_ref().and_then(|app| app.runtime.clone()) {
            runtimes.insert(runtime.subscription_id(), runtime);
        }
        for sw in self.secondary.values() {
            if let Some(runtime) = sw.desktop.app.as_ref().and_then(|app| app.runtime.clone()) {
                runtimes.entry(runtime.subscription_id()).or_insert(runtime);
            }
        }
        for (runtime_id, runtime) in runtimes {
            subs.push(subscriptions::runtime_events(runtime).with(runtime_id).map(
                |(runtime_id, message)| match message {
                    Message::RuntimeEvents(events) => {
                        Message::RuntimeEventsFor { runtime_id, events }
                    }
                    other => other,
                },
            ));
        }

        subs.push(subscriptions::decoded_images());

        let needs_tick = self.main.needs_housekeeping_tick()
            || self
                .secondary
                .values()
                .any(|sw| sw.desktop.needs_housekeeping_tick());
        if needs_tick {
            subs.push(iced::time::every(HOUSEKEEPING_INTERVAL).map(|_| Message::Tick));
        }
        let needs_shimmer = self.main.needs_shimmer_tick()
            || self
                .secondary
                .values()
                .any(|sw| sw.desktop.needs_shimmer_tick());
        if needs_shimmer {
            subs.push(
                iced::time::every(super::shimmer::TICK_INTERVAL).map(|_| Message::ShimmerTick),
            );
        }

        if self.main.media_viewer_open {
            if let Some((pipeline_id, rx)) = self.main.player.video_frame_subscription() {
                subs.push(subscriptions::video_frames(pipeline_id, rx));
            }
        }
        for (window_id, sw) in &self.secondary {
            if !sw.desktop.media_viewer_open {
                continue;
            }
            if let Some((pipeline_id, rx)) = sw.desktop.player.video_frame_subscription() {
                let window_id = *window_id;
                subs.push(
                    subscriptions::video_frames(pipeline_id, rx)
                        .with(window_id)
                        .map(|(window_id, message)| {
                            Message::Secondary(window_id, Box::new(message))
                        }),
                );
            }
        }

        subs.push(iced::system::theme_changes().map(|mode| match mode {
            iced::theme::Mode::Dark => Message::OsThemeChanged(SystemTheme::Dark),
            _ => Message::OsThemeChanged(SystemTheme::Light),
        }));
        subs.push(iced::event::listen_with(
            |event, _status, window_id| match event {
                iced::Event::Window(iced::window::Event::Resized(size)) => {
                    Some(Message::WindowResizedFor(
                        window_id,
                        size.width.round() as u32,
                        size.height.round() as u32,
                    ))
                }
                iced::Event::Window(iced::window::Event::CloseRequested) => {
                    Some(Message::WindowCloseRequestedFor(window_id))
                }
                iced::Event::Window(iced::window::Event::Closed) => {
                    Some(Message::WindowClosedFor(window_id))
                }
                iced::Event::Window(iced::window::Event::Focused) => {
                    Some(Message::WindowFocusedFor(window_id))
                }
                iced::Event::Keyboard(KeyEvent::KeyPressed {
                    key: Key::Named(Named::Tab),
                    ..
                }) => Some(Message::WindowKeyFor(
                    window_id,
                    WindowKey::AutocompleteAccept,
                )),
                iced::Event::Keyboard(KeyEvent::KeyPressed {
                    key: Key::Named(Named::ArrowDown),
                    ..
                }) => Some(Message::WindowKeyFor(
                    window_id,
                    WindowKey::AutocompleteNext,
                )),
                iced::Event::Keyboard(KeyEvent::KeyPressed {
                    key: Key::Named(Named::ArrowUp),
                    ..
                }) => Some(Message::WindowKeyFor(
                    window_id,
                    WindowKey::AutocompletePrev,
                )),
                iced::Event::Keyboard(KeyEvent::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::WindowKeyFor(window_id, WindowKey::Escape)),
                _ => None,
            },
        ));

        Subscription::batch(subs)
    }

    pub fn view(&self, window: iced::window::Id) -> Element<'_, Message> {
        if window == self.main_window {
            return self.main.view();
        }
        let Some(sw) = self.secondary.get(&window) else {
            return self.main.view();
        };
        let detached_chat = matches!(sw.role, WindowRole::DetachedChat { .. });
        let content = match sw.desktop.app() {
            Some(app) if detached_chat && app.screen == Screen::Main => {
                let palette = app.theme.palette();
                views_main::detached_chat_view(&sw.desktop, app, &palette)
            }
            _ => sw.desktop.view(),
        };
        content.map(move |message| Message::Secondary(window, Box::new(message)))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenChatInNewWindow(peer_id) => self.open_chat_window(None, peer_id),
            Message::OpenAccountInNewWindow(account_id) => self.open_account_window(account_id),
            Message::Secondary(window_id, inner) => self.update_secondary(window_id, *inner),
            Message::WindowResizedFor(window_id, width, height) => {
                self.resize_window(window_id, width, height)
            }
            Message::WindowCloseRequestedFor(window_id) => {
                if window_id == self.main_window {
                    self.main.update(Message::CloseRequested)
                } else {
                    self.close_secondary_window(window_id)
                }
            }
            Message::WindowClosedFor(window_id) => {
                if window_id != self.main_window {
                    self.forget_secondary_window(window_id);
                }
                Task::none()
            }
            Message::WindowFocusedFor(window_id) => {
                if let Some(logical) = self.logical_id(window_id) {
                    self.registry.focus(logical);
                }
                Task::none()
            }
            Message::WindowKeyFor(window_id, key) => {
                let inner = match key {
                    WindowKey::AutocompleteAccept => Message::AutocompleteAccept,
                    WindowKey::AutocompleteNext => Message::AutocompleteNext,
                    WindowKey::AutocompletePrev => Message::AutocompletePrev,
                    WindowKey::Escape => Message::EscapePressed,
                };
                if window_id == self.main_window {
                    self.main.update(inner)
                } else {
                    self.update_secondary(window_id, inner)
                }
            }
            Message::RuntimeEventsFor { runtime_id, events } => {
                self.dispatch_runtime_events(runtime_id, events)
            }
            Message::RuntimeEvents(events) => {
                let mut tasks = vec![self.main.update(Message::RuntimeEvents(events.clone()))];
                for (window_id, sw) in self.secondary.iter_mut() {
                    let task = sw.desktop.update(Message::RuntimeEvents(events.clone()));
                    tasks.push(wrap_secondary_task(*window_id, task));
                }
                Task::batch(tasks)
            }
            Message::Tick | Message::ShimmerTick | Message::ImageDecoded => self.fanout(message),
            Message::OsThemeChanged(mode) => self.fanout(Message::OsThemeChanged(mode)),
            Message::Exit => {
                for sw in self.secondary.values_mut() {
                    sw.desktop.player.stop();
                }
                iced::exit()
            }
            other => {
                let previous_theme = self.main.app.as_ref().map(|app| app.theme.clone());
                let task = self.main.update(other);
                let changed_theme = match (previous_theme, self.main.app.as_ref()) {
                    (Some(previous), Some(app)) if previous != app.theme => Some(app.theme.clone()),
                    _ => None,
                };
                if let Some(theme) = changed_theme {
                    for sw in self.secondary.values_mut() {
                        if let Some(app) = sw.desktop.app.as_mut() {
                            app.theme = theme.clone();
                        }
                    }
                }
                task
            }
        }
    }

    fn fanout(&mut self, message: Message) -> Task<Message> {
        let mut tasks = vec![self.main.update(message.clone())];
        for (window_id, sw) in self.secondary.iter_mut() {
            let task = sw.desktop.update(message.clone());
            tasks.push(wrap_secondary_task(*window_id, task));
        }
        Task::batch(tasks)
    }

    fn dispatch_runtime_events(
        &mut self,
        runtime_id: usize,
        events: Vec<tgx_core::api::Event>,
    ) -> Task<Message> {
        let mut tasks = Vec::new();
        if self.runtime_id(self.main_window) == Some(runtime_id) {
            tasks.push(self.main.update(Message::RuntimeEvents(events.clone())));
        }
        for (window_id, sw) in self.secondary.iter_mut() {
            if sw
                .desktop
                .app
                .as_ref()
                .and_then(|app| app.runtime.as_ref())
                .map(|runtime| runtime.subscription_id())
                == Some(runtime_id)
            {
                let task = sw.desktop.update(Message::RuntimeEvents(events.clone()));
                tasks.push(wrap_secondary_task(*window_id, task));
            }
        }
        Task::batch(tasks)
    }

    fn runtime_id(&self, window_id: iced::window::Id) -> Option<usize> {
        if window_id == self.main_window {
            return self
                .main
                .app
                .as_ref()
                .and_then(|app| app.runtime.as_ref())
                .map(|runtime| runtime.subscription_id());
        }
        self.secondary
            .get(&window_id)
            .and_then(|sw| sw.desktop.app.as_ref())
            .and_then(|app| app.runtime.as_ref())
            .map(|runtime| runtime.subscription_id())
    }

    fn logical_id(&self, window_id: iced::window::Id) -> Option<LogicalWindowId> {
        if window_id == self.main_window {
            return Some(self.registry.main_id());
        }
        self.secondary.get(&window_id).map(|sw| sw.logical_id)
    }

    fn update_secondary(&mut self, window_id: iced::window::Id, inner: Message) -> Task<Message> {
        let Some(role) = self.secondary.get(&window_id).map(|sw| sw.role.clone()) else {
            return Task::none();
        };
        match inner {
            Message::CloseRequested => self.close_secondary_window(window_id),
            Message::MainBack if role.is_detached_chat() => self.close_secondary_window(window_id),
            Message::OpenChatInNewWindow(peer_id) => {
                self.open_chat_window(Some(window_id), peer_id)
            }
            Message::OpenAccountInNewWindow(account_id) => self.open_account_window(account_id),
            other => {
                let Some(sw) = self.secondary.get_mut(&window_id) else {
                    return Task::none();
                };
                let task = sw.desktop.update(other);
                wrap_secondary_task(window_id, task)
            }
        }
    }

    fn resize_window(
        &mut self,
        window_id: iced::window::Id,
        width: u32,
        height: u32,
    ) -> Task<Message> {
        if window_id == self.main_window {
            let logical_id = self.registry.main_id();
            let geometry = self.registry.get(logical_id).map(|entry| WindowState {
                width: width.max(MIN_WINDOW_WIDTH),
                height: height.max(MIN_WINDOW_HEIGHT),
                ..entry.geometry
            });
            if let Some(geometry) = geometry {
                self.registry.update_geometry(logical_id, geometry);
            }
            return self.main.update(Message::WindowResized(width, height));
        }
        let Some(sw) = self.secondary.get(&window_id) else {
            return Task::none();
        };
        let logical_id = sw.logical_id;
        let geometry = sw.geometry;
        let updated = WindowState {
            width: width.max(MIN_WINDOW_WIDTH),
            height: height.max(MIN_WINDOW_HEIGHT),
            ..geometry
        };
        self.registry.update_geometry(logical_id, updated);
        let Some(sw) = self.secondary.get_mut(&window_id) else {
            return Task::none();
        };
        sw.geometry = updated;
        let task = sw.desktop.update(Message::WindowResized(width, height));
        wrap_secondary_task(window_id, task)
    }

    fn close_secondary_window(&mut self, window_id: iced::window::Id) -> Task<Message> {
        if self.forget_secondary_window(window_id) {
            iced::window::close(window_id)
        } else {
            Task::none()
        }
    }

    fn forget_secondary_window(&mut self, window_id: iced::window::Id) -> bool {
        let Some(mut sw) = self.secondary.remove(&window_id) else {
            return false;
        };
        sw.desktop.player.stop();
        self.registry.close(sw.logical_id);
        true
    }

    fn focus_logical_window(&mut self, logical_id: LogicalWindowId) -> Task<Message> {
        self.registry.focus(logical_id);
        let target = if logical_id == self.registry.main_id() {
            Some(self.main_window)
        } else {
            self.secondary
                .iter()
                .find_map(|(window_id, sw)| (sw.logical_id == logical_id).then_some(*window_id))
        };
        match target {
            Some(window_id) => iced::window::gain_focus(window_id),
            None => Task::none(),
        }
    }

    fn source_app(&self, source: Option<iced::window::Id>) -> Option<&App> {
        match source {
            None => self.main.app.as_ref(),
            Some(window_id) => self
                .secondary
                .get(&window_id)
                .and_then(|sw| sw.desktop.app.as_ref()),
        }
    }

    fn source_app_mut(&mut self, source: Option<iced::window::Id>) -> Option<&mut App> {
        match source {
            None => self.main.app.as_mut(),
            Some(window_id) => self
                .secondary
                .get_mut(&window_id)
                .and_then(|sw| sw.desktop.app.as_mut()),
        }
    }

    fn toast_source(&mut self, source: Option<iced::window::Id>, key: MessageKey) -> Task<Message> {
        if let Some(app) = self.source_app_mut(source) {
            app.push_toast(key, None, Instant::now());
        }
        Task::none()
    }

    fn open_chat_window(
        &mut self,
        source: Option<iced::window::Id>,
        peer_id: PeerId,
    ) -> Task<Message> {
        let Some(app) = self.source_app(source) else {
            return Task::none();
        };
        if app.screen != Screen::Main {
            return Task::none();
        }
        if app.main.chat_list.dialog(peer_id).is_none()
            && app.main.chat_list.peer(peer_id).is_none()
        {
            return self.toast_source(source, MessageKey::MainChatNotFound);
        }
        let account_id = app.active_account.clone();
        if let Some(app) = self.source_app_mut(source) {
            app.main.close_chat_list_menu();
            app.main.header.close_menu();
            app.main.chat_pane.close_context_menu();
        }
        if let Some(logical_id) = self
            .registry
            .detached_chat_window(account_id.as_ref(), peer_id)
        {
            return self.focus_logical_window(logical_id);
        }
        if self.registry.detached_count() >= MAX_DETACHED_WINDOWS {
            return self.toast_source(source, MessageKey::MainActionUnavailable);
        }
        let geometry = self.registry.next_detached_geometry();
        let fork = self
            .source_app(source)
            .map(|app| app.fork_detached_chat(account_id, peer_id, geometry));
        let Some(fork) = fork else {
            return Task::none();
        };
        let outcome = self.registry.open_detached_chat(
            fork.window_role.account_id().cloned(),
            peer_id,
            Some(geometry),
        );
        let logical_id = match outcome {
            OpenWindowOutcome::Opened(id) => id,
            OpenWindowOutcome::Focused(id) => return self.focus_logical_window(id),
            OpenWindowOutcome::LimitReached => {
                return self.toast_source(source, MessageKey::MainActionUnavailable);
            }
        };
        let mut desktop = Desktop::new_detached(fork, self.main.paths.clone(), geometry.height);
        desktop.last_screen = Some(Screen::Main);
        let init_task = desktop.update(Message::OpenChat(peer_id));
        let (window_id, open_task) = iced::window::open(window_settings(geometry));
        let role = self
            .registry
            .role(logical_id)
            .cloned()
            .unwrap_or(WindowRole::Main);
        self.secondary.insert(
            window_id,
            SecondaryWindow {
                desktop: Box::new(desktop),
                logical_id,
                role,
                geometry,
            },
        );
        Task::batch([
            open_task.map(|_| Message::Noop),
            wrap_secondary_task(window_id, init_task),
            iced::window::gain_focus(window_id),
        ])
    }

    fn open_account_window(&mut self, account_id: AccountId) -> Task<Message> {
        if let Some(logical_id) = self.registry.detached_account_window(&account_id) {
            return self.focus_logical_window(logical_id);
        }
        if self.registry.detached_count() >= MAX_DETACHED_WINDOWS {
            return self.toast_source(None, MessageKey::MainActionUnavailable);
        }
        let geometry = self.registry.next_detached_geometry();
        let prepared = {
            let Some(app) = self.main.app.as_ref() else {
                return Task::none();
            };
            let known = app.active_account.as_ref() == Some(&account_id)
                || app
                    .accounts
                    .iter()
                    .any(|record| record.account_id.to_string() == account_id.0);
            if !known {
                return self.toast_source(None, MessageKey::MainErrorTitle);
            }
            if app.active_account.as_ref() == Some(&account_id) {
                let runtime = match app.runtime.clone() {
                    Some(runtime) => runtime,
                    None => return self.toast_source(None, MessageKey::MainErrorTitle),
                };
                let store = match app.store.clone() {
                    Some(store) => store,
                    None => return self.toast_source(None, MessageKey::MainErrorTitle),
                };
                Some((
                    app.fork_detached_account(
                        account_id.clone(),
                        runtime,
                        store,
                        app.session_path.clone(),
                        geometry,
                        true,
                    ),
                    true,
                ))
            } else if let Some(manager) = app.account_manager.as_ref() {
                let Some(runtime) = manager.runtime(&account_id) else {
                    return self.toast_source(None, MessageKey::MainActionUnavailable);
                };
                let Some(store) = manager.store(&account_id).or_else(|| app.store.clone()) else {
                    return self.toast_source(None, MessageKey::MainActionUnavailable);
                };
                let session_path = manager
                    .session_path(&account_id)
                    .or_else(|| app.session_path.clone());
                Some((
                    app.fork_detached_account(
                        account_id.clone(),
                        runtime,
                        store,
                        session_path,
                        geometry,
                        false,
                    ),
                    false,
                ))
            } else {
                None
            }
        };
        let Some((fork, copy_chat_list)) = prepared else {
            return self.toast_source(None, MessageKey::MainActionUnavailable);
        };
        let outcome = self
            .registry
            .open_detached_account(account_id, Some(geometry));
        let logical_id = match outcome {
            OpenWindowOutcome::Opened(id) => id,
            OpenWindowOutcome::Focused(id) => return self.focus_logical_window(id),
            OpenWindowOutcome::LimitReached => {
                return self.toast_source(None, MessageKey::MainActionUnavailable);
            }
        };
        let mut desktop = Desktop::new_detached(fork, self.main.paths.clone(), geometry.height);
        let init_task = if copy_chat_list {
            desktop.last_screen = Some(Screen::Main);
            Task::none()
        } else {
            desktop.hydrate_detached_account_non_blocking()
        };
        let (window_id, open_task) = iced::window::open(window_settings(geometry));
        let role = self
            .registry
            .role(logical_id)
            .cloned()
            .unwrap_or(WindowRole::Main);
        self.secondary.insert(
            window_id,
            SecondaryWindow {
                desktop: Box::new(desktop),
                logical_id,
                role,
                geometry,
            },
        );
        Task::batch([
            open_task.map(|_| Message::Noop),
            wrap_secondary_task(window_id, init_task),
            iced::window::gain_focus(window_id),
        ])
    }
}

fn wrap_secondary_task(window_id: iced::window::Id, task: Task<Message>) -> Task<Message> {
    task.map(move |message| Message::Secondary(window_id, Box::new(message)))
}

impl Desktop {
    pub(super) fn new_detached(app: App, paths: DesktopPaths, height: u32) -> Self {
        Self {
            app: Some(app),
            paths,
            message_scroll: VirtualList::estimated(
                0,
                DEFAULT_MESSAGE_ESTIMATE,
                520.0,
                MESSAGE_OVERSCAN,
            ),
            message_items: Vec::new(),
            message_index: HashMap::new(),
            comment_scroll: VirtualList::estimated(
                0,
                DEFAULT_MESSAGE_ESTIMATE,
                520.0,
                MESSAGE_OVERSCAN,
            ),
            comment_items: Vec::new(),
            last_comment_revision: 0,
            last_comment_origin: None,
            last_comment_peers_revision: 0,
            applied_comment_scroll_offset: 0.0,
            comment_scroll_targets: Vec::new(),
            comment_stick_bottom: true,
            last_render_revision: 0,
            last_non_append_revision: 0,
            last_peers_revision: 0,
            cached_message_count: 0,
            applied_scroll_offset: 0.0,
            programmatic_scroll_targets: Vec::new(),
            scroll_thumb_deadline: None,
            shimmer_frame: 0,
            last_chat: None,
            last_first_message: None,
            last_screen: None,
            window_height: height.max(MIN_WINDOW_HEIGHT),
            runtime_starting: false,
            status_error: None,
            closing: false,
            drawer_accounts_open: false,
            settings_home: false,
            info_tab: InfoTab::Overview,
            player: tgx_desktop::media::MediaPlaybackController::new(),
            voice_recorder: tgx_desktop::media::VoiceRecorder::new(),
            call_rtc: Default::default(),
            media_viewer_open: false,
            video_frame_handle: None,
            selectable_text: Default::default(),
            forward_message_ids: None,
            history_cache: super::chat_cache::DesktopHistoryCache::default(),
        }
    }

    pub(super) fn hydrate_detached_account_non_blocking(&mut self) -> Task<Message> {
        let Some(app) = self.app.take() else {
            return Task::none();
        };
        Task::perform(
            async move {
                let mut app = app;
                let _ = app.load_cached_chat_list().await;
                if app.runtime.is_some() {
                    app.main.banner.on_connection(ConnectionState::Connecting);
                    app.main
                        .chat_list
                        .set_connection(ConnectionState::Connecting);
                }
                app
            },
            |app| Message::AppReturned(super::share(Box::new(app)), None),
        )
    }
}

#[cfg(test)]
#[path = "root_tests.rs"]
mod tests;
