// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's filters, and a sound's own effects in order.

use iced::widget::{container, row};
use iced::{Alignment, Color, Element};

use super::Named;
use crate::model::{Instrument, Track};
use crate::studio::{self, Page, effects, mover};
use crate::ui::chain::{Chain, EffectDo};
use crate::ui::neon::*;
use crate::ui::say::pick_list;
use crate::ui::{App, Message};

/// What's asked of a sound's filters.
#[derive(Clone, Copy, Debug)]
pub enum FilterDo {
    Of(usize),
    Another,
    TakeOut,
    /// Each hears the whole sound, or the second what the first lets through.
    Beside(bool),
}

impl App {
    /// What a page's dials are for, where it has several: which wave, or which drum.
    pub(super) fn part(&self, page: Page) -> usize {
        let Some(i) = self.bench().map(|t| &t.instrument) else { return 0 };
        match (page, i) {
            (Page::Wave, _) => self.osc(),
            (Page::Light, Instrument::Prism { .. }) => self.studio.filter.min(usize::from(studio::two_filters(i))),
            (Page::Effects, _) => {
                let (all, n) = (effects::chain(i), self.studio.effect);
                if all.contains(&n) { n } else { all.first().copied().unwrap_or(1) }
            }
            _ => self.studio.pad,
        }
    }

    pub(in crate::ui) fn studio_filter(&mut self, what: FilterDo) {
        let Some(i) = self.bench().map(|t| t.instrument.clone()) else { return };
        match what {
            FilterDo::Of(n) => self.studio.filter = n,
            FilterDo::Another => {
                self.studio_set(studio::add_filter(&i));
                self.studio.filter = 1;
            }
            FilterDo::TakeOut => {
                self.studio_set(vec![(studio::filter(1, "type"), 0.0)]);
                self.studio.filter = 0;
            }
            FilterDo::Beside(on) => self.studio_set(vec![("route".into(), f32::from(u8::from(on)))]),
        }
    }

    pub(in crate::ui) fn studio_effect(&mut self, what: EffectDo) {
        let Some(i) = self.bench().map(|t| t.instrument.clone()) else { return };
        let (all, n) = (effects::chain(&i), self.part(Page::Effects));
        let at = all.iter().position(|x| *x == n);
        // Another place among them for one that's there (None: out).
        let order = |from: usize, to: Option<usize>| {
            let mut all = all.clone();
            let x = all.remove(from);
            if let Some(to) = to {
                all.insert(to.min(all.len()), x);
            }
            all
        };
        match (what, at) {
            (EffectDo::Of(n), _) => {
                (self.studio.effect, self.studio.moves, self.studio.drawing) = (n, 0, false);
            }
            (EffectDo::Add(kind), _) => {
                let Some((n, v)) = effects::add(&i, kind) else { return };
                self.arrange_effects(&all, v);
                (self.studio.effect, self.studio.moves, self.studio.drawing) = (n, 0, false);
            }
            (EffectDo::On(x), Some(_)) => self.studio_set(vec![(format!("fx{n}_place"), x)]),
            (EffectDo::TakeOut, Some(at)) => {
                self.arrange_effects(&order(at, None), vec![]);
                (self.studio.effect, self.studio.moves, self.studio.drawing) = (at.max(1), 0, false);
            }
            (EffectDo::Earlier, Some(at)) if at > 0 => self.put_effect(&order(at, Some(at - 1)), n),
            (EffectDo::Later, Some(at)) if at + 1 < all.len() => self.put_effect(&order(at, Some(at + 1)), n),
            (EffectDo::Put(from, to), _) => {
                let Some(from) = all.iter().position(|x| *x == from) else { return };
                self.put_effect(&order(from, Some(to)), all[from]);
            }
            _ => {}
        }
    }

    fn put_effect(&mut self, order: &[usize], n: usize) {
        self.arrange_effects(order, vec![]);
        self.studio.effect = order.iter().position(|x| *x == n).map_or(1, |k| k + 1);
    }

    /// The effects in another order, with whatever's drawn for them in the song.
    fn arrange_effects(&mut self, order: &[usize], and: Vec<(String, f32)>) {
        let Some(id) = self.bench().map(|t| t.id) else { return };
        self.edit(|s| {
            let Some(t) = s.track_mut(id) else { return };
            let v = effects::arranged(&t.instrument, order);
            v.iter().chain(&and).for_each(|(p, v)| t.instrument.set_value(p, *v));
            t.effects_carried(order);
            s.mappings.retain_mut(|m| {
                let crate::model::Target::Instrument { id: control } = &mut m.target else { return true };
                if m.track != id {
                    return true;
                }
                let new = effects::carried(control, order);
                new.is_some_and(|new| {
                    *control = new;
                    true
                })
            });
        });
        self.hear_turning();
    }

    /// The sound's filters: one, or two and how they go together.
    pub(super) fn which_filter(&self, t: &Track, c: Color) -> Element<'_, Message> {
        let ask = Message::StudioFilter;
        let mut r = row![].spacing(if self.size.0 < 1250.0 { 10 } else { 16 }).align_y(Alignment::Center);
        if studio::two_filters(&t.instrument) {
            let (now, beside) = (self.part(Page::Light), studio::at(&t.instrument, "route") > 0.5);
            r = r
                .push(label("Filter"))
                .push(row![
                    letter("1", now == 0, c, ask(FilterDo::Of(0))),
                    letter("2", now == 1, c, ask(FilterDo::Of(1)))
                ])
                .push(word("In a row", !beside, c, ask(FilterDo::Beside(false))))
                .push(word("Side by side", beside, c, ask(FilterDo::Beside(true))))
                .push((now == 1).then(|| word_in("Take it out", SOFT, ask(FilterDo::TakeOut))));
        } else {
            r = r.push(word_in("Add another filter", WHITE, ask(FilterDo::Another)));
        }
        container(r).padding(iced::Padding::ZERO.right(20)).into()
    }

    /// The effect that's being worked on, and another to add.
    pub(super) fn which_effect(&self, t: &Track, _: Color) -> Element<'_, Message> {
        let i = &t.instrument;
        let all = effects::chain(i);
        let now = self.part(Page::Effects);
        let name = |n: &usize, k: usize| Named(*n as u64, format!("{}  {}", k + 1, effects::name(i, *n)));
        let there: Vec<Named> = all.iter().enumerate().map(|(k, n)| name(n, k)).collect();
        let at = all.iter().position(|n| *n == now).map(|k| name(&now, k));
        let kinds: Vec<Named> = effects::all().enumerate().map(|(k, d)| Named(k as u64, d.name.into())).collect();
        let add = pick_list(kinds, None::<Named>, |n| {
            let kind = effects::all().nth(n.0 as usize).map_or("", |d| d.kind);
            Message::StudioEffect(EffectDo::Add(kind))
        });
        let mut r = row![].spacing(10).align_y(Alignment::Center);
        if !all.is_empty() {
            let pick = pick_list(there, at, |n| Message::StudioEffect(EffectDo::Of(n.0 as usize)));
            r = r.push(
                pick.named("Effect").text_size(14).padding([4, 6]).width(180).style(plain(WHITE)).menu_style(drop),
            );
        }
        if all.len() < effects::MOST {
            r = r.push(
                add.named("Add an effect")
                    .placeholder("Add an effect")
                    .text_size(14)
                    .padding([4, 6])
                    .width(140)
                    .menu_height(320)
                    .style(plain(WHITE))
                    .menu_style(drop),
            );
        }
        container(r).padding(iced::Padding::ZERO.right(20)).into()
    }

    /// The effects in order, to choose one and to move it.
    pub(super) fn chain(&self, t: &Track, c: Color) -> Chain {
        let i = &t.instrument;
        let link = |n: usize| crate::ui::chain::Link {
            n,
            name: effects::name(i, n),
            kind: crate::devices::inside(i, n).map_or("", |d| d.kind),
            mix: studio::at(i, &format!("fx{n}_mix")),
            moving: (0..=effects::MORE + 5)
                .filter_map(|k| mover::to(i, Page::Effects, n, k))
                .any(|to| mover::mover(i, to) != mover::Mover::Nothing),
        };
        Chain { all: effects::chain(i).into_iter().map(link).collect(), now: self.part(Page::Effects), hue: c }
    }
}
