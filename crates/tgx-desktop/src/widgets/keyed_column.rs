//! Vertical column that keeps widget state aligned with stable child keys.
//!
//! `iced_widget::keyed::Column` only searches for changed key indices and does
//! not reconcile child trees by tag or identity. Dynamic lists that shift or
//! reorder rows can therefore reuse the wrong subtree state (or panic when a
//! stateless spacer is diffed against a stateful button). This implementation
//! reorders existing child trees by key before diffing, so shaped text
//! paragraphs and button state stay attached to their row.

use iced::advanced::layout;
use iced::advanced::overlay;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Clipboard, Layout, Shell};
use iced::{Alignment, Element, Event, Length, Padding, Rectangle, Size, Theme, Vector};

#[derive(Debug)]
struct State<Key> {
    keys: Vec<Key>,
}

/// A column that preserves child widget trees by stable key.
pub struct KeyedColumn<'a, Key, Message> {
    keys: Vec<Key>,
    children: Vec<Element<'a, Message>>,
    spacing: f32,
    width: Length,
    height: Length,
    max_width: f32,
    align_items: Alignment,
}

impl<'a, Key, Message> KeyedColumn<'a, Key, Message>
where
    Key: Copy + Eq + 'static,
    Message: 'a,
{
    pub fn new(children: impl IntoIterator<Item = (Key, Element<'a, Message>)>) -> Self {
        let mut keys = Vec::new();
        let mut elements = Vec::new();
        let mut width = Length::Shrink;
        let mut height = Length::Shrink;
        for (key, child) in children {
            let size = child.as_widget().size_hint();
            width = width.enclose(size.width);
            height = height.enclose(size.height);
            keys.push(key);
            elements.push(child);
        }
        Self {
            keys,
            children: elements,
            spacing: 0.0,
            width,
            height,
            max_width: f32::INFINITY,
            align_items: Alignment::Start,
        }
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }
}

impl<'a, Key, Message> From<KeyedColumn<'a, Key, Message>> for Element<'a, Message>
where
    Key: Copy + Eq + 'static,
    Message: 'a,
{
    fn from(column: KeyedColumn<'a, Key, Message>) -> Self {
        Self::new(column)
    }
}

impl<'a, Key, Message> Widget<Message, Theme, iced::Renderer> for KeyedColumn<'a, Key, Message>
where
    Key: Copy + Eq + 'static,
    Message: 'a,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<Key>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            keys: self.keys.clone(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State<Key>>();

        let old_keys = std::mem::take(&mut state.keys);
        let old_children = std::mem::take(children);
        let mut available: Vec<(Key, Tree)> = old_keys.into_iter().zip(old_children).collect();

        let mut merged = Vec::with_capacity(self.children.len());
        for (key, child) in self.keys.iter().copied().zip(self.children.iter()) {
            let existing = available
                .iter()
                .position(|(candidate, _)| *candidate == key)
                .map(|position| available.remove(position).1);
            let mut child_tree = existing.unwrap_or_else(|| Tree::new(child));
            child_tree.diff(child);
            merged.push(child_tree);
        }

        *children = merged;
        state.keys.clone_from(&self.keys);
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let limits = limits.max_width(self.max_width);

        layout::flex::resolve(
            layout::flex::Axis::Vertical,
            renderer,
            &limits,
            self.width,
            self.height,
            Padding::ZERO,
            self.spacing,
            self.align_items,
            &mut self.children,
            &mut tree.children,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.children
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((child, state), layout)| {
                    child
                        .as_widget_mut()
                        .operate(state, layout, renderer, operation);
                });
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((child, state), layout) in self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            child.as_widget_mut().update(
                state, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child
                    .as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((child, state), layout) in self
            .children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            child
                .as_widget()
                .draw(state, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::space;

    #[derive(Debug)]
    struct Marker(u32);

    struct Probe {
        marker: u32,
    }

    impl Probe {
        fn element(marker: u32) -> Element<'static, ()> {
            Element::new(Self { marker })
        }
    }

    impl Widget<(), Theme, iced::Renderer> for Probe {
        fn tag(&self) -> tree::Tag {
            tree::Tag::of::<Marker>()
        }

        fn state(&self) -> tree::State {
            tree::State::new(Marker(self.marker))
        }

        fn size(&self) -> Size<Length> {
            Size::new(Length::Fixed(1.0), Length::Fixed(1.0))
        }

        fn layout(
            &mut self,
            _tree: &mut Tree,
            _renderer: &iced::Renderer,
            _limits: &layout::Limits,
        ) -> layout::Node {
            layout::Node::new(Size::new(1.0, 1.0))
        }

        fn draw(
            &self,
            _tree: &Tree,
            _renderer: &mut iced::Renderer,
            _theme: &Theme,
            _style: &renderer::Style,
            _layout: Layout<'_>,
            _cursor: mouse::Cursor,
            _viewport: &Rectangle,
        ) {
        }
    }

    fn markers(tree: &Tree) -> Vec<u32> {
        tree.children
            .iter()
            .map(|child| child.state.downcast_ref::<Marker>().0)
            .collect()
    }

    #[test]
    fn diff_reorders_and_reuses_child_state_by_key() {
        let first: Element<'_, ()> = KeyedColumn::new([
            (1_u8, Probe::element(101)),
            (2, Probe::element(102)),
            (3, Probe::element(103)),
        ])
        .into();
        let mut tree = Tree::new(&first);
        assert_eq!(markers(&tree), vec![101, 102, 103]);

        let reordered = KeyedColumn::new([
            (3_u8, Probe::element(203)),
            (1, Probe::element(201)),
            (2, Probe::element(202)),
        ]);
        reordered.diff(&mut tree);
        assert_eq!(markers(&tree), vec![103, 101, 102]);

        let inserted = KeyedColumn::new([
            (3_u8, Probe::element(303)),
            (4, Probe::element(304)),
            (1, Probe::element(301)),
            (2, Probe::element(302)),
        ]);
        inserted.diff(&mut tree);
        assert_eq!(markers(&tree), vec![103, 304, 101, 102]);

        let removed = KeyedColumn::new([(1_u8, Probe::element(401)), (2, Probe::element(402))]);
        removed.diff(&mut tree);
        assert_eq!(markers(&tree), vec![101, 102]);
    }

    #[test]
    fn diff_replaces_state_when_widget_tag_changes_for_a_key() {
        let first: Element<'_, ()> = KeyedColumn::new([(1_u8, Probe::element(101))]).into();
        let mut tree = Tree::new(&first);

        let stateless: Element<'_, ()> = space().into();
        let replaced = KeyedColumn::new([(1_u8, stateless)]);
        replaced.diff(&mut tree);
        assert!(matches!(tree.children[0].state, tree::State::None));

        let restored = KeyedColumn::new([(1_u8, Probe::element(501))]);
        restored.diff(&mut tree);
        assert_eq!(markers(&tree), vec![501]);
    }
}
