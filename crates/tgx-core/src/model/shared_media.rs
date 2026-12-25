//! Total shared media counts fetched from Telegram search counters.

use serde::{Deserialize, Serialize};

use super::PeerId;

/// Server-reported totals for a peer's shared media categories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedMediaCounts {
    pub peer_id: PeerId,
    #[serde(default)]
    pub photos: u32,
    #[serde(default)]
    pub videos: u32,
    #[serde(default)]
    pub files: u32,
    #[serde(default)]
    pub links: u32,
}

impl SharedMediaCounts {
    pub fn new(peer_id: PeerId, photos: u32, videos: u32, files: u32, links: u32) -> Self {
        Self {
            peer_id,
            photos,
            videos,
            files,
            links,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_media_counts_roundtrip() {
        let counts = SharedMediaCounts::new(PeerId(10), 12, 4, 3, 8);
        let json = serde_json::to_string(&counts).unwrap();
        assert_eq!(
            serde_json::from_str::<SharedMediaCounts>(&json).unwrap(),
            counts
        );
    }
}
