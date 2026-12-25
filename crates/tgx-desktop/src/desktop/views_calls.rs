//! One-to-one call modal and group-call control panel (TD-405).

use iced::widget::{button, column, container, mouse_area, row, space, stack, text, Column};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_core::model::{CallMediaKind, PeerId};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::{Desktop, Message};

pub fn call_overlay<'a>(
    _state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let calls = &app.main.calls.one_to_one;
    let Some(session) = calls.session.as_ref() else {
        let error = calls.error.as_deref()?;
        let primary = style::color(palette.colors.text_primary);
        let danger = style::color(palette.colors.status_error);
        let card = column![
            text("Call failed")
                .size(17)
                .font(style::font_semibold())
                .color(primary),
            text(error).size(13).color(danger),
            button(text("Dismiss").size(13).color(Color::WHITE))
                .on_press(Message::DismissCall)
                .padding(Padding::from([9.0, 18.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .spacing(12.0)
        .align_x(Alignment::Center)
        .width(Fill);
        let modal = container(card)
            .width(Length::Fixed(420.0))
            .padding(24.0)
            .style(move |_| style::modal_card(&palette));
        let backdrop = mouse_area(
            container(space())
                .width(Fill)
                .height(Fill)
                .style(move |_| style::scrim(&palette)),
        );
        return Some(
            stack![
                backdrop,
                container(modal)
                    .width(Fill)
                    .height(Fill)
                    .center_x(Fill)
                    .center_y(Fill)
                    .padding(24.0),
            ]
            .width(Fill)
            .height(Fill)
            .into(),
        );
    };
    if session.is_terminal() && calls.error.is_none() {
        return None;
    }
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let danger = style::color(palette.colors.status_error);

    let peer_name = app
        .main
        .chat_list
        .peer(session.peer_id)
        .map(|peer| peer.display_name.clone())
        .or_else(|| {
            (app.main.chat_pane.peer_id == Some(session.peer_id)
                && !app.main.header.title.is_empty())
            .then(|| app.main.header.title.clone())
        })
        .unwrap_or_else(|| format!("User {}", session.peer_id.0));
    let initials = tgx_desktop::chat_list::avatar_initials(&peer_name);
    let avatar_color = tgx_desktop::chat_list::avatar_color(session.peer_id);
    let avatar_path = app
        .main
        .chat_list
        .peer(session.peer_id)
        .and_then(|peer| peer.avatar_ref.as_deref());
    let avatar = style::avatar_widget(avatar_path, initials, avatar_color, 72.0, 22);

    let media = if session.kind == CallMediaKind::Video {
        "Video call"
    } else {
        "Voice call"
    };

    let mut card = column![
        avatar,
        text(peer_name)
            .size(18)
            .font(style::font_semibold())
            .color(primary),
        text(media).size(12).color(secondary),
        text(calls.status_label())
            .size(14)
            .font(style::font_medium())
            .color(if session.is_active() {
                accent
            } else {
                secondary
            }),
    ]
    .spacing(6.0)
    .align_x(Alignment::Center)
    .width(Fill);

    if let Some(error) = calls.error.as_deref() {
        card = card.push(text(error).size(12).color(danger));
    }

    let controls: Element<'a, Message> = if calls.is_incoming() {
        row![
            button(
                row![
                    icon(Icon::PhoneOff, 18.0, Color::WHITE),
                    text("Decline").size(13).color(Color::WHITE),
                ]
                .spacing(6.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::DeclineCall(session.id))
            .padding(Padding::from([10.0, 18.0]))
            .style(move |_, status| style::danger_button(&palette, status)),
            button(
                row![
                    icon(Icon::Phone, 18.0, Color::WHITE),
                    text("Accept").size(13).color(Color::WHITE),
                ]
                .spacing(6.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::AcceptCall(session.id))
            .padding(Padding::from([10.0, 18.0]))
            .style(move |_, status| style::primary_button(&palette, status)),
        ]
        .spacing(12.0)
        .align_y(Alignment::Center)
        .width(Fill)
        .into()
    } else if calls.is_open() {
        let mute_tint = if calls.muted { accent } else { secondary };
        let video_tint = if calls.video_enabled {
            accent
        } else {
            secondary
        };
        let screen_tint = if calls.screen_sharing {
            accent
        } else {
            secondary
        };
        let mute_label = if calls.muted { "Unmute" } else { "Mute" };
        let video_label = if calls.video_enabled {
            "Camera off"
        } else {
            "Camera"
        };
        let screen_label = if calls.screen_sharing {
            "Stop share"
        } else {
            "Share screen"
        };
        column![
            row![
                call_toggle(
                    Icon::Mute,
                    mute_label,
                    mute_tint,
                    Message::ToggleCallMute,
                    palette,
                ),
                call_toggle(
                    Icon::Video,
                    video_label,
                    video_tint,
                    Message::ToggleCallVideo,
                    palette,
                ),
                call_toggle(
                    Icon::ScreenShare,
                    screen_label,
                    screen_tint,
                    Message::ToggleCallScreenShare,
                    palette,
                ),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center),
            button(
                row![
                    icon(Icon::PhoneOff, 18.0, Color::WHITE),
                    text("End call").size(13).color(Color::WHITE),
                ]
                .spacing(6.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::EndCall(session.id))
            .padding(Padding::from([10.0, 22.0]))
            .style(move |_, status| style::danger_button(&palette, status)),
        ]
        .spacing(12.0)
        .align_x(Alignment::Center)
        .width(Fill)
        .into()
    } else {
        button(
            row![
                icon(Icon::Close, 16.0, Color::WHITE),
                text("Dismiss").size(13).color(Color::WHITE),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::DismissCall)
        .padding(Padding::from([9.0, 18.0]))
        .style(move |_, status| style::secondary_button(&palette, status))
        .into()
    };

    card = card.push(controls);

    let modal = container(card)
        .width(Length::Fixed(420.0))
        .padding(24.0)
        .style(move |_| style::modal_card(&palette));

    let backdrop = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| style::scrim(&palette)),
    );
    Some(
        stack![
            backdrop,
            container(modal)
                .width(Fill)
                .height(Fill)
                .center_x(Fill)
                .center_y(Fill)
                .padding(24.0),
        ]
        .width(Fill)
        .height(Fill)
        .into(),
    )
}

fn call_toggle<'a>(
    glyph: Icon,
    label: &'a str,
    tint: Color,
    message: Message,
    palette: ThemePalette,
) -> Element<'a, Message> {
    button(
        column![icon(glyph, 18.0, tint), text(label).size(11).color(tint)]
            .spacing(4.0)
            .align_x(Alignment::Center),
    )
    .on_press(message)
    .padding(Padding::from([8.0, 10.0]))
    .style(move |_, status| style::secondary_button(&palette, status))
    .into()
}

/// Group-call strip rendered at the top of a group/supergroup chat.
pub fn group_call_panel<'a>(
    app: &'a App,
    peer_id: PeerId,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let calls = &app.main.calls;
    let room = calls.room(peer_id);
    if room.is_none() && !calls.no_call.contains(&peer_id) {
        return None;
    }
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let danger = style::color(palette.colors.status_error);

    let room =
        room.filter(|room| room.joined || room.loading || room.is_active() || room.error.is_some());
    let Some(room) = room else {
        let bar = row![
            icon(Icon::Phone, 18.0, secondary),
            text("No active voice chat")
                .size(13)
                .font(style::font_medium())
                .color(primary),
            space().width(Fill),
            button(text("Start voice chat").size(12).color(Color::WHITE))
                .on_press(Message::StartGroupCall(peer_id))
                .padding(Padding::from([7.0, 14.0]))
                .style(move |_, status| style::primary_button(&palette, status)),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center);
        return Some(
            container(bar)
                .padding(Padding::from([8.0, 14.0]))
                .width(Fill)
                .style(move |_| style::surface(&palette))
                .into(),
        );
    };

    let expanded = calls.expanded_group == Some(peer_id);
    let title = room.title();
    let count = room.participants_count();
    let count_label = if count == 1 {
        "1 participant".to_string()
    } else {
        format!("{count} participants")
    };

    let mut header = row![
        icon(
            Icon::Phone,
            18.0,
            if room.joined { accent } else { secondary },
        ),
        column![
            text(style::truncate_line(&title, 32))
                .size(13)
                .font(style::font_semibold())
                .color(primary),
            text(count_label).size(11).color(secondary),
        ]
        .spacing(1.0),
    ]
    .spacing(10.0)
    .align_y(Alignment::Center);

    header = header.push(space().width(Fill));

    if let Some(error) = room.error.as_deref() {
        header = header.push(text(style::truncate_line(error, 32)).size(11).color(danger));
    }

    if room.joined {
        let mute_tint = if room.muted { danger } else { secondary };
        let video_tint = if room.video_enabled {
            accent
        } else {
            secondary
        };
        let screen_tint = if room.screen_sharing {
            accent
        } else {
            secondary
        };
        header = header.push(
            button(icon(
                if room.muted { Icon::Mute } else { Icon::Mic },
                17.0,
                mute_tint,
            ))
            .on_press(Message::ToggleGroupCallMute(peer_id))
            .padding(7.0)
            .style(move |_, status| style::icon_button(&palette, status)),
        );
        if room.can_start_video() {
            header = header.push(
                button(icon(Icon::Video, 17.0, video_tint))
                    .on_press(Message::ToggleGroupCallVideo(peer_id))
                    .padding(7.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            );
        }
        header = header.push(
            button(icon(Icon::ScreenShare, 17.0, screen_tint))
                .on_press(Message::ToggleGroupCallScreenShare(peer_id))
                .padding(7.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        );
        header = header.push(
            button(icon(
                if expanded {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                17.0,
                secondary,
            ))
            .on_press(Message::ToggleGroupCallExpanded(peer_id))
            .padding(7.0)
            .style(move |_, status| style::icon_button(&palette, status)),
        );
        header = header.push(
            button(text("Leave").size(12).color(primary))
                .on_press(Message::LeaveGroupCall(peer_id))
                .padding(Padding::from([6.0, 12.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
        if room.info.as_ref().is_some_and(|info| info.creator) {
            header = header.push(
                button(text("End").size(12).color(Color::WHITE))
                    .on_press(Message::EndGroupCall(peer_id))
                    .padding(Padding::from([6.0, 12.0]))
                    .style(move |_, status| style::danger_button(&palette, status)),
            );
        }
    } else if room.loading {
        header = header.push(text("Loading...").size(12).color(secondary));
    } else if room.is_active() {
        header = header.push(
            button(text("Join").size(12).color(Color::WHITE))
                .on_press(Message::JoinGroupCall {
                    peer_id,
                    muted: room.join_muted(),
                })
                .padding(Padding::from([6.0, 14.0]))
                .style(move |_, status| style::primary_button(&palette, status)),
        );
        if room.join_muted() {
            header = header.push(
                button(text("Join unmuted").size(12).color(primary))
                    .on_press(Message::JoinGroupCall {
                        peer_id,
                        muted: false,
                    })
                    .padding(Padding::from([6.0, 12.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
            );
        }
        if room.info.as_ref().is_some_and(|info| info.creator) {
            header = header.push(
                button(text("End").size(12).color(Color::WHITE))
                    .on_press(Message::EndGroupCall(peer_id))
                    .padding(Padding::from([6.0, 12.0]))
                    .style(move |_, status| style::danger_button(&palette, status)),
            );
        }
    }

    let mut body = Column::new().spacing(6.0).width(Fill).push(header);

    if room.joined && room.can_change_join_muted() {
        let label = if room.join_muted() {
            "New joiners muted"
        } else {
            "New joiners unmuted"
        };
        body = body.push(
            row![
                text(label).size(11).color(secondary),
                button(text("Toggle").size(11).color(primary))
                    .on_press(Message::ToggleGroupJoinMuted(peer_id))
                    .padding(Padding::from([4.0, 8.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center),
        );
    }

    if room.joined && expanded {
        let mut list = Column::new().spacing(4.0).width(Fill);
        if room.participants.is_empty() {
            list = list.push(
                text("Participants will appear here.")
                    .size(11)
                    .color(secondary),
            );
        }
        for participant in &room.participants {
            if participant.left {
                continue;
            }
            let name = app
                .main
                .chat_list
                .peer(participant.peer_id)
                .map(|peer| peer.display_name.clone())
                .unwrap_or_else(|| format!("User {}", participant.peer_id.0));
            let volume = participant.volume.unwrap_or(100);
            let mut labels = name;
            if participant.self_participant {
                labels.push_str(" (you)");
            }
            if participant.screen_sharing {
                labels.push_str(" · sharing");
            }
            if participant.video_joined {
                labels.push_str(" · video");
            }
            let mute_label = if participant.muted { "Unmute" } else { "Mute" };
            list = list.push(
                row![
                    text(style::truncate_line(&labels, 28))
                        .size(12)
                        .color(primary)
                        .width(Fill),
                    text(format!("{volume}%")).size(11).color(secondary),
                    button(text("-").size(12).color(primary))
                        .on_press(Message::AdjustGroupCallParticipantVolume {
                            peer_id,
                            member_id: participant.peer_id,
                            delta: -10,
                        })
                        .padding(Padding::from([2.0, 7.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                    button(text("+").size(12).color(primary))
                        .on_press(Message::AdjustGroupCallParticipantVolume {
                            peer_id,
                            member_id: participant.peer_id,
                            delta: 10,
                        })
                        .padding(Padding::from([2.0, 7.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                    button(text(mute_label).size(11).color(primary))
                        .on_press(Message::SetGroupCallParticipantMuted {
                            peer_id,
                            member_id: participant.peer_id,
                            muted: !participant.muted,
                        })
                        .padding(Padding::from([3.0, 8.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                ]
                .spacing(6.0)
                .align_y(Alignment::Center),
            );
        }
        body = body.push(container(list).padding(Padding::from([4.0, 0.0])));
    }

    Some(
        container(body)
            .padding(Padding::from([8.0, 14.0]))
            .width(Fill)
            .style(move |_| style::surface(&palette))
            .into(),
    )
}
