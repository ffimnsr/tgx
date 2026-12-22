mod support;

use support::recv_matching;
use tgx_core::api::{Command, Event};
use tgx_core::model::{
    AccountId, BotCallbackAnswer, BotCommand, InlineBotResult, InlineBotResults, KeyboardButton,
    MessageId, PeerId, ReplyMarkup,
};
use tgx_runtime::backend::{BackendUpdate, UpdateEnvelope};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

#[tokio::test]
async fn bot_commands_inline_queries_callbacks_and_markups_flow_through_runtime() {
    let backend = FakeBackend::new(AccountId("1".into()));
    let peer = PeerId(99);
    backend.push_bot_commands(Ok(vec![
        BotCommand {
            command: "start".into(),
            description: "Start the bot".into(),
        },
        BotCommand {
            command: "weather".into(),
            description: "Check forecast".into(),
        },
    ]));
    backend.push_inline_bot_results(Ok(InlineBotResults {
        query_id: 555,
        bot_username: "gif".into(),
        query: "cat".into(),
        results: vec![InlineBotResult {
            id: "res-1".into(),
            kind: "gif".into(),
            title: Some("Happy Cat".into()),
            description: Some("Animated GIF".into()),
            url: None,
            preview_text: None,
        }],
        next_offset: None,
        switch_pm_text: None,
    }));
    backend.push_bot_callback(Ok(BotCallbackAnswer {
        message: Some("Voted!".into()),
        alert: false,
        url: None,
    }));

    let handle = spawn_runtime(
        backend.clone(),
        None,
        RuntimeConfig::new(AccountId("1".into())),
    );

    // 1. Load bot commands
    handle
        .send(Command::LoadBotCommands { peer_id: peer })
        .await
        .unwrap();
    let ev = recv_matching(&handle, |e| matches!(e, Event::BotCommandsLoaded { .. })).await;
    match ev {
        Event::BotCommandsLoaded {
            peer_id, commands, ..
        } => {
            assert_eq!(peer_id, peer);
            assert_eq!(commands.len(), 2);
            assert_eq!(commands[1].command, "weather");
        }
        other => panic!("unexpected {other:?}"),
    }

    // 2. Query inline bot & send inline result
    handle
        .send(Command::QueryInlineBot {
            peer_id: peer,
            bot_username: "gif".into(),
            query: "cat".into(),
            offset: String::new(),
        })
        .await
        .unwrap();
    let ev = recv_matching(&handle, |e| {
        matches!(e, Event::InlineBotResultsLoaded { .. })
    })
    .await;
    match ev {
        Event::InlineBotResultsLoaded { results, .. } => {
            assert_eq!(results.query_id, 555);
            assert_eq!(results.results[0].id, "res-1");
        }
        other => panic!("unexpected {other:?}"),
    }

    handle
        .send(Command::SendInlineBotResult {
            peer_id: peer,
            query_id: 555,
            result_id: "res-1".into(),
            reply_to: None,
        })
        .await
        .unwrap();

    // 3. Press inline callback button
    handle
        .send(Command::PressBotCallback {
            peer_id: peer,
            message_id: MessageId(12),
            data: b"vote:yes".to_vec(),
        })
        .await
        .unwrap();
    let ev = recv_matching(&handle, |e| matches!(e, Event::BotCallbackAnswered { .. })).await;
    match ev {
        Event::BotCallbackAnswered {
            peer_id,
            message_id,
            answer,
            ..
        } => {
            assert_eq!(peer_id, peer);
            assert_eq!(message_id, MessageId(12));
            assert_eq!(answer.message.as_deref(), Some("Voted!"));
        }
        other => panic!("unexpected {other:?}"),
    }

    // 4. Live markup update broadcast
    backend
        .push_update(UpdateEnvelope {
            cursor: None,
            payload: BackendUpdate::MessageMarkup {
                peer_id: peer,
                message_id: MessageId(12),
                markup: ReplyMarkup::Inline {
                    rows: vec![vec![KeyboardButton::Callback {
                        text: "Yes".into(),
                        data: b"vote:yes".to_vec(),
                    }]],
                },
            },
        })
        .unwrap();
    let ev = recv_matching(&handle, |e| matches!(e, Event::MessageMarkupUpdated { .. })).await;
    assert!(matches!(
        ev,
        Event::MessageMarkupUpdated {
            peer_id,
            message_id,
            markup: ReplyMarkup::Inline { .. },
        } if peer_id == peer && message_id == MessageId(12)
    ));

    let calls = backend.calls();
    assert!(calls
        .iter()
        .any(|c| matches!(c, FakeCall::LoadBotCommands { peer_id } if *peer_id == peer)));
    assert!(calls.iter().any(
        |c| matches!(c, FakeCall::QueryInlineBot { bot_username, .. } if bot_username == "gif")
    ));
    assert!(calls
        .iter()
        .any(|c| matches!(c, FakeCall::SendInlineBotResult { query_id: 555, .. })));
    assert!(calls.iter().any(|c| matches!(
        c,
        FakeCall::PressBotCallback {
            message_id: MessageId(12),
            ..
        }
    )));

    handle.shutdown().await.unwrap();
}
