//! Viewport layout for paged shared-media grids and lists, shared by the
//! info-panel renderer and the thumbnail scheduler.

use std::ops::Range;

use tgx_core::model::{MediaKind, Message as CoreMessage, MessageId, SharedMediaFilter};
use tgx_desktop::message_list::render as render_rich_text;
use tgx_desktop::shared_media_pages::SharedMediaTabState;

use super::style_ui;

pub(super) const GRID_COLUMNS: usize = 3;
pub(super) const GRID_TILE_HEIGHT: f32 = 96.0;
pub(super) const GRID_ROW_GAP: f32 = 3.0;
pub(super) const GRID_ROW_HEIGHT: f32 = GRID_TILE_HEIGHT + GRID_ROW_GAP;
pub(super) const GRID_HORIZONTAL_PADDING: f32 = 8.0;
pub(super) const MONTH_HEADING_HEIGHT: f32 = 34.0;
pub(super) const FILE_ROW_HEIGHT: f32 = 62.0;
pub(super) const LINK_ROW_HEIGHT: f32 = 64.0;
pub(super) const RENDER_OVERSCAN_ROWS: usize = 3;
const THUMBNAIL_OVERSCAN_ROWS: usize = 1;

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

pub(super) fn matches_file_kind(kind: MediaKind) -> bool {
    !matches!(
        kind,
        MediaKind::Link
            | MediaKind::Photo
            | MediaKind::Video
            | MediaKind::Animation
            | MediaKind::Sticker
    )
}

pub(super) fn fallback_viewport_height(window_height: u32) -> f32 {
    (window_height as f32 - 140.0).max(200.0)
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum SharedMediaRowKind {
    Heading(String),
    Grid(Vec<usize>),
    File(usize),
    Link {
        message_index: usize,
        link_index: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct SharedMediaRow {
    pub(super) kind: SharedMediaRowKind,
    pub(super) height: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct SharedMediaLayout {
    pub(super) rows: Vec<SharedMediaRow>,
    pub(super) total_height: f32,
}

impl SharedMediaLayout {
    fn push(&mut self, kind: SharedMediaRowKind, height: f32) {
        self.rows.push(SharedMediaRow { kind, height });
        self.total_height += height;
    }

    pub(super) fn height_before(&self, index: usize) -> f32 {
        self.rows
            .iter()
            .take(index.min(self.rows.len()))
            .map(|row| row.height)
            .sum()
    }

    pub(super) fn visible_range(
        &self,
        scroll_offset: f32,
        viewport_height: f32,
        overscan_rows: usize,
    ) -> Range<usize> {
        if self.rows.is_empty() {
            return 0..0;
        }
        let viewport_height = viewport_height.max(1.0);
        let max_offset = (self.total_height - viewport_height).max(0.0);
        let offset = scroll_offset.clamp(0.0, max_offset);
        let bottom_edge = offset + viewport_height;
        let mut top = 0.0;
        let mut first_visible = None;
        let mut last_visible_exclusive = 0usize;
        for (index, row) in self.rows.iter().enumerate() {
            let bottom = top + row.height;
            if bottom > offset && top < bottom_edge {
                if first_visible.is_none() {
                    first_visible = Some(index);
                }
                last_visible_exclusive = index + 1;
            }
            top = bottom;
        }
        let Some(first) = first_visible else {
            return 0..0;
        };
        let start = first.saturating_sub(overscan_rows);
        let end = (last_visible_exclusive + overscan_rows).min(self.rows.len());
        start..end
    }
}

pub(super) fn build_layout(
    messages: &[CoreMessage],
    filter: SharedMediaFilter,
) -> SharedMediaLayout {
    let mut layout = SharedMediaLayout::default();
    match filter {
        SharedMediaFilter::Photos | SharedMediaFilter::Videos => {
            let videos_only = filter == SharedMediaFilter::Videos;
            let mut current_month: Option<String> = None;
            let mut pending: Vec<usize> = Vec::new();
            for (index, message) in messages.iter().enumerate() {
                let Some(media) = message.media.as_ref() else {
                    continue;
                };
                if !matches_grid_kind(media.kind, videos_only) {
                    continue;
                }
                let month = style_ui::format_month_heading(message.date);
                if current_month.as_deref() != Some(month.as_str()) {
                    if !pending.is_empty() {
                        layout.push(
                            SharedMediaRowKind::Grid(std::mem::take(&mut pending)),
                            GRID_ROW_HEIGHT,
                        );
                    }
                    layout.push(
                        SharedMediaRowKind::Heading(month.clone()),
                        MONTH_HEADING_HEIGHT,
                    );
                    current_month = Some(month);
                }
                pending.push(index);
                if pending.len() == GRID_COLUMNS {
                    layout.push(
                        SharedMediaRowKind::Grid(std::mem::take(&mut pending)),
                        GRID_ROW_HEIGHT,
                    );
                }
            }
            if !pending.is_empty() {
                layout.push(SharedMediaRowKind::Grid(pending), GRID_ROW_HEIGHT);
            }
        }
        SharedMediaFilter::Files => {
            let mut current_month: Option<String> = None;
            for (index, message) in messages.iter().enumerate() {
                let Some(media) = message.media.as_ref() else {
                    continue;
                };
                if !matches_file_kind(media.kind) {
                    continue;
                }
                let month = style_ui::format_month_heading(message.date);
                if current_month.as_deref() != Some(month.as_str()) {
                    layout.push(
                        SharedMediaRowKind::Heading(month.clone()),
                        MONTH_HEADING_HEIGHT,
                    );
                    current_month = Some(month);
                }
                layout.push(SharedMediaRowKind::File(index), FILE_ROW_HEIGHT);
            }
        }
        SharedMediaFilter::Links => {
            let mut current_month: Option<String> = None;
            for (index, message) in messages.iter().enumerate() {
                let links = render_rich_text(&message.text, &message.entities).url_links();
                if links.is_empty() {
                    continue;
                }
                let month = style_ui::format_month_heading(message.date);
                if current_month.as_deref() != Some(month.as_str()) {
                    layout.push(
                        SharedMediaRowKind::Heading(month.clone()),
                        MONTH_HEADING_HEIGHT,
                    );
                    current_month = Some(month);
                }
                for link_index in 0..links.len() {
                    layout.push(
                        SharedMediaRowKind::Link {
                            message_index: index,
                            link_index,
                        },
                        LINK_ROW_HEIGHT,
                    );
                }
            }
        }
    }
    layout
}

/// Grid message ids intersecting the visible info-panel viewport (plus a small
/// row overscan), used to bound thumbnail fetches.
pub(super) fn visible_grid_message_ids(
    tab_state: &SharedMediaTabState,
    filter: SharedMediaFilter,
    scroll_offset: f32,
    viewport_height: f32,
) -> Vec<MessageId> {
    if !matches!(
        filter,
        SharedMediaFilter::Photos | SharedMediaFilter::Videos
    ) {
        return Vec::new();
    }
    let layout = build_layout(&tab_state.messages, filter);
    let range = layout.visible_range(scroll_offset, viewport_height, THUMBNAIL_OVERSCAN_ROWS);
    let mut ids = Vec::new();
    for row in &layout.rows[range] {
        if let SharedMediaRowKind::Grid(indices) = &row.kind {
            for index in indices {
                if let Some(message) = tab_state.messages.get(*index) {
                    ids.push(message.id);
                }
            }
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{Media, MediaId, PeerId, SendState};

    fn photo_message(peer_id: i64, id: i32, date: i64) -> CoreMessage {
        CoreMessage {
            id: MessageId(id),
            peer_id: PeerId(peer_id),
            sender_id: Some(PeerId(peer_id)),
            date,
            edit_date: None,
            text: String::new(),
            entities: Vec::new(),
            media: Some(Media {
                id: MediaId(format!("media-{id}")),
                kind: MediaKind::Photo,
                mime_type: Some("image/jpeg".into()),
                size: Some(1024),
                file_name: None,
                width: Some(640),
                height: Some(480),
                duration: None,
                downloadable: true,
                waveform: None,
            }),
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    fn tab_state(messages: Vec<CoreMessage>) -> SharedMediaTabState {
        let mut tab = SharedMediaTabState {
            messages,
            ..SharedMediaTabState::default()
        };
        tab.media.seed(&tab.messages);
        tab
    }

    #[test]
    fn grid_layout_groups_three_columns_per_row_across_months() {
        let first_month = 1_700_000_000i64;
        let next_month = first_month + 31 * 86_400;
        let messages = vec![
            photo_message(10, 5, next_month),
            photo_message(10, 4, first_month),
            photo_message(10, 3, first_month),
            photo_message(10, 2, first_month),
            photo_message(10, 1, first_month),
        ];
        let layout = build_layout(&messages, SharedMediaFilter::Photos);
        let kinds: Vec<SharedMediaRowKind> =
            layout.rows.iter().map(|row| row.kind.clone()).collect();
        assert_eq!(
            kinds,
            vec![
                SharedMediaRowKind::Heading(style_ui::format_month_heading(next_month)),
                SharedMediaRowKind::Grid(vec![0]),
                SharedMediaRowKind::Heading(style_ui::format_month_heading(first_month)),
                SharedMediaRowKind::Grid(vec![1, 2, 3]),
                SharedMediaRowKind::Grid(vec![4]),
            ]
        );
    }

    #[test]
    fn visible_grid_ids_exclude_rows_outside_viewport() {
        let messages: Vec<CoreMessage> = (0..30)
            .rev()
            .map(|index| photo_message(10, index + 1, 1_700_000_000 + index as i64))
            .collect();
        let tab = tab_state(messages);
        let visible =
            visible_grid_message_ids(&tab, SharedMediaFilter::Photos, 0.0, GRID_ROW_HEIGHT * 2.0);
        // Two visible grid rows (six tiles) plus one overscan row.
        assert_eq!(visible.len(), 9);
        assert_eq!(
            visible[..6].iter().map(|id| id.0).collect::<Vec<_>>(),
            vec![30, 29, 28, 27, 26, 25]
        );

        let scrolled = visible_grid_message_ids(
            &tab,
            SharedMediaFilter::Photos,
            GRID_ROW_HEIGHT * 5.0,
            GRID_ROW_HEIGHT * 2.0,
        );
        assert!(!scrolled.is_empty());
        assert!(!scrolled.contains(&MessageId(30)));
    }
}
