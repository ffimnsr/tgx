//! News section state: For You / Added feed tabs, pagination, search, and
//! read-position tracking for Telegram's News feed.

use tgx_core::api::Command;
use tgx_core::model::{MessageId, NewsFeedPage, NewsFeedType, NewsPosition, NewsPost, PeerId};

use crate::main_state::MainState;
use crate::message_list::{rich_text, RichText};

/// Return true when a News feed error means the account cannot use News.
pub fn news_error_is_unavailable(error: &tgx_core::api::ApiError) -> bool {
    let message = error.to_string().to_ascii_lowercase();
    message.contains("access_denied")
        || message.contains("access denied")
        || message.contains("premium_account_required")
        || message.contains("news is not available")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsPostEntry {
    pub post: NewsPost,
    pub rich: RichText,
}

impl NewsPostEntry {
    pub fn new(post: NewsPost) -> Self {
        let rich = rich_text::render(&post.message.text, &post.message.entities);
        Self { post, rich }
    }

    pub fn position(&self) -> NewsPosition {
        NewsPosition {
            date: self.post.message.date,
            peer_id: self.post.message.peer_id,
            message_id: self.post.message.id,
        }
    }

    pub fn key(&self) -> (PeerId, MessageId) {
        (self.post.message.peer_id, self.post.message.id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewsPaneState {
    pub posts: Vec<NewsPostEntry>,
    pub next_position: Option<NewsPosition>,
    pub read_max_position: Option<NewsPosition>,
    pub has_more: bool,
    pub loading: bool,
    pub loaded: bool,
    pub loading_more: bool,
}

impl NewsPaneState {
    pub fn apply_page(&mut self, page: &NewsFeedPage) {
        if page.replace {
            self.posts.clear();
        }
        for post in &page.posts {
            let entry = NewsPostEntry::new(post.clone());
            if !self
                .posts
                .iter()
                .any(|existing| existing.key() == entry.key())
            {
                self.posts.push(entry);
            }
        }
        if page.replace || page.next_position.is_some() {
            self.next_position = page.next_position.clone();
        }
        if page.replace || page.read_max_position.is_some() {
            self.read_max_position = page.read_max_position.clone();
        }
        self.has_more = page.has_more && self.next_position.is_some();
        self.loading = false;
        self.loading_more = false;
        self.loaded = true;
    }

    pub fn mark_failed(&mut self) {
        self.loading = false;
        self.loading_more = false;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsState {
    pub open: bool,
    pub active_tab: NewsFeedType,
    pub for_you: NewsPaneState,
    pub added: NewsPaneState,
    pub query: String,
    pub search_submitted: bool,
    pub read_requested: Option<NewsPosition>,
    pub read_marked: Option<NewsPosition>,
    pub unavailable: bool,
    pub load_failed: bool,
}

impl Default for NewsState {
    fn default() -> Self {
        Self {
            open: false,
            active_tab: NewsFeedType::ForYou,
            for_you: NewsPaneState::default(),
            added: NewsPaneState::default(),
            query: String::new(),
            search_submitted: false,
            read_requested: None,
            read_marked: None,
            unavailable: false,
            load_failed: false,
        }
    }
}

impl NewsState {
    pub fn open(&mut self) {
        self.open = true;
        self.unavailable = false;
        self.load_failed = false;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn select_tab(&mut self, tab: NewsFeedType) {
        self.active_tab = tab;
    }

    pub fn pane(&self, tab: NewsFeedType) -> &NewsPaneState {
        match tab {
            NewsFeedType::ForYou => &self.for_you,
            NewsFeedType::Added => &self.added,
        }
    }

    pub fn pane_mut(&mut self, tab: NewsFeedType) -> &mut NewsPaneState {
        match tab {
            NewsFeedType::ForYou => &mut self.for_you,
            NewsFeedType::Added => &mut self.added,
        }
    }

    pub fn active_pane(&self) -> &NewsPaneState {
        self.pane(self.active_tab)
    }

    pub fn active_pane_mut(&mut self) -> &mut NewsPaneState {
        let tab = self.active_tab;
        self.pane_mut(tab)
    }

    pub fn apply_page(&mut self, page: &NewsFeedPage) {
        self.unavailable = false;
        self.load_failed = false;
        self.pane_mut(page.feed_type).apply_page(page);
    }

    pub fn mark_failed(&mut self) {
        self.for_you.mark_failed();
        self.added.mark_failed();
        self.load_failed = true;
    }

    pub fn mark_unavailable(&mut self) {
        self.mark_failed();
        self.unavailable = true;
    }

    pub fn apply_read_marked(&mut self, position: &NewsPosition) {
        if self.read_requested.as_ref() == Some(position) {
            self.read_requested = None;
        }
        if self
            .read_marked
            .as_ref()
            .map(|current| !current.is_newer_than(position))
            .unwrap_or(true)
        {
            self.read_marked = Some(position.clone());
        }
    }

    /// Return the next read frontier command after a feed page is applied.
    pub fn read_frontier_command(&mut self, page: &NewsFeedPage) -> Option<NewsPosition> {
        if page.feed_type != NewsFeedType::Added {
            return None;
        }
        let newest = page.posts.first().map(|post| NewsPosition {
            date: post.message.date,
            peer_id: post.message.peer_id,
            message_id: post.message.id,
        })?;
        let baseline = page
            .read_max_position
            .as_ref()
            .or(self.read_marked.as_ref());
        if baseline
            .map(|mark| !newest.is_newer_than(mark))
            .unwrap_or(false)
        {
            return None;
        }
        if self.read_requested.as_ref() == Some(&newest) {
            return None;
        }
        self.read_requested = Some(newest.clone());
        Some(newest)
    }
}

impl MainState {
    pub fn open_news(&mut self) -> Option<Command> {
        self.news.open();
        let tab = self.news.active_tab;
        self.news_load_command(tab, false, false)
    }

    pub fn close_news(&mut self) {
        self.news.close();
    }

    pub fn select_news_tab(&mut self, tab: NewsFeedType) -> Option<Command> {
        self.news.select_tab(tab);
        if self.news.pane(tab).loaded || self.news.pane(tab).loading {
            None
        } else {
            self.news_load_command(tab, false, false)
        }
    }

    pub fn reload_news(&mut self) -> Option<Command> {
        let tab = self.news.active_tab;
        let refresh = tab == NewsFeedType::ForYou;
        self.news_load_command(tab, false, refresh)
    }

    pub fn load_more_news(&mut self) -> Option<Command> {
        let tab = self.news.active_tab;
        let pane = self.news.pane(tab);
        if !pane.has_more || pane.loading || pane.loading_more {
            return None;
        }
        let offset = pane.next_position.clone();
        self.news_load_command(tab, true, false)
            .filter(|_| offset.is_some())
    }

    pub fn submit_news_search(&mut self) -> Option<Command> {
        self.news.select_tab(NewsFeedType::ForYou);
        let query = self.news.query.trim().to_string();
        let query = (!query.is_empty()).then_some(query);
        self.news.search_submitted = true;
        self.news_load_command(NewsFeedType::ForYou, false, false)
            .map(|command| match command {
                Command::LoadNewsFeed {
                    feed_type,
                    offset,
                    refresh,
                    ..
                } => Command::LoadNewsFeed {
                    feed_type,
                    offset,
                    query,
                    refresh,
                },
                other => other,
            })
    }

    fn news_load_command(
        &mut self,
        tab: NewsFeedType,
        more: bool,
        refresh: bool,
    ) -> Option<Command> {
        let pane = self.news.pane_mut(tab);
        if pane.loading || (more && (pane.loading_more || !pane.has_more)) {
            return None;
        }
        let offset = if more {
            let offset = pane.next_position.clone()?;
            pane.loading_more = true;
            Some(offset)
        } else {
            pane.loading = true;
            None
        };
        self.news.unavailable = false;
        self.news.load_failed = false;
        let query = (tab == NewsFeedType::ForYou)
            .then(|| {
                let query = self.news.query.trim();
                (!query.is_empty()).then_some(query.to_string())
            })
            .flatten();
        Some(Command::LoadNewsFeed {
            feed_type: tab,
            offset,
            query,
            refresh,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{Message, Peer, PeerKind, SendState};

    fn post(peer: i64, id: i32, date: i64, text: &str) -> NewsPost {
        NewsPost {
            peer: Peer {
                id: PeerId(peer),
                kind: PeerKind::Channel,
                username: None,
                display_name: format!("Channel {peer}"),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
            message: Message {
                id: MessageId(id),
                peer_id: PeerId(peer),
                sender_id: Some(PeerId(peer)),
                date,
                edit_date: None,
                text: text.into(),
                entities: Vec::new(),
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
            },
        }
    }

    #[test]
    fn pages_append_without_duplicates_and_schedule_read_frontier() {
        let first = NewsFeedPage {
            feed_type: NewsFeedType::Added,
            posts: vec![post(10, 5, 200, "new"), post(10, 4, 100, "old")],
            next_position: Some(NewsPosition {
                date: 100,
                peer_id: PeerId(10),
                message_id: MessageId(4),
            }),
            read_max_position: None,
            has_more: true,
            replace: true,
            recommendation_id: None,
        };
        let mut state = NewsState::default();
        state.apply_page(&first);
        assert_eq!(state.added.posts.len(), 2);
        assert!(state.added.has_more);
        let frontier = state.read_frontier_command(&first).unwrap();
        assert_eq!(frontier.message_id, MessageId(5));

        let second = NewsFeedPage {
            feed_type: NewsFeedType::Added,
            posts: vec![post(10, 3, 50, "older")],
            next_position: None,
            read_max_position: None,
            has_more: false,
            replace: false,
            recommendation_id: None,
        };
        state.apply_page(&second);
        assert_eq!(state.added.posts.len(), 3);
        assert!(!state.added.has_more);

        state.apply_page(&first);
        assert_eq!(state.added.posts.len(), 2);
        assert_eq!(state.added.posts[0].key(), (PeerId(10), MessageId(5)));
    }

    #[test]
    fn unavailable_errors_are_distinct_from_transient_failures() {
        use tgx_core::api::ApiError;

        assert!(news_error_is_unavailable(&ApiError::Permission(
            "ACCESS_DENIED".to_string()
        )));
        assert!(news_error_is_unavailable(&ApiError::Permission(
            "PREMIUM_ACCOUNT_REQUIRED".to_string()
        )));
        assert!(!news_error_is_unavailable(&ApiError::Network(
            "timed out".to_string()
        )));

        let mut state = NewsState::default();
        state.mark_failed();
        assert!(state.load_failed);
        assert!(!state.unavailable);
        state.mark_unavailable();
        assert!(state.unavailable);
    }
}
