//! Fluent message keys and fallback catalog for the desktop shell.
//!
//! The `iced` renderer is wired in Phase 0; `fluent-bundle` loading remains
//! deferred, so the built-in English fallback catalog is used. Views expose
//! [`MessageKey`] values only, so no user-facing string is hardcoded in a view
//! model. The catalog mirrors `locales/en/auth.ftl`.

/// Stable Fluent message identifiers used by boot/auth views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessageKey {
    AppTitle,
    BootLoading,
    ConfigTitle,
    ConfigMissing,
    ConfigApiIdLabel,
    ConfigApiHashLabel,
    ConfigSave,
    ConfigInvalidApiId,
    ConfigInvalidApiHash,
    IntroTitle,
    IntroPhone,
    IntroQrDeferred,
    IntroLanguage,
    IntroTheme,
    PhoneTitle,
    PhoneLabel,
    PhoneCountry,
    PhoneInvalid,
    PhoneContinue,
    PhoneExistingAccount,
    PhoneSwitchAccount,
    CodeTitle,
    CodeSentTo,
    CodeLabel,
    CodeResend,
    CodeCall,
    CodeInvalid,
    CodeExpired,
    CodeFloodWait,
    CodeSubmit,
    PasswordTitle,
    PasswordHint,
    PasswordLabel,
    PasswordWrong,
    PasswordSubmit,
    SignupTitle,
    SignupUnsupported,
    SignupFirstName,
    SignupLastName,
    EmailDeferred,
    QrDeferred,
    QrFallbackPhone,
    Back,
    Cancel,
    Retry,
    Offline,
    SessionRevoked,
    LogoutConfirm,
    LogoutCancel,
    LogoutClearData,
    LogoutConfirmAction,
    MessagesCountOne,
    MessagesCountOther,
    MainConnectingBanner,
    MainReconnectingBanner,
    MainNoChats,
    MainSearchNoResults,
    MainSearchNoResultsTitle,
    MainSearchNoResultsQuery,
    MainSearching,
    MainSearchGlobalResults,
    MainSearchFoundOne,
    MainSearchFoundOther,
    MainSearchNoFiles,
    MainSearchNoLinks,
    MainSearchNoMusic,
    MainSearchNoVoice,
    MainPostsSearchTitle,
    MainPostsSearchStart,
    MainPostsSearchButton,
    MainPostsSearchRemainingOne,
    MainPostsSearchRemainingOther,
    MainPostsSearchLimitTitle,
    MainPostsSearchLimitAboutOne,
    MainPostsSearchLimitAboutOther,
    MainPostsSearchUnlock,
    MainPostsSearchPublicPosts,
    MainSearchTabChats,
    MainSearchTabChannels,
    MainSearchTabApps,
    MainSearchTabPosts,
    MainSearchTabPhotos,
    MainSearchTabVideos,
    MainSearchTabDownloads,
    MainSearchTabLinks,
    MainSearchTabFiles,
    MainSearchTabMusic,
    MainSearchTabVoice,
    MainChatEmpty,
    MainInfoEmpty,
    MainErrorTitle,
    MainFoldersAll,
    MainActionPin,
    MainActionUnpin,
    MainActionMute,
    MainActionUnmute,
    MainActionMarkRead,
    MainActionMarkUnread,
    MainActionArchive,
    MainActionOpenInNewWindow,
    MainActionLeaveGroup,
    MainActionLeaveChannel,
    MainActionUnavailable,
    MainChatNotFound,
    MainMenuProfile,
    MainMenuSettings,
    MainMenuAccounts,
    MainMenuLogout,
    MainMenuClearCache,
    MainMenuAbout,
    MainMenuNews,
    NewsTitle,
    NewsForYou,
    NewsAdded,
    NewsSearchPlaceholder,
    NewsRefresh,
    NewsLoadMore,
    NewsEmpty,
    NewsUnavailable,
    SettingsAccount,
    SettingsAppearance,
    SettingsNotifications,
    SettingsPrivacy,
    SettingsContacts,
    SettingsDataStorage,
    SettingsLanguage,
    SettingsNetwork,
    SettingsAbout,
    MainClearCacheTitle,
    MainImageViewerTitle,
    MainFilePickerTitle,
    MainRecoveryStoreCorrupt,
    MainRecoveryStoreOpen,
    MainRecoveryRuntimeStart,
    MainRecoveryQuit,
    MainRecoveryClearCache,
    MainChatListTitle,
    MainInfoTitle,
    MainSettingsTitle,
    MainSearchPlaceholder,
    MainRefresh,
    MainTyping,
    MainActionCopy,
    MainActionReply,
    MainActionEdit,
    MainActionForward,
    MainActionDelete,
    MainActionDownload,
    MainActionSelect,
    MainDeleteConfirm,
    MainMessageNotFound,
    MainMessageLabel,
    MainOnline,
    MainOffline,
    MainStatusUnknown,
    MainMediaPlaceholder,
    MainMediaThumbnail,
    MainMediaDownloading,
    MainMediaDownloaded,
    MainMediaDownloadStarted,
    MainMediaDownloadQueued,
    MainMediaDownloadInProgress,
    MainMediaAlreadyDownloaded,
    MainMediaFailed,
    MainMediaDownload,
    MainMediaSave,
    MainMediaSecurityBlocked,
    MainMediaSecurityLargeFile,
    ComposerPlaceholder,
    ComposerSend,
    ComposerSending,
    ComposerOffline,
    ComposerReplyBanner,
    ComposerEditBanner,
    ComposerCancelReply,
    ComposerCancelEdit,
    ComposerAttach,
    ComposerAttachFiles,
    ComposerDropFiles,
    ComposerPasteFiles,
    ComposerEmojiDeferred,
    ComposerAutocompleteDeferred,
    ComposerTooLong,
    ComposerUnsafeText,
    ComposerEmpty,
    ComposerNoPermission,
    ComposerChannelReadOnly,
    ComposerRestricted,
    ComposerSendFailed,
    ComposerRetry,
    ComposerDeleteFailed,
    ComposerDraftSaved,
    ComposerUploading,
    ComposerUploadCancelled,
    ComposerUploadFailed,
    ComposerUploadComplete,
    ComposerFocusComposer,
    ComposerMessageLabel,
    ComposerSelectFiles,
    ComposerSendButton,
    SettingsSearchPlaceholder,
    SettingsNoResults,
    SettingsBack,
    SettingsRowProfile,
    SettingsProfileError,
    SettingsRowSessions,
    SettingsRowTheme,
    SettingsRowAccent,
    SettingsRowWallpaper,
    SettingsRowFontScale,
    SettingsRowNotifications,
    SettingsRowMute,
    SettingsRowPasscode,
    SettingsRowCache,
    SettingsRowDownloadDir,
    SettingsRowRetention,
    SettingsRowLanguage,
    SettingsRowNetworkDeferred,
    SettingsSessionTerminateConfirm,
    SettingsSessionTerminateCancel,
    SettingsPasscodeEntry,
    SettingsCacheCleared,
    SettingsSaved,
    SettingsExternalLinkConfirm,
    SettingsExternalLinkCancel,
    SettingsDeepLinkUnsupported,
    NotificationPreviewTitle,
    NotificationPreviewBody,
    ToastDismiss,
    AboutVersion,
    AboutLinks,
    AboutLogLocation,
    AboutLicenses,
    AboutLimitations,
}

impl MessageKey {
    pub const ALL: &'static [MessageKey] = &[
        Self::AppTitle,
        Self::BootLoading,
        Self::ConfigTitle,
        Self::ConfigMissing,
        Self::ConfigApiIdLabel,
        Self::ConfigApiHashLabel,
        Self::ConfigSave,
        Self::ConfigInvalidApiId,
        Self::ConfigInvalidApiHash,
        Self::IntroTitle,
        Self::IntroPhone,
        Self::IntroQrDeferred,
        Self::IntroLanguage,
        Self::IntroTheme,
        Self::PhoneTitle,
        Self::PhoneLabel,
        Self::PhoneCountry,
        Self::PhoneInvalid,
        Self::PhoneContinue,
        Self::PhoneExistingAccount,
        Self::PhoneSwitchAccount,
        Self::CodeTitle,
        Self::CodeSentTo,
        Self::CodeLabel,
        Self::CodeResend,
        Self::CodeCall,
        Self::CodeInvalid,
        Self::CodeExpired,
        Self::CodeFloodWait,
        Self::CodeSubmit,
        Self::PasswordTitle,
        Self::PasswordHint,
        Self::PasswordLabel,
        Self::PasswordWrong,
        Self::PasswordSubmit,
        Self::SignupTitle,
        Self::SignupUnsupported,
        Self::SignupFirstName,
        Self::SignupLastName,
        Self::EmailDeferred,
        Self::QrDeferred,
        Self::QrFallbackPhone,
        Self::Back,
        Self::Cancel,
        Self::Retry,
        Self::Offline,
        Self::SessionRevoked,
        Self::LogoutConfirm,
        Self::LogoutCancel,
        Self::LogoutClearData,
        Self::LogoutConfirmAction,
        Self::MessagesCountOne,
        Self::MessagesCountOther,
        Self::MainConnectingBanner,
        Self::MainReconnectingBanner,
        Self::MainNoChats,
        Self::MainSearchNoResults,
        Self::MainSearchNoResultsTitle,
        Self::MainSearchNoResultsQuery,
        Self::MainSearching,
        Self::MainSearchGlobalResults,
        Self::MainSearchFoundOne,
        Self::MainSearchFoundOther,
        Self::MainSearchNoFiles,
        Self::MainSearchNoLinks,
        Self::MainSearchNoMusic,
        Self::MainSearchNoVoice,
        Self::MainPostsSearchTitle,
        Self::MainPostsSearchStart,
        Self::MainPostsSearchButton,
        Self::MainPostsSearchRemainingOne,
        Self::MainPostsSearchRemainingOther,
        Self::MainPostsSearchLimitTitle,
        Self::MainPostsSearchLimitAboutOne,
        Self::MainPostsSearchLimitAboutOther,
        Self::MainPostsSearchUnlock,
        Self::MainPostsSearchPublicPosts,
        Self::MainSearchTabChats,
        Self::MainSearchTabChannels,
        Self::MainSearchTabApps,
        Self::MainSearchTabPosts,
        Self::MainSearchTabPhotos,
        Self::MainSearchTabVideos,
        Self::MainSearchTabDownloads,
        Self::MainSearchTabLinks,
        Self::MainSearchTabFiles,
        Self::MainSearchTabMusic,
        Self::MainSearchTabVoice,
        Self::MainChatEmpty,
        Self::MainInfoEmpty,
        Self::MainErrorTitle,
        Self::MainFoldersAll,
        Self::MainActionPin,
        Self::MainActionUnpin,
        Self::MainActionMute,
        Self::MainActionUnmute,
        Self::MainActionMarkRead,
        Self::MainActionMarkUnread,
        Self::MainActionArchive,
        Self::MainActionOpenInNewWindow,
        Self::MainActionLeaveGroup,
        Self::MainActionLeaveChannel,
        Self::MainActionUnavailable,
        Self::MainChatNotFound,
        Self::MainMenuProfile,
        Self::MainMenuSettings,
        Self::MainMenuAccounts,
        Self::MainMenuLogout,
        Self::MainMenuClearCache,
        Self::MainMenuAbout,
        Self::MainMenuNews,
        Self::NewsTitle,
        Self::NewsForYou,
        Self::NewsAdded,
        Self::NewsSearchPlaceholder,
        Self::NewsRefresh,
        Self::NewsLoadMore,
        Self::NewsEmpty,
        Self::NewsUnavailable,
        Self::SettingsAccount,
        Self::SettingsAppearance,
        Self::SettingsNotifications,
        Self::SettingsPrivacy,
        Self::SettingsContacts,
        Self::SettingsDataStorage,
        Self::SettingsLanguage,
        Self::SettingsNetwork,
        Self::SettingsAbout,
        Self::MainClearCacheTitle,
        Self::MainImageViewerTitle,
        Self::MainFilePickerTitle,
        Self::MainRecoveryStoreCorrupt,
        Self::MainRecoveryStoreOpen,
        Self::MainRecoveryRuntimeStart,
        Self::MainRecoveryQuit,
        Self::MainRecoveryClearCache,
        Self::MainChatListTitle,
        Self::MainInfoTitle,
        Self::MainSettingsTitle,
        Self::MainSearchPlaceholder,
        Self::MainRefresh,
        Self::MainTyping,
        Self::MainActionCopy,
        Self::MainActionReply,
        Self::MainActionEdit,
        Self::MainActionForward,
        Self::MainActionDelete,
        Self::MainActionDownload,
        Self::MainActionSelect,
        Self::MainDeleteConfirm,
        Self::MainMessageNotFound,
        Self::MainMessageLabel,
        Self::MainOnline,
        Self::MainOffline,
        Self::MainStatusUnknown,
        Self::MainMediaPlaceholder,
        Self::MainMediaThumbnail,
        Self::MainMediaDownloading,
        Self::MainMediaDownloaded,
        Self::MainMediaDownloadStarted,
        Self::MainMediaDownloadQueued,
        Self::MainMediaDownloadInProgress,
        Self::MainMediaAlreadyDownloaded,
        Self::MainMediaFailed,
        Self::MainMediaDownload,
        Self::MainMediaSave,
        Self::MainMediaSecurityBlocked,
        Self::MainMediaSecurityLargeFile,
        Self::ComposerPlaceholder,
        Self::ComposerSend,
        Self::ComposerSending,
        Self::ComposerOffline,
        Self::ComposerReplyBanner,
        Self::ComposerEditBanner,
        Self::ComposerCancelReply,
        Self::ComposerCancelEdit,
        Self::ComposerAttach,
        Self::ComposerAttachFiles,
        Self::ComposerDropFiles,
        Self::ComposerPasteFiles,
        Self::ComposerEmojiDeferred,
        Self::ComposerAutocompleteDeferred,
        Self::ComposerTooLong,
        Self::ComposerUnsafeText,
        Self::ComposerEmpty,
        Self::ComposerNoPermission,
        Self::ComposerChannelReadOnly,
        Self::ComposerRestricted,
        Self::ComposerSendFailed,
        Self::ComposerRetry,
        Self::ComposerDeleteFailed,
        Self::ComposerDraftSaved,
        Self::ComposerUploading,
        Self::ComposerUploadCancelled,
        Self::ComposerUploadFailed,
        Self::ComposerUploadComplete,
        Self::ComposerFocusComposer,
        Self::ComposerMessageLabel,
        Self::ComposerSelectFiles,
        Self::ComposerSendButton,
        Self::SettingsSearchPlaceholder,
        Self::SettingsNoResults,
        Self::SettingsBack,
        Self::SettingsRowProfile,
        Self::SettingsProfileError,
        Self::SettingsRowSessions,
        Self::SettingsRowTheme,
        Self::SettingsRowAccent,
        Self::SettingsRowWallpaper,
        Self::SettingsRowFontScale,
        Self::SettingsRowNotifications,
        Self::SettingsRowMute,
        Self::SettingsRowPasscode,
        Self::SettingsRowCache,
        Self::SettingsRowDownloadDir,
        Self::SettingsRowRetention,
        Self::SettingsRowLanguage,
        Self::SettingsRowNetworkDeferred,
        Self::SettingsSessionTerminateConfirm,
        Self::SettingsSessionTerminateCancel,
        Self::SettingsPasscodeEntry,
        Self::SettingsCacheCleared,
        Self::SettingsSaved,
        Self::SettingsExternalLinkConfirm,
        Self::SettingsExternalLinkCancel,
        Self::SettingsDeepLinkUnsupported,
        Self::NotificationPreviewTitle,
        Self::NotificationPreviewBody,
        Self::ToastDismiss,
        Self::AboutVersion,
        Self::AboutLinks,
        Self::AboutLogLocation,
        Self::AboutLicenses,
        Self::AboutLimitations,
    ];

    /// Fluent identifier (for example `auth-phone-title`).
    pub fn id(self) -> &'static str {
        match self {
            Self::AppTitle => "app-title",
            Self::BootLoading => "boot-loading",
            Self::ConfigTitle => "config-title",
            Self::ConfigMissing => "config-missing",
            Self::ConfigApiIdLabel => "config-api-id-label",
            Self::ConfigApiHashLabel => "config-api-hash-label",
            Self::ConfigSave => "config-save",
            Self::ConfigInvalidApiId => "config-invalid-api-id",
            Self::ConfigInvalidApiHash => "config-invalid-api-hash",
            Self::IntroTitle => "intro-title",
            Self::IntroPhone => "intro-phone",
            Self::IntroQrDeferred => "intro-qr-deferred",
            Self::IntroLanguage => "intro-language",
            Self::IntroTheme => "intro-theme",
            Self::PhoneTitle => "phone-title",
            Self::PhoneLabel => "phone-label",
            Self::PhoneCountry => "phone-country",
            Self::PhoneInvalid => "phone-invalid",
            Self::PhoneContinue => "phone-continue",
            Self::PhoneExistingAccount => "phone-existing-account",
            Self::PhoneSwitchAccount => "phone-switch-account",
            Self::CodeTitle => "code-title",
            Self::CodeSentTo => "code-sent-to",
            Self::CodeLabel => "code-label",
            Self::CodeResend => "code-resend",
            Self::CodeCall => "code-call",
            Self::CodeInvalid => "code-invalid",
            Self::CodeExpired => "code-expired",
            Self::CodeFloodWait => "code-flood-wait",
            Self::CodeSubmit => "code-submit",
            Self::PasswordTitle => "password-title",
            Self::PasswordHint => "password-hint",
            Self::PasswordLabel => "password-label",
            Self::PasswordWrong => "password-wrong",
            Self::PasswordSubmit => "password-submit",
            Self::SignupTitle => "signup-title",
            Self::SignupUnsupported => "signup-unsupported",
            Self::SignupFirstName => "signup-first-name",
            Self::SignupLastName => "signup-last-name",
            Self::EmailDeferred => "email-deferred",
            Self::QrDeferred => "qr-deferred",
            Self::QrFallbackPhone => "qr-fallback-phone",
            Self::Back => "back",
            Self::Cancel => "cancel",
            Self::Retry => "retry",
            Self::Offline => "offline",
            Self::SessionRevoked => "session-revoked",
            Self::LogoutConfirm => "logout-confirm",
            Self::LogoutCancel => "logout-cancel",
            Self::LogoutClearData => "logout-clear-data",
            Self::LogoutConfirmAction => "logout-confirm-action",
            Self::MessagesCountOne => "messages-count-one",
            Self::MessagesCountOther => "messages-count-other",
            Self::MainConnectingBanner => "main-connecting-banner",
            Self::MainReconnectingBanner => "main-reconnecting-banner",
            Self::MainNoChats => "main-no-chats",
            Self::MainSearchNoResults => "main-search-no-results",
            Self::MainSearchNoResultsTitle => "main-search-no-results-title",
            Self::MainSearchNoResultsQuery => "main-search-no-results-query",
            Self::MainSearching => "main-searching",
            Self::MainSearchGlobalResults => "main-search-global-results",
            Self::MainSearchFoundOne => "main-search-found-one",
            Self::MainSearchFoundOther => "main-search-found-other",
            Self::MainSearchNoFiles => "main-search-no-files",
            Self::MainSearchNoLinks => "main-search-no-links",
            Self::MainSearchNoMusic => "main-search-no-music",
            Self::MainSearchNoVoice => "main-search-no-voice",
            Self::MainPostsSearchTitle => "main-posts-search-title",
            Self::MainPostsSearchStart => "main-posts-search-start",
            Self::MainPostsSearchButton => "main-posts-search-button",
            Self::MainPostsSearchRemainingOne => "main-posts-search-remaining-one",
            Self::MainPostsSearchRemainingOther => "main-posts-search-remaining-other",
            Self::MainPostsSearchLimitTitle => "main-posts-search-limit-title",
            Self::MainPostsSearchLimitAboutOne => "main-posts-search-limit-about-one",
            Self::MainPostsSearchLimitAboutOther => "main-posts-search-limit-about-other",
            Self::MainPostsSearchUnlock => "main-posts-search-unlock",
            Self::MainPostsSearchPublicPosts => "main-posts-search-public-posts",
            Self::MainSearchTabChats => "main-search-tab-chats",
            Self::MainSearchTabChannels => "main-search-tab-channels",
            Self::MainSearchTabApps => "main-search-tab-apps",
            Self::MainSearchTabPosts => "main-search-tab-posts",
            Self::MainSearchTabPhotos => "main-search-tab-photos",
            Self::MainSearchTabVideos => "main-search-tab-videos",
            Self::MainSearchTabDownloads => "main-search-tab-downloads",
            Self::MainSearchTabLinks => "main-search-tab-links",
            Self::MainSearchTabFiles => "main-search-tab-files",
            Self::MainSearchTabMusic => "main-search-tab-music",
            Self::MainSearchTabVoice => "main-search-tab-voice",
            Self::MainChatEmpty => "main-chat-empty",
            Self::MainInfoEmpty => "main-info-empty",
            Self::MainErrorTitle => "main-error-title",
            Self::MainFoldersAll => "main-folders-all",
            Self::MainActionPin => "main-action-pin",
            Self::MainActionUnpin => "main-action-unpin",
            Self::MainActionMute => "main-action-mute",
            Self::MainActionUnmute => "main-action-unmute",
            Self::MainActionMarkRead => "main-action-mark-read",
            Self::MainActionMarkUnread => "main-action-mark-unread",
            Self::MainActionArchive => "main-action-archive",
            Self::MainActionOpenInNewWindow => "main-action-open-in-new-window",
            Self::MainActionLeaveGroup => "main-action-leave-group",
            Self::MainActionLeaveChannel => "main-action-leave-channel",
            Self::MainActionUnavailable => "main-action-unavailable",
            Self::MainChatNotFound => "main-chat-not-found",
            Self::MainMenuProfile => "main-menu-profile",
            Self::MainMenuSettings => "main-menu-settings",
            Self::MainMenuAccounts => "main-menu-accounts",
            Self::MainMenuLogout => "main-menu-logout",
            Self::MainMenuClearCache => "main-menu-clear-cache",
            Self::MainMenuAbout => "main-menu-about",
            Self::MainMenuNews => "main-menu-news",
            Self::NewsTitle => "news-title",
            Self::NewsForYou => "news-for-you",
            Self::NewsAdded => "news-added",
            Self::NewsSearchPlaceholder => "news-search-placeholder",
            Self::NewsRefresh => "news-refresh",
            Self::NewsLoadMore => "news-load-more",
            Self::NewsEmpty => "news-empty",
            Self::NewsUnavailable => "news-unavailable",
            Self::SettingsAccount => "settings-account",
            Self::SettingsAppearance => "settings-appearance",
            Self::SettingsNotifications => "settings-notifications",
            Self::SettingsPrivacy => "settings-privacy",
            Self::SettingsContacts => "settings-contacts",
            Self::SettingsDataStorage => "settings-data-storage",
            Self::SettingsLanguage => "settings-language",
            Self::SettingsNetwork => "settings-network",
            Self::SettingsAbout => "settings-about",
            Self::MainClearCacheTitle => "main-clear-cache-title",
            Self::MainImageViewerTitle => "main-image-viewer-title",
            Self::MainFilePickerTitle => "main-file-picker-title",
            Self::MainRecoveryStoreCorrupt => "main-recovery-store-corrupt",
            Self::MainRecoveryStoreOpen => "main-recovery-store-open",
            Self::MainRecoveryRuntimeStart => "main-recovery-runtime-start",
            Self::MainRecoveryQuit => "main-recovery-quit",
            Self::MainRecoveryClearCache => "main-recovery-clear-cache",
            Self::MainChatListTitle => "main-chat-list-title",
            Self::MainInfoTitle => "main-info-title",
            Self::MainSettingsTitle => "main-settings-title",
            Self::MainSearchPlaceholder => "main-search-placeholder",
            Self::MainRefresh => "main-refresh",
            Self::MainTyping => "main-typing",
            Self::MainActionCopy => "main-action-copy",
            Self::MainActionReply => "main-action-reply",
            Self::MainActionEdit => "main-action-edit",
            Self::MainActionForward => "main-action-forward",
            Self::MainActionDelete => "main-action-delete",
            Self::MainActionDownload => "main-action-download",
            Self::MainActionSelect => "main-action-select",
            Self::MainDeleteConfirm => "main-delete-confirm",
            Self::MainMessageNotFound => "main-message-not-found",
            Self::MainMessageLabel => "main-message-label",
            Self::MainOnline => "main-online",
            Self::MainOffline => "main-offline",
            Self::MainStatusUnknown => "main-status-unknown",
            Self::MainMediaPlaceholder => "main-media-placeholder",
            Self::MainMediaThumbnail => "main-media-thumbnail",
            Self::MainMediaDownloading => "main-media-downloading",
            Self::MainMediaDownloaded => "main-media-downloaded",
            Self::MainMediaDownloadStarted => "main-media-download-started",
            Self::MainMediaDownloadQueued => "main-media-download-queued",
            Self::MainMediaDownloadInProgress => "main-media-download-in-progress",
            Self::MainMediaAlreadyDownloaded => "main-media-already-downloaded",
            Self::MainMediaFailed => "main-media-failed",
            Self::MainMediaDownload => "main-media-download",
            Self::MainMediaSave => "main-media-save",
            Self::MainMediaSecurityBlocked => "main-media-security-blocked",
            Self::MainMediaSecurityLargeFile => "main-media-security-large-file",
            Self::ComposerPlaceholder => "composer-placeholder",
            Self::ComposerSend => "composer-send",
            Self::ComposerSending => "composer-sending",
            Self::ComposerOffline => "composer-offline",
            Self::ComposerReplyBanner => "composer-reply-banner",
            Self::ComposerEditBanner => "composer-edit-banner",
            Self::ComposerCancelReply => "composer-cancel-reply",
            Self::ComposerCancelEdit => "composer-cancel-edit",
            Self::ComposerAttach => "composer-attach",
            Self::ComposerAttachFiles => "composer-attach-files",
            Self::ComposerDropFiles => "composer-drop-files",
            Self::ComposerPasteFiles => "composer-paste-files",
            Self::ComposerEmojiDeferred => "composer-emoji-deferred",
            Self::ComposerAutocompleteDeferred => "composer-autocomplete-deferred",
            Self::ComposerTooLong => "composer-too-long",
            Self::ComposerUnsafeText => "composer-unsafe-text",
            Self::ComposerEmpty => "composer-empty",
            Self::ComposerNoPermission => "composer-no-permission",
            Self::ComposerChannelReadOnly => "composer-channel-read-only",
            Self::ComposerRestricted => "composer-restricted",
            Self::ComposerSendFailed => "composer-send-failed",
            Self::ComposerRetry => "composer-retry",
            Self::ComposerDeleteFailed => "composer-delete-failed",
            Self::ComposerDraftSaved => "composer-draft-saved",
            Self::ComposerUploading => "composer-uploading",
            Self::ComposerUploadCancelled => "composer-upload-cancelled",
            Self::ComposerUploadFailed => "composer-upload-failed",
            Self::ComposerUploadComplete => "composer-upload-complete",
            Self::ComposerFocusComposer => "composer-focus-composer",
            Self::ComposerMessageLabel => "composer-message-label",
            Self::ComposerSelectFiles => "composer-select-files",
            Self::ComposerSendButton => "composer-send-button",
            Self::SettingsSearchPlaceholder => "settings-search-placeholder",
            Self::SettingsNoResults => "settings-no-results",
            Self::SettingsBack => "settings-back",
            Self::SettingsRowProfile => "settings-row-profile",
            Self::SettingsProfileError => "settings-profile-error",
            Self::SettingsRowSessions => "settings-row-sessions",
            Self::SettingsRowTheme => "settings-row-theme",
            Self::SettingsRowAccent => "settings-row-accent",
            Self::SettingsRowWallpaper => "settings-row-wallpaper",
            Self::SettingsRowFontScale => "settings-row-font-scale",
            Self::SettingsRowNotifications => "settings-row-notifications",
            Self::SettingsRowMute => "settings-row-mute",
            Self::SettingsRowPasscode => "settings-row-passcode",
            Self::SettingsRowCache => "settings-row-cache",
            Self::SettingsRowDownloadDir => "settings-row-download-dir",
            Self::SettingsRowRetention => "settings-row-retention",
            Self::SettingsRowLanguage => "settings-row-language",
            Self::SettingsRowNetworkDeferred => "settings-row-network-deferred",
            Self::SettingsSessionTerminateConfirm => "settings-session-terminate-confirm",
            Self::SettingsSessionTerminateCancel => "settings-session-terminate-cancel",
            Self::SettingsPasscodeEntry => "settings-passcode-entry",
            Self::SettingsCacheCleared => "settings-cache-cleared",
            Self::SettingsSaved => "settings-saved",
            Self::SettingsExternalLinkConfirm => "settings-external-link-confirm",
            Self::SettingsExternalLinkCancel => "settings-external-link-cancel",
            Self::SettingsDeepLinkUnsupported => "settings-deep-link-unsupported",
            Self::NotificationPreviewTitle => "notification-preview-title",
            Self::NotificationPreviewBody => "notification-preview-body",
            Self::ToastDismiss => "toast-dismiss",
            Self::AboutVersion => "about-version",
            Self::AboutLinks => "about-links",
            Self::AboutLogLocation => "about-log-location",
            Self::AboutLicenses => "about-licenses",
            Self::AboutLimitations => "about-limitations",
        }
    }

    /// English fallback text for the key.
    pub fn english(self) -> &'static str {
        match self {
            Self::AppTitle => "tgx",
            Self::BootLoading => "Loading…",
            Self::ConfigTitle => "Telegram API credentials",
            Self::ConfigMissing => "Enter your Telegram API credentials to continue.",
            Self::ConfigApiIdLabel => "API ID",
            Self::ConfigApiHashLabel => "API hash",
            Self::ConfigSave => "Save and continue",
            Self::ConfigInvalidApiId => "API ID must be a positive number.",
            Self::ConfigInvalidApiHash => "API hash must be 32 hexadecimal characters.",
            Self::IntroTitle => "Sign in to Telegram",
            Self::IntroPhone => "Continue with phone",
            Self::IntroQrDeferred => "Log in by QR Code",
            Self::IntroLanguage => "Language",
            Self::IntroTheme => "Theme",
            Self::PhoneTitle => "Enter your phone number",
            Self::PhoneLabel => "Phone number",
            Self::PhoneCountry => "Country",
            Self::PhoneInvalid => "Enter a valid phone number.",
            Self::PhoneContinue => "Continue",
            Self::PhoneExistingAccount => "This phone already has a local account.",
            Self::PhoneSwitchAccount => "Switch to local account",
            Self::CodeTitle => "Enter the login code",
            Self::CodeSentTo => "Code sent to {phone}",
            Self::CodeLabel => "Login code",
            Self::CodeResend => "Resend code",
            Self::CodeCall => "Call me",
            Self::CodeInvalid => "The login code is invalid.",
            Self::CodeExpired => "The login code expired. Request a new one.",
            Self::CodeFloodWait => "Too many attempts. Try again in {seconds}s.",
            Self::CodeSubmit => "Verify",
            Self::PasswordTitle => "Two-factor password",
            Self::PasswordHint => "Hint: {hint}",
            Self::PasswordLabel => "Password",
            Self::PasswordWrong => "The password is incorrect.",
            Self::PasswordSubmit => "Submit password",
            Self::SignupTitle => "Create a Telegram account",
            Self::SignupUnsupported => {
                "Sign-up is not available here. Create an account with an official Telegram client, then sign in with your phone."
            }
            Self::SignupFirstName => "First name",
            Self::SignupLastName => "Last name",
            Self::EmailDeferred => "Verify your email",
            Self::QrDeferred => "Log in by QR Code",
            Self::QrFallbackPhone => "Use phone login",
            Self::Back => "Back",
            Self::Cancel => "Cancel",
            Self::Retry => "Retry",
            Self::Offline => "No connection. Check your network and retry.",
            Self::SessionRevoked => {
                "This session was signed out elsewhere. Sign in again to continue."
            }
            Self::LogoutConfirm => "Sign out of this account?",
            Self::LogoutCancel => "Stay signed in",
            Self::LogoutClearData => "Also clear local data for this account",
            Self::LogoutConfirmAction => "Sign out",
            Self::MessagesCountOne => "1 message",
            Self::MessagesCountOther => "{count} messages",
            Self::MainConnectingBanner => "Connecting…",
            Self::MainReconnectingBanner => "Reconnecting…",
            Self::MainNoChats => "No chats yet",
            Self::MainSearchNoResults => "No chats match your search",
            Self::MainSearchNoResultsTitle => "No Results",
            Self::MainSearchNoResultsQuery => "There were no results for \"{query}\".",
            Self::MainSearching => "Searching…",
            Self::MainSearchGlobalResults => "Global search results",
            Self::MainSearchFoundOne => "Found {count} message",
            Self::MainSearchFoundOther => "Found {count} messages",
            Self::MainSearchNoFiles => "No files found",
            Self::MainSearchNoLinks => "No shared links found",
            Self::MainSearchNoMusic => "No music files found",
            Self::MainSearchNoVoice => "No voice messages found",
            Self::MainPostsSearchTitle => "Global Search",
            Self::MainPostsSearchStart => {
                "Type a keyword to search all posts from public channels."
            }
            Self::MainPostsSearchButton => "Search {query}",
            Self::MainPostsSearchRemainingOne => "{count} free search remaining today",
            Self::MainPostsSearchRemainingOther => "{count} free searches remaining today",
            Self::MainPostsSearchLimitTitle => "Limit Reached",
            Self::MainPostsSearchLimitAboutOne => {
                "You can make up to {count} search query per day."
            }
            Self::MainPostsSearchLimitAboutOther => {
                "You can make up to {count} search queries per day."
            }
            Self::MainPostsSearchUnlock => "free search unlocks in {duration}",
            Self::MainPostsSearchPublicPosts => "Public posts",
            Self::MainSearchTabChats => "Chats",
            Self::MainSearchTabChannels => "Channels",
            Self::MainSearchTabApps => "Apps",
            Self::MainSearchTabPosts => "Posts",
            Self::MainSearchTabPhotos => "Photos",
            Self::MainSearchTabVideos => "Videos",
            Self::MainSearchTabDownloads => "Downloads",
            Self::MainSearchTabLinks => "Links",
            Self::MainSearchTabFiles => "Files",
            Self::MainSearchTabMusic => "Music",
            Self::MainSearchTabVoice => "Voice",
            Self::MainChatEmpty => "Select a chat to start messaging",
            Self::MainInfoEmpty => "No chat information",
            Self::MainErrorTitle => "Something went wrong",
            Self::MainFoldersAll => "All chats",
            Self::MainActionPin => "Pin",
            Self::MainActionUnpin => "Unpin",
            Self::MainActionMute => "Mute",
            Self::MainActionUnmute => "Unmute",
            Self::MainActionMarkRead => "Mark as read",
            Self::MainActionMarkUnread => "Mark as unread",
            Self::MainActionArchive => "Archive",
            Self::MainActionOpenInNewWindow => "Open in new window",
            Self::MainActionLeaveGroup => "Leave group",
            Self::MainActionLeaveChannel => "Leave channel",
            Self::MainActionUnavailable => {
                "This action is not available in this release."
            }
            Self::MainChatNotFound => "Chat not found",
            Self::MainMenuProfile => "Profile",
            Self::MainMenuSettings => "Settings",
            Self::MainMenuAccounts => "Accounts",
            Self::MainMenuLogout => "Sign out",
            Self::MainMenuClearCache => "Clear cache",
            Self::MainMenuAbout => "About",
            Self::MainMenuNews => "News",
            Self::NewsTitle => "News",
            Self::NewsForYou => "For You",
            Self::NewsAdded => "Added",
            Self::NewsSearchPlaceholder => "Search For You",
            Self::NewsRefresh => "Refresh",
            Self::NewsLoadMore => "Load more",
            Self::NewsEmpty => "No news posts yet",
            Self::NewsUnavailable => "News is not available for this account",
            Self::SettingsAccount => "Account",
            Self::SettingsAppearance => "Appearance",
            Self::SettingsNotifications => "Notifications",
            Self::SettingsPrivacy => "Privacy and security",
            Self::SettingsContacts => "Contacts",
            Self::SettingsDataStorage => "Data and storage",
            Self::SettingsLanguage => "Language",
            Self::SettingsNetwork => "Network",
            Self::SettingsAbout => "About",
            Self::MainClearCacheTitle => "Clear cached media?",
            Self::MainImageViewerTitle => "Image",
            Self::MainFilePickerTitle => "Choose file",
            Self::MainRecoveryStoreCorrupt => "Local cache was corrupt and has been reset.",
            Self::MainRecoveryStoreOpen => "Could not open local storage.",
            Self::MainRecoveryRuntimeStart => "Could not start Telegram runtime.",
            Self::MainRecoveryQuit => "Quit",
            Self::MainRecoveryClearCache => "Clear cache",
            Self::MainChatListTitle => "Chats",
            Self::MainInfoTitle => "Information",
            Self::MainSettingsTitle => "Settings",
            Self::MainSearchPlaceholder => "Search chats",
            Self::MainRefresh => "Refresh",
            Self::MainTyping => "typing…",
            Self::MainActionCopy => "Copy text",
            Self::MainActionReply => "Reply",
            Self::MainActionEdit => "Edit",
            Self::MainActionForward => "Forward",
            Self::MainActionDelete => "Delete",
            Self::MainActionDownload => "Download",
            Self::MainActionSelect => "Select",
            Self::MainDeleteConfirm => "Delete this message?",
            Self::MainMessageNotFound => "Message not found",
            Self::MainMessageLabel => "Message",
            Self::MainOnline => "online",
            Self::MainOffline => "offline",
            Self::MainStatusUnknown => "status unavailable",
            Self::MainMediaPlaceholder => "Media placeholder",
            Self::MainMediaThumbnail => "Thumbnail ready",
            Self::MainMediaDownloading => "Downloading…",
            Self::MainMediaDownloaded => "Downloaded",
            Self::MainMediaDownloadStarted => "Download started",
            Self::MainMediaDownloadQueued => "Download queued",
            Self::MainMediaDownloadInProgress => "Download already in progress",
            Self::MainMediaAlreadyDownloaded => "Already downloaded",
            Self::MainMediaFailed => "Media download failed",
            Self::MainMediaDownload => "Download",
            Self::MainMediaSave => "Save",
            Self::MainMediaSecurityBlocked => "Executable files are blocked from opening.",
            Self::MainMediaSecurityLargeFile => "This file is large; check the type and size before opening.",
            Self::ComposerPlaceholder => "Write a message…",
            Self::ComposerSend => "Send",
            Self::ComposerSending => "Sending…",
            Self::ComposerOffline => "You are offline",
            Self::ComposerReplyBanner => "Replying to message",
            Self::ComposerEditBanner => "Editing message",
            Self::ComposerCancelReply => "Cancel reply",
            Self::ComposerCancelEdit => "Cancel edit",
            Self::ComposerAttach => "Attach",
            Self::ComposerAttachFiles => "Attach files",
            Self::ComposerDropFiles => "Drop files to attach",
            Self::ComposerPasteFiles => "Paste files to attach",
            Self::ComposerEmojiDeferred => "Emoji picker is deferred for this release.",
            Self::ComposerAutocompleteDeferred => {
                "Mention and command autocomplete is deferred for this release."
            }
            Self::ComposerTooLong => "Message is too long.",
            Self::ComposerUnsafeText => "Message contains unsupported characters.",
            Self::ComposerEmpty => "Nothing to send",
            Self::ComposerNoPermission => "You can't send messages in this chat",
            Self::ComposerChannelReadOnly => "Only admins can post in this channel",
            Self::ComposerRestricted => "You can't send messages in this chat",
            Self::ComposerSendFailed => "Message failed to send",
            Self::ComposerRetry => "Retry",
            Self::ComposerDeleteFailed => "Delete failed message",
            Self::ComposerDraftSaved => "Draft saved",
            Self::ComposerUploading => "Uploading…",
            Self::ComposerUploadCancelled => "Upload cancelled",
            Self::ComposerUploadFailed => "Upload failed",
            Self::ComposerUploadComplete => "Upload complete",
            Self::ComposerFocusComposer => "Message composer",
            Self::ComposerMessageLabel => "Message text",
            Self::ComposerSelectFiles => "Choose files",
            Self::ComposerSendButton => "Send message",
            Self::SettingsSearchPlaceholder => "Search settings",
            Self::SettingsNoResults => "No settings found",
            Self::SettingsBack => "Back",
            Self::SettingsRowProfile => "Profile",
            Self::SettingsProfileError => "Enter a valid name and bio.",
            Self::SettingsRowSessions => "Active sessions",
            Self::SettingsRowTheme => "Theme",
            Self::SettingsRowAccent => "Accent color",
            Self::SettingsRowWallpaper => "Wallpaper",
            Self::SettingsRowFontScale => "Font scale",
            Self::SettingsRowNotifications => "Notifications",
            Self::SettingsRowMute => "Mute notifications",
            Self::SettingsRowPasscode => "Local passcode",
            Self::SettingsRowCache => "Media cache",
            Self::SettingsRowDownloadDir => "Download directory",
            Self::SettingsRowRetention => "Cache retention",
            Self::SettingsRowLanguage => "Language",
            Self::SettingsRowNetworkDeferred => "Proxy settings are deferred until grammers support is added.",
            Self::SettingsSessionTerminateConfirm => "Terminate this session?",
            Self::SettingsSessionTerminateCancel => "Cancel",
            Self::SettingsPasscodeEntry => "Set up a local passcode in the lock settings.",
            Self::SettingsCacheCleared => "Media cache cleared",
            Self::SettingsSaved => "Settings saved",
            Self::SettingsExternalLinkConfirm => "Open this external link?",
            Self::SettingsExternalLinkCancel => "Cancel",
            Self::SettingsDeepLinkUnsupported => "This link is not supported.",
            Self::NotificationPreviewTitle => "tgx notification preview",
            Self::NotificationPreviewBody => "This is how desktop notifications look.",
            Self::ToastDismiss => "Dismiss",
            Self::AboutVersion => "Version",
            Self::AboutLinks => "Links",
            Self::AboutLogLocation => "Log location",
            Self::AboutLicenses => "Licenses",
            Self::AboutLimitations => "Known limitations",
        }
    }
}

/// Locale used when a requested locale has no catalog yet.
pub const FALLBACK_LOCALE: &str = "en";

/// Translate a key, falling back to English for unsupported locales.
pub fn translate(locale: &str, key: MessageKey) -> &'static str {
    let _ = locale;
    key.english()
}

/// Supported built-in pseudo-locale used to verify live string switching and
/// layout expansion without shipping incomplete translations.
pub const PSEUDO_LOCALE: &str = "en-XA";

/// Simple FTL catalog used until the Fluent bundle crate is available offline.
/// It parses `key = value` entries from embedded English catalogs and can
/// reload additional locale files from disk without restarting the app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocaleCatalog {
    catalogs: std::collections::HashMap<String, std::collections::HashMap<String, String>>,
}

impl LocaleCatalog {
    pub fn embedded() -> Self {
        let mut catalog = Self::default();
        let auth = include_str!("../locales/en/auth.ftl");
        let main = include_str!("../locales/en/main.ftl");
        catalog.load_ftl("en", auth);
        catalog.load_ftl("en", main);
        catalog
    }

    pub fn load_ftl(&mut self, locale: &str, source: &str) -> usize {
        let entries = self.catalogs.entry(locale.to_string()).or_default();
        let mut count = 0usize;
        for line in source.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((key, value)) = trimmed.split_once('=') else {
                continue;
            };
            let key = key.trim();
            if key.is_empty() {
                continue;
            }
            entries.insert(key.to_string(), value.trim().to_string());
            count += 1;
        }
        count
    }

    /// Reload locale files from `<root>/<locale>/*.ftl` for live updates.
    pub fn reload_from_dir(&mut self, root: &std::path::Path) -> Result<usize, String> {
        let mut loaded = 0usize;
        let entries = std::fs::read_dir(root).map_err(|error| error.to_string())?;
        for entry in entries.flatten() {
            let locale_dir = entry.path();
            if !locale_dir.is_dir() {
                continue;
            }
            let Some(locale) = locale_dir.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let files = std::fs::read_dir(&locale_dir).map_err(|error| error.to_string())?;
            for file in files.flatten() {
                let path = file.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("ftl") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
                loaded += self.load_ftl(locale, &source);
            }
        }
        Ok(loaded)
    }

    pub fn supported_locales(&self) -> Vec<String> {
        let mut locales: Vec<String> = self.catalogs.keys().cloned().collect();
        if !locales.iter().any(|locale| locale == "en") {
            locales.push("en".into());
        }
        locales.push(PSEUDO_LOCALE.into());
        locales.sort();
        locales.dedup();
        locales
    }

    pub fn has_locale(&self, locale: &str) -> bool {
        locale == PSEUDO_LOCALE || self.catalogs.contains_key(locale)
    }

    pub fn translate(&self, locale: &str, key: MessageKey) -> String {
        if locale == PSEUDO_LOCALE {
            return format!("⟦{}⟧", key.english());
        }
        self.catalogs
            .get(locale)
            .and_then(|catalog| catalog.get(key.id()))
            .cloned()
            .unwrap_or_else(|| key.english().to_string())
    }

    pub fn entry_count(&self, locale: &str) -> usize {
        self.catalogs.get(locale).map_or(0, |catalog| catalog.len())
    }

    /// Validate completeness and unused keys against [`MessageKey::ALL`].
    pub fn validate_english(&self) -> Result<(), String> {
        let catalog = self
            .catalogs
            .get("en")
            .ok_or_else(|| "missing English catalog".to_string())?;
        for key in MessageKey::ALL {
            if !catalog.contains_key(key.id()) {
                return Err(format!("missing Fluent key: {}", key.id()));
            }
        }
        let known: std::collections::HashSet<&str> =
            MessageKey::ALL.iter().map(|key| key.id()).collect();
        for key in catalog.keys() {
            if !known.contains(key.as_str()) {
                return Err(format!("unused Fluent key: {key}"));
            }
        }
        // Plural forms must both exist.
        for id in ["messages-count-one", "messages-count-other"] {
            if !catalog.contains_key(id) {
                return Err(format!("missing plural key: {id}"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod locale_tests {
    use super::*;

    #[test]
    fn english_catalog_is_complete_and_pseudo_locale_changes_visible_strings() {
        let catalog = LocaleCatalog::embedded();
        catalog.validate_english().unwrap();
        assert!(catalog.entry_count("en") >= MessageKey::ALL.len());
        assert!(catalog.supported_locales().contains(&"en".to_string()));
        assert!(catalog
            .supported_locales()
            .contains(&PSEUDO_LOCALE.to_string()));
        let english = catalog.translate("en", MessageKey::SettingsAccount);
        let pseudo = catalog.translate(PSEUDO_LOCALE, MessageKey::SettingsAccount);
        assert_ne!(english, pseudo);
        assert!(pseudo.contains(&english));
        assert_eq!(catalog.translate("missing", MessageKey::AppTitle), "tgx");
    }
}

/// Translate with `{name}` placeholder substitution.
pub fn translate_args(locale: &str, key: MessageKey, args: &[(&str, &str)]) -> String {
    let mut text = translate(locale, key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// Pluralized message count with fallback-locale behaviour.
pub fn message_count(locale: &str, count: u64) -> String {
    let key = if count == 1 {
        MessageKey::MessagesCountOne
    } else {
        MessageKey::MessagesCountOther
    };
    translate_args(locale, key, &[("count", &count.to_string())])
}

/// Raw Fluent resource shipped with the crate.
pub const EN_AUTH_FTL: &str = include_str!("../locales/en/auth.ftl");

/// Main shell Fluent resource shipped with the crate.
pub const EN_MAIN_FTL: &str = include_str!("../locales/en/main.ftl");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_fluent_resource_entry() {
        for key in MessageKey::ALL {
            let id = key.id();
            let entry = format!("{id} =");
            assert!(
                EN_AUTH_FTL.contains(&entry) || EN_MAIN_FTL.contains(&entry),
                "missing Fluent entry for {id}"
            );
        }
    }

    #[test]
    fn unknown_locale_falls_back_to_english() {
        assert_eq!(
            translate("zz-ZZ", MessageKey::PhoneTitle),
            MessageKey::PhoneTitle.english()
        );
        assert_eq!(message_count("zz-ZZ", 3), "3 messages");
        assert_eq!(message_count("en", 1), "1 message");
        assert_eq!(message_count("en", 2), "2 messages");
    }

    #[test]
    fn placeholder_args_are_substituted() {
        assert_eq!(
            translate_args("en", MessageKey::CodeSentTo, &[("phone", "+1555")]),
            "Code sent to +1555"
        );
    }
}
