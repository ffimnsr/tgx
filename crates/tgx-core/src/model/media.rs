use serde::{Deserialize, Serialize};

use super::ids::MediaId;
use super::voice::VoiceWaveform;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Photo,
    Video,
    Audio,
    Document,
    Sticker,
    Animation,
    Voice,
    VideoNote,
    Link,
    Contact,
    Poll,
    Location,
    Venue,
    Dice,
    #[default]
    Unknown,
}

impl MediaKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Photo => "Photo",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Document => "Document",
            Self::Sticker => "Sticker",
            Self::Animation => "Animation",
            Self::Voice => "Voice message",
            Self::VideoNote => "Video note",
            Self::Link => "Link",
            Self::Contact => "Contact",
            Self::Poll => "Poll",
            Self::Location => "Location",
            Self::Venue => "Venue",
            Self::Dice => "Dice",
            Self::Unknown => "Media",
        }
    }
}

/// Protocol-independent media metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Media {
    pub id: MediaId,
    #[serde(default)]
    pub kind: MediaKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    #[serde(default)]
    pub downloadable: bool,
    /// Voice waveform peaks (0..=31, max 63 bars) when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waveform: Option<VoiceWaveform>,
}
