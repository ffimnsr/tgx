//! App wiring for passcode lock, encrypted settings reload, and cache cipher
//! synchronization.

use std::sync::Arc;
use std::time::Instant;

use tgx_core::api::Command;

use crate::app::{App, QuickSettings, Screen};
use crate::i18n::MessageKey;
use crate::passcode::{read_settings_payload, PasscodeError, UnlockOutcome};
use crate::theme::ThemeMode;

impl App {
    pub fn passcode_configured(&self) -> bool {
        self.passcode.is_configured()
    }

    pub fn passcode_locked(&self) -> bool {
        self.passcode.is_locked()
    }

    pub fn enable_passcode(
        &mut self,
        passcode: &str,
        idle_timeout_secs: u64,
        now: Instant,
    ) -> Result<(), MessageKey> {
        self.passcode
            .enable(passcode, idle_timeout_secs, now)
            .map_err(map_passcode_error)?;
        self.sync_media_cache_cipher();
        self.save_settings()?;
        Ok(())
    }

    pub fn disable_passcode(&mut self, passcode: &str, now: Instant) -> Result<(), MessageKey> {
        self.passcode
            .disable(passcode, now)
            .map_err(map_passcode_error)?;
        // Cache payloads encrypted with the old passcode are not readable after
        // disabling; clear them instead of leaving undecryptable files behind.
        if let Some(cache) = &mut self.media_cache {
            cache.clear();
            let account_dir = cache.root().join(cache.account_id());
            let _ = std::fs::remove_dir_all(account_dir);
            cache.set_cipher(None);
        }
        self.save_settings()?;
        Ok(())
    }

    pub fn lock_passcode_now(&mut self, now: Instant) {
        if !self.passcode.is_configured() || self.passcode.is_locked() {
            return;
        }
        if self.screen != Screen::Locked {
            self.screen_after_unlock = Some(self.screen);
        }
        self.passcode.lock(now);
        self.screen = Screen::Locked;
        self.sync_media_cache_cipher();
    }

    pub fn on_minimize(&mut self, now: Instant) -> bool {
        if self.passcode.on_minimize(now) {
            if self.screen != Screen::Locked {
                self.screen_after_unlock = Some(self.screen);
            }
            self.screen = Screen::Locked;
            self.sync_media_cache_cipher();
            true
        } else {
            false
        }
    }

    pub fn tick_passcode(&mut self, now: Instant) -> bool {
        if self.passcode.tick(now) {
            if self.screen != Screen::Locked {
                self.screen_after_unlock = Some(self.screen);
            }
            self.screen = Screen::Locked;
            self.sync_media_cache_cipher();
            true
        } else {
            false
        }
    }

    pub fn record_user_activity(&mut self, now: Instant) {
        self.passcode.record_activity(now);
    }

    pub fn unlock_passcode(
        &mut self,
        passcode: &str,
        now: Instant,
    ) -> Result<Vec<Command>, MessageKey> {
        match self
            .passcode
            .unlock(passcode, now)
            .map_err(map_passcode_error)?
        {
            UnlockOutcome::Unlocked => self.finish_unlock(),
            UnlockOutcome::WrongPasscode { .. } | UnlockOutcome::LockedOut { .. } => {
                Err(MessageKey::PasswordWrong)
            }
        }
    }

    pub fn submit_passcode_entry(&mut self, now: Instant) -> Result<Vec<Command>, MessageKey> {
        match self
            .passcode
            .unlock_entry(now)
            .map_err(map_passcode_error)?
        {
            UnlockOutcome::Unlocked => self.finish_unlock(),
            UnlockOutcome::WrongPasscode { .. } | UnlockOutcome::LockedOut { .. } => {
                Err(MessageKey::PasswordWrong)
            }
        }
    }

    fn finish_unlock(&mut self) -> Result<Vec<Command>, MessageKey> {
        self.reload_settings_after_unlock()?;
        self.sync_media_cache_cipher();
        let target = self.screen_after_unlock.take().unwrap_or(Screen::Intro);
        self.screen = target;
        if target == Screen::Main {
            Ok(self.initialize_main())
        } else {
            Ok(Vec::new())
        }
    }

    pub fn sync_media_cache_cipher(&mut self) {
        let Some(cache) = &mut self.media_cache else {
            return;
        };
        let cipher = if self.passcode.is_configured() && !self.passcode.is_locked() {
            self.passcode
                .cache_cipher()
                .map(|cipher| Arc::new(cipher) as Arc<dyn tgx_store::crypto::PasscodeCipher>)
        } else {
            None
        };
        cache.set_cipher(cipher);
    }

    pub fn reload_settings_after_unlock(&mut self) -> Result<(), MessageKey> {
        let raw = read_settings_payload(&self.quick_settings_path, &self.passcode)
            .map_err(map_passcode_error)?;
        let Some(bytes) = raw else {
            return Ok(());
        };
        let was_encrypted = crate::crypto::is_encrypted_envelope(
            &std::fs::read(&self.quick_settings_path).unwrap_or_default(),
        );
        let quick: QuickSettings = serde_json::from_slice(&bytes).unwrap_or_default();
        self.apply_quick_settings(quick);
        if self.passcode.is_configured() && !was_encrypted {
            self.save_settings()?;
        }
        Ok(())
    }

    fn apply_quick_settings(&mut self, quick: QuickSettings) {
        self.intro.language = quick.language;
        self.intro.theme = quick.theme;
        self.appearance = quick.appearance;
        self.notification_settings = quick.notifications;
        self.notification_dispatcher
            .set_settings(self.notification_settings.clone());
        self.storage = quick.storage;
        let mode = ThemeMode::parse(&self.intro.theme);
        self.appearance.set_theme(mode);
        self.appearance.apply(&mut self.theme);
        self.set_media_cache_limit(self.storage.cache_limit_bytes);
    }

    /// Apply the configured boot target, honoring an enabled passcode lock.
    pub(crate) fn apply_boot_lock(&mut self, target: Screen) {
        if self.passcode.is_configured() {
            self.screen_after_unlock = Some(target);
            self.screen = Screen::Locked;
        } else {
            self.screen = target;
        }
    }
}

fn map_passcode_error(error: PasscodeError) -> MessageKey {
    match error {
        PasscodeError::InvalidPasscode | PasscodeError::WrongPasscode { .. } => {
            MessageKey::PasswordWrong
        }
        PasscodeError::LockedOut { .. } => MessageKey::PasswordWrong,
        PasscodeError::AlreadyConfigured
        | PasscodeError::NotConfigured
        | PasscodeError::Corrupt
        | PasscodeError::Io(_)
        | PasscodeError::Crypto(_) => MessageKey::MainErrorTitle,
    }
}
