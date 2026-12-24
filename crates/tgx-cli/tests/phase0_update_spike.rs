//! Phase 0 update-stream spike: scripted normalized updates must be idempotent.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectionState {
    Connected,
    Reconnecting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ModelEvent {
    MessageUpsert {
        peer_id: i64,
        message_id: i32,
        date: i64,
        text: String,
    },
    MessageDeleted {
        peer_id: i64,
        message_id: i32,
    },
    ReadInbox {
        peer_id: i64,
        max_message_id: i32,
    },
    Connection(ConnectionState),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MessageRow {
    date: i64,
    text: String,
}

#[derive(Debug, Default)]
struct Model {
    messages: BTreeMap<(i64, i32), MessageRow>,
    read_inbox: BTreeMap<i64, i32>,
    connection: Option<ConnectionState>,
}

impl Model {
    fn apply(&mut self, event: ModelEvent) {
        match event {
            ModelEvent::MessageUpsert {
                peer_id,
                message_id,
                date,
                text,
            } => {
                let key = (peer_id, message_id);
                match self.messages.get_mut(&key) {
                    Some(existing) if date < existing.date => {}
                    Some(existing) if existing.date == date && existing.text == text => {}
                    Some(existing) => {
                        existing.date = date;
                        existing.text = text;
                    }
                    None => {
                        self.messages.insert(key, MessageRow { date, text });
                    }
                }
            }
            ModelEvent::MessageDeleted {
                peer_id,
                message_id,
            } => {
                self.messages.remove(&(peer_id, message_id));
            }
            ModelEvent::ReadInbox {
                peer_id,
                max_message_id,
            } => {
                let entry = self.read_inbox.entry(peer_id).or_insert(0);
                *entry = (*entry).max(max_message_id);
            }
            ModelEvent::Connection(state) => {
                self.connection = Some(state);
            }
        }
    }
}

#[test]
fn scripted_updates_are_idempotent_and_stale_edits_are_ignored() {
    let mut model = Model::default();
    let script = vec![
        ModelEvent::Connection(ConnectionState::Connected),
        ModelEvent::MessageUpsert {
            peer_id: 10,
            message_id: 1,
            date: 100,
            text: "one".to_string(),
        },
        ModelEvent::MessageUpsert {
            peer_id: 10,
            message_id: 1,
            date: 100,
            text: "one".to_string(),
        },
        ModelEvent::MessageUpsert {
            peer_id: 10,
            message_id: 2,
            date: 101,
            text: "two".to_string(),
        },
        ModelEvent::MessageUpsert {
            peer_id: 10,
            message_id: 1,
            date: 90,
            text: "stale".to_string(),
        },
        ModelEvent::ReadInbox {
            peer_id: 10,
            max_message_id: 2,
        },
        ModelEvent::ReadInbox {
            peer_id: 10,
            max_message_id: 1,
        },
        ModelEvent::MessageDeleted {
            peer_id: 10,
            message_id: 2,
        },
        ModelEvent::MessageDeleted {
            peer_id: 10,
            message_id: 2,
        },
        ModelEvent::Connection(ConnectionState::Reconnecting),
        ModelEvent::Connection(ConnectionState::Connected),
        ModelEvent::MessageUpsert {
            peer_id: 10,
            message_id: 1,
            date: 100,
            text: "one".to_string(),
        },
        ModelEvent::MessageUpsert {
            peer_id: 10,
            message_id: 1,
            date: 105,
            text: "one edited".to_string(),
        },
        ModelEvent::MessageUpsert {
            peer_id: 11,
            message_id: 1,
            date: 100,
            text: "other peer".to_string(),
        },
    ];

    for event in script {
        model.apply(event);
    }

    assert_eq!(model.messages.len(), 2);
    assert_eq!(
        model.messages.get(&(10, 1)),
        Some(&MessageRow {
            date: 105,
            text: "one edited".to_string()
        })
    );
    assert_eq!(
        model.messages.get(&(11, 1)),
        Some(&MessageRow {
            date: 100,
            text: "other peer".to_string()
        })
    );
    assert_eq!(model.read_inbox.get(&10), Some(&2));
    assert_eq!(model.connection, Some(ConnectionState::Connected));
}

#[test]
fn reconnect_does_not_clear_cached_messages() {
    let mut model = Model::default();
    model.apply(ModelEvent::MessageUpsert {
        peer_id: 7,
        message_id: 42,
        date: 500,
        text: "cached".to_string(),
    });
    model.apply(ModelEvent::Connection(ConnectionState::Reconnecting));
    assert_eq!(model.messages.len(), 1);
    assert_eq!(model.connection, Some(ConnectionState::Reconnecting));

    model.apply(ModelEvent::Connection(ConnectionState::Connected));
    model.apply(ModelEvent::MessageUpsert {
        peer_id: 7,
        message_id: 42,
        date: 500,
        text: "cached".to_string(),
    });
    assert_eq!(model.messages.len(), 1);
}
