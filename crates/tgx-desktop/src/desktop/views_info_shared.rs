//! Telegram Desktop Shared Media subpages for the Chat Info Sidebar:
//! 3-column Photos & Videos grids grouped by month, Files list, and Shared
//! Links list rendered from paged server results with viewport windowing.

use iced::widget::{button, column, container, image, row, space, stack, text, Column, Row};
use iced::{Alignment, Color, ContentFit, Element, Fill, Length, Padding};

use tgx_core::model::{Message as CoreMessage, PeerId, SharedMediaFilter};
use tgx_desktop::chat_list::avatar_color;
use tgx_desktop::media::format_size;
use tgx_desktop::media::player::format_media_time;
use tgx_desktop::message_list::{
    render as render_rich_text, LinkTarget, MediaPhase, MediaViewState,
};
use tgx_desktop::shared_media_pages::SharedMediaTabState;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::shared_media_layout::{
    build_layout, fallback_viewport_height, SharedMediaRowKind, FILE_ROW_HEIGHT, GRID_COLUMNS,
    GRID_HORIZONTAL_PADDING, GRID_ROW_GAP, GRID_ROW_HEIGHT, GRID_TILE_HEIGHT, LINK_ROW_HEIGHT,
    MONTH_HEADING_HEIGHT, RENDER_OVERSCAN_ROWS,
};
use super::style;
use super::style_ui;
use super::views_community;
use super::{Desktop, InfoTab, Message};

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
        InfoTab::Media => {
            media_grid_subpage(state, app, peer_id, SharedMediaFilter::Photos, tab, palette)
        }
        InfoTab::Videos => {
            media_grid_subpage(state, app, peer_id, SharedMediaFilter::Videos, tab, palette)
        }
        InfoTab::Files => {
            files_subpage(state, app, peer_id, SharedMediaFilter::Files, tab, palette)
        }
        InfoTab::Links => {
            links_subpage(state, app, peer_id, SharedMediaFilter::Links, tab, palette)
        }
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

fn month_heading<'a>(label: String, palette: ThemePalette) -> Element<'a, Message> {
    container(
        text(label)
            .size(13)
            .font(style::font_semibold())
            .color(style::color(palette.colors.text_primary)),
    )
    .height(Length::Fixed(MONTH_HEADING_HEIGHT))
    .padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 0.0,
        left: 12.0,
    })
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}

fn empty_subpage<'a>(label: &'a str, color: Color) -> Element<'a, Message> {
    container(text(label).size(13).color(color))
        .padding(28.0)
        .width(Fill)
        .center_x(Fill)
        .into()
}

fn error_subpage<'a>(
    label: &'a str,
    retry_tab: InfoTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    container(
        column![
            text(label).size(13).color(secondary),
            button(text("Retry").size(13).color(Color::WHITE))
                .on_press(Message::SelectInfoTab(retry_tab))
                .padding(Padding::from([6.0, 14.0]))
                .style(move |_, status| style::primary_button(&palette, status)),
        ]
        .spacing(10.0)
        .align_x(Alignment::Center),
    )
    .padding(28.0)
    .width(Fill)
    .center_x(Fill)
    .into()
}

fn load_footer<'a>(
    tab_state: &SharedMediaTabState,
    retry_tab: InfoTab,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    if tab_state.loading && tab_state.loaded_once {
        Some(
            container(
                text("Loading more…")
                    .size(12)
                    .color(style::color(palette.colors.text_secondary)),
            )
            .padding(Padding::from([12.0, 14.0]))
            .width(Fill)
            .center_x(Fill)
            .into(),
        )
    } else if tab_state.error && tab_state.loaded_once {
        Some(
            button(
                container(
                    text("Couldn't load more — Retry")
                        .size(12)
                        .color(style::color(palette.colors.accent)),
                )
                .width(Fill)
                .center_x(Fill),
            )
            .on_press(Message::SelectInfoTab(retry_tab))
            .padding(Padding::from([12.0, 14.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status))
            .into(),
        )
    } else {
        None
    }
}

fn media_grid_subpage<'a>(
    state: &'a Desktop,
    app: &'a App,
    peer_id: PeerId,
    filter: SharedMediaFilter,
    retry_tab: InfoTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let Some(tab_state) = app.main.shared_media.pages.tab_for(peer_id, filter) else {
        return empty_subpage("Loading…", secondary);
    };
    let empty_label = if filter == SharedMediaFilter::Videos {
        "No shared videos loaded"
    } else {
        "No shared photos loaded"
    };
    let layout = build_layout(&tab_state.messages, filter);
    if layout.rows.is_empty() {
        return if tab_state.loading {
            empty_subpage("Loading shared media…", secondary)
        } else if tab_state.error {
            error_subpage("Couldn't load shared media", retry_tab, palette)
        } else if tab_state.loaded_once {
            empty_subpage(empty_label, secondary)
        } else {
            empty_subpage("Loading…", secondary)
        };
    }

    let shimmer_phase = state.shimmer_phase();
    let fallback_viewport = fallback_viewport_height(state.window_height);
    let viewport_height = app
        .main
        .shared_media
        .pages
        .effective_viewport_height(fallback_viewport);
    let range = layout.visible_range(
        app.main.shared_media.pages.scroll_offset,
        viewport_height,
        RENDER_OVERSCAN_ROWS,
    );
    let top_height = layout.height_before(range.start);
    let bottom_height = layout.total_height - layout.height_before(range.end);
    let videos_only = filter == SharedMediaFilter::Videos;

    let mut col = Column::new().spacing(0.0).width(Fill);
    if top_height > 0.0 {
        col = col.push(space().height(Length::Fixed(top_height)));
    }
    for row in &layout.rows[range] {
        match &row.kind {
            SharedMediaRowKind::Heading(label) => {
                col = col.push(month_heading(label.clone(), palette));
            }
            SharedMediaRowKind::Grid(indices) => {
                let mut r = Row::new()
                    .spacing(3.0)
                    .align_y(Alignment::Start)
                    .height(Length::Fixed(GRID_TILE_HEIGHT))
                    .width(Fill);
                for slot in 0..GRID_COLUMNS {
                    if let Some(index) = indices.get(slot).copied() {
                        if let Some(message) = tab_state.messages.get(index) {
                            let media_state = tab_state.media.get(message.id);
                            r = r.push(media_grid_tile(
                                message,
                                media_state,
                                videos_only,
                                shimmer_phase,
                                palette,
                            ));
                        } else {
                            r = r.push(space().width(Length::FillPortion(1)));
                        }
                    } else {
                        r = r.push(space().width(Length::FillPortion(1)));
                    }
                }
                col = col.push(
                    container(r)
                        .padding(Padding {
                            top: 0.0,
                            right: GRID_HORIZONTAL_PADDING,
                            bottom: GRID_ROW_GAP,
                            left: GRID_HORIZONTAL_PADDING,
                        })
                        .height(Length::Fixed(GRID_ROW_HEIGHT))
                        .width(Fill),
                );
            }
            SharedMediaRowKind::File(_) | SharedMediaRowKind::Link { .. } => {}
        }
    }
    if bottom_height > 0.0 {
        col = col.push(space().height(Length::Fixed(bottom_height)));
    }
    if let Some(footer) = load_footer(tab_state, retry_tab, palette) {
        col = col.push(footer);
    }
    col.into()
}

fn media_grid_tile<'a>(
    message: &'a CoreMessage,
    media_state: Option<&'a MediaViewState>,
    is_video: bool,
    shimmer_phase: f32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let media = message.media.as_ref();
    let thumb = media_state
        .and_then(|state| state.preview_path())
        .and_then(|path| style::cached_image_handle_prioritized(path, 1));
    let loading = media_state.is_some_and(super::shimmer::preview_loading);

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
        Message::PlayMedia(message.id)
    } else {
        Message::OpenPhotoViewer(message.id)
    };
    button(tile)
        .on_press(action)
        .padding(0)
        .width(Length::FillPortion(1))
        .height(Length::Fixed(GRID_TILE_HEIGHT))
        .style(|_, _| button::Style::default())
        .into()
}

fn files_subpage<'a>(
    state: &'a Desktop,
    app: &'a App,
    peer_id: PeerId,
    filter: SharedMediaFilter,
    retry_tab: InfoTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let Some(tab_state) = app.main.shared_media.pages.tab_for(peer_id, filter) else {
        return empty_subpage("Loading…", secondary);
    };
    let layout = build_layout(&tab_state.messages, filter);
    if layout.rows.is_empty() {
        return if tab_state.loading {
            empty_subpage("Loading shared files…", secondary)
        } else if tab_state.error {
            error_subpage("Couldn't load shared files", retry_tab, palette)
        } else if tab_state.loaded_once {
            empty_subpage("No shared files loaded", secondary)
        } else {
            empty_subpage("Loading…", secondary)
        };
    }

    let fallback_viewport = fallback_viewport_height(state.window_height);
    let viewport_height = app
        .main
        .shared_media
        .pages
        .effective_viewport_height(fallback_viewport);
    let range = layout.visible_range(
        app.main.shared_media.pages.scroll_offset,
        viewport_height,
        RENDER_OVERSCAN_ROWS,
    );
    let top_height = layout.height_before(range.start);
    let bottom_height = layout.total_height - layout.height_before(range.end);

    let mut col = Column::new().spacing(0.0).width(Fill);
    if top_height > 0.0 {
        col = col.push(space().height(Length::Fixed(top_height)));
    }
    for row in &layout.rows[range] {
        match &row.kind {
            SharedMediaRowKind::Heading(label) => {
                col = col.push(month_heading(label.clone(), palette));
            }
            SharedMediaRowKind::File(index) => {
                if let Some(message) = tab_state.messages.get(*index) {
                    col = col.push(file_row(message, tab_state, primary, secondary, palette));
                }
            }
            SharedMediaRowKind::Grid(_) | SharedMediaRowKind::Link { .. } => {}
        }
    }
    if bottom_height > 0.0 {
        col = col.push(space().height(Length::Fixed(bottom_height)));
    }
    if let Some(footer) = load_footer(tab_state, retry_tab, palette) {
        col = col.push(footer);
    }
    col.into()
}

fn file_row<'a>(
    message: &'a CoreMessage,
    tab_state: &'a SharedMediaTabState,
    primary: Color,
    secondary: Color,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let Some(media) = message.media.as_ref() else {
        return space().into();
    };
    let name = media
        .file_name
        .clone()
        .unwrap_or_else(|| format!("File #{}", message.id.0));
    let badge_hex = style_ui::file_badge_color(&name, palette.colors.accent);
    let phase = tab_state.media.get(message.id).map(|state| &state.phase);
    let badge_icon = match phase {
        Some(MediaPhase::Downloaded { .. }) => Icon::Document,
        Some(MediaPhase::Downloading { .. }) => Icon::Clock,
        _ => Icon::Download,
    };
    let badge = container(icon(badge_icon, 20.0, Color::WHITE))
        .center_x(Length::Fixed(44.0))
        .center_y(Length::Fixed(44.0))
        .style(move |_| style_ui::info_square_badge(badge_hex, 8.0));

    let size_str = if let Some(progress) = tab_state
        .media
        .get(message.id)
        .and_then(|state| state.progress())
        .filter(|_| {
            tab_state
                .media
                .get(message.id)
                .is_some_and(|state| state.is_downloading())
        }) {
        format!("{} · {:.0}%", format_size(media.size), progress * 100.0)
    } else {
        format_size(media.size)
    };
    let ts = style_ui::format_file_timestamp(message.date);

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
    .on_press(Message::DownloadMedia(message.id))
    .padding(Padding::from([6.0, 14.0]))
    .height(Length::Fixed(FILE_ROW_HEIGHT))
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}

fn links_subpage<'a>(
    state: &'a Desktop,
    app: &'a App,
    peer_id: PeerId,
    filter: SharedMediaFilter,
    retry_tab: InfoTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let Some(tab_state) = app.main.shared_media.pages.tab_for(peer_id, filter) else {
        return empty_subpage("Loading…", secondary);
    };
    let layout = build_layout(&tab_state.messages, filter);
    if layout.rows.is_empty() {
        return if tab_state.loading {
            empty_subpage("Loading shared links…", secondary)
        } else if tab_state.error {
            error_subpage("Couldn't load shared links", retry_tab, palette)
        } else if tab_state.loaded_once {
            empty_subpage("No shared links loaded", secondary)
        } else {
            empty_subpage("Loading…", secondary)
        };
    }

    let fallback_viewport = fallback_viewport_height(state.window_height);
    let viewport_height = app
        .main
        .shared_media
        .pages
        .effective_viewport_height(fallback_viewport);
    let range = layout.visible_range(
        app.main.shared_media.pages.scroll_offset,
        viewport_height,
        RENDER_OVERSCAN_ROWS,
    );
    let top_height = layout.height_before(range.start);
    let bottom_height = layout.total_height - layout.height_before(range.end);

    let mut col = Column::new().spacing(0.0).width(Fill);
    if top_height > 0.0 {
        col = col.push(space().height(Length::Fixed(top_height)));
    }
    for row in &layout.rows[range] {
        match &row.kind {
            SharedMediaRowKind::Heading(label) => {
                col = col.push(month_heading(label.clone(), palette));
            }
            SharedMediaRowKind::Link {
                message_index,
                link_index,
            } => {
                let Some(message) = tab_state.messages.get(*message_index) else {
                    continue;
                };
                let links = render_rich_text(&message.text, &message.entities).url_links();
                let Some((label, url)) = links.get(*link_index) else {
                    continue;
                };
                col = col.push(link_row(
                    label,
                    url,
                    message.date,
                    primary,
                    secondary,
                    accent,
                    palette,
                ));
            }
            SharedMediaRowKind::Grid(_) | SharedMediaRowKind::File(_) => {}
        }
    }
    if bottom_height > 0.0 {
        col = col.push(space().height(Length::Fixed(bottom_height)));
    }
    if let Some(footer) = load_footer(tab_state, retry_tab, palette) {
        col = col.push(footer);
    }
    col.into()
}

fn link_row<'a>(
    label: &str,
    url: &str,
    date: i64,
    primary: Color,
    secondary: Color,
    accent: Color,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let initial = link_host_initial(url);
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

    let info = column![
        text(style::truncate_width(label, 224.0, 13.0))
            .size(13)
            .font(style::font_semibold())
            .color(primary),
        text(style::truncate_width(url, 224.0, 11.5))
            .size(11)
            .color(accent),
        text(style_ui::format_file_timestamp(date))
            .size(11)
            .color(secondary),
    ]
    .spacing(1.5)
    .width(Fill);

    button(
        row![badge, info]
            .spacing(12.0)
            .align_y(Alignment::Center)
            .width(Fill),
    )
    .on_press(Message::OpenLinkTarget(LinkTarget::Url(url.to_string())))
    .padding(Padding::from([7.0, 14.0]))
    .height(Length::Fixed(LINK_ROW_HEIGHT))
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_uppercase_domain_initial_for_link_badges() {
        assert_eq!(link_host_initial("https://t.me/bts1024"), "T");
        assert_eq!(link_host_initial("http://www.example.com/a"), "E");
        assert_eq!(link_host_initial("///"), "L");
    }
}
