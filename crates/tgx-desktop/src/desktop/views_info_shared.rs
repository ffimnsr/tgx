//! Telegram Desktop Shared Media subpages for the Chat Info Sidebar:
//! 3-column Photos & Videos grids grouped by month with duration overlays,
//! 44px rounded-square Files list, and Shared Links list.

use iced::widget::{button, column, container, image, row, space, stack, text, Column, Row};
use iced::{Alignment, Color, ContentFit, Element, Fill, Length, Padding};

use tgx_core::model::{MediaKind, PeerId};
use tgx_desktop::chat_list::avatar_color;
use tgx_desktop::media::format_size;
use tgx_desktop::media::player::format_media_time;
use tgx_desktop::message_list::{LinkTarget, MediaPhase, MessageBubble, MessageListItem};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::views_community;
use super::{Desktop, InfoTab, Message};

const GRID_COLUMNS: usize = 3;
const GRID_TILE_HEIGHT: f32 = 96.0;
pub(super) const MAX_GRID_ITEMS: usize = 60;
const MAX_LIST_ITEMS: usize = 40;

pub(super) fn matches_grid_kind(kind: MediaKind, videos_only: bool) -> bool {
    if videos_only {
        matches!(
            kind,
            MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote
        )
    } else {
        kind == MediaKind::Photo
    }
}

pub(super) fn subpage_content<'a>(
    state: &'a Desktop,
    app: &'a App,
    peer_id: PeerId,
    tab: InfoTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    match tab {
        InfoTab::Members => views_community::admin_members_tab(app, peer_id, palette),
        InfoTab::Stats => views_community::admin_stats_tab(app, peer_id, palette),
        InfoTab::Media => media_grid_subpage(state, false, palette),
        InfoTab::Videos => media_grid_subpage(state, true, palette),
        InfoTab::Files => files_subpage(state, palette),
        InfoTab::Links => links_subpage(state, palette),
        InfoTab::Overview => space().into(),
    }
}

pub(super) fn subpage_tab_bar<'a>(
    active_tab: InfoTab,
    is_group: bool,
    has_stats: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let mut bar = row![
        tab_button("Photos", InfoTab::Media, active_tab, palette),
        tab_button("Videos", InfoTab::Videos, active_tab, palette),
        tab_button("Files", InfoTab::Files, active_tab, palette),
        tab_button("Links", InfoTab::Links, active_tab, palette),
    ]
    .width(Fill);
    if is_group {
        bar = bar.push(tab_button("Members", InfoTab::Members, active_tab, palette));
    }
    if has_stats {
        bar = bar.push(tab_button("Stats", InfoTab::Stats, active_tab, palette));
    }
    bar.into()
}

fn tab_button<'a>(
    label: &'a str,
    tab: InfoTab,
    active_tab: InfoTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let active = tab == active_tab;
    let label_color = if active {
        style::color(palette.colors.accent)
    } else {
        style::color(palette.colors.text_secondary)
    };
    let bar = container(space())
        .width(Fill)
        .height(Length::Fixed(2.5))
        .style(move |_| {
            container::Style::default().background(if active {
                style::color(palette.colors.accent)
            } else {
                Color::TRANSPARENT
            })
        });

    button(
        column![
            container(
                text(label)
                    .size(12)
                    .font(if active {
                        style::font_semibold()
                    } else {
                        style::font_regular()
                    })
                    .color(label_color),
            )
            .padding(Padding::from([9.0, 2.0]))
            .center_x(Fill)
            .width(Fill),
            bar,
        ]
        .width(Fill),
    )
    .on_press(Message::SelectInfoTab(tab))
    .padding(0)
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}

pub(super) fn iter_bubbles(state: &Desktop) -> Vec<&MessageBubble> {
    let mut out = Vec::new();
    for item in state.message_items().iter().rev() {
        match item {
            MessageListItem::Message(bubble) => out.push(bubble.as_ref()),
            MessageListItem::Album { bubbles, .. } => {
                for bubble in bubbles.iter().rev() {
                    out.push(bubble);
                }
            }
            _ => {}
        }
    }
    out
}

fn month_heading<'a>(label: String, palette: ThemePalette) -> Element<'a, Message> {
    container(
        text(label)
            .size(13)
            .font(style::font_semibold())
            .color(style::color(palette.colors.text_primary)),
    )
    .padding(Padding {
        top: 10.0,
        right: 12.0,
        bottom: 6.0,
        left: 12.0,
    })
    .width(Fill)
    .into()
}

fn media_grid_subpage<'a>(
    state: &'a Desktop,
    videos_only: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let shimmer_phase = state.shimmer_phase();
    let mut groups: Vec<(String, Vec<&MessageBubble>)> = Vec::new();
    let mut total = 0usize;

    for bubble in iter_bubbles(state) {
        let Some(media) = &bubble.media else {
            continue;
        };
        if !matches_grid_kind(media.kind, videos_only) {
            continue;
        }
        let month = style_ui::format_month_heading(bubble.date);
        if groups.last().is_some_and(|(m, _)| m == &month) {
            groups.last_mut().expect("group exists").1.push(bubble);
        } else {
            groups.push((month, vec![bubble]));
        }
        total += 1;
        if total >= MAX_GRID_ITEMS {
            break;
        }
    }

    if total == 0 {
        return empty_subpage(
            if videos_only {
                "No shared videos loaded"
            } else {
                "No shared photos loaded"
            },
            secondary,
        );
    }

    let mut col = Column::new().spacing(4.0).width(Fill);
    for (month, items) in groups {
        col = col.push(month_heading(month, palette));
        let mut grid = Column::new()
            .spacing(3.0)
            .padding(Padding {
                top: 0.0,
                right: 8.0,
                bottom: 8.0,
                left: 8.0,
            })
            .width(Fill);
        for chunk in items.chunks(GRID_COLUMNS) {
            let mut r = Row::new().spacing(3.0).width(Fill);
            for bubble in chunk {
                r = r.push(media_grid_tile(bubble, videos_only, shimmer_phase, palette));
            }
            for _ in chunk.len()..GRID_COLUMNS {
                r = r.push(space().width(Length::FillPortion(1)));
            }
            grid = grid.push(r);
        }
        col = col.push(grid);
    }
    col.into()
}

fn media_grid_tile<'a>(
    bubble: &'a MessageBubble,
    is_video: bool,
    shimmer_phase: f32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let media = bubble.media.as_ref();
    let thumb = media
        .and_then(|m| m.preview_path())
        .and_then(|path| style::cached_image_handle_prioritized(path, 1));
    let loading = media.is_some_and(super::shimmer::preview_loading);

    let base: Element<'a, Message> = if let Some(handle) = thumb {
        image(handle)
            .width(Fill)
            .height(Length::Fixed(GRID_TILE_HEIGHT))
            .content_fit(ContentFit::Cover)
            .border_radius(4.0)
            .into()
    } else if loading {
        super::shimmer::media_skeleton(
            Fill,
            Length::Fixed(GRID_TILE_HEIGHT),
            palette,
            shimmer_phase,
            true,
            4.0,
        )
    } else {
        container(icon(
            if is_video { Icon::Video } else { Icon::Photo },
            22.0,
            style::color(palette.colors.text_secondary),
        ))
        .width(Fill)
        .height(Length::Fixed(GRID_TILE_HEIGHT))
        .center_x(Fill)
        .center_y(Fill)
        .style(move |_| {
            container::Style::default()
                .background(style::color(palette.colors.surface_alt))
                .border(iced::Border::default().rounded(4.0))
        })
        .into()
    };

    let tile: Element<'a, Message> = if is_video {
        let label = media
            .and_then(|m| m.duration)
            .map(|secs| format_media_time(secs as f64))
            .unwrap_or_else(|| format_size(media.and_then(|m| m.size)));
        let badge = container(
            row![
                icon(Icon::Play, 10.0, Color::WHITE),
                text(label)
                    .size(10)
                    .font(style::font_medium())
                    .color(Color::WHITE),
            ]
            .spacing(3.0)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([2.0, 5.0]))
        .style(|_| style_ui::media_overlay_badge());
        stack![
            base,
            container(badge)
                .width(Fill)
                .height(Length::Fixed(GRID_TILE_HEIGHT))
                .align_left(Fill)
                .align_bottom(Fill)
                .padding(4.0),
        ]
        .into()
    } else {
        base
    };

    let action = if is_video {
        Message::PlayMedia(bubble.message_id)
    } else {
        Message::OpenPhotoViewer(bubble.message_id)
    };
    button(tile)
        .on_press(action)
        .padding(0)
        .width(Length::FillPortion(1))
        .style(|_, _| button::Style::default())
        .into()
}

fn files_subpage<'a>(state: &'a Desktop, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let mut col = Column::new().spacing(2.0).width(Fill);
    let mut last_month: Option<String> = None;
    let mut count = 0usize;

    for bubble in iter_bubbles(state) {
        let Some(media) = &bubble.media else {
            continue;
        };
        if matches!(
            media.kind,
            MediaKind::Link
                | MediaKind::Photo
                | MediaKind::Video
                | MediaKind::Animation
                | MediaKind::Sticker
        ) {
            continue;
        }
        let month = style_ui::format_month_heading(bubble.date);
        if last_month.as_deref() != Some(&month) {
            col = col.push(month_heading(month.clone(), palette));
            last_month = Some(month);
        }
        let name = media
            .file_name
            .clone()
            .unwrap_or_else(|| format!("File #{}", bubble.message_id.0));
        let badge_hex = style_ui::file_badge_color(&name, palette.colors.accent);
        let badge_icon = match &media.phase {
            MediaPhase::Downloaded { .. } => Icon::Document,
            MediaPhase::Downloading { .. } => Icon::Clock,
            _ => Icon::Download,
        };
        let badge = container(icon(badge_icon, 20.0, Color::WHITE))
            .center_x(Length::Fixed(44.0))
            .center_y(Length::Fixed(44.0))
            .style(move |_| style_ui::info_square_badge(badge_hex, 8.0));

        let size_str = if let Some(progress) = media.progress().filter(|_| media.is_downloading()) {
            format!("{} · {:.0}%", format_size(media.size), progress * 100.0)
        } else {
            format_size(media.size)
        };
        let ts = style_ui::format_file_timestamp(bubble.date);

        col = col.push(
            button(
                row![
                    badge,
                    column![
                        text(style::truncate_width(&name, 220.0, 13.5))
                            .size(13)
                            .font(style::font_semibold())
                            .color(primary),
                        text(size_str).size(12).color(secondary),
                        text(ts).size(11).color(secondary),
                    ]
                    .spacing(1.0)
                    .width(Fill),
                ]
                .spacing(12.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::DownloadMedia(bubble.message_id))
            .padding(Padding::from([6.0, 14.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
        count += 1;
        if count >= MAX_LIST_ITEMS {
            break;
        }
    }

    if count == 0 {
        return empty_subpage("No shared files loaded", secondary);
    }
    col.into()
}

fn links_subpage<'a>(state: &'a Desktop, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let mut col = Column::new().spacing(2.0).width(Fill);
    let mut last_month: Option<String> = None;
    let mut count = 0usize;

    for bubble in iter_bubbles(state) {
        for (label, url) in bubble.rich_text.url_links() {
            let month = style_ui::format_month_heading(bubble.date);
            if last_month.as_deref() != Some(&month) {
                col = col.push(month_heading(month.clone(), palette));
                last_month = Some(month);
            }
            let initial = link_host_initial(&url);
            let badge_hex = avatar_color(tgx_core::model::PeerId(
                url.bytes()
                    .fold(17_i64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as i64)),
            ));
            let badge = container(
                text(initial)
                    .size(18)
                    .font(style::font_bold())
                    .color(Color::WHITE),
            )
            .center_x(Length::Fixed(42.0))
            .center_y(Length::Fixed(42.0))
            .style(move |_| style_ui::info_square_badge(badge_hex, 8.0));

            let mut info = column![text(style::truncate_width(&label, 224.0, 13.0))
                .size(13)
                .font(style::font_semibold())
                .color(primary)];
            info = info.push(
                text(style::truncate_width(&url, 224.0, 11.5))
                    .size(11)
                    .color(accent),
            );
            info = info.push(
                text(style_ui::format_file_timestamp(bubble.date))
                    .size(11)
                    .color(secondary),
            );

            col = col.push(
                button(
                    row![badge, info.spacing(1.5).width(Fill)]
                        .spacing(12.0)
                        .align_y(Alignment::Center)
                        .width(Fill),
                )
                .on_press(Message::OpenLinkTarget(LinkTarget::Url(url)))
                .padding(Padding::from([7.0, 14.0]))
                .width(Fill)
                .style(move |_, status| style::list_item_button(&palette, false, status)),
            );
            count += 1;
            if count >= MAX_LIST_ITEMS {
                break;
            }
        }
        if count >= MAX_LIST_ITEMS {
            break;
        }
    }

    if count == 0 {
        return empty_subpage("No shared links loaded", secondary);
    }
    col.into()
}

fn link_host_initial(url: &str) -> String {
    let trimmed = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.");
    trimmed
        .chars()
        .find(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "L".to_string())
}

fn empty_subpage<'a>(label: &'a str, color: Color) -> Element<'a, Message> {
    container(text(label).size(13).color(color))
        .padding(28.0)
        .width(Fill)
        .center_x(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::link_host_initial;

    #[test]
    fn extracts_uppercase_domain_initial_for_link_badges() {
        assert_eq!(link_host_initial("https://t.me/bts1024"), "T");
        assert_eq!(link_host_initial("http://www.example.com/a"), "E");
        assert_eq!(link_host_initial("///"), "L");
    }
}
