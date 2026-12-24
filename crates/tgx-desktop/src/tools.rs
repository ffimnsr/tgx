//! Desktop state for message translation, Instant View, sticker/emoji picker,
//! and composer autocomplete (TD-418, TD-420).

use std::collections::BTreeMap;
use std::time::Instant;

use tgx_core::api::{Command, Event};
use tgx_core::model::{
    BotCommand, InstantViewPage, Message, MessageEntity, MessageId, Peer, PeerId, Sticker,
    StickerCatalog, StickerSet, StickerSetKind, TranslatedMessage,
};

use crate::chat_list::ChatListState;
use crate::composer::ComposerState;
use crate::emoji::{self, EmojiEntry};
use crate::main_state::MainState;

pub const MAX_RECENT_EMOJIS: usize = 24;
const MAX_AUTOCOMPLETE_ITEMS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TranslationStatus {
    #[default]
    Loading,
    Ready,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationEntry {
    pub text: String,
    pub entities: Vec<MessageEntity>,
    pub to_lang: String,
    pub status: TranslationStatus,
    pub show_translation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstantViewState {
    pub open: bool,
    pub url: Option<String>,
    pub loading: bool,
    pub page: Option<InstantViewPage>,
    pub error: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PickerTab {
    #[default]
    Emoji,
    Stickers,
    CustomEmoji,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerState {
    pub open: bool,
    pub tab: PickerTab,
    pub query: String,
    pub category_index: usize,
    pub selected_set: Option<i64>,
    pub stickers_loading: bool,
    pub sticker_error: bool,
    pub recent_emojis: Vec<String>,
}

impl Default for PickerState {
    fn default() -> Self {
        Self {
            open: false,
            tab: PickerTab::Emoji,
            query: String::new(),
            category_index: 0,
            selected_set: None,
            stickers_loading: false,
            sticker_error: false,
            recent_emojis: Vec::new(),
        }
    }
}

impl PickerState {
    pub fn select_category(&mut self, index: usize) {
        if index < emoji::CATEGORIES.len() {
            self.category_index = index;
            self.query.clear();
        }
    }

    pub fn record_emoji(&mut self, glyph: &str) {
        if glyph.is_empty() {
            return;
        }
        self.recent_emojis.retain(|existing| existing != glyph);
        self.recent_emojis.insert(0, glyph.to_string());
        self.recent_emojis.truncate(MAX_RECENT_EMOJIS);
    }

    pub fn emoji_entries(&self) -> Vec<&'static EmojiEntry> {
        if !self.query.trim().is_empty() {
            emoji::search(&self.query).into_iter().take(120).collect()
        } else {
            emoji::category(self.category_index)
                .entries
                .iter()
                .collect()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutocompleteKind {
    Command,
    Mention,
    Emoji,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutocompleteItem {
    pub kind: AutocompleteKind,
    pub label: String,
    pub detail: String,
    pub insert: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AutocompleteState {
    pub items: Vec<AutocompleteItem>,
    pub selected: usize,
    token_start: Option<usize>,
}

impl AutocompleteState {
    pub fn is_open(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn refresh(&mut self, text: &str, commands: &[BotCommand], peers: &[&Peer]) {
        self.items.clear();
        self.selected = 0;
        self.token_start = None;
        if let Some(prefix) = detect_command_prefix(text) {
            let needle = prefix.to_lowercase();
            for command in commands
                .iter()
                .filter(|command| command.command.to_lowercase().starts_with(&needle))
                .take(MAX_AUTOCOMPLETE_ITEMS)
            {
                self.items.push(AutocompleteItem {
                    kind: AutocompleteKind::Command,
                    label: format!("/{}", command.command),
                    detail: command.description.clone(),
                    insert: format!("/{} ", command.command),
                });
            }
            if !self.items.is_empty() {
                self.token_start = Some(0);
            }
            return;
        }
        if let Some((start, prefix)) = trailing_token(text, '@') {
            let needle = prefix.to_lowercase();
            for peer in peers.iter().filter(|peer| {
                peer.username
                    .as_deref()
                    .is_some_and(|username| username.to_lowercase().contains(&needle))
            }) {
                let username = peer.username.clone().unwrap_or_default();
                self.items.push(AutocompleteItem {
                    kind: AutocompleteKind::Mention,
                    label: format!("@{username}"),
                    detail: peer.display_name.clone(),
                    insert: format!("@{username} "),
                });
                if self.items.len() >= MAX_AUTOCOMPLETE_ITEMS {
                    break;
                }
            }
            if !self.items.is_empty() {
                self.token_start = Some(start);
            }
            return;
        }
        if let Some((start, prefix)) = trailing_token(text, ':') {
            if prefix.is_empty() {
                return;
            }
            for entry in emoji::search(prefix)
                .into_iter()
                .take(MAX_AUTOCOMPLETE_ITEMS)
            {
                self.items.push(AutocompleteItem {
                    kind: AutocompleteKind::Emoji,
                    label: format!("{} :{}:", entry.glyph, entry.shortcode),
                    detail: entry.keywords.to_string(),
                    insert: entry.glyph.to_string(),
                });
            }
            if !self.items.is_empty() {
                self.token_start = Some(start);
            }
        }
    }

    pub fn move_selection(&mut self, delta: i32) {
        if self.items.is_empty() {
            self.selected = 0;
            return;
        }
        let len = self.items.len() as i32;
        self.selected = ((self.selected as i32 + delta).rem_euclid(len)) as usize;
    }

    pub fn current(&self) -> Option<&AutocompleteItem> {
        self.items.get(self.selected)
    }

    pub fn accept(&mut self, text: &str) -> Option<String> {
        let item = self.current()?.clone();
        let start = self.token_start?;
        if start > text.len() || !text.is_char_boundary(start) {
            self.clear();
            return None;
        }
        let mut next = String::with_capacity(text.len() + item.insert.len());
        next.push_str(&text[..start]);
        next.push_str(&item.insert);
        self.clear();
        Some(next)
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.selected = 0;
        self.token_start = None;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolsState {
    pub translations: BTreeMap<(PeerId, MessageId), TranslationEntry>,
    pub instant_view: InstantViewState,
    pub picker: PickerState,
    pub sticker_catalog: StickerCatalog,
    pub autocomplete: AutocompleteState,
}

impl ToolsState {
    pub fn apply_event(&mut self, event: &Event) {
        match event {
            Event::MessagesTranslated {
                peer_id,
                translations,
                ..
            } => self.apply_translations(*peer_id, translations),
            Event::MessageTranslationFailed { peer_id, .. } => {
                self.fail_translations(*peer_id);
            }
            Event::InstantViewLoaded { page, .. } => self.apply_instant_view(page.clone()),
            Event::InstantViewFailed { .. } => self.fail_instant_view(),
            Event::StickerCatalogLoaded { catalog, .. } => {
                self.apply_sticker_catalog(catalog.clone());
            }
            Event::StickerCatalogFailed { .. } => self.fail_sticker_catalog(),
            _ => {}
        }
    }

    pub fn translation(&self, peer_id: PeerId, message_id: MessageId) -> Option<&TranslationEntry> {
        self.translations.get(&(peer_id, message_id))
    }

    pub fn begin_translation(
        &mut self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
        to_lang: &str,
    ) -> Option<Command> {
        if message_ids.is_empty() || to_lang.trim().is_empty() {
            return None;
        }
        for message_id in &message_ids {
            self.translations.insert(
                (peer_id, *message_id),
                TranslationEntry {
                    text: String::new(),
                    entities: Vec::new(),
                    to_lang: to_lang.to_string(),
                    status: TranslationStatus::Loading,
                    show_translation: true,
                },
            );
        }
        Some(Command::TranslateMessages {
            peer_id,
            message_ids,
            to_lang: to_lang.to_string(),
        })
    }

    pub fn apply_translations(&mut self, peer_id: PeerId, translations: &[TranslatedMessage]) {
        for translation in translations {
            let entry = self
                .translations
                .entry((peer_id, translation.message_id))
                .or_insert_with(|| TranslationEntry {
                    text: String::new(),
                    entities: Vec::new(),
                    to_lang: String::new(),
                    status: TranslationStatus::Loading,
                    show_translation: true,
                });
            entry.text = translation.text.clone();
            entry.entities = translation.entities.clone();
            entry.status = TranslationStatus::Ready;
            entry.show_translation = true;
        }
    }

    pub fn fail_translations(&mut self, peer_id: PeerId) {
        for ((entry_peer, _), entry) in self.translations.iter_mut() {
            if *entry_peer == peer_id && entry.status == TranslationStatus::Loading {
                entry.status = TranslationStatus::Failed;
            }
        }
    }

    pub fn toggle_translation(&mut self, peer_id: PeerId, message_id: MessageId) -> bool {
        let Some(entry) = self.translations.get_mut(&(peer_id, message_id)) else {
            return false;
        };
        entry.show_translation = !entry.show_translation;
        true
    }

    pub fn open_instant_view(&mut self, url: String) -> Command {
        self.instant_view = InstantViewState {
            open: true,
            url: Some(url.clone()),
            loading: true,
            page: None,
            error: false,
        };
        Command::LoadInstantView { url }
    }

    pub fn apply_instant_view(&mut self, page: InstantViewPage) {
        self.instant_view.loading = false;
        self.instant_view.error = false;
        self.instant_view.page = Some(page);
    }

    pub fn fail_instant_view(&mut self) {
        self.instant_view.loading = false;
        self.instant_view.error = true;
    }

    pub fn close_instant_view(&mut self) {
        self.instant_view = InstantViewState::default();
    }

    pub fn open_picker(&mut self) {
        self.picker.open = true;
    }

    pub fn close_picker(&mut self) {
        self.picker.open = false;
    }

    pub fn select_picker_tab(&mut self, tab: PickerTab) -> Option<Command> {
        self.picker.tab = tab;
        if tab != PickerTab::Emoji {
            let desired = match tab {
                PickerTab::CustomEmoji => StickerSetKind::CustomEmoji,
                _ => StickerSetKind::Regular,
            };
            let selected_matches = self
                .picker
                .selected_set
                .and_then(|id| self.sticker_catalog.sets.iter().find(|set| set.id == id))
                .is_some_and(|set| {
                    if desired == StickerSetKind::Regular {
                        set.kind != StickerSetKind::CustomEmoji
                    } else {
                        set.kind == StickerSetKind::CustomEmoji
                    }
                });
            if !selected_matches {
                self.picker.selected_set = self
                    .sticker_catalog
                    .sets
                    .iter()
                    .find(|set| {
                        if desired == StickerSetKind::Regular {
                            set.kind != StickerSetKind::CustomEmoji
                        } else {
                            set.kind == StickerSetKind::CustomEmoji
                        }
                    })
                    .map(|set| set.id);
            }
        }
        if tab != PickerTab::Emoji
            && self.sticker_catalog.sets.is_empty()
            && !self.picker.stickers_loading
        {
            self.picker.stickers_loading = true;
            self.picker.sticker_error = false;
            return Some(Command::LoadStickerSets);
        }
        None
    }

    pub fn load_sticker_sets_command(&mut self) -> Option<Command> {
        if self.picker.stickers_loading {
            return None;
        }
        self.picker.stickers_loading = true;
        self.picker.sticker_error = false;
        Some(Command::LoadStickerSets)
    }

    pub fn apply_sticker_catalog(&mut self, catalog: StickerCatalog) {
        self.picker.stickers_loading = false;
        self.picker.sticker_error = false;
        let selected_valid = self
            .picker
            .selected_set
            .is_some_and(|id| catalog.sets.iter().any(|set| set.id == id));
        if !selected_valid {
            self.picker.selected_set = self.first_set_for_tab(&catalog).map(|set| set.id);
        }
        self.sticker_catalog = catalog;
    }

    fn first_set_for_tab<'a>(&self, catalog: &'a StickerCatalog) -> Option<&'a StickerSet> {
        let custom = self.picker.tab == PickerTab::CustomEmoji;
        catalog
            .sets
            .iter()
            .find(|set| (set.kind == StickerSetKind::CustomEmoji) == custom)
            .or_else(|| catalog.sets.first())
    }

    pub fn active_sets(&self) -> Vec<&StickerSet> {
        let custom = self.picker.tab == PickerTab::CustomEmoji;
        self.sticker_catalog
            .sets
            .iter()
            .filter(|set| (set.kind == StickerSetKind::CustomEmoji) == custom)
            .collect()
    }

    pub fn fail_sticker_catalog(&mut self) {
        self.picker.stickers_loading = false;
        self.picker.sticker_error = true;
    }

    pub fn active_sticker_set(&self) -> Option<&StickerSet> {
        let selected = self.picker.selected_set?;
        let custom = self.picker.tab == PickerTab::CustomEmoji;
        self.sticker_catalog
            .sets
            .iter()
            .find(|set| set.id == selected)
            .filter(|set| (set.kind == StickerSetKind::CustomEmoji) == custom)
            .or_else(|| {
                self.sticker_catalog
                    .sets
                    .iter()
                    .find(|set| (set.kind == StickerSetKind::CustomEmoji) == custom)
            })
    }

    pub fn active_stickers(&self) -> &[Sticker] {
        self.active_sticker_set()
            .map(|set| set.stickers.as_slice())
            .unwrap_or(&[])
    }

    /// Search all loaded sticker sets by set name or emoji caption.
    pub fn sticker_search(&self, query: &str) -> Vec<&Sticker> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let needle_ref = needle.as_str();
        self.sticker_catalog
            .sets
            .iter()
            .flat_map(|set| {
                let set_matches = set.title.to_lowercase().contains(needle_ref)
                    || set.short_name.to_lowercase().contains(needle_ref);
                set.stickers.iter().filter(move |sticker| {
                    set_matches
                        || sticker
                            .emoji
                            .as_deref()
                            .is_some_and(|emoji| emoji.contains(needle_ref))
                })
            })
            .collect()
    }
}

impl MainState {
    pub fn refresh_autocomplete(&mut self) {
        let text = &self.composer.text;
        let commands = self
            .chat_pane
            .peer_id
            .and_then(|peer_id| self.bots.commands_by_peer.get(&peer_id))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let peers: Vec<&Peer> = self
            .chat_list
            .peer_ids()
            .iter()
            .filter_map(|peer_id| self.chat_list.peer(*peer_id))
            .collect();
        self.tools.autocomplete.refresh(text, commands, &peers);
    }

    pub fn accept_autocomplete(&mut self, now: Instant) -> Option<Command> {
        let text = self.composer.text.clone();
        let next = self.tools.autocomplete.accept(&text)?;
        self.composer.set_text(next, now);
        self.refresh_autocomplete();
        self.composer.on_text_changed(now)
    }

    pub fn move_autocomplete(&mut self, delta: i32) {
        self.tools.autocomplete.move_selection(delta);
    }

    pub fn insert_emoji(&mut self, glyph: &str, now: Instant) -> Option<Command> {
        self.tools.picker.record_emoji(glyph);
        if self.composer.insert_text(glyph, now) {
            self.refresh_autocomplete();
            return self.composer.on_text_changed(now);
        }
        None
    }

    pub fn send_sticker_command(&self, sticker_id: i64) -> Option<Command> {
        let peer_id = self.composer.peer_id.or(self.chat_pane.peer_id)?;
        Some(Command::SendSticker {
            peer_id,
            sticker_id,
            reply_to: self.composer.reply_to,
        })
    }

    pub fn open_picker(&mut self) {
        self.tools.open_picker();
    }

    pub fn close_picker(&mut self) {
        self.tools.close_picker();
    }

    pub fn select_picker_tab(&mut self, tab: PickerTab) -> Option<Command> {
        self.tools.select_picker_tab(tab)
    }

    pub fn perform_translation(&mut self, message_id: MessageId, to_lang: &str) -> Option<Command> {
        let peer_id = self.chat_pane.peer_id?;
        self.tools
            .begin_translation(peer_id, vec![message_id], to_lang)
    }

    pub fn toggle_translation(&mut self, message_id: MessageId) {
        if let Some(peer_id) = self.chat_pane.peer_id {
            self.tools.toggle_translation(peer_id, message_id);
        }
    }

    pub fn open_instant_view_for_message(&mut self, message_id: MessageId) -> Option<Command> {
        let message = self.chat_pane.message(message_id)?;
        let url = message_url(message)?;
        Some(self.tools.open_instant_view(url))
    }

    pub fn close_instant_view(&mut self) {
        self.tools.close_instant_view();
    }

    pub fn retry_instant_view(&mut self) -> Option<Command> {
        let url = self.tools.instant_view.url.clone()?;
        Some(self.tools.open_instant_view(url))
    }
}

/// Build the current autocomplete state from the composer snapshot.
pub fn update_autocomplete_for_composer(
    composer: &ComposerState,
    commands: &[BotCommand],
    peers: &ChatListState,
    autocomplete: &mut AutocompleteState,
) {
    let peer_list: Vec<&Peer> = peers
        .peer_ids()
        .iter()
        .filter_map(|peer_id| peers.peer(*peer_id))
        .collect();
    autocomplete.refresh(&composer.text, commands, &peer_list);
}

/// If the composer starts with `/cmd` (no spaces yet), return the prefix after `/`.
pub fn detect_command_prefix(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

fn trailing_token(text: &str, marker: char) -> Option<(usize, &str)> {
    let index = text.rfind(marker)?;
    if index > 0 {
        let previous = text[..index].chars().next_back()?;
        if !previous.is_whitespace() {
            return None;
        }
    }
    let rest = &text[index + 1..];
    if rest.contains(char::is_whitespace) {
        return None;
    }
    Some((index, rest))
}

/// Extract the first http(s) URL from message entities or plain text.
pub fn message_url(message: &Message) -> Option<String> {
    for entity in &message.entities {
        if matches!(entity.kind.as_str(), "text_url" | "text_link" | "url") {
            if let Some(url) = entity.url.as_deref() {
                if let Some(clean) = normalize_http_url(url) {
                    return Some(clean);
                }
            }
        }
    }
    extract_http_url(&message.text)
}

pub fn extract_http_url(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        if token.starts_with("https://") || token.starts_with("http://") {
            let trimmed = token.trim_end_matches([
                '.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '"', '\'', '，', '。', '！', '？',
            ]);
            if let Some(clean) = normalize_http_url(trimmed) {
                return Some(clean);
            }
        }
    }
    None
}

fn normalize_http_url(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return Some(trimmed.to_string());
    }
    None
}

/// Choose the Telegram `to_lang` code from the desktop UI locale.
pub fn translation_target(locale: &str) -> String {
    let lower = locale.to_ascii_lowercase();
    if lower.starts_with("zh") {
        "zh-hans".to_string()
    } else if lower.starts_with("pt") {
        "pt-br".to_string()
    } else {
        lower
            .split(['-', '_'])
            .next()
            .filter(|value| !value.is_empty())
            .unwrap_or("en")
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{PeerKind, SendState, StickerSetKind};

    fn message(text: &str, entities: Vec<MessageEntity>) -> Message {
        Message {
            id: MessageId(5),
            peer_id: PeerId(10),
            sender_id: None,
            date: 1,
            edit_date: None,
            text: text.into(),
            entities,
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    #[test]
    fn translation_state_tracks_loading_success_failure_and_toggle() {
        let mut tools = ToolsState::default();
        let command = tools
            .begin_translation(PeerId(10), vec![MessageId(5)], "es")
            .unwrap();
        assert_eq!(
            command,
            Command::TranslateMessages {
                peer_id: PeerId(10),
                message_ids: vec![MessageId(5)],
                to_lang: "es".into(),
            }
        );
        let entry = tools.translation(PeerId(10), MessageId(5)).unwrap();
        assert_eq!(entry.status, TranslationStatus::Loading);

        tools.apply_translations(
            PeerId(10),
            &[TranslatedMessage {
                message_id: MessageId(5),
                text: "hola".into(),
                entities: Vec::new(),
            }],
        );
        let entry = tools.translation(PeerId(10), MessageId(5)).unwrap();
        assert_eq!(entry.status, TranslationStatus::Ready);
        assert_eq!(entry.text, "hola");
        assert!(entry.show_translation);
        assert!(tools.toggle_translation(PeerId(10), MessageId(5)));
        assert!(
            !tools
                .translation(PeerId(10), MessageId(5))
                .unwrap()
                .show_translation
        );

        tools
            .begin_translation(PeerId(10), vec![MessageId(6)], "es")
            .unwrap();
        tools.fail_translations(PeerId(10));
        assert_eq!(
            tools.translation(PeerId(10), MessageId(6)).unwrap().status,
            TranslationStatus::Failed
        );
    }

    #[test]
    fn instant_view_state_opens_loads_fails_and_closes() {
        let mut tools = ToolsState::default();
        assert_eq!(
            tools.open_instant_view("https://example.com".into()),
            Command::LoadInstantView {
                url: "https://example.com".into()
            }
        );
        assert!(tools.instant_view.open && tools.instant_view.loading);
        tools.fail_instant_view();
        assert!(tools.instant_view.error && !tools.instant_view.loading);
        tools.open_instant_view("https://example.com".into());
        let page = InstantViewPage {
            url: "https://example.com".into(),
            display_url: None,
            site_name: None,
            title: Some("Title".into()),
            subtitle: None,
            description: None,
            author: None,
            published_date: None,
            blocks: Vec::new(),
        };
        tools.apply_instant_view(page.clone());
        assert_eq!(tools.instant_view.page, Some(page));
        tools.close_instant_view();
        assert!(!tools.instant_view.open);
    }

    #[test]
    fn sticker_picker_loads_catalog_and_keeps_selection() {
        let mut tools = ToolsState::default();
        tools.open_picker();
        assert_eq!(
            tools.select_picker_tab(PickerTab::Stickers),
            Some(Command::LoadStickerSets)
        );
        assert!(tools.select_picker_tab(PickerTab::Stickers).is_none());
        let catalog = StickerCatalog {
            sets: vec![StickerSet {
                id: 3,
                access_hash: 4,
                title: "Cats".into(),
                short_name: "cats".into(),
                kind: StickerSetKind::Regular,
                count: 1,
                stickers: vec![Sticker {
                    id: 9,
                    emoji: Some("🐱".into()),
                    mime_type: None,
                    size: None,
                    width: None,
                    height: None,
                    animated: false,
                }],
            }],
            recent: Vec::new(),
        };
        tools.apply_sticker_catalog(catalog);
        assert_eq!(tools.picker.selected_set, Some(3));
        assert_eq!(tools.active_stickers().len(), 1);
        tools.fail_sticker_catalog();
        assert!(tools.picker.sticker_error);
    }

    #[test]
    fn autocomplete_suggests_commands_mentions_and_emoji_and_replaces_token() {
        let mut state = AutocompleteState::default();
        let commands = vec![BotCommand {
            command: "help".into(),
            description: "Show help".into(),
        }];
        let peer = Peer {
            id: PeerId(1),
            kind: PeerKind::User,
            username: Some("alice".into()),
            display_name: "Alice".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        };
        state.refresh("/he", &commands, &[&peer]);
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.accept("/he").unwrap(), "/help ");

        state.refresh("hello @al", &commands, &[&peer]);
        assert_eq!(state.items[0].label, "@alice");
        assert_eq!(state.accept("hello @al").unwrap(), "hello @alice ");

        state.refresh("nice :rofl", &commands, &[&peer]);
        assert_eq!(state.items[0].kind, AutocompleteKind::Emoji);
        assert_eq!(state.accept("nice :rofl").unwrap(), "nice 🤣");

        state.move_selection(1);
        assert_eq!(state.selected, 0);
        state.refresh("plain", &commands, &[&peer]);
        assert!(!state.is_open());
    }

    #[test]
    fn sticker_search_matches_set_name_and_emoji() {
        let mut tools = ToolsState::default();
        tools.apply_sticker_catalog(StickerCatalog {
            sets: vec![StickerSet {
                id: 1,
                access_hash: 2,
                title: "Cats Pack".into(),
                short_name: "cats".into(),
                kind: StickerSetKind::Regular,
                count: 1,
                stickers: vec![Sticker {
                    id: 9,
                    emoji: Some("🐱".into()),
                    mime_type: None,
                    size: None,
                    width: None,
                    height: None,
                    animated: false,
                }],
            }],
            recent: Vec::new(),
        });
        assert_eq!(tools.sticker_search("cat").len(), 1);
        assert_eq!(tools.sticker_search("🐱").len(), 1);
        assert!(tools.sticker_search("dog").is_empty());
    }

    #[test]
    fn picker_search_and_recent_emoji_are_bounded() {
        let mut picker = PickerState::default();
        assert!(picker.emoji_entries().len() > 10);
        picker.query = "thumbs".into();
        assert!(picker
            .emoji_entries()
            .iter()
            .any(|entry| entry.glyph == "👍"));
        for index in 0..(MAX_RECENT_EMOJIS + 10) {
            picker.record_emoji(&format!("x{index}"));
        }
        assert_eq!(picker.recent_emojis.len(), MAX_RECENT_EMOJIS);
        picker.record_emoji("x5");
        assert_eq!(picker.recent_emojis[0], "x5");
    }

    #[test]
    fn urls_are_extracted_from_text_and_entities() {
        assert_eq!(
            extract_http_url("see https://example.com/a?b=1."),
            Some("https://example.com/a?b=1".into())
        );
        let with_entity = message(
            "link",
            vec![MessageEntity {
                kind: "text_url".into(),
                offset: 0,
                length: 4,
                url: Some("http://example.org/page".into()),
                document_id: None,
            }],
        );
        assert_eq!(
            message_url(&with_entity),
            Some("http://example.org/page".into())
        );
        assert!(message_url(&message("no links here", Vec::new())).is_none());
        assert_eq!(translation_target("zh-CN"), "zh-hans");
        assert_eq!(translation_target("en-US"), "en");
    }
}
