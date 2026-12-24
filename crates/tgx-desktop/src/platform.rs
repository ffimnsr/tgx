//! Platform integration boundaries: native file dialogs, clipboard, URL
//! scheme registration, and single-instance argument forwarding.
//!
//! Platform crates (`rfd`, `arboard`, `notify-rust`) are unavailable in the
//! offline cache. Fake implementations exercise the same interfaces in tests;
//! OS adapters are documented in `docs/adr/0009-desktop-platform-deferrals.md`.

use std::path::PathBuf;

use crate::deep_links::{parse_deep_link, DeepLinkAction};

pub trait FileDialog {
    fn pick_files(&mut self) -> Vec<PathBuf>;
    fn save_file(&mut self, suggested_name: &str) -> Option<PathBuf>;
}

#[derive(Debug, Clone, Default)]
pub struct FakeFileDialog {
    next_picks: Vec<PathBuf>,
    next_save: Option<PathBuf>,
    save_requests: Vec<String>,
}

impl FakeFileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn queue_picks(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.next_picks = paths.into_iter().collect();
    }

    pub fn queue_save(&mut self, path: Option<PathBuf>) {
        self.next_save = path;
    }

    pub fn save_requests(&self) -> &[String] {
        &self.save_requests
    }
}

impl FileDialog for FakeFileDialog {
    fn pick_files(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.next_picks)
    }

    fn save_file(&mut self, suggested_name: &str) -> Option<PathBuf> {
        self.save_requests.push(suggested_name.to_string());
        self.next_save.take()
    }
}

pub trait Clipboard {
    fn set_text(&mut self, text: String);
    fn get_text(&mut self) -> Option<String>;
    fn set_file_paths(&mut self, paths: Vec<PathBuf>);
    fn get_file_paths(&mut self) -> Vec<PathBuf>;
}

#[derive(Debug, Clone, Default)]
pub struct FakeClipboard {
    text: Option<String>,
    files: Vec<PathBuf>,
}

impl FakeClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn seed_text(&mut self, text: impl Into<String>) {
        self.text = Some(text.into());
    }

    pub fn seed_files(&mut self, paths: Vec<PathBuf>) {
        self.files = paths;
    }
}

impl Clipboard for FakeClipboard {
    fn set_text(&mut self, text: String) {
        self.text = Some(text);
    }

    fn get_text(&mut self) -> Option<String> {
        self.text.clone()
    }

    fn set_file_paths(&mut self, paths: Vec<PathBuf>) {
        self.files = paths;
    }

    fn get_file_paths(&mut self) -> Vec<PathBuf> {
        self.files.clone()
    }
}

#[derive(Debug, Default)]
pub struct PlatformServices {
    pub file_dialog: FakeFileDialog,
    pub clipboard: FakeClipboard,
}

impl PlatformServices {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Descriptor for OS URL-scheme registration. Packaging artifacts consume this
/// metadata; registration itself is a packaging/manual step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UrlSchemeDescriptor {
    pub scheme: &'static str,
    pub linux_desktop_entry: &'static str,
    pub macos_info_plist_key: &'static str,
    pub windows_registry_key: &'static str,
}

pub fn url_scheme_descriptor() -> UrlSchemeDescriptor {
    UrlSchemeDescriptor {
        scheme: "tg",
        linux_desktop_entry: "MimeType=x-scheme-handler/tg;",
        macos_info_plist_key: "CFBundleURLSchemes: [tg]",
        windows_registry_key: "HKCU\\Software\\Classes\\tg",
    }
}

/// Validate an external URL (strictly `http://` or `https://` with no control
/// characters or whitespace) and spawn the OS handler without a shell.
pub fn open_external_url(url: &str) -> Result<(), String> {
    validate_external_url(url)?;
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    };
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Open a local directory in the OS file manager without invoking a shell.
pub fn open_local_path(path: &std::path::Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Only absolute local paths may be opened.".to_string());
    }
    if path.to_string_lossy().chars().any(char::is_control) {
        return Err("Path contains invalid control characters.".to_string());
    }
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    };
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Strictly validate that an external URL uses `http://` or `https://` and has
/// no whitespace or control characters.
pub fn validate_external_url(url: &str) -> Result<(), String> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("Only http:// and https:// URLs may be opened externally.".to_string());
    }
    if url.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err("URL contains invalid whitespace or control characters.".to_string());
    }
    Ok(())
}

/// Parse command-line arguments into deep-link candidates. Non-link arguments
/// are ignored; malformed/unsafe links remain `Unsupported` and never navigate.
pub fn parse_launch_args(args: &[String]) -> Vec<DeepLinkAction> {
    args.iter()
        .filter(|arg| {
            let lower = arg.to_ascii_lowercase();
            lower.starts_with("tg://")
                || lower.starts_with("https://")
                || lower.starts_with("http://")
                || lower.starts_with("t.me/")
        })
        .map(|arg| parse_deep_link(arg))
        .collect()
}

/// Single-instance forwarding boundary. When another instance owns the lock,
/// launch arguments are forwarded as deep links to the primary instance.
#[derive(Debug, Clone, Default)]
pub struct SingleInstanceBridge {
    forwarded: Vec<String>,
}

impl SingleInstanceBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn forward(&mut self, args: &[String]) -> Vec<DeepLinkAction> {
        let links: Vec<String> = args
            .iter()
            .filter(|arg| {
                let lower = arg.to_ascii_lowercase();
                lower.starts_with("tg://")
                    || lower.starts_with("https://")
                    || lower.starts_with("http://")
                    || lower.starts_with("t.me/")
            })
            .cloned()
            .collect();
        self.forwarded.extend(links.iter().cloned());
        parse_launch_args(&links)
    }

    pub fn forwarded(&self) -> &[String] {
        &self.forwarded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_file_dialog_and_clipboard_cover_pick_save_copy_paste() {
        let mut dialog = FakeFileDialog::new();
        dialog.queue_picks(vec![PathBuf::from("/tmp/a.png")]);
        dialog.queue_save(Some(PathBuf::from("/tmp/out.bin")));
        assert_eq!(dialog.pick_files(), vec![PathBuf::from("/tmp/a.png")]);
        assert_eq!(
            dialog.save_file("out.bin"),
            Some(PathBuf::from("/tmp/out.bin"))
        );
        assert_eq!(dialog.save_requests(), &["out.bin".to_string()]);

        let mut clipboard = FakeClipboard::new();
        clipboard.set_text("hello".into());
        assert_eq!(clipboard.get_text().as_deref(), Some("hello"));
        clipboard.set_file_paths(vec![PathBuf::from("/tmp/a.png")]);
        assert_eq!(clipboard.get_file_paths().len(), 1);
    }

    #[test]
    fn launch_args_forward_safe_links_and_descriptor_is_complete() {
        let descriptor = url_scheme_descriptor();
        assert_eq!(descriptor.scheme, "tg");
        assert!(descriptor
            .linux_desktop_entry
            .contains("x-scheme-handler/tg"));
        let args = vec![
            "tgx".to_string(),
            "tg://resolve?domain=alice".to_string(),
            "javascript:alert(1)".to_string(),
        ];
        let actions = parse_launch_args(&args);
        assert_eq!(actions.len(), 1);
        assert!(matches!(actions[0], DeepLinkAction::OpenChat { .. }));
        let mut bridge = SingleInstanceBridge::new();
        let forwarded = bridge.forward(&args);
        assert_eq!(forwarded, actions);
        assert_eq!(bridge.forwarded(), &["tg://resolve?domain=alice"]);
    }
}
