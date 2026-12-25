//! Local folder manager modal: folder creation/rename/delete, add-by-username
//! or t.me link, and entry open/remove actions.

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, space, stack, text, text_input, Column,
};
use iced::{Alignment, Border, Color, Element, Fill, Length, Padding};

use tgx_core::model::PeerKind;
use tgx_desktop::chat_list::{avatar_color, avatar_initials};
use tgx_desktop::local_folders::{LocalFolder, LocalFolderEntry, LocalFolderId, LocalFolderNotice};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::Message;

const MODAL_MAX_WIDTH: f32 = 760.0;
const MODAL_MAX_HEIGHT: f32 = 640.0;
const BODY_HEIGHT: f32 = 500.0;
const LEFT_PANEL_WIDTH: f32 = 228.0;

pub fn local_folders_modal<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    if !app.local_folders.open {
        return None;
    }
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let account = app.bookmark_account_key();
    let folders = app.local_folders.folders_for_account(&account);
    let folder_count = folders.len();
    let selected_id = app
        .local_folders
        .selected
        .filter(|id| folders.iter().any(|folder| folder.id == *id));
    let selected = selected_id.and_then(|id| folders.iter().find(|folder| folder.id == id));

    let header_badge = container(icon(Icon::FolderOpen, 18.0, accent))
        .center_x(Length::Fixed(36.0))
        .center_y(Length::Fixed(36.0))
        .style(move |_| {
            container::Style::default()
                .background(style::color_alpha(palette.colors.accent, 0.14))
                .border(Border::default().rounded(10.0))
        });

    let subtitle = if folder_count == 0 {
        "Local-only folders stored on this device · not synced to Telegram".to_string()
    } else {
        format!(
            "{folder_count} folder{} · stored on this device · not synced to Telegram",
            if folder_count == 1 { "" } else { "s" }
        )
    };
    let header = container(
        row![
            header_badge,
            column![
                text("Local folders")
                    .size(17)
                    .font(style::font_semibold())
                    .color(primary),
                text(subtitle).size(12).color(secondary),
            ]
            .spacing(2.0),
            space().width(Fill),
            button(icon(Icon::Close, 18.0, secondary))
                .on_press(Message::CloseLocalFolders)
                .padding(7.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([16.0, 20.0]))
    .width(Fill);

    let left = folder_list_panel(app, folders, selected_id, palette);
    let right = folder_detail_panel(app, selected, palette);
    let body = row![
        left,
        style::divider_v(palette),
        container(right).width(Fill).height(Fill),
    ]
    .width(Fill)
    .height(Length::Fixed(BODY_HEIGHT));

    let modal = container(column![header, style::divider_h(palette), body].width(Fill))
        .width(Fill)
        .max_width(MODAL_MAX_WIDTH)
        .max_height(MODAL_MAX_HEIGHT)
        .style(move |_| {
            let mut card = style::modal_card(&palette);
            card.border = Border::default()
                .color(style::color_alpha(palette.colors.border, 0.9))
                .width(1.0)
                .rounded(14.0);
            card
        });

    Some(centered(modal.into(), Message::CloseLocalFolders, palette))
}

fn folder_list_panel<'a>(
    app: &'a App,
    folders: &'a [LocalFolder],
    selected_id: Option<LocalFolderId>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let name_input = text_input("New folder name", &app.local_folders.name_input)
        .on_input(Message::LocalFolderNameInput)
        .on_submit(Message::LocalFolderCreate)
        .padding(Padding::from([7.0, 9.0]))
        .size(12)
        .style(move |_, status| style::composer_input(&palette, status));

    let create_button = button(
        row![
            icon(Icon::Folder, 13.0, Color::WHITE),
            text("New folder").size(11).color(Color::WHITE),
        ]
        .spacing(5.0)
        .align_y(Alignment::Center),
    )
    .on_press(Message::LocalFolderCreate)
    .padding(Padding::from([6.0, 10.0]))
    .style(move |_, status| style::primary_button(&palette, status));

    let mut list = Column::new().spacing(2.0).width(Fill);
    if folders.is_empty() {
        list = list.push(
            container(
                column![
                    icon(
                        Icon::FolderOpen,
                        26.0,
                        style::color_alpha(palette.colors.text_secondary, 0.7)
                    ),
                    text("No folders yet")
                        .size(12)
                        .font(style::font_semibold())
                        .color(primary),
                    text("Create one to collect chats without joining.")
                        .size(11)
                        .color(secondary)
                        .align_x(iced::alignment::Horizontal::Center),
                ]
                .spacing(8.0)
                .align_x(Alignment::Center),
            )
            .padding(Padding::from([24.0, 8.0]))
            .width(Fill),
        );
    }
    for folder in folders {
        let selected = selected_id == Some(folder.id);
        let tint = if selected { accent } else { secondary };
        let row = row![
            icon(
                if selected {
                    Icon::FolderOpen
                } else {
                    Icon::Folder
                },
                15.0,
                tint
            ),
            text(style::truncate_line(&folder.name, 20))
                .size(12)
                .font(if selected {
                    style::font_semibold()
                } else {
                    style::font_regular()
                })
                .color(if selected { accent } else { primary }),
            space().width(Fill),
            text(folder.entries.len().to_string())
                .size(10)
                .color(secondary),
        ]
        .spacing(7.0)
        .align_y(Alignment::Center)
        .width(Fill);
        list = list.push(
            button(row)
                .on_press(Message::LocalFolderSelect(folder.id))
                .padding(Padding::from([8.0, 8.0]))
                .width(Fill)
                .style(move |_, status| style::list_item_button(&palette, selected, status)),
        );
    }

    container(
        column![
            text("Folders")
                .size(11)
                .font(style::font_semibold())
                .color(secondary),
            name_input,
            row![space().width(Fill), create_button]
                .align_y(Alignment::Center)
                .width(Fill),
            style::divider_h(palette),
            scrollable(list)
                .height(Fill)
                .width(Fill)
                .style(move |_, status| style::thin_scrollable(&palette, status)),
        ]
        .spacing(9.0)
        .padding(14.0)
        .width(Fill)
        .height(Fill),
    )
    .width(Length::Fixed(LEFT_PANEL_WIDTH))
    .height(Fill)
    .style(move |_| {
        container::Style::default()
            .background(style::color(palette.colors.surface_alt))
            .border(Border::default().rounded(0.0))
    })
    .into()
}

fn folder_detail_panel<'a>(
    app: &'a App,
    folder: Option<&'a LocalFolder>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let Some(folder) = folder else {
        return container(
            column![
                container(icon(Icon::FolderOpen, 28.0, accent))
                    .center_x(Length::Fixed(58.0))
                    .center_y(Length::Fixed(58.0))
                    .style(move |_| {
                        container::Style::default()
                            .background(style::color_alpha(palette.colors.accent, 0.10))
                            .border(Border::default().rounded(29.0))
                    }),
                text("No local folder selected")
                    .size(15)
                    .font(style::font_semibold())
                    .color(primary),
                text("Create a folder on the left, then add public channels, groups, or chats without joining them.")
                    .size(12)
                    .color(secondary)
                    .align_x(iced::alignment::Horizontal::Center),
            ]
            .spacing(10.0)
            .align_x(Alignment::Center)
            .width(Fill),
        )
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .padding(32.0)
        .into();
    };

    let mut content = Column::new().spacing(14.0).width(Fill);
    if let Some(notice) = app.local_folders.notice.as_ref() {
        content = content.push(notice_banner(notice, palette));
    }

    let rename_input = text_input("Folder name", &app.local_folders.rename_input)
        .on_input(Message::LocalFolderRenameInput)
        .on_submit(Message::LocalFolderRename(folder.id))
        .padding(Padding::from([7.0, 9.0]))
        .size(12)
        .style(move |_, status| style::composer_input(&palette, status));
    let save_button = button(text("Save").size(11).color(Color::WHITE))
        .on_press(Message::LocalFolderRename(folder.id))
        .padding(Padding::from([7.0, 12.0]))
        .style(move |_, status| style::primary_button(&palette, status));
    let delete_button = button(
        row![
            icon(Icon::Trash, 13.0, style::color(palette.colors.status_error)),
            text("Delete")
                .size(11)
                .color(style::color(palette.colors.status_error)),
        ]
        .spacing(5.0)
        .align_y(Alignment::Center),
    )
    .on_press(Message::LocalFolderDelete(folder.id))
    .padding(Padding::from([7.0, 10.0]))
    .style(move |_, status| style::danger_button(&palette, status));

    content = content.push(
        container(
            column![
                row![
                    text("Folder settings")
                        .size(11)
                        .font(style::font_semibold())
                        .color(secondary),
                    space().width(Fill),
                    text("Local only")
                        .size(9)
                        .font(style::font_semibold())
                        .color(accent),
                ]
                .width(Fill),
                row![rename_input, save_button, delete_button]
                    .spacing(6.0)
                    .align_y(Alignment::Center)
                    .width(Fill),
            ]
            .spacing(7.0)
            .width(Fill),
        )
        .padding(Padding::from([10.0, 12.0]))
        .width(Fill)
        .style(move |_| {
            container::Style::default()
                .background(style::color(palette.colors.surface_alt))
                .border(
                    Border::default()
                        .color(style::color_alpha(palette.colors.border, 0.85))
                        .width(1.0)
                        .rounded(10.0),
                )
        }),
    );

    let pending_here = app
        .local_folders
        .pending_add
        .as_ref()
        .filter(|pending| pending.folder_id == folder.id);
    let add_input = text_input("@username or t.me/...", &app.local_folders.add_input)
        .on_input(Message::LocalFolderAddInput)
        .on_submit(Message::LocalFolderAddSubmit)
        .padding(Padding::from([7.0, 9.0]))
        .size(12)
        .style(move |_, status| style::composer_input(&palette, status));
    let add_button = button(text("Add").size(11).color(Color::WHITE))
        .on_press(Message::LocalFolderAddSubmit)
        .padding(Padding::from([7.0, 14.0]))
        .style(move |_, status| style::primary_button(&palette, status));

    let mut add_header = row![
        text("Add chat or channel")
            .size(13)
            .font(style::font_semibold())
            .color(primary),
        space().width(Fill),
    ]
    .align_y(Alignment::Center)
    .width(Fill);
    if let Some(pending) = pending_here {
        add_header = add_header.push(
            row![
                icon(Icon::Clock, 12.0, accent),
                text(format!("Resolving @{}...", pending.username))
                    .size(11)
                    .color(accent),
            ]
            .spacing(5.0)
            .align_y(Alignment::Center),
        );
    }
    content = content.push(
        container(
            column![
                add_header,
                row![add_input, add_button]
                    .spacing(6.0)
                    .align_y(Alignment::Center)
                    .width(Fill),
                text("Add public channels, groups, or users without joining. Use @username, a t.me link, or right-click a chat and choose Add to folder.")
                    .size(11)
                    .color(secondary),
            ]
            .spacing(7.0)
            .width(Fill),
        )
        .padding(Padding::from([10.0, 12.0]))
        .width(Fill)
        .style(move |_| {
            container::Style::default()
                .background(style::color(palette.colors.surface_alt))
                .border(
                    Border::default()
                        .color(style::color_alpha(palette.colors.border, 0.85))
                        .width(1.0)
                        .rounded(10.0),
                )
        }),
    );

    content = content.push(
        row![
            text(format!("Chats ({})", folder.entries.len()))
                .size(13)
                .font(style::font_semibold())
                .color(primary),
            space().width(Fill),
            text("Stored locally").size(10).color(secondary),
        ]
        .align_y(Alignment::Center)
        .width(Fill),
    );

    if folder.entries.is_empty() {
        content = content.push(
            container(
                column![
                    icon(Icon::FolderOpen, 28.0, secondary),
                    text("No chats in this folder yet")
                        .size(13)
                        .font(style::font_semibold())
                        .color(primary),
                    text("Add a public channel or group by @username above. Open it from here at any time without joining.")
                        .size(11)
                        .color(secondary)
                        .align_x(iced::alignment::Horizontal::Center),
                ]
                .spacing(8.0)
                .align_x(Alignment::Center),
            )
            .padding(Padding::from([24.0, 20.0]))
            .width(Fill)
            .center_x(Fill),
        );
    } else {
        for entry in &folder.entries {
            content = content.push(entry_card(app, folder.id, entry, palette));
        }
    }

    scrollable(
        container(content)
            .padding(Padding::from([14.0, 16.0]))
            .width(Fill),
    )
    .height(Fill)
    .width(Fill)
    .style(move |_, status| style::thin_scrollable(&palette, status))
    .into()
}

fn entry_card<'a>(
    app: &'a App,
    folder_id: LocalFolderId,
    entry: &'a LocalFolderEntry,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let peer = app
        .main
        .chat_list
        .peer(entry.peer.id)
        .unwrap_or(&entry.peer);
    let joined = app.main.chat_list.dialog(entry.peer.id).is_some();
    let title = peer.display_name.trim().to_string();
    let title = if title.is_empty() {
        format!("Chat {}", peer.id.0)
    } else {
        title
    };
    let avatar = style::avatar_widget(
        peer.avatar_ref.as_deref(),
        avatar_initials(&title),
        avatar_color(peer.id),
        34.0,
        13,
    );
    let kind = match peer.kind {
        PeerKind::Channel => "Channel",
        PeerKind::Group | PeerKind::Supergroup => "Group",
        PeerKind::Bot => "Bot",
        PeerKind::User => "User",
        PeerKind::Unknown => "Chat",
    };
    let mut meta = kind.to_string();
    if let Some(username) = peer
        .username
        .as_deref()
        .map(str::trim)
        .filter(|username| !username.is_empty())
    {
        meta.push_str(&format!(" · @{username}"));
    }
    if !joined {
        meta.push_str(" · Not joined");
    }

    let open_button = button(
        row![
            icon(Icon::ChevronRight, 13.0, Color::WHITE),
            text("Open").size(11).color(Color::WHITE),
        ]
        .spacing(4.0)
        .align_y(Alignment::Center),
    )
    .on_press(Message::LocalFolderOpenEntry(peer.id))
    .padding(Padding::from([5.0, 10.0]))
    .style(move |_, status| style::primary_button(&palette, status));
    let remove_button = button(
        row![
            icon(Icon::Trash, 13.0, secondary),
            text("Remove").size(11).color(secondary),
        ]
        .spacing(4.0)
        .align_y(Alignment::Center),
    )
    .on_press(Message::LocalFolderRemovePeer(folder_id, peer.id))
    .padding(Padding::from([5.0, 10.0]))
    .style(move |_, status| style::secondary_button(&palette, status));

    container(
        column![
            row![
                avatar,
                column![
                    text(style::truncate_line(&title, 44))
                        .size(13)
                        .font(style::font_semibold())
                        .color(primary),
                    text(style::truncate_line(&meta, 58))
                        .size(11)
                        .color(if joined { secondary } else { accent }),
                ]
                .spacing(3.0)
                .width(Fill),
            ]
            .spacing(10.0)
            .align_y(Alignment::Center)
            .width(Fill),
            row![open_button, space().width(Fill), remove_button]
                .spacing(6.0)
                .align_y(Alignment::Center)
                .width(Fill),
        ]
        .spacing(8.0)
        .width(Fill),
    )
    .padding(Padding::from([10.0, 12.0]))
    .width(Fill)
    .style(move |_| {
        container::Style::default()
            .background(style::color(palette.colors.surface_alt))
            .border(
                Border::default()
                    .color(style::color_alpha(palette.colors.border, 0.85))
                    .width(1.0)
                    .rounded(10.0),
            )
    })
    .into()
}

fn notice_banner<'a>(notice: &'a LocalFolderNotice, palette: ThemePalette) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let tint = if notice.is_error {
        palette.colors.status_error
    } else {
        palette.colors.status_online
    };
    let fg = style::color(tint);
    let glyph = if notice.is_error {
        Icon::Info
    } else {
        Icon::Check
    };
    container(
        row![
            icon(glyph, 14.0, fg),
            text(style::truncate_width(&notice.text, 430.0, 12.0))
                .size(12)
                .color(fg),
            space().width(Fill),
            button(icon(Icon::Close, 14.0, secondary))
                .on_press(Message::DismissLocalFolderNotice)
                .padding(4.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([8.0, 12.0]))
    .width(Fill)
    .style(move |_| {
        container::Style::default()
            .background(style::color_alpha(tint, 0.12))
            .border(
                Border::default()
                    .color(style::color_alpha(tint, 0.35))
                    .width(1.0)
                    .rounded(8.0),
            )
    })
    .into()
}

fn centered<'a>(
    modal: Element<'a, Message>,
    on_dismiss: Message,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| style::scrim(&palette)),
    )
    .on_press(on_dismiss);
    let modal_shield = mouse_area(modal).on_press(Message::Noop);
    stack![
        backdrop,
        container(modal_shield)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .padding(24.0),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}
