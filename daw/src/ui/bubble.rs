// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The words that come up beside what's pointed at. They're there to help, so they keep out of the
//! way: not over a list that's been opened, and gone once what they're about has been pressed.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::time::{Duration, Instant};
use iced::widget::tooltip::Position;
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, window};

use super::Message;

/// How long something's pointed at first.
const WAIT: Duration = Duration::from_millis(350);
const GAP: f32 = 11.0;
const EDGE: f32 = 5.0;

pub struct Bubble<'a> {
    what: Element<'a, Message>,
    words: Element<'a, Message>,
    at: Position,
}

/// These words, for when this is pointed at.
pub fn bubble<'a>(
    what: impl Into<Element<'a, Message>>,
    words: impl Into<Element<'a, Message>>,
    at: Position,
) -> Element<'a, Message> {
    Element::new(Bubble { what: what.into(), words: words.into(), at })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Away,
    /// pointed at since
    Near(Instant),
    Shown,
    /// pressed: that's enough said, till it's come back to
    Pressed,
}

impl Widget<Message, Theme, Renderer> for Bubble<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.what), Tree::new(&self.words)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[self.what.as_widget(), self.words.as_widget()]);
    }
    fn size(&self) -> Size<Length> {
        self.what.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.what.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.what.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Mouse(_) | Event::Window(window::Event::RedrawRequested(_)) = event {
            let state = tree.state.downcast_mut::<State>();
            let (was, now) = (*state, Instant::now());
            let over = cursor.is_over(layout.bounds());
            *state = match was {
                _ if !over => State::Away,
                _ if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) => State::Pressed,
                State::Away => State::Near(now),
                State::Near(since) if now.duration_since(since) >= WAIT => State::Shown,
                as_it_was => as_it_was,
            };
            if let State::Near(since) = *state {
                shell.request_redraw_at(since + WAIT);
            }
            if (was == State::Shown) != (*state == State::Shown) {
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
        let what = self.what.as_widget_mut();
        what.update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.what.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.what.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.what.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        by: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let shown = *tree.state.downcast_ref::<State>() == State::Shown;
        let [what, words] = &mut tree.children[..] else { return None };
        // (a list that's open is what's wanted, not words about it)
        let list = self.what.as_widget_mut().overlay(what, layout, renderer, viewport, by);
        if list.is_some() || !shown {
            return list;
        }
        let beside = Rectangle { x: layout.position().x + by.x, y: layout.position().y + by.y, ..layout.bounds() };
        Some(overlay::Element::new(Box::new(Words { words: &mut self.words, tree: words, beside, at: self.at })))
    }
}

struct Words<'a, 'b> {
    words: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    beside: Rectangle,
    at: Position,
}

/// Where words of this size go: beside what they're about, and all of them in the window.
fn place(size: Size, beside: Rectangle, at: Position, window: Size) -> Point {
    let (mid_x, mid_y) = (beside.center_x() - size.width / 2.0, beside.center_y() - size.height / 2.0);
    let (over, under) = (beside.y - size.height - GAP, beside.y + beside.height + GAP);
    let (x, y) = match at {
        // (where there's no room on that side, the other: not over what's pointed at)
        Position::Bottom if under + size.height > window.height - EDGE && over >= EDGE => (mid_x, over),
        Position::Bottom => (mid_x, under),
        Position::Left => (beside.x - size.width - GAP, mid_y),
        Position::Right => (beside.x + beside.width + GAP, mid_y),
        _ if over < EDGE && under + size.height <= window.height - EDGE => (mid_x, under),
        _ => (mid_x, over),
    };
    let within = |v: f32, size: f32, all: f32| v.min(all - size - EDGE).max(EDGE);
    Point::new(within(x, size.width, window.width), within(y, size.height, window.height))
}

impl overlay::Overlay<Message, Theme, Renderer> for Words<'_, '_> {
    fn layout(&mut self, renderer: &Renderer, window: Size) -> layout::Node {
        let room = Size::new(window.width - 2.0 * EDGE, window.height - 2.0 * EDGE);
        let node = self.words.as_widget_mut().layout(self.tree, renderer, &layout::Limits::new(Size::ZERO, room));
        let to = place(node.size(), self.beside, self.at, window);
        node.move_to(to)
    }
    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let all = layout.bounds();
        self.words.as_widget().draw(self.tree, renderer, theme, style, layout, cursor, &all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_in_the_window_and_beside_what_theyre_about() {
        let window = Size::new(1100.0, 700.0);
        let size = Size::new(300.0, 40.0);
        for at in [Position::Top, Position::Bottom, Position::Left, Position::Right] {
            for (x, y) in [(0.0, 0.0), (1070.0, 0.0), (0.0, 676.0), (1070.0, 676.0), (500.0, 300.0)] {
                let of = Rectangle::new(Point::new(x, y), Size::new(30.0, 24.0));
                let r = Rectangle::new(place(size, of, at, window), size);
                assert!(
                    r.x >= 0.0 && r.y >= 0.0 && r.x + r.width <= 1100.0 && r.y + r.height <= 700.0,
                    "{at:?} {of:?}: {r:?}"
                );
                if matches!(at, Position::Top | Position::Bottom) {
                    assert!(r.intersection(&of).is_none(), "{at:?} {of:?}: {r:?} is over it");
                }
            }
        }
    }
}
