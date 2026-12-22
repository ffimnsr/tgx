use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

use crate::session::ensure_parent_dir;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppConfig {
    pub telegram_api_id: i32,
    pub telegram_api_hash: String,
}

pub fn load_config(path: &Path) -> Result<Option<AppConfig>> {
    if !path.exists() {
        return Ok(None);
    }

    let contents = fs::read_to_string(path)
        .with_context(|| format!("Failed to read config file '{}'", path.display()))?;
    let config = toml::from_str(&contents)
        .with_context(|| format!("Failed to parse config file '{}'", path.display()))?;
    Ok(Some(config))
}

pub fn render_config(config: &AppConfig) -> Result<String> {
    toml::to_string_pretty(config).context("Failed to render config.toml")
}

pub fn write_config(path: &Path, config: &AppConfig) -> Result<()> {
    ensure_parent_dir(path)?;
    let rendered = render_config(config)?;
    fs::write(path, rendered)
        .with_context(|| format!("Failed to write config file '{}'", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_load_config_missing_file() {
        let path = PathBuf::from("/tmp/tgx-config-missing.toml");
        let loaded = load_config(&path).unwrap();
        assert!(loaded.is_none());
    }

    #[test]
    fn test_load_config_parses_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "telegram_api_id = 12345\ntelegram_api_hash = \"abcdef\"\n",
        )
        .unwrap();

        let loaded = load_config(&path).unwrap().unwrap();
        assert_eq!(
            loaded,
            AppConfig {
                telegram_api_id: 12345,
                telegram_api_hash: "abcdef".to_string(),
            }
        );
    }

    #[test]
    fn test_load_config_rejects_invalid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "not valid toml = [").unwrap();
        assert!(load_config(&path).is_err());
    }

    #[test]
    fn test_render_and_write_config_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.toml");
        let config = AppConfig {
            telegram_api_id: 42,
            telegram_api_hash: "hash".to_string(),
        };
        write_config(&path, &config).unwrap();
        assert_eq!(load_config(&path).unwrap().unwrap(), config);
    }
}
