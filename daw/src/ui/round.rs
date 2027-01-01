// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Going round the window without a mouse: F6 begins, Tab goes on and Shift+Tab back, Enter
//! presses, and the arrows turn. With a screen reader it's there from the start. `say` is what
//! finds the controls.

use iced::advanced::widget::operate;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::widget::stack;
use iced::{Element, Fill, Point, Rectangle, Renderer, Size, Task, Theme};

use super::places::Place;
use super::say::{Ask, Node, Role, Talk, ask, look};
use super::style::*;
use super::{App, Message};
use crate::reader::{self, Heard};

#[derive(Default)]
pub struct Round {
    /// Tab goes round the window.
    pub on: bool,
    /// The control that's come to.
    pub at: Option<u64>,
    pub seen: Vec<Node>,
    /// How many of the screen's dots there are to one of iced's.
    pub scale: f32,
    told: String,
}

impl Round {
    pub fn now(&self) -> Option<&Node> {
        let at = self.at?;
        self.seen.iter().find(|n| n.key == at)
    }
}

/// The keys that go round, while it's on.
const KEYS: [&str; 9] = ["Tab", "Shift+Tab", "Enter", "Up", "Down", "Left", "Right", "Escape", "F6"];

impl App {
    pub fn going_round(&self) -> bool {
        self.round.on || reader::listening()
    }

    /// Whether a key's for going round, even where something's being typed.
    pub(super) fn round_key(&self, k: &str) -> bool {
        k == "F6" || self.going_round() && matches!(k, "Tab" | "Shift+Tab")
    }

    /// See what there is.
    pub(super) fn look(&self) -> Task<Message> {
        operate(look()).map(Message::Seen)
    }

    /// A key, if it's one for this: what comes of it, or nothing if it's for something else.
    pub(super) fn go_round(&mut self, k: &str) -> Option<Task<Message>> {
        if !KEYS.contains(&k) || self.palette.is_some() {
            return None;
        }
        if k == "F6" && !self.round.on {
            self.round.on = true;
            self.status = "Tab goes round the window, Enter presses, arrows turn. Escape to stop".into();
            return Some(self.look().chain(Task::done(Message::RoundTo(1))));
        }
        if !self.going_round() {
            return None;
        }
        let now = self.round.now().cloned();
        Some(match (k, now) {
            ("Tab", _) => self.round_to(1),
            ("Shift+Tab", _) => self.round_to(-1),
            ("Escape" | "F6", _) if self.round.on && self.menu.is_none() && !self.in_front() => {
                (self.round.on, self.round.at) = (false, None);
                self.status = "Tab shows and hides the panel again".into();
                unfocus()
            }
            ("Enter", Some(n)) if n.role == Role::Choice => self.ask(n.key, Ask::Options),
            ("Enter", Some(n)) => self.ask(n.key, Ask::Press),
            ("Up" | "Right", Some(n)) if n.range.is_some() => self.ask(n.key, Ask::Step(1.0)),
            ("Down" | "Left", Some(n)) if n.range.is_some() => self.ask(n.key, Ask::Step(-1.0)),
            // Down is on through a list, and up is back.
            ("Down", Some(n)) if n.role == Role::Choice => self.ask(n.key, Ask::Step(1.0)),
            ("Up", Some(n)) if n.role == Role::Choice => self.ask(n.key, Ask::Step(-1.0)),
            _ => return None,
        })
    }

    pub(super) fn in_front(&self) -> bool {
        self.export.is_some() || self.bringing.is_some() || self.help.is_some() || self.closing.is_some()
    }

    fn ask(&self, key: u64, a: Ask) -> Task<Message> {
        let name = self.round.seen.iter().find(|n| n.key == key).map(|n| n.name.clone()).unwrap_or_default();
        operate(ask(key, a)).map(move |v| Message::Answered(name.clone(), a, v)).chain(self.look())
    }

    /// To the next control, or the one before, and round again from the end.
    pub(super) fn round_to(&mut self, by: i32) -> Task<Message> {
        let does: Vec<&Node> = self.round.seen.iter().filter(|n| n.does()).collect();
        if does.is_empty() {
            return self.look();
        }
        let typing = does.iter().position(|n| n.typing);
        let at = typing.or_else(|| does.iter().position(|n| Some(n.key) == self.round.at));
        let to = match at {
            Some(i) => (i as i32 + by).rem_euclid(does.len() as i32) as usize,
            None if by > 0 => 0,
            None => does.len() - 1,
        };
        let key = does[to].key;
        self.come_to(key)
    }

    fn come_to(&mut self, key: u64) -> Task<Message> {
        self.round.at = Some(key);
        let Some(n) = self.round.now().cloned() else { return Task::none() };
        self.tell(false);
        let to = if matches!(n.role, Role::Field | Role::Editor) { self.ask(key, Ask::Press) } else { unfocus() };
        if n.scrolls.is_empty() {
            return to;
        }
        // It may be further down the page than can be seen, and then the page is to go there.
        to.chain(operate(super::say::reveal(&n)).discard()).chain(self.look())
    }

    /// What was found when it was looked for.
    pub(super) fn seen(&mut self, nodes: Vec<Node>) {
        let same = nodes == self.round.seen;
        // The control that was come to may have gone: its place is kept.
        if !same
            && let Some(was) = self.round.at.and_then(|k| self.round.seen.iter().position(|n| n.key == k))
            && !nodes.iter().any(|n| Some(n.key) == self.round.at)
        {
            self.round.at = nodes.iter().skip(was).chain(nodes.iter()).find(|n| n.does()).map(|n| n.key);
        }
        if let Some(n) = nodes.iter().find(|n| n.typing) {
            self.round.at = Some(n.key);
        }
        self.round.seen = nodes;
        self.tell(same);
    }

    /// Tell a reader, if there's something new.
    fn tell(&mut self, same: bool) {
        // In a list that's being gone through while typing, it's the line that's come to.
        let line = self.round.seen.iter().find(|n| n.role == Role::Item && n.on == Some(true));
        let at = if self.palette.is_some() { line.map(|n| n.key).or(self.round.at) } else { self.round.at };
        let told = format!("{at:?} {}", self.status);
        if same && told == self.round.told {
            return;
        }
        self.round.told = told;
        reader::tell(reader::tree(
            &self.round.seen,
            at,
            &self.status,
            (self.round.scale.max(0.5) * self.scale_window(self.main)) as f64,
        ));
    }

    /// What a control had to say when it was asked.
    pub(super) fn answered(&mut self, name: String, a: Ask, mut v: Vec<(String, Message)>) -> Task<Message> {
        if a == Ask::Options || a == Ask::Press && v.len() > 1 {
            if v.is_empty() {
                return Task::none();
            }
            self.offer = Some((name, v));
            self.palette = Some((String::new(), 0));
            return iced::widget::operation::focus("palette").chain(self.look());
        }
        let all: Vec<Task<Message>> = v.drain(..).map(|(_, m)| self.update(m)).collect();
        Task::batch(all)
    }

    /// What came from a reader.
    pub(super) fn heard_from_reader(&mut self, h: Heard) -> Task<Message> {
        match h {
            Heard::Here(true) => {
                self.status = "Ready".into();
                self.look()
            }
            Heard::Here(false) => Task::none(),
            Heard::At(k) => self.come_to(k),
            Heard::Asked(k, a) => {
                self.round.at = Some(k);
                self.ask(k, a)
            }
        }
    }

    /// The page, with a line round what's been come to.
    pub(super) fn ringed<'a>(&'a self, page: Element<'a, Message>) -> Element<'a, Message> {
        let ring =
            self.round.now().filter(|_| self.round.on).map(|n| Ring { at: n.bounds, words: n.words(), lit: false });
        // What Find has just come to is lit as well.
        let lit = self.ways.lit().map(|(at, words)| Ring { at, words: words.into(), lit: true });
        let ring = lit.or(ring);
        // Always a layer, so nothing under it forgets itself when it comes and goes.
        stack![page, iced::widget::canvas(ring.unwrap_or_default()).width(Fill).height(Fill)].into()
    }

    /// The clips on the timeline, for a reader: each with where it is in the drawing.
    pub(super) fn clip_words(&self, asked: Option<(usize, Ask)>) -> Vec<(Talk, Rectangle)> {
        let mut out = vec![];
        for r in self.rows().iter().filter(|r| r.lane.is_none()) {
            let Some(t) = self.set.track(r.track) else { continue };
            for c in t.clips.iter().filter(|c| !c.live) {
                let ask = asked.filter(|a| a.0 == out.len()).map(|a| a.1);
                let what = match (&c.audio, c.name.as_str()) {
                    (_, n) if !n.is_empty() => n.to_string(),
                    (Some(_), _) => "Sound clip".into(),
                    _ => "Clip".into(),
                };
                let bar = |b: f64| crate::time::position(&self.set, b).0;
                let id = c.id;
                let mut talk =
                    Talk::new(Role::Item, format!("{what} on {}", t.name)).pressed(ask, || Some(Message::OpenClip(id)));
                talk.value = format!("bar {} to {}", bar(c.start), bar(c.start + c.length));
                talk.about = "Enter opens it".into();
                talk.on = Some(self.selected.contains(&c.id));
                talk.place = Some(Place::Clip(id));
                let x = ((c.start - self.scroll) * self.zoom as f64) as f32;
                out.push((
                    talk,
                    Rectangle::new(Point::new(x, r.y), Size::new((c.length * self.zoom as f64) as f32, r.h)),
                ));
            }
        }
        // And what a script's loops play, which can be made into clips.
        let rows = self.rows();
        for l in self.looped() {
            let row = rows.iter().find(|r| r.lane.is_none() && r.track == l.track);
            let (Some(r), Some(t)) = (row, self.set.track(l.track)) else { continue };
            let ask = asked.filter(|a| a.0 == out.len()).map(|a| a.1);
            let bar = |b: f64| crate::time::position(&self.set, b).0;
            let mut talk = Talk::new(Role::Item, format!("Loops from Wish on {}", t.name))
                .pressed(ask, || Some(Message::OpenLoops(t.id)));
            talk.value = format!("bar {} to {}", bar(l.from), bar(l.to));
            talk.about = "Enter opens them".into();
            let x = ((l.from - self.scroll) * self.zoom as f64) as f32;
            let size = Size::new(((l.to - l.from) * self.zoom as f64) as f32, r.h);
            out.push((talk, Rectangle::new(Point::new(x, r.y), size)));
        }
        out
    }

    /// The clips in the grid, a track at a time.
    pub(super) fn square_words(&self, asked: Option<(usize, Ask)>) -> Vec<(Talk, Rectangle)> {
        let mut out = vec![];
        for (c, t) in super::clips::columns(&self.set).into_iter().enumerate() {
            for (r, scene) in self.set.scenes.iter().enumerate() {
                let Some(s) = t.slots.iter().find(|s| s.scene == scene.id) else { continue };
                let ask = asked.filter(|a| a.0 == out.len()).map(|a| a.1);
                let id = s.clip.id;
                let name = if s.clip.name.is_empty() { "Clip" } else { &s.clip.name };
                let mut talk = Talk::new(Role::Item, format!("{name} on {}", t.name))
                    .pressed(ask, || Some(Message::GridPress(id)));
                talk.value = if scene.name.is_empty() { format!("row {}", r + 1) } else { scene.name.clone() };
                talk.about = "Enter starts it".into();
                talk.on = Some(self.launcher.at == Some((t.id, r)));
                talk.place = Some(Place::Clip(id));
                out.push((talk, super::clips::square(c, r)));
            }
        }
        out
    }

    /// The open clip's notes, in time.
    pub(super) fn note_words(&self, c: &crate::model::Clip, asked: Option<(usize, Ask)>) -> Vec<(Talk, Rectangle)> {
        let pads = self
            .set
            .clip(c.id)
            .filter(|(t, _)| matches!(t.instrument, crate::model::Instrument::Kit { .. }))
            .map(|_| crate::instrument::kit_pads());
        let mut order: Vec<usize> = (0..c.notes.len()).collect();
        order.sort_by(|a, b| {
            c.notes[*a].start.total_cmp(&c.notes[*b].start).then(c.notes[*a].key.cmp(&c.notes[*b].key))
        });
        // More than these would take longer to go through than to play.
        let words = |(at, i): (usize, usize)| {
            let n = &c.notes[i];
            let pad = pads.and_then(|p| p.iter().find(|p| p.0 == n.key));
            let name = pad.map_or_else(|| super::roll::key_name(n.key), |p| p.1.clone());
            let (bar, beat, _) = crate::time::position(&self.set, c.start + n.start);
            let ask = asked.filter(|a| a.0 == at).map(|a| a.1);
            let mut t = Talk::new(Role::Item, name).pressed(ask, || Some(Message::SelectNotes(vec![i])));
            t.value = format!("bar {bar} beat {beat}, {:.2} beats long, {:.0}% hard", n.length, n.velocity * 100.0);
            t.on = Some(self.notes.contains(&i));
            t.about = "Enter chooses it: then the arrows move it".into();
            (t, Rectangle::default())
        };
        order.into_iter().take(1000).enumerate().map(words).collect()
    }
}

fn unfocus() -> Task<Message> {
    operate(iced::advanced::widget::operation::focusable::unfocus())
}

#[derive(Default)]
struct Ring {
    at: Rectangle,
    words: String,
    lit: bool,
}

impl canvas::Program<Message> for Ring {
    type State = ();
    fn draw(&self, _: &(), r: &Renderer, _: &Theme, b: Rectangle, _: iced::mouse::Cursor) -> Vec<Geometry> {
        if self.at.width <= 0.0 {
            return vec![];
        }
        let mut f = Frame::new(r, b.size());
        let at = Path::rounded_rectangle(
            Point::new(self.at.x - 3.0, self.at.y - 3.0),
            Size::new(self.at.width + 6.0, self.at.height + 6.0),
            6.0.into(),
        );
        if self.lit {
            f.fill(&at, alpha(AMBER(), 0.12));
        }
        f.stroke(&at, Stroke::default().with_width(6.0).with_color(alpha(AMBER(), 0.18)));
        f.stroke(&at, Stroke::default().with_width(2.0).with_color(AMBER()));
        // What it is, by it: its name may be only a sign or a picture.
        let wide = self.words.chars().count().min(60) as f32 * 6.6 + 16.0;
        let below = self.at.y + self.at.height + 8.0;
        let y = if below + 22.0 > b.height { self.at.y - 30.0 } else { below };
        let x = self.at.x.clamp(4.0, (b.width - wide - 4.0).max(4.0));
        let bubble = Path::rounded_rectangle(Point::new(x, y), Size::new(wide, 22.0), 6.0.into());
        f.fill(&bubble, ink(iced::color!(0x1a1e29)));
        f.stroke(&bubble, Stroke::default().with_width(1.0).with_color(alpha(AMBER(), 0.6)));
        f.fill_text(canvas::Text {
            content: self.words.chars().take(60).collect(),
            position: Point::new(x + 8.0, y + 4.0),
            color: TEXT(),
            size: 12.0.into(),
            font: SANS,
            ..Default::default()
        });
        vec![f.into_geometry()]
    }
}
