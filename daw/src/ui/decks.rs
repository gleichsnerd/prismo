// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Controllers that are known (surface.rs), at work: their pads start clips, their faders move
//! the tracks', their lights show how things are. Nothing to set up.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{App, Message, clips, data_dir};
use crate::model::{Kind as Track, Target};
use crate::surface::{Below, Column, Does, Hold, Kind, Look, OFF, Rgb, Surface, brand, known, level, place};

/// How often lights and motors are brought up to date.
const SHOW: Duration = Duration::from_millis(40);

/// One that's plugged in.
pub struct Deck {
    pub port: String,
    pub surface: Surface,
    from: mpsc::Receiver<[u8; 3]>,
    _open: Option<midir::MidiInputConnection<()>>,
    to: Option<crate::gear::Sink>,
    /// what it was last sent for each light
    said: HashMap<u16, Vec<u8>>,
    /// the first column and row it shows
    at: (usize, usize),
    /// its knobs and faders, by which they are and what they're on
    holds: HashMap<(usize, u64), Hold>,
}

impl Drop for Deck {
    fn drop(&mut self) {
        // (back to how it is by itself)
        let bye = self.surface.kind.goodbye();
        if let Some(to) = &mut self.to {
            for m in bye {
                to(&m);
            }
        }
    }
}

#[derive(Default)]
pub struct Decks {
    pub open: Vec<Deck>,
    /// those not to be used, by port
    off: Vec<String>,
    /// others that speak Mackie Control
    faders: Vec<String>,
    shown: Option<Instant>,
    /// when a fader was last moved (the edit's done a little after)
    moved: Option<Instant>,
}

impl Decks {
    pub fn load() -> Decks {
        let kept = std::fs::read_to_string(data_dir().join("controllers")).unwrap_or_default();
        let of = |word: &str| kept.lines().filter_map(|l| l.strip_prefix(word)).map(Into::into).collect();
        Decks { off: of("off "), faders: of("faders "), ..Decks::default() }
    }

    fn save(&self) {
        let lines =
            self.off.iter().map(|p| format!("off {p}")).chain(self.faders.iter().map(|p| format!("faders {p}")));
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("controllers"), lines.collect::<Vec<_>>().join("\n"));
    }

    /// What a port is, if it's a controller that's known or said to be one.
    pub fn is(&self, port: &str) -> Option<Kind> {
        known(port).or_else(|| self.faders.iter().any(|p| p == port).then_some(Kind::Mackie))
    }
    pub fn on(&self, port: &str) -> bool {
        !self.off.iter().any(|p| p == port)
    }
    /// It's one whose keys aren't for playing.
    pub fn alone(&self, port: &str) -> bool {
        self.on(port) && self.is(port).is_some_and(|k| k.alone())
    }
    /// It's not something to play notes on.
    pub fn not_gear(&self, port: &str) -> bool {
        brand(port) || self.faders.iter().any(|p| p == port)
    }

    /// Those there are now: opened as they come, let go of as they go. The names of the new.
    pub fn look(&mut self, ports: &[String]) -> Vec<Kind> {
        let keep = |d: &Deck, s: &Decks| {
            d._open.is_none() || ports.contains(&d.port) && s.on(&d.port) && s.is(&d.port) == Some(d.surface.kind)
        };
        let open = std::mem::take(&mut self.open);
        self.open = open.into_iter().filter(|d| keep(d, self)).collect();
        let mut new = vec![];
        for port in ports {
            let Some(kind) = self.is(port).filter(|_| self.on(port)) else { continue };
            if self.open.iter().any(|d| d.port == *port) {
                continue;
            }
            let (tx, rx) = mpsc::channel();
            let Ok(input) = midir::MidiInput::new("prismo") else { continue };
            let Some(p) = input.ports().into_iter().find(|p| input.port_name(p).is_ok_and(|n| n == *port)) else {
                continue;
            };
            let open = input.connect(
                &p,
                "prismo-controller",
                move |_, m, _| {
                    if m.len() >= 2 && (0x80..0xf0).contains(&m[0]) {
                        let _ = tx.send([m[0], m[1] & 0x7f, m.get(2).copied().unwrap_or(0) & 0x7f]);
                    }
                },
                (),
            );
            let Ok(open) = open else { continue };
            self.plug(port, kind, rx, Some(open));
            new.push(kind);
        }
        new
    }

    /// Put one to work, by what comes from it.
    pub fn plug(
        &mut self,
        port: &str,
        kind: Kind,
        from: mpsc::Receiver<[u8; 3]>,
        open: Option<midir::MidiInputConnection<()>>,
    ) {
        // its other end: the port that's called the most like it
        let alike = |a: &str| a.chars().zip(port.chars()).take_while(|(a, b)| a == b).count();
        let there = crate::gear::every_port();
        let to =
            there.iter().filter(|p| self.is(p) == Some(kind) || alike(p) >= port.len().min(8)).max_by_key(|p| alike(p));
        let mut to = to.and_then(|p| crate::gear::connect(p));
        if let Some(to) = &mut to {
            for m in kind.hello() {
                to(&m);
            }
        }
        self.open.push(Deck {
            port: port.into(),
            surface: Surface::new(kind),
            from,
            _open: open,
            to,
            said: HashMap::new(),
            at: (0, 0),
            holds: HashMap::new(),
        });
    }
}

impl App {
    /// See which controllers there are.
    pub(super) fn look_for_decks(&mut self) {
        let ports = self.wires.ports.clone();
        for kind in self.decks.look(&ports) {
            self.status = format!("{} is ready. {}", kind.name(), kind.does());
        }
    }

    pub(super) fn use_deck(&mut self, port: String, on: bool) {
        self.decks.off.retain(|p| *p != port);
        if !on {
            self.decks.off.push(port);
        }
        self.decks.save();
        self.look_for_wires();
    }

    pub(super) fn fader_box(&mut self, port: String) {
        if !self.decks.faders.contains(&port) {
            self.decks.faders.push(port.clone());
        }
        self.decks.off.retain(|p| *p != port);
        self.decks.save();
        self.look_for_wires();
    }

    /// The tracks a controller has, in the order it has them.
    fn deck_tracks(&self, kind: Kind) -> Vec<u64> {
        if kind.grid().is_some() {
            return clips::columns(&self.set).iter().map(|t| t.id).collect();
        }
        self.set.tracks.iter().filter(|t| !self.set.hidden(t.id)).map(|t| t.id).collect()
    }

    /// The part of the clip grid there are pads for: its first column and row, and how many.
    pub(super) fn on_pads(&self) -> Option<(usize, usize, usize, usize)> {
        self.decks.open.iter().find_map(|d| d.surface.kind.grid().map(|(w, h)| (d.at.0, d.at.1, w, h)))
    }

    /// What was pressed and turned, then how it all looks now.
    pub(super) fn decks_tick(&mut self) {
        for i in 0..self.decks.open.len() {
            while let Ok(m) = self.decks.open[i].from.try_recv() {
                let d = &mut self.decks.open[i];
                // (a knob that's been tied to something is that)
                let tied = matches!(d.surface.kind, Kind::Knobs(_))
                    && self.set.mappings.iter().any(|x| x.cc == m[1] && x.channel == (m[0] & 15) + 1);
                if tied {
                    continue;
                }
                if let Some(does) = d.surface.hear(m) {
                    self.deck_does(i, does);
                }
            }
        }
        if self.decks.moved.is_some_and(|t| t.elapsed() > Duration::from_millis(600)) {
            self.decks.moved = None;
            let _ = self.update(Message::Released);
        }
        if self.decks.shown.is_none_or(|t| t.elapsed() >= SHOW) {
            self.decks.shown = Some(Instant::now());
            for i in 0..self.decks.open.len() {
                if self.decks.open[i].to.is_none() {
                    continue;
                }
                let look = self.deck_look(i);
                let d = &mut self.decks.open[i];
                for (n, m) in d.surface.show(&look) {
                    if d.said.get(&n) != Some(&m) {
                        if let Some(to) = &mut d.to {
                            to(&m);
                        }
                        d.said.insert(n, m);
                    }
                }
            }
        }
    }

    fn deck_does(&mut self, i: usize, does: Does) {
        let d = &self.decks.open[i];
        let (kind, at) = (d.surface.kind, d.at);
        let tracks = self.deck_tracks(kind);
        let column = |k: usize| tracks.get(at.0 + k).copied();
        let m = match does {
            Does::Pad { down: false, .. } => Message::GridRelease,
            Does::Pad { col, row, .. } => {
                let (Some(track), row) = (column(col), at.1 + row) else { return };
                match clips::there(&self.set, track, row) {
                    Some(c) => Message::GridPress(c.id),
                    // an empty one: record there if it's armed, or else stop what's playing
                    None if self.set.track(track).is_some_and(|t| t.arm && t.kind == Track::Instrument) => {
                        Message::GridAdd(track, row)
                    }
                    None => Message::GridStop(Some(track)),
                }
            }
            Does::Scene(row) => Message::GridScene(at.1 + row),
            Does::Move(x, y) => {
                let rows = self.set.scenes.len().max(clips::LEAST);
                let to = |a: usize, by: i32, most: usize| {
                    (a as i64 + by as i64).clamp(0, most.saturating_sub(1) as i64) as usize
                };
                self.decks.open[i].at = (to(at.0, x, tracks.len()), to(at.1, y, rows));
                return;
            }
            Does::Fader(k, to) => {
                let id = if k == 8 {
                    self.set.master.id
                } else if let Some(id) = column(k) {
                    id
                } else {
                    return;
                };
                let now = self.set.track(id).map_or(0.0, |t| place(t.volume));
                if !kind.motors() && !self.decks.open[i].holds.entry((k, id)).or_default().moved(to, now) {
                    self.status = "Move the fader to where the track's is, and it takes hold".into();
                    return;
                }
                self.decks.moved = Some(Instant::now());
                Message::Volume(id, level(to))
            }
            Does::Touch(..) => return,
            Does::Knob(k, to) if kind.knobs_for_sound() => {
                let Some((track, id, range, now)) = self.deck_knob(k) else { return };
                if !self.decks.open[i].holds.entry((20 + k, track)).or_default().moved(to, now) {
                    return;
                }
                self.decks.moved = Some(Instant::now());
                Message::InstParam(track, id, range.moved(range.min, to))
            }
            Does::Knob(k, to) => {
                let Some(id) = column(k) else { return };
                let now = self.set.track(id).map_or(0.5, |t| t.pan * 0.5 + 0.5);
                if !self.decks.open[i].holds.entry((20 + k, id)).or_default().moved(to, now) {
                    return;
                }
                self.decks.moved = Some(Instant::now());
                Message::Pan(id, to * 2.0 - 1.0)
            }
            Does::Turn(k, by) => {
                let Some(t) = column(k).and_then(|id| self.set.track(id)) else { return };
                self.decks.moved = Some(Instant::now());
                // (through the middle, where Pan holds on to it)
                let to = t.pan + by * 2.0;
                Message::Pan(
                    t.id,
                    if t.pan == 0.0 { by.signum() * by.abs().max(0.025) * 2.0 } else { to.clamp(-1.0, 1.0) },
                )
            }
            Does::Play => Message::TogglePlay,
            Does::Stop => Message::Stop,
            Does::Record => Message::Record,
            Does::Loop => Message::ToggleLoop,
            Does::Click => Message::ToggleMetronome,
            Does::StopAll => Message::GridStop(None),
            Does::Below(what, k) => {
                let Some(id) = column(k) else { return };
                match what {
                    Below::Stop => Message::GridStop(Some(id)),
                    Below::Solo => Message::Solo(id),
                    Below::Mute => Message::Mute(id),
                    Below::Arm => Message::Arm(id),
                    Below::Choose => Message::SelectTrack(id),
                }
            }
        };
        let _ = self.update(m);
    }

    /// The chosen track's main control for a knob: the track, the control, its range, and
    /// where it is now, 0 to 1.
    fn deck_knob(&self, k: usize) -> Option<(u64, String, crate::plan::Range, f32)> {
        let t = self.track.and_then(|id| self.set.track(id)).filter(|t| t.kind == Track::Instrument)?;
        let main = crate::params::main(&t.instrument);
        let all = if main.is_empty() { crate::params::instrument(&t.instrument) } else { main };
        // (a choice among a few isn't for a knob)
        let p = all.iter().filter(|p| p.choices.is_empty()).nth(k)?;
        let (_, range, now) = crate::plan::range_of(t, &Target::Instrument { id: p.id.clone() })?;
        Some((t.id, p.id.clone(), range, range.place(now)))
    }

    fn deck_look(&self, i: usize) -> Look {
        let d = &self.decks.open[i];
        let tracks = self.deck_tracks(d.surface.kind);
        let mut l = Look {
            playing: self.playing,
            recording: self.recording,
            looping: self.set.looping,
            click: self.set.metronome,
            master: place(self.set.master.volume),
            ..Look::default()
        };
        // what waits for the beat goes on and off, four times a second
        let blink = std::time::SystemTime::UNIX_EPOCH.elapsed().is_ok_and(|t| t.as_millis() / 125 % 2 == 0);
        let dim = |c: Rgb, by: u8| c.map(|x| x / by);
        for (k, to) in l.columns.iter_mut().enumerate() {
            let Some(t) = tracks.get(d.at.0 + k).and_then(|id| self.set.track(*id)) else { continue };
            let (now, next, _) = self.on_grid(t.id);
            *to = Column {
                there: true,
                name: t.name.clone(),
                level: if t.volume <= -59.9 { "off".into() } else { format!("{:+.1}", t.volume) },
                fader: place(t.volume),
                pan: t.pan * 0.5 + 0.5,
                mute: t.mute,
                solo: t.solo,
                arm: t.arm,
                chosen: self.track == Some(t.id),
                going: now != 0 && now != crate::audio::NOTHING,
            };
            let c = super::style::track_color(t.color);
            let own = [c.r, c.g, c.b].map(|x| (x * 255.0) as u8);
            for row in 0..8 {
                let at = d.at.1 + row;
                l.pads[row][k] = match clips::there(&self.set, t.id, at) {
                    _ if self.launcher.takes(t.id, at) => {
                        if blink {
                            [255, 0, 20]
                        } else {
                            OFF
                        }
                    }
                    Some(c) if next == c.id && now != c.id => {
                        if blink {
                            [0, 255, 60]
                        } else {
                            OFF
                        }
                    }
                    Some(c) if now == c.id => [0, 255, 60],
                    Some(_) => dim(own, 2),
                    None if t.arm && t.kind == Track::Instrument && at < self.set.scenes.len().max(clips::LEAST) => {
                        [40, 0, 4]
                    }
                    None => OFF,
                };
            }
        }
        for row in 0..8 {
            let scene = self.set.scenes.get(d.at.1 + row).map(|s| s.id);
            let any = scene.is_some_and(|s| self.set.tracks.iter().any(|t| t.slots.iter().any(|x| x.scene == s)));
            l.scenes[row] = if any { [0, 90, 20] } else { OFF };
        }
        l
    }
}
