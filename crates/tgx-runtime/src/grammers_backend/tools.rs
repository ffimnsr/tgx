//! Translation, Instant View, and sticker catalog adapters for the grammers
//! backend (TD-418, TD-420).

use grammers_client::tl::{self, enums::messages::StickerSet as RawStickerSet};
use grammers_client::Client;

use tgx_core::api::ApiError;
use tgx_core::model::{
    InstantViewArticle, InstantViewBlock, InstantViewPage, Media, MediaId, MediaKind, Message,
    MessageEntity, MessageId, PeerId, SendState, Sticker, StickerCatalog, StickerSet,
    StickerSetKind, TranslatedMessage,
};

use super::*;
use crate::convert::{convert_entity, convert_message};

const MAX_STICKER_SETS: usize = 12;
const MAX_STICKERS_PER_SET: usize = 120;

impl GrammersBackend {
    pub(super) async fn fetch_translations(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
        to_lang: String,
    ) -> Result<Vec<TranslatedMessage>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let ids: Vec<i32> = message_ids.iter().map(|id| id.0).collect();
        let request = tl::functions::messages::TranslateText {
            peer: Some(peer_ref.into()),
            id: Some(ids),
            text: None,
            to_lang,
            tone: None,
        };
        let response = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "Translation request timed out",
            client.invoke(&request),
        )
        .await
        .map_err(anyhow_error)?
        .map_err(invocation_error)?;
        let tl::enums::messages::TranslatedText::TranslateResult(result) = response;
        if result.result.len() < message_ids.len() {
            return Err(ApiError::Internal(
                "translation response had fewer results than requested".to_string(),
            ));
        }
        Ok(message_ids
            .into_iter()
            .zip(result.result)
            .map(|(message_id, value)| {
                let tl::enums::TextWithEntities::Entities(text) = value;
                TranslatedMessage {
                    message_id,
                    text: text.text,
                    entities: convert_translation_entities(&text.entities),
                }
            })
            .collect())
    }

    pub(super) async fn fetch_instant_view(
        &self,
        url: String,
    ) -> Result<InstantViewPage, ApiError> {
        let client = self.client().await?;
        let request = tl::functions::messages::GetWebPage {
            url: url.clone(),
            hash: 0,
        };
        let response = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "Instant View request timed out",
            client.invoke(&request),
        )
        .await
        .map_err(anyhow_error)?
        .map_err(invocation_error)?;
        let tl::enums::messages::WebPage::Page(wrapper) = response;
        let page = match wrapper.webpage {
            tl::enums::WebPage::Page(page) => page,
            tl::enums::WebPage::Empty(_) | tl::enums::WebPage::Pending(_) => {
                return Err(ApiError::NotFound(
                    "Instant View is not available for this link".to_string(),
                ));
            }
            tl::enums::WebPage::NotModified(_) => {
                return Err(ApiError::NotFound(
                    "Instant View page was not modified".to_string(),
                ));
            }
        };
        let mut builder = PageBuilder {
            title: page.title.clone(),
            subtitle: None,
            author: page.author.clone(),
            published_date: None,
            blocks: Vec::new(),
        };
        if let Some(tl::enums::Page::Page(cached)) = page.cached_page {
            builder.push_blocks(&cached.blocks);
        }
        if builder.blocks.is_empty() {
            return Err(ApiError::NotFound(
                "Instant View content is not available for this link".to_string(),
            ));
        }
        Ok(InstantViewPage {
            url,
            display_url: Some(page.display_url).filter(|value| !value.is_empty()),
            site_name: page.site_name,
            title: builder.title,
            subtitle: builder.subtitle,
            description: page.description,
            author: builder.author,
            published_date: builder.published_date,
            blocks: builder.blocks,
        })
    }

    pub(super) async fn fetch_sticker_catalog(&self) -> Result<StickerCatalog, ApiError> {
        let client = self.client().await?;
        let recent = self.fetch_recent_stickers(&client).await;
        let all = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "Sticker set list timed out",
            client.invoke(&tl::functions::messages::GetAllStickers { hash: 0 }),
        )
        .await
        .map_err(anyhow_error)?
        .map_err(invocation_error)?;

        let mut sets = Vec::new();
        if let tl::enums::messages::AllStickers::Stickers(all) = all {
            for raw in all.sets.into_iter().take(MAX_STICKER_SETS) {
                let tl::enums::StickerSet::Set(meta) = raw;
                if meta.archived {
                    continue;
                }
                let kind = if meta.emojis {
                    StickerSetKind::CustomEmoji
                } else if meta.masks {
                    StickerSetKind::Masks
                } else {
                    StickerSetKind::Regular
                };
                let request = tl::functions::messages::GetStickerSet {
                    stickerset: tl::enums::InputStickerSet::Id(tl::types::InputStickerSetId {
                        id: meta.id,
                        access_hash: meta.access_hash,
                    }),
                    hash: 0,
                };
                let loaded = tgx_core::timeout::run_request(
                    REQUEST_TIMEOUT,
                    "Sticker set timed out",
                    client.invoke(&request),
                )
                .await;
                let Ok(Ok(RawStickerSet::Set(loaded))) = loaded else {
                    continue;
                };
                let mut stickers = Vec::new();
                for raw_doc in loaded.documents.into_iter().take(MAX_STICKERS_PER_SET) {
                    if let Some(sticker) = self.cache_sticker_document(&raw_doc) {
                        stickers.push(sticker);
                    }
                }
                sets.push(StickerSet {
                    id: meta.id,
                    access_hash: meta.access_hash,
                    title: meta.title,
                    short_name: meta.short_name,
                    kind,
                    count: meta.count.max(0) as u32,
                    stickers,
                });
            }
        }

        Ok(StickerCatalog { sets, recent })
    }

    async fn fetch_recent_stickers(&self, client: &Client) -> Vec<Sticker> {
        let request = tl::functions::messages::GetRecentStickers {
            attached: false,
            hash: 0,
        };
        let response = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "Recent stickers request timed out",
            client.invoke(&request),
        )
        .await;
        let Ok(Ok(tl::enums::messages::RecentStickers::Stickers(recent))) = response else {
            return Vec::new();
        };
        recent
            .stickers
            .iter()
            .filter_map(|document| self.cache_sticker_document(document))
            .collect()
    }

    fn cache_sticker_document(&self, document: &tl::enums::Document) -> Option<Sticker> {
        let tl::enums::Document::Document(doc) = document else {
            return None;
        };
        let mut emoji = None;
        let mut width = None;
        let mut height = None;
        for attribute in &doc.attributes {
            match attribute {
                tl::enums::DocumentAttribute::Sticker(sticker) if emoji.is_none() => {
                    emoji = Some(sticker.alt.clone());
                }
                tl::enums::DocumentAttribute::CustomEmoji(custom) if emoji.is_none() => {
                    emoji = Some(custom.alt.clone());
                }
                tl::enums::DocumentAttribute::ImageSize(size) => {
                    width = Some(size.w.max(0) as u32);
                    height = Some(size.h.max(0) as u32);
                }
                tl::enums::DocumentAttribute::Video(video) => {
                    width = Some(video.w.max(0) as u32);
                    height = Some(video.h.max(0) as u32);
                }
                _ => {}
            }
        }
        let mime_type = Some(doc.mime_type.clone()).filter(|value| !value.is_empty());
        let animated = mime_type.as_deref().is_some_and(|mime| {
            mime.eq_ignore_ascii_case("application/x-tgsticker")
                || mime.eq_ignore_ascii_case("video/webm")
        });
        let sticker = Sticker {
            id: doc.id,
            emoji,
            mime_type,
            size: Some(doc.size.max(0) as u64),
            width,
            height,
            animated,
        };
        if let Ok(mut cache) = self.inner.sticker_docs.lock() {
            cache.insert(doc.id, doc.clone());
        }
        Some(sticker)
    }

    pub(super) async fn send_sticker_message(
        &self,
        peer_id: PeerId,
        sticker_id: i64,
        reply_to: Option<MessageId>,
    ) -> Result<Message, ApiError> {
        let doc = self
            .inner
            .sticker_docs
            .lock()
            .ok()
            .and_then(|cache| cache.get(&sticker_id).cloned())
            .ok_or_else(|| {
                ApiError::NotFound("sticker is not loaded; refresh the sticker picker".to_string())
            })?;
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let input_media = tl::enums::InputMedia::Document(tl::types::InputMediaDocument {
            spoiler: false,
            id: tl::enums::InputDocument::Document(tl::types::InputDocument {
                id: doc.id,
                access_hash: doc.access_hash,
                file_reference: doc.file_reference.clone(),
            }),
            video_cover: None,
            video_timestamp: None,
            ttl_seconds: None,
            query: None,
        });
        let reply_to_id = reply_to;
        let reply_to = reply_to.map(|id| {
            tl::enums::InputReplyTo::Message(tl::types::InputReplyToMessage {
                reply_to_msg_id: id.0,
                top_msg_id: None,
                reply_to_peer_id: None,
                quote_text: None,
                quote_entities: None,
                quote_offset: None,
                monoforum_peer_id: None,
                todo_item_id: None,
                poll_option: None,
                quote_rich: None,
            })
        });
        let random_id = tgx_core::session::unix_timestamp() as i64
            ^ sticker_id.rotate_left(17)
            ^ peer_id.0.rotate_left(7);
        let request = tl::functions::messages::SendMedia {
            silent: false,
            background: false,
            clear_draft: true,
            noforwards: false,
            update_stickersets_order: false,
            invert_media: false,
            allow_paid_floodskip: false,
            peer: peer_ref.into(),
            reply_to,
            media: input_media,
            message: String::new(),
            random_id,
            reply_markup: None,
            entities: None,
            schedule_date: None,
            schedule_repeat_period: None,
            send_as: None,
            quick_reply_shortcut: None,
            effect: None,
            allow_paid_stars: None,
            suggested_post: None,
        };
        let response = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "Send sticker timed out",
            client.invoke(&request),
        )
        .await
        .map_err(anyhow_error)?
        .map_err(invocation_error)?;
        if let tl::enums::Updates::UpdateShortSentMessage(sent) = response {
            return Ok(sticker_message(
                peer_id,
                MessageId(sent.id),
                i64::from(sent.date),
                &doc,
                sticker_id,
                reply_to_id,
            ));
        }
        let mut iter = client.iter_messages(peer_ref).limit(1);
        match iter.next().await.map_err(invocation_error)? {
            Some(message) => Ok(convert_message(&message)),
            None => Err(ApiError::Internal(
                "sticker was sent but the server returned no message".to_string(),
            )),
        }
    }
}

fn sticker_message(
    peer_id: PeerId,
    message_id: MessageId,
    date: i64,
    doc: &tl::types::Document,
    sticker_id: i64,
    reply_to: Option<MessageId>,
) -> Message {
    let mut width = None;
    let mut height = None;
    let mut emoji = None;
    for attribute in &doc.attributes {
        match attribute {
            tl::enums::DocumentAttribute::Sticker(sticker) => emoji = Some(sticker.alt.clone()),
            tl::enums::DocumentAttribute::ImageSize(size) => {
                width = Some(size.w.max(0) as u32);
                height = Some(size.h.max(0) as u32);
            }
            tl::enums::DocumentAttribute::Video(video) => {
                width = Some(video.w.max(0) as u32);
                height = Some(video.h.max(0) as u32);
            }
            _ => {}
        }
    }
    Message {
        id: message_id,
        peer_id,
        sender_id: None,
        date,
        edit_date: None,
        text: emoji.unwrap_or_default(),
        entities: Vec::new(),
        media: Some(Media {
            id: MediaId(format!("sticker:{sticker_id}")),
            kind: MediaKind::Sticker,
            mime_type: Some(doc.mime_type.clone()).filter(|value| !value.is_empty()),
            size: Some(doc.size.max(0) as u64),
            file_name: None,
            width,
            height,
            duration: None,
            downloadable: true,
            waveform: None,
        }),
        reply_to_message_id: reply_to,
        grouped_id: None,
        forward_from: None,
        outbound: true,
        service: None,
        reactions: Vec::new(),
        comments: None,
        send_state: SendState::Sent,
        local_id: None,
    }
}

struct PageBuilder {
    title: Option<String>,
    subtitle: Option<String>,
    author: Option<String>,
    published_date: Option<i64>,
    blocks: Vec<InstantViewBlock>,
}

impl PageBuilder {
    fn push_blocks(&mut self, blocks: &[tl::enums::PageBlock]) {
        for block in blocks {
            self.push_block(block);
        }
    }

    fn push_block(&mut self, block: &tl::enums::PageBlock) {
        use tl::enums::PageBlock as B;
        match block {
            B::Unsupported | B::Anchor(_) => {}
            B::Title(value) => {
                let text = rich_text(&value.text);
                if self.title.as_deref().is_none_or(str::is_empty) {
                    self.title = Some(text);
                } else if !text.is_empty() {
                    self.blocks
                        .push(InstantViewBlock::Heading { level: 1, text });
                }
            }
            B::Subtitle(value) => {
                let text = rich_text(&value.text);
                if self.subtitle.as_deref().is_none_or(str::is_empty) {
                    self.subtitle = Some(text);
                } else if !text.is_empty() {
                    self.blocks
                        .push(InstantViewBlock::Heading { level: 2, text });
                }
            }
            B::AuthorDate(value) => {
                if self.author.as_deref().is_none_or(str::is_empty) {
                    self.author = Some(rich_text(&value.author));
                }
                if value.published_date > 0 {
                    self.published_date = Some(i64::from(value.published_date));
                }
            }
            B::Header(value) => self.push_heading(2, rich_text(&value.text)),
            B::Subheader(value) => self.push_heading(3, rich_text(&value.text)),
            B::Heading1(value) => self.push_heading(1, rich_text(&value.text)),
            B::Heading2(value) => self.push_heading(2, rich_text(&value.text)),
            B::Heading3(value) => self.push_heading(3, rich_text(&value.text)),
            B::Heading4(value) => self.push_heading(4, rich_text(&value.text)),
            B::Heading5(value) => self.push_heading(5, rich_text(&value.text)),
            B::Heading6(value) => self.push_heading(6, rich_text(&value.text)),
            B::Kicker(value) => {
                let text = rich_text(&value.text);
                if !text.is_empty() {
                    self.blocks.push(InstantViewBlock::Kicker { text });
                }
            }
            B::Paragraph(value) => self.push_paragraph(rich_text(&value.text)),
            B::Preformatted(value) => self.blocks.push(InstantViewBlock::Preformatted {
                text: rich_text(&value.text),
                language: (!value.language.is_empty()).then(|| value.language.clone()),
            }),
            B::Footer(value) => self.push_paragraph(rich_text(&value.text)),
            B::Divider => self.blocks.push(InstantViewBlock::Divider),
            B::List(value) => {
                let items = value
                    .items
                    .iter()
                    .map(convert_list_item)
                    .filter(|item| !item.is_empty())
                    .collect::<Vec<_>>();
                if !items.is_empty() {
                    self.blocks.push(InstantViewBlock::List {
                        ordered: false,
                        items,
                    });
                }
            }
            B::OrderedList(value) => {
                let items = value
                    .items
                    .iter()
                    .map(|item| match item {
                        tl::enums::PageListOrderedItem::Text(item) => {
                            let num = item.num.clone().unwrap_or_default();
                            format!("{}. {}", num, rich_text(&item.text))
                        }
                        tl::enums::PageListOrderedItem::Blocks(item) => {
                            let body = item
                                .blocks
                                .iter()
                                .map(block_plain_text)
                                .filter(|text| !text.is_empty())
                                .collect::<Vec<_>>()
                                .join(" ");
                            let num = item.num.clone().unwrap_or_default();
                            format!("{}. {body}", num)
                        }
                    })
                    .filter(|item| item.len() > 2)
                    .collect::<Vec<_>>();
                if !items.is_empty() {
                    self.blocks.push(InstantViewBlock::List {
                        ordered: true,
                        items,
                    });
                }
            }
            B::Blockquote(value) => self.push_quote(
                rich_text(&value.text),
                (!rich_text(&value.caption).is_empty()).then(|| rich_text(&value.caption)),
            ),
            B::Pullquote(value) => self.push_quote(
                rich_text(&value.text),
                (!rich_text(&value.caption).is_empty()).then(|| rich_text(&value.caption)),
            ),
            B::Photo(value) => self.blocks.push(InstantViewBlock::Media {
                media_kind: "photo".into(),
                url: value.url.clone(),
                caption: caption_text(&value.caption),
            }),
            B::Video(value) => self.blocks.push(InstantViewBlock::Media {
                media_kind: "video".into(),
                url: None,
                caption: caption_text(&value.caption),
            }),
            B::Audio(value) => self.blocks.push(InstantViewBlock::Media {
                media_kind: "audio".into(),
                url: None,
                caption: caption_text(&value.caption),
            }),
            B::Cover(value) => self.push_block(&value.cover),
            B::Embed(value) => {
                let caption = caption_text(&value.caption);
                if let Some(url) = value.url.clone() {
                    self.blocks.push(InstantViewBlock::Embed { url, caption });
                } else if let Some(html) = &value.html {
                    self.push_paragraph(strip_html(html));
                    if let Some(caption) = caption {
                        self.push_paragraph(caption);
                    }
                }
            }
            B::EmbedPost(value) => {
                self.push_paragraph(format!("{} · {}", value.author, value.url));
                self.push_blocks(&value.blocks);
                if let Some(caption) = caption_text(&value.caption) {
                    self.push_paragraph(caption);
                }
            }
            B::Collage(value) => {
                self.push_blocks(&value.items);
                if let Some(caption) = caption_text(&value.caption) {
                    self.push_paragraph(caption);
                }
            }
            B::Slideshow(value) => {
                self.push_blocks(&value.items);
                if let Some(caption) = caption_text(&value.caption) {
                    self.push_paragraph(caption);
                }
            }
            B::Channel(value) => {
                let title = match &value.channel {
                    tl::enums::Chat::Channel(chat) => chat.title.clone(),
                    tl::enums::Chat::Chat(chat) => chat.title.clone(),
                    tl::enums::Chat::Forbidden(chat) => chat.title.clone(),
                    _ => String::new(),
                };
                if !title.is_empty() {
                    self.push_paragraph(title);
                }
            }
            B::Table(value) => {
                let rows = value
                    .rows
                    .iter()
                    .map(|row| match row {
                        tl::enums::PageTableRow::Row(row) => row
                            .cells
                            .iter()
                            .map(|cell| match cell {
                                tl::enums::PageTableCell::Cell(cell) => {
                                    cell.text.as_ref().map(rich_text).unwrap_or_default()
                                }
                            })
                            .collect::<Vec<_>>(),
                    })
                    .collect::<Vec<_>>();
                let title = Some(rich_text(&value.title)).filter(|value| !value.is_empty());
                self.blocks.push(InstantViewBlock::Table { title, rows });
            }
            B::Details(value) => {
                let mut nested = PageBuilder {
                    title: None,
                    subtitle: None,
                    author: None,
                    published_date: None,
                    blocks: Vec::new(),
                };
                nested.push_blocks(&value.blocks);
                self.blocks.push(InstantViewBlock::Details {
                    title: rich_text(&value.title),
                    blocks: nested.blocks,
                });
            }
            B::RelatedArticles(value) => {
                let articles = value
                    .articles
                    .iter()
                    .map(|article| {
                        let tl::enums::PageRelatedArticle::Article(article) = article;
                        InstantViewArticle {
                            url: article.url.clone(),
                            title: article.title.clone().unwrap_or_else(|| article.url.clone()),
                            description: article.description.clone(),
                            author: article.author.clone(),
                            published_date: article.published_date.map(i64::from),
                        }
                    })
                    .collect::<Vec<_>>();
                if !articles.is_empty() {
                    self.blocks.push(InstantViewBlock::RelatedArticles {
                        title: rich_text(&value.title),
                        articles,
                    });
                }
            }
            B::Map(value) => self.blocks.push(InstantViewBlock::Media {
                media_kind: "map".into(),
                url: None,
                caption: caption_text(&value.caption),
            }),
            B::Math(value) => self.push_paragraph(value.source.clone()),
            B::Thinking(value) => self.push_paragraph(rich_text(&value.text)),
            B::BlockquoteBlocks(value) => {
                self.push_blocks(&value.blocks);
                let caption = rich_text(&value.caption);
                if !caption.is_empty() {
                    self.push_paragraph(caption);
                }
            }
            B::ButtonRow(_) | B::InputPageBlockMap(_) => {}
            B::Document(value) => self.blocks.push(InstantViewBlock::Media {
                media_kind: "document".into(),
                url: None,
                caption: caption_text(&value.caption),
            }),
        }
    }

    fn push_heading(&mut self, level: u8, text: String) {
        if !text.is_empty() {
            self.blocks.push(InstantViewBlock::Heading { level, text });
        }
    }

    fn push_paragraph(&mut self, text: String) {
        if !text.is_empty() {
            self.blocks.push(InstantViewBlock::Paragraph { text });
        }
    }

    fn push_quote(&mut self, text: String, caption: Option<String>) {
        if !text.is_empty() {
            self.blocks.push(InstantViewBlock::Quote { text, caption });
        }
    }
}

fn convert_list_item(item: &tl::enums::PageListItem) -> String {
    match item {
        tl::enums::PageListItem::Text(item) => rich_text(&item.text),
        tl::enums::PageListItem::Blocks(item) => item
            .blocks
            .iter()
            .map(block_plain_text)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn block_plain_text(block: &tl::enums::PageBlock) -> String {
    use tl::enums::PageBlock as B;
    match block {
        B::Title(value) => rich_text(&value.text),
        B::Subtitle(value) => rich_text(&value.text),
        B::Header(value) => rich_text(&value.text),
        B::Subheader(value) => rich_text(&value.text),
        B::Kicker(value) => rich_text(&value.text),
        B::Paragraph(value) => rich_text(&value.text),
        B::Preformatted(value) => rich_text(&value.text),
        B::Footer(value) => rich_text(&value.text),
        B::Blockquote(value) => rich_text(&value.text),
        B::Pullquote(value) => rich_text(&value.text),
        _ => String::new(),
    }
}

fn caption_text(caption: &tl::enums::PageCaption) -> Option<String> {
    let tl::enums::PageCaption::Caption(caption) = caption;
    let text = rich_text(&caption.text);
    let credit = rich_text(&caption.credit);
    let combined = match (text.is_empty(), credit.is_empty()) {
        (true, true) => String::new(),
        (false, true) => text,
        (true, false) => credit,
        (false, false) => format!("{text} — {credit}"),
    };
    (!combined.is_empty()).then_some(combined)
}

fn rich_text(value: &tl::enums::RichText) -> String {
    use tl::enums::RichText as R;
    match value {
        R::TextEmpty => String::new(),
        R::TextPlain(value) => value.text.clone(),
        R::TextBold(value) => rich_text(&value.text),
        R::TextItalic(value) => rich_text(&value.text),
        R::TextUnderline(value) => rich_text(&value.text),
        R::TextStrike(value) => rich_text(&value.text),
        R::TextFixed(value) => rich_text(&value.text),
        R::TextUrl(value) => rich_text(&value.text),
        R::TextEmail(value) => rich_text(&value.text),
        R::TextConcat(value) => value.texts.iter().map(rich_text).collect(),
        R::TextSubscript(value) => rich_text(&value.text),
        R::TextSuperscript(value) => rich_text(&value.text),
        R::TextMarked(value) => rich_text(&value.text),
        R::TextPhone(value) => rich_text(&value.text),
        R::TextImage(_) => "[image]".to_string(),
        R::TextAnchor(value) => rich_text(&value.text),
        R::TextMath(value) => value.source.clone(),
        R::TextCustomEmoji(value) => value.alt.clone(),
        R::TextSpoiler(value) => rich_text(&value.text),
        R::TextMention(value) => rich_text(&value.text),
        R::TextHashtag(value) => rich_text(&value.text),
        R::TextBotCommand(value) => rich_text(&value.text),
        R::TextCashtag(value) => rich_text(&value.text),
        R::TextAutoUrl(value) => rich_text(&value.text),
        R::TextAutoEmail(value) => rich_text(&value.text),
        R::TextAutoPhone(value) => rich_text(&value.text),
        R::TextBankCard(value) => rich_text(&value.text),
        R::TextMentionName(_) => String::new(),
        R::TextDate(value) => rich_text(&value.text),
        R::TextDiff(value) => rich_text(&value.text),
        R::TextButton(value) => rich_text(&value.text),
        R::TextTonAddress(value) => rich_text(&value.text),
    }
}

fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn convert_translation_entities(entities: &[tl::enums::MessageEntity]) -> Vec<MessageEntity> {
    entities.iter().filter_map(convert_entity).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_text_and_html_fallback_are_plain_text() {
        let value = tl::enums::RichText::TextConcat(tl::types::TextConcat {
            texts: vec![
                tl::enums::RichText::TextPlain(tl::types::TextPlain {
                    text: "Hello ".into(),
                }),
                tl::enums::RichText::TextBold(Box::new(tl::types::TextBold {
                    text: tl::enums::RichText::TextPlain(tl::types::TextPlain {
                        text: "world".into(),
                    }),
                })),
            ],
        });
        assert_eq!(rich_text(&value), "Hello world");
        assert_eq!(strip_html("<p>Hello <b>world</b></p>"), "Hello world");
    }

    #[test]
    fn translation_entities_convert() {
        let entities = vec![tl::enums::MessageEntity::Bold(
            tl::types::MessageEntityBold {
                offset: 0,
                length: 4,
            },
        )];
        let converted = convert_translation_entities(&entities);
        assert_eq!(converted.len(), 1);
        assert_eq!(converted[0].kind, "bold");
    }

    #[test]
    fn page_builder_extracts_title_subtitle_and_blocks() {
        let mut builder = PageBuilder {
            title: None,
            subtitle: None,
            author: None,
            published_date: None,
            blocks: Vec::new(),
        };
        builder.push_blocks(&[
            tl::enums::PageBlock::Title(tl::types::PageBlockTitle {
                text: tl::enums::RichText::TextPlain(tl::types::TextPlain {
                    text: "Title".into(),
                }),
            }),
            tl::enums::PageBlock::Paragraph(tl::types::PageBlockParagraph {
                text: tl::enums::RichText::TextPlain(tl::types::TextPlain {
                    text: "Body".into(),
                }),
            }),
        ]);
        assert_eq!(builder.title.as_deref(), Some("Title"));
        assert_eq!(
            builder.blocks,
            vec![InstantViewBlock::Paragraph {
                text: "Body".into()
            }]
        );
    }
}
