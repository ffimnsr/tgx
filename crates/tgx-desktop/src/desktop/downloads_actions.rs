//! Desktop download-manager actions: enqueue attachments, emit runtime
//! commands, apply progress events, persist records, and handle destination UI.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use iced::Task;

use tgx_core::api::{Command, Event, RequestId};
use tgx_core::model::MessageId;
use tgx_desktop::download_manager::{
    cleanup_partial_files, default_download_dir, ChangeLocationOutcome, DownloadId,
    DownloadLocationEditor, DownloadLocationTarget, DownloadStatus, EnqueueOutcome, PauseOutcome,
};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::App;
use tgx_store::actor::StoreHandle;
use tgx_store::state::DownloadRecord;

use super::{Desktop, Message};

impl Desktop {
    pub(super) fn load_downloads_task(&self) -> Task<Message> {
        let Some(store) = self.app.as_ref().and_then(|app| app.store.clone()) else {
            return Task::none();
        };
        Task::perform(
            async move { store.list_downloads(None).await.unwrap_or_default() },
            Message::DownloadsLoaded,
        )
    }

    pub(super) fn handle_download_escape(&mut self) -> Task<Message> {
        if let Some(app) = self.app.as_mut() {
            let downloads = &mut app.main.downloads;
            if downloads.location_editor.is_some() {
                downloads.location_editor = None;
            } else {
                downloads.open = false;
            }
        }
        Task::none()
    }

    pub(super) fn enqueue_download_from_context_menu(
        &mut self,
        message_id: MessageId,
    ) -> Task<Message> {
        if let Some(app) = self.app.as_mut() {
            app.main.chat_pane.close_context_menu();
        }
        self.enqueue_download_for_active_message(message_id, true)
    }

    pub(super) fn enqueue_download_for_active_message(
        &mut self,
        message_id: MessageId,
        announce: bool,
    ) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let Some(peer_id) = app.main.active_message_peer(message_id) else {
            return Task::none();
        };
        let Some(message) = app.main.active_message(message_id).cloned() else {
            return Task::none();
        };
        let Some(media) = message.media.clone() else {
            self.report_download_error();
            return Task::none();
        };
        let existing_status = app
            .main
            .downloads
            .manager
            .items()
            .iter()
            .find(|item| item.peer_id == peer_id && item.message_id == message_id)
            .map(|item| item.status);
        let already_active = matches!(
            existing_status,
            Some(DownloadStatus::Downloading | DownloadStatus::Stopping)
        );
        let target_dir = effective_download_dir(app);
        let outcome =
            match app
                .main
                .downloads
                .manager
                .enqueue(peer_id, message_id, Some(&media), &target_dir)
            {
                Ok(outcome) => outcome,
                Err(_) => {
                    self.report_download_error();
                    return Task::none();
                }
            };
        let id = match outcome {
            EnqueueOutcome::Existing(id) => {
                let completed = app
                    .main
                    .downloads
                    .manager
                    .get(id)
                    .filter(|item| item.status == DownloadStatus::Completed)
                    .map(|item| item.target_path.to_string_lossy().into_owned());
                if let Some(path) = completed {
                    app.main
                        .mark_active_media_downloaded(peer_id, message_id, path);
                    if announce {
                        app.push_toast(
                            MessageKey::MainMediaAlreadyDownloaded,
                            None,
                            Instant::now(),
                        );
                    }
                    return Task::none();
                }
                id
            }
            EnqueueOutcome::Created(id) => id,
        };
        let start = self.start_queued_downloads();
        let persist = self.persist_if_still_queued(id);
        if announce {
            if let Some(app) = self.app.as_mut() {
                let status = app.main.downloads.manager.get(id).map(|item| item.status);
                let key = if already_active {
                    MessageKey::MainMediaDownloadInProgress
                } else if matches!(
                    status,
                    Some(DownloadStatus::Downloading | DownloadStatus::Stopping)
                ) {
                    MessageKey::MainMediaDownloadStarted
                } else {
                    MessageKey::MainMediaDownloadQueued
                };
                app.push_toast(key, None, Instant::now());
            }
        }
        Task::batch([persist, start])
    }

    pub(super) fn start_queued_downloads(&mut self) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let Some(runtime) = app.runtime.clone() else {
            return Task::none();
        };
        let store = app.store.clone();
        let mut tasks = Vec::new();
        while let Some(id) = app.main.downloads.manager.next_queued() {
            let Some(item) = app.main.downloads.manager.get(id).cloned() else {
                break;
            };
            let note_active = app.main.active_message_peer(item.message_id) == Some(item.peer_id);
            let request_id = runtime.reserve_request_id();
            if !app.main.downloads.manager.note_started(id, request_id) {
                break;
            }
            if note_active {
                app.main
                    .note_active_download_request(request_id, item.message_id);
            }
            let command = Command::DownloadMediaFile {
                peer_id: item.peer_id,
                message_id: item.message_id,
                target_path: item.target_path.to_string_lossy().into_owned(),
            };
            if runtime
                .try_send_with_id(request_id, command.clone())
                .is_err()
            {
                let runtime = runtime.clone();
                tasks.push(Task::perform(
                    async move { runtime.send_with_id(request_id, command).await },
                    move |result| Message::DownloadManagerStarted {
                        id,
                        request_id,
                        result,
                    },
                ));
            }
            if let (Some(store), Some(record)) =
                (store.clone(), app.main.downloads.manager.record_for(id))
            {
                tasks.push(persist_record_task(store, id, record));
            }
        }
        Task::batch(tasks)
    }

    pub(super) fn handle_download_manager_runtime_events(
        &mut self,
        events: &[Event],
    ) -> Task<Message> {
        let mut changed = Vec::new();
        let mut to_sync = Vec::new();
        let mut start_next = false;
        let mut location_error = false;

        if let Some(app) = self.app.as_mut() {
            let mut defer_locations = Vec::new();
            {
                let downloads = &mut app.main.downloads.manager;
                for event in events {
                    match event {
                        Event::DownloadProgress {
                            request_id,
                            downloaded,
                            total,
                            ..
                        } => {
                            downloads.on_progress(*request_id, *downloaded, *total);
                        }
                        Event::DownloadFinished { request_id, path } => {
                            if let Some(id) = downloads.on_finished(*request_id, path.clone()) {
                                changed.push(id);
                                to_sync.push(id);
                                start_next = true;
                            }
                        }
                        Event::DownloadStopped { request_id } => {
                            if let Some(id) = downloads.on_stopped(*request_id) {
                                changed.push(id);
                                to_sync.push(id);
                                defer_locations.push(id);
                                start_next = true;
                            }
                        }
                        Event::Error {
                            request_id: Some(request_id),
                            error,
                        } => {
                            if let Some(id) = downloads.on_error(*request_id, error.to_string()) {
                                changed.push(id);
                                to_sync.push(id);
                                start_next = true;
                            }
                        }
                        _ => {}
                    }
                }
                for id in defer_locations {
                    match downloads.apply_pending_location(id) {
                        Ok(Some(id)) => {
                            changed.push(id);
                            to_sync.push(id);
                        }
                        Ok(None) => {}
                        Err(_) => location_error = true,
                    }
                }
            }
            for id in to_sync {
                let snapshot = app.main.downloads.manager.get(id).cloned();
                if let Some(item) = snapshot {
                    match item.status {
                        DownloadStatus::Completed => {
                            app.main.mark_active_media_downloaded(
                                item.peer_id,
                                item.message_id,
                                item.target_path.to_string_lossy().into_owned(),
                            );
                        }
                        DownloadStatus::Failed => {
                            let error = item
                                .error
                                .clone()
                                .unwrap_or_else(|| "download failed".to_string());
                            app.main
                                .mark_active_media_failed(item.peer_id, item.message_id, error);
                        }
                        DownloadStatus::Paused => {
                            app.main
                                .mark_active_media_stopped(item.peer_id, item.message_id);
                        }
                        _ => {}
                    }
                }
            }
        }
        if location_error {
            self.report_download_error();
        }

        changed.sort_unstable();
        changed.dedup();
        let mut tasks: Vec<Task<Message>> = changed
            .into_iter()
            .map(|id| self.persist_download_item_task(id))
            .collect();
        if start_next {
            tasks.push(self.start_queued_downloads());
        }
        Task::batch(tasks)
    }

    pub(super) fn handle_download_manager_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenDownloads => {
                if let Some(app) = self.app.as_mut() {
                    app.main.close_menu();
                    app.main.downloads.open = true;
                }
                Task::none()
            }
            Message::CloseDownloads => {
                if let Some(app) = self.app.as_mut() {
                    app.main.downloads.open = false;
                    app.main.downloads.location_editor = None;
                }
                Task::none()
            }
            Message::DownloadPause(id) => {
                let outcome = self
                    .app
                    .as_mut()
                    .map(|app| app.main.downloads.manager.request_pause(id))
                    .unwrap_or(PauseOutcome::None);
                match outcome {
                    PauseOutcome::CancelRequest(id, request_id) => {
                        let persist = self.persist_download_item_task(id);
                        let cancel = self.dispatch_command(Command::CancelDownload { request_id });
                        Task::batch([persist, cancel])
                    }
                    PauseOutcome::Paused(id) => self.persist_download_item_task(id),
                    PauseOutcome::None => Task::none(),
                }
            }
            Message::DownloadStart(id) => {
                let started = self
                    .app
                    .as_mut()
                    .is_some_and(|app| app.main.downloads.manager.request_start(id));
                if !started {
                    return Task::none();
                }
                let start = self.start_queued_downloads();
                let persist = self.persist_if_still_queued(id);
                Task::batch([persist, start])
            }
            Message::DownloadRemove(id) => self.remove_download_item(id),
            Message::DownloadMoveUp(id) => {
                let moved = self
                    .app
                    .as_mut()
                    .is_some_and(|app| app.main.downloads.manager.move_up(id));
                if moved {
                    self.persist_all_downloads_task()
                } else {
                    Task::none()
                }
            }
            Message::DownloadMoveDown(id) => {
                let moved = self
                    .app
                    .as_mut()
                    .is_some_and(|app| app.main.downloads.manager.move_down(id));
                if moved {
                    self.persist_all_downloads_task()
                } else {
                    Task::none()
                }
            }
            Message::DownloadSetFilter(filter) => {
                if let Some(app) = self.app.as_mut() {
                    app.main.downloads.filter = filter;
                }
                Task::none()
            }
            Message::DownloadPauseAll => self.pause_all_downloads(),
            Message::DownloadResumeAll => self.resume_all_downloads(),
            Message::DownloadClearCompleted => self.clear_completed_downloads(),
            Message::DownloadChangeLocation(id) => {
                if let Some(app) = self.app.as_mut() {
                    let value = app
                        .main
                        .downloads
                        .manager
                        .get(id)
                        .and_then(|item| {
                            item.target_dir()
                                .map(|path| path.to_string_lossy().into_owned())
                        })
                        .unwrap_or_else(|| {
                            effective_download_dir(app).to_string_lossy().into_owned()
                        });
                    app.main.downloads.location_editor = Some(DownloadLocationEditor {
                        target: DownloadLocationTarget::Item(id),
                        value,
                        error: None,
                    });
                }
                Task::none()
            }
            Message::DownloadChangeDefaultLocation => {
                if let Some(app) = self.app.as_mut() {
                    let value = effective_download_dir(app).to_string_lossy().into_owned();
                    app.main.downloads.location_editor = Some(DownloadLocationEditor {
                        target: DownloadLocationTarget::Default,
                        value,
                        error: None,
                    });
                }
                Task::none()
            }
            Message::DownloadResetDefaultLocation => {
                if let Some(editor) = self
                    .app
                    .as_mut()
                    .and_then(|app| app.main.downloads.location_editor.as_mut())
                {
                    editor.value = default_download_dir().to_string_lossy().into_owned();
                    editor.error = None;
                }
                Task::none()
            }
            Message::DownloadLocationInput(value) => {
                if let Some(editor) = self
                    .app
                    .as_mut()
                    .and_then(|app| app.main.downloads.location_editor.as_mut())
                {
                    editor.value = value;
                    editor.error = None;
                }
                Task::none()
            }
            Message::DownloadLocationSubmit => self.submit_download_location(),
            Message::DownloadLocationCancel => {
                if let Some(app) = self.app.as_mut() {
                    app.main.downloads.location_editor = None;
                }
                Task::none()
            }
            Message::DownloadOpenFolder(target) => {
                let directory = self.app.as_ref().and_then(|app| match target {
                    Some(id) => app
                        .main
                        .downloads
                        .manager
                        .get(id)
                        .and_then(|item| item.target_dir().map(Path::to_path_buf)),
                    None => Some(effective_download_dir(app)),
                });
                let Some(directory) = directory else {
                    return Task::none();
                };
                if target.is_none() && fs::create_dir_all(&directory).is_err() {
                    self.report_download_error();
                    return Task::none();
                }
                if !directory.exists()
                    || tgx_desktop::platform::open_local_path(&directory).is_err()
                {
                    self.report_download_error();
                }
                Task::none()
            }
            Message::DownloadManagerStarted {
                id,
                request_id,
                result,
            } => self.handle_download_send_result(id, request_id, result),
            Message::DownloadPersisted { id, store_id } => {
                if let (Some(store_id), Some(app)) = (store_id, self.app.as_mut()) {
                    if !app.main.downloads.manager.set_store_id(id, store_id) {
                        if let Some(store) = app.store.clone() {
                            return Task::perform(
                                async move {
                                    let _ = store.remove_download(store_id).await;
                                },
                                |_| Message::Noop,
                            );
                        }
                    }
                }
                Task::none()
            }
            Message::DownloadsLoaded(records) => {
                if let Some(app) = self.app.as_mut() {
                    app.main.downloads.manager.load_records(records);
                    app.main.sync_downloaded_media();
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn handle_download_send_result(
        &mut self,
        id: DownloadId,
        request_id: RequestId,
        result: Result<(), tgx_core::api::ApiError>,
    ) -> Task<Message> {
        match result {
            Ok(()) => {
                let still_starting = self.app.as_ref().is_some_and(|app| {
                    app.main.downloads.manager.get(id).is_some_and(|item| {
                        item.request_id == Some(request_id)
                            && item.status == DownloadStatus::Downloading
                    })
                });
                if !still_starting {
                    return self.dispatch_command(Command::CancelDownload { request_id });
                }
                Task::none()
            }
            Err(error) => {
                let mut persisted = false;
                if let Some(app) = self.app.as_mut() {
                    let message_text = error.to_string();
                    if app
                        .main
                        .downloads
                        .manager
                        .note_start_failed(id, message_text.clone())
                    {
                        if let Some(item) = app.main.downloads.manager.get(id).cloned() {
                            app.main.mark_active_media_failed(
                                item.peer_id,
                                item.message_id,
                                message_text,
                            );
                        }
                        persisted = true;
                    } else if app.main.downloads.manager.on_stopped(request_id).is_some() {
                        let _ = app.main.downloads.manager.apply_pending_location(id);
                        if let Some(item) = app.main.downloads.manager.get(id).cloned() {
                            app.main
                                .mark_active_media_stopped(item.peer_id, item.message_id);
                        }
                        persisted = true;
                    }
                }
                let mut tasks = Vec::new();
                if persisted {
                    tasks.push(self.persist_download_item_task(id));
                }
                tasks.push(self.start_queued_downloads());
                Task::batch(tasks)
            }
        }
    }

    fn pause_all_downloads(&mut self) -> Task<Message> {
        let outcomes = self
            .app
            .as_mut()
            .map(|app| app.main.downloads.manager.pause_all())
            .unwrap_or_default();
        if outcomes.is_empty() {
            return Task::none();
        }
        let mut tasks = Vec::new();
        for outcome in outcomes {
            match outcome {
                PauseOutcome::CancelRequest(id, request_id) => {
                    tasks.push(self.persist_download_item_task(id));
                    tasks.push(self.dispatch_command(Command::CancelDownload { request_id }));
                }
                PauseOutcome::Paused(id) => {
                    tasks.push(self.persist_download_item_task(id));
                }
                PauseOutcome::None => {}
            }
        }
        Task::batch(tasks)
    }

    fn resume_all_downloads(&mut self) -> Task<Message> {
        let resumed = self
            .app
            .as_mut()
            .map(|app| app.main.downloads.manager.resume_all())
            .unwrap_or_default();
        if resumed.is_empty() {
            return Task::none();
        }
        let start = self.start_queued_downloads();
        let mut tasks: Vec<Task<Message>> = resumed
            .into_iter()
            .map(|id| self.persist_if_still_queued(id))
            .collect();
        tasks.push(start);
        Task::batch(tasks)
    }

    fn clear_completed_downloads(&mut self) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let removed = app.main.downloads.manager.clear_completed();
        if removed.is_empty() {
            return Task::none();
        }
        let store = app.store.clone();
        let mut tasks = Vec::new();
        if let Some(store) = store {
            for outcome in removed {
                if let Some(store_id) = outcome.item.store_id {
                    let store = store.clone();
                    tasks.push(Task::perform(
                        async move {
                            let _ = store.remove_download(store_id).await;
                        },
                        |_| Message::Noop,
                    ));
                }
            }
        }
        Task::batch(tasks)
    }

    fn remove_download_item(&mut self, id: DownloadId) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let Some(outcome) = app.main.downloads.manager.request_remove(id) else {
            return Task::none();
        };
        if outcome.cancel_request.is_some() {
            app.main
                .mark_active_media_stopped(outcome.item.peer_id, outcome.item.message_id);
        }
        let store = app.store.clone();
        let mut tasks = Vec::new();
        if let Some(request_id) = outcome.cancel_request {
            tasks.push(self.dispatch_command(Command::CancelDownload { request_id }));
        }
        if outcome.cleanup_partial {
            cleanup_partial_files(&outcome.item.target_path);
        }
        if let (Some(store), Some(store_id)) = (store, outcome.item.store_id) {
            tasks.push(Task::perform(
                async move {
                    let _ = store.remove_download(store_id).await;
                },
                |_| Message::Noop,
            ));
        }
        tasks.push(self.start_queued_downloads());
        Task::batch(tasks)
    }

    fn submit_download_location(&mut self) -> Task<Message> {
        let Some(editor) = self
            .app
            .as_ref()
            .and_then(|app| app.main.downloads.location_editor.clone())
        else {
            return Task::none();
        };
        let directory = match normalize_download_directory(&editor.value) {
            Ok(directory) => directory,
            Err(error) => {
                self.set_location_editor_error(error);
                return Task::none();
            }
        };
        match editor.target {
            DownloadLocationTarget::Default => {
                if let Err(error) = fs::create_dir_all(&directory) {
                    self.set_location_editor_error(format!("Could not create folder: {error}"));
                    return Task::none();
                }
                let path = directory.to_string_lossy().into_owned();
                let result = self
                    .app
                    .as_mut()
                    .map(|app| app.set_download_dir(path))
                    .unwrap_or(Err(MessageKey::MainErrorTitle));
                if result.is_err() {
                    self.set_location_editor_error("Could not save download location".to_string());
                    return Task::none();
                }
                if let Some(app) = self.app.as_mut() {
                    app.main.downloads.location_editor = None;
                }
                Task::none()
            }
            DownloadLocationTarget::Item(id) => {
                let outcome = self
                    .app
                    .as_mut()
                    .map(|app| app.main.downloads.manager.change_location(id, &directory))
                    .unwrap_or_else(|| Ok(ChangeLocationOutcome::Changed(id)));
                match outcome {
                    Ok(ChangeLocationOutcome::Changed(id)) => {
                        let mut tasks = Vec::new();
                        if let Some(app) = self.app.as_mut() {
                            app.main.downloads.location_editor = None;
                            let snapshot = app.main.downloads.manager.get(id).cloned();
                            if let Some(item) = snapshot {
                                if item.status == DownloadStatus::Completed {
                                    app.main.mark_active_media_downloaded(
                                        item.peer_id,
                                        item.message_id,
                                        item.target_path.to_string_lossy().into_owned(),
                                    );
                                }
                            }
                        }
                        tasks.push(self.persist_download_item_task(id));
                        Task::batch(tasks)
                    }
                    Ok(ChangeLocationOutcome::Deferred { id, cancel_request }) => {
                        if let Some(app) = self.app.as_mut() {
                            app.main.downloads.location_editor = None;
                        }
                        let persist = self.persist_download_item_task(id);
                        match cancel_request {
                            Some(request_id) => Task::batch([
                                persist,
                                self.dispatch_command(Command::CancelDownload { request_id }),
                            ]),
                            None => persist,
                        }
                    }
                    Err(error) => {
                        self.set_location_editor_error(error);
                        Task::none()
                    }
                }
            }
        }
    }

    fn set_location_editor_error(&mut self, error: String) {
        if let Some(editor) = self
            .app
            .as_mut()
            .and_then(|app| app.main.downloads.location_editor.as_mut())
        {
            editor.error = Some(error);
        }
    }

    fn persist_if_still_queued(&self, id: DownloadId) -> Task<Message> {
        let still_queued = self.app.as_ref().is_some_and(|app| {
            app.main
                .downloads
                .manager
                .get(id)
                .is_some_and(|item| item.status == DownloadStatus::Queued)
        });
        if still_queued {
            self.persist_download_item_task(id)
        } else {
            Task::none()
        }
    }

    fn persist_download_item_task(&self, id: DownloadId) -> Task<Message> {
        let Some(app) = self.app.as_ref() else {
            return Task::none();
        };
        let Some(store) = app.store.clone() else {
            return Task::none();
        };
        let Some(record) = app.main.downloads.manager.record_for(id) else {
            return Task::none();
        };
        persist_record_task(store, id, record)
    }

    fn persist_all_downloads_task(&self) -> Task<Message> {
        let Some(app) = self.app.as_ref() else {
            return Task::none();
        };
        let Some(store) = app.store.clone() else {
            return Task::none();
        };
        let tasks: Vec<Task<Message>> = app
            .main
            .downloads
            .manager
            .record_ids()
            .into_iter()
            .filter_map(|id| {
                app.main
                    .downloads
                    .manager
                    .record_for(id)
                    .map(|record| persist_record_task(store.clone(), id, record))
            })
            .collect();
        Task::batch(tasks)
    }

    fn report_download_error(&mut self) {
        self.status_error = Some(MessageKey::MainErrorTitle);
        if let Some(app) = self.app.as_mut() {
            app.push_toast(MessageKey::MainErrorTitle, None, Instant::now());
        }
    }
}

fn persist_record_task(
    store: StoreHandle,
    id: DownloadId,
    record: DownloadRecord,
) -> Task<Message> {
    Task::perform(
        async move { store.upsert_download(record).await.ok() },
        move |store_id| Message::DownloadPersisted { id, store_id },
    )
}

pub(crate) fn effective_download_dir(app: &App) -> PathBuf {
    let configured = app.storage.download_dir.trim();
    if configured.is_empty() {
        default_download_dir()
    } else {
        PathBuf::from(configured)
    }
}

fn normalize_download_directory(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a folder path".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Folder path contains invalid characters".to_string());
    }
    let expanded = if trimmed == "~" {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "Could not resolve home directory".to_string())?
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join(rest))
            .ok_or_else(|| "Could not resolve home directory".to_string())?
    } else {
        PathBuf::from(trimmed)
    };
    if !expanded.is_absolute() {
        return Err("Use an absolute folder path".to_string());
    }
    Ok(expanded)
}
