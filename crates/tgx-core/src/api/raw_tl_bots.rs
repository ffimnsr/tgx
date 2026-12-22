//! Raw TL adapters for inline bots, bot commands, bot callbacks, and reply
//! markups (TD-410).

use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use grammers_client::peer::Peer;
use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::PeerRef;

use crate::model::{
    BotCallbackAnswer, BotCommand, InlineBotResult, InlineBotResults, KeyboardButton, MessageId,
    ReplyMarkup,
};
use crate::timeout::run_request;

/// Convert a Telegram TL `ReplyMarkup` into our protocol-independent [`ReplyMarkup`].
pub fn convert_reply_markup(markup: &tl::enums::ReplyMarkup) -> ReplyMarkup {
    match markup {
        tl::enums::ReplyMarkup::ReplyInlineMarkup(inline) => ReplyMarkup::Inline {
            rows: convert_inline_rows(&inline.rows),
        },
        tl::enums::ReplyMarkup::ReplyKeyboardMarkup(kb) => ReplyMarkup::Keyboard {
            rows: convert_rows(&kb.rows),
            resize: kb.resize,
            single_use: kb.single_use,
            placeholder: kb.placeholder.clone(),
        },
        tl::enums::ReplyMarkup::ReplyKeyboardHide(_) => ReplyMarkup::Hide,
        tl::enums::ReplyMarkup::ReplyKeyboardForceReply(fr) => ReplyMarkup::ForceReply {
            placeholder: fr.placeholder.clone(),
        },
    }
}

fn convert_rows(rows: &[tl::enums::KeyboardButtonRow]) -> Vec<Vec<KeyboardButton>> {
    rows.iter()
        .filter_map(|tl::enums::KeyboardButtonRow::Row(row)| {
            let buttons = row
                .buttons
                .iter()
                .filter_map(convert_button)
                .collect::<Vec<_>>();
            (!buttons.is_empty()).then_some(buttons)
        })
        .collect()
}

fn convert_button(button: &tl::enums::KeyboardButton) -> Option<KeyboardButton> {
    let tl::enums::KeyboardButton::Button(button) = button;
    let text = button.text.clone();
    match &button.r#type {
        tl::enums::ButtonType::SimpleWebView(view) => Some(KeyboardButton::Url {
            text,
            url: view.url.clone(),
        }),
        tl::enums::ButtonType::Default
        | tl::enums::ButtonType::RequestPhone
        | tl::enums::ButtonType::RequestGeoLocation
        | tl::enums::ButtonType::RequestPoll(_)
        | tl::enums::ButtonType::RequestPeer(_)
        | tl::enums::ButtonType::InputButtonTypeRequestPeer(_) => {
            Some(KeyboardButton::Text { text })
        }
    }
}

fn convert_inline_rows(rows: &[tl::enums::KeyboardInlineButtonRow]) -> Vec<Vec<KeyboardButton>> {
    rows.iter()
        .filter_map(|tl::enums::KeyboardInlineButtonRow::Row(row)| {
            let buttons = row
                .buttons
                .iter()
                .filter_map(convert_inline_button)
                .collect::<Vec<_>>();
            (!buttons.is_empty()).then_some(buttons)
        })
        .collect()
}

fn convert_inline_button(button: &tl::enums::KeyboardInlineButton) -> Option<KeyboardButton> {
    let tl::enums::KeyboardInlineButton::Button(button) = button;
    let text = button.text.clone();
    match &button.r#type {
        tl::enums::InlineButtonType::Url(url) => Some(KeyboardButton::Url {
            text,
            url: url.url.clone(),
        }),
        tl::enums::InlineButtonType::UrlAuth(auth) => Some(KeyboardButton::Url {
            text,
            url: auth.url.clone(),
        }),
        tl::enums::InlineButtonType::WebView(view) => Some(KeyboardButton::Url {
            text,
            url: view.url.clone(),
        }),
        tl::enums::InlineButtonType::Callback(callback) => Some(KeyboardButton::Callback {
            text,
            data: callback.data.clone(),
        }),
        tl::enums::InlineButtonType::SwitchInline(switch) => Some(KeyboardButton::SwitchInline {
            text,
            query: switch.query.clone(),
            same_peer: switch.same_peer,
        }),
        tl::enums::InlineButtonType::InputInlineButtonTypeUrlAuth(auth) => {
            Some(KeyboardButton::Url {
                text,
                url: auth.url.clone(),
            })
        }
        tl::enums::InlineButtonType::UserProfile(_)
        | tl::enums::InlineButtonType::InputInlineButtonTypeUserProfile(_)
        | tl::enums::InlineButtonType::Copy(_)
        | tl::enums::InlineButtonType::Game
        | tl::enums::InlineButtonType::Buy
        | tl::enums::InlineButtonType::Disabled => None,
    }
}

/// Load bot slash commands scoped to `peer_ref` (falling back to peer scope or
/// user full info when invoked on a bot dialog).
pub async fn get_bot_commands(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<Vec<BotCommand>> {
    // First try `users.getFullUser` if this peer is a user/bot, because regular
    // Telegram accounts inspect bot commands from `BotInfo.commands` on the full
    // user record (`bots.getBotCommands` is only permitted for bot accounts).
    let input_peer: tl::enums::InputPeer = peer_ref.into();
    if let tl::enums::InputPeer::User(u) = &input_peer {
        let full = run_request(
            timeout,
            "Bot info request timed out",
            client.invoke(&tl::functions::users::GetFullUser {
                id: tl::enums::InputUser::User(tl::types::InputUser {
                    user_id: u.user_id,
                    access_hash: u.access_hash,
                }),
            }),
        )
        .await;
        if let Ok(Ok(tl::enums::users::UserFull::Full(user_full))) = full {
            let tl::enums::UserFull::Full(info) = user_full.full_user;
            if let Some(tl::enums::BotInfo::Info(bot_info)) = info.bot_info {
                if let Some(cmds) = bot_info.commands {
                    return Ok(cmds
                        .into_iter()
                        .map(|tl::enums::BotCommand::Command(c)| BotCommand {
                            command: c.command,
                            description: c.description,
                        })
                        .collect());
                }
            }
        }
    }

    // Fallback to `bots.getBotCommands` for bot-scoped calls.
    let response = run_request(
        timeout,
        "Bot commands request timed out",
        client.invoke(&tl::functions::bots::GetBotCommands {
            scope: tl::enums::BotCommandScope::Peer(tl::types::BotCommandScopePeer {
                peer: input_peer,
            }),
            lang_code: String::new(),
        }),
    )
    .await
    .context("Failed to fetch bot commands")??;

    Ok(response
        .into_iter()
        .map(|tl::enums::BotCommand::Command(c)| BotCommand {
            command: c.command,
            description: c.description,
        })
        .collect())
}

/// Query an inline bot (`@bot_username query`) in the context of `peer_ref`.
pub async fn get_inline_bot_results(
    client: &Client,
    bot_username: &str,
    peer_ref: PeerRef,
    query: &str,
    offset: &str,
    timeout: Option<Duration>,
) -> Result<InlineBotResults> {
    let clean = bot_username.trim().trim_start_matches('@');
    let resolved = run_request(
        timeout,
        "Resolve inline bot timed out",
        client.resolve_username(clean),
    )
    .await
    .context("Failed to resolve inline bot username")??
    .ok_or_else(|| anyhow!("Inline bot @{clean} not found"))?;

    let input_user = match resolved {
        Peer::User(user) => {
            let Some(peer_ref) = Peer::User(user).to_ref().await.ok().flatten() else {
                return Err(anyhow!("Could not obtain PeerRef for @{clean}"));
            };
            match tl::enums::InputPeer::from(peer_ref) {
                tl::enums::InputPeer::User(u) => tl::enums::InputUser::User(tl::types::InputUser {
                    user_id: u.user_id,
                    access_hash: u.access_hash,
                }),
                _ => return Err(anyhow!("@{clean} is not a user/bot")),
            }
        }
        _ => return Err(anyhow!("@{clean} is not a bot")),
    };

    let response = run_request(
        timeout,
        "Inline bot query timed out",
        client.invoke(&tl::functions::messages::GetInlineBotResults {
            bot: input_user,
            peer: peer_ref.into(),
            geo_point: None,
            query: query.to_string(),
            offset: offset.to_string(),
        }),
    )
    .await
    .context("Failed to query inline bot")??;

    let tl::enums::messages::BotResults::Results(res) = response;
    let switch_pm_text = res
        .switch_pm
        .map(|tl::enums::InlineBotSwitchPm::Pm(pm)| pm.text);
    let results = res.results.into_iter().map(convert_inline_result).collect();

    Ok(InlineBotResults {
        query_id: res.query_id,
        bot_username: clean.to_string(),
        query: query.to_string(),
        results,
        next_offset: res.next_offset,
        switch_pm_text,
    })
}

fn convert_inline_result(raw: tl::enums::BotInlineResult) -> InlineBotResult {
    match raw {
        tl::enums::BotInlineResult::Result(r) => InlineBotResult {
            id: r.id,
            kind: r.r#type,
            title: r.title,
            description: r.description,
            url: r.url,
            preview_text: inline_message_preview(&r.send_message),
        },
        tl::enums::BotInlineResult::BotInlineMediaResult(r) => InlineBotResult {
            id: r.id,
            kind: r.r#type,
            title: r.title,
            description: r.description,
            url: None,
            preview_text: inline_message_preview(&r.send_message),
        },
    }
}

fn inline_message_preview(msg: &tl::enums::BotInlineMessage) -> Option<String> {
    match msg {
        tl::enums::BotInlineMessage::Text(t) => Some(t.message.clone()),
        tl::enums::BotInlineMessage::MediaAuto(m) => {
            (!m.message.is_empty()).then(|| m.message.clone())
        }
        tl::enums::BotInlineMessage::MediaWebPage(m) => {
            (!m.message.is_empty()).then(|| m.message.clone())
        }
        _ => None,
    }
}

/// Send a selected inline bot result to `peer_ref`.
pub async fn send_inline_bot_result(
    client: &Client,
    peer_ref: PeerRef,
    query_id: i64,
    result_id: &str,
    reply_to: Option<MessageId>,
    timeout: Option<Duration>,
) -> Result<()> {
    let random_id = crate::session::unix_timestamp() as i64 ^ query_id.rotate_left(13);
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
    run_request(
        timeout,
        "Send inline bot result timed out",
        client.invoke(&tl::functions::messages::SendInlineBotResult {
            silent: false,
            background: false,
            clear_draft: true,
            hide_via: false,
            peer: peer_ref.into(),
            reply_to,
            random_id,
            query_id,
            id: result_id.to_string(),
            schedule_date: None,
            send_as: None,
            quick_reply_shortcut: None,
            allow_paid_stars: None,
        }),
    )
    .await
    .context("Failed to send inline bot result")??;
    Ok(())
}

/// Press an inline keyboard callback button and return the bot's callback answer.
pub async fn get_bot_callback_answer(
    client: &Client,
    peer_ref: PeerRef,
    message_id: MessageId,
    data: Vec<u8>,
    timeout: Option<Duration>,
) -> Result<BotCallbackAnswer> {
    let response = run_request(
        timeout,
        "Bot callback timed out",
        client.invoke(&tl::functions::messages::GetBotCallbackAnswer {
            game: false,
            peer: peer_ref.into(),
            msg_id: message_id.0,
            data: Some(data),
            password: None,
        }),
    )
    .await
    .context("Failed to invoke bot callback")??;

    let tl::enums::messages::BotCallbackAnswer::Answer(ans) = response;
    Ok(BotCallbackAnswer {
        message: ans.message,
        alert: ans.alert,
        url: ans.url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_inline_and_reply_keyboard_markups() {
        let inline = tl::enums::ReplyMarkup::ReplyInlineMarkup(tl::types::ReplyInlineMarkup {
            force_reply: false,
            rows: vec![tl::enums::KeyboardInlineButtonRow::Row(
                tl::types::KeyboardInlineButtonRow {
                    buttons: vec![
                        tl::enums::KeyboardInlineButton::Button(tl::types::KeyboardInlineButton {
                            style: None,
                            text: "Approve".into(),
                            r#type: tl::enums::InlineButtonType::Callback(
                                tl::types::InlineButtonTypeCallback {
                                    requires_password: false,
                                    data: b"ok:1".to_vec(),
                                },
                            ),
                        }),
                        tl::enums::KeyboardInlineButton::Button(tl::types::KeyboardInlineButton {
                            style: None,
                            text: "Docs".into(),
                            r#type: tl::enums::InlineButtonType::Url(
                                tl::types::InlineButtonTypeUrl {
                                    url: "https://example.com".into(),
                                },
                            ),
                        }),
                    ],
                },
            )],
        });
        let converted = convert_reply_markup(&inline);
        match converted {
            ReplyMarkup::Inline { rows } => {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].len(), 2);
                assert_eq!(rows[0][0].label(), "Approve");
                assert_eq!(rows[0][1].label(), "Docs");
            }
            other => panic!("unexpected markup {other:?}"),
        }
    }
}
