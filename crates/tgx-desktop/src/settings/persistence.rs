//! Persisted desktop settings sections and local passcode entry point state.

use serde::{Deserialize, Serialize};

use crate::i18n::MessageKey;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageSettings {
    pub download_dir: String,
    pub retention_days: u32,
    pub cache_limit_bytes: u64,
}

impl Default for StorageSettings {
    fn default() -> Self {
        Self {
            download_dir: String::new(),
            retention_days: 30,
            cache_limit_bytes: 2 * 1024 * 1024 * 1024,
        }
    }
}

impl StorageSettings {
    pub fn set_download_dir(&mut self, path: impl Into<String>) {
        self.download_dir = path.into();
    }

    pub fn set_retention_days(&mut self, days: u32) {
        self.retention_days = days.clamp(1, 3650);
    }

    pub fn set_cache_limit_bytes(&mut self, bytes: u64) {
        self.cache_limit_bytes = bytes;
    }
}

/// Entry point for the Phase 10 passcode lock. Phase 9 wires the settings row
/// and explains the setup boundary without pretending a passcode is active.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PasscodeEntryState {
    pub visible: bool,
    pub configured: bool,
    pub notice: Option<MessageKey>,
}

impl PasscodeEntryState {
    pub fn open(&mut self) {
        self.visible = true;
        self.notice = Some(MessageKey::SettingsPasscodeEntry);
    }

    pub fn close(&mut self) {
        self.visible = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_settings_clamp_retention_and_passcode_entry_opens() {
        let mut settings = StorageSettings::default();
        settings.set_download_dir("/tmp/downloads");
        settings.set_retention_days(0);
        assert_eq!(settings.retention_days, 1);
        settings.set_retention_days(99999);
        assert_eq!(settings.retention_days, 3650);
        settings.set_cache_limit_bytes(1024);
        assert_eq!(settings.cache_limit_bytes, 1024);
        let mut passcode = PasscodeEntryState::default();
        assert!(!passcode.visible);
        passcode.open();
        assert!(passcode.visible);
        assert_eq!(passcode.notice, Some(MessageKey::SettingsPasscodeEntry));
        passcode.close();
        assert!(!passcode.visible);
    }
}
