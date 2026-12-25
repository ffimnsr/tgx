//! Media security checks: MIME/size display, no auto-open/execute, decode
//! limits, and safe path handling.

use std::path::Path;

use tgx_core::filename::{is_windows_reserved_name, sanitize_filename};
use tgx_core::model::Media;

use crate::i18n::MessageKey;
use crate::media::decode::{DecodeLimits, ImageFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenPolicy {
    InlinePreview,
    ExternalWithConfirmation,
    BlockedExecutable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaSecuritySummary {
    pub display_name: String,
    pub mime_type: String,
    pub size_bytes: Option<u64>,
    pub size_label: String,
    pub policy: OpenPolicy,
    pub warning: Option<MessageKey>,
}

/// Classify a media attachment for display and explicit open actions.
pub fn summarize_media(media: &Media) -> MediaSecuritySummary {
    let name = media
        .file_name
        .as_deref()
        .map(sanitize_filename)
        .unwrap_or_else(|| format!("media_{}", media.id.0));
    let mime = media
        .mime_type
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "application/octet-stream".into());
    let executable = is_executable_extension(Path::new(&name))
        || matches!(
            mime.as_str(),
            "application/x-executable"
                | "application/x-msdownload"
                | "application/x-sh"
                | "application/x-bat"
        );
    let policy = if executable {
        OpenPolicy::BlockedExecutable
    } else if matches!(media.kind, tgx_core::model::MediaKind::Photo) {
        OpenPolicy::InlinePreview
    } else {
        OpenPolicy::ExternalWithConfirmation
    };
    let warning = if executable {
        Some(MessageKey::MainMediaSecurityBlocked)
    } else if media.size.is_some_and(|size| size > 100 * 1024 * 1024) {
        Some(MessageKey::MainMediaSecurityLargeFile)
    } else {
        None
    };
    MediaSecuritySummary {
        display_name: name,
        mime_type: mime,
        size_bytes: media.size,
        size_label: format_size(media.size),
        policy,
        warning,
    }
}

/// Download completion never opens or executes files automatically.
pub fn requires_explicit_open(policy: OpenPolicy) -> bool {
    !matches!(policy, OpenPolicy::InlinePreview)
}

/// Validate a media filename before using it for save/open.
pub fn validate_save_name(name: &str) -> Result<String, String> {
    if name.contains('\0') {
        return Err("filename contains NUL".into());
    }
    if name.trim().is_empty() || name == "." || name == ".." {
        return Err("filename is empty or a path traversal segment".into());
    }
    let sanitized = sanitize_filename(name);
    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        return Err("filename is empty after sanitization".into());
    }
    if is_windows_reserved_name(sanitized.split('.').next().unwrap_or("")) {
        return Err("filename is a reserved device name".into());
    }
    Ok(sanitized)
}

/// Validate that a declared MIME type agrees with the image header.
pub fn validate_image_mime(
    declared_mime: Option<&str>,
    format: ImageFormat,
    limits: &DecodeLimits,
) -> Result<(), String> {
    if limits.max_pixels == 0 || limits.max_width == 0 || limits.max_height == 0 {
        return Err("invalid decode limits".into());
    }
    if let Some(declared) = declared_mime {
        if declared.starts_with("image/") && declared != format.mime() {
            return Err(format!(
                "declared MIME {declared} does not match image format {}",
                format.mime()
            ));
        }
    }
    Ok(())
}

pub fn is_executable_extension(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    matches!(
        extension.as_str(),
        "exe" | "msi" | "bat" | "cmd" | "com" | "scr" | "ps1" | "sh" | "app" | "dmg" | "jar"
    )
}

pub fn format_size(size: Option<u64>) -> String {
    match size {
        None => "unknown size".to_string(),
        Some(bytes) if bytes < 1024 => format!("{bytes} B"),
        Some(bytes) if bytes < 1024 * 1024 => format!("{:.1} KiB", bytes as f64 / 1024.0),
        Some(bytes) if bytes < 1024 * 1024 * 1024 => {
            format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
        }
        Some(bytes) => format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{MediaId, MediaKind};

    fn media(name: &str, mime: &str) -> Media {
        Media {
            id: MediaId("m1".into()),
            kind: MediaKind::Document,
            mime_type: Some(mime.into()),
            size: Some(2048),
            file_name: Some(name.into()),
            width: None,
            height: None,
            duration: None,
            downloadable: true,
            waveform: None,
        }
    }

    #[test]
    fn executable_media_is_blocked_and_requires_confirmation() {
        let summary = summarize_media(&media("../../payload.exe", "application/x-msdownload"));
        assert_eq!(summary.display_name, "payload.exe");
        assert_eq!(summary.policy, OpenPolicy::BlockedExecutable);
        assert_eq!(summary.warning, Some(MessageKey::MainMediaSecurityBlocked));
        assert!(requires_explicit_open(summary.policy));
        assert_eq!(summary.size_label, "2.0 KiB");
        assert_eq!(validate_save_name("CON.txt").unwrap(), "_CON.txt");
        assert!(validate_save_name("ok.bin").is_ok());
    }

    #[test]
    fn image_mime_and_decode_limits_are_checked() {
        let limits = DecodeLimits::default();
        assert!(validate_image_mime(Some("image/png"), ImageFormat::Png, &limits).is_ok());
        assert!(validate_image_mime(Some("image/png"), ImageFormat::Jpeg, &limits).is_err());
        let zero = DecodeLimits {
            max_pixels: 0,
            ..limits
        };
        assert!(validate_image_mime(None, ImageFormat::Png, &zero).is_err());
    }
}
