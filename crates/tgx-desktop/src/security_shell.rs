//! Confirmation flows for cache clearing and scoped local-data deletion.

use tgx_core::api::ApiError;
use tgx_store::cache::CleanupReport;

use crate::app::App;
use crate::i18n::MessageKey;
use crate::overlay::{OverlayFocus, OverlayKind};

impl App {
    pub fn request_clear_cache(&mut self) {
        if self
            .main
            .overlays
            .top()
            .is_some_and(|entry| entry.kind == OverlayKind::ConfirmClearCache)
        {
            return;
        }
        let opener = self.main.focus.overlay_focus();
        self.main
            .overlays
            .push(OverlayKind::ConfirmClearCache, opener);
    }

    pub fn cancel_clear_cache(&mut self) {
        if self
            .main
            .overlays
            .top()
            .is_some_and(|entry| entry.kind == OverlayKind::ConfirmClearCache)
        {
            self.main.overlays.close_top();
        }
    }

    pub fn is_confirming_clear_cache(&self) -> bool {
        self.main
            .overlays
            .top()
            .is_some_and(|entry| entry.kind == OverlayKind::ConfirmClearCache)
    }

    /// Clear only cache tables and cache-root files. Accounts, sessions,
    /// settings, drafts, outbox, and message history stay intact.
    pub async fn confirm_clear_cache(&mut self) -> Result<CleanupReport, ApiError> {
        let report = self.clear_media_cache().await?;
        self.settings_state.status = Some(MessageKey::SettingsCacheCleared);
        self.cancel_clear_cache();
        Ok(report)
    }

    pub fn logout_scope_key(clear_local_data: bool) -> MessageKey {
        if clear_local_data {
            MessageKey::LogoutClearData
        } else {
            MessageKey::LogoutConfirm
        }
    }

    pub fn open_confirm_clear_cache_overlay(&mut self) {
        let opener = OverlayFocus::Confirm;
        self.main
            .overlays
            .push(OverlayKind::ConfirmClearCache, opener);
    }
}
