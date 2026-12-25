//! Full-bleed Telegram Desktop album collage bubbles, media previews, and
//! video duration/size/play overlays.

use iced::widget::{button, column, container, image, row, space, stack, text};
use iced::{Alignment, Color, ContentFit, Element, Fill, Length, Padding};

use tgx_core::model::{MediaKind, PeerKind};
use tgx_desktop::media::format_size;
use tgx_desktop::media::player::format_media_time;
use tgx_desktop::message_list::{MediaPhase, MediaViewState, MessageBubble};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::views_bubble_ui;
use super::views_community;
use super::views_messages::{align_bubble, bubble_footer, with_floating_share};
use super::views_rich_text::rich_message_body;
use super::{Desktop, Message};

pub(super) const HERO_MEDIA_HEIGHT: f32 = 240.0;
const GRID_MEDIA_HEIGHT: f32 = 120.0;

pub(super) struct AlbumRowOptions {
    pub show_sender: bool,
    pub shimmer_phase: f32,
    pub decode_priority: u64,
    pub show_actions: bool,
}

pub fn album_row<'a>(
    state: &'a Desktop,
    bubbles: &'a [MessageBubble],
    app: &'a App,
    palette: ThemePalette,
    options: AlbumRowOptions,
) -> Element<'a, Message> {
    let AlbumRowOptions {
        show_sender,
        shimmer_phase,
        decode_priority,
        show_actions,
    } = options;
    let Some(first) = bubbles.first() else {
        return space().into();
    };
    let outbound = first.header.outbound;

    let mut grid = column![].spacing(2.0).width(Fill);
    grid = grid.push(album_tile(
        first,
        palette,
        Fill,
        HERO_MEDIA_HEIGHT,
        shimmer_phase,
        decode_priority,
    ));
    let tail = &bubbles[1..];
    let chunk_size = if tail.len() == 3 || tail.len() >= 5 {
        3
    } else {
        2
    };
    for chunk in tail.chunks(chunk_size) {
        let mut r = row![].spacing(2.0).width(Fill);
        for item in chunk {
            r = r.push(album_tile(
                item,
                palette,
                Length::FillPortion(1),
                GRID_MEDIA_HEIGHT,
                shimmer_phase,
                decode_priority,
            ));
        }
        grid = grid.push(r);
    }

    let caption_bubble = album_caption_bubble(bubbles);

    let is_channel = app
        .main
        .chat_list
        .peer(first.peer_id)
        .is_some_and(|peer| peer.kind == PeerKind::Channel);
    let has_reactions = show_actions
        && (!first.reactions.is_empty()
            || app.main.community.is_reaction_picker_open(first.message_id));

    let mut inner = column![].spacing(0.0).width(Fill);
    if !outbound && (show_sender || is_channel) {
        let sender_color = if is_channel {
            style::color(palette.colors.accent)
        } else {
            style::color(first.header.avatar_color)
        };
        inner = inner.push(
            container(
                text(first.header.sender_name.as_str())
                    .size(13)
                    .font(style::font_semibold())
                    .color(sender_color),
            )
            .padding(Padding {
                top: 7.0,
                right: 12.0,
                bottom: 5.0,
                left: 12.0,
            })
            .width(Fill),
        );
    }

    if caption_bubble.is_none() && !has_reactions {
        let ts_pill = views_bubble_ui::floating_media_timestamp(first);
        inner = inner.push(stack![
            grid,
            container(ts_pill)
                .width(Fill)
                .height(Fill)
                .align_right(Fill)
                .align_bottom(Fill)
                .padding(8.0),
        ]);
    } else {
        inner = inner.push(grid);
        let mut bottom = column![].spacing(5.0).width(Fill);
        if let Some(caption_bubble) = caption_bubble {
            bottom = bottom.push(rich_message_body(
                caption_bubble.message_id,
                caption_bubble.peer_id,
                &caption_bubble.rich_text,
                app.main
                    .revealed_spoilers
                    .contains(&caption_bubble.message_id),
                state.selectable_text_content(caption_bubble.peer_id, caption_bubble.message_id),
                palette,
            ));
        }
        let footer_row = row![
            views_community::reaction_chips(first.message_id, &first.reactions, app, palette),
            space().width(Fill),
            bubble_footer(first, app, palette, show_actions, is_channel),
        ]
        .spacing(6.0)
        .align_y(Alignment::Center)
        .width(Fill);
        bottom = bottom.push(footer_row);
        inner = inner.push(
            container(bottom)
                .padding(Padding {
                    top: 6.0,
                    right: 12.0,
                    bottom: 7.0,
                    left: 12.0,
                })
                .width(Fill),
        );
    }

    if show_actions && is_channel {
        if let Some(count) = first.comment_count {
            inner = inner.push(views_bubble_ui::channel_comments_footer(
                first.message_id,
                count,
                palette,
            ));
        }
    }

    let bubble_el: Element<'a, Message> = container(inner)
        .padding(0)
        .width(Length::Fixed(style::MAX_BUBBLE_WIDTH))
        .max_width(style::MAX_BUBBLE_WIDTH)
        .style(move |_| style::bubble(&palette, outbound))
        .into();
    let interactive = if show_actions {
        views_bubble_ui::right_click_anchor(bubble_el, first.message_id)
    } else {
        bubble_el
    };
    let wrapped = if show_actions && !outbound && first.message_id.0 > 0 {
        with_floating_share(interactive, first.message_id, palette)
    } else {
        interactive
    };

    align_bubble(wrapped, first, outbound, show_sender)
}

fn album_caption_bubble(bubbles: &[MessageBubble]) -> Option<&MessageBubble> {
    bubbles.iter().find(|bubble| {
        if bubble.rich_text.is_empty() {
            return false;
        }
        match bubble.rich_text.single_plain_text() {
            Some(text) => !text.is_empty(),
            None => !bubble.rich_text.plain_text().is_empty(),
        }
    })
}

fn album_tile<'a>(
    item: &'a MessageBubble,
    palette: ThemePalette,
    width: Length,
    height: f32,
    shimmer_phase: f32,
    decode_priority: u64,
) -> Element<'a, Message> {
    let media = item.media.as_ref();
    let playable = media.is_some_and(|media| is_video_kind(media.kind));
    let thumbnail = media
        .and_then(|media| media.preview_path())
        .and_then(|path| style::cached_image_handle_prioritized(path, decode_priority));
    let loading = media.is_some_and(super::shimmer::preview_loading);
    let visual: Element<'a, Message> = if let Some(handle) = thumbnail {
        image(handle)
            .width(Fill)
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(0.0)
            .into()
    } else {
        super::shimmer::media_skeleton(
            Fill,
            Length::Fixed(height),
            palette,
            shimmer_phase,
            loading,
            0.0,
        )
    };
    let visual = if playable {
        with_video_overlay(visual, height, media, height >= HERO_MEDIA_HEIGHT)
    } else {
        visual
    };
    let on_press = if playable {
        Message::PlayMedia(item.message_id)
    } else {
        Message::OpenPhotoViewer(item.message_id)
    };
    button(visual)
        .on_press(on_press)
        .padding(0)
        .width(width)
        .style(|_, _| button::Style::default())
        .into()
}

pub(super) fn media_preview<'a>(
    media: &MediaViewState,
    width: Length,
    height: f32,
    palette: ThemePalette,
    on_press: Message,
    shimmer_phase: f32,
    decode_priority: u64,
) -> Option<Element<'a, Message>> {
    if media.kind == MediaKind::Link {
        return None;
    }
    let thumbnail = media
        .preview_path()
        .and_then(|path| style::cached_image_handle_prioritized(path, decode_priority));
    let visual: Element<'a, Message> = if let Some(handle) = thumbnail {
        image(handle)
            .width(width)
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(0.0)
            .into()
    } else if matches!(media.kind, MediaKind::Audio | MediaKind::Voice) {
        return None;
    } else {
        super::shimmer::media_skeleton(
            width,
            Length::Fixed(height),
            palette,
            shimmer_phase,
            super::shimmer::preview_loading(media),
            0.0,
        )
    };
    let preview = if is_video_kind(media.kind) {
        with_video_overlay(visual, height, Some(media), true)
    } else {
        visual
    };
    Some(
        button(preview)
            .on_press(on_press)
            .padding(0)
            .width(Fill)
            .style(|_, _| button::Style::default())
            .into(),
    )
}

pub(super) fn is_video_kind(kind: MediaKind) -> bool {
    matches!(
        kind,
        MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote
    )
}

fn with_video_overlay<'a>(
    visual: Element<'a, Message>,
    height: f32,
    media: Option<&MediaViewState>,
    show_size: bool,
) -> Element<'a, Message> {
    let play_size = if height >= HERO_MEDIA_HEIGHT {
        48.0
    } else {
        34.0
    };
    let play_icon_size = if height >= HERO_MEDIA_HEIGHT {
        20.0
    } else {
        14.0
    };
    let play = container(icon(Icon::Play, play_icon_size, Color::WHITE))
        .center_x(Length::Fixed(play_size))
        .center_y(Length::Fixed(play_size))
        .style(move |_| {
            container::Style::default()
                .background(Color::from_rgba(0.0, 0.0, 0.0, 0.52))
                .border(iced::Border::default().rounded(play_size / 2.0))
        });

    let mut layers: Vec<Element<'a, Message>> = vec![
        visual,
        container(play)
            .width(Fill)
            .height(Length::Fixed(height))
            .center_x(Fill)
            .center_y(Fill)
            .into(),
    ];

    if let Some(media) = media {
        let dur = media.duration.map(|s| format_media_time(s as f64));
        let size = show_size.then(|| format_size(media.size));
        if dur.is_some() || size.is_some() {
            let mut lines = column![].spacing(1.0);
            if let Some(dur) = dur {
                lines = lines.push(
                    text(dur)
                        .size(11)
                        .font(style::font_semibold())
                        .color(Color::WHITE),
                );
            }
            if let Some(size) = size {
                lines = lines.push(
                    text(size)
                        .size(10)
                        .color(Color::from_rgba(1.0, 1.0, 1.0, 0.86)),
                );
            }
            let downloaded = matches!(media.phase, MediaPhase::Downloaded { .. });
            let mut pill_row = row![].spacing(6.0).align_y(Alignment::Center);
            if show_size && !downloaded {
                pill_row = pill_row.push(icon(Icon::Download, 13.0, Color::WHITE));
            }
            pill_row = pill_row.push(lines);
            let badge = container(pill_row)
                .padding(Padding::from([4.0, 8.0]))
                .style(|_| style_ui::media_overlay_badge());
            layers.push(
                container(badge)
                    .width(Fill)
                    .height(Length::Fixed(height))
                    .align_left(Fill)
                    .align_top(Fill)
                    .padding(8.0)
                    .into(),
            );
        }
    }

    stack(layers).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{MessageEntity, MessageId, PeerId, SendState};
    use tgx_desktop::message_list::{render, MessageHeader};

    fn bubble(id: i32, text: &str, entities: &[MessageEntity]) -> MessageBubble {
        MessageBubble {
            message_id: MessageId(id),
            local_id: None,
            peer_id: PeerId(10),
            date: 100,
            header: MessageHeader {
                sender_id: PeerId(10),
                sender_name: "Ada".into(),
                avatar_initials: "A".into(),
                avatar_color: 0,
                avatar_path: None,
                time: "12:00".into(),
                edited: false,
                outbound: false,
            },
            rich_text: render(text, entities),
            media: None,
            reply: None,
            forward: None,
            send_state: SendState::Sent,
            send_error: None,
            reactions: Vec::new(),
            comment_count: None,
            album_id: Some(1),
            album_index: 0,
            album_len: 2,
        }
    }

    #[test]
    fn album_caption_keeps_formatted_rich_text_for_nonempty_bubble() {
        let entities = vec![MessageEntity {
            kind: "hashtag".into(),
            offset: 3,
            length: 5,
            url: None,
            document_id: None,
        }];
        let caption = bubble(2, "标签：#直播录屏", &entities);
        let empty = bubble(1, "", &[]);
        let bubbles = [empty, caption];
        let got = album_caption_bubble(&bubbles).expect("caption bubble");
        assert_eq!(got.message_id, MessageId(2));
        assert!(got.rich_text.spans.iter().any(|span| span.style.hashtag));
    }
}
