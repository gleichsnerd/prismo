// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's dials as places Find can go to: which there are, what each is called, and having its
//! page open at the right wave, filter, effect or drum.

use iced::Task;

use super::*;
use crate::studio::{Dial, effects, waves};
use crate::ui::places::Place;
use crate::ui::{View, tips};

/// Where someone was in the Studio.
#[derive(Clone, PartialEq)]
pub(in crate::ui) struct Bench {
    pub(in crate::ui) page: Page,
    osc: usize,
    filter: usize,
    effect: usize,
    pad: usize,
    moves: usize,
    tuned: bool,
}

/// What a page's dials can be for more than one of: each wave, filter or effect there is. Of a kit's
/// drums, only the one that's chosen: sixteen of everything is too much to look through.
fn parts(inst: &Instrument, page: Page, pad: usize) -> Vec<usize> {
    match (page, inst) {
        (Page::Wave, _) => (0..3).filter(|o| waves::there(inst, *o)).collect(),
        (Page::Light, Instrument::Prism { .. }) => (0..1 + usize::from(studio::two_filters(inst))).collect(),
        (Page::Effects, _) => effects::chain(inst),
        (Page::Hit | Page::Light, Instrument::Kit { .. }) => vec![pad],
        _ => vec![0],
    }
}

impl App {
    /// Every dial of a track's sound. Blend's are left out: they're its corners, not the sound's.
    pub(in crate::ui) fn studio_places(&self, t: &Track) -> Vec<Place> {
        let mut all = vec![];
        for page in studio::pages(&t.instrument).iter().filter(|p| **p != Page::Blend) {
            for part in parts(&t.instrument, *page, self.studio.pad) {
                all.extend(self.page_dials(t, *page, part).iter().map(|d| Place::Dial(t.id, *page, part, d.0)));
            }
        }
        all
    }

    /// Which place a dial that's in the window is.
    pub(super) fn dial_place(&self, page: Page, i: usize) -> Option<Place> {
        let t = self.bench()?;
        let part = self.part(page);
        let part = if parts(&t.instrument, page, self.studio.pad).contains(&part) { part } else { 0 };
        Some(Place::Dial(t.id, page, part, i))
    }

    fn page_dials(&self, t: &Track, page: Page, part: usize) -> Vec<(usize, Dial)> {
        match page {
            Page::Effects => effects::dials(&t.instrument, part),
            _ => {
                let beside = if page == Page::Wave { waves::beside(&t.instrument, part) } else { vec![] };
                self.studio_dials(t, page, part).into_iter().enumerate().chain(beside).collect()
            }
        }
    }

    fn placed_dial(&self, t: &Track, page: Page, part: usize, i: usize) -> Option<Dial> {
        let there = studio::pages(&t.instrument).contains(&page) && parts(&t.instrument, page, part).contains(&part);
        let mut all = if there { self.page_dials(t, page, part) } else { vec![] };
        all.iter().position(|d| d.0 == i).map(|n| all.swap_remove(n).1)
    }

    pub(in crate::ui) fn dial_name(&self, t: &Track, page: Page, part: usize, i: usize) -> Option<String> {
        let dial = self.placed_dial(t, page, part, i)?;
        let on = match (page, &t.instrument) {
            (Page::Wave, _) => format!("Wave {}", waves::NAMES[part]),
            (Page::Light, Instrument::Kit { .. }) | (Page::Hit, _) => {
                format!("{}, {}", crate::instrument::kit_pads().get(part)?.1, page.name())
            }
            (Page::Light, inst) if studio::two_filters(inst) => format!("Light, filter {}", part + 1),
            (Page::Effects, inst) => effects::name(inst, part).to_string(),
            _ => page.name().to_string(),
        };
        Some(format!("{}: {on} in the Studio, on {}", tips::plain(dial.name), t.name))
    }

    pub(in crate::ui) fn dial_now(&self, t: &Track, page: Page, part: usize, i: usize) -> Option<String> {
        Some(self.placed_dial(t, page, part, i)?.says)
    }

    /// Have a dial in the window, with what moves it under it.
    pub(in crate::ui) fn have_dial(&mut self, t: u64, page: Page, part: usize, i: usize) -> Task<Message> {
        let _ = self.update(Message::SelectTrack(t));
        let there = if self.view == View::Studio {
            Task::none()
        } else {
            // It opens there, and not first at the page it was left on.
            self.studio.page = page;
            self.update(Message::SetView(View::Studio))
        };
        if matches!(self.bench().map(|t| &t.instrument), Some(Instrument::Kit { .. }))
            && matches!(page, Page::Hit | Page::Light)
        {
            self.studio.pad = part.min(15);
        }
        Task::batch([there, self.update(Message::StudioGo(page, part, i))])
    }

    pub(in crate::ui) fn at_bench(&self) -> Bench {
        let s = &self.studio;
        let (page, osc, filter, effect) = (s.page, s.osc, s.filter, s.effect);
        Bench { page, osc, filter, effect, pad: s.pad, moves: s.moves, tuned: s.tune.is_some() }
    }

    /// Back to where someone was in the Studio, if that's where they were.
    pub(in crate::ui) fn back_at_bench(&mut self, was: Bench) {
        if self.view == View::Studio && self.studio.page != was.page {
            self.studio_page(was.page);
        }
        // The Player plays as it's opened: it's quiet again if it was.
        if !was.tuned && self.studio.tune.is_some() {
            self.set_tune(None);
        }
        let s = &mut self.studio;
        (s.page, s.osc, s.filter, s.effect) = (was.page, was.osc, was.filter, was.effect);
        (s.pad, s.moves) = (was.pad, was.moves);
    }
}
