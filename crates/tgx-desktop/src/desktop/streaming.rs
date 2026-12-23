//! Dispatch helpers for progressive media stream range requests.

use iced::Task;

use tgx_core::api::raw_tl_stream::MEDIA_STREAM_CHUNK_SIZE;
use tgx_core::api::Command;
use tgx_core::model::{MessageId, PeerId};

use super::{Desktop, Message};

impl Desktop {
    pub(crate) fn dispatch_stream_offsets(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        offsets: Vec<u64>,
    ) -> Task<Message> {
        let tasks: Vec<Task<Message>> = offsets
            .into_iter()
            .map(|offset| {
                self.dispatch_command(Command::StreamMediaChunk {
                    peer_id,
                    message_id,
                    offset,
                    limit: MEDIA_STREAM_CHUNK_SIZE as u32,
                })
            })
            .collect();
        Task::batch(tasks)
    }

    pub(crate) fn dispatch_player_stream_offsets(&self, offsets: Vec<u64>) -> Task<Message> {
        let Some(target) = self.player.snapshot().target.as_ref() else {
            return Task::none();
        };
        self.dispatch_stream_offsets(target.peer_id, target.message_id, offsets)
    }
}
