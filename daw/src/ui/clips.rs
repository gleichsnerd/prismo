// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clips: the song as a grid to play. A column is a track, a row is a scene, and a square holds a
//! clip that starts when it's pressed, in time with the rest. One clip plays on a track at once.
//! What's played can be recorded onto the timeline, and what's on the timeline can come here.

use super::widgets::Click;
use iced::mouse::{self, Button, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{Space, canvas as canvas_of, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Point, Rectangle, Renderer, Size, Task, Theme, Vector, alignment, keyboard};

use super::arrange::small;
use super::menus::{Menu, MenuOf};
use super::neon::mix;
use super::say::{pick_list, text_input};
use super::style::*;
use super::{App, Message, Tab, View, tips};
use crate::audio::{Command, Grid as Press, Heard, NOTHING, On, Turned};
use crate::edit;
use crate::model::{Clip, Go, How, Kind, Launching, Looped, Marker, Set, Then, Track, Wait};
use crate::preview::Hear;
use crate::time;

pub(super) const SCENES: f32 = 150.0;
pub(super) const COL: f32 = 142.0;
const HEAD: f32 = 34.0;
const ROW: f32 = 46.0;
/// How much of a square's left end starts it; the rest chooses it.
const START: f32 = 26.0;
/// Rows there are to fill, however few are filled.
pub(super) const LEAST: usize = 6;

/// A square being recorded into: from which beat played, and until which once that's known.
#[derive(Clone, Copy, Debug)]
pub(super) struct Taking {
    pub(super) track: u64,
    pub(super) row: usize,
    from: f64,
    to: Option<f64>,
    /// The clip, once it's there.
    clip: Option<u64>,
}

/// Sound on its way into a square.
struct Caught {
    to: std::sync::Arc<std::sync::atomic::AtomicU64>,
    from: rtrb::Consumer<f32>,
    sound: Vec<f32>,
    /// What it is in the set, once there's a clip of it.
    id: Option<u64>,
}

#[derive(Default)]
pub struct State {
    /// A clip or a row has been started, and it's only for the rest to get going.
    pub said: bool,
    /// The square chosen: its track and row.
    pub at: Option<(u64, usize)>,
    /// A clip that plays only while it's held, and its track.
    holding: Option<u64>,
    pub(super) taking: Option<Taking>,
    /// What's to be recorded into once the microphone's there: a square, and whether with a bar to get ready.
    pub(super) soon: Option<(u64, usize, bool)>,
    /// The sound of it, on an audio track.
    caught: Option<Caught>,
    /// What's been played lately on the keyboards.
    pub heard: std::collections::VecDeque<Heard>,
    /// What the tracks turned to while recording.
    pub turned: Vec<Turned>,
    /// Where what was just laid on the timeline begins, to go to once it's all stopped.
    pub began: Option<f64>,
    pub(super) naming: Option<u64>,
    /// The row something was let go over, until it's there.
    pub into: Option<usize>,
}

/// The row something let go over a square goes in: that one, or the first with room.
fn free(set: &Set, track: u64, row: usize) -> usize {
    std::iter::once(row).chain(0..).find(|r| there(set, track, *r).is_none()).unwrap_or(row)
}

/// Where a square is in the drawing, by its column and row.
pub(super) fn square(c: usize, r: usize) -> Rectangle {
    Rectangle::new(
        Point::new(SCENES + c as f32 * COL + 3.0, HEAD + r as f32 * ROW + 3.0),
        Size::new(COL - 6.0, ROW - 6.0),
    )
}

/// The tracks that have clips, in the order they're shown.
pub(super) fn columns(set: &Set) -> Vec<&Track> {
    set.tracks.iter().filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio) && !set.hidden(t.id)).collect()
}

/// The clip at a square.
pub(super) fn there(set: &Set, track: u64, row: usize) -> Option<&Clip> {
    let scene = set.scenes.get(row)?.id;
    set.track(track)?.slots.iter().find(|s| s.scene == scene).map(|s| &s.clip)
}

/// The scene in a row, made if there isn't one yet (and those above it).
fn scene(s: &mut Set, row: usize) -> u64 {
    while s.scenes.len() <= row {
        s.add_scene();
    }
    s.scenes[row].id
}

/// A clip as the grid has them: going round all of itself.
fn round(mut c: Clip) -> Clip {
    c.start = 0.0;
    if c.looped.is_none() {
        c.looped = Some(Looped { start: 0.0, end: c.length, from: 0.0 });
    }
    c
}

impl State {
    /// Is it being recorded into?
    pub fn takes(&self, track: u64, row: usize) -> bool {
        self.taking.is_some_and(|t| t.track == track && t.row == row)
    }
}

impl App {
    /// What a track plays from the grid (0: the song), what it's about to, and how far into it.
    pub(super) fn on_grid(&self, track: u64) -> (u64, u64, f64) {
        let Some(i) = self.plan.slots.iter().position(|s| s.id == track) else { return (0, 0, 0.0) };
        self.player.as_ref().map_or((0, 0, 0.0), |p| p.shared.grid(i))
    }

    /// Is any track playing from the grid?
    pub(super) fn grid_going(&self) -> bool {
        columns(&self.set).iter().any(|t| self.on_grid(t.id).0 != 0)
    }

    /// Before the first press from a standstill: only what's pressed is to be heard.
    fn grid_from_stopped(&mut self) -> bool {
        if self.playing {
            return true;
        }
        if self.output.is_none() {
            let _ = self.update(Message::TogglePlay);
            return false;
        }
        self.send(Command::Grid(Press::Quiet));
        true
    }

    fn grid_play(&mut self) {
        if !self.playing {
            // What's to be heard has been said already.
            self.launcher.said = true;
            let _ = self.update(Message::TogglePlay);
            self.launcher.said = false;
        }
    }

    /// The row that Play is for, when all there is to hear is in the grid and none of it's going: the row of the
    /// square that's chosen, or the first with something in it. (The timeline would only be silent.)
    pub(super) fn row_to_play(&self) -> Option<usize> {
        let full = |c: &Clip| !c.notes.is_empty() || c.audio.is_some();
        let along = self.set.tracks.iter().any(|t| t.clips.iter().any(full));
        if self.launcher.said || self.playing || along || self.grid_going() || self.taking_square() {
            return None;
        }
        if !self.loops.is_empty() || self.set.film.is_some() {
            return None;
        }
        let rows = &self.set.scenes;
        let holds = |r: &usize| {
            let scene = rows.get(*r).map(|s| s.id);
            self.set.tracks.iter().flat_map(|t| &t.slots).any(|s| Some(s.scene) == scene && full(&s.clip))
        };
        self.launcher.at.map(|a| a.1).filter(holds).or_else(|| (0..rows.len()).find(holds))
    }

    pub(super) fn grid_press(&mut self, clip: u64) {
        let Some((t, slot)) = self.set.slot(clip) else { return };
        let (track, how) = (t.id, slot.launch.how);
        self.leave_square();
        let stopped = !self.playing;
        if !self.grid_from_stopped() {
            return;
        }
        if how == How::Toggle && self.on_grid(track).0 == clip {
            self.send(Command::Grid(Press::Stop { track, now: false }));
            return;
        }
        self.send(Command::Grid(Press::Start { track, clip, now: stopped, stutter: how == How::Stutter }));
        self.launcher.holding = matches!(how, How::Hold | How::Stutter).then_some(track);
        self.grid_play();
    }

    /// Start a clip, or stop it if it's going.
    pub(super) fn grid_or_stop(&mut self, clip: u64) {
        let Some(track) = self.set.slot(clip).map(|(t, _)| t.id) else { return };
        if self.on_grid(track).0 == clip {
            self.send(Command::Grid(Press::Stop { track, now: false }));
            self.status = "It stops in time with the rest".into();
            return;
        }
        let when = if self.playing { "It starts in time with the rest, and goes round" } else { "It goes round" };
        self.grid_press(clip);
        self.launcher.holding = None;
        if self.playing {
            self.status = format!("{when}. {} stops it", tips::keys("Shift+Space"));
        }
    }

    pub(super) fn grid_release(&mut self) {
        if let Some(track) = self.launcher.holding.take() {
            self.send(Command::Grid(Press::Stop { track, now: false }));
        }
    }

    /// Start a row: its clips start together, and tracks with nothing in it stop.
    pub(super) fn grid_scene(&mut self, row: usize) {
        let Some(scene) = self.set.scenes.get(row).map(|s| s.id) else { return };
        self.leave_square();
        let stopped = !self.playing;
        if !self.grid_from_stopped() {
            return;
        }
        let what: Vec<(u64, Option<u64>)> = columns(&self.set)
            .iter()
            .map(|t| (t.id, t.slots.iter().find(|s| s.scene == scene).map(|s| s.clip.id)))
            .collect();
        for (track, clip) in what {
            self.send(Command::Grid(match clip {
                Some(clip) => Press::Start { track, clip, now: stopped, stutter: false },
                None => Press::Stop { track, now: stopped },
            }));
        }
        self.grid_play();
    }

    pub(super) fn grid_stop(&mut self, track: Option<u64>) {
        let all: Vec<u64> = match track {
            Some(t) => vec![t],
            None => columns(&self.set).iter().map(|t| t.id).collect(),
        };
        if track.is_none() {
            self.status = if self.playing { "Every track stops, in time" } else { "Nothing is playing" }.into();
        }
        for track in all {
            self.send(Command::Grid(Press::Stop { track, now: false }));
        }
    }

    /// Choose a square, and show what's in it below.
    pub(super) fn grid_choose(&mut self, track: u64, row: usize) {
        self.launcher.at = Some((track, row));
        self.track = Some(track);
        self.on_notes = false;
        match there(&self.set, track, row).map(|c| c.id) {
            Some(id) => {
                if self.open != Some(id) {
                    let _ = self.update(Message::OpenClip(id));
                }
                self.selected = vec![id];
            }
            None => {
                self.selected.clear();
                self.open = None;
                self.notes.clear();
            }
        }
    }

    /// Put a clip in a square, chosen and open.
    fn grid_put(&mut self, track: u64, row: usize, clip: Clip) -> u64 {
        self.grid_put_from(track, row, clip, &[]).0
    }

    /// The same with one that's been copied, and maybe in another song: `files` are its sounds. Those that
    /// are new here are to be read.
    fn grid_put_from(
        &mut self,
        track: u64,
        row: usize,
        mut clip: Clip,
        files: &[crate::model::Sound],
    ) -> (u64, Vec<u64>) {
        let (mut id, mut new) = (0, vec![]);
        let base = self.folder();
        self.edit(|s| {
            new = super::own_sounds(s, &mut clip, files, &base);
            id = s.new_id();
            let scene = scene(s, row);
            s.put_in_slot(track, scene, Clip { id, ..round(clip) });
        });
        self.grid_choose(track, row);
        (id, new)
    }

    /// An empty square pressed: a clip to fill, or on an armed track, a recording.
    pub(super) fn grid_add(&mut self, track: u64, row: usize) {
        let Some(t) = self.set.track(track) else { return };
        if t.kind == Kind::Audio && !t.arm {
            self.grid_choose(track, row);
            self.status = "Press the red button to record here. Or drop a sound file on the window, or add one from Browse, and it goes in this square".into();
            return;
        }
        if t.arm {
            self.take_into(track, row, false);
            return;
        }
        let bar = time::bar_of(&self.set, 0.0).2;
        let name = t.name.clone();
        let blank = blank(&name, bar);
        self.grid_put(track, row, blank);
        self.panel = true;
        self.tab = Tab::Editor;
    }

    /// Whether something's being recorded into a square.
    pub fn taking_square(&self) -> bool {
        self.launcher.taking.is_some()
    }

    /// The square that's chosen, if it's empty and something could be recorded into it.
    pub(super) fn empty_square(&self) -> Option<(u64, usize)> {
        let takes = |t: &crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        self.launcher.at.filter(|(t, r)| self.set.track(*t).is_some_and(takes) && there(&self.set, *t, *r).is_none())
    }

    /// Clips are being started: it's no longer about an empty square that was chosen before.
    fn leave_square(&mut self) {
        if self.empty_square().is_some() {
            self.launcher.at = None;
        }
    }

    /// The red button, with no clips yet to be started and stopped: it's for playing the first one in.
    /// Pressed again, that's its end, and it goes round. Whether that's what it was for.
    pub(super) fn record_in_square(&mut self) -> bool {
        // Wherever that's looked at from.
        if let Some(t) = self.launcher.taking {
            self.take_into(t.track, t.row, false);
            return true;
        }
        if self.view != View::Clips {
            return false;
        }
        // Or for one that's been made and is open, with nothing in it yet.
        let blank = self
            .open_clip()
            .filter(|(_, c)| self.panel && self.tab == Tab::Editor && c.notes.is_empty() && c.audio.is_none())
            .map(|(t, c)| (t.id, c.id))
            .and_then(|(t, c)| {
                Some((t, (0..self.set.scenes.len()).find(|r| there(&self.set, t, *r).is_some_and(|x| x.id == c))?))
            });
        // Or the square itself, if it's empty and it's what's chosen.
        let blank = blank.or(self.empty_square());
        let bare = columns(&self.set).iter().all(|t| t.slots.is_empty());
        // It may count as going, silent, after a recording that was let go of.
        if blank.is_none() && !bare {
            return false;
        }
        if let Some((t, _)) = blank {
            self.track = Some(t);
        }
        let takes = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        let Some((id, kind)) = self.track.and_then(|t| self.set.track(t)).filter(takes).map(|t| (t.id, t.kind)) else {
            self.status = "Click the name of the track you want to record on, then press Record".into();
            return true;
        };
        if kind == Kind::Instrument && !self.piano_on() && self.wires.open().next().is_none() {
            self.set_piano(true);
        }
        // With nothing to keep time to, there are clicks.
        if kind == Kind::Instrument
            && (!self.playing || bare && self.set.tracks.iter().all(|t| t.clips.is_empty()))
            && !self.set.metronome
            && !self.no_click
            && self.lead.is_none()
        {
            self.clicking = true;
            self.send(Command::Click(true));
        }
        self.take_into(id, blank.map_or(0, |b| b.1), true);
        if !self.taking_square() {
            self.quiet_click();
        }
        true
    }

    /// What's being recorded into a square is let go of, and nothing's put there.
    pub(super) fn drop_take(&mut self) {
        if self.launcher.taking.take().is_some() {
            self.quiet_click();
            self.launcher.caught = None;
            self.send(Command::Catch(None));
        }
    }

    /// While it's recorded into a square: what would spoil that waits, or it's let go of first.
    pub(super) fn mind_the_take(&mut self, m: &Message) -> bool {
        let Some(t) = self.launcher.taking else { return false };
        match m {
            Message::Undo => {
                self.drop_take();
                self.status = "That recording's gone. Press the red button to try again".into();
                return true;
            }
            Message::Redo => return true,
            Message::Nudge(_)
            | Message::Tap
            | Message::TempoSubmit
            | Message::AddTempo
            | Message::TempoAt(..)
            | Message::TempoSmooth(_)
            | Message::RemoveTempo(_) => {
                let _ = self.not_yet("change the speed");
                return true;
            }
            Message::BeatsPerBar(_) | Message::AddMeter | Message::MeterAt(..) | Message::RemoveMeter(_) => {
                let _ = self.not_yet("change the beats in a bar");
                return true;
            }
            Message::New | Message::Opened(Some(_)) | Message::Template(_) | Message::ImportedProject(Some(Ok(_))) => {
                self.drop_take()
            }
            Message::RemoveTrack(id) if *id == t.track => self.drop_take(),
            _ => {}
        }
        false
    }

    fn quiet_click(&mut self) {
        if std::mem::take(&mut self.clicking) {
            self.send(Command::Click(false));
        }
    }

    /// Record what's played into a square, from the next bar; pressed again, until the next one. From
    /// a stop there can be a bar to get ready in.
    pub(super) fn take_into(&mut self, track: u64, row: usize, ready: bool) {
        let ready = ready && !self.playing;
        let audio = self.set.track(track).filter(|t| t.kind == Kind::Audio).map(|t| t.from);
        if audio.is_some_and(|f| f.of_card())
            && let Some(o) = &mut self.output
        {
            // A take of silence helps nobody.
            o.listen();
            match o.input() {
                crate::audio::InputState::Open(_) => {}
                crate::audio::InputState::Failed(e) => {
                    self.status = format!("Can't record: {e}");
                    return;
                }
                _ => {
                    // It begins by itself, once it's there.
                    self.launcher.soon = Some((track, row, ready));
                    self.record_soon = true;
                    self.status = super::OPENING.into();
                    return;
                }
            }
        }
        if !self.playing {
            if !self.grid_from_stopped() {
                return;
            }
            self.grid_play();
        }
        let run = self.player.as_ref().map_or(0.0, |p| p.shared.run());
        let bar = time::bar_of(&self.set, self.playhead.max(0.0)).2;
        let next = |b: f64| (b / bar - 1e-6).ceil() * bar;
        match &mut self.launcher.taking {
            Some(t) if t.track == track && t.row == row => {
                let to = next(run).max(t.from + bar);
                t.to = Some(to);
                if let Some(c) = &self.launcher.caught {
                    c.to.store(to.to_bits(), std::sync::atomic::Ordering::Relaxed);
                }
                self.status = "Until the next bar, then it repeats".into();
            }
            _ => {
                if self.on_grid(track).0 != 0 {
                    self.send(Command::Grid(Press::Stop { track, now: false }));
                }
                // Pressed a hair late for a bar, it's that bar that was meant.
                let from = if run % bar < 0.15 { run - run % bar } else { next(run) } + if ready { bar } else { 0.0 };
                self.launcher.taking = Some(Taking { track, row, from, to: None, clip: None });
                self.launcher.caught = None;
                if audio.is_some() {
                    let (out, rx) = rtrb::RingBuffer::new(self.rate as usize * 2 * 20); // however long the window stalls
                    let to = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(f64::INFINITY.to_bits()));
                    let c = crate::audio::Catching { track, from, to: to.clone(), out };
                    self.send(Command::Catch(Some(Box::new(c))));
                    self.launcher.caught = Some(Caught { to, from: rx, sound: vec![], id: None });
                }
                self.status =
                    "Play from the next bar. Press the red button or the square to end it, and it repeats".into();
            }
        }
    }

    /// What's been heard between two beats played, as a clip.
    fn heard_between(&self, from: f64, to: f64, name: &str) -> Clip {
        let ev: Vec<_> = self
            .launcher
            .heard
            .iter()
            .filter(|h| h.playing && h.note.beat >= from - 0.12 && h.note.beat < to)
            .map(|h| h.note)
            .collect();
        let mut c = blank(name, to - from);
        c.notes = edit::pair_notes(&ev, to)
            .into_iter()
            .map(|(at, mut n)| {
                n.start = (at - from).max(0.0);
                n.length = n.length.min(to - from - n.start).max(1.0 / 64.0);
                n
            })
            .collect();
        c.moved = edit::recorded_moves(&ev);
        for m in &mut c.moved {
            m.points.iter_mut().for_each(|p| p.beat = (p.beat - from).max(0.0));
        }
        c
    }

    /// Now and then: what was heard, and a recording into a square that's come to its end.
    pub(super) fn grid_tick(&mut self) {
        let Some(p) = &mut self.player else { return };
        while let Ok(h) = p.heard.pop() {
            self.launcher.heard.push_back(h);
            if self.launcher.heard.len() > 20_000 {
                self.launcher.heard.pop_front();
            }
        }
        while let Ok(t) = p.turned.pop() {
            self.launcher.turned.push(t);
        }
        if let Some(c) = &mut self.launcher.caught {
            while let Ok(x) = c.from.pop() {
                c.sound.push(x);
            }
        }
        let run = p.shared.run();
        let Some(t) = self.launcher.taking else { return };
        // What comes in late is still to come when its time's up.
        let from = self.set.track(t.track).map(|t| t.from).unwrap_or_default();
        let late = p.shared.late(from) * self.set.tempo / 60.0;
        if !self.playing {
            // Stopped: what there is of it is kept, in whole bars.
            self.launcher.taking = None;
            self.quiet_click();
            let bar = time::bar_of(&self.set, 0.0).2;
            let end = t.from + ((run - t.from) / bar).ceil().max(1.0) * bar;
            if run > t.from {
                self.finish_take(t, end);
                self.keep_caught(t.from, end);
            }
            self.launcher.caught = None;
            self.send(Command::Catch(None));
            return;
        }
        let Some(to) = t.to else { return };
        // Ready a little early, so that it goes round without missing its first beat; then once
        // more with what was played in the meantime.
        if t.clip.is_none() && run > to - 0.5 {
            let clip = self.finish_take(t, to);
            self.quiet_click();
            self.send(Command::Grid(Press::Start { track: t.track, clip, now: false, stutter: false }));
            self.launcher.taking = Some(Taking { clip: Some(clip), ..t });
        } else if let Some(id) = t.clip
            && run > to + 0.05 + late
        {
            if self.launcher.caught.is_some() {
                self.keep_caught(t.from, to);
                self.launcher.caught = None;
                self.launcher.taking = None;
                self.send(Command::Catch(None));
                return;
            }
            let c = self.heard_between(t.from, to, "");
            if let Some(x) = self.set.clip_mut(id) {
                (x.notes, x.moved) = (c.notes, c.moved);
            }
            self.sync();
            self.launcher.taking = None;
        }
    }

    fn finish_take(&mut self, t: Taking, to: f64) -> u64 {
        let name = self.set.track(t.track).map(|t| t.name.clone()).unwrap_or_default();
        if self.launcher.caught.is_some() {
            return self.caught_so_far(t, to, &name);
        }
        let c = self.heard_between(t.from, to, &name);
        self.grid_put(t.track, t.row, c)
    }

    /// How many samples (two a frame) there are between two beats played.
    fn samples_between(&self, from: f64, to: f64) -> usize {
        ((to - from) * 60.0 / self.set.tempo * self.rate).round() as usize * 2
    }

    /// A clip of the sound caught so far, silent where it isn't yet: it starts over in time, and
    /// the rest is there before it's reached.
    fn caught_so_far(&mut self, t: Taking, to: f64, name: &str) -> u64 {
        let long = self.samples_between(t.from, to);
        let id = self.set.new_id();
        let Some(c) = &mut self.launcher.caught else { return 0 };
        c.id = Some(id);
        let mut sound = c.sound.clone();
        sound.resize(long, 0.0);
        self.pool.sounds.insert(id, std::sync::Arc::new(crate::pool::Audio::new(sound)));
        self.send_pool();
        let part = crate::model::AudioPart { sound: id, warp: Some(self.set.tempo), ..Default::default() };
        let mut clip = blank(name, to - t.from);
        clip.audio = Some(part);
        let made = self.grid_put(t.track, t.row, clip);
        // Its file's named now, and written when it's whole.
        let stamp = std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        let file = format!("{}-{stamp}-{id}.wav", super::sanitize(name));
        let path = self.recordings_dir().join(file);
        let path = match self.path.as_ref().and_then(|p| p.parent()) {
            Some(b) => path.strip_prefix(b).map(|p| p.to_path_buf()).unwrap_or(path),
            None => path,
        };
        let path = path.to_string_lossy().into_owned();
        self.set.sounds.push(crate::model::Sound { id, name: format!("{name} take"), path });
        self.sync();
        made
    }

    /// It's all here: the whole of it into the clip, and into a file.
    fn keep_caught(&mut self, from: f64, to: f64) {
        let long = self.samples_between(from, to);
        let Some(Caught { id: Some(id), sound, .. }) = &mut self.launcher.caught else { return };
        sound.resize(long, 0.0);
        let (id, sound) = (*id, std::sync::Arc::new(crate::pool::Audio::new(std::mem::take(sound))));
        self.pool.sounds.insert(id, sound.clone());
        self.send_pool();
        // A path that isn't beside the project is whole already.
        let base = self.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()).unwrap_or_default();
        if let Some(s) = self.set.sound(id) {
            let _ = std::fs::create_dir_all(self.recordings_dir());
            if let Err(e) = crate::pool::write_wav(&base.join(&s.path), &sound.data, self.rate as u32) {
                self.status = format!("Couldn't save the recording: {e}");
            }
        }
    }

    /// Make a clip of what was last played, recording or not.
    pub(super) fn keep_played(&mut self) {
        let nothing = "Nothing's been played on a keyboard yet. Play something, then press this to keep it";
        let Some(last) = self.launcher.heard.back().copied() else {
            self.status = nothing.into();
            return;
        };
        let armed = self.set.tracks.iter().find(|t| t.arm && t.kind == Kind::Instrument).map(|t| t.id);
        let Some(track) = armed.or_else(|| self.playable().map(|t| t.id)) else {
            self.status = "Choose a synth or drum track to put it on".into();
            return;
        };
        // Heard while the song was stopped, it's in seconds.
        let per = if last.playing { 1.0 } else { self.set.tempo / 60.0 };
        // Back to the last long silence (a key that came up went down before it, however long ago).
        let mut down = 0u128;
        let mut from = last.note.beat * per;
        for h in self.launcher.heard.iter().rev() {
            let b = h.note.beat * per;
            if h.playing != last.playing
                || b > from + 1e-6
                || (from - b > 8.0 && down == 0)
                || last.note.beat * per - b > 64.0
            {
                break;
            }
            if h.note.what == crate::audio::Played::Note {
                let bit = 1u128 << (h.note.key & 0x7f);
                down = if h.note.on { down & !bit } else { down | bit };
            }
            from = b;
        }
        let bar = time::bar_of(&self.set, 0.0).2;
        let to = last.note.beat * per;
        if last.playing {
            from = ((from + 0.12) / bar).floor() * bar;
        }
        let to = from + ((to - from) / bar - 0.05).ceil().max(1.0) * bar;
        if !last.playing {
            for h in &mut self.launcher.heard {
                if !h.playing {
                    h.note.beat *= per;
                    h.playing = true;
                }
            }
        }
        let name = self.set.track(track).map(|t| t.name.clone()).unwrap_or_default();
        let c = self.heard_between(from, to, &name);
        self.launcher.heard.clear();
        if c.notes.is_empty() {
            self.status = nothing.into();
            return;
        }
        let n = c.notes.len();
        if self.view == View::Clips {
            let row = (0..).find(|r| there(&self.set, track, *r).is_none()).unwrap_or(0);
            self.grid_put(track, row, c);
        } else {
            // Where it was played, if that's free; or after what's there.
            let run = self.player.as_ref().map_or(0.0, |p| p.shared.run());
            let long = c.length;
            let mut at =
                if last.playing { from - (run - self.playhead) } else { time::bar_of(&self.set, self.playhead).1 };
            let mut made = 0;
            self.edit(|s| {
                made = s.new_id();
                if let Some(t) = s.track_mut(track) {
                    let taken = t.clips.iter().any(|x| x.start < at + long - 1e-6 && x.start + x.length > at + 1e-6);
                    if at < 0.0 || taken {
                        at = t.clips.iter().map(|x| x.start + x.length).fold(0.0, f64::max);
                    }
                    t.clips.push(Clip { id: made, start: at, ..c });
                }
            });
            let _ = self.update(Message::OpenClip(made));
        }
        self.status = format!("Kept what you played: {n} note{}", if n == 1 { "" } else { "s" });
    }

    /// Put the song into the grid: a row for each of its parts, or if they've no names, for each
    /// place where some clips start.
    pub(super) fn grid_from_song(&mut self) {
        let tracks: Vec<u64> = columns(&self.set).iter().map(|t| t.id).collect();
        let mut starts: Vec<f64> = columns(&self.set).iter().flat_map(|t| t.clips.iter().map(|c| c.start)).collect();
        starts.sort_by(f64::total_cmp);
        starts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let Some(begins) = starts.first().copied() else {
            self.status = "There's nothing on the timeline yet. Press a square to add a clip".into();
            return;
        };
        let mut parts = edit::parts(&self.set);
        if let Some(named) = parts.first().map(|p| p.0).filter(|n| begins < n - 1e-6) {
            // What comes before the first name.
            parts.insert(0, (0.0, named, String::new()));
        }
        // Each row's name, and what's in it.
        let mut rows: Vec<(String, Vec<(u64, Clip)>)> = vec![];
        // A recording can't have quiet put before it, as notes can.
        let mut early = None;
        for (from, to, name) in &parts {
            let all: Vec<_> = tracks.iter().map(|t| (*t, edit::as_loops(&self.set, *t, *from, *to))).collect();
            let late = |c: &Clip| c.audio.is_some() && c.start > from + 0.01;
            early = early.or(all.iter().find(|(_, c)| c.first().is_some_and(late)).map(|(t, _)| *t));
            // A row more for each recording there wasn't room for, with all the rest playing on.
            for n in 0..all.iter().map(|(_, c)| c.len()).max().unwrap_or(0) {
                let row = all.iter().filter_map(|(t, c)| c.get(n).or(c.last()).map(|c| (*t, c.clone()))).collect();
                let name = if n == 0 || name.is_empty() { name.clone() } else { format!("{name} {}", n + 1) };
                rows.push((name, row));
            }
        }
        let by_part = !parts.is_empty();
        if !by_part {
            for at in &starts {
                let here = |c: &&Clip| (c.start - at).abs() < 1e-6;
                let of = |t: &&Track| t.clips.iter().find(here).map(|c| (t.id, c.clone()));
                rows.push((String::new(), columns(&self.set).iter().filter_map(of).collect()));
            }
        }
        rows.truncate(32);
        let first = self
            .set
            .scenes
            .iter()
            .rposition(|x| self.set.tracks.iter().any(|t| t.slots.iter().any(|s| s.scene == x.id)));
        let first = first.map_or(0, |i| i + 1);
        self.edit(|s| {
            for (i, (name, row)) in rows.into_iter().enumerate() {
                let sc = scene(s, first + i);
                if !name.is_empty() {
                    s.scenes[first + i].name = name;
                }
                for (t, c) in row {
                    let id = s.new_id();
                    s.put_in_slot(t, sc, Clip { id, ..round(c) });
                }
            }
        });
        self.status = if let Some(t) = early.and_then(|t| self.set.track(t)) {
            format!(
                "Each part of your song is a row. {} starts with its row, not partway in as it does in the song",
                t.name
            )
        } else if by_part {
            "Each part of your song is a row. Press the arrow by its name to play it".into()
        } else {
            "Your song's clips are here now. Press one to start it".into()
        };
    }

    /// A clip from the timeline into the first empty square of its track.
    pub(super) fn clip_to_grid(&mut self, clip: u64) {
        let Some((t, c)) = self.set.clip(clip) else { return };
        let (track, c) = (t.id, c.clone());
        let row = (0..).find(|r| there(&self.set, track, *r).is_none()).unwrap_or(0);
        self.view = View::Clips;
        self.grid_put(track, row, c);
    }

    /// A clip from the grid onto the timeline: at the playhead's bar, or after what's there.
    pub(super) fn grid_to_song(&mut self, clip: u64) {
        let Some((t, c)) = self.set.clip(clip) else { return };
        let (track, c) = (t.id, c.clone());
        let mut at = time::bar_of(&self.set, self.playhead.max(0.0)).1;
        let mut id = 0;
        self.edit(|s| {
            id = s.new_id();
            if let Some(t) = s.track_mut(track) {
                if t.clips.iter().any(|x| x.start < at + c.length - 1e-6 && x.start + x.length > at + 1e-6) {
                    at = t.clips.iter().map(|x| x.start + x.length).fold(at, f64::max);
                }
                t.clips.push(Clip { id, start: at, ..c });
            }
        });
        let _ = self.update(Message::SetView(View::Arrange));
        self.selected = vec![id];
        self.status = "It's on the timeline too. Drag its right edge to go on for longer".into();
    }

    pub(super) fn grid_move(&mut self, clip: u64, track: u64, row: usize, copy: bool) {
        let Some((from, slot)) = self.set.slot(clip) else { return };
        let same = self.set.track(track).is_some_and(|t| t.kind == from.kind);
        if !same {
            self.status = "Recordings go on audio tracks, and notes on the others".into();
            return;
        }
        let (from, slot) = (from.id, slot.clone());
        self.edit(|s| {
            let sc = scene(s, row);
            if !copy && let Some(t) = s.track_mut(from) {
                t.slots.retain(|x| x.clip.id != clip);
            }
            let id = if copy { s.new_id() } else { clip };
            if let Some(t) = s.track_mut(track) {
                t.slots.retain(|x| x.scene != sc);
                t.slots.push(crate::model::Slot { scene: sc, clip: Clip { id, ..slot.clip }, launch: slot.launch });
            }
        });
        self.grid_choose(track, row);
    }

    /// Keys that do something else here than on the timeline: what's still to be done, if it's one.
    pub(super) fn grid_instead(&mut self, m: &Message) -> Option<Task<Message>> {
        if self.view != View::Clips || self.in_notes() || self.on_notes() {
            return None;
        }
        let Some((track, row)) = self.launcher.at else { return None };
        let clip = there(&self.set, track, row).cloned();
        match (m, clip) {
            (Message::DeleteSelected, Some(c)) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(track) {
                        t.slots.retain(|x| x.clip.id != c.id);
                    }
                });
                self.grid_choose(track, row);
                self.status = format!("Deleted {}. Undo ({}) brings it back", c.name, tips::keys("Cmd+Z"));
            }
            (Message::Duplicate, Some(c)) => {
                let to = (row + 1..).find(|r| there(&self.set, track, *r).is_none()).unwrap_or(row + 1);
                self.grid_move(c.id, track, to, true);
            }
            (Message::Copy, Some(c)) => {
                self.note_clipboard.0.clear();
                self.clipboard = vec![(0, c)];
                self.note_sounds();
                self.status = "Copied. Choose another square, then paste".into();
            }
            (Message::Cut, Some(c)) => {
                self.note_clipboard.0.clear();
                self.clipboard = vec![(0, c)];
                self.note_sounds();
                return self.grid_instead(&Message::DeleteSelected);
            }
            (Message::Paste, _) => {
                let Some((_, c)) = self.clipboard.first().cloned() else { return None };
                let audio = self.set.track(track).is_some_and(|t| t.kind == Kind::Audio);
                if audio != c.audio.is_some() {
                    self.status = "Recordings go on audio tracks, and notes on the others".into();
                    return Some(Task::none());
                }
                let (_, new) = self.grid_put_from(track, row, c, &self.copied_sounds.clone());
                return Some(self.read_pasted(&new));
            }
            _ => return None,
        }
        Some(Task::none())
    }

    /// What was just added to the timeline goes in the chosen square instead, if this is where
    /// it was added from.
    pub(super) fn put_in_square(&mut self, clip: u64) {
        if self.view != View::Clips {
            return;
        }
        let Some((t, c)) = self.set.clip(clip) else { return };
        let (track, c) = (t.id, c.clone());
        let chosen = self.launcher.at.filter(|a| a.0 == track).map(|a| a.1);
        let to = self.launcher.into.take().or(chosen).unwrap_or(0);
        // One with nothing in it yet is there to be filled.
        let blank = there(&self.set, track, to).is_some_and(|c| c.notes.is_empty() && c.audio.is_none());
        let row = if blank { to } else { free(&self.set, track, to) };
        // One step to undo, with the adding of it.
        let scene = scene(&mut self.set, row);
        if let Some(t) = self.set.track_mut(track) {
            t.clips.retain(|x| x.id != clip);
        }
        self.set.put_in_slot(track, scene, round(c));
        self.sync();
        let browsing = self.tab == Tab::Browse;
        self.grid_choose(track, row);
        if browsing {
            // There may be more to come from there.
            self.tab = Tab::Browse;
        }
        self.status = "It's in the grid. Press its arrow to start it".into();
    }

    /// Lay what the grid played while recording onto the timeline.
    pub fn lay_down(&mut self, end: f64) {
        let turned = std::mem::take(&mut self.launcher.turned);
        let tracks: Vec<u64> = columns(&self.set).iter().map(|t| t.id).collect();
        if !turned.iter().any(|t| tracks.contains(&t.track)) {
            return;
        }
        let began = turned.iter().map(|t| t.beat).fold(f64::INFINITY, f64::min);
        let over = |c: &Clip| c.start < end - 1e-6 && c.start + c.length > began + 1e-6;
        let was_there = columns(&self.set)
            .iter()
            .any(|t| turned.iter().any(|x| x.track == t.id && x.on != On::Song) && t.clips.iter().any(over));
        let rows = self.rows_played(&turned);
        self.edit(|s| {
            // Whole rows are parts of the song, by their names, in place of the parts there were.
            if !rows.is_empty() {
                let after = edit::parts(s).into_iter().find(|p| p.0 < end - 1e-6 && p.1 > end + 1e-6).map(|p| p.2);
                let goes_on = !s.markers.iter().any(|m| (m.beat - end).abs() < 1e-6);
                s.markers.retain(|m| m.beat < began - 1e-6 || m.beat >= end - 1e-6);
                s.markers.extend(rows.into_iter().map(|(beat, name)| Marker { beat, name }));
                if let Some(name) = after.filter(|_| goes_on) {
                    s.markers.push(Marker { beat: end, name });
                }
                s.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            }
            for track in tracks {
                let mine: Vec<&Turned> = turned.iter().filter(|t| t.track == track).collect();
                for (i, t) in mine.iter().enumerate() {
                    let to = mine.get(i + 1).map_or(end, |n| n.beat);
                    if to - t.beat < 1.0 / 64.0 || t.on == On::Song {
                        continue;
                    }
                    edit::clear(s, track, t.beat, to);
                    let On::Clip { clip, .. } = t.on else { continue };
                    let Some(c) = s.slot(clip).map(|(_, x)| x.clip.clone()) else { continue };
                    let id = s.new_id();
                    let mut c = Clip { id, start: t.beat - t.into, length: t.into + to - t.beat, ..c };
                    if c.looped.is_none() {
                        c.length = c.length.min(s.clip(clip).map_or(c.length, |(_, c)| c.length));
                    }
                    if let Some(x) = s.track_mut(track) {
                        x.clips.push(c);
                    }
                    if t.into > 1e-6 {
                        edit::trim(s, id, t.beat, to - t.beat);
                    }
                }
            }
        });
        // There to be looked at in Arrange, and heard with Play.
        self.launcher.began = Some(began);
        self.status = if was_there {
            format!(
                "What you played is in Arrange now, in place of what was there. Undo ({}) puts that back",
                tips::keys("Cmd+Z")
            )
        } else {
            "What you played is a song now. It's in Arrange".into()
        };
    }

    /// When whole rows of the grid began, of all that was played, and what they're called.
    fn rows_played(&self, turned: &[Turned]) -> Vec<(f64, String)> {
        let tracks: Vec<u64> = columns(&self.set).iter().map(|t| t.id).collect();
        let mut times: Vec<f64> = turned.iter().map(|t| t.beat).collect();
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        let mut rows: Vec<(f64, String)> = vec![];
        for at in times {
            let on = |track: u64| turned.iter().rfind(|t| t.track == track && t.beat < at + 0.01).map(|t| t.on);
            let row = self.set.scenes.iter().find(|x| {
                let mut any = false;
                tracks.iter().all(|t| {
                    let slot = self.set.track(*t).and_then(|t| t.slots.iter().find(|s| s.scene == x.id));
                    any |= slot.is_some();
                    match (slot, on(*t)) {
                        (Some(s), Some(On::Clip { clip, .. })) => s.clip.id == clip,
                        (None, Some(On::Nothing)) => true,
                        // Nothing on it anywhere, so it makes no difference.
                        (None, None | Some(On::Song)) => self.set.track(*t).is_some_and(|t| t.clips.is_empty()),
                        _ => false,
                    }
                }) && any
            });
            if let Some(x) = row
                && rows.last().is_none_or(|(_, n)| *n != x.name)
            {
                rows.push((at, x.name.clone()));
            }
        }
        rows
    }

    pub(super) fn grid_rename(&mut self, scene: Option<u64>) -> Task<Message> {
        self.launcher.naming = scene;
        if scene.is_some() { iced::widget::operation::focus("scene") } else { Task::none() }
    }

    /// The crossfader, if any track's on it.
    pub(super) fn crossfader(&self) -> Option<Element<'_, Message>> {
        let on = |side: i8| -> String {
            let v: Vec<&str> = self.set.tracks.iter().filter(|t| t.side == side).map(|t| t.name.as_str()).collect();
            match v[..] {
                [] => "Nothing".into(),
                [one] => one.into(),
                _ => format!("{} tracks", v.len()),
            }
        };
        self.set.tracks.iter().any(|t| t.side != 0).then(|| {
            row![
                text(on(-1)).size(12).font(SANS).color(MINT()),
                super::say::slider(-1.0..=1.0, self.set.crossfade, Message::Crossfade)
                    .named("Crossfader")
                    .shows(super::say::side)
                    .step(0.01_f32)
                    .width(140)
                    .on_release(Message::Released)
                    .style(either_way(VIOLET(), (self.set.crossfade + 1.0) / 2.0)),
                text(on(1)).size(12).font(SANS).color(ROSE()),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        })
    }

    pub fn clips_view(&self) -> Element<'_, Message> {
        let waits = pick_list(Wait::ALL.to_vec(), Some(self.set.wait), Message::GridWait)
            .named("Clips start on")
            .text_size(12)
            .padding([4, 8])
            .style(picker);
        let mut tools = row![
            text("Clips start").size(12).font(SANS).color(DIM()),
            tips::tip(
                waits,
                "When a clip you press begins, so that it comes in in time",
                "",
                iced::widget::tooltip::Position::Bottom
            ),
            small("Stop all", false, ROSE(), Message::GridStop(None)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if self.grid_going() && self.playing {
            tools = tools.push(small("Back to the song", false, AMBER(), Message::GridSong));
        }
        tools = tools.push(self.crossfader());
        tools = tools.push(small("Keep what I played", false, MINT(), Message::KeepPlayed));
        let empty = self.set.tracks.iter().all(|t| t.slots.is_empty());
        if empty && self.set.tracks.iter().any(|t| !t.clips.is_empty()) {
            tools = tools.push(small("Fill it from the timeline", true, MINT(), Message::GridFromSong));
        }
        tools = tools.push(Space::new().width(Fill));
        if let Some(id) = self.launcher.naming
            && let Some(s) = self.set.scenes.iter().find(|s| s.id == id)
        {
            tools = tools.push(
                text_input("Name", &s.name)
                    .named("Row name")
                    .id("scene")
                    .on_input(move |n| Message::SceneName(id, n))
                    .on_submit(Message::SceneRename(None))
                    .on_escape(Message::NameBack)
                    .size(12)
                    .width(160)
                    .padding([4, 7])
                    .style(field),
            );
        }
        let add = |label: &'static str, k: Kind, inst| small(label, false, VIOLET(), Message::AddTrack(k, inst));
        use crate::model::Instrument;
        tools = tools.push(
            row![
                dim("Add a track"),
                add("Synth", Kind::Instrument, Instrument::prism(Some("Pluck"))),
                add("Drums", Kind::Instrument, Instrument::kit()),
                add("Piano", Kind::Instrument, Instrument::sampler("Grand piano")),
                add("Audio", Kind::Audio, Instrument::kit()),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
        let cols = columns(&self.set);
        let rows = (self.set.scenes.len() + 1).max(LEAST);
        let mut size = Size::new(SCENES + COL * cols.len() as f32 + 8.0, HEAD + ROW * rows as f32 + 6.0);
        if self.holding.is_some() {
            // Room for a track of its own, wherever there's nothing yet.
            size.width = (size.width + COL).max(self.size.0);
        }
        let run = self.player.as_ref().map_or(0.0, |p| p.shared.run());
        let now = cols.iter().map(|t| self.on_grid(t.id)).collect();
        let grid = canvas_of(Squares {
            set: &self.set,
            cols,
            rows,
            now,
            at: self.launcher.at,
            track: self.track,
            taking: self.launcher.taking.map(|t| (t.track, t.row, run >= t.from)),
            blink: run.fract() < 0.5,
            playing: self.playing,
            pads: self.on_pads(),
            holding: self.holding.clone(),
        })
        .width(size.width)
        .height(size.height);
        let grid = super::say::many("Clip grid", grid, |a| self.square_words(a));
        let both = scrollable::Direction::Both { vertical: Default::default(), horizontal: Default::default() };
        let body: Element<_> = scrollable(grid).id("squares").direction(both).width(Fill).height(Fill).into();
        column![container(tools).padding([8, 12]).width(Fill).style(panel), body].height(Fill).into()
    }

    /// How a clip in the grid starts, over its notes.
    pub(super) fn launch_line(&self, clip: u64) -> Option<Element<'_, Message>> {
        let (_, slot) = self.set.slot(clip)?;
        let l = slot.launch.clone();
        let word = |s: &'static str| dim(s);
        let a = l.clone();
        let how = pick_list(How::ALL.to_vec(), Some(l.how), move |how| {
            Message::Launching(clip, Launching { how, ..a.clone() })
        })
        .named("Pressing it");
        #[derive(Clone, PartialEq)]
        struct When(Option<Wait>);
        impl std::fmt::Display for When {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self.0 {
                    Some(w) => w.fmt(f),
                    None => f.write_str("As the grid does"),
                }
            }
        }
        let whens: Vec<When> = std::iter::once(None).chain(Wait::ALL.map(Some)).map(When).collect();
        let a = l.clone();
        let when = pick_list(whens, Some(When(l.wait)), move |w| {
            Message::Launching(clip, Launching { wait: w.0, ..a.clone() })
        })
        .named("When it starts");
        #[derive(Clone, PartialEq)]
        struct What(Option<Go>);
        impl std::fmt::Display for What {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self.0 {
                    Some(g) => g.fmt(f),
                    None => f.write_str("it plays on"),
                }
            }
        }
        let whats: Vec<What> = std::iter::once(None).chain(Go::ALL.map(Some)).map(What).collect();
        let bar = time::bar_of(&self.set, 0.0).2;
        let long = slot.clip.looped.map_or(slot.clip.length, |x| x.end - x.start);
        let a = l.clone();
        let go = pick_list(whats, Some(What(l.then.map(|t| t.go))), move |g| {
            let then = g.0.map(|go| Then { go, ..a.then.unwrap_or(Then { after: long, go, chance: 1.0 }) });
            Message::Launching(clip, Launching { then, ..a.clone() })
        })
        .named("And then");
        let mut line = row![
            word("Pressing it"),
            how.text_size(11).padding([4, 7]).style(picker),
            word("When"),
            when.text_size(11).padding([4, 7]).style(picker),
            small(
                "Carry on",
                l.carry_on,
                VIOLET(),
                Message::Launching(clip, Launching { carry_on: !l.carry_on, ..l.clone() })
            ),
            word("Then"),
            go.text_size(11).padding([4, 7]).style(picker),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if let Some(t) = l.then {
            let after =
                |after: f64| Message::Launching(clip, Launching { then: Some(Then { after, ..t }), ..l.clone() });
            let bars = t.after / bar;
            line = line.push(word("after"));
            line = line.push(small("-", false, VIOLET(), after((t.after - bar).max(bar))));
            line = line.push(text(format!("{bars:.0} bar{}", if bars == 1.0 { "" } else { "s" })).size(11).font(MONO));
            line = line.push(small("+", false, VIOLET(), after(t.after + bar)));
            let to = if t.chance > 0.99 {
                0.75
            } else if t.chance > 0.6 {
                0.5
            } else if t.chance > 0.3 {
                0.25
            } else {
                1.0
            };
            let words = if t.chance > 0.99 {
                "every time".to_string()
            } else {
                format!("{:.0}% of the time", t.chance * 100.0)
            };
            line = line.push(small(
                words,
                t.chance < 0.99,
                AMBER(),
                Message::Launching(clip, Launching { then: Some(Then { chance: to, ..t }), ..l.clone() }),
            ));
        }
        Some(container(line).padding([0, 10]).into())
    }
}

fn blank(name: &str, length: f64) -> Clip {
    Clip {
        id: 0,
        name: name.into(),
        start: 0.0,
        length,
        notes: vec![],
        looped: Some(Looped { start: 0.0, end: length, from: 0.0 }),
        moved: vec![],
        carries: vec![],
        groove: None,
        audio: None,
        color: None,
        mute: false,
        takes: vec![],
        script: None,
    }
}

struct Squares<'a> {
    set: &'a Set,
    cols: Vec<&'a Track>,
    rows: usize,
    now: Vec<(u64, u64, f64)>,
    at: Option<(u64, usize)>,
    track: Option<u64>,
    /// Being recorded into, and whether it's begun.
    taking: Option<(u64, usize, bool)>,
    blink: bool,
    playing: bool,
    /// The squares there are pads for on a controller: the first column and row, and how many.
    pads: Option<(usize, usize, usize, usize)>,
    /// What's being dragged here from Browse.
    holding: Option<Hear>,
}

#[derive(Default)]
struct Hand {
    last: Option<Click>,
    /// A clip picked up: which, from where, and where it is now.
    drag: Option<(u64, Point, Point)>,
    pressed: bool,
    modifiers: keyboard::Modifiers,
}

#[derive(Clone, Copy, PartialEq)]
enum Over {
    Scene(usize, bool),
    /// A track's name, or its stop.
    Track(usize, bool),
    /// A square, and whether its starting end.
    Square(usize, usize, bool),
}

impl Squares<'_> {
    fn over(&self, p: Point) -> Option<Over> {
        let row = ((p.y - HEAD) / ROW).floor();
        if p.y >= HEAD && row as usize >= self.rows {
            return None;
        }
        if p.x < SCENES {
            return (p.y >= HEAD).then_some(Over::Scene(row as usize, p.x < START + 6.0));
        }
        let c = ((p.x - SCENES) / COL) as usize;
        let x = p.x - SCENES - c as f32 * COL;
        if c >= self.cols.len() {
            return None;
        }
        if p.y < HEAD {
            return Some(Over::Track(c, x > COL - 32.0));
        }
        Some(Over::Square(c, row as usize, x < START))
    }
    /// Where what's held would go: a track that can take it, or a new one, and the row.
    fn landing(&self, what: &Hear, p: Point) -> (Option<usize>, usize) {
        let row = (((p.y - HEAD) / ROW).max(0.0) as usize).min(self.rows - 1);
        let c = ((p.x - SCENES) / COL).floor();
        let c = Some(c as usize).filter(|i| c >= 0.0 && self.cols.get(*i).is_some_and(|t| what.suits(t)));
        let sound = what.whole();
        (c, c.filter(|_| !sound).map_or(row, |c| free(self.set, self.cols[c].id, row)))
    }
    /// Where the "…" is that opens the menu of what's here: on every scene, and on the clip and the
    /// track that are chosen.
    fn dots(&self, at: Over) -> Option<Rectangle> {
        let small = |x, y| Some(Rectangle::new(Point::new(x, y), Size::new(28.0, 22.0)));
        match at {
            Over::Scene(r, _) if r < self.set.scenes.len() => {
                small(SCENES - 34.0, HEAD + r as f32 * ROW + ROW / 2.0 - 11.0)
            }
            Over::Square(c, r, _) if self.at == Some((self.cols[c].id, r)) && self.clip(c, r).is_some() => {
                let q = self.rect(c, r);
                small(q.x + q.width - 28.0, q.y)
            }
            Over::Track(c, _) if self.track == Some(self.cols[c].id) => {
                small(SCENES + c as f32 * COL + COL - 68.0, HEAD / 2.0 - 13.0)
            }
            _ => None,
        }
    }
    fn menu(&self, at: Over) -> Option<MenuOf> {
        match at {
            Over::Square(c, r, _) => Some(MenuOf::Square(self.cols[c].id, r)),
            Over::Scene(r, _) if r < self.set.scenes.len() => Some(MenuOf::Scene(r)),
            Over::Scene(..) => None,
            Over::Track(c, _) => Some(MenuOf::Track(self.cols[c].id)),
        }
    }
    fn rect(&self, c: usize, r: usize) -> Rectangle {
        square(c, r)
    }
    /// The top square of a track with no clips at all: it says what it's for, and one click does it.
    /// The square under a new track's first, which has something ready-made to begin with, as Arrange does.
    fn ready(&self, c: usize, r: usize) -> bool {
        self.cols.get(c).is_some_and(|t| {
            let bare = t.slots.is_empty() && t.clips.is_empty() && t.hears.is_none();
            r == 1 && t.kind == Kind::Instrument && bare && !t.arm && self.taking.is_none()
        })
    }

    fn first(&self, c: usize, r: usize) -> bool {
        r == 0 && (0..self.rows).all(|r| self.clip(c, r).is_none())
    }
    fn clip(&self, c: usize, r: usize) -> Option<&Clip> {
        there(self.set, self.cols[c].id, r)
    }

    // ---- drawing

    /// The top of a column: the track's name, and what stops it.
    fn draw_track(&self, f: &mut Frame, column: usize, over: Option<Over>, pointer: Option<Point>) {
        let t = self.cols[column];
        let x = SCENES + column as f32 * COL;
        let color = track_color(t.color);
        let chosen = self.track == Some(t.id);
        let line = alpha(color, if chosen { 1.0 } else { 0.5 });
        f.fill_rectangle(Point::new(x + 3.0, HEAD - 4.0), Size::new(COL - 6.0, 2.0), line);
        let name = cut(&t.name, if chosen { 9 } else { 13 });
        words(f, name, Point::new(x + 8.0, HEAD / 2.0 - 2.0), if chosen { TEXT() } else { color }, 13.0);
        self.draw_dots(f, Over::Track(column, false), DIM(), pointer);
        // Stop's lit when there's something to stop.
        let (on, next, _) = self.now[column];
        let going = on != 0 && on != NOTHING;
        let stop = if next == NOTHING && self.blink {
            TEXT()
        } else if going || over == Some(Over::Track(column, true)) {
            ROSE()
        } else {
            alpha(DIM(), 0.5)
        };
        f.fill_rectangle(Point::new(x + COL - 22.0, HEAD / 2.0 - 7.0), Size::new(10.0, 10.0), stop);
        if t.arm {
            f.fill(&Path::circle(Point::new(x + COL - 36.0, HEAD / 2.0 - 2.0), 4.0), ROSE());
        }
    }

    /// The start of a row: its name, and what starts all of it.
    fn draw_scene(&self, f: &mut Frame, row: usize, over: Option<Over>, pointer: Option<Point>, width: f32) {
        let y = HEAD + row as f32 * ROW + ROW / 2.0;
        let hot = matches!(over, Some(Over::Scene(r, _)) if r == row);
        if let Some(scene) = self.set.scenes.get(row) {
            let clips = (0..self.cols.len()).filter_map(|c| self.clip(c, row).map(|clip| self.now[c].0 == clip.id));
            let (count, on) = clips.fold((0, 0), |(count, on), plays| (count + 1, on + plays as usize));
            let color = match (count > 0 && on == count, hot) {
                (true, _) => MINT(),
                (_, true) => TEXT(),
                _ => mix(DIM(), TEXT(), 0.4),
            };
            if count > 0 {
                f.fill(&triangle(Point::new(18.0, y), 13.0), color);
            }
            words(f, cut(&scene.name, 11), Point::new(36.0, y), color, 13.0);
            let dots = if hot { mix(DIM(), TEXT(), 0.5) } else { alpha(DIM(), 0.7) };
            self.draw_dots(f, Over::Scene(row, false), dots, pointer);
        } else if row == self.set.scenes.len() {
            words(f, "+ Scene".into(), Point::new(36.0, y), if hot { TEXT() } else { DIM() }, 12.0);
        }
        f.fill_rectangle(Point::new(0.0, y + ROW / 2.0), Size::new(width, 1.0), alpha(LINE(), 0.4));
    }

    /// The three dots that open a menu.
    fn draw_dots(&self, f: &mut Frame, at: Over, color: iced::Color, pointer: Option<Point>) {
        let Some(d) = self.dots(at) else { return };
        let hot = pointer.is_some_and(|p| d.contains(p));
        for i in 0..3 {
            let at = Point::new(d.center_x() + (i as f32 - 1.0) * 5.0, d.center_y());
            f.fill(&Path::circle(at, 1.5), if hot { TEXT() } else { color });
        }
    }

    /// What's on a controller's pads: its corners.
    fn draw_pads(&self, f: &mut Frame) {
        let Some((column, row, wide, high)) = self.pads else { return };
        let (right, below) = ((column + wide).min(self.cols.len()), (row + high).min(self.rows));
        if column >= right || row >= below {
            return;
        }
        let (first, last) = (self.rect(column, row), self.rect(right - 1, below - 1));
        let (x0, y0) = (first.x - 3.0, first.y - 3.0);
        let (x1, y1) = (last.x + last.width + 3.0, last.y + last.height + 3.0);
        for (x, y, dx, dy) in
            [(x0, y0, 14.0, 14.0), (x1, y0, -14.0, 14.0), (x0, y1, 14.0, -14.0), (x1, y1, -14.0, -14.0)]
        {
            let corner = Path::new(|p| {
                p.move_to(Point::new(x + dx, y));
                p.line_to(Point::new(x, y));
                p.line_to(Point::new(x, y + dy));
            });
            f.stroke(&corner, Stroke::default().with_width(2.0).with_color(AMBER()));
        }
    }

    /// A square with nothing in it, which says what a press would do. `recording`: a take's going in it, or
    /// (false) is about to.
    fn draw_empty(&self, f: &mut Frame, (column, row): (usize, usize), over: Option<Over>, recording: Option<bool>) {
        let track = self.cols[column];
        let q = self.rect(column, row);
        let shape = outline(q);
        let middle = q.y + q.height / 2.0;
        let (first, second) = (Point::new(q.x + 9.0, middle), Point::new(q.x + 28.0, middle));
        let light = Point::new(q.x + 14.0, middle);
        let chosen = self.at == Some((track.id, row));
        let hot = matches!(over, Some(Over::Square(c, r, _)) if (c, r) == (column, row));
        let edge = if chosen { alpha(TEXT(), 0.7) } else { alpha(LINE(), if hot { 1.0 } else { 0.55 }) };
        f.stroke(&shape, Stroke::default().with_width(1.0).with_color(edge));
        if let Some(begun) = recording {
            f.fill(&shape, alpha(ROSE(), if begun || self.blink { 0.3 } else { 0.08 }));
            f.fill(&Path::circle(light, 5.0), ROSE());
            words(f, if begun { "Recording" } else { "Ready…" }.into(), second, TEXT(), 12.0);
        } else if track.arm {
            f.fill(&Path::circle(light, 4.5), alpha(ROSE(), if hot { 1.0 } else { 0.45 }));
            if hot {
                words(f, "Record here".into(), second, DIM(), 11.0);
            }
        } else if let Some(of) = self.set.source(track.id).filter(|_| row == 0 && !hot && !chosen) {
            // A layer has its notes already.
            words(f, cut(&format!("Plays with {}", of.name), 20), first, DIM(), 11.0);
        } else if self.ready(column, row) {
            let color = if hot { TEXT() } else { track_color(track.color) };
            words(f, super::panel::ready_made(track).into(), first, color, 11.0);
        } else if hot || chosen || self.first(column, row) {
            words(f, "+".into(), first, if hot { TEXT() } else { DIM() }, 16.0);
            words(f, "Add a clip".into(), second, DIM(), 11.0);
        }
    }

    fn draw_clip(
        &self,
        f: &mut Frame,
        clip: &Clip,
        (column, row): (usize, usize),
        over: Option<Over>,
        pointer: Option<Point>,
    ) {
        let track = self.cols[column];
        let (on, next, into) = self.now[column];
        let q = self.rect(column, row);
        let shape = outline(q);
        let color = track_color(clip.color.unwrap_or(track.color));
        let chosen = self.at == Some((track.id, row));
        let hot = matches!(over, Some(Over::Square(c, r, _)) if (c, r) == (column, row));
        let playing = on == clip.id && self.playing;
        // It blinks till it's its turn.
        let lit = playing || next == clip.id && self.blink;
        let inside = match (playing, hot) {
            (true, _) => 0.26,
            (_, true) => 0.14,
            _ => 0.08,
        };
        f.fill(&shape, alpha(color, inside));
        if lit && !paper() {
            for (width, glow) in [(8.0, 0.07), (4.0, 0.16)] {
                f.stroke(&shape, Stroke::default().with_width(width).with_color(alpha(color, glow)));
            }
        }
        let edge = match (chosen, lit) {
            (true, _) => TEXT(),
            (_, true) => color,
            _ => alpha(color, 0.5),
        };
        let width = if chosen || playing { 1.5 } else { 1.0 };
        f.stroke(&shape, Stroke::default().with_width(width).with_color(edge));
        let start = match (over == Some(Over::Square(column, row, true)), playing) {
            (true, _) => TEXT(),
            (_, true) => color,
            _ => alpha(color, 0.75),
        };
        let middle = q.y + q.height / 2.0;
        f.fill(&triangle(Point::new(q.x + 13.0, middle), 12.0), start);
        let is_empty = clip.notes.is_empty() && clip.audio.is_none();
        let name = Point::new(q.x + START, if is_empty { middle } else { q.y + 12.0 });
        words(f, cut(&clip.name, if chosen { 11 } else { 15 }), name, if playing { TEXT() } else { color }, 12.0);
        self.draw_dots(f, Over::Square(column, row, false), TEXT(), pointer);
        let at = Rectangle::new(Point::new(q.x + START, q.y + 22.0), Size::new(q.width - START - 8.0, q.height - 28.0));
        draw_inside(f, clip, at, color);
        if playing {
            // How far round it is.
            let far = (clip.content_at(into.max(0.0)) / clip.extent().max(0.25)).clamp(0.0, 1.0) as f32;
            let top = Point::new(at.x + far * at.width, q.y + 3.0);
            f.fill_rectangle(top, Size::new(1.5, q.height - 6.0), TEXT());
        }
    }

    /// Where what's being dragged here would go. Without a column, it's on a track of its own.
    fn draw_coming(&self, f: &mut Frame, what: &Hear, column: Option<usize>, row: usize) {
        let mut q = self.rect(column.unwrap_or(self.cols.len()), row);
        let name = Point::new(q.x + 9.0, q.y + 13.0);
        // A sound is for the whole track.
        if what.whole() {
            (q.y, q.height) = (HEAD + 3.0, self.rows as f32 * ROW - 6.0);
        }
        draw_target(f, q);
        words(f, cut(&what.name(), 17), name, TEXT(), 12.0);
        let then = match column {
            None if what.effect() => "goes on a track",
            None => "on a new track",
            Some(_) if what.whole() => "for this track",
            Some(_) => "goes here",
        };
        words(f, then.into(), Point::new(name.x, name.y + 15.0), MINT(), 11.0);
    }
}

fn triangle(at: Point, s: f32) -> Path {
    Path::new(|b| {
        b.move_to(at + Vector::new(-s * 0.45, -s * 0.55));
        b.line_to(at + Vector::new(s * 0.6, 0.0));
        b.line_to(at + Vector::new(-s * 0.45, s * 0.55));
        b.close();
    })
}

fn words(f: &mut Frame, content: String, position: Point, color: iced::Color, size: f32) {
    f.fill_text(Text {
        content,
        position,
        color,
        size: size.into(),
        font: SANS,
        align_y: alignment::Vertical::Center,
        ..Text::default()
    });
}

/// A name that fits: this many letters of it.
fn cut(name: &str, letters: usize) -> String {
    if name.chars().count() <= letters {
        return name.into();
    }
    name.chars().take(letters - 1).chain(['…']).collect()
}

fn outline(q: Rectangle) -> Path {
    Path::rounded_rectangle(q.position(), q.size(), 5.0.into())
}

/// Where something would go if it were let go of.
fn draw_target(f: &mut Frame, q: Rectangle) {
    f.fill(&outline(q), alpha(MINT(), 0.15));
    f.stroke(&outline(q), Stroke::default().with_width(2.0).with_color(MINT()));
}

/// What's in a clip, small: its notes, or something like a wave.
fn draw_inside(f: &mut Frame, clip: &Clip, at: Rectangle, color: iced::Color) {
    let long = clip.extent().max(0.25);
    let low = clip.notes.iter().map(|n| n.key).min().unwrap_or(60) as f32;
    let high = clip.notes.iter().map(|n| n.key).max().unwrap_or(60) as f32;
    for n in clip.notes.iter().filter(|n| n.start < long) {
        let x = at.x + (n.start / long) as f32 * at.width;
        let width = ((n.length.min(long - n.start) / long) as f32 * at.width).max(1.5);
        let y = at.y + (1.0 - (n.key as f32 - low) / (high - low).max(1.0)) * (at.height - 2.0);
        f.fill_rectangle(Point::new(x, y), Size::new(width, 2.0), alpha(color, 0.8));
    }
    if clip.audio.is_some() {
        for i in 0..(at.width / 3.0) as usize {
            let loud = ((i * 7919 + clip.id as usize * 31) % 11) as f32 / 11.0;
            let tall = at.height * (0.25 + 0.7 * loud);
            let top = Point::new(at.x + i as f32 * 3.0, at.y + (at.height - tall) / 2.0);
            f.fill_rectangle(top, Size::new(1.0, tall), alpha(color, 0.5));
        }
    }
}

impl canvas::Program<Message> for Squares<'_> {
    type State = Hand;

    fn update(&self, hand: &mut Hand, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        if let Some(what) = &self.holding {
            return match event {
                Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                    let (c, row) = self.landing(what, cursor.position_in(bounds)?);
                    Some(Action::publish(Message::DropIn(c.map(|c| self.cols[c].id), row)).and_capture())
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) => Some(Action::request_redraw()),
                _ => None,
            };
        }
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                hand.modifiers = *m;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                let p = cursor.position_in(bounds)?;
                let at = cursor.position()?;
                let of = self.menu(self.over(p)?)?;
                Some(Action::publish(Message::OpenMenu(Menu { at, of })).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, hand.last);
                hand.last = Some(click);
                let double = click.double;
                hand.pressed = true;
                let over = self.over(p)?;
                if !double
                    && self.dots(over).is_some_and(|d| d.contains(p))
                    && let Some(of) = self.menu(over)
                {
                    let at = cursor.position()?;
                    return Some(Action::publish(Message::OpenMenu(Menu { at, of })).and_capture());
                }
                let m = match over {
                    Over::Scene(r, _) if r >= self.set.scenes.len() => Message::AddScene,
                    Over::Scene(r, false) if double => Message::SceneRename(Some(self.set.scenes[r].id)),
                    Over::Scene(_, false) => return None,
                    Over::Scene(r, true) => Message::GridScene(r),
                    Over::Track(c, true) => Message::GridStop(Some(self.cols[c].id)),
                    Over::Track(c, false) => Message::SelectTrack(self.cols[c].id),
                    Over::Square(c, r, start) => {
                        let track = self.cols[c].id;
                        match self.clip(c, r) {
                            Some(clip) if start => Message::GridPress(clip.id),
                            Some(clip) => {
                                hand.drag = Some((clip.id, p, p));
                                Message::GridChoose(track, r)
                            }
                            None if self.ready(c, r) => Message::ReadyMade(track),
                            // It says "Add a clip", so it does.
                            None => Message::GridAdd(track, r),
                        }
                    }
                };
                Some(Action::publish(m).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some((_, _, to)) = &mut hand.drag {
                    *to = cursor.position_from(bounds.position())?;
                }
                cursor.position_in(bounds).map(|_| Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                if !std::mem::take(&mut hand.pressed) {
                    return None;
                }
                if let Some((clip, from, to)) = hand.drag.take()
                    && (from.x - to.x).abs().max((from.y - to.y).abs()) > 8.0
                    && let Some(Over::Square(c, row, _)) = self.over(to)
                    && self.clip(c, row).is_none_or(|x| x.id != clip)
                {
                    let track = self.cols[c].id;
                    return Some(Action::publish(Message::GridMove { clip, track, row, copy: hand.modifiers.alt() }));
                }
                Some(Action::publish(Message::GridRelease))
            }
            _ => None,
        }
    }

    fn draw(&self, hand: &Hand, renderer: &Renderer, _: &Theme, bounds: Rectangle, cursor: Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let f = &mut frame;
        let pointer = cursor.position_in(bounds);
        let over = pointer.and_then(|p| self.over(p));
        // Where what's being dragged here would go, and the square its name is written over.
        let coming = self.holding.as_ref().zip(pointer).map(|(what, p)| {
            let (column, row) = self.landing(what, p);
            (what, column, row)
        });
        let covered = coming.map(|(_, column, row)| (column.unwrap_or(self.cols.len()), row));
        for column in 0..self.cols.len() {
            self.draw_track(f, column, over, pointer);
        }
        for row in 0..self.rows {
            self.draw_scene(f, row, over, pointer, bounds.width);
        }
        self.draw_pads(f);
        for (column, track) in self.cols.iter().enumerate() {
            for row in (0..self.rows).filter(|r| covered != Some((column, *r))) {
                let taking = self.taking.filter(|x| (x.0, x.1) == (track.id, row));
                match self.clip(column, row) {
                    Some(clip) if taking.is_none() => self.draw_clip(f, clip, (column, row), over, pointer),
                    _ => self.draw_empty(f, (column, row), over, taking.map(|t| t.2)),
                }
            }
        }
        // A clip that's being moved would go here.
        if let Some((_, from, to)) = hand.drag
            && (from.x - to.x).abs().max((from.y - to.y).abs()) > 8.0
            && let Some(Over::Square(column, row, _)) = self.over(to)
        {
            draw_target(f, self.rect(column, row));
        }
        if let Some((what, column, row)) = coming {
            self.draw_coming(f, what, column, row);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, hand: &Hand, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if self.holding.is_some() && cursor.is_over(bounds) {
            return Interaction::Grabbing;
        }
        if hand.drag.is_some_and(|(_, a, b)| (a.x - b.x).abs().max((a.y - b.y).abs()) > 8.0) {
            return Interaction::Grabbing;
        }
        match cursor.position_in(bounds).and_then(|p| self.over(p)) {
            Some(Over::Scene(r, false)) if r < self.set.scenes.len() => Interaction::default(),
            Some(_) => Interaction::Pointer,
            None => Interaction::default(),
        }
    }
}
