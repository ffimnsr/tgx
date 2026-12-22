//! Atomic versioned settings file with forward-compatible defaults.
//!
//! Settings are stored as a versioned JSON document. Unknown fields from newer
//! versions are ignored on load, missing fields fall back to defaults, and
//! writes use a temp file + fsync + atomic rename so a crash never leaves a
//! partially written settings file.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::error::{StoreError, StoreResult};
use crate::paths;

pub const SETTINGS_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppSettings {
    pub version: u32,
    pub theme: String,
    pub locale: String,
    pub output_dir: String,
    pub cache_limit_bytes: u64,
    pub auto_download_media: bool,
    pub send_read_receipts: bool,
    pub notifications_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            theme: "system".into(),
            locale: "en".into(),
            output_dir: String::new(),
            cache_limit_bytes: 512 * 1024 * 1024,
            auto_download_media: false,
            send_read_receipts: true,
            notifications_enabled: true,
        }
    }
}

/// Settings file handle.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load settings, returning defaults when the file is missing. Missing
    /// fields use defaults; unknown fields are ignored for forward compatibility.
    pub fn load(&self) -> StoreResult<AppSettings> {
        if !self.path.exists() {
            return Ok(AppSettings::default());
        }
        let bytes = fs::read(&self.path).map_err(|e| StoreError::io(&self.path, e))?;
        let mut settings: AppSettings = serde_json::from_slice(&bytes)
            .map_err(|e| StoreError::InvalidData(format!("invalid settings file: {e}")))?;
        settings.version = settings.version.max(1);
        Ok(settings)
    }

    /// Crash-safe atomic write: temp file in the same directory, fsync file and
    /// directory, then rename over the target.
    pub fn save(&self, settings: &AppSettings) -> StoreResult<()> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                paths::ensure_private_dir(parent)?;
            }
        }
        let mut normalized = settings.clone();
        normalized.version = SETTINGS_VERSION;
        let json = serde_json::to_vec_pretty(&normalized)
            .map_err(|e| StoreError::InvalidData(format!("failed to serialize settings: {e}")))?;

        let tmp_path = temp_sibling(&self.path);
        {
            let mut file = paths::create_private_file(&tmp_path)?;
            file.write_all(&json)
                .map_err(|e| StoreError::io(&tmp_path, e))?;
            file.write_all(b"\n")
                .map_err(|e| StoreError::io(&tmp_path, e))?;
            file.sync_all().map_err(|e| StoreError::io(&tmp_path, e))?;
        }
        paths::ensure_private_file(&tmp_path)?;
        fs::rename(&tmp_path, &self.path).map_err(|e| StoreError::io(&self.path, e))?;
        if let Some(parent) = self.path.parent() {
            if let Ok(dir) = File::open(parent) {
                let _ = dir.sync_all();
            }
        }
        paths::ensure_private_file(&self.path)?;
        Ok(())
    }

    /// Load, mutate, and atomically persist settings.
    pub fn update(&self, mutate: impl FnOnce(&mut AppSettings)) -> StoreResult<AppSettings> {
        let mut settings = self.load()?;
        mutate(&mut settings);
        self.save(&settings)?;
        Ok(settings)
    }
}

fn temp_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "settings".into());
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    name.push(format!(".tmp-{}-{nanos}", std::process::id()));
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_missing_settings_returns_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path().join("settings.json"));
        assert_eq!(store.load().unwrap(), AppSettings::default());
    }

    #[test]
    fn test_forward_compatible_missing_and_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Older file missing most fields plus a future field.
        fs::write(&path, r#"{"version":1,"theme":"dark","future_flag":true}"#).unwrap();
        let store = SettingsStore::new(&path);
        let loaded = store.load().unwrap();
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.locale, "en");
        assert_eq!(
            loaded.cache_limit_bytes,
            AppSettings::default().cache_limit_bytes
        );
    }

    #[test]
    fn test_atomic_save_roundtrip_and_no_temp_leftover() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        let store = SettingsStore::new(&path);
        let updated = store
            .update(|s| {
                s.theme = "light".into();
                s.locale = "de".into();
            })
            .unwrap();
        assert_eq!(updated.theme, "light");
        assert_eq!(store.load().unwrap().locale, "de");
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn test_corrupt_settings_file_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, b"{not json").unwrap();
        assert!(SettingsStore::new(&path).load().is_err());
    }
}
