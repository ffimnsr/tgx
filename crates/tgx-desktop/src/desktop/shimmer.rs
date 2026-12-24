//! Shimmering media skeleton placeholders and their animation timing.

use std::time::Duration;

use iced::widget::{container, space};
use iced::{gradient, Background, Border, Color, Element, Length, Radians};
use tgx_core::model::MediaKind;
use tgx_desktop::message_list::{MediaViewState, MessageBubble, MessageListItem};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::Screen;

use super::image_cache::{global_image_cache, STICKER_MAX_DIM, THUMB_MAX_DIM};
use super::{Desktop, Message};

pub(super) const TICK_INTERVAL: Duration = Duration::from_millis(60);
const CYCLE_FRAMES: u32 = 20;
const BAND_HALF_WIDTH: f32 = 0.13;

pub(super) fn frame_phase(frame: u32) -> f32 {
    (frame % CYCLE_FRAMES) as f32 / CYCLE_FRAMES as f32
}

pub(super) fn supports_preview(kind: MediaKind) -> bool {
    matches!(
        kind,
        MediaKind::Photo
            | MediaKind::Document
            | MediaKind::Video
            | MediaKind::Animation
            | MediaKind::VideoNote
            | MediaKind::Sticker
    )
}

fn preview_max_dim(kind: MediaKind) -> u32 {
    if kind == MediaKind::Sticker {
        STICKER_MAX_DIM
    } else {
        THUMB_MAX_DIM
    }
}

/// True while an inline media preview is still waiting for its thumbnail file
/// or for off-thread RGBA decoding. Failed decodes and unavailable thumbnails
/// settle to a static skeleton instead of shimmering forever.
pub(super) fn preview_loading(media: &MediaViewState) -> bool {
    if !supports_preview(media.kind) {
        return false;
    }
    match media.preview_path() {
        Some(path) => {
            let cache = global_image_cache();
            let max_dim = preview_max_dim(media.kind);
            !cache.is_ready(path, max_dim) && !cache.is_failed(path, max_dim)
        }
        None => !media.thumbnail_unavailable,
    }
}

pub(super) fn media_skeleton<'a>(
    width: Length,
    height: Length,
    palette: ThemePalette,
    phase: f32,
    loading: bool,
    radius: f32,
) -> Element<'a, Message> {
    let base = base_color(palette);
    let background = if loading {
        Background::Gradient(iced::Gradient::Linear(shimmer_linear(
            base,
            highlight_color(palette),
            phase,
        )))
    } else {
        Background::Color(base)
    };
    container(space())
        .width(width)
        .height(height)
        .style(move |_| container::Style {
            background: Some(background),
            border: Border::default().rounded(radius),
            ..container::Style::default()
        })
        .into()
}

fn base_color(palette: ThemePalette) -> Color {
    if super::style::is_dark(&palette) {
        Color::from_rgb(0.22, 0.26, 0.31)
    } else {
        Color::from_rgb(0.82, 0.84, 0.86)
    }
}

fn highlight_color(palette: ThemePalette) -> Color {
    if super::style::is_dark(&palette) {
        Color::from_rgb(0.33, 0.39, 0.46)
    } else {
        Color::from_rgb(0.94, 0.95, 0.96)
    }
}

fn shimmer_linear(base: Color, highlight: Color, phase: f32) -> gradient::Linear {
    let center = phase.clamp(0.0, 1.0);
    let mut stops: Vec<(f32, Color)> = vec![(0.0, base), (1.0, base)];
    for (offset, color) in [
        (center - BAND_HALF_WIDTH, base),
        (center, highlight),
        (center + BAND_HALF_WIDTH, base),
    ] {
        if offset > 0.0 && offset < 1.0 {
            stops.push((offset, color));
        }
    }
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    stops.dedup_by(|a, b| (a.0 - b.0).abs() < f32::EPSILON);

    let mut linear = gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2));
    for (offset, color) in stops {
        linear = linear.add_stop(offset, color);
    }
    linear
}

fn bubble_loading(bubble: &MessageBubble) -> bool {
    bubble.media.as_ref().is_some_and(preview_loading)
}

fn item_loading(item: &MessageListItem) -> bool {
    match item {
        MessageListItem::Message(bubble) => bubble_loading(bubble),
        MessageListItem::Album { bubbles, .. } => bubbles.iter().any(bubble_loading),
        MessageListItem::DateSeparator { .. } | MessageListItem::Service { .. } => false,
    }
}

impl Desktop {
    pub(super) fn shimmer_phase(&self) -> f32 {
        frame_phase(self.shimmer_frame)
    }

    pub(super) fn advance_shimmer(&mut self) {
        self.shimmer_frame = self.shimmer_frame.wrapping_add(1);
    }

    pub(super) fn needs_shimmer_tick(&self) -> bool {
        let Some(app) = self.app.as_ref() else {
            return false;
        };
        if app.screen != Screen::Main {
            return false;
        }
        let range = self.message_scroll.visible_range();
        let Some(items) = self.message_items.get(range.start..range.end) else {
            return false;
        };
        items.iter().any(item_loading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shimmer_phase_cycles_and_stays_unit_range() {
        assert_eq!(frame_phase(0), 0.0);
        assert_eq!(frame_phase(CYCLE_FRAMES), 0.0);
        for frame in 0..CYCLE_FRAMES {
            let phase = frame_phase(frame);
            assert!((0.0..1.0).contains(&phase));
        }
    }

    #[test]
    fn shimmer_gradient_moves_highlight_stop_with_phase() {
        let base = Color::from_rgb(0.2, 0.2, 0.2);
        let highlight = Color::from_rgb(0.8, 0.8, 0.8);
        let early = shimmer_linear(base, highlight, 0.25);
        let late = shimmer_linear(base, highlight, 0.75);
        let early_pos = early
            .stops
            .iter()
            .flatten()
            .find(|stop| stop.color == highlight)
            .map(|stop| stop.offset)
            .expect("highlight stop");
        let late_pos = late
            .stops
            .iter()
            .flatten()
            .find(|stop| stop.color == highlight)
            .map(|stop| stop.offset)
            .expect("highlight stop");
        assert!((early_pos - 0.25).abs() < 0.001);
        assert!((late_pos - 0.75).abs() < 0.001);
        assert!(late_pos > early_pos);
    }

    #[test]
    fn only_previewable_media_supports_shimmer() {
        assert!(supports_preview(MediaKind::Photo));
        assert!(supports_preview(MediaKind::Document));
        assert!(supports_preview(MediaKind::VideoNote));
        assert!(!supports_preview(MediaKind::Audio));
        assert!(!supports_preview(MediaKind::Voice));
        assert!(!supports_preview(MediaKind::Unknown));
    }
}
