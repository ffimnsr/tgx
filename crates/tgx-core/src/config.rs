use anyhow::{bail, Context, Result};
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

/// Load Telegram API credentials from environment variables (`TELEGRAM_API_ID`
/// or `API_ID`, and `TELEGRAM_API_HASH` or `API_HASH`).
pub fn load_config_from_env() -> Result<Option<AppConfig>> {
    load_config_from_env_with(|key| std::env::var(key).ok())
}

/// Pure env-lookup variant of [`load_config_from_env`] for deterministic tests.
pub fn load_config_from_env_with<F>(get: F) -> Result<Option<AppConfig>>
where
    F: Fn(&str) -> Option<String>,
{
    let non_empty = |key: &str| {
        get(key)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let raw_id = non_empty("TELEGRAM_API_ID").or_else(|| non_empty("API_ID"));
    let raw_hash = non_empty("TELEGRAM_API_HASH").or_else(|| non_empty("API_HASH"));

    match (raw_id, raw_hash) {
        (None, None) => Ok(None),
        (Some(_), None) | (None, Some(_)) => {
            bail!("Both TELEGRAM_API_ID/API_ID and TELEGRAM_API_HASH/API_HASH must be set")
        }
        (Some(id_str), Some(hash)) => {
            let api_id: i32 = id_str
                .parse()
                .context("TELEGRAM_API_ID / API_ID must be a valid integer")?;
            if api_id <= 0 {
                bail!("TELEGRAM_API_ID / API_ID must be a positive integer");
            }
            Ok(Some(AppConfig {
                telegram_api_id: api_id,
                telegram_api_hash: hash,
            }))
        }
    }
}

/// Load API config from environment variables first, falling back to `config.toml`.
pub fn load_effective_config(path: &Path) -> Result<Option<AppConfig>> {
    load_effective_config_with(path, |key| std::env::var(key).ok())
}

/// Pure env-lookup variant of [`load_effective_config`] for deterministic tests.
pub fn load_effective_config_with<F>(path: &Path, get: F) -> Result<Option<AppConfig>>
where
    F: Fn(&str) -> Option<String>,
{
    if let Some(config) = load_config_from_env_with(get)? {
        return Ok(Some(config));
    }
    load_config(path)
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

    #[test]
    fn test_load_config_from_env_supports_telegram_and_short_names() {
        let loaded = load_config_from_env_with(|key| match key {
            "API_ID" => Some(" 98765 ".to_string()),
            "API_HASH" => Some(" 0123456789abcdef0123456789abcdef ".to_string()),
            _ => None,
        })
        .unwrap()
        .unwrap();
        assert_eq!(loaded.telegram_api_id, 98765);
        assert_eq!(loaded.telegram_api_hash, "0123456789abcdef0123456789abcdef");

        let preferred = load_config_from_env_with(|key| match key {
            "TELEGRAM_API_ID" => Some("111".to_string()),
            "API_ID" => Some("222".to_string()),
            "TELEGRAM_API_HASH" => Some("aaaa".to_string()),
            "API_HASH" => Some("bbbb".to_string()),
            _ => None,
        })
        .unwrap()
        .unwrap();
        assert_eq!(preferred.telegram_api_id, 111);
        assert_eq!(preferred.telegram_api_hash, "aaaa");
    }

    #[test]
    fn test_load_config_from_env_rejects_partial_or_invalid() {
        assert!(load_config_from_env_with(|key| match key {
            "API_ID" => Some("12345".to_string()),
            _ => None,
        })
        .is_err());

        assert!(load_config_from_env_with(|key| match key {
            "API_ID" => Some("0".to_string()),
            "API_HASH" => Some("hash".to_string()),
            _ => None,
        })
        .is_err());

        assert!(load_config_from_env_with(|_| None).unwrap().is_none());
    }

    #[test]
    fn test_load_effective_config_prefers_env_then_falls_back_to_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        write_config(
            &path,
            &AppConfig {
                telegram_api_id: 10,
                telegram_api_hash: "filehash".to_string(),
            },
        )
        .unwrap();

        let from_env = load_effective_config_with(&path, |key| match key {
            "API_ID" => Some("20".to_string()),
            "API_HASH" => Some("envhash".to_string()),
            _ => None,
        })
        .unwrap()
        .unwrap();
        assert_eq!(from_env.telegram_api_id, 20);
        assert_eq!(from_env.telegram_api_hash, "envhash");

        let from_file = load_effective_config_with(&path, |_| None)
            .unwrap()
            .unwrap();
        assert_eq!(from_file.telegram_api_id, 10);
        assert_eq!(from_file.telegram_api_hash, "filehash");
    }
}
