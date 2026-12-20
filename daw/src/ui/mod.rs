// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Timeline window: a transport bar, track headers beside the arrangement, and the piano
//! roll drawer under it. Every edit goes through [`App::edit`], which keeps the undo history
//! and sends the new set to the player.

pub mod roll;
pub mod style;
pub mod timeline;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use iced::widget::{
    Space, button, canvas, column, container, pick_list, progress_bar, row, rule, slider, text, text_input,
};
use iced::{Alignment, Element, Fill, Subscription, Task, Theme, keyboard};

use crate::audio::{self, Command, Handle, Output};
use crate::instrument::{self, PRISM_PATCHES, Running, SAMPLER_INSTRUMENTS};
use crate::model::{History, Instrument, Note, Set};
use style::*;

pub const HEADER: f32 = 268.0;
const DRAWER: f32 = 330.0;

#[derive(Debug, Clone)]
pub enum Message {
    // transport
    TogglePlay,
    Stop,
    ToStart,
    ToggleLoop,
    ToggleMetronome,
    TempoInput(String),
    TempoSubmit,
    Nudge(f64),
    Tick,
    Seek(f64),
    SetLoop(f64, f64),
    // tracks
    AddTrack(Instrument),
    RemoveTrack(u64),
    SetInstrument(u64, String),
    Mute(u64),
    Solo(u64),
    Volume(u64, f32),
    Pan(u64, f32),
    Released,
    // clips
    SelectClip(Option<u64>),
    OpenClip(u64),
    CloseRoll,
    CreateClip { track: u64, start: f64 },
    MoveClip { clip: u64, start: f64, track: u64 },
    ResizeClip { clip: u64, length: f64 },
    DeleteSelected,
    DuplicateClip,
    ClipBars(i32),
    // notes
    SelectNote(Option<usize>),
    AddNote { key: u8, start: f64, length: f64 },
    MoveNote { index: usize, key: u8, start: f64 },
    ResizeNote { index: usize, length: f64 },
    DeleteNote(usize),
    Audition { key: u8, on: bool },
    RollScroll(i32),
    // view
    Zoom { factor: f32, anchor: f64 },
    Scroll(f64),
    // history and files
    Undo,
    Redo,
    New,
    Open,
    Opened(Option<(PathBuf, String)>),
    Save,
    SaveAs,
    Saved(Option<PathBuf>),
    Bounce,
    Bounced(Option<(PathBuf, f64)>),
}

pub struct App {
    pub set: Set,
    history: History,
    path: Option<PathBuf>,
    _output: Option<Output>,
    player: Option<Handle>,
    /// what each track's running engine was made from, to tell when one needs remaking
    sent: HashMap<u64, Instrument>,
    pub playhead: f64,
    pub playing: bool,
    peak: f32,
    pub selected: Option<u64>,
    pub open: Option<u64>,
    pub note: Option<usize>,
    pub zoom: f32,
    pub scroll: f64,
    pub top: u8,
    tempo: String,
    /// the set as it was when a slider started moving: one undo per gesture
    gesture: Option<Set>,
    pub status: String,
    choices: Vec<String>,
}

fn choices() -> Vec<String> {
    let mut v: Vec<String> = PRISM_PATCHES
        .iter()
        .map(|(n, _)| Instrument::Prism { patch: Some(n.to_string()), values: vec![] }.label())
        .collect();
    v.push(Instrument::Prism { patch: None, values: vec![] }.label());
    v.push(Instrument::Kit.label());
    v.extend(SAMPLER_INSTRUMENTS.iter().map(|n| Instrument::Sampler { instrument: n.to_string() }.label()));
    v
}

fn instrument_from(label: &str) -> Option<Instrument> {
    if label == "Kit" {
        return Some(Instrument::Kit);
    }
    if let Some(name) = label.strip_prefix("Sampler · ") {
        return Some(Instrument::Sampler { instrument: name.into() });
    }
    let name = label.strip_prefix("Prism · ")?;
    Some(Instrument::Prism { patch: (name != "Init").then(|| name.to_string()), values: vec![] })
}

impl App {
    /// The window, with audio if there's an output (the tests make one without).
    pub fn new(set: Set, path: Option<PathBuf>, with_audio: bool) -> App {
        let (output, player) = if with_audio {
            match audio::open(audio::player) {
                Ok((o, h)) => (Some(o), Some(h)),
                Err(e) => {
                    eprintln!("prismo: no audio: {e}");
                    (None, None)
                }
            }
        } else {
            (None, None)
        };
        let status =
            if with_audio && player.is_none() { "No audio output: editing only".into() } else { String::new() };
        let mut app = App {
            tempo: format!("{:.1}", set.tempo),
            set,
            history: History::default(),
            path,
            _output: output,
            player,
            sent: HashMap::new(),
            playhead: 0.0,
            playing: false,
            peak: 0.0,
            selected: None,
            open: None,
            note: None,
            zoom: 28.0,
            scroll: 0.0,
            top: 84,
            gesture: None,
            status,
            choices: choices(),
        };
        app.sync();
        app
    }

    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned());
        format!("{} · Prismo", name.unwrap_or_else(|| self.set.name.clone()))
    }

    /// Send the set to the player, with new engines for tracks whose instrument changed.
    fn sync(&mut self) {
        let Some(player) = &mut self.player else { return };
        player.collect();
        let mut instruments = Vec::new();
        for t in &self.set.tracks {
            if self.sent.get(&t.id) != Some(&t.instrument)
                && let Some(r) = Running::new(&t.instrument, player.rate as f32)
            {
                instruments.push((t.id, r));
                self.sent.insert(t.id, t.instrument.clone());
            }
        }
        self.sent.retain(|id, _| self.set.tracks.iter().any(|t| t.id == *id));
        if !player.send(Command::Song { set: Arc::new(self.set.clone()), instruments }) {
            self.status = "The audio thread is behind".into();
        }
    }

    fn send(&mut self, c: Command) {
        if let Some(p) = &mut self.player {
            p.send(c);
        }
    }

    /// Change the set as one undoable edit.
    fn edit(&mut self, f: impl FnOnce(&mut Set)) {
        let before = self.set.clone();
        f(&mut self.set);
        if self.set != before {
            self.history.push(before);
            self.sync();
        }
    }

    /// Change the set during a gesture (a slider): one undo when it's let go.
    fn gesture(&mut self, f: impl FnOnce(&mut Set)) {
        if self.gesture.is_none() {
            self.gesture = Some(self.set.clone());
        }
        f(&mut self.set);
        self.sync();
    }

    fn open_clip(&self) -> Option<(&crate::model::Track, &crate::model::Clip)> {
        self.set.clip(self.open?)
    }

    fn after_history(&mut self) {
        if self.selected.is_some_and(|c| self.set.clip(c).is_none()) {
            self.selected = None;
        }
        if self.open.is_some_and(|c| self.set.clip(c).is_none()) {
            self.open = None;
        }
        if let Some((_, c)) = self.open_clip()
            && self.note.is_some_and(|n| n >= c.notes.len())
        {
            self.note = None;
        }
        self.tempo = format!("{:.1}", self.set.tempo);
        self.sync();
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::TogglePlay => {
                self.playing = !self.playing;
                self.send(if self.playing { Command::Play } else { Command::Stop });
            }
            Message::Stop => {
                if !self.playing {
                    self.playhead = if self.set.looping { self.set.loop_start } else { 0.0 };
                    self.send(Command::Seek(self.playhead));
                }
                self.playing = false;
                self.send(Command::Stop);
            }
            Message::ToStart => {
                self.playhead = 0.0;
                self.scroll = 0.0;
                self.send(Command::Seek(0.0));
            }
            Message::ToggleLoop => self.edit(|s| s.looping = !s.looping),
            Message::ToggleMetronome => self.edit(|s| s.metronome = !s.metronome),
            Message::TempoInput(t) => self.tempo = t,
            Message::TempoSubmit => match self.tempo.trim().parse::<f64>() {
                Ok(t) if (20.0..=400.0).contains(&t) => self.edit(|s| s.tempo = t),
                _ => self.tempo = format!("{:.1}", self.set.tempo),
            },
            Message::Nudge(d) => {
                let t = (self.set.tempo + d).clamp(20.0, 400.0);
                self.edit(|s| s.tempo = t);
                self.tempo = format!("{:.1}", self.set.tempo);
            }
            Message::Tick => {
                if let Some(p) = &mut self.player {
                    p.collect();
                    self.playhead = p.shared.beat();
                    self.peak = p.shared.peak();
                }
            }
            Message::Seek(b) => {
                self.playhead = b;
                self.send(Command::Seek(b));
            }
            Message::SetLoop(a, b) => self.edit(|s| {
                s.loop_start = a;
                s.loop_end = b;
                s.looping = true;
            }),
            Message::AddTrack(inst) => {
                let name = match &inst {
                    Instrument::Prism { .. } => "Synth",
                    Instrument::Kit => "Drums",
                    Instrument::Sampler { .. } => "Sampler",
                };
                let n = self.set.tracks.iter().filter(|t| t.name.starts_with(name)).count();
                let name = if n == 0 { name.to_string() } else { format!("{name} {}", n + 1) };
                self.edit(|s| {
                    s.add_track(&name, inst);
                });
            }
            Message::RemoveTrack(id) => {
                self.edit(|s| s.tracks.retain(|t| t.id != id));
                self.after_history();
            }
            Message::SetInstrument(id, label) => {
                if let Some(inst) = instrument_from(&label) {
                    self.edit(|s| {
                        if let Some(t) = s.track_mut(id) {
                            t.instrument = inst;
                        }
                    })
                }
            }
            Message::Mute(id) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.mute = !t.mute;
                }
            }),
            Message::Solo(id) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.solo = !t.solo;
                }
            }),
            Message::Volume(id, v) => self.gesture(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.volume = v;
                }
            }),
            Message::Pan(id, v) => self.gesture(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.pan = if v.abs() < 0.04 { 0.0 } else { v };
                }
            }),
            Message::Released => {
                if let Some(before) = self.gesture.take()
                    && before != self.set
                {
                    self.history.push(before);
                }
            }
            Message::SelectClip(c) => {
                self.selected = c;
            }
            Message::OpenClip(c) => {
                self.selected = Some(c);
                self.open = Some(c);
                self.note = None;
                // centre the keyboard on the clip's notes
                if let Some((t, clip)) = self.set.clip(c) {
                    let mid = if clip.notes.is_empty() {
                        if matches!(t.instrument, Instrument::Kit) { 42 } else { 62 }
                    } else {
                        let lo = clip.notes.iter().map(|n| n.key).min().unwrap() as i32;
                        let hi = clip.notes.iter().map(|n| n.key).max().unwrap() as i32;
                        ((lo + hi) / 2) as u8
                    };
                    self.top = (mid as i32 + 10).clamp(20, 127) as u8;
                }
            }
            Message::CloseRoll => {
                self.open = None;
                self.note = None;
            }
            Message::CreateClip { track, start } => {
                let bar = self.set.beats_per_bar as f64;
                let mut made = None;
                self.edit(|s| made = s.add_clip(track, start, bar * 2.0));
                if let Some(c) = made {
                    return self.update(Message::OpenClip(c));
                }
            }
            Message::MoveClip { clip, start, track } => self.edit(|s| {
                let Some(from) = s.tracks.iter().position(|t| t.clips.iter().any(|c| c.id == clip)) else { return };
                let i = s.tracks[from].clips.iter().position(|c| c.id == clip).unwrap();
                let mut c = s.tracks[from].clips.remove(i);
                c.start = start;
                match s.track_mut(track) {
                    Some(t) => t.clips.push(c),
                    None => s.tracks[from].clips.insert(i, c),
                }
            }),
            Message::ResizeClip { clip, length } => self.edit(|s| {
                if let Some(c) = s.clip_mut(clip) {
                    c.length = length;
                }
            }),
            Message::DeleteSelected => {
                if let (Some(_), Some(n)) = (self.open, self.note) {
                    return self.update(Message::DeleteNote(n));
                }
                if let Some(id) = self.selected {
                    self.edit(|s| {
                        for t in &mut s.tracks {
                            t.clips.retain(|c| c.id != id);
                        }
                    });
                    self.after_history();
                }
            }
            Message::DuplicateClip => {
                let Some(id) = self.selected else { return Task::none() };
                let mut made = None;
                self.edit(|s| {
                    let Some((t, c)) = s.clip(id) else { return };
                    let (track, mut copy) = (t.id, c.clone());
                    copy.start = c.start + c.length;
                    copy.id = s.new_id();
                    made = Some(copy.id);
                    s.track_mut(track).unwrap().clips.push(copy);
                });
                if made.is_some() {
                    self.selected = made;
                    if self.open.is_some() {
                        self.open = made;
                    }
                }
            }
            Message::ClipBars(d) => {
                let Some(id) = self.open else { return Task::none() };
                let bar = self.set.beats_per_bar as f64;
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.length = (c.length + d as f64 * bar).max(bar);
                    }
                });
            }
            Message::SelectNote(n) => self.note = n,
            Message::AddNote { key, start, length } => {
                let Some(id) = self.open else { return Task::none() };
                self.send_note(key, false);
                let mut index = None;
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.notes.push(Note { key, start, length, velocity: 0.8 });
                        index = Some(c.notes.len() - 1);
                    }
                });
                self.note = index;
            }
            Message::MoveNote { index, key, start } => {
                let Some(id) = self.open else { return Task::none() };
                self.edit(|s| {
                    if let Some(n) = s.clip_mut(id).and_then(|c| c.notes.get_mut(index)) {
                        n.key = key;
                        n.start = start;
                    }
                });
            }
            Message::ResizeNote { index, length } => {
                let Some(id) = self.open else { return Task::none() };
                self.edit(|s| {
                    if let Some(n) = s.clip_mut(id).and_then(|c| c.notes.get_mut(index)) {
                        n.length = length;
                    }
                });
            }
            Message::DeleteNote(index) => {
                let Some(id) = self.open else { return Task::none() };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id)
                        && index < c.notes.len()
                    {
                        c.notes.remove(index);
                    }
                });
                self.note = None;
            }
            Message::Audition { key, on } => self.send_note(key, on),
            Message::RollScroll(rows) => self.top = (self.top as i32 + rows).clamp(12, 127) as u8,
            Message::Zoom { factor, anchor } => {
                let z = (self.zoom * factor).clamp(4.0, 240.0);
                // keep the beat under the cursor where it is
                let x = (anchor - self.scroll) * self.zoom as f64;
                self.zoom = z;
                self.scroll = (anchor - x / z as f64).max(0.0);
            }
            Message::Scroll(d) => self.scroll = (self.scroll + d).max(0.0),
            Message::Undo => {
                if let Some(s) = self.history.undo(&self.set) {
                    self.set = s;
                    self.after_history();
                }
            }
            Message::Redo => {
                if let Some(s) = self.history.redo(&self.set) {
                    self.set = s;
                    self.after_history();
                }
            }
            Message::New => {
                self.edit(|s| *s = Set::default());
                self.path = None;
                self.after_history();
            }
            Message::Open => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new().add_filter("Prismo set", &["json"]).pick_file().await?;
                        let text = std::fs::read_to_string(f.path()).ok()?;
                        Some((f.path().to_path_buf(), text))
                    },
                    Message::Opened,
                );
            }
            Message::Opened(Some((path, text))) => match Set::from_json(&text) {
                Ok(s) => {
                    self.edit(|x| *x = s);
                    self.path = Some(path);
                    self.after_history();
                    self.status = "Opened".into();
                }
                Err(e) => self.status = format!("Couldn't open it: {e}"),
            },
            Message::Opened(None) => {}
            Message::Save => match self.path.clone() {
                Some(p) => self.write(p),
                None => return self.update(Message::SaveAs),
            },
            Message::SaveAs => {
                let name = format!("{}.json", self.set.name);
                return Task::perform(
                    async move {
                        rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("Prismo set", &["json"])
                            .save_file()
                            .await
                            .map(|f| f.path().to_path_buf())
                    },
                    Message::Saved,
                );
            }
            Message::Saved(Some(p)) => self.write(p),
            Message::Saved(None) => {}
            Message::Bounce => {
                let set = self.set.clone();
                let name = format!("{}.wav", self.set.name);
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("WAV", &["wav"])
                            .save_file()
                            .await?;
                        let path = f.path().to_path_buf();
                        let seconds = tokio::task::spawn_blocking(move || {
                            let audio = audio::bounce(&set, 48000.0, 2.0);
                            std::fs::write(&path, audio::wav(&audio, 48000)).ok()?;
                            Some((path, audio.len() as f64 / 2.0 / 48000.0))
                        })
                        .await
                        .ok()??;
                        Some(seconds)
                    },
                    Message::Bounced,
                );
            }
            Message::Bounced(Some((p, secs))) => {
                self.status = format!("Bounced {:.1} s to {}", secs, p.display());
            }
            Message::Bounced(None) => {}
        }
        Task::none()
    }

    fn write(&mut self, p: PathBuf) {
        match std::fs::write(&p, self.set.to_json()) {
            Ok(()) => {
                self.status = format!("Saved {}", p.display());
                self.path = Some(p);
            }
            Err(e) => self.status = format!("Couldn't save: {e}"),
        }
    }

    fn send_note(&mut self, key: u8, on: bool) {
        let Some((t, _)) = self.open_clip() else { return };
        let track = t.id;
        self.send(if on { Command::NoteOn { track, key, velocity: 0.8 } } else { Command::NoteOff { track, key } });
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::listen().filter_map(shortcut);
        if self.player.is_some() {
            Subscription::batch([keys, iced::time::every(std::time::Duration::from_millis(30)).map(|_| Message::Tick)])
        } else {
            keys
        }
    }

    pub fn theme(&self) -> Theme {
        style::theme()
    }

    pub fn view(&self) -> Element<'_, Message> {
        let body = row![
            self.headers(),
            canvas(timeline::Timeline {
                set: &self.set,
                zoom: self.zoom,
                scroll: self.scroll,
                playhead: self.playhead,
                selected: self.selected,
            })
            .width(Fill)
            .height(Fill)
        ];
        let mut page = column![self.transport(), body.height(Fill)];
        if let Some(drawer) = self.drawer() {
            page = page.push(drawer);
        }
        page.push(self.footer()).into()
    }

    fn transport(&self) -> Element<'_, Message> {
        let b = |label: &'static str, m: Message, on: bool, accent| {
            button(text(label).size(12).font(SANS)).padding([5, 10]).style(chip(on, accent)).on_press(m)
        };
        let bar = self.set.beats_per_bar as f64;
        let ph = self.playhead.max(0.0);
        let pos = format!("{:03}.{}.{}", (ph / bar) as i64 + 1, (ph % bar) as i64 + 1, ((ph.fract()) * 4.0) as i64 + 1);
        let secs = self.set.seconds(ph);
        let clock = format!("{}:{:05.2}", (secs / 60.0) as i64, secs % 60.0);
        let logo = row![
            text("prismo").size(18).font(SANS).color(VIOLET),
            text(self.set.name.clone()).size(13).font(SANS).color(DIM),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let transport = row![
            b("|<", Message::ToStart, false, VIOLET),
            b(if self.playing { "Pause" } else { "Play" }, Message::TogglePlay, self.playing, MINT),
            b("Stop", Message::Stop, false, VIOLET),
            b("Loop", Message::ToggleLoop, self.set.looping, VIOLET),
            b("Click", Message::ToggleMetronome, self.set.metronome, AMBER),
        ]
        .spacing(6);
        let tempo = row![
            text("BPM").size(11).font(SANS).color(DIM),
            b("-", Message::Nudge(-1.0), false, VIOLET),
            text_input("", &self.tempo)
                .on_input(Message::TempoInput)
                .on_submit(Message::TempoSubmit)
                .font(MONO)
                .size(13)
                .width(64)
                .padding([4, 8])
                .style(field),
            b("+", Message::Nudge(1.0), false, VIOLET),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let position = container(
            row![text(pos).font(MONO).size(15).color(AMBER), text(clock).font(MONO).size(12).color(DIM)]
                .spacing(10)
                .align_y(Alignment::Center),
        )
        .padding([4, 12])
        .style(fill(color(0x10131a)));
        let undo = button(text("Undo").size(12).font(SANS)).padding([5, 10]).style(chip(false, VIOLET));
        let redo = button(text("Redo").size(12).font(SANS)).padding([5, 10]).style(chip(false, VIOLET));
        let files = row![
            undo.on_press_maybe(self.history.can_undo().then_some(Message::Undo)),
            redo.on_press_maybe(self.history.can_redo().then_some(Message::Redo)),
            Space::new().width(10),
            b("New", Message::New, false, VIOLET),
            b("Open", Message::Open, false, VIOLET),
            b("Save", Message::Save, false, VIOLET),
            b("Bounce", Message::Bounce, false, MINT),
        ]
        .spacing(6);
        container(
            row![logo, Space::new().width(Fill), transport, tempo, position, Space::new().width(Fill), files]
                .spacing(18)
                .align_y(Alignment::Center),
        )
        .padding([10, 16])
        .width(Fill)
        .style(panel)
        .into()
    }

    fn headers(&self) -> Element<'_, Message> {
        let mut col =
            column![container(text("TRACKS").size(10).font(SANS).color(DIM)).padding([8, 14]).height(timeline::RULER)];
        for t in &self.set.tracks {
            let color = track_color(t.color);
            let id = t.id;
            let toggle = |label: &'static str, on: bool, accent, m: Message| {
                button(text(label).size(11).font(SANS).align_x(Alignment::Center))
                    .width(26)
                    .padding([2, 0])
                    .style(chip(on, accent))
                    .on_press(m)
            };
            let selected = self.choices.iter().find(|c| **c == t.instrument.label()).cloned();
            let top = row![
                text(t.name.clone()).size(14).font(SANS).width(Fill),
                toggle("M", t.mute, AMBER, Message::Mute(id)),
                toggle("S", t.solo, MINT, Message::Solo(id)),
                button(text("x").size(11).font(SANS))
                    .padding([2, 7])
                    .style(chip(false, ROSE))
                    .on_press(Message::RemoveTrack(id)),
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            let pick = pick_list(self.choices.as_slice(), selected, move |c| Message::SetInstrument(id, c))
                .text_size(12)
                .font(SANS)
                .padding([3, 8])
                .width(Fill)
                .style(picker);
            let vol = row![
                text("VOL").size(9).font(SANS).color(DIM).width(26),
                slider(-60.0..=6.0, t.volume, move |v| Message::Volume(id, v))
                    .step(0.5_f32)
                    .on_release(Message::Released)
                    .style(fader(color)),
                text(if t.volume <= -60.0 { "-inf".into() } else { format!("{:+.1}", t.volume) })
                    .size(10)
                    .font(MONO)
                    .color(DIM)
                    .width(36),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            let pan = row![
                text("PAN").size(9).font(SANS).color(DIM).width(26),
                slider(-1.0..=1.0, t.pan, move |v| Message::Pan(id, v))
                    .step(0.01_f32)
                    .on_release(Message::Released)
                    .style(fader(color)),
                text(if t.pan == 0.0 {
                    "C".into()
                } else if t.pan < 0.0 {
                    format!("L{:.0}", -t.pan * 100.0)
                } else {
                    format!("R{:.0}", t.pan * 100.0)
                })
                .size(10)
                .font(MONO)
                .color(DIM)
                .width(36),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            let strip = row![
                container(Space::new()).width(4).height(Fill).style(style::fill(color)),
                column![top, pick, vol, pan].spacing(5).padding([8, 10]),
            ];
            col = col.push(container(strip).height(timeline::ROW).width(Fill).style(panel));
        }
        let add = |label: &'static str, inst: Instrument| {
            button(text(label).size(11).font(SANS))
                .padding([5, 8])
                .style(chip(false, VIOLET))
                .on_press(Message::AddTrack(inst))
        };
        col = col.push(
            container(
                column![
                    text("ADD A TRACK").size(9).font(SANS).color(DIM),
                    row![
                        add("+ Prism", Instrument::Prism { patch: Some("Pluck".into()), values: vec![] }),
                        add("+ Kit", Instrument::Kit),
                        add("+ Sampler", Instrument::Sampler { instrument: "Keys".into() }),
                    ]
                    .spacing(6),
                ]
                .spacing(6),
            )
            .padding([10, 12]),
        );
        container(col).width(HEADER).height(Fill).style(panel).into()
    }

    fn drawer(&self) -> Option<Element<'_, Message>> {
        let (track, clip) = self.open_clip()?;
        let color = track_color(track.color);
        let pads = matches!(track.instrument, Instrument::Kit).then(instrument::kit_pads);
        let playhead = (self.playhead >= clip.start && self.playhead < clip.start + clip.length)
            .then_some(self.playhead - clip.start);
        let b = |label: &'static str, m: Message| {
            button(text(label).size(11).font(SANS)).padding([3, 8]).style(chip(false, VIOLET)).on_press(m)
        };
        let bars = clip.length / self.set.beats_per_bar as f64;
        let head = row![
            container(Space::new()).width(10).height(10).style(style::fill(color)),
            text(clip.name.clone()).size(14).font(SANS),
            text(format!("{} · {}", track.name, track.instrument.label())).size(12).font(SANS).color(DIM),
            Space::new().width(Fill),
            text(format!("{} notes", clip.notes.len())).size(11).font(MONO).color(DIM),
            text("LENGTH").size(9).font(SANS).color(DIM),
            b("-", Message::ClipBars(-1)),
            text(format!("{bars:.0} bars")).size(12).font(MONO),
            b("+", Message::ClipBars(1)),
            b("Close", Message::CloseRoll),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let roll = canvas(roll::Roll {
            clip,
            color,
            top: self.top,
            selected: self.note,
            pads,
            beats_per_bar: self.set.beats_per_bar,
            playhead,
        })
        .width(Fill)
        .height(Fill);
        Some(
            container(column![container(head).padding([8, 14]), rule::horizontal(1), roll])
                .height(DRAWER)
                .width(Fill)
                .style(panel)
                .into(),
        )
    }

    fn footer(&self) -> Element<'_, Message> {
        let hint = if self.open.is_some() {
            "Click to add a note, drag to move or resize, double-click to delete. Keys on the left play it."
        } else {
            "Space plays. Double-click a clip to edit its notes. Delete removes, Ctrl/Cmd+D duplicates, Ctrl/Cmd+Z undoes."
        };
        container(
            row![
                text(hint).size(11).font(SANS).color(DIM).width(Fill),
                text(self.status.clone()).size(11).font(SANS).color(MINT),
                container(progress_bar(0.0..=1.0, self.peak.min(1.0)).girth(6).length(120)).padding([0, 4]),
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        )
        .padding([6, 14])
        .width(Fill)
        .style(panel)
        .into()
    }
}

fn color(hex: u32) -> iced::Color {
    iced::Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn shortcut(event: keyboard::Event) -> Option<Message> {
    use keyboard::key::Named;
    let keyboard::Event::KeyPressed { key, modifiers, .. } = event else { return None };
    let cmd = modifiers.command() || modifiers.control();
    match key.as_ref() {
        keyboard::Key::Named(Named::Space) => Some(Message::TogglePlay),
        keyboard::Key::Named(Named::Delete | Named::Backspace) => Some(Message::DeleteSelected),
        keyboard::Key::Named(Named::Home) => Some(Message::ToStart),
        keyboard::Key::Named(Named::Escape) => Some(Message::CloseRoll),
        keyboard::Key::Character("z") if cmd && modifiers.shift() => Some(Message::Redo),
        keyboard::Key::Character("z") if cmd => Some(Message::Undo),
        keyboard::Key::Character("y") if cmd => Some(Message::Redo),
        keyboard::Key::Character("s") if cmd => Some(Message::Save),
        keyboard::Key::Character("o") if cmd => Some(Message::Open),
        keyboard::Key::Character("d") if cmd => Some(Message::DuplicateClip),
        keyboard::Key::Character("l") if !cmd => Some(Message::ToggleLoop),
        _ => None,
    }
}
