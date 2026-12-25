//! About screen content sourced from build metadata and runtime paths.

use std::path::{Path, PathBuf};

use crate::i18n::MessageKey;

pub const ABOUT_LINKS: &[(&str, &str)] = &[
    ("Telegram", "https://telegram.org"),
    ("tgx source", "https://github.com/ffimnsr/tgx"),
];

pub const KNOWN_LIMITATIONS: &[&str] = &[
    "Audio/video playback and streaming are deferred (TD-402/TD-415).",
    "Tray icon and unread badge are deferred (TD-261).",
    "Proxy settings are deferred until grammers support is added (TD-258/TD-413).",
    "Native OS notification and file-dialog adapters require platform crates unavailable offline.",
    "Fluent .ftl bundle loading remains deferred; the built-in English fallback catalog is used.",
    "Folder management (create/edit/delete/reorder) is deferred; chat rows can toggle membership in existing folders (TD-312).",
    "The passcode encrypts app-owned settings and media cache, not the session/store database (ADR 0010).",
];

pub const BUILD_COMMIT: &str = env!("TGX_BUILD_COMMIT");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutInfo {
    pub version: &'static str,
    pub commit: &'static str,
    pub links: &'static [(&'static str, &'static str)],
    pub log_location: String,
    pub licenses: &'static str,
    pub known_limitations: &'static [&'static str],
}

impl AboutInfo {
    pub fn current(log_root: Option<&Path>) -> Self {
        let log_location = log_root
            .map(|path| path.join("tgx.log").to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                std::env::temp_dir()
                    .join("tgx.log")
                    .to_string_lossy()
                    .into_owned()
            });
        Self {
            version: env!("CARGO_PKG_VERSION"),
            commit: BUILD_COMMIT,
            links: ABOUT_LINKS,
            log_location,
            licenses: "tgx is MIT licensed. Dependencies retain their own licenses; see docs/DEPENDENCIES.md.",
            known_limitations: KNOWN_LIMITATIONS,
        }
    }

    pub fn version_label(&self) -> String {
        format!("{} {}", MessageKey::AboutVersion.english(), self.version)
    }

    pub fn build_label(&self) -> String {
        format!("{} ({})", self.version_label(), self.commit)
    }

    pub fn log_path(&self) -> PathBuf {
        PathBuf::from(&self.log_location)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_matches_build_metadata_and_contains_required_sections() {
        let info = AboutInfo::current(Some(Path::new("/tmp/tgx-logs")));
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(!info.commit.is_empty());
        assert!(info.version_label().contains(env!("CARGO_PKG_VERSION")));
        assert!(info.build_label().contains(info.commit));
        assert_eq!(info.log_location, "/tmp/tgx-logs/tgx.log");
        assert!(!info.links.is_empty());
        assert!(info.licenses.contains("MIT"));
        assert!(info.known_limitations.len() >= 4);
        assert!(info.log_path().ends_with("tgx.log"));
    }
}
