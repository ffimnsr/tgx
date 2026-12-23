//! Media pipeline: cache, decode, viewer, resumable transfers, uploads,
//! security classification, and large-file performance fixtures.

pub mod cache;
pub mod decode;
pub mod perf;
pub mod player;
pub mod security;
pub mod stream;
pub(crate) mod stream_server;
pub mod transfer;
pub mod upload;
pub mod viewer;

pub use cache::{cache_key, CacheEntry, MediaCache, MediaCacheError};
pub use decode::{
    decode_thumbnail, decode_thumbnail_off_thread, parse_image_header, DecodeError, DecodeLimits,
    ImageFormat, ImageHeader, Thumbnail,
};
pub use perf::{ProgressCoalescer, StreamingFixtureSource};
pub use player::{
    format_media_time, update_video_frame_handle, MediaPlaybackController, MediaPlaybackTarget,
    PlaybackSnapshot, PlaybackStatus, VideoFrame,
};
pub use security::{
    format_size, is_executable_extension, requires_explicit_open, summarize_media,
    validate_image_mime, validate_save_name, MediaSecuritySummary, OpenPolicy,
};
pub use stream::{ProgressiveMediaBuffer, StreamRead};
pub use stream_server::ChunkRequestCallback;
pub use transfer::{
    download_to, sanitize_download_name, save_existing_file, ChunkSource, CollisionPolicy,
    DownloadOptions, DownloadOutcome, FakeChunkSource, FileChunkSource, TransferError,
};
pub use upload::{
    upload_file, upload_with_retry, FakeUploadSink, UploadOptions, UploadOutcome, UploadSink,
};
pub use viewer::{PhotoViewer, ViewerItem};
