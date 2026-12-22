//! Main-shell wiring for local and server message search.

use std::time::Instant;

use tgx_core::api::{ApiError, Command, RequestId};
use tgx_core::model::{MessageId, PeerId};

use crate::app::App;
use crate::i18n::MessageKey;
use crate::search::{MessageSearchState, SearchResultRow, SearchScope};

impl App {
    pub fn message_search(&self) -> &MessageSearchState {
        &self.main.message_search
    }

    pub fn message_search_rows(&self) -> Vec<SearchResultRow> {
        self.main.message_search.rows(&self.main.chat_list)
    }

    pub fn set_message_search_query(&mut self, query: impl Into<String>, now: Instant) -> bool {
        let changed = self.main.message_search.set_query(query, now);
        self.main.refresh_screens();
        changed
    }

    pub fn set_message_search_scope(&mut self, scope: SearchScope, now: Instant) -> bool {
        let changed = self.main.message_search.set_scope(scope, now);
        self.main.refresh_screens();
        changed
    }

    pub fn message_search_tick_command(&mut self, now: Instant) -> Option<Command> {
        self.main.message_search.tick(now)
    }

    pub fn note_message_search_request(&mut self, request_id: RequestId) {
        self.main.message_search.begin_request(request_id);
    }

    /// Run the debounced message search against the attached runtime.
    pub async fn run_message_search_tick(
        &mut self,
        now: Instant,
    ) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.message_search_tick_command(now) else {
            return Ok(None);
        };
        let request_id = self.send_command(command).await?;
        self.note_message_search_request(request_id);
        Ok(Some(request_id))
    }

    pub async fn cancel_message_search(&mut self) -> Result<(), ApiError> {
        if let Some(request_id) = self.main.message_search.cancel() {
            if let Some(runtime) = self.runtime.clone() {
                runtime.cancel_request(request_id).await?;
            }
        }
        Ok(())
    }

    pub fn next_search_page(&mut self) -> bool {
        self.main.message_search.next_page()
    }

    pub fn previous_search_page(&mut self) -> bool {
        self.main.message_search.previous_page()
    }

    pub fn select_next_search_result(&mut self) -> bool {
        self.main.message_search.select_next()
    }

    pub fn select_previous_search_result(&mut self) -> bool {
        self.main.message_search.select_previous()
    }

    /// Open a search hit: select the chat, load cached history, and jump to the
    /// message, requesting the message when it is not in the cached page.
    pub async fn open_search_result(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> Result<Vec<Command>, MessageKey> {
        let mut commands = self.select_chat(peer_id).await?;
        if !self.main.request_jump_to_message(peer_id, message_id) {
            commands.push(Command::LoadMessage {
                peer_id,
                message_id,
            });
        }
        Ok(commands)
    }

    pub fn cancel_search_and_clear(&mut self) {
        self.main.message_search.cancel();
    }
}
