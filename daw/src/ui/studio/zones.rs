// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's Keys page: several recordings on one keyboard, each with its own part of it.

use iced::widget::{Space, column, row, text};
use iced::{Alignment, Color, Element, Fill};

use super::Studio;
use crate::model::{Instrument, Track};
use crate::studio::{self, Page, Tune};
use crate::ui::neon::*;
use crate::ui::say::pick_list;
use crate::ui::style::SANS;
use crate::ui::{App, Message};

/// What's asked of an instrument's recordings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZoneDo {
    Choose(usize),
    /// Drag a side of one to a key, or to how hard it's played.
    Edge(usize, crate::mine::Edge, u8),
    Note(usize, u8),
    Remove(usize),
    Spread,
    Turns(bool),
}

impl App {
    /// Whether several recordings are being put on the keys.
    pub(in crate::ui) fn on_keys_page(&self) -> bool {
        self.view == crate::ui::View::Studio && self.page() == Some(Page::Keys)
    }

    /// Recordings, onto the keys of the instrument in the Studio, or of a new one.
    pub(in crate::ui) fn add_zones(
        &mut self,
        read: Vec<(String, Result<std::sync::Arc<crate::pool::Audio>, String>)>,
        new: bool,
    ) {
        use crate::model::{Recorded, Zone};
        let dir = self.recordings_dir();
        let (mut zones, mut bad) = (vec![], vec![]);
        for (name, a) in read {
            let made = a.and_then(|a| {
                let loud = crate::mine::loud(&a.data);
                let (audio, heard) = crate::mine::prepare(&a.data, self.rate).ok_or("there's nothing to hear in it")?;
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let path = crate::mine::free_path(&dir, &name);
                crate::pool::write_wav(&path, &audio, self.rate as u32)?;
                let note = crate::mine::which_note(&name, heard);
                let path = path.to_string_lossy().into_owned();
                Ok(Zone { path, name: name.clone(), note, lo: 0, hi: 127, soft: 0, hard: 127, loud })
            });
            match made {
                Ok(z) => zones.push(z),
                Err(e) => bad.push(format!("{name}: {e}")),
            }
        }
        let n = zones.len();
        if n == 0 {
            self.status = bad.first().cloned().unwrap_or_default();
            return;
        }
        let last = zones[n - 1].path.clone();
        let here = self.bench().filter(|_| !new).and_then(|t| match &t.instrument {
            Instrument::Sampler { sample: Some(r), .. } => Some((t.id, r.clone())),
            _ => None,
        });
        let id = match here {
            Some((id, mut r)) => {
                if r.zones.is_empty() {
                    // The one that was all over the keys is one of several now.
                    let name = self.set.track(id).map_or("First".into(), |t| match &t.instrument {
                        Instrument::Sampler { instrument, .. } => instrument.clone(),
                        _ => t.name.clone(),
                    });
                    let first = Zone {
                        path: r.path.clone(),
                        name,
                        note: r.note,
                        lo: 0,
                        hi: 127,
                        soft: 0,
                        hard: 127,
                        loud: -6.0,
                    };
                    r.zones.push(first);
                    r.chops.clear();
                }
                r.zones.extend(zones);
                crate::mine::spread(&mut r.zones, r.turns);
                self.edit(|s| {
                    if let Some(Instrument::Sampler { sample, .. }) = s.track_mut(id).map(|t| &mut t.instrument) {
                        *sample = Some(r);
                    }
                });
                id
            }
            None => {
                crate::mine::spread(&mut zones, false);
                let name = common(&zones);
                let mut inst =
                    crate::mine::from_recording(&name, std::path::Path::new(&zones[0].path), Some(zones[0].note));
                if let Instrument::Sampler { sample: Some(r), .. } = &mut inst {
                    *r = Recorded { zones, ..r.clone() };
                }
                let mut id = 0;
                self.edit(|s| id = s.add_player(&name, inst));
                self.track = Some(id);
                if self.view != crate::ui::View::Studio {
                    let _ = self.update(Message::SetView(crate::ui::View::Studio));
                }
                self.set_piano(true);
                id
            }
        };
        self.studio_page(Page::Keys);
        let zones = self.set.track(id).map_or(&[][..], |t| studio::zones(&t.instrument));
        let at = zones.iter().position(|z| z.path == last).unwrap_or(0);
        let (key, name) = zones.get(at).map_or((60, String::new()), |z| (z.note.round() as u8, z.name.clone()));
        self.studio.zone = at;
        self.status = match (n, bad.len()) {
            (1, 0) => format!("{name} sounds like {}, so it plays the keys near it", crate::ui::roll::key_name(key)),
            (n, 0) => format!("{n} recordings, each on the keys nearest its own note"),
            (n, _) => format!("Added {n}. Left out {}", bad.join("; ")),
        };
        self.sound_note(id, key);
    }

    pub(in crate::ui) fn zone(&mut self, what: ZoneDo) {
        let Some((id, mut r)) = self.bench().and_then(|t| match &t.instrument {
            Instrument::Sampler { sample: Some(r), .. } => Some((t.id, r.clone())),
            _ => None,
        }) else {
            return;
        };
        let chosen = |s: &Studio, r: &crate::model::Recorded| r.zones.get(s.zone).map(|z| z.path.clone());
        let was = chosen(&self.studio, &r);
        let mut turning = false;
        match what {
            ZoneDo::Choose(i) => {
                self.studio.zone = i;
                if let Some(z) = r.zones.get(i) {
                    // As hard as it's for.
                    let velocity = (z.soft as f32 + z.hard as f32) / 254.0;
                    let key = (z.note.round() as u8).clamp(z.lo, z.hi);
                    self.sound_at(id, key, velocity.max(0.1));
                }
                return;
            }
            ZoneDo::Edge(i, edge, to) => {
                crate::mine::move_edge(&mut r.zones, i, edge, to);
                turning = true;
            }
            ZoneDo::Note(i, k) => {
                if let Some(z) = r.zones.get_mut(i) {
                    z.note = k as f32 + (z.note - z.note.round());
                    crate::mine::spread(&mut r.zones, r.turns);
                }
            }
            ZoneDo::Remove(i) if r.zones.len() > 1 => {
                r.zones.remove(i);
                crate::mine::spread(&mut r.zones, r.turns);
            }
            ZoneDo::Remove(_) => {
                self.status = "It's the only one. Add another first".into();
                return;
            }
            ZoneDo::Spread => crate::mine::spread(&mut r.zones, r.turns),
            ZoneDo::Turns(on) => {
                r.turns = on;
                crate::mine::spread(&mut r.zones, on);
            }
        }
        if let Some(z) = r.zones.first() {
            (r.path, r.note) = (z.path.clone(), z.note);
        }
        // The one that was chosen still is, wherever it's gone.
        self.studio.zone = r.zones.iter().position(|z| Some(&z.path) == was.as_ref()).unwrap_or(0);
        let put = |s: &mut crate::model::Set| {
            if let Some(Instrument::Sampler { sample, .. }) = s.track_mut(id).map(|t| &mut t.instrument) {
                *sample = Some(r);
            }
        };
        if turning {
            self.gesture(put);
        } else {
            self.edit(put);
        }
    }

    /// What there is to say about the recording that's chosen, and to do with them all.
    pub(super) fn zone_words<'a>(&'a self, r: &'a crate::model::Recorded, c: Color) -> Element<'a, Message> {
        let mut w = row![].spacing(18).align_y(Alignment::Center);
        let i = self.studio.zone.min(r.zones.len().saturating_sub(1));
        if let Some(z) = r.zones.get(i) {
            let notes: Vec<String> = (0..=127).map(crate::ui::roll::key_name).collect();
            let now = crate::ui::roll::key_name(z.note.round().clamp(0.0, 127.0) as u8);
            let name: String = z.name.chars().take(22).collect();
            w = w.push(text(name).size(14).font(SANS).color(WHITE)).push(crate::ui::tips::tip(
                row![
                    label("Its note"),
                    pick_list(notes, Some(now), move |n| {
                        let k = (0..=127).find(|k| crate::ui::roll::key_name(*k) == n).unwrap_or(60);
                        Message::Zone(ZoneDo::Note(i, k))
                    })
                    .named("Its note")
                    .text_size(14)
                    .padding([4, 0])
                    .menu_height(260)
                    .style(plain(WHITE))
                    .menu_style(drop)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                "The note it sounds. If it plays out of tune with the others, change this",
                "",
                iced::widget::tooltip::Position::Bottom,
            ));
            if r.zones.len() > 1 {
                w = w.push(word("Remove", false, SOFT, Message::Zone(ZoneDo::Remove(i))));
                w = w.push(word("Share out the keys", false, SOFT, Message::Zone(ZoneDo::Spread)));
            }
            // Only where two are on one note is there anything to say about it.
            let key = |z: &crate::model::Zone| z.note.round() as i32;
            if (1..r.zones.len()).any(|i| r.zones[..i].iter().any(|z| key(z) == key(&r.zones[i]))) {
                w = w.push(word("Soft and hard", !r.turns, c, Message::Zone(ZoneDo::Turns(false)))).push(word(
                    "Take turns",
                    r.turns,
                    c,
                    Message::Zone(ZoneDo::Turns(true)),
                ));
            }
        }
        w.push(word_in("Add recordings", WHITE, Message::ZonesPick)).into()
    }

    /// Along the bottom: keys to play it with, something to play it for you, and the button
    /// that takes a sample.
    pub(super) fn studio_keys<'a>(&'a self, t: &'a Track, c: Color) -> Element<'a, Message> {
        let mut tunes = row![].spacing(16);
        for tune in Tune::all(&t.instrument) {
            let on = self.studio.tune.is_some_and(|l| l.tune == *tune);
            tunes = tunes.push(word(tune.name(), on, c, Message::StudioTune((!on).then_some(*tune))));
        }
        let says = if self.playing { "Your song's playing" } else { "Play for me" };
        let tunes = column![label(says), tunes];
        row![]
            .push(self.neon_keys(c))
            .push((!self.piano_on()).then(|| word("Show the keys", false, SOFT, Message::TogglePiano)))
            .push((!self.piano_on()).then(|| Space::new().width(Fill)))
            .push(tunes)
            .push(self.sampler_button())
            .spacing(24)
            .height(92)
            .align_y(Alignment::Center)
            .into()
    }
}

/// What recordings' names have in common, for a name for them all.
fn common(zones: &[crate::model::Zone]) -> String {
    let first = zones.first().map_or("", |z| z.name.as_str());
    let same = |n: usize| zones.iter().all(|z| z.name.get(..n) == first.get(..n) && first.get(..n).is_some());
    let n = (0..=first.len()).rev().find(|n| same(*n)).unwrap_or(0);
    // Whole words: "Piano C" of "Piano C3" and "Piano C4" is Piano.
    let part = &first[..n];
    let whole = zones.len() == 1 || part.ends_with([' ', '_', '-']);
    let part = if whole { part } else { part.rsplit_once([' ', '_', '-']).map_or("", |p| p.0) };
    let name = part.trim_matches([' ', '_', '-']).to_string();
    if name.is_empty() { "My recordings".into() } else { name }
}
