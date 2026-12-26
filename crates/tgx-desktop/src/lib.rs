//! Desktop application and headless state machines for `tgx-desktop`.
//!
//! The crate provides deterministic boot/auth/main-shell state machines,
//! validation, view-model keys, runtime wiring, the `iced` application binary
//! (`src/main.rs` + `src/desktop/`), and the virtualized-list widget prototype.
//! `fluent-bundle` loading remains deferred; the fallback catalog is used.

pub mod about;
pub mod accounts;
pub mod accounts_shell;
pub mod app;
pub mod auth;
pub mod banner;
pub mod bookmarks;
pub mod bots;
pub mod calls;
pub mod chat_list;
pub mod comments;
pub mod community;
pub mod composer;
pub mod crypto;
pub mod deep_links;
pub mod download_manager;
pub mod emoji;
pub mod error_boundary;
pub mod event_sync;
pub mod fonts;
pub mod forward_picker;
pub mod i18n;
pub mod layout;
pub mod local_folders;
pub mod main_shell;
pub mod main_state;
pub mod media;
pub mod media_shell;
pub mod menu;
pub mod message_links;
pub mod message_list;
pub mod news;
pub mod notifications;
pub mod overlay;
pub mod passcode;
pub mod passcode_shell;
pub mod performance;
pub mod platform;
pub mod qr;
pub mod search;
pub mod search_shell;
pub mod security_shell;
pub mod settings;
pub mod settings_shell;
pub mod shared_media;
pub mod shared_media_pages;
pub mod shortcuts;
pub mod theme;
pub mod toast;
pub mod tools;
pub mod validation;
pub mod view_state;
pub mod voice;
pub mod widgets;
pub mod window;
pub mod windows;

pub use accounts::{mask_phone, AccountRow, AccountSwitcherState, MAX_DESKTOP_ACCOUNTS};
pub use app::{
    App, BootStatus, ConfigForm, IntroState, KeyAction, LogoutPrompt, Screen, ViewModel,
};
pub use auth::{
    AccessibilityChecklist, AuthFlow, AuthScreen, BackOutcome, FocusTarget, CODE_LENGTH,
};
pub use banner::ConnectionBanner;
pub use bookmarks::{
    BookmarkEntry, BookmarkExportFormat, BookmarkNotice, BookmarkState, BOOKMARK_FILE_NAME,
};
pub use calls::{CallSignal, CallState, GroupCallRoom, OneToOneCallUi};
pub use chat_list::{
    visible_range, ChatContextAction, ChatListContextMenu, ChatListState, ChatRow, ChatSearch,
    ChatSearchTab, ContextActionOutcome, FolderTab, SearchPhase, VisibleRange,
};
pub use comments::{comments_label, CommentsThreadState, COMMENTS_PAGE_LIMIT};
pub use composer::{
    Attachment, AttachmentKind, AttachmentState, ComposerKeyOutcome, ComposerSendPlan,
    ComposerState, DraftBuffer, DraftSnapshot, Outbox, OutboxEntry, OutboxStatus, PreparedText,
    SendButtonState, UploadItem, UploadQueue, UploadState,
};
pub use download_manager::{
    cleanup_partial_files, default_download_dir, download_file_name, resolve_download_target,
    ChangeLocationOutcome, DownloadId, DownloadItem, DownloadLocationEditor,
    DownloadLocationTarget, DownloadManager, DownloadStatus, DownloadUiState, EnqueueOutcome,
    PauseOutcome, RemoveOutcome, MAX_ACTIVE_DOWNLOADS,
};
pub use error_boundary::{RecoveryAction, RecoveryOutcome, RecoveryScreen, StartupFailure};
pub use forward_picker::{ForwardPickerState, ForwardTarget, SAVED_MESSAGES_TITLE};
pub use i18n::{message_count, translate, translate_args, MessageKey, FALLBACK_LOCALE};
pub use layout::{LayoutMode, LayoutPlan};
pub use local_folders::{
    LocalFolder, LocalFolderAddTarget, LocalFolderEntry, LocalFolderId, LocalFolderNotice,
    LocalFoldersState, LOCAL_FOLDER_FILE_NAME,
};
pub use main_state::{
    ChatPaneState, InfoPanel, MainFocus, MainState, NarrowPane, PaneSet, ShortcutOutcome,
};
pub use media::{
    cache_key, decode_thumbnail, decode_thumbnail_off_thread, download_to, format_size,
    parse_image_header, requires_explicit_open, sanitize_download_name, save_existing_file,
    summarize_media, upload_file, upload_with_retry, CacheEntry, ChunkSource, CollisionPolicy,
    DecodeError, DecodeLimits, DownloadOptions, DownloadOutcome, FakeChunkSource, FakeUploadSink,
    FileChunkSource, ImageFormat, ImageHeader, MediaCache, MediaCacheError, MediaSecuritySummary,
    OpenPolicy, PhotoViewer, ProgressCoalescer, StreamingFixtureSource, Thumbnail, TransferError,
    UploadOptions, UploadOutcome, UploadSink, ViewerItem,
};
pub use menu::{AppMenu, MenuAction, MenuItem, MenuRoute, SettingsSection};
pub use message_list::{
    ChatHeaderState, ChatStatus, HistoryKey, HistoryKeyOutcome, MediaPhase, MediaTracker,
    MediaViewState, MessageActionOutcome, MessageBubble, MessageContextAction, MessageContextMenu,
    MessageListItem, MessageListPerfFixture, MessageListState, ReadScheduler, SelectionState,
    VirtualList,
};
pub use news::{NewsPaneState, NewsPostEntry, NewsState};
pub use overlay::{OverlayEntry, OverlayFocus, OverlayKind, OverlayStack};
pub use passcode::{
    PasscodeError, PasscodeRecord, PasscodeState, UnlockOutcome, DEFAULT_IDLE_SECONDS,
    MAX_FAILED_ATTEMPTS, PASSCODE_MAX_LEN, PASSCODE_MIN_LEN,
};
pub use performance::{
    measure_cached_paint, run_performance_suite, PerformanceReport, StartupMetrics,
    PERF_DIALOG_COUNT, PERF_LARGE_MEDIA_BYTES, PERF_TOTAL_MESSAGE_COUNT,
};
pub use search::{
    highlight_snippet, highlight_text, HighlightSpan, MessageSearchPhase, MessageSearchState,
    SearchResultRow, SearchScope,
};
pub use shortcuts::{Key, KeyChord, SendBehavior, Shortcut, ShortcutMap};
pub use theme::{ResolvedTheme, SystemTheme, ThemeMode, ThemePalette, ThemeState};
pub use tools::{
    AutocompleteItem, AutocompleteKind, AutocompleteState, InstantViewState, PickerState,
    PickerTab, ToolsState, TranslationEntry, TranslationStatus,
};
pub use validation::{
    code_is_complete, countries, default_country, find_country, find_country_by_dial_code,
    normalize_phone, sanitize_code_input, validate_api_credentials, validate_code,
    validate_password, validate_phone, validate_signup, Country,
};
pub use view_state::{MainPane, MainScreenStates, PaneStatus};
pub use voice::{VoiceCapturePhase, VoiceState};
pub use window::{DisplayBounds, WindowState};
pub use windows::{
    detached_geometry, OpenWindowOutcome, WindowEntry, WindowId as LogicalWindowId, WindowRegistry,
    WindowRole, DETACHED_CHAT_HEIGHT, DETACHED_CHAT_WIDTH, MAX_DETACHED_WINDOWS,
};
