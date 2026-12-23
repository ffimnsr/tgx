//! Virtualized list view prototype for `iced`.
//!
//! Uses the tested [`VirtualList`] math model to render only the visible row
//! window plus overscan. Top and bottom spacers keep the scrollable content
//! height stable across scroll updates, so `iced` preserves the viewport
//! offset while rows are recycled.

use std::rc::Rc;

use iced::widget::{scrollable, space};
use iced::{Element, Length};

use crate::message_list::VirtualList;
use crate::widgets::keyed_column::KeyedColumn;
use crate::widgets::measure;

pub const VIRTUAL_LIST_ID: &str = "tgx-virtual-list";

pub fn id() -> iced::widget::Id {
    iced::widget::Id::new(VIRTUAL_LIST_ID)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotKey<Key> {
    Top,
    Row(Key),
    Bottom,
}

/// Build a scrollable list that renders only `list.visible_range()` rows.
///
/// `key_for` returns a stable identity for the row so iced can preserve widget
/// state (including shaped text paragraphs) when the visible window shifts.
/// `render_row` is called once per visible row. `on_scroll` receives the
/// absolute vertical viewport offset in pixels.
pub fn view<'a, Message, Key>(
    list: &'a VirtualList,
    key_for: impl Fn(usize) -> Key,
    mut render_row: impl FnMut(usize) -> Element<'a, Message>,
    on_scroll: impl Fn(f32) -> Message + 'a,
    on_measure_row: impl Fn(usize, f32) -> Message + 'a,
    on_measure_viewport: impl Fn(f32) -> Message + 'a,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
    Key: Copy + Eq + 'static,
{
    let range = list.visible_range();
    let top = list.offset_for(range.start);
    let bottom = (list.total_height() - list.offset_for(range.end)).max(0.0);
    let on_measure_row: Rc<dyn Fn(usize, f32) -> Message + 'a> = Rc::new(on_measure_row);

    // Keyed children plus always-present spacers keep each row's widget tree
    // aligned with its message across scroll range shifts and prepends.
    let mut children = Vec::with_capacity(range.len() + 2);
    children.push((SlotKey::Top, space().height(Length::Fixed(top)).into()));
    for index in range.start..range.end {
        let on_measure = Rc::clone(&on_measure_row);
        let row =
            measure::measure_height(render_row(index), list.height_for(index), move |height| {
                on_measure(index, height)
            });
        children.push((SlotKey::Row(key_for(index)), row));
    }
    children.push((
        SlotKey::Bottom,
        space().height(Length::Fixed(bottom)).into(),
    ));

    let scrollable = scrollable(KeyedColumn::new(children).spacing(0.0))
        .id(id())
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(6)
                .scroller_width(6)
                .margin(2),
        ))
        .on_scroll(move |viewport| on_scroll(viewport.absolute_offset().y));

    measure::measure_height(scrollable, list.viewport_height(), on_measure_viewport)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message_list::{DEFAULT_MESSAGE_HEIGHT, DEFAULT_MESSAGE_OVERSCAN};

    fn ten_thousand_rows() -> VirtualList {
        VirtualList::fixed(
            10_000,
            DEFAULT_MESSAGE_HEIGHT,
            720.0,
            DEFAULT_MESSAGE_OVERSCAN,
        )
    }

    #[test]
    fn view_renders_only_the_visible_window_for_ten_thousand_rows() {
        let mut rendered = Vec::new();
        let list = ten_thousand_rows();
        let _element: Element<'_, ()> = view(
            &list,
            |index| index,
            |index| {
                rendered.push(index);
                iced::widget::text(format!("row {index}")).into()
            },
            |_| (),
            |_, _| (),
            |_| (),
        );
        assert_eq!(rendered, (0..list.visible_range().end).collect::<Vec<_>>());
        assert!(rendered.len() <= 24);
    }

    #[test]
    fn view_keeps_spacer_geometry_aligned_with_scroll_offsets() {
        let mut list = ten_thousand_rows();
        list.set_scroll_offset(DEFAULT_MESSAGE_HEIGHT * 5000.0);
        let range = list.visible_range();
        assert_eq!(range.start, 4996);
        assert_eq!(range.end, 5016);
        assert_eq!(
            list.offset_for(range.start),
            4996.0 * DEFAULT_MESSAGE_HEIGHT
        );
        assert!(
            (list.offset_for(range.end) - list.offset_for(range.start))
                - (range.len() as f32 * DEFAULT_MESSAGE_HEIGHT)
                < 0.01
        );
        assert_eq!(list.offset_for(10_000), list.total_height());
    }

    #[test]
    fn ten_thousand_row_widget_window_benchmark() {
        let mut list = VirtualList::fixed(
            10_000,
            DEFAULT_MESSAGE_HEIGHT,
            720.0,
            DEFAULT_MESSAGE_OVERSCAN,
        );
        let started = std::time::Instant::now();
        let frames = 600usize;
        let mut max_rows = 0usize;
        for frame in 0..frames {
            let offset = (frame as f32 * 4096.0) % (list.total_height() - 720.0);
            list.set_scroll_offset(offset);
            let rendered = std::cell::Cell::new(0usize);
            let _element: Element<'_, ()> = view(
                &list,
                |index| index,
                |index| {
                    rendered.set(rendered.get() + 1);
                    iced::widget::text(format!("row {index}")).into()
                },
                |_| (),
                |_, _| (),
                |_| (),
            );
            max_rows = max_rows.max(rendered.get());
        }
        let elapsed = started.elapsed();
        eprintln!(
            "virtual-list iced prototype: {frames} frames, {max_rows} max rows/frame, {:.3} ms total",
            elapsed.as_secs_f64() * 1000.0
        );
        assert!(max_rows <= 24);
    }

    #[test]
    fn prepend_preserves_anchor_within_the_widget_window() {
        let mut list = VirtualList::estimated(10_000, 72.0, 600.0, 4);
        list.set_scroll_offset(72.0 * 5000.0 + 12.0);
        let before = list.anchor();
        let before_range = list.visible_range();
        list.prepend_heights(&vec![72.0; 100]);
        let after = list.anchor();
        let after_range = list.visible_range();
        assert_eq!(after.index, before.index + 100);
        assert!((after.offset - before.offset).abs() < 0.01);
        assert_eq!(after_range.len(), before_range.len());
        assert!(after_range.len() <= 24);
    }
}
