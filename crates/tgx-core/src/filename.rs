//! Shared filename sanitization and output-path helpers.
//!
//! The CLI downloader and desktop media pipeline both use these rules so a
//! file downloaded from either surface gets the same safe basename, extension,
//! collision handling, and `.part` naming.

use std::path::{Component, Path, PathBuf};

/// Sanitize an untrusted filename into a safe single path component.
///
/// Mirrors the CLI downloader rules: strip directory components, replace
/// reserved/control characters, trim leading/trailing dots and spaces, prefix
/// Windows reserved device names, and fall back to `download`.
pub fn sanitize_filename(name: &str) -> String {
    let normalized_input = name.replace('\\', "/");
    let basename = Path::new(&normalized_input)
        .file_name()
        .and_then(|part| part.to_str())
        .unwrap_or(name);
    let mut sanitized: String = basename
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();

    sanitized = sanitized.trim_matches(['.', ' ']).to_string();
    sanitized = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");

    if sanitized.is_empty() {
        sanitized = "download".to_string();
    }

    let (stem, ext) = split_extension(&sanitized);
    let stem = stem.trim_end_matches(['.', ' ']);
    let ext = ext.trim_matches(['.', ' ']);
    let normalized_stem = if is_windows_reserved_name(stem) {
        format!("_{}", stem)
    } else {
        stem.to_string()
    };
    if ext.is_empty() {
        normalized_stem
    } else {
        format!("{}.{}", normalized_stem, ext)
    }
}

/// Join a sanitized filename to `out_dir`, rejecting traversal.
pub fn safe_output_path(out_dir: &Path, filename: &str) -> Result<PathBuf, String> {
    let sanitized = sanitize_filename(filename);
    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        return Err("Resolved filename was empty after sanitization".to_string());
    }
    let path = out_dir.join(&sanitized);
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("Refusing to write outside of the output directory".to_string());
    }
    Ok(path)
}

/// Append `.part` to a target path for resumable downloads.
pub fn partial_download_path(out_path: &Path) -> PathBuf {
    let mut filename = out_path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    filename.push(".part");
    out_path.with_file_name(filename)
}

/// Sidecar file that records completed segments for a `.part` download.
pub fn partial_download_state_path(part_path: &Path) -> PathBuf {
    let mut filename = part_path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    filename.push(".state");
    part_path.with_file_name(filename)
}

/// Choose a non-colliding `name (N).ext` path using a caller-supplied existence
/// probe. Returns `base_path` when it is already free.
pub fn choose_suffix_output_path(
    base_path: &Path,
    exists: impl Fn(&Path) -> bool,
) -> Result<PathBuf, String> {
    let partial = partial_download_path(base_path);
    if !exists(base_path) && !exists(&partial) {
        return Ok(base_path.to_path_buf());
    }
    let stem = base_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("file");
    let ext = base_path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| format!(".{}", ext))
        .unwrap_or_default();
    for index in 1..10_000usize {
        let candidate = base_path.with_file_name(format!("{} ({}){}", stem, index, ext));
        if !exists(&candidate) && !exists(&partial_download_path(&candidate)) {
            return Ok(candidate);
        }
    }
    Err(format!(
        "Could not find a free suffixed filename for '{}'",
        base_path.display()
    ))
}

/// Windows reserved device names are prefixed with `_`.
pub fn is_windows_reserved_name(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Map common MIME types to a filename extension, matching CLI behavior.
pub fn mime_to_ext(mime: &str) -> &'static str {
    match mime {
        "video/mp4" => ".mp4",
        "video/x-matroska" => ".mkv",
        "video/webm" => ".webm",
        "video/quicktime" => ".mov",
        "audio/mpeg" => ".mp3",
        "audio/ogg" => ".ogg",
        "audio/opus" => ".opus",
        "audio/aac" => ".aac",
        "audio/flac" => ".flac",
        "image/jpeg" => ".jpg",
        "image/png" => ".png",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "application/pdf" => ".pdf",
        "application/zip" => ".zip",
        "application/x-tar" => ".tar",
        "application/gzip" => ".gz",
        _ => "",
    }
}

fn split_extension(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_traversal_reserved_names_and_control_chars() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("..\\..\\evil.txt"), "evil.txt");
        assert_eq!(sanitize_filename("CON"), "_CON");
        assert_eq!(sanitize_filename("con.txt"), "_con.txt");
        assert_eq!(sanitize_filename("a:b*c?.txt"), "a_b_c_.txt");
        assert_eq!(sanitize_filename("  ..  "), "download");
        assert_eq!(sanitize_filename("report\u{0007}.pdf"), "report_.pdf");
        assert_eq!(sanitize_filename(""), "download");
    }

    #[test]
    fn safe_output_path_and_partial_path_match_cli_rules() {
        let dir = Path::new("/tmp/out");
        let path = safe_output_path(dir, "../../evil.bin").unwrap();
        assert_eq!(path, dir.join("evil.bin"));
        assert_eq!(partial_download_path(&path), dir.join("evil.bin.part"));
        assert_eq!(
            choose_suffix_output_path(&dir.join("a.bin"), |p| {
                p == dir.join("a.bin") || p == dir.join("a (1).bin")
            })
            .unwrap(),
            dir.join("a (2).bin")
        );
    }

    #[test]
    fn mime_extensions_match_cli() {
        assert_eq!(mime_to_ext("image/jpeg"), ".jpg");
        assert_eq!(mime_to_ext("video/mp4"), ".mp4");
        assert_eq!(mime_to_ext("application/octet-stream"), "");
    }
}
