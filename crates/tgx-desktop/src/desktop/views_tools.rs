//! Composer autocomplete, emoji/sticker picker, message translation block, and
//! Instant View reader (TD-418, TD-420).

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, space, stack, text, text_input, Column,
    Row,
};
use iced::{Alignment, Border, Element, Fill, Font, Length, Padding};

use tgx_core::model::{InstantViewBlock, InstantViewPage, Sticker};
use tgx_desktop::emoji;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::tools::{PickerTab, TranslationEntry, TranslationStatus};
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::Message;

const EMOJI_COLUMNS: usize = 8;
const STICKER_COLUMNS: usize = 5;

/// Autocomplete popup rendered above the composer for `/commands`, `@mentions`,
/// and `:emoji:` shortcodes.
pub fn autocomplete_popup<'a>(app: &'a App, palette: ThemePalette) -> Option<Element<'a, Message>> {
    if !app.main.tools.autocomplete.is_open() || app.main.composer.text.trim().is_empty() {
        return None;
    }
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let mut list = Column::new().spacing(2.0).width(Fill);
    for (index, item) in app.main.tools.autocomplete.items.iter().enumerate() {
        let selected = index == app.main.tools.autocomplete.selected;
        let label_color = if selected { accent } else { primary };
        let detail_color = if selected { accent } else { secondary };
        list = list.push(
            button(
                row![
                    text(style::truncate_line(&item.label, 30))
                        .size(13)
                        .font(style::font_semibold())
                        .color(label_color),
                    text(style::truncate_line(&item.detail, 54))
                        .size(11)
                        .color(detail_color),
                    space().width(Fill),
                ]
                .spacing(10.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::SelectAutocomplete(index))
            .padding(Padding::from([5.0, 10.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, selected, status)),
        );
    }
    Some(
        container(scrollable(list).height(Length::Shrink).width(Fill))
            .max_height(190.0)
            .padding(Padding::from([4.0, 8.0]))
            .width(Fill)
            .style(move |_| style::surface(&palette))
            .into(),
    )
}

/// Emoji/sticker picker panel docked above the composer.
pub fn picker_panel<'a>(app: &'a App, palette: ThemePalette) -> Option<Element<'a, Message>> {
    let picker = &app.main.tools.picker;
    if !picker.open {
        return None;
    }
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let emoji_selected = picker.tab == PickerTab::Emoji;
    let sticker_selected = picker.tab == PickerTab::Stickers;
    let custom_selected = picker.tab == PickerTab::CustomEmoji;
    let header =
        row![
            button(
                text("Emoji")
                    .size(12)
                    .font(style::font_semibold())
                    .color(if emoji_selected { accent } else { secondary })
            )
            .on_press(Message::PickerTab(PickerTab::Emoji))
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::list_item_button(&palette, emoji_selected, status)),
            button(
                text("Stickers")
                    .size(12)
                    .font(style::font_semibold())
                    .color(if sticker_selected { accent } else { secondary })
            )
            .on_press(Message::PickerTab(PickerTab::Stickers))
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::list_item_button(&palette, sticker_selected, status)),
            button(
                text("Custom Emoji")
                    .size(12)
                    .font(style::font_semibold())
                    .color(if custom_selected { accent } else { secondary })
            )
            .on_press(Message::PickerTab(PickerTab::CustomEmoji))
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::list_item_button(&palette, custom_selected, status)),
            text_input("Search", &picker.query)
                .on_input(Message::PickerQuery)
                .padding(Padding::from([4.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            button(icon(Icon::Close, 14.0, secondary))
                .on_press(Message::ToggleEmojiPicker)
                .padding(4.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .spacing(4.0)
        .align_y(Alignment::Center)
        .width(Fill);

    let body: Element<'a, Message> = if picker.tab == PickerTab::Emoji {
        emoji_tab(app, palette)
    } else {
        sticker_tab(app, palette)
    };

    let mut panel = Column::new().spacing(4.0).width(Fill);
    panel = panel.push(header).push(style::divider_h(palette));
    panel = panel.push(body);
    Some(
        container(panel)
            .max_height(310.0)
            .padding(Padding::from([6.0, 10.0]))
            .width(Fill)
            .style(move |_| style::surface(&palette))
            .into(),
    )
}

fn emoji_tab<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let picker = &app.main.tools.picker;
    let mut content = Column::new().spacing(4.0).width(Fill);

    if !picker.recent_emojis.is_empty() && picker.query.trim().is_empty() {
        content = content.push(
            text("Recent")
                .size(10)
                .font(style::font_semibold())
                .color(secondary),
        );
        content = content.push(emoji_grid(
            picker.recent_emojis.iter().map(String::as_str),
            palette,
        ));
        content = content.push(style::divider_h(palette));
    }

    if picker.query.trim().is_empty() {
        let mut tabs = Row::new().spacing(2.0).width(Fill);
        for (index, category) in emoji::CATEGORIES.iter().enumerate() {
            let selected = index == picker.category_index;
            let tint = if selected { accent } else { secondary };
            tabs = tabs.push(
                button(text(category.icon).size(14).color(tint))
                    .on_press(Message::PickerCategory(index))
                    .padding(Padding::from([3.0, 6.0]))
                    .style(move |_, status| style::list_item_button(&palette, selected, status)),
            );
        }
        content = content.push(tabs).push(style::divider_h(palette));
    }

    let entries = picker.emoji_entries();
    let glyphs = entries.iter().map(|entry| entry.glyph);
    let grid = scrollable(emoji_grid(glyphs, palette))
        .height(Length::Shrink)
        .width(Fill);
    content.push(grid).into()
}

fn emoji_grid<'a>(
    glyphs: impl Iterator<Item = &'a str>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let mut grid = Column::new().spacing(2.0).width(Fill);
    let mut current = Row::new().spacing(2.0).width(Fill);
    let mut count = 0usize;
    for glyph in glyphs {
        let message_glyph = glyph.to_string();
        current = current.push(
            button(text(glyph).size(20))
                .on_press(Message::InsertEmoji(message_glyph))
                .padding(Padding::from([4.0, 6.0]))
                .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
        count += 1;
        if count.is_multiple_of(EMOJI_COLUMNS) {
            grid = grid.push(std::mem::replace(
                &mut current,
                Row::new().spacing(2.0).width(Fill),
            ));
        }
    }
    if !count.is_multiple_of(EMOJI_COLUMNS) {
        grid = grid.push(current);
    }
    grid.into()
}

fn sticker_tab<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let tools = &app.main.tools;
    let picker = &tools.picker;
    let mut content = Column::new().spacing(4.0).width(Fill);

    if picker.stickers_loading {
        return content
            .push(text("Loading stickers…").size(12).color(secondary))
            .into();
    }
    if picker.sticker_error {
        return content
            .push(
                row![
                    text("Could not load stickers.").size(12).color(secondary),
                    space().width(Fill),
                    button(text("Retry").size(12).color(accent))
                        .on_press(Message::PickerLoadStickers)
                        .padding(Padding::from([4.0, 8.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                ]
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .into();
    }
    if tools.sticker_catalog.sets.is_empty() {
        return content
            .push(
                row![
                    text(if picker.tab == PickerTab::CustomEmoji {
                        "No custom emoji sets."
                    } else {
                        "No installed sticker sets."
                    })
                    .size(12)
                    .color(secondary),
                    space().width(Fill),
                    button(text("Refresh").size(12).color(accent))
                        .on_press(Message::PickerLoadStickers)
                        .padding(Padding::from([4.0, 8.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                ]
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .into();
    }

    let custom_tab = picker.tab == PickerTab::CustomEmoji;
    let active_sets = tools.active_sets();
    if active_sets.is_empty() {
        return content
            .push(
                text(if custom_tab {
                    "No custom emoji sets."
                } else {
                    "No sticker sets in this tab."
                })
                .size(12)
                .color(secondary),
            )
            .into();
    }

    let mut set_tabs = Row::new().spacing(2.0).width(Fill);
    for set in &active_sets {
        let selected = picker.selected_set == Some(set.id);
        let tint = if selected { accent } else { secondary };
        let label = style::truncate_line(&set.title, 14);
        let set_id = set.id;
        set_tabs = set_tabs.push(
            button(text(label).size(11).color(tint))
                .on_press(Message::PickerSelectSet(set_id))
                .padding(Padding::from([4.0, 8.0]))
                .style(move |_, status| style::list_item_button(&palette, selected, status)),
        );
    }
    content = content.push(set_tabs).push(style::divider_h(palette));

    if !picker.query.trim().is_empty() {
        let filtered = tools.sticker_search(&picker.query);
        if filtered.is_empty() {
            return content
                .push(
                    text("No stickers match your search.")
                        .size(12)
                        .color(secondary),
                )
                .into();
        }
        return scrollable(sticker_grid(filtered.into_iter(), custom_tab, palette))
            .height(Length::Shrink)
            .width(Fill)
            .into();
    }

    if !tools.sticker_catalog.recent.is_empty() && !custom_tab {
        content = content.push(
            text("Recent")
                .size(10)
                .font(style::font_semibold())
                .color(secondary),
        );
        content = content.push(sticker_grid(
            tools.sticker_catalog.recent.iter(),
            false,
            palette,
        ));
        content = content.push(style::divider_h(palette));
    }
    let active = tools.active_stickers();
    if active.is_empty() {
        content = content.push(text("This set has no stickers.").size(12).color(secondary));
    } else {
        content = content.push(sticker_grid(active.iter(), custom_tab, palette));
    }
    scrollable(content)
        .height(Length::Shrink)
        .width(Fill)
        .into()
}

fn sticker_grid<'a>(
    stickers: impl Iterator<Item = &'a Sticker>,
    insert_emoji: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let mut grid = Column::new().spacing(2.0).width(Fill);
    let mut current = Row::new().spacing(2.0).width(Fill);
    let mut count = 0usize;
    for sticker in stickers {
        let label = sticker.emoji.clone().unwrap_or_else(|| "★".to_string());
        let sticker_id = sticker.id;
        let action = if insert_emoji {
            let glyph = sticker.emoji.clone().unwrap_or_default();
            Message::InsertEmoji(glyph)
        } else {
            Message::SendSticker(sticker_id)
        };
        current = current.push(
            button(text(label).size(24))
                .on_press(action)
                .padding(Padding::from([4.0, 6.0]))
                .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
        count += 1;
        if count.is_multiple_of(STICKER_COLUMNS) {
            grid = grid.push(std::mem::replace(
                &mut current,
                Row::new().spacing(2.0).width(Fill),
            ));
        }
    }
    if !count.is_multiple_of(STICKER_COLUMNS) {
        grid = grid.push(current);
    }
    grid.into()
}

/// Translated message block rendered under the original bubble.
pub fn translation_view<'a>(
    message_id: tgx_core::model::MessageId,
    entry: &'a TranslationEntry,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);
    match entry.status {
        TranslationStatus::Loading => container(text("Translating…").size(11).color(secondary))
            .padding(Padding::from([2.0, 4.0]))
            .into(),
        TranslationStatus::Failed => container(
            text("Translation failed")
                .size(11)
                .color(style::color(palette.colors.status_error)),
        )
        .padding(Padding::from([2.0, 4.0]))
        .into(),
        TranslationStatus::Ready if entry.show_translation => {
            let toggle = button(
                row![
                    text(format!("Translated · {}", entry.to_lang))
                        .size(10)
                        .font(style::font_semibold())
                        .color(accent),
                    text("Show original").size(10).color(secondary),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ToggleTranslation(message_id))
            .padding(Padding::from([2.0, 4.0]))
            .style(move |_, status| style::icon_button(&palette, status));
            container(
                column![
                    toggle,
                    text(entry.text.as_str())
                        .size(13)
                        .color(style::color(palette.colors.text_primary)),
                ]
                .spacing(2.0),
            )
            .padding(Padding::from([4.0, 8.0]))
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(style::color(
                    palette.colors.surface_alt,
                ))),
                border: Border {
                    color: accent,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            })
            .into()
        }
        TranslationStatus::Ready => button(text("Show translation").size(11).color(accent))
            .on_press(Message::ToggleTranslation(message_id))
            .padding(Padding::from([2.0, 4.0]))
            .style(move |_, status| style::icon_button(&palette, status))
            .into(),
    }
}

/// Full-screen Instant View reader modal.
pub fn instant_view_modal<'a>(app: &'a App, palette: ThemePalette) -> Option<Element<'a, Message>> {
    let state = &app.main.tools.instant_view;
    if !state.open {
        return None;
    }
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let header = row![
        icon(Icon::Globe, 18.0, accent),
        column![
            text(
                state
                    .page
                    .as_ref()
                    .and_then(|page| page.title.clone())
                    .or_else(|| state.url.clone())
                    .unwrap_or_else(|| "Instant View".to_string())
            )
            .size(16)
            .font(style::font_semibold())
            .color(primary),
            text(
                state
                    .page
                    .as_ref()
                    .and_then(|page| page.display_url.clone())
                    .or_else(|| state.url.clone())
                    .unwrap_or_default()
            )
            .size(11)
            .color(secondary),
        ]
        .spacing(1.0)
        .width(Fill),
        button(icon(Icon::Close, 18.0, secondary))
            .on_press(Message::CloseInstantView)
            .padding(6.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(10.0)
    .align_y(Alignment::Center)
    .width(Fill);

    let body: Element<'a, Message> = if state.loading {
        container(text("Loading Instant View…").size(13).color(secondary))
            .padding(30.0)
            .center_x(Fill)
            .into()
    } else if state.error || state.page.is_none() {
        container(
            column![
                text("Instant View is not available for this link.")
                    .size(13)
                    .color(secondary),
                button(text("Retry").size(13).color(accent))
                    .on_press(Message::RetryInstantView)
                    .padding(Padding::from([7.0, 14.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
            ]
            .spacing(12.0)
            .align_x(Alignment::Center),
        )
        .padding(30.0)
        .center_x(Fill)
        .into()
    } else if let Some(page) = &state.page {
        scrollable(instant_view_page(page, palette))
            .height(Length::Fixed(560.0))
            .width(Fill)
            .into()
    } else {
        space().into()
    };

    let card = container(column![header, style::divider_h(palette), body].width(Fill))
        .width(Length::Fixed(720.0))
        .max_height(640.0)
        .padding(18.0)
        .style(move |_| style::modal_card(&palette));

    let backdrop = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| style::scrim(&palette)),
    )
    .on_press(Message::CloseInstantView);

    Some(
        stack![
            backdrop,
            container(card)
                .width(Fill)
                .height(Fill)
                .center_x(Fill)
                .center_y(Fill)
                .padding(18.0),
        ]
        .width(Fill)
        .height(Fill)
        .into(),
    )
}

fn instant_view_page<'a>(page: &'a InstantViewPage, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let mut col = Column::new().spacing(10.0).width(Fill);
    if let Some(subtitle) = &page.subtitle {
        col = col.push(text(subtitle.as_str()).size(14).color(primary));
    }
    if let Some(author) = &page.author {
        col = col.push(text(author.as_str()).size(11).color(accent));
    }
    if let Some(description) = &page.description {
        col = col.push(text(description.as_str()).size(13).color(secondary));
    }
    if !page.blocks.is_empty() {
        col = col.push(style::divider_h(palette));
    }
    for block in &page.blocks {
        col = col.push(instant_view_block(block, palette));
    }
    if let Some(site) = &page.site_name {
        col = col.push(style::divider_h(palette));
        col = col.push(text(site.as_str()).size(11).color(secondary));
    }
    col.into()
}

fn instant_view_block<'a>(
    block: &'a InstantViewBlock,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    match block {
        InstantViewBlock::Heading { level, text: value } => {
            let size = match level {
                1 => 22,
                2 => 18,
                _ => 15,
            };
            text(value.as_str())
                .size(size)
                .font(style::font_semibold())
                .color(primary)
                .into()
        }
        InstantViewBlock::Kicker { text: value } => text(value.as_str())
            .size(11)
            .font(style::font_semibold())
            .color(accent)
            .into(),
        InstantViewBlock::Paragraph { text: value } => {
            text(value.as_str()).size(14).color(primary).into()
        }
        InstantViewBlock::Preformatted {
            text: value,
            language,
        } => {
            let mut col = Column::new().spacing(2.0).width(Fill);
            if let Some(language) = language {
                col = col.push(text(language.as_str()).size(10).color(secondary));
            }
            col = col.push(
                text(value.as_str())
                    .size(12)
                    .font(Font::MONOSPACE)
                    .color(primary),
            );
            container(col)
                .padding(Padding::from([8.0, 10.0]))
                .width(Fill)
                .style(move |_| {
                    container::Style::default()
                        .background(style::color(palette.colors.surface_alt))
                        .border(iced::Border::default().rounded(8.0))
                })
                .into()
        }
        InstantViewBlock::Quote {
            text: value,
            caption,
        } => {
            let bar = container(space())
                .width(Length::Fixed(3.0))
                .height(Length::Shrink)
                .style(move |_| container::Style::default().background(accent));
            let mut col = Column::new().spacing(3.0).width(Fill);
            col = col.push(text(value.as_str()).size(14).color(primary));
            if let Some(caption) = caption {
                col = col.push(text(caption.as_str()).size(11).color(secondary));
            }
            row![bar, container(col).width(Fill)]
                .spacing(10.0)
                .width(Fill)
                .into()
        }
        InstantViewBlock::List { ordered, items } => {
            let mut col = Column::new().spacing(3.0).width(Fill);
            for item in items {
                let label = if *ordered {
                    item.clone()
                } else {
                    format!("• {item}")
                };
                col = col.push(text(label).size(14).color(primary));
            }
            col.into()
        }
        InstantViewBlock::Divider => style::divider_h(palette),
        InstantViewBlock::Media {
            media_kind,
            url,
            caption,
        } => {
            let mut col = Column::new()
                .spacing(4.0)
                .align_x(Alignment::Center)
                .width(Fill);
            col = col.push(icon(Icon::Photo, 30.0, secondary));
            col = col.push(text(format!("[{media_kind}]")).size(11).color(secondary));
            if let Some(url) = url {
                col = col.push(text(url.as_str()).size(11).color(accent));
            }
            if let Some(caption) = caption {
                col = col.push(text(caption.as_str()).size(12).color(secondary));
            }
            container(col)
                .padding(Padding::from([12.0, 10.0]))
                .width(Fill)
                .style(move |_| {
                    container::Style::default()
                        .background(style::color(palette.colors.surface_alt))
                        .border(iced::Border::default().rounded(8.0))
                })
                .into()
        }
        InstantViewBlock::Embed { url, caption } => {
            let mut col = Column::new().spacing(3.0).width(Fill);
            col = col.push(text(url.as_str()).size(12).color(accent));
            if let Some(caption) = caption {
                col = col.push(text(caption.as_str()).size(12).color(secondary));
            }
            col.into()
        }
        InstantViewBlock::Details { title, blocks } => {
            let mut col = Column::new().spacing(6.0).width(Fill);
            col = col.push(
                text(title.as_str())
                    .size(13)
                    .font(style::font_semibold())
                    .color(primary),
            );
            for child in blocks {
                col = col.push(instant_view_block(child, palette));
            }
            container(col)
                .padding(Padding::from([8.0, 10.0]))
                .width(Fill)
                .style(move |_| {
                    container::Style::default()
                        .background(style::color(palette.colors.surface_alt))
                        .border(iced::Border::default().rounded(8.0))
                })
                .into()
        }
        InstantViewBlock::Table { title, rows } => {
            let mut col = Column::new().spacing(4.0).width(Fill);
            if let Some(title) = title {
                col = col.push(
                    text(title.as_str())
                        .size(13)
                        .font(style::font_semibold())
                        .color(primary),
                );
            }
            for cells in rows {
                let mut table_row = Row::new().spacing(10.0).width(Fill);
                for cell in cells {
                    table_row =
                        table_row.push(text(cell.as_str()).size(12).color(primary).width(Fill));
                }
                col = col.push(table_row);
            }
            col.into()
        }
        InstantViewBlock::RelatedArticles { title, articles } => {
            let mut col = Column::new().spacing(6.0).width(Fill);
            col = col.push(
                text(title.as_str())
                    .size(14)
                    .font(style::font_semibold())
                    .color(primary),
            );
            for article in articles {
                let mut item = Column::new().spacing(2.0).width(Fill);
                item = item.push(
                    text(article.title.as_str())
                        .size(13)
                        .font(style::font_semibold())
                        .color(primary),
                );
                item = item.push(text(article.url.as_str()).size(11).color(accent));
                if let Some(description) = &article.description {
                    item = item.push(text(description.as_str()).size(12).color(secondary));
                }
                col = col.push(item);
            }
            col.into()
        }
    }
}
