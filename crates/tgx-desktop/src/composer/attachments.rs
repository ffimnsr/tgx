//! Attachment picker/drop/paste state with single-file and album commands.

use std::path::{Path, PathBuf};

use tgx_core::api::Command;
use tgx_core::model::PeerId;

use crate::i18n::MessageKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttachmentKind {
    Image,
    Video,
    Audio,
    Document,
    Other,
}

impl AttachmentKind {
    pub fn from_path(path: &Path) -> Self {
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match extension.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic" => Self::Image,
            "mp4" | "mov" | "mkv" | "webm" | "avi" => Self::Video,
            "mp3" | "ogg" | "opus" | "wav" | "flac" | "m4a" => Self::Audio,
            "pdf" | "txt" | "md" | "zip" | "json" | "csv" | "doc" | "docx" => Self::Document,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub path: PathBuf,
    pub kind: AttachmentKind,
}

impl Attachment {
    pub fn new(path: PathBuf) -> Self {
        let kind = AttachmentKind::from_path(&path);
        Self { path, kind }
    }

    pub fn path_string(&self) -> Option<&str> {
        self.path.to_str()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AttachmentState {
    items: Vec<Attachment>,
}

impl AttachmentState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn items(&self) -> &[Attachment] {
        &self.items
    }

    /// Validate and add paths, deduplicating identical entries.
    pub fn add_paths(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
    ) -> Result<usize, MessageKey> {
        let mut incoming = Vec::new();
        for path in paths {
            validate_attachment_path(&path)?;
            incoming.push(Attachment::new(path));
        }
        let mut added = 0;
        for attachment in incoming {
            if self
                .items
                .iter()
                .any(|existing| existing.path == attachment.path)
            {
                continue;
            }
            self.items.push(attachment);
            added += 1;
        }
        Ok(added)
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.items.remove(index);
        true
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|item| item.path.clone()).collect()
    }

    /// One file becomes `SendMedia`; multiple files become one `SendAlbum`.
    pub fn send_commands(&self, peer_id: PeerId, caption: Option<&str>) -> Vec<Command> {
        let paths: Vec<String> = self
            .items
            .iter()
            .filter_map(|item| item.path_string().map(str::to_string))
            .collect();
        if paths.is_empty() {
            return Vec::new();
        }
        if paths.len() == 1 {
            let caption = caption
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string);
            vec![Command::SendMedia {
                peer_id,
                media_path: paths[0].clone(),
                caption,
            }]
        } else {
            vec![Command::SendAlbum {
                peer_id,
                media_paths: paths,
            }]
        }
    }

    /// Per-file upload commands for the upload queue.
    pub fn upload_commands(&self, peer_id: PeerId) -> Vec<Command> {
        self.items
            .iter()
            .filter_map(|item| {
                item.path_string().map(|path| Command::UploadFile {
                    peer_id,
                    path: path.to_string(),
                })
            })
            .collect()
    }
}

pub fn validate_attachment_path(path: &Path) -> Result<(), MessageKey> {
    let Some(value) = path.to_str() else {
        return Err(MessageKey::ComposerUnsafeText);
    };
    if value.is_empty() || value.contains('\0') {
        return Err(MessageKey::ComposerUnsafeText);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_and_multi_file_commands_choose_media_or_album() {
        let mut state = AttachmentState::new();
        assert_eq!(
            state.add_paths(vec![PathBuf::from("/tmp/a.png")]).unwrap(),
            1
        );
        // Duplicate path is ignored.
        assert_eq!(
            state.add_paths(vec![PathBuf::from("/tmp/a.png")]).unwrap(),
            0
        );
        assert_eq!(state.items()[0].kind, AttachmentKind::Image);
        assert_eq!(
            state.send_commands(PeerId(10), Some(" caption ")),
            vec![Command::SendMedia {
                peer_id: PeerId(10),
                media_path: "/tmp/a.png".into(),
                caption: Some("caption".into()),
            }]
        );
        assert_eq!(
            state
                .add_paths(vec![
                    PathBuf::from("/tmp/b.pdf"),
                    PathBuf::from("/tmp/c.mp4")
                ])
                .unwrap(),
            2
        );
        assert_eq!(
            state.send_commands(PeerId(10), Some("caption")),
            vec![Command::SendAlbum {
                peer_id: PeerId(10),
                media_paths: vec![
                    "/tmp/a.png".into(),
                    "/tmp/b.pdf".into(),
                    "/tmp/c.mp4".into()
                ],
            }]
        );
        assert_eq!(state.upload_commands(PeerId(10)).len(), 3);
        assert!(state.remove(0));
        assert!(!state.remove(99));
        state.clear();
        assert!(state.is_empty());
    }

    #[test]
    fn invalid_paths_are_rejected_without_partial_add() {
        let mut state = AttachmentState::new();
        assert_eq!(
            state.add_paths(vec![PathBuf::from("/tmp/ok.png"), PathBuf::from("")]),
            Err(MessageKey::ComposerUnsafeText)
        );
        assert!(state.is_empty());
        assert_eq!(
            state.add_paths(vec![PathBuf::from("/tmp/bad\0name")]),
            Err(MessageKey::ComposerUnsafeText)
        );
    }
}
