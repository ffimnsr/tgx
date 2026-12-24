//! Deterministic performance fixtures for dialogs, messages, large media, and
//! cold start. Numbers are recorded in `docs/phase-10/performance.md`.

use std::path::Path;
use std::time::{Duration, Instant};

use tgx_core::model::{Dialog, FolderId, Message, MessageId, Peer, PeerId, PeerKind, SendState};
use tgx_store::actor::StoreHandle;

use crate::app::{App, Screen};
use crate::chat_list::ChatListState;
use crate::media::perf::{ProgressCoalescer, StreamingFixtureSource};
use crate::media::transfer::ChunkSource;
use crate::message_list::perf::{measure_fixture, PERF_MESSAGE_COUNT};

pub const PERF_DIALOG_COUNT: usize = 10_000;
pub const PERF_TOTAL_MESSAGE_COUNT: usize = 100_000;
pub const PERF_LARGE_MEDIA_BYTES: u64 = 8 * 1024 * 1024;
pub const PERF_VIEWPORT_HEIGHT: f32 = 720.0;

#[derive(Debug, Clone, PartialEq)]
pub struct PerformanceReport {
    pub dialog_count: usize,
    pub visible_dialog_rows: usize,
    pub dialog_build_duration: Duration,
    pub message_count: usize,
    pub visible_message_items: usize,
    pub message_build_duration: Duration,
    pub estimated_message_bytes: usize,
    pub large_media_bytes: u64,
    pub media_chunks: usize,
    pub media_progress_updates: u64,
    pub cold_start_duration: Duration,
    pub cold_start_screen: Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupMetrics {
    pub boot_to_cached_paint: Option<Duration>,
    pub deferred_network_commands: usize,
}

pub fn generate_dialogs(count: usize) -> (Vec<Dialog>, Vec<Peer>) {
    let mut dialogs = Vec::with_capacity(count);
    let mut peers = Vec::with_capacity(count);
    for index in 0..count {
        let peer_id = (index + 1) as i64;
        let sort_key = ((index * 7_919) % count.max(1)) as i64;
        dialogs.push(Dialog {
            peer_id: PeerId(peer_id),
            folder_id: if index % 2 == 0 {
                Some(FolderId(0))
            } else {
                None
            },
            pinned: index % 100 == 0,
            unread_count: (index % 3) as u32,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: Some(MessageId(peer_id as i32)),
            last_message_date: Some(1_700_000_000 + index as i64),
            mute_until: None,
            sort_key,
        });
        peers.push(Peer {
            id: PeerId(peer_id),
            kind: PeerKind::User,
            username: None,
            display_name: format!("Chat {index}"),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        });
    }
    (dialogs, peers)
}

pub fn generate_messages(peer_id: PeerId, count: usize) -> Vec<Message> {
    let mut messages = Vec::with_capacity(count);
    for index in 0..count {
        messages.push(Message {
            id: MessageId((index + 1) as i32),
            peer_id,
            sender_id: Some(peer_id),
            date: 1_700_000_000 + index as i64,
            edit_date: None,
            text: format!("message {index} topic"),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        });
    }
    messages
}

pub fn run_performance_suite(config_path: &Path) -> PerformanceReport {
    let (dialogs, peers) = generate_dialogs(PERF_DIALOG_COUNT);
    let start = Instant::now();
    let mut chat_list = ChatListState::new();
    chat_list.set_viewport(PERF_VIEWPORT_HEIGHT);
    chat_list.apply_dialogs(dialogs, peers);
    let visible_dialog_rows = chat_list.visible_rows().1.len();
    let dialog_build_duration = start.elapsed();

    let messages = generate_messages(PeerId(1), PERF_TOTAL_MESSAGE_COUNT);
    let fixture = measure_fixture(&messages, &chat_list, PERF_VIEWPORT_HEIGHT);
    let message_count = fixture.message_count;
    let visible_message_items = fixture.visible_items;
    let message_build_duration = fixture.build_duration;
    let estimated_message_bytes = fixture.estimated_bytes;

    let mut source = StreamingFixtureSource::new(PERF_LARGE_MEDIA_BYTES, 32 * 1024);
    let mut coalescer = ProgressCoalescer::new(256 * 1024);
    let mut offset = 0u64;
    let mut chunks = 0usize;
    while let Some(chunk) = source.read_chunk(offset, 64 * 1024).unwrap_or(None) {
        offset = offset.saturating_add(chunk.len() as u64);
        chunks += 1;
        coalescer.should_emit(
            offset,
            Some(PERF_LARGE_MEDIA_BYTES),
            offset >= PERF_LARGE_MEDIA_BYTES,
        );
    }
    let media_progress_updates = coalescer.updates();

    let cold_start = Instant::now();
    let mut app = App::new_booting(config_path.to_path_buf());
    app.complete_boot(Vec::new(), false);
    let cold_start_duration = cold_start.elapsed();
    let cold_start_screen = app.screen;

    PerformanceReport {
        dialog_count: PERF_DIALOG_COUNT,
        visible_dialog_rows,
        dialog_build_duration,
        message_count,
        visible_message_items,
        message_build_duration,
        estimated_message_bytes,
        large_media_bytes: PERF_LARGE_MEDIA_BYTES,
        media_chunks: chunks,
        media_progress_updates,
        cold_start_duration,
        cold_start_screen,
    }
}

/// Measure cached chat-list paint after boot with a store attached. The
/// runtime network commands are deferred until the caller sends them.
pub async fn measure_cached_paint(
    config_path: &Path,
    store: StoreHandle,
) -> Result<(StartupMetrics, Vec<tgx_core::api::Command>), tgx_core::api::ApiError> {
    let mut app = App::new_booting(config_path.to_path_buf());
    app.complete_boot(Vec::new(), false);
    app.attach_store(store);
    app.load_cached_chat_list().await?;
    let metrics = app.startup_metrics();
    let commands = app.initialize_main();
    Ok((metrics, commands))
}

impl App {
    pub fn startup_metrics(&self) -> StartupMetrics {
        StartupMetrics {
            boot_to_cached_paint: self
                .first_cached_paint_at
                .map(|paint| paint.saturating_duration_since(self.boot_started_at)),
            deferred_network_commands: 2,
        }
    }
}

pub fn default_message_fixture_count() -> usize {
    PERF_MESSAGE_COUNT
}
