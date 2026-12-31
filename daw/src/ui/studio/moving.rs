// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What moves by itself in the Studio, and the sheet a movement is drawn on.

use iced::widget::{Space, column, container, row};
use iced::{Alignment, Color, Element, Fill};

use super::{Choice, LISTED, WIDE};
use crate::model::Track;
use crate::studio::{self, Page, effects, mover, shapes};
use crate::ui::neon::*;
use crate::ui::say::pick_list;
use crate::ui::shaping::{ShapeDo, Sheet};
use crate::ui::{App, Message};

impl App {
    /// The dial that has what moves it shown: the one that was chosen, if it's there and can be moved.
    pub(super) fn moving_to(&self) -> Option<mover::To> {
        let (t, page) = (self.bench()?, self.page()?);
        let to = |i| mover::to(&t.instrument, page, self.part(page), i);
        to(self.studio.moves).or_else(|| (0..4).find_map(to))
    }

    /// The LFO whose way of going is being drawn.
    pub(super) fn shaping(&self) -> Option<usize> {
        let i = &self.bench().filter(|_| self.studio.drawing)?.instrument;
        let l = if self.page()? == Page::Motion { 1 } else { mover::lfo(i, self.moving_to()?)? };
        (studio::at(i, &format!("lfo{l}_shape")) == shapes::DRAWN).then_some(l)
    }

    pub(in crate::ui) fn studio_shape(&mut self, what: ShapeDo) {
        let Some((id, inst)) = self.bench().map(|t| (t.id, t.instrument.clone())) else { return };
        let mut put = |l: usize, points: &[f32]| {
            let shape = shapes::kept(l, points);
            self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.instrument.set_shape(shape);
                }
            });
            self.hear_turning();
        };
        match what {
            ShapeDo::Open(l) => {
                (self.studio.drawing, self.studio.editing) = (true, false);
                let v = shapes::drawn(&inst, l);
                if !v.is_empty() {
                    self.studio_set(v);
                }
            }
            ShapeDo::Close => self.studio.drawing = false,
            ShapeDo::Put(l, points) => put(l, &points),
            ShapeDo::Use(l, name) => put(l, &shapes::made(name, &shapes::points(&inst, l))),
            ShapeDo::Steps(n) => self.studio.steps = n,
            ShapeDo::Once(l, on) => self.studio_set(shapes::set_once(l, on)),
        }
    }

    /// The page to draw how something moves on.
    pub(super) fn shape_sheet(&self, t: &Track, l: usize, notes: &[(u8, f32, f32)], time: f32, c: Color) -> Sheet {
        let i = &t.instrument;
        let once = shapes::once(i, l);
        let age = notes.iter().map(|n| n.1).fold(f32::INFINITY, f32::min);
        let round = |t: f32| t * mover::speed(i, l, self.set.tempo) + studio::at(i, &format!("lfo{l}_phase"));
        let now = match (age.is_finite(), once) {
            (true, true) => Some(round(age).min(1.0)),
            (true, false) => Some(round(age).rem_euclid(1.0)),
            (false, false) => Some(round(time).rem_euclid(1.0)),
            (false, true) => None,
        };
        let ends = match self.moving_to().filter(|_| self.page() != Some(Page::Motion)) {
            Some(to) => (format!("{} as far as it goes", to.name), format!("{} where its dial is", to.name)),
            None => ("Up".into(), "Down. The middle is where it was".into()),
        };
        let (steps, straight) = (self.studio.steps, self.studio.straight);
        Sheet { lfo: l, shape: shapes::points(i, l), steps, straight, now, ends, once, hue: c }
    }

    /// What there is to draw it with.
    pub(super) fn sheet_tools<'a>(
        &self,
        r: iced::widget::Row<'a, Message>,
        l: usize,
        c: Color,
    ) -> Element<'a, Message> {
        let ask = Message::StudioShape;
        let mut r = r;
        for n in shapes::STEPS {
            let name = if n == 0 { "Smooth".to_string() } else { format!("{n} steps") };
            r = r.push(word(name, self.studio.steps == n, c, ask(ShapeDo::Steps(n))));
        }
        let begin = pick_list(shapes::SHAPES.to_vec(), None::<&'static str>, move |s| ask(ShapeDo::Use(l, s)))
            .named("Use a shape")
            .placeholder("Use a shape")
            .text_size(14)
            .padding([4, 6])
            .width(150)
            .style(plain(WHITE))
            .menu_style(drop);
        let once = self.bench().is_some_and(|t| shapes::once(&t.instrument, l));
        r.push(Space::new().width(6))
            .push(crate::ui::tips::tip(
                begin,
                "Begin from a shape that's made already",
                "",
                iced::widget::tooltip::Position::Top,
            ))
            .push(word("Over and over", !once, c, ask(ShapeDo::Once(l, false))))
            .push(word("Once a note", once, c, ask(ShapeDo::Once(l, true))))
            .push(Space::new().width(6))
            .push(word("Done", true, c, ask(ShapeDo::Close)))
            .into()
    }

    /// Everything else that moves by itself, to go to.
    pub(super) fn also_moving(&self, t: &Track) -> Option<Element<'_, Message>> {
        let i = &t.instrument;
        let mut r = row![container(label("Also moving")).padding([7, 0])].spacing(20);
        let mut any = false;
        let mut seen = vec![];
        for page in [Page::Wave, Page::Light, Page::Shape, Page::Space, Page::Effects] {
            let parts: Vec<usize> = match page {
                Page::Wave => (0..3).filter(|o| studio::waves::there(i, *o)).collect(),
                Page::Light if studio::two_filters(i) => vec![0, 1],
                Page::Effects => effects::chain(i),
                _ => vec![0],
            };
            for (o, k) in parts.iter().flat_map(|o| (0..=studio::waves::MORPH).map(move |k| (*o, k))) {
                let Some(to) = mover::to(i, page, o, k) else { continue };
                if matches!(mover::mover(i, to), mover::Mover::Nothing | mover::Mover::Round(1)) {
                    continue;
                }
                // Space's are effects too.
                if seen.contains(&to.turns()) {
                    continue;
                }
                seen.push(to.turns());
                let name = match parts.len() {
                    _ if page == Page::Effects => format!("{} {}", effects::name(i, o), to.name.to_lowercase()),
                    1 => to.name.to_string(),
                    _ if page == Page::Light => format!("{} {}", to.name, o + 1),
                    _ => format!("{} {}", to.name, studio::waves::NAMES[o]),
                };
                (any, r) = (true, r.push(word_in(name, hue(page), Message::StudioGo(page, o, k))));
            }
        }
        any.then(|| r.wrap().into())
    }

    /// What moves a dial by itself, and dials for how.
    pub(super) fn mover(&self, t: &Track, to: mover::To, c: Color) -> Element<'_, Message> {
        let (narrow, o) = (self.size.0 < WIDE, self.osc());
        let waves = self.page() == Some(Page::Wave) && to.name == "Wave";
        let words = |all: Vec<mover::Word>| {
            let mut r = row![].spacing(if narrow { 10 } else { 20 });
            for (name, about, on, v) in all {
                r = r.push(word(name, on, c, Message::StudioMover(about, v)));
            }
            r
        };
        let says = if narrow { format!("{} moved by", to.name) } else { format!("What moves {}", to.name) };
        let gap = if narrow { 10 } else { 24 };
        let says = label(says);
        if waves && mover::only_one(&t.instrument, o) {
            let why = label("nothing can: it needs another wave to go to");
            return container(row![says, why].spacing(20)).padding([7, 0]).into();
        }
        // In a small window there isn't room for all of them side by side: they're a list.
        let mut ways = mover::ways(&t.instrument, to);
        let listed = (narrow && ways.len() > LISTED).then(|| self.ways_list(ways.drain(..LISTED).collect()));
        let line = row![]
            .push(says)
            .push(words(mover::movers(&t.instrument, to)))
            .push(Space::new().width(Fill))
            .push(listed)
            .push(words(ways))
            .push(mover::lfo(&t.instrument, to).map(|l| self.draw_it(t, l, c)))
            .spacing(gap)
            .align_y(Alignment::Center);
        // While they're drawn on in a small window, the waves need the room more.
        let mut dials = mover::dials(&t.instrument, to);
        if (self.editing() || self.shaping().is_some()) && self.size.1 < 800.0 {
            dials.clear();
        }
        if dials.is_empty() {
            return line.into();
        }
        // Each under one of the four above.
        let fill = 4 - dials.len().min(4);
        let dials = row![
            container(
                self.studio_faders(dials.into_iter().enumerate().map(|(i, d)| (mover::FIRST + i, d)).collect(), c)
            )
            .width(iced::Length::FillPortion(4 - fill as u16))
        ]
        .push((fill > 0).then(|| Space::new().width(iced::Length::FillPortion(fill as u16))));
        column![line, dials].spacing(4).into()
    }

    /// The ways something goes there and back, as a list.
    fn ways_list(&self, all: Vec<mover::Word>) -> Element<'_, Message> {
        let now = all.iter().find(|w| w.2).map(|w| Choice(w.0.into()));
        let names: Vec<Choice> = all.iter().map(|w| Choice(w.0.into())).collect();
        let about = all.first().map_or("", |w| w.1);
        let pick = pick_list(names, now, move |n: Choice| {
            let way = all.iter().find(|w| w.0 == n.0).filter(|w| !w.2);
            way.map_or(Message::Noop, |w| Message::StudioMover(w.1, w.3.clone()))
        });
        let pick = pick.named("How it goes").placeholder("Drawn").text_size(14).padding([4, 6]).width(108);
        let pick = pick.style(plain(WHITE)).menu_style(drop);
        crate::ui::tips::tip(pick, about, "", iced::widget::tooltip::Position::Top)
    }

    /// The word that has a way of moving drawn by hand.
    pub(super) fn draw_it(&self, t: &Track, l: usize, c: Color) -> Element<'_, Message> {
        let on = studio::at(&t.instrument, &format!("lfo{l}_shape")) == shapes::DRAWN;
        word("Draw it", on, c, Message::StudioShape(ShapeDo::Open(l)))
    }
}
