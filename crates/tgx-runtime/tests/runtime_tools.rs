mod support;

use support::{message, recv_matching};
use tgx_core::api::{ApiError, Command, Event};
use tgx_core::model::{
    AccountId, InstantViewBlock, InstantViewPage, Media, MediaId, MediaKind, MessageId, PeerId,
    SendState, Sticker, StickerCatalog, StickerSet, StickerSetKind, TranslatedMessage,
};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

fn config() -> RuntimeConfig {
    RuntimeConfig::new(AccountId("1".into()))
}

#[tokio::test]
async fn tools_commands_emit_normalized_events_and_failures() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());

    fake.push_translation(Ok(vec![TranslatedMessage {
        message_id: MessageId(5),
        text: "hola".into(),
        entities: Vec::new(),
    }]));
    handle
        .send(Command::TranslateMessages {
            peer_id: PeerId(10),
            message_ids: vec![MessageId(5)],
            to_lang: "es".into(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::MessagesTranslated { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::MessagesTranslated { peer_id, translations, .. }
            if peer_id == PeerId(10)
                && translations.len() == 1
                && translations[0].text == "hola"
    ));

    fake.push_translation(Err(ApiError::Network("offline".into())));
    handle
        .send(Command::TranslateMessages {
            peer_id: PeerId(10),
            message_ids: vec![MessageId(6)],
            to_lang: "es".into(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::MessageTranslationFailed { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::MessageTranslationFailed { peer_id, .. } if peer_id == PeerId(10)
    ));

    let page = InstantViewPage {
        url: "https://example.com".into(),
        display_url: Some("example.com".into()),
        site_name: Some("Example".into()),
        title: Some("Example".into()),
        subtitle: None,
        description: None,
        author: None,
        published_date: None,
        blocks: vec![InstantViewBlock::Paragraph {
            text: "Hello".into(),
        }],
    };
    fake.push_instant_view(Ok(page.clone()));
    handle
        .send(Command::LoadInstantView {
            url: "https://example.com".into(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::InstantViewLoaded { .. })
    })
    .await;
    assert!(matches!(event, Event::InstantViewLoaded { page: loaded, .. } if loaded == page));

    fake.push_instant_view(Err(ApiError::NotFound("no iv".into())));
    handle
        .send(Command::LoadInstantView {
            url: "https://example.com/none".into(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::InstantViewFailed { .. })
    })
    .await;
    assert!(matches!(event, Event::InstantViewFailed { .. }));

    let catalog = StickerCatalog {
        sets: vec![StickerSet {
            id: 1,
            access_hash: 2,
            title: "Cats".into(),
            short_name: "cats".into(),
            kind: StickerSetKind::Regular,
            count: 1,
            stickers: vec![Sticker {
                id: 9,
                emoji: Some("🐱".into()),
                mime_type: Some("image/webp".into()),
                size: Some(10),
                width: Some(64),
                height: Some(64),
                animated: false,
            }],
        }],
        recent: Vec::new(),
    };
    fake.push_sticker_catalog(Ok(catalog.clone()));
    handle.send(Command::LoadStickerSets).await.unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::StickerCatalogLoaded { .. })
    })
    .await;
    assert!(
        matches!(event, Event::StickerCatalogLoaded { catalog: loaded, .. } if loaded == catalog)
    );

    fake.push_sticker_catalog(Err(ApiError::Network("offline".into())));
    handle.send(Command::LoadStickerSets).await.unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::StickerCatalogFailed { .. })
    })
    .await;
    assert!(matches!(event, Event::StickerCatalogFailed { .. }));

    let mut sent = message(10, 7, "🐱");
    sent.outbound = true;
    sent.media = Some(Media {
        id: MediaId("sticker:9".into()),
        kind: MediaKind::Sticker,
        mime_type: Some("image/webp".into()),
        size: Some(10),
        file_name: None,
        width: Some(64),
        height: Some(64),
        duration: None,
        downloadable: true,
        waveform: None,
    });
    sent.send_state = SendState::Sent;
    fake.push_sticker_send(Ok(sent.clone()));
    handle
        .send(Command::SendSticker {
            peer_id: PeerId(10),
            sticker_id: 9,
            reply_to: None,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { .. })
    })
    .await;
    assert!(matches!(event, Event::MessageUpserted { message } if message == sent));

    let calls = fake.calls();
    assert!(calls.contains(&FakeCall::TranslateMessages {
        peer_id: PeerId(10),
        message_ids: vec![MessageId(5)],
        to_lang: "es".into(),
    }));
    assert!(calls.contains(&FakeCall::LoadInstantView {
        url: "https://example.com".into(),
    }));
    assert!(calls.contains(&FakeCall::LoadStickerSets));
    assert!(calls.contains(&FakeCall::SendSticker {
        peer_id: PeerId(10),
        sticker_id: 9,
        reply_to: None,
    }));

    handle.shutdown().await.unwrap();
}
