// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's Wave page: which wave is being worked on, its table, and what it's made from.

use iced::widget::{Space, container, row};
use iced::{Alignment, Color, Element};

use super::Choice;
use crate::model::{Instrument, Track};
use crate::studio::{self, Page, osc, recorded};
use crate::ui::neon::*;
use crate::ui::say::pick_list;
use crate::ui::waves::WaveDo;
use crate::ui::{App, Message};
use crate::waveform::{self, Change, Table};

impl App {
    /// The table that's played: one that's been picked or made, or the synth's own.
    pub(super) fn table(&self) -> Option<Table> {
        let (i, o) = (&self.bench()?.instrument, self.osc());
        let own = || matches!(i, Instrument::Prism { .. }).then(|| studio::own_table(i, o));
        i.table(o).cloned().or_else(own)
    }

    /// The wave being worked on: the one that was chosen, if the sound has it.
    pub(super) fn osc(&self) -> usize {
        let o = self.studio.osc;
        if self.bench().is_some_and(|t| studio::waves::there(&t.instrument, o)) { o } else { 0 }
    }

    /// Whether the waves are being edited, rather than gone along.
    pub(super) fn editing(&self) -> bool {
        self.studio.editing
            && self.page() == Some(Page::Wave)
            && self.bench().is_some_and(|t| {
                t.instrument.table(self.osc()).is_some() && !recorded::from(&t.instrument, self.osc()).recorded()
            })
    }

    /// Another table (None: the synth's own), with the dial at one of its waves.
    fn set_table(&mut self, table: Option<Table>, on: Option<usize>) {
        let Some(id) = self.bench().map(|t| t.id) else { return };
        let o = self.osc();
        self.edit(|s| {
            let Some(t) = s.track_mut(id) else { return };
            let place = table.as_ref().zip(on).map(|(t, i)| t.place(i));
            t.instrument.set_table(o, table);
            // It played a recording before, say.
            let back = recorded::make(&t.instrument, o, recorded::From::Table);
            back.iter().for_each(|(id, x)| t.instrument.set_value(id, *x));
            if let Some(x) = place {
                t.instrument.set_value(&osc(o, "position"), x);
            }
        });
        self.hear_turning();
    }

    pub(in crate::ui) fn studio_wave(&mut self, what: WaveDo) {
        let Some(table) = self.table() else { return };
        let position = osc(self.osc(), "position");
        let at = self.bench().map_or(0.0, |t| studio::at(&t.instrument, &position));
        let (i, n) = (table.nearest(at), table.waves.len());
        // The wave that's chosen, changed.
        let put = |i: usize, w: Vec<f32>| {
            table.with(|v| {
                if let Some(x) = v.get_mut(i) {
                    *x = w
                }
            })
        };
        match what {
            WaveDo::Edit(on) => {
                self.studio.editing = on;
                let own = self.bench().is_some_and(|t| t.instrument.table(self.osc()).is_none());
                if on && own {
                    self.set_table(Some(table), Some(i));
                }
            }
            WaveDo::Of(o) => {
                self.studio.osc = o;
                self.studio.drawing = false;
                self.studio.editing = false;
            }
            WaveDo::Another => {
                let Some((o, v)) = self.bench().and_then(|t| studio::waves::add(&t.instrument)) else { return };
                self.studio_set(v);
                self.studio.osc = o;
                self.studio.editing = false;
            }
            WaveDo::TakeOut => {
                let o = self.osc();
                let Some(v) = self.bench().filter(|_| o > 0).map(|t| studio::waves::take_out(&t.instrument, o)) else {
                    return;
                };
                self.studio_set(v);
                self.studio.osc = 0;
                self.studio.editing = false;
            }
            WaveDo::Table(name) => {
                self.studio.editing = false;
                self.set_table(name.and_then(waveform::made), None);
            }
            WaveDo::Morph(name) => {
                let (o, Some((id, i))) = (self.osc(), self.bench().map(|t| (t.id, t.instrument.clone()))) else {
                    return;
                };
                let theirs = |n: &str| (0..3).find(|x| wave_s(*x) == n).and_then(|x| i.table(x).cloned());
                let table = name.and_then(|n| waveform::made(&n).or_else(|| theirs(&n)));
                let start = table.is_some() && studio::at(&i, &osc(o, "morph")) == 0.0;
                self.edit(|s| {
                    let Some(t) = s.track_mut(id) else { return };
                    if start {
                        t.instrument.set_value(&osc(o, "morph"), 0.5);
                    }
                    t.instrument.set_morph(o, table);
                });
                self.studio.moves = 0;
                self.hear_turning();
            }
            WaveDo::Select(k) => {
                if let Some(id) = self.bench().map(|t| t.id) {
                    let _ = self.update(Message::InstParam(id, position, table.place(k)));
                    let _ = self.update(Message::Released);
                    self.hear_turning();
                }
            }
            WaveDo::Put(k, w) => self.set_table(Some(put(k, w)), Some(k)),
            WaveDo::Shape(name) => self.set_table(Some(put(i, waveform::shape(name))), Some(i)),
            WaveDo::Change(how) => {
                self.studio.seed = self.studio.seed.wrapping_mul(31).wrapping_add(self.set.next_id as u32 + 17);
                let w = waveform::changed(&table.waves[i], how, self.studio.seed);
                self.set_table(Some(put(i, w)), Some(i));
            }
            WaveDo::Add if n < waveform::MOST => {
                self.set_table(Some(table.with(|v| v.insert(i + 1, v[i].clone()))), Some(i + 1));
            }
            WaveDo::Remove(k) if n > 1 && k < n => {
                let t = table.with(|v| {
                    v.remove(k);
                });
                self.set_table(Some(t), Some(k.min(n - 2)));
            }
            WaveDo::Move(from, to) if from < n && to < n => {
                let t = table.with(|v| {
                    let w = v.remove(from);
                    v.insert(to, w);
                });
                self.set_table(Some(t), Some(to));
            }
            WaveDo::Straight(on) => self.studio.straight = on,
            WaveDo::Read(Ok(t)) => {
                self.status = match t.waves.len() {
                    1 => format!("One wave from {}", t.name),
                    n => format!("{n} waves from {}. The Wave dial goes along them", t.name),
                };
                self.set_table(Some(t), Some(0));
            }
            WaveDo::Read(Err(e)) => self.status = format!("Couldn't make waves of it: {e}"),
            WaveDo::SampleRead(name, Ok(a)) => self.give_wave(&name, &a.data),
            WaveDo::SampleRead(name, Err(e)) => self.status = format!("Couldn't read {name}: {e}"),
            WaveDo::SampleNote(key) => {
                let o = self.osc();
                let Some(id) = self.bench().map(|t| t.id) else { return };
                self.edit(|s| {
                    let Some(inst) = s.track_mut(id).map(|t| &mut t.instrument) else { return };
                    if let Some(mut g) = inst.sample(o).cloned() {
                        // How far it is from a note is still so.
                        g.note = key as f32 + (g.note - g.note.round());
                        inst.set_sample(o, Some(g));
                    }
                });
                self.hear_turning();
            }
            WaveDo::Add | WaveDo::Remove(_) | WaveDo::Move(..) => {}
            // (These ask for a file first.)
            WaveDo::Pick | WaveDo::PickSample | WaveDo::Sample(_) | WaveDo::From(_) => {}
        }
    }

    /// Have the wave made from its recording another way, or from one that's asked for.
    pub(in crate::ui) fn wave_from(&mut self, from: recorded::From) -> iced::Task<Message> {
        let o = self.osc();
        let Some(i) = self.bench().map(|t| &t.instrument) else { return iced::Task::none() };
        if from.recorded() && i.sample(o).is_none() {
            self.studio.wants = from;
            return self.pick_wave_sample();
        }
        let v = recorded::make(i, o, from);
        self.studio.editing = false;
        self.studio_set(v);
        iced::Task::none()
    }

    /// A recording for the wave being worked on, made ready and kept with the song.
    fn give_wave(&mut self, name: &str, audio: &[f32]) {
        let o = self.osc();
        let Some(id) = self.bench().map(|t| t.id) else { return };
        let long = audio.len() as f64 / 2.0 / self.rate > crate::mine::LONGEST;
        let Some((audio, heard)) = crate::mine::prepare(audio, self.rate) else {
            self.status = "There's nothing to hear in it".into();
            return;
        };
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, name);
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| crate::pool::write_wav(&path, &audio, self.rate as u32))
        {
            self.status = format!("Couldn't write its recording: {e}");
            return;
        }
        let note = crate::mine::which_note(name, heard);
        let new = crate::model::Given { n: o as u8 + 1, path: path.to_string_lossy().into_owned(), note };
        let wants = self.studio.wants;
        self.edit(|s| {
            let Some(inst) = s.track_mut(id).map(|t| &mut t.instrument) else { return };
            if !recorded::from(inst, o).recorded() || wants.recorded() {
                let to = if wants.recorded() { wants } else { recorded::From::Whole };
                recorded::make(inst, o, to).iter().for_each(|(k, x)| inst.set_value(k, *x));
            }
            inst.set_sample(o, Some(new));
        });
        self.studio.wants = recorded::From::Table;
        self.studio.editing = false;
        let cut = if long { format!(" (its first {:.0} seconds)", crate::mine::LONGEST) } else { String::new() };
        self.status = format!("Wave {} is made from {name}{cut} now", studio::waves::NAMES[o]);
        self.hear_turning();
    }

    /// The waves the sound's made of, to choose the one to work on, and another to add.
    pub(super) fn which_wave(&self, t: &Track, c: Color) -> Element<'_, Message> {
        let ask = Message::StudioWave;
        let now = self.osc();
        let mut r = row![label("Wave")].spacing(6).align_y(Alignment::Center);
        for (o, name) in studio::waves::NAMES.iter().enumerate().filter(|x| studio::waves::there(&t.instrument, x.0)) {
            r = r.push(letter(name, o == now, c, ask(WaveDo::Of(o))));
        }
        if !self.editing() {
            let more = studio::waves::add(&t.instrument).is_some();
            r = r
                .push(Space::new().width(2))
                .push(more.then(|| word_in("Add another", WHITE, ask(WaveDo::Another))))
                .push((more && now > 0).then(|| Space::new().width(4)))
                .push((now > 0).then(|| word_in("Take it out", SOFT, ask(WaveDo::TakeOut))));
        }
        container(r).padding(iced::Padding::ZERO.right(20)).into()
    }

    /// The second table a wave goes to, if it's to go to one.
    pub(super) fn morph_to(&self, t: &Track) -> Element<'_, Message> {
        const NONE: &str = "Nothing";
        let (i, o) = (&t.instrument, self.osc());
        let mut all = vec![Choice(NONE.into())];
        all.extend((0..3).filter(|x| i.table(*x).is_some()).map(|x| Choice(wave_s(x))));
        all.extend(waveform::TABLES.iter().map(|t| Choice(t.0.into())));
        let now = Choice(i.morph(o).map_or(NONE.into(), |t| t.name.clone()));
        if !all.contains(&now) {
            all.insert(1, now.clone());
        }
        let was = now.0.clone();
        let pick = pick_list(all, Some(now), move |c: Choice| match c.0 {
            c if c == was => Message::Noop,
            c => Message::StudioWave(WaveDo::Morph(Some(c).filter(|c| c != NONE))),
        });
        let pick = pick.named("Morph to").text_size(14).padding([4, 6]).width(150).menu_height(320);
        row![
            label("Morph to"),
            crate::ui::tips::tip(
                pick.style(plain(WHITE)).menu_style(drop),
                "Another table for its waves to turn into, as far as the Morph dial says",
                "",
                iced::widget::tooltip::Position::Top,
            )
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// The tables to pick from.
    pub(super) fn tables(&self, now: Option<&Table>) -> Element<'_, Message> {
        const OWN: &str = "Its own waves";
        let from = self.bench().map_or(recorded::From::Table, |t| recorded::from(&t.instrument, self.osc()));
        let recorded = recorded::From::RECORDED.iter().find(|r| r.0 == from);
        let mut all: Vec<Choice> = vec![Choice(OWN.into())];
        all.extend(recorded::From::RECORDED.iter().map(|r| Choice(r.1.into())));
        all.extend(waveform::TABLES.iter().map(|t| Choice(t.0.into())));
        let now = match recorded {
            Some(r) => Choice(r.1.into()),
            None => Choice(now.map_or(OWN.into(), |t| t.name.clone())),
        };
        if !all.contains(&now) {
            all.insert(0, now.clone());
        }
        let says = waveform::TABLES.iter().find(|t| t.0 == now.0).map_or("The waves this sound goes between", |t| t.1);
        let says = recorded.map_or(says, |r| r.2);
        crate::ui::tips::tip(
            pick_list(all, Some(now), |c: Choice| {
                if c.0 == OWN {
                    return Message::StudioWave(WaveDo::Table(None));
                }
                if let Some(r) = recorded::From::RECORDED.iter().find(|r| r.1 == c.0) {
                    return Message::StudioWave(WaveDo::From(r.0));
                }
                match waveform::TABLES.iter().find(|t| t.0 == c.0) {
                    Some(t) => Message::StudioWave(WaveDo::Table(Some(t.0))),
                    None => Message::Noop,
                }
            })
            .named("Waves")
            .text_size(14)
            .padding([4, 6])
            .width(150)
            .menu_height(400)
            .style(plain(WHITE))
            .menu_style(drop),
            says,
            "",
            iced::widget::tooltip::Position::Top,
        )
    }

    /// The recording a wave's made from, to choose another, and the note it sounds.
    pub(super) fn wave_sample(&self, t: &Track, narrow: bool) -> Element<'_, Message> {
        let ask = Message::StudioWave;
        let Some(g) = t.instrument.sample(self.osc()) else {
            return word_in("Choose a recording…", WHITE, ask(WaveDo::PickSample));
        };
        let name = crate::ui::widgets::short(&crate::ui::drone::called(&g.path));
        let note = |k: u8| Choice(crate::ui::roll::key_name(k));
        let now = note(g.note.round().clamp(0.0, 127.0) as u8);
        let notes: Vec<Choice> = (24..=96).map(note).collect();
        let pick = pick_list(notes, Some(now), move |n: Choice| {
            let k = (24..=96).find(|k| crate::ui::roll::key_name(*k) == n.0).unwrap_or(60);
            Message::StudioWave(WaveDo::SampleNote(k))
        });
        let note = crate::ui::tips::tip(
            pick.named("Its note").text_size(14).padding([4, 0]).menu_height(260).style(plain(WHITE)).menu_style(drop),
            "The note the recording sounds. If it plays out of tune with the song, change this",
            "",
            iced::widget::tooltip::Position::Top,
        );
        let name = if narrow { "Another…".to_string() } else { format!("{name}…") };
        row![word_in(name, WHITE, ask(WaveDo::PickSample)), note].spacing(10).align_y(Alignment::Center).into()
    }

    /// What there is to edit a wave with.
    pub(super) fn wave_tools<'a>(&self, r: iced::widget::Row<'a, Message>, c: Color) -> Element<'a, Message> {
        let ask = Message::StudioWave;
        let straight = self.studio.straight;
        let list = |all: Vec<&'static str>,
                    says: &'static str,
                    about: &'static str,
                    wide: f32,
                    m: fn(&'static str) -> WaveDo| {
            crate::ui::tips::tip(
                pick_list(all, None::<&'static str>, move |s| Message::StudioWave(m(s)))
                    .named(says)
                    .placeholder(says)
                    .text_size(14)
                    .padding([4, 6])
                    .width(wide)
                    .style(plain(WHITE))
                    .menu_style(drop),
                about,
                "",
                iced::widget::tooltip::Position::Top,
            )
        };
        r.push(word("Draw", !straight, c, ask(WaveDo::Straight(false))))
            .push(word("Straight lines", straight, c, ask(WaveDo::Straight(true))))
            .push(Space::new().width(6))
            .push(list(
                waveform::SHAPES.to_vec(),
                "Use a shape",
                "Put a plain shape in place of this wave",
                128.0,
                WaveDo::Shape,
            ))
            .push(list(
                waveform::CHANGES.iter().map(|x| x.0).collect(),
                "Change it",
                "Do something to the whole of this wave",
                180.0,
                |s| WaveDo::Change(waveform::CHANGES.iter().find(|x| x.0 == s).map_or(Change::Smooth, |x| x.1)),
            ))
            .push(word_in("From a sound…", WHITE, ask(WaveDo::Pick)))
            .push(Space::new().width(6))
            .push(word("Done", true, c, ask(WaveDo::Edit(false))))
            .into()
    }
}

/// What a wave's own table is called in the list of those to morph to.
fn wave_s(o: usize) -> String {
    format!("What {} has", studio::waves::NAMES[o])
}
