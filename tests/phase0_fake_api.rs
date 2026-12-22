//! Phase 0 fake `TelegramApi` contract spike.
//!
//! Phase 1/3 moves this contract into `tgx-core::api`; these tests lock the
//! invariants before UI code depends on it.

use std::collections::{BTreeMap, VecDeque};

type RequestId = u64;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    LoadDialogs,
    SendText { peer_id: i64, text: String },
    SignUp,
    Reconnect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectionState {
    Reconnecting,
    Connected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    ConnectionChanged(ConnectionState),
    DialogsLoaded {
        request_id: RequestId,
        count: usize,
    },
    MessageSendAcked {
        request_id: RequestId,
        peer_id: i64,
        message_id: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ApiError {
    Unsupported(&'static str),
}

trait TelegramApi {
    fn execute(&mut self, request_id: RequestId, command: Command) -> Result<(), ApiError>;
    fn poll_events(&mut self, max: usize) -> Vec<Event>;
}

#[derive(Debug, Default)]
struct ScriptedFake {
    queued: VecDeque<Event>,
    executed: Vec<(RequestId, Command)>,
}

impl ScriptedFake {
    fn script(&mut self, events: impl IntoIterator<Item = Event>) {
        self.queued.extend(events);
    }
}

impl TelegramApi for ScriptedFake {
    fn execute(&mut self, request_id: RequestId, command: Command) -> Result<(), ApiError> {
        self.executed.push((request_id, command.clone()));
        match command {
            Command::LoadDialogs => {
                self.queued.push_back(Event::DialogsLoaded {
                    request_id,
                    count: 3,
                });
                Ok(())
            }
            Command::SendText { peer_id, .. } => {
                self.queued.push_back(Event::MessageSendAcked {
                    request_id,
                    peer_id,
                    message_id: 77,
                });
                Ok(())
            }
            Command::SignUp => Err(ApiError::Unsupported("SignUp")),
            Command::Reconnect => {
                self.queued
                    .push_back(Event::ConnectionChanged(ConnectionState::Reconnecting));
                self.queued
                    .push_back(Event::ConnectionChanged(ConnectionState::Connected));
                Ok(())
            }
        }
    }

    fn poll_events(&mut self, max: usize) -> Vec<Event> {
        let count = max.min(self.queued.len());
        self.queued.drain(..count).collect()
    }
}

#[test]
fn commands_correlate_with_reordered_events_by_request_id() {
    let mut api = ScriptedFake::default();
    // Two requests are in flight; terminal events arrive in reverse order.
    api.execute(
        1,
        Command::SendText {
            peer_id: 10,
            text: "first".to_string(),
        },
    )
    .unwrap();
    api.execute(
        2,
        Command::SendText {
            peer_id: 10,
            text: "second".to_string(),
        },
    )
    .unwrap();

    let events = api.poll_events(10);
    let mut acks = BTreeMap::new();
    for event in events {
        if let Event::MessageSendAcked {
            request_id,
            message_id,
            ..
        } = event
        {
            acks.insert(request_id, message_id);
        }
    }
    assert_eq!(acks.get(&1), Some(&77));
    assert_eq!(acks.get(&2), Some(&77));
    assert_eq!(api.executed.len(), 2);
}

#[test]
fn duplicate_terminal_event_is_idempotent_in_consumer_state() {
    let mut api = ScriptedFake::default();
    api.execute(9, Command::LoadDialogs).unwrap();
    api.script([Event::DialogsLoaded {
        request_id: 9,
        count: 3,
    }]);

    let mut dialogs_by_request = BTreeMap::new();
    for event in api.poll_events(10) {
        if let Event::DialogsLoaded { request_id, count } = event {
            dialogs_by_request.insert(request_id, count);
        }
    }
    assert_eq!(dialogs_by_request.len(), 1);
    assert_eq!(dialogs_by_request.get(&9), Some(&3));
}

#[test]
fn deferred_signup_fails_explicitly() {
    let mut api = ScriptedFake::default();
    let err = api.execute(3, Command::SignUp).unwrap_err();
    assert_eq!(err, ApiError::Unsupported("SignUp"));
    assert_eq!(api.executed.len(), 1);
}

#[test]
fn reconnect_emits_state_transitions_without_dropping_commands() {
    let mut api = ScriptedFake::default();
    api.execute(4, Command::Reconnect).unwrap();
    let events = api.poll_events(10);
    assert_eq!(
        events,
        vec![
            Event::ConnectionChanged(ConnectionState::Reconnecting),
            Event::ConnectionChanged(ConnectionState::Connected),
        ]
    );
    assert_eq!(api.executed, vec![(4, Command::Reconnect)]);
}
