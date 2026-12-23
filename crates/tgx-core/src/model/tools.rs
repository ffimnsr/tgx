//! Protocol-independent models for message translation, Instant View, and the
//! sticker catalog (TD-418, TD-420).

use serde::{Deserialize, Serialize};

use super::ids::MessageId;
use super::message::MessageEntity;

/// One translated message returned by `messages.translateText`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslatedMessage {
    pub message_id: MessageId,
    pub text: String,
    #[serde(default)]
    pub entities: Vec<MessageEntity>,
}

/// Structured article rendered by the Instant View viewer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstantViewPage {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_date: Option<i64>,
    #[serde(default)]
    pub blocks: Vec<InstantViewBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstantViewBlock {
    Heading {
        level: u8,
        text: String,
    },
    Kicker {
        text: String,
    },
    Paragraph {
        text: String,
    },
    Preformatted {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    },
    Quote {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
    },
    List {
        ordered: bool,
        items: Vec<String>,
    },
    Divider,
    Media {
        media_kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
    },
    Embed {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
    },
    Details {
        title: String,
        blocks: Vec<InstantViewBlock>,
    },
    Table {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        rows: Vec<Vec<String>>,
    },
    RelatedArticles {
        title: String,
        articles: Vec<InstantViewArticle>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstantViewArticle {
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_date: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StickerSetKind {
    #[default]
    Regular,
    Masks,
    CustomEmoji,
}

/// One sticker document that can be previewed and sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sticker {
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// True for Lottie (`.tgs`) and video (`.webm`) animated stickers.
    #[serde(default)]
    pub animated: bool,
}

impl Sticker {
    pub fn is_lottie(&self) -> bool {
        self.mime_type
            .as_deref()
            .is_some_and(|mime| mime.eq_ignore_ascii_case("application/x-tgsticker"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerSet {
    pub id: i64,
    pub access_hash: i64,
    pub title: String,
    pub short_name: String,
    #[serde(default)]
    pub kind: StickerSetKind,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub stickers: Vec<Sticker>,
}

/// Installed sticker sets plus recently used stickers.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StickerCatalog {
    #[serde(default)]
    pub sets: Vec<StickerSet>,
    #[serde(default)]
    pub recent: Vec<Sticker>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_models_roundtrip() {
        let translation = TranslatedMessage {
            message_id: MessageId(7),
            text: "hola".into(),
            entities: Vec::new(),
        };
        let json = serde_json::to_string(&translation).unwrap();
        assert_eq!(
            serde_json::from_str::<TranslatedMessage>(&json).unwrap(),
            translation
        );

        let page = InstantViewPage {
            url: "https://example.com".into(),
            display_url: Some("example.com".into()),
            site_name: None,
            title: Some("Example".into()),
            subtitle: None,
            description: None,
            author: None,
            published_date: None,
            blocks: vec![InstantViewBlock::Paragraph {
                text: "Hello".into(),
            }],
        };
        let json = serde_json::to_string(&page).unwrap();
        assert_eq!(
            serde_json::from_str::<InstantViewPage>(&json).unwrap(),
            page
        );

        let catalog = StickerCatalog {
            sets: vec![StickerSet {
                id: 1,
                access_hash: 2,
                title: "Pack".into(),
                short_name: "pack".into(),
                kind: StickerSetKind::Regular,
                count: 1,
                stickers: vec![Sticker {
                    id: 3,
                    emoji: Some("😀".into()),
                    mime_type: Some("image/webp".into()),
                    size: Some(42),
                    width: Some(512),
                    height: Some(512),
                    animated: false,
                }],
            }],
            recent: Vec::new(),
        };
        let json = serde_json::to_string(&catalog).unwrap();
        assert_eq!(
            serde_json::from_str::<StickerCatalog>(&json).unwrap(),
            catalog
        );
    }
}
