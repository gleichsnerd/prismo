// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Every control says what it is: its kind, name and value, and what it would do if it were
//! pressed or set. That's what a screen reader reads, and what going round with Tab works by.
//!
//! The controls here are iced's own (`button`, `pick_list`, `slider`, `text_input`), made and
//! dressed the same way, but each tells an operation that goes through the window (`Look`)
//! about itself, and answers one that asks something of it (`Do`). Nothing's worked out until
//! it's asked for, so they cost nothing to those who don't need them.

use std::any::Any;
use std::borrow::Borrow;
use std::cell::Cell;
use std::hash::{Hash, Hasher};
use std::ops::RangeInclusive;
use std::rc::Rc;

use iced::advanced::widget::operation::scrollable::AbsoluteOffset;
use iced::advanced::widget::operation::{Focusable, Outcome, Scrollable};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::keyboard::{Event as Pressed, Key as K, key::Named};
use iced::widget as w;
use iced::{Element, Event, Length, Pixels, Rectangle, Renderer, Size, Theme, Vector};

use super::Message;
use super::places::Place;

/// Iced's names for how these look, under the same names as the controls.
pub mod button {
    pub use iced::widget::button::*;
}
pub mod pick_list {
    pub use iced::widget::pick_list::*;
}
pub mod slider {
    pub use iced::widget::slider::*;
}
pub mod text_input {
    pub use iced::widget::text_input::*;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Button,
    Slider,
    /// Something to pick one of.
    Choice,
    Field,
    /// A page of words to write in.
    Editor,
    /// One of a list: a clip, a note, a line of what was found.
    Item,
    Text,
    /// Things that go together, under a name.
    Group,
    /// What's in front of everything else.
    Dialog,
    /// Where a group stops.
    End,
    /// From here to the end is a control's own words, which it's said already.
    Inside,
}

/// What's asked of a control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Press,
    /// What there is to pick from.
    Options,
    Set(f32),
    /// So many steps up or down.
    Step(f32),
}

/// What a control says of itself, and answers.
#[derive(Clone, Debug)]
pub struct Talk {
    pub role: Role,
    pub name: String,
    /// More about it, if there's more to say.
    pub about: String,
    pub value: String,
    pub on: Option<bool>,
    pub off: bool,
    /// Lowest, highest, now
    pub range: Option<(f32, f32, f32)>,
    /// Set by who's listening, to have an answer.
    pub ask: Option<Ask>,
    /// The answer: messages, with words where there's a choice of them.
    pub answer: Option<Vec<(String, Message)>>,
    /// Where Find would say it is, if it can go there.
    pub place: Option<Place>,
}

impl Talk {
    pub fn new(role: Role, name: impl Into<String>) -> Talk {
        Talk {
            role,
            name: name.into(),
            about: String::new(),
            value: String::new(),
            on: None,
            off: false,
            range: None,
            ask: None,
            answer: None,
            place: None,
        }
    }
    /// With what pressing it does, if that's what's asked.
    pub fn pressed(mut self, ask: Option<Ask>, m: impl FnOnce() -> Option<Message>) -> Talk {
        if ask == Some(Ask::Press) {
            self.answer = Some(m().into_iter().map(|m| (String::new(), m)).collect());
        }
        self
    }
}

/// A control as it was found in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The same for the same control from one look to the next.
    pub key: u64,
    pub role: Role,
    pub name: String,
    pub about: String,
    pub value: String,
    pub on: Option<bool>,
    pub off: bool,
    pub range: Option<(f32, f32, f32)>,
    pub bounds: Rectangle,
    /// What it's in that scrolls, by their places among all that do.
    pub scrolls: Vec<u32>,
    /// The group it's in, by its place in the list.
    pub group: Option<usize>,
    /// What's typed goes here.
    pub typing: bool,
}

impl Node {
    /// Whether it can be stopped at, to do something with it.
    pub fn does(&self) -> bool {
        !self.off && !matches!(self.role, Role::Text | Role::Group | Role::Dialog)
    }
    /// All of it in a line.
    pub fn words(&self) -> String {
        let on = match self.on {
            Some(true) => ", on",
            Some(false) => ", off",
            None => "",
        };
        let value = if self.value.is_empty() { String::new() } else { format!(": {}", self.value) };
        format!("{}{value}{on}", self.name)
    }
}

// ---- what goes through the window ------------------------------------------------------------

/// Goes through the window noting everything in it.
#[derive(Default)]
struct Walk {
    inside: bool,
    /// How far what's being gone through is scrolled, and by which of all there are that scroll.
    shift: Vector,
    scrolls: Vec<u32>,
    count: u32,
    /// One that's just been come to: what's gone through next is what's in it.
    coming: Option<Vector>,
    nodes: Vec<Node>,
    open: Vec<usize>,
    seen: std::collections::HashMap<u64, u32>,
}

impl Walk {
    fn comes(&mut self, by: Vector) {
        self.coming = Some(by);
        self.count += 1;
    }

    /// Into something, and whether it's one that scrolls: `leave` takes it back.
    fn enter(&mut self) -> Option<Vector> {
        let by = self.coming.take()?;
        self.scrolls.push(self.count - 1);
        self.shift += by;
        Some(by)
    }

    fn leave(&mut self, by: Option<Vector>) {
        if let Some(by) = by {
            self.scrolls.pop();
            self.shift -= by;
        }
    }

    /// A control's key: what it is and is called, the groups it's in, and which it is of those
    /// that are the same in all that.
    fn key(&mut self, role: Role, name: &str) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        (role, name).hash(&mut h);
        if let Some(g) = self.open.last() {
            self.nodes[*g].key.hash(&mut h);
        }
        let k = h.finish();
        let n = self.seen.entry(k).or_default();
        *n += 1;
        n.hash(&mut h);
        // Nought is the window's own.
        h.finish().max(1)
    }

    fn talk(&mut self, t: &Talk, bounds: Rectangle) -> Option<u64> {
        match t.role {
            Role::End if self.inside => self.inside = false,
            Role::End => drop(self.open.pop()),
            Role::Inside => self.inside = true,
            _ if self.inside => {}
            _ => return Some(self.note(t, bounds)),
        }
        None
    }

    fn note(&mut self, t: &Talk, bounds: Rectangle) -> u64 {
        let group = self.open.last().copied();
        // What's written just before a list or a slider is what it's called.
        let mut name = t.name.clone();
        if name.is_empty()
            && let Some(n) = self.nodes.last()
            && (n.role, n.group) == (Role::Text, group)
        {
            name = n.name.clone();
        }
        #[cfg(debug_assertions)]
        if name.is_empty() {
            NAMELESS.with(|n| n.borrow_mut().push(format!("{:?} at {bounds:?}: {}", t.role, t.value)));
        }
        let key = self.key(t.role, &name);
        if matches!(t.role, Role::Group | Role::Dialog) {
            self.open.push(self.nodes.len());
        }
        self.nodes.push(Node {
            key,
            role: t.role,
            name,
            about: t.about.clone(),
            value: t.value.clone(),
            on: t.on,
            off: t.off,
            range: t.range,
            bounds: bounds - self.shift,
            scrolls: self.scrolls.clone(),
            group,
            typing: false,
        });
        key
    }

    fn text(&mut self, bounds: Rectangle, words: &str) {
        if !words.trim().is_empty() {
            self.talk(&Talk::new(Role::Text, words), bounds);
        }
    }

    /// With something in front, only that.
    fn done(&self) -> Vec<Node> {
        let Some(d) = self.nodes.iter().rposition(|n| n.role == Role::Dialog) else { return self.nodes.clone() };
        let mut keep = vec![None; self.nodes.len()];
        let mut out: Vec<Node> = vec![];
        for (i, n) in self.nodes.iter().enumerate().skip(d) {
            let group = n.group.and_then(|g| keep[g]);
            if i != d && group.is_none() {
                continue;
            }
            keep[i] = Some(out.len());
            out.push(Node { group: if i == d { None } else { group }, ..n.clone() });
        }
        out
    }
}

pub struct Look(Walk);

/// Everything in the window, in order.
pub fn look() -> Look {
    Look(Walk::default())
}

impl Operation<Vec<Node>> for Look {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Vec<Node>>)) {
        let by = self.0.enter();
        operate(self);
        self.0.leave(by);
    }
    fn scrollable(&mut self, _: Option<&Id>, _: Rectangle, _: Rectangle, by: Vector, _: &mut dyn Scrollable) {
        self.0.comes(by);
    }
    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        self.0.text(bounds, text);
    }
    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(t) = state.downcast_ref::<Talk>() {
            self.0.talk(t, bounds);
        }
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused()
            && let Some(n) = self.0.nodes.last_mut()
        {
            n.typing = true;
        }
    }
    fn finish(&self) -> Outcome<Vec<Node>> {
        Outcome::Some(self.0.done())
    }
}

/// Scrolls whatever a control's in till it can be seen.
pub struct Reveal {
    walk: Walk,
    at: Rectangle,
    scrolls: Vec<u32>,
}

pub fn reveal(n: &Node) -> Reveal {
    reveal_at(n.bounds, &n.scrolls)
}

pub fn reveal_at(at: Rectangle, scrolls: &[u32]) -> Reveal {
    Reveal { walk: Walk::default(), at, scrolls: scrolls.to_vec() }
}

/// How far to go for `at..at + long` to be in `from..from + wide`, with a little to spare.
fn further(at: f32, long: f32, from: f32, wide: f32) -> f32 {
    let spare = 12.0f32.min((wide - long).max(0.0) / 2.0);
    let (before, after) = (at - spare - from, at + long + spare - from - wide);
    if before < 0.0 || long > wide { before } else { after.max(0.0) }
}

impl Operation for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let by = self.walk.enter();
        operate(self);
        self.walk.leave(by);
    }
    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        by: Vector,
        state: &mut dyn Scrollable,
    ) {
        let mut now = by;
        if self.scrolls.contains(&self.walk.count) {
            let seen = bounds - self.walk.shift;
            let go = |was: f32, d: f32, all: f32, part: f32| (was + d).clamp(0.0, (all - part).max(0.0)) - was;
            let x = further(self.at.x, self.at.width, seen.x, seen.width);
            let y = further(self.at.y, self.at.height, seen.y, seen.height);
            let d = Vector::new(go(by.x, x, content.width, bounds.width), go(by.y, y, content.height, bounds.height));
            if d != Vector::ZERO {
                state.scroll_by(AbsoluteOffset { x: d.x, y: d.y }, bounds, content);
                self.at = self.at - d;
                now = by + d;
            }
        }
        self.walk.comes(now);
    }
}

/// Goes through the window to one control, and asks something of it.
pub struct Do {
    walk: Walk,
    key: u64,
    ask: Ask,
    /// It was a place to type: that's where typing's to go.
    focus: bool,
    answer: Vec<(String, Message)>,
}

pub fn ask(key: u64, ask: Ask) -> Do {
    Do { walk: Walk::default(), key, ask, focus: false, answer: vec![] }
}

impl Operation<Vec<(String, Message)>> for Do {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Vec<(String, Message)>>)) {
        operate(self);
    }
    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        self.walk.text(bounds, text);
    }
    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        let Some(t) = state.downcast_mut::<Talk>() else { return };
        if let Some(a) = t.answer.take() {
            self.answer = a;
            return;
        }
        if self.walk.talk(t, bounds) == Some(self.key) {
            self.focus = matches!(t.role, Role::Field | Role::Editor);
            t.ask = Some(self.ask);
        }
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if std::mem::take(&mut self.focus) {
            state.focus();
        } else {
            state.unfocus();
        }
    }
    fn finish(&self) -> Outcome<Vec<(String, Message)>> {
        Outcome::Some(self.answer.clone())
    }
}

/// What's looked for in the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Sought {
    Place(Place),
    /// The button that does this, as the message is written out.
    Press(String),
}

/// Where it was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Spotted {
    pub at: Rectangle,
    /// As much of it as isn't scrolled out of sight.
    pub seen: Option<Rectangle>,
    pub scrolls: Vec<u32>,
}

/// Goes through the window for one thing.
pub struct Find {
    walk: Walk,
    sought: Sought,
    /// What's scrolled is only seen in these, one inside another; and the one just come to.
    frames: Vec<Rectangle>,
    coming: Rectangle,
    found: Option<Spotted>,
}

pub fn find(sought: Sought) -> Find {
    Find { walk: Walk::default(), sought, frames: vec![], coming: Rectangle::default(), found: None }
}

impl Find {
    fn note(&mut self, bounds: Rectangle) {
        if self.found.is_none() {
            let at = bounds - self.walk.shift;
            let seen = self.frames.iter().try_fold(at, |r, f| r.intersection(f));
            self.found = Some(Spotted { at, seen, scrolls: self.walk.scrolls.clone() });
        }
    }
}

impl Operation<Option<Spotted>> for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Spotted>>)) {
        let by = self.walk.enter();
        if by.is_some() {
            self.frames.push(self.coming);
        }
        operate(self);
        if by.is_some() {
            self.frames.pop();
        }
        self.walk.leave(by);
    }
    fn scrollable(&mut self, _: Option<&Id>, bounds: Rectangle, _: Rectangle, by: Vector, _: &mut dyn Scrollable) {
        self.coming = bounds - self.walk.shift;
        self.walk.comes(by);
    }
    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(Here(p)) = state.downcast_ref::<Here>() {
            if matches!(&self.sought, Sought::Place(s) if s == p) {
                self.note(bounds);
            }
            return;
        }
        let Some(t) = state.downcast_mut::<Talk>() else { return };
        match &self.sought {
            Sought::Place(s) if t.place.as_ref() == Some(s) => self.note(bounds),
            Sought::Press(does) => match t.answer.take() {
                Some(a) if a.iter().any(|(_, m)| format!("{m:?}") == *does) => self.note(bounds),
                None if self.found.is_none() && t.role == Role::Button && !t.off => t.ask = Some(Ask::Press),
                _ => {}
            },
            _ => {}
        }
    }
    fn finish(&self) -> Outcome<Option<Spotted>> {
        Outcome::Some(self.found.clone())
    }
}

/// Gathers the words inside something.
#[derive(Default)]
struct Words(Vec<String>);
impl Operation for Words {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn text(&mut self, _: Option<&Id>, _: Rectangle, text: &str) {
        self.0.push(text.trim().to_string());
    }
}

// ---- something that speaks ------------------------------------------------------------------

type Says<'a> = Box<dyn Fn(Option<Ask>) -> Talk + 'a>;
type Several<'a> = Box<dyn Fn(Option<(usize, Ask)>) -> Vec<(Talk, Rectangle)> + 'a>;

enum Tells<'a> {
    One(Says<'a>),
    /// It has others in it.
    Around(Role, String),
    /// A drawing with things in it, each with where it is there.
    Many(String, Several<'a>),
    /// It's a row that goes on sideways, and has nothing to say.
    Row,
    /// It's all there is.
    Whole,
    /// It's somewhere Find can go to.
    Here(Place),
}

/// What says where it is.
struct Here(Place);

thread_local! {
    /// Whether a click with Ctrl held is a right click, as Macs have it (but nobody tells iced).
    pub static CTRL_CLICKS: Cell<bool> = const { Cell::new(cfg!(target_os = "macos")) };
    /// Whether Ctrl's down, and whether the button that's down began as such a click.
    static CTRL: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}

/// The right button's event, if this is the left one's with Ctrl held.
fn ctrl_click(event: &Event) -> Option<Event> {
    use iced::mouse::Button::{Left, Right};
    if !CTRL_CLICKS.get() {
        return None;
    }
    let (held, began) = CTRL.get();
    match event {
        Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
            CTRL.set((m.control(), began));
            None
        }
        Event::Mouse(mouse::Event::ButtonPressed(Left)) if held => {
            CTRL.set((held, true));
            Some(Event::Mouse(mouse::Event::ButtonPressed(Right)))
        }
        // Ctrl may have been let go of first.
        Event::Mouse(mouse::Event::ButtonReleased(Left)) if began => {
            CTRL.set((held, false));
            Some(Event::Mouse(mouse::Event::ButtonReleased(Right)))
        }
        _ => None,
    }
}

struct Said<'a> {
    inner: Element<'a, Message>,
    tells: Tells<'a>,
    /// Enter ends the writing in it.
    leaves: bool,
    /// What it is to be left by a click elsewhere, and by Escape.
    left: Option<Message>,
    dropped: Option<Message>,
}

/// Whether what's there has the keys.
struct Focus(bool);

impl Operation for Focus {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.0 |= state.is_focused();
    }
}

/// Takes the keys from whatever has them, and says whether anything did.
struct Leave(bool);

impl Operation for Leave {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.0 = true;
            state.unfocus();
        }
    }
}

fn said<'a>(inner: impl Into<Element<'a, Message>>, tells: Tells<'a>) -> Element<'a, Message> {
    Element::new(Said { inner: inner.into(), tells, leaves: false, left: None, dropped: None })
}

/// Things that go together, under a name.
pub fn group<'a>(name: impl Into<String>, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    said(inner, Tells::Around(Role::Group, name.into()))
}

/// Everything in a window.
pub fn whole<'a>(inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    said(inner, Tells::Whole)
}

/// A row that scrolls sideways, and does by an ordinary mouse's wheel, which only goes up and down.
pub fn sideways<'a>(inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    said(inner, Tells::Row)
}

/// Somewhere Find can go to.
pub fn place<'a>(at: Place, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    said(inner, Tells::Here(at))
}

/// What's in front of everything else.
pub fn dialog<'a>(name: impl Into<String>, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    said(inner, Tells::Around(Role::Dialog, name.into()))
}

/// A drawing, and what's in it. (Asked with a number, it's to answer for that one.)
pub fn many<'a>(
    name: impl Into<String>,
    inner: impl Into<Element<'a, Message>>,
    of: impl Fn(Option<(usize, Ask)>) -> Vec<(Talk, Rectangle)> + 'a,
) -> Element<'a, Message> {
    said(inner, Tells::Many(name.into(), Box::new(of)))
}

/// Anything else that's to speak.
pub fn says<'a>(
    inner: impl Into<Element<'a, Message>>,
    says: impl Fn(Option<Ask>) -> Talk + 'a,
) -> Element<'a, Message> {
    said(inner, Tells::One(Box::new(says)))
}

impl Widget<Message, Theme, Renderer> for Said<'_> {
    fn tag(&self) -> tree::Tag {
        self.inner.as_widget().tag()
    }
    fn state(&self) -> tree::State {
        self.inner.as_widget().state()
    }
    fn children(&self) -> Vec<Tree> {
        self.inner.as_widget().children()
    }
    fn diff(&self, tree: &mut Tree) {
        self.inner.as_widget().diff(tree);
    }
    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.inner.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.inner.as_widget_mut().layout(tree, renderer, limits)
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
        self.inner.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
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
        let right = matches!(self.tells, Tells::Whole).then(|| ctrl_click(event)).flatten();
        let event = right.as_ref().unwrap_or(event);
        let after = match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) => self.left.clone(),
            Event::Keyboard(Pressed::KeyPressed { key: K::Named(Named::Escape), .. }) => self.dropped.clone(),
            _ => None,
        };
        let mut focus = Focus(false);
        if after.is_some() {
            self.inner.as_widget_mut().operate(tree, layout, renderer, &mut focus);
        }
        self.inner.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
        if let (Some(after), true) = (after, focus.0) {
            focus.0 = false;
            self.inner.as_widget_mut().operate(tree, layout, renderer, &mut focus);
            if !focus.0 {
                shell.publish(after);
            }
        }
        // What's in it that scrolls up and down has had its turn; a trackpad goes sideways by itself.
        if let (Tells::Row, Event::Mouse(mouse::Event::WheelScrolled { delta })) = (&self.tells, event)
            && let mouse::ScrollDelta::Lines { x: 0.0, y } = *delta
            && !shell.is_event_captured()
        {
            let across = mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { x: y, y: 0.0 } };
            let inner = self.inner.as_widget_mut();
            inner.update(tree, &Event::Mouse(across), layout, cursor, renderer, clipboard, shell, viewport);
        }
        // The space bar after a name's been written is to play, not for the name.
        if self.leaves && matches!(event, Event::Keyboard(Pressed::KeyPressed { key: K::Named(Named::Enter), .. })) {
            let mut leave = Leave(false);
            self.inner.as_widget_mut().operate(tree, layout, renderer, &mut leave);
            if leave.0 {
                shell.capture_event();
                shell.request_redraw();
            }
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.inner.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, op: &mut dyn Operation) {
        let bounds = layout.bounds();
        match &self.tells {
            Tells::Row | Tells::Whole => self.inner.as_widget_mut().operate(tree, layout, renderer, op),
            Tells::Here(place) => {
                op.custom(None, bounds, &mut Here(place.clone()));
                self.inner.as_widget_mut().operate(tree, layout, renderer, op);
            }
            Tells::Around(role, name) => {
                op.custom(None, bounds, &mut Talk::new(*role, name.clone()));
                op.traverse(&mut |op| self.inner.as_widget_mut().operate(tree, layout, renderer, op));
                op.custom(None, bounds, &mut Talk::new(Role::End, ""));
            }
            Tells::Many(name, of) => {
                op.custom(None, bounds, &mut Talk::new(Role::Group, name.clone()));
                for (i, (mut t, at)) in of(None).into_iter().enumerate() {
                    let at = at + Vector::new(bounds.x, bounds.y);
                    op.custom(None, at, &mut t);
                    if let Some(a) = t.ask.take()
                        && let Some((mut t, _)) = of(Some((i, a))).into_iter().nth(i)
                    {
                        t.answer.get_or_insert_default();
                        op.custom(None, at, &mut t);
                    }
                }
                op.custom(None, bounds, &mut Talk::new(Role::End, ""));
            }
            Tells::One(says) => {
                let mut t = says(None);
                let typed = matches!(t.role, Role::Field | Role::Editor);
                if t.name.is_empty() && !typed {
                    let mut words = Words::default();
                    self.inner.as_widget_mut().operate(tree, layout, renderer, &mut words);
                    t.name = words.0.join(", ");
                }
                // A picture, a sign or a letter: what it does is what it's called.
                if t.name.chars().count() < 3 && !t.about.is_empty() {
                    let all = std::mem::take(&mut t.about);
                    let (short, rest) = all.split_once([':', '.', ',']).unwrap_or((&all, ""));
                    (t.name, t.about) = (short.trim().into(), rest.trim().into());
                }
                op.custom(None, bounds, &mut t);
                if let Some(a) = t.ask.take() {
                    let mut t = says(Some(a));
                    t.answer.get_or_insert_default();
                    op.custom(None, bounds, &mut t);
                }
                // What's in it is there for whoever else looks, and to be typed in.
                op.custom(None, bounds, &mut Talk::new(Role::Inside, ""));
                self.inner.as_widget_mut().operate(tree, layout, renderer, op);
                op.custom(None, bounds, &mut Talk::new(Role::End, ""));
            }
        }
    }
}

#[cfg(debug_assertions)]
thread_local! {
    static NAMELESS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
}

/// The controls looked at so far on this thread that have no name.
#[cfg(debug_assertions)]
pub fn nameless() -> Vec<String> {
    NAMELESS.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

// ---- iced's controls, that speak -------------------------------------------------------------

/// Hands a control's dress on to iced's own.
macro_rules! dressed {
    ($($name:ident($($arg:ident: $t:ty),*)),* $(,)?) => {
        $(pub fn $name(mut self, $($arg: $t),*) -> Self {
            self.inner = self.inner.$name($($arg),*);
            self
        })*
    };
}

pub struct Button<'a> {
    inner: w::Button<'a, Message>,
    press: Option<Message>,
    name: String,
    about: String,
    on: Option<bool>,
    item: bool,
}

pub fn button<'a>(content: impl Into<Element<'a, Message>>) -> Button<'a> {
    Button { inner: w::button(content), press: None, name: String::new(), about: String::new(), on: None, item: false }
}

impl<'a> Button<'a> {
    dressed!(
        width(v: impl Into<Length>),
        height(v: impl Into<Length>),
        padding(v: impl Into<iced::Padding>),
        clip(v: bool)
    );
    pub fn style(mut self, f: impl Fn(&Theme, w::button::Status) -> w::button::Style + 'a) -> Self {
        self.inner = self.inner.style(f);
        self
    }
    pub fn on_press(mut self, m: Message) -> Self {
        self.inner = self.inner.on_press(m.clone());
        self.press = Some(m);
        self
    }
    pub fn on_press_maybe(self, m: Option<Message>) -> Self {
        match m {
            Some(m) => self.on_press(m),
            None => self,
        }
    }
    /// What it's called, where what's written on it doesn't say.
    pub fn named(mut self, n: impl Into<String>) -> Self {
        self.name = n.into();
        self
    }
    pub fn about(mut self, n: impl Into<String>) -> Self {
        self.about = n.into();
        self
    }
    /// It stays on or off.
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }
    /// It's one of a list, and whether it's the one that's picked.
    pub fn item(mut self, on: bool) -> Self {
        (self.item, self.on) = (true, Some(on));
        self
    }
}

impl<'a> From<Button<'a>> for Element<'a, Message> {
    fn from(b: Button<'a>) -> Self {
        let Button { inner, press, name, about, on, item } = b;
        says(inner, move |ask| Talk {
            about: about.clone(),
            on,
            off: press.is_none(),
            ..Talk::new(if item { Role::Item } else { Role::Button }, name.clone()).pressed(ask, || press.clone())
        })
    }
}

/// What there is to pick from, held by both the list and what it says.
pub struct Shared<L>(Rc<L>);
impl<T, L: Borrow<[T]>> Borrow<[T]> for Shared<L> {
    fn borrow(&self) -> &[T] {
        (*self.0).borrow()
    }
}

pub struct PickList<'a, T, L, V>
where
    T: ToString + PartialEq + Clone,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
{
    inner: w::PickList<'a, T, Shared<L>, V, Message>,
    options: Rc<L>,
    now: String,
    /// Which of them that is (it may be worded another way there).
    at: Option<usize>,
    pick: Rc<dyn Fn(T) -> Message + 'a>,
    name: String,
}

pub fn pick_list<'a, T, L, V>(
    options: L,
    selected: Option<V>,
    pick: impl Fn(T) -> Message + 'a,
) -> PickList<'a, T, L, V>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
{
    let options = Rc::new(options);
    let now = selected.as_ref().map(|v| v.borrow().to_string()).unwrap_or_default();
    let at = selected.as_ref().and_then(|v| (*options).borrow().iter().position(|o: &T| o == v.borrow()));
    let pick: Rc<dyn Fn(T) -> Message + 'a> = Rc::new(pick);
    let does = pick.clone();
    PickList {
        inner: w::pick_list(Shared(options.clone()), selected, move |t| does(t)),
        options,
        now,
        at,
        pick,
        name: String::new(),
    }
}

impl<'a, T, L, V> PickList<'a, T, L, V>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
{
    dressed!(
        width(v: impl Into<Length>),
        padding(v: impl Into<iced::Padding>),
        text_size(v: impl Into<Pixels>),
        font(v: iced::Font),
        menu_height(v: impl Into<Length>),
        handle(v: w::pick_list::Handle<iced::Font>),
    );
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        let p = p.into();
        if self.name.is_empty() {
            self.name = p.clone();
        }
        self.inner = self.inner.placeholder(p);
        self
    }
    pub fn style(mut self, f: impl Fn(&Theme, w::pick_list::Status) -> w::pick_list::Style + 'a) -> Self {
        self.inner = self.inner.style(f);
        self
    }
    pub fn menu_style(mut self, f: impl Fn(&Theme) -> iced::overlay::menu::Style + 'a) -> Self {
        self.inner = self.inner.menu_style(f);
        self
    }
    pub fn named(mut self, n: impl Into<String>) -> Self {
        self.name = n.into();
        self
    }
}

impl<'a, T, L, V> From<PickList<'a, T, L, V>> for Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
{
    fn from(p: PickList<'a, T, L, V>) -> Self {
        let PickList { inner, options, now, at: chosen, pick, name } = p;
        says(inner, move |ask| {
            let mut t = Talk { value: now.clone(), ..Talk::new(Role::Choice, name.clone()) };
            let all = || -> &[T] { (*options).borrow() };
            t.answer = match ask {
                Some(Ask::Press | Ask::Options) => {
                    Some(all().iter().map(|o| (o.to_string(), pick(o.clone()))).collect())
                }
                // The next one along.
                Some(Ask::Step(by)) => {
                    let at = chosen.map_or(-1, |i| i as i32);
                    let to = (at + if by > 0.0 { 1 } else { -1 }).clamp(0, (all().len() as i32 - 1).max(0));
                    Some(
                        all()
                            .get(to as usize)
                            .filter(|_| to != at)
                            .map(|o| (String::new(), pick(o.clone())))
                            .into_iter()
                            .collect(),
                    )
                }
                _ => None,
            };
            t
        })
    }
}

pub struct TextField<'a> {
    inner: w::TextInput<'a, Message>,
    name: String,
    value: String,
    stays: bool,
    left: Option<Message>,
    dropped: Option<Message>,
}

pub fn text_input<'a>(placeholder: &str, value: &str) -> TextField<'a> {
    TextField {
        inner: w::text_input(placeholder, value),
        name: placeholder.into(),
        value: value.into(),
        stays: false,
        left: None,
        dropped: None,
    }
}

impl<'a> TextField<'a> {
    dressed!(
        id(v: impl Into<Id>),
        width(v: impl Into<Length>),
        padding(v: impl Into<iced::Padding>),
        size(v: impl Into<Pixels>),
        font(v: iced::Font),
        align_x(v: impl Into<iced::alignment::Horizontal>),
        on_submit(v: Message),
    );
    /// What it is to click elsewhere while writing here, and to press Escape.
    pub fn on_leave(mut self, left: Message, dropped: Message) -> Self {
        (self.left, self.dropped) = (Some(left), Some(dropped));
        self
    }
    /// What Escape is while writing here, if it's to do more than let go of the keys.
    pub fn on_escape(mut self, m: Message) -> Self {
        self.dropped = Some(m);
        self
    }
    /// Enter leaves the keys here: there's another line to come.
    pub fn stays(mut self) -> Self {
        self.stays = true;
        self
    }
    pub fn on_input(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.inner = self.inner.on_input(f);
        self
    }
    pub fn style(mut self, f: impl Fn(&Theme, w::text_input::Status) -> w::text_input::Style + 'a) -> Self {
        self.inner = self.inner.style(f);
        self
    }
    pub fn named(mut self, n: impl Into<String>) -> Self {
        self.name = n.into();
        self
    }
}

impl<'a> From<TextField<'a>> for Element<'a, Message> {
    fn from(t: TextField<'a>) -> Self {
        let TextField { inner, name, value, stays, left, dropped } = t;
        let tells =
            Tells::One(Box::new(move |_| Talk { value: value.clone(), ..Talk::new(Role::Field, name.clone()) }));
        Element::new(Said { inner: inner.into(), tells, leaves: !stays, left, dropped })
    }
}

/// A page of words that's written in.
pub fn page<'a>(
    name: &'static str,
    words: &'a w::text_editor::Content,
    inner: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    says(inner, move |_| Talk { value: words.text(), ..Talk::new(Role::Editor, name) })
}

/// How a slider's told apart from its fellows, and read.
struct Dial<'a> {
    range: (f32, f32),
    now: f32,
    step: f32,
    set: Rc<dyn Fn(f32) -> Message + 'a>,
    release: Option<Message>,
    name: String,
    shows: Box<dyn Fn(f32) -> String + 'a>,
    /// Where a double click puts it back to.
    rest: Option<f32>,
}

/// A slider that a double click puts back to where it rests, as it does a knob.
struct Twice<'a> {
    inner: Element<'a, Message>,
    back: Vec<Message>,
}

impl Widget<Message, Theme, Renderer> for Twice<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Option<super::widgets::Click>>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(None::<super::widgets::Click>)
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.inner));
    }
    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.inner.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.inner.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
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
        self.inner.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.inner.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(p) = cursor.position_over(layout.bounds())
        {
            let last = tree.state.downcast_mut::<Option<super::widgets::Click>>();
            let click = super::widgets::Click::new(p, *last);
            *last = Some(click);
            if click.double {
                self.back.iter().for_each(|m| shell.publish(m.clone()));
                shell.capture_event();
                return;
            }
        }
        let inner = self.inner.as_widget_mut();
        inner.update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }
}

impl<'a> Dial<'a> {
    fn new(range: &RangeInclusive<f32>, now: f32, set: Rc<dyn Fn(f32) -> Message + 'a>) -> Dial<'a> {
        let range = (*range.start(), *range.end());
        Dial {
            range,
            now,
            step: (range.1 - range.0) / 40.0,
            set,
            release: None,
            name: String::new(),
            shows: Box::new(|v| format!("{v:.2}")),
            // One that goes as far either way rests in the middle.
            rest: (range.0 == -range.1).then_some(0.0),
        }
    }
    fn over(self, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        let inner = match self.rest {
            Some(v) => {
                let back = [Some((self.set)(v)), self.release.clone()].into_iter().flatten().collect();
                Element::new(Twice { inner: inner.into(), back })
            }
            None => inner.into(),
        };
        says(inner, move |ask| {
            let mut t = Talk {
                value: (self.shows)(self.now),
                range: Some((self.range.0, self.range.1, self.now)),
                ..Talk::new(Role::Slider, self.name.clone())
            };
            let to = match ask {
                Some(Ask::Set(v)) => Some(v),
                Some(Ask::Step(n)) => Some(self.now + n * self.step),
                _ => None,
            };
            t.answer = to.map(|v| {
                let set = (self.set)(v.clamp(self.range.0, self.range.1));
                [Some(set), self.release.clone()].into_iter().flatten().map(|m| (String::new(), m)).collect()
            });
            t
        })
    }
}

macro_rules! sliders {
    ($ty:ident, $make:ident, $iced:ident, $($size:ident: $st:ty),*) => {
        pub struct $ty<'a> {
            inner: w::$iced<'a, f32, Message>,
            dial: Dial<'a>,
        }
        pub fn $make<'a>(range: RangeInclusive<f32>, now: f32, set: impl Fn(f32) -> Message + 'a) -> $ty<'a> {
            let set: Rc<dyn Fn(f32) -> Message + 'a> = Rc::new(set);
            let does = set.clone();
            $ty { dial: Dial::new(&range, now, set), inner: w::$make(range, now, move |v| does(v)) }
        }
        impl<'a> $ty<'a> {
            dressed!($($size(v: $st)),*);
            pub fn style(mut self, f: impl Fn(&Theme, w::slider::Status) -> w::slider::Style + 'a) -> Self {
                self.inner = self.inner.style(f);
                self
            }
            pub fn step(mut self, s: f32) -> Self {
                // A step fine enough for a hand is too fine for a key.
                self.dial.step = self.dial.step.max(s);
                self.inner = self.inner.step(s);
                self
            }
            pub fn on_release(mut self, m: Message) -> Self {
                self.dial.release = Some(m.clone());
                self.inner = self.inner.on_release(m);
                self
            }
            pub fn named(mut self, n: impl Into<String>) -> Self {
                self.dial.name = n.into();
                self
            }
            /// Where a double click puts it back to.
            pub fn rests(mut self, at: f32) -> Self {
                self.dial.rest = Some(at);
                self
            }
            /// How its value's said.
            pub fn shows(mut self, f: impl Fn(f32) -> String + 'a) -> Self {
                self.dial.shows = Box::new(f);
                self
            }
        }
        impl<'a> From<$ty<'a>> for Element<'a, Message> {
            fn from(s: $ty<'a>) -> Self {
                s.dial.over(s.inner)
            }
        }
    };
}
sliders!(Slider, slider, Slider, width: impl Into<Length>, height: impl Into<Pixels>);
sliders!(Fader, vertical_slider, VerticalSlider, width: impl Into<Pixels>, height: impl Into<Length>);

/// How loud, in decibels.
pub fn db(v: f32) -> String {
    if v <= -60.0 { "silent".into() } else { format!("{v:+.1} decibels") }
}

/// Where between left and right.
pub fn side(v: f32) -> String {
    match (v * 100.0).round() as i32 {
        0 => "middle".into(),
        n if n < 0 => format!("{}% left", -n),
        n => format!("{n}% right"),
    }
}

/// How early or late, in milliseconds.
pub fn early_or_late(ms: f32) -> String {
    match ms.round() as i32 {
        0 => "as written".into(),
        n if n < 0 => format!("{} ms early", -n),
        n => format!("{n} ms late"),
    }
}

pub fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}
