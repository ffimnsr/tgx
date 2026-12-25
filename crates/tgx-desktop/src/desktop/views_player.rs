//! In-app audio/video playback UI: inline bubble audio/video cards, docked
//! mini-player bar, and full-screen Media Viewer with RGBA video rendering and
//! progressive streaming playback controls (TD-402 / TD-415).

use iced::widget::{button, column, container, image, row, space, stack, text, Row};
use iced::{Alignment, Border, Color, ContentFit, Element, Fill, Length, Padding};

use tgx_core::model::{MediaKind, MessageId, PeerKind};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::media::format_size;
use tgx_desktop::media::player::{format_media_time, PlaybackSnapshot, PlaybackStatus};
use tgx_desktop::message_list::{MediaPhase, MediaViewState, MessageBubble};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::widgets::video_frame::video_frame;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::views_messages::{align_bubble, bubble_footer, with_floating_share};
use super::{Desktop, Message};

const DOC_BUBBLE_WIDTH: f32 = 340.0;

const MEDIA_CONTROL_INNER_WIDTH: f32 = style::MAX_BUBBLE_WIDTH - 22.0;
const MEDIA_CIRCLE_SIZE: f32 = 38.0;
const MEDIA_ROW_SPACING: f32 = 10.0;
const MEDIA_DOWNLOAD_WIDTH: f32 = 27.0;
const MEDIA_VIEWER_WIDTH: f32 = 58.0;
const MEDIA_TITLE_SAFETY: f32 = 8.0;

fn media_title_budget(has_viewer: bool, has_download: bool) -> f32 {
    let action_width = if has_viewer {
        MEDIA_VIEWER_WIDTH
    } else if has_download {
        MEDIA_DOWNLOAD_WIDTH
    } else {
        0.0
    };
    let trailing_gap = if action_width > 0.0 {
        MEDIA_ROW_SPACING
    } else {
        0.0
    };
    (MEDIA_CONTROL_INNER_WIDTH
        - MEDIA_CIRCLE_SIZE
        - MEDIA_ROW_SPACING
        - action_width
        - trailing_gap
        - MEDIA_TITLE_SAFETY)
        .max(80.0)
}

pub(super) fn media_bubble_width(bubble: &MessageBubble) -> Option<Length> {
    let media = bubble.media.as_ref()?;
    match media.kind {
        MediaKind::Sticker => None,
        MediaKind::Photo | MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote => {
            Some(Length::Fixed(style::MAX_BUBBLE_WIDTH))
        }
        _ => Some(Length::Fixed(DOC_BUBBLE_WIDTH)),
    }
}

/// Render a media card inside a message bubble:
/// - Photos open the Photo Viewer
/// - Audio / Voice render inline playback controls (play/pause, progress, time)
/// - Video / Animation / VideoNote render play button launching the Video Viewer
/// - Documents retain explicit download/save behavior
pub fn album_row<'a>(
    bubbles: &'a [MessageBubble],
    app: &'a App,
    palette: ThemePalette,
    show_sender: bool,
    shimmer_phase: f32,
    decode_priority: u64,
    show_actions: bool,
) -> Element<'a, Message> {
    let Some(first) = bubbles.first() else {
        return space().into();
    };
    let outbound = first.header.outbound;

    let mut grid = column![].spacing(3.0).width(Fill);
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
        let mut r = row![].spacing(3.0).width(Fill);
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

    let caption: Option<std::borrow::Cow<'a, str>> = bubbles.iter().find_map(|b| {
        if b.rich_text.is_empty() {
            return None;
        }
        match b.rich_text.single_plain_text() {
            Some(text) if !text.is_empty() => Some(std::borrow::Cow::Borrowed(text)),
            Some(_) => None,
            None => {
                let text = b.rich_text.plain_text();
                (!text.is_empty()).then_some(std::borrow::Cow::Owned(text))
            }
        }
    });

    let is_channel = app
        .main
        .chat_list
        .peer(first.peer_id)
        .is_some_and(|peer| peer.kind == PeerKind::Channel);
    let mut inner = column![].spacing(6.0).width(Fill);
    if !outbound && (show_sender || is_channel) {
        let sender_color = if is_channel {
            style::color(palette.colors.accent)
        } else {
            style::color(first.header.avatar_color)
        };
        inner = inner.push(
            text(first.header.sender_name.as_str())
                .size(13)
                .font(style::font_semibold())
                .color(sender_color),
        );
    }
    inner = inner.push(grid);
    if let Some(caption) = caption {
        inner = inner.push(text(caption).size(14));
    }
    inner = inner.push(
        container(bubble_footer(first, app, palette, show_actions))
            .width(Fill)
            .align_x(Alignment::End),
    );

    let bubble_el: Element<'a, Message> = container(inner)
        .padding(Padding::from([8.0, 10.0]))
        .width(Length::Fixed(style::MAX_BUBBLE_WIDTH))
        .max_width(style::MAX_BUBBLE_WIDTH)
        .style(move |_| style::bubble(&palette, outbound))
        .into();
    let wrapped = if show_actions && !outbound && first.message_id.0 > 0 {
        with_floating_share(bubble_el, first.message_id, palette)
    } else {
        bubble_el
    };

    align_bubble(wrapped, first, outbound, show_sender)
}

const HERO_MEDIA_HEIGHT: f32 = 240.0;
const GRID_MEDIA_HEIGHT: f32 = 120.0;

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
            .border_radius(8.0)
            .into()
    } else {
        super::shimmer::media_skeleton(
            Fill,
            Length::Fixed(height),
            palette,
            shimmer_phase,
            loading,
            8.0,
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

fn media_preview<'a>(
    media: &MediaViewState,
    width: Length,
    height: f32,
    palette: ThemePalette,
    on_press: Message,
    shimmer_phase: f32,
    decode_priority: u64,
) -> Option<Element<'a, Message>> {
    let thumbnail = media
        .preview_path()
        .and_then(|path| style::cached_image_handle_prioritized(path, decode_priority));
    let visual: Element<'a, Message> = if let Some(handle) = thumbnail {
        image(handle)
            .width(width)
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(8.0)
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
            8.0,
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

fn is_video_kind(kind: MediaKind) -> bool {
    matches!(
        kind,
        MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote
    )
}

/// Download status text and icon button shown near the viewer close button.
pub(super) fn viewer_download_button<'a>(
    message_id: MessageId,
    media_state: Option<&MediaViewState>,
    app: Option<&App>,
    palette: ThemePalette,
) -> (Option<Element<'a, Message>>, Element<'a, Message>) {
    let downloading = media_state.is_some_and(MediaViewState::is_downloading);
    let downloaded =
        media_state.is_some_and(|state| matches!(state.phase, MediaPhase::Downloaded { .. }));
    let status = if downloading {
        let label = match media_state.and_then(MediaViewState::progress) {
            Some(progress) => format!("{:.0}%", progress * 100.0),
            None => app
                .map(|app| app.label(MessageKey::MainMediaDownloading).to_string())
                .unwrap_or_else(|| "Downloading…".to_string()),
        };
        Some(
            text(label)
                .size(12)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.78))
                .into(),
        )
    } else if downloaded {
        let label = app
            .map(|app| app.label(MessageKey::MainMediaDownloaded).to_string())
            .unwrap_or_else(|| "Downloaded".to_string());
        Some(
            text(label)
                .size(12)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.78))
                .into(),
        )
    } else {
        None
    };
    let icon_kind = if downloading {
        Icon::Clock
    } else if downloaded {
        Icon::Check
    } else {
        Icon::Download
    };
    let download_button = button(icon(icon_kind, 18.0, Color::WHITE))
        .on_press(Message::DownloadMedia(message_id))
        .padding(8.0)
        .style(move |_, status| style::rail_button(&palette, false, status))
        .into();
    (status, download_button)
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

pub fn bubble_media_card<'a>(
    state: &'a Desktop,
    bubble: &'a MessageBubble,
    app: &'a App,
    palette: ThemePalette,
    shimmer_phase: f32,
    decode_priority: u64,
) -> Element<'a, Message> {
    let Some(media) = bubble.media.as_ref() else {
        return space().into();
    };
    let peer_id = bubble.peer_id;
    let message_id = bubble.message_id;
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let is_photo = media.kind == MediaKind::Photo;
    let is_audio = matches!(media.kind, MediaKind::Audio | MediaKind::Voice);
    let is_video = matches!(
        media.kind,
        MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote
    );

    if is_audio || is_video {
        let snap = state.player.snapshot();
        let active = state.player.is_active_for(peer_id, message_id);
        let playing = active && snap.status == PlaybackStatus::Playing;
        let buffering = active && snap.status == PlaybackStatus::Buffering;

        let glyph_text = if buffering {
            "…"
        } else if playing {
            "❚❚"
        } else {
            "▶"
        };

        let circle_btn = button(
            container(
                text(glyph_text)
                    .size(14)
                    .font(style::font_bold())
                    .color(Color::WHITE),
            )
            .center_x(Length::Fixed(38.0))
            .center_y(Length::Fixed(38.0))
            .style(move |_| style::avatar_circle(palette.colors.accent, 38.0)),
        )
        .on_press(Message::PlayMedia(message_id))
        .padding(0)
        .style(|_, _| button::Style::default());

        let title = media.file_name.clone().unwrap_or_else(|| {
            let kind = if media.kind == MediaKind::Voice {
                "Voice message"
            } else if is_video {
                "Video"
            } else {
                "Audio"
            };
            format!("{kind} #{}", message_id.0)
        });

        let sub = if active {
            let status_txt = match &snap.status {
                PlaybackStatus::Buffering => {
                    format!("Buffering {:.0}%", snap.buffered_ratio * 100.0)
                }
                PlaybackStatus::Error(err) => format!("Error: {}", style::truncate_line(err, 28)),
                _ => format!(
                    "{} / {}",
                    format_media_time(snap.position_secs),
                    format_media_time(snap.duration_secs)
                ),
            };
            format!("{} · {}", format_size(media.size), status_txt)
        } else {
            let base = format_size(media.size);
            if let Some(progress) = media.progress().filter(|_| media.is_downloading()) {
                format!("{base} · {:.0}%", progress * 100.0)
            } else if media.is_downloading() {
                format!("{base} · {}", app.label(MessageKey::MainMediaDownloading))
            } else if matches!(media.phase, MediaPhase::Downloaded { .. }) {
                format!("{base} · {}", app.label(MessageKey::MainMediaDownloaded))
            } else {
                let kind_label = if is_video {
                    "Stream / Play video"
                } else {
                    "Stream / Play audio"
                };
                format!("{base} · {kind_label}")
            }
        };

        let viewer_visible = is_video && active;
        let download_visible =
            !viewer_visible && !matches!(media.phase, MediaPhase::Downloaded { .. });
        let title_budget = media_title_budget(viewer_visible, download_visible);

        let mut info_col = column![
            text(style::truncate_width(&title, title_budget, 13.0))
                .size(13)
                .font(style::font_medium()),
            text(sub).size(11).color(secondary),
        ]
        .spacing(2.0)
        .width(Fill);

        if active {
            let frac = if snap.duration_secs > 0.0 {
                (snap.position_secs / snap.duration_secs).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            info_col = info_col.push(scrubber_bar(
                frac,
                snap.buffered_ratio,
                accent,
                secondary,
                160.0,
            ));
        }

        let mut controls = row![circle_btn, info_col]
            .spacing(10.0)
            .align_y(Alignment::Center)
            .width(Fill);

        if viewer_visible {
            controls = controls.push(
                button(text("Viewer").size(11).color(accent))
                    .on_press(Message::PlayerOpenViewer)
                    .padding(Padding::from([4.0, 8.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
            );
        } else if download_visible {
            let download_icon = if media.is_downloading() {
                Icon::Clock
            } else {
                Icon::Download
            };
            controls = controls.push(
                button(icon(download_icon, 15.0, secondary))
                    .on_press(Message::DownloadMedia(message_id))
                    .padding(6.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            );
        }

        let mut card = column![].spacing(6.0).width(Fill);
        if let Some(preview) = media_preview(
            media,
            Fill,
            HERO_MEDIA_HEIGHT,
            palette,
            Message::PlayMedia(message_id),
            shimmer_phase,
            decode_priority,
        ) {
            card = card.push(preview);
        }
        return card
            .push(controls.padding(Padding::from([4.0, 0.0])))
            .into();
    }

    let badge_icon = match (&media.phase, is_photo) {
        (MediaPhase::Downloaded { .. }, true) => Icon::Photo,
        (MediaPhase::Downloaded { .. }, false) => Icon::Document,
        (MediaPhase::Downloading { .. }, _) => Icon::Clock,
        _ => Icon::Download,
    };

    let on_click = if is_photo {
        Message::OpenPhotoViewer(message_id)
    } else {
        Message::DownloadMedia(message_id)
    };

    let title = media
        .file_name
        .clone()
        .unwrap_or_else(|| format!("{} #{}", media.kind.label(), message_id.0));

    let badge_hex = if is_photo {
        palette.colors.accent
    } else {
        style_ui::file_badge_color(&title, palette.colors.accent)
    };
    let circle_btn = button(
        container(icon(badge_icon, 19.0, Color::WHITE))
            .center_x(Length::Fixed(42.0))
            .center_y(Length::Fixed(42.0))
            .style(move |_| style::avatar_circle(badge_hex, 42.0)),
    )
    .on_press(on_click.clone())
    .padding(0)
    .style(|_, _| button::Style::default());

    let mut sub = format_size(media.size);
    if let Some(progress) = media.progress() {
        sub.push_str(&format!(" · {:.0}%", progress * 100.0));
    } else {
        let phase_label = match &media.phase {
            MediaPhase::Downloading { .. } => Some(MessageKey::MainMediaDownloading),
            MediaPhase::Downloaded { .. } => Some(MessageKey::MainMediaDownloaded),
            MediaPhase::Failed { .. } => Some(MessageKey::MainMediaFailed),
            MediaPhase::Placeholder | MediaPhase::ThumbnailReady { .. } => None,
        };
        if let Some(key) = phase_label {
            sub.push_str(&format!(" · {}", app.label(key)));
        }
    }

    let mut card = column![].spacing(6.0).width(Fill);
    if let Some(preview) = media_preview(
        media,
        Fill,
        HERO_MEDIA_HEIGHT,
        palette,
        on_click.clone(),
        shimmer_phase,
        decode_priority,
    ) {
        card = card.push(preview);
    }
    let title_budget = if is_photo { 320.0 } else { 244.0 };
    card.push(
        row![
            circle_btn,
            column![
                text(style::truncate_width(&title, title_budget, 13.5))
                    .size(13)
                    .font(style::font_semibold()),
                text(sub).size(12).color(secondary),
            ]
            .spacing(2.0)
            .width(Fill),
        ]
        .spacing(12.0)
        .align_y(Alignment::Center)
        .width(Fill)
        .padding(Padding::from([3.0, 0.0])),
    )
    .into()
}

/// Docked top mini-player bar shown whenever audio or video playback is active.
pub fn mini_player_bar<'a>(
    snapshot: &'a PlaybackSnapshot,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let target = snapshot.target.as_ref()?;
    if snapshot.status == PlaybackStatus::Idle {
        return None;
    }
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);
    let play_label = match snapshot.status {
        PlaybackStatus::Playing => "❚❚",
        PlaybackStatus::Buffering => "…",
        _ => "▶",
    };
    let frac = if snapshot.duration_secs > 0.0 {
        (snapshot.position_secs / snapshot.duration_secs).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let time_label = format!(
        "{} / {}",
        format_media_time(snapshot.position_secs),
        format_media_time(snapshot.duration_secs)
    );
    let mute_label = if snapshot.muted { "Muted" } else { "Vol" };

    let mut bar = row![
        button(
            text(play_label)
                .size(13)
                .font(style::font_bold())
                .color(accent),
        )
        .on_press(Message::PlayerTogglePlayPause)
        .padding(Padding::from([4.0, 8.0]))
        .style(move |_, status| style::icon_button(&palette, status)),
        column![
            text(style::truncate_line(&target.title, 34))
                .size(12)
                .font(style::font_semibold()),
            scrubber_bar(frac, snapshot.buffered_ratio, accent, secondary, 200.0),
        ]
        .spacing(3.0),
        text(time_label).size(11).color(secondary),
        space().width(Fill),
        button(text(mute_label).size(11).color(secondary))
            .on_press(Message::PlayerToggleMute)
            .padding(Padding::from([4.0, 8.0]))
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(8.0)
    .align_y(Alignment::Center)
    .width(Fill);

    if snapshot.has_video {
        bar = bar.push(
            button(text("Open Video").size(11).color(accent))
                .on_press(Message::PlayerOpenViewer)
                .padding(Padding::from([4.0, 8.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }

    bar = bar.push(
        button(icon(Icon::Close, 15.0, secondary))
            .on_press(Message::PlayerStop)
            .padding(4.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    );

    Some(
        container(bar)
            .padding(Padding::from([6.0, 12.0]))
            .width(Fill)
            .style(move |_| style::surface(&palette))
            .into(),
    )
}

/// Full-screen Media Viewer overlay with live RGBA video frames and full
/// audio/video playback controls (play/pause, seek bar, +/-10s, mute, volume).
pub fn media_viewer_overlay<'a>(
    state: &'a Desktop,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    if !state.media_viewer_open {
        return None;
    }
    let snapshot = state.player.snapshot();
    let target = snapshot.target.as_ref()?;
    let viewer_app = state.app();
    let viewer_media_state =
        viewer_app.and_then(|app| app.main.active_media_state(target.message_id));
    let (download_status, download_button) =
        viewer_download_button(target.message_id, viewer_media_state, viewer_app, palette);
    let accent = style::color(palette.colors.accent);
    let play_label = match snapshot.status {
        PlaybackStatus::Playing => "Pause",
        PlaybackStatus::Buffering => "Buffering...",
        _ => "Play",
    };
    let frac = if snapshot.duration_secs > 0.0 {
        (snapshot.position_secs / snapshot.duration_secs).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    let mut top_bar_row = row![
        text(style::truncate_line(&target.title, 48))
            .size(14)
            .font(style::font_semibold())
            .color(Color::WHITE),
        space().width(Fill),
        text(format!("Buffered {:.0}%", snapshot.buffered_ratio * 100.0))
            .size(12)
            .color(Color::from_rgba(1.0, 1.0, 1.0, 0.72)),
    ];
    if let Some(status) = download_status {
        top_bar_row = top_bar_row.push(status);
    }
    top_bar_row = top_bar_row.push(download_button);
    top_bar_row = top_bar_row.push(
        button(icon(Icon::Close, 20.0, Color::WHITE))
            .on_press(Message::PlayerCloseViewer)
            .padding(8.0)
            .style(|_, _| button::Style {
                background: None,
                text_color: Color::WHITE,
                ..Default::default()
            }),
    );
    let top_bar = container(
        top_bar_row
            .spacing(12.0)
            .align_y(Alignment::Center)
            .width(Fill),
    )
    .padding(Padding::from([12.0, 18.0]))
    .width(Fill);

    let viewport: Element<'a, Message> = if let Some((_, handle)) = &state.video_frame_handle {
        container(video_frame(handle.clone()))
            .width(Fill)
            .height(Fill)
            .padding(16.0)
            .into()
    } else {
        let subtitle = match &snapshot.status {
            PlaybackStatus::Error(err) => format!("Playback error: {err}"),
            PlaybackStatus::Buffering => {
                format!(
                    "Streaming media ({:.0}%)...",
                    snapshot.buffered_ratio * 100.0
                )
            }
            _ if snapshot.has_video => "Decoding video frames...".to_string(),
            _ => "Audio playback active".to_string(),
        };
        container(
            column![
                text(target.title.clone())
                    .size(18)
                    .font(style::font_bold())
                    .color(Color::WHITE),
                text(subtitle)
                    .size(13)
                    .color(Color::from_rgba(1.0, 1.0, 1.0, 0.75)),
            ]
            .spacing(8.0)
            .align_x(Alignment::Center),
        )
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .into()
    };

    let vol_pct = if snapshot.muted {
        0
    } else {
        (snapshot.volume * 100.0).round() as u32
    };
    let controls = container(
        column![
            scrubber_bar(
                frac,
                snapshot.buffered_ratio,
                accent,
                Color::from_rgba(1.0, 1.0, 1.0, 0.35),
                520.0
            ),
            row![
                button(text("-10s").size(12).color(Color::WHITE))
                    .on_press(Message::PlayerSeekRelative(-10.0))
                    .padding(Padding::from([6.0, 10.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                button(text(play_label).size(13).font(style::font_semibold()))
                    .on_press(Message::PlayerTogglePlayPause)
                    .padding(Padding::from([7.0, 16.0]))
                    .style(move |_, status| style::primary_button(&palette, status)),
                button(text("+10s").size(12).color(Color::WHITE))
                    .on_press(Message::PlayerSeekRelative(10.0))
                    .padding(Padding::from([6.0, 10.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                text(format!(
                    "{} / {}",
                    format_media_time(snapshot.position_secs),
                    format_media_time(snapshot.duration_secs)
                ))
                .size(12)
                .color(Color::WHITE),
                space().width(Fill),
                button(text("Vol -").size(12))
                    .on_press(Message::PlayerAdjustVolume(-0.15))
                    .padding(Padding::from([5.0, 8.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                button(text(format!("{vol_pct}%")).size(12))
                    .on_press(Message::PlayerToggleMute)
                    .padding(Padding::from([5.0, 10.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                button(text("Vol +").size(12))
                    .on_press(Message::PlayerAdjustVolume(0.15))
                    .padding(Padding::from([5.0, 8.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        ]
        .spacing(10.0)
        .align_x(Alignment::Center)
        .width(Length::Fixed(560.0)),
    )
    .padding(Padding::from([14.0, 18.0]))
    .center_x(Fill)
    .width(Fill);

    // Only the explicit close button dismisses the viewer; empty backdrop
    // clicks must not dismiss it accidentally.
    let backdrop = container(space())
        .width(Fill)
        .height(Fill)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(Color::from_rgb(0.04, 0.05, 0.08))),
            ..Default::default()
        });

    let fg = column![top_bar, viewport, controls]
        .width(Fill)
        .height(Fill);

    Some(stack![backdrop, fg].width(Fill).height(Fill).into())
}

/// Interactive 20-segment seekable scrubber bar showing playback progress and
/// progressive buffered ratio.
fn scrubber_bar<'a>(
    played: f32,
    buffered: f32,
    accent: Color,
    track: Color,
    width: f32,
) -> Element<'a, Message> {
    let segments = 20usize;
    let seg_w = (width / segments as f32).max(4.0);
    let mut bar = Row::new().spacing(1.0).align_y(Alignment::Center);
    for idx in 0..segments {
        let seg_frac = (idx as f32 + 0.5) / segments as f32;
        let target_frac = (idx as f64) / (segments as f64);
        let fill_color = if seg_frac <= played {
            accent
        } else if seg_frac <= buffered {
            Color { a: 0.45, ..accent }
        } else {
            Color { a: 0.25, ..track }
        };
        bar = bar.push(
            button(
                container(space())
                    .width(Length::Fixed(seg_w - 1.0))
                    .height(Length::Fixed(5.0))
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(fill_color)),
                        border: Border {
                            radius: 2.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            )
            .on_press(Message::PlayerSeekFraction(target_frac))
            .padding(Padding::from([3.0, 0.0]))
            .style(|_, _| button::Style::default()),
        );
    }
    bar.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_title_budget_reserves_room_for_trailing_action() {
        let download = media_title_budget(false, true);
        let viewer = media_title_budget(true, false);
        assert!(download < MEDIA_CONTROL_INNER_WIDTH - MEDIA_CIRCLE_SIZE - MEDIA_ROW_SPACING);
        assert!(viewer < download);
        let title = "推特网红长腿御姐【饼干姐姐】黑丝小秘书偷偷勾引老板被内射.mp4";
        let short = style::truncate_width(title, download, 13.0);
        assert!(short.ends_with('…'));
        assert!(style::estimate_text_width(&short, 13.0) <= download + 0.01);
    }
}
