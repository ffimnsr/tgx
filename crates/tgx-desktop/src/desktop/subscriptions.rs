//! Push-based `iced::Subscription` streams replacing 50ms polling.
//!
//! - Runtime events wake the UI immediately via `RuntimeHandle::recv_event_batch`
//!   (coalescing bursts of up to 64 events into one render).
//! - Video frames wake the UI directly from GStreamer's `appsink` callback so
//!   playback renders at exact native FPS (24/30/60fps).
//! - Off-thread image decoding wakes the UI when new RGBA handles enter the LRU.

use std::hash::{Hash, Hasher};

use iced::futures::channel::mpsc::Sender;
use iced::futures::{SinkExt, Stream};
use iced::Subscription;
use tokio::sync::watch;

use tgx_runtime::RuntimeHandle;

use super::image_cache::global_image_cache;
use super::Message;

const RUNTIME_EVENT_BATCH_MAX: usize = 64;

struct RuntimeSubData {
    id: usize,
    runtime: RuntimeHandle,
}

impl Hash for RuntimeSubData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

fn build_runtime_stream(data: &RuntimeSubData) -> impl Stream<Item = Message> {
    let runtime = data.runtime.clone();
    iced::stream::channel(32, move |mut output: Sender<Message>| async move {
        loop {
            match runtime.recv_event_batch(RUNTIME_EVENT_BATCH_MAX).await {
                Ok(batch) if !batch.is_empty() => {
                    if output.send(Message::RuntimeEvents(batch)).await.is_err() {
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    })
}

pub(super) fn runtime_events(runtime: RuntimeHandle) -> Subscription<Message> {
    let data = RuntimeSubData {
        id: runtime.subscription_id(),
        runtime,
    };
    Subscription::run_with(data, build_runtime_stream)
}

struct VideoFrameSubData {
    pipeline_id: usize,
    rx: watch::Receiver<u64>,
}

impl Hash for VideoFrameSubData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.pipeline_id.hash(state);
    }
}

fn build_video_frame_stream(data: &VideoFrameSubData) -> impl Stream<Item = Message> {
    let mut rx = data.rx.clone();
    iced::stream::channel(8, move |mut output: Sender<Message>| async move {
        // Trigger an initial sync in case a frame already arrived before subscribe.
        if *rx.borrow() > 0 && output.send(Message::VideoFrameReady).await.is_err() {
            return;
        }
        while rx.changed().await.is_ok() {
            if output.send(Message::VideoFrameReady).await.is_err() {
                break;
            }
        }
    })
}

pub(super) fn video_frames(pipeline_id: usize, rx: watch::Receiver<u64>) -> Subscription<Message> {
    Subscription::run_with(
        VideoFrameSubData { pipeline_id, rx },
        build_video_frame_stream,
    )
}

#[derive(Hash)]
struct DecodedImagesTag;

fn build_decoded_images_stream(_: &DecodedImagesTag) -> impl Stream<Item = Message> {
    let mut rx = global_image_cache().subscribe();
    iced::stream::channel(16, move |mut output: Sender<Message>| async move {
        while rx.changed().await.is_ok() {
            // Coalesce bursts of decoded avatars/thumbnails into one redraw per ~25ms.
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            let _ = rx.borrow_and_update();
            if output.send(Message::ImageDecoded).await.is_err() {
                break;
            }
        }
    })
}

pub(super) fn decoded_images() -> Subscription<Message> {
    Subscription::run_with(DecodedImagesTag, build_decoded_images_stream)
}
