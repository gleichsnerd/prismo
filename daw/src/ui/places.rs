// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Places: whatever Find can take you to (a track, a clip, a knob, one of the Studio's dials, an effect, a
//! setting, a bar), going there with it lit up, and going back. And where a command's own button is, for someone who'd like to
//! know next time.
//!
//! What's on screen says which place it is by being wrapped in [`say::place`]; buttons are known by what
//! they do.

use std::time::{Duration, Instant};

use iced::advanced::widget::operate;
use iced::{Rectangle, Task};

use super::early::Early;
use super::say::{self, Sought, Spotted};
use super::studio::Bench;
use super::{App, Message, Tab, View, arrange, tips};
use crate::model::{Kind, Target, Track};
use crate::params::{MAIN, ParamSpec};
use crate::studio::Page;
use crate::{devices, params, time};

/// Somewhere to go.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Track(u64),
    /// A clip, on the timeline or in the grid.
    Clip(u64),
    /// One of a track's controls: its fader, a knob of its sound's or of an effect's.
    Control(u64, Target),
    /// One of the Studio's dials: whose sound, on which page, for which of its waves (or filters, effects,
    /// drums), and its number.
    Dial(u64, Page, usize, usize),
    /// An effect on a track.
    Effect(u64, u64),
    /// What's done to a track's notes before its sound has them.
    NoteFx(u64, u64),
    /// A line in Setup or Song, by its name.
    Setting(Tab, &'static str),
    /// Counted from 1.
    Bar(u32),
}

/// What's in Setup, and whether it may be under More settings.
const SETUP: [(&str, bool); 15] = [
    ("Play through", false),
    ("Record from", false),
    ("Headphones", true),
    ("Buffer", true),
    ("Sample rate", true),
    ("Computer", true),
    ("Colours", false),
    ("Size", false),
    ("Project", false),
    ("In and out", false),
    ("Play from", false),
    ("Knobs", true),
    ("Keep time with", true),
    ("Let agents use Prismo", false),
    ("If one crashes", true),
];

/// And in Song.
const SONG: [&str; 9] = [
    "Speed",
    "Beats in a bar",
    "Parts of the song",
    "Saved mixes",
    "Swing",
    "Count-in",
    "Tuning",
    "Knob moves",
    "Record",
];

/// How long what was come to stays lit.
const LIT: Duration = Duration::from_millis(3500);

/// How many places it's possible to go back through, and how many Find offers again.
const BACK: usize = 30;
const AGAIN: usize = 4;

/// Where someone was in the window.
#[derive(Clone, PartialEq)]
struct Stood {
    view: View,
    tab: Tab,
    panel: bool,
    track: Option<u64>,
    open: Option<u64>,
    selected: Vec<u64>,
    group: String,
    more_setup: bool,
    playhead: f64,
    scroll: f64,
    lanes_y: f32,
    bench: Bench,
}

/// What's lit up, or being looked for so that it can be.
struct Spot {
    sought: Sought,
    words: String,
    /// When it was found, and where it is now. There's nowhere if it's been scrolled away.
    since: Option<Instant>,
    at: Option<Rectangle>,
    /// Pages it may be on, still to be looked at; and where to go back to if it's on none.
    pages: Vec<Tab>,
    from: Option<Stood>,
}

/// Where Find has taken someone.
#[derive(Default)]
pub struct Ways {
    spot: Option<Spot>,
    back: Vec<Stood>,
    /// The places gone to, the latest first.
    been: Vec<Place>,
}

impl Ways {
    /// What's lit, and what's said beside it.
    pub(super) fn lit(&self) -> Option<(Rectangle, &str)> {
        let s = self.spot.as_ref()?;
        Some((s.at?, &s.words))
    }

    /// What's lit or being looked for, in words.
    pub fn words(&self) -> Option<&str> {
        self.spot.as_ref().map(|s| s.words.as_str())
    }

    pub(super) fn is_looking(&self) -> bool {
        self.spot.is_some()
    }

    pub(super) fn forget(&mut self) {
        *self = Ways::default();
    }
}

impl Place {
    /// The track it's on, if it's a part of one.
    pub(super) fn part_of(&self) -> Option<u64> {
        match self {
            Place::Control(t, _) | Place::Dial(t, ..) | Place::Effect(t, _) | Place::NoteFx(t, _) => Some(*t),
            _ => None,
        }
    }
}

/// An instrument's controls as its card has them: the main ones first, and none twice.
fn knobs(t: &Track) -> impl Iterator<Item = (&'static ParamSpec, &'static ParamSpec)> {
    let mut seen = std::collections::HashSet::new();
    params::main(&t.instrument)
        .iter()
        .chain(params::instrument(&t.instrument))
        // What moves what has lines of its own, not knobs.
        .filter(|p| p.group != "Modulation" && tips::does_something(&t.instrument, &p.id))
        .filter(|p| {
            let fx = p.group.strip_prefix("Effect ").and_then(|n| n.parse().ok());
            fx.is_none_or(|n| devices::inside(&t.instrument, n).is_some()) || p.id.ends_with("_type")
        })
        .filter(move |p| seen.insert(p.id.as_str()))
        .filter_map(|p| Some((p, devices::really(&t.instrument, p)?)))
}

fn knob(t: &Track, id: &str) -> Option<(&'static ParamSpec, &'static ParamSpec)> {
    let mut all = params::main(&t.instrument).iter().chain(params::instrument(&t.instrument));
    let p = all.find(|p| p.id == id)?;
    Some((p, devices::really(&t.instrument, p)?))
}

impl App {
    /// Everywhere there is to go. Of tracks that aren't the chosen one, and weren't named, only the
    /// main controls: a big song has tens of thousands.
    pub fn all_places(&self, named: &[u64]) -> Vec<Place> {
        let mut all = vec![];
        let tracks = || self.set.tracks.iter().chain([&self.set.master]);
        all.extend(tracks().map(|t| Place::Track(t.id)));
        for t in &self.set.tracks {
            all.extend(t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).map(|c| Place::Clip(c.id)));
        }
        // The Studio's, for the sounds it may be about. In there, they come before the knobs.
        let chosen = |t: &&Track| t.kind == Kind::Instrument && (self.track == Some(t.id) || named.contains(&t.id));
        let dials: Vec<Place> = self.set.tracks.iter().filter(chosen).flat_map(|t| self.studio_places(t)).collect();
        let (first, last) = if self.view == View::Studio { (dials, vec![]) } else { (vec![], dials) };
        all.extend(first);
        for t in tracks() {
            all.extend([Target::Volume, Target::Pan].map(|g| Place::Control(t.id, g)));
            if t.kind == Kind::Instrument {
                let every = self.track == Some(t.id) || named.contains(&t.id);
                let some = knobs(t).filter(|(p, _)| every || p.group == MAIN);
                all.extend(some.map(|(p, _)| Place::Control(t.id, Target::Instrument { id: p.id.clone() })));
                all.extend(t.note_fx.iter().map(|f| Place::NoteFx(t.id, f.id)));
            }
            for d in &t.devices {
                all.push(Place::Effect(t.id, d.id));
                let Some(spec) = devices::spec(&d.kind).filter(|_| d.kind != "split") else { continue };
                let shown = spec.params.iter().enumerate();
                let shown = shown.filter(|(_, p)| !p.hidden && !super::room::needs_room(d, p));
                all.extend(shown.map(|(param, _)| Place::Control(t.id, Target::Device { device: d.id, param })));
            }
        }
        all.extend(last);
        all.extend(SETUP.iter().map(|s| Place::Setting(Tab::Setup, s.0)));
        all.extend(Early::ALL.map(|e| Place::Setting(Tab::Setup, e.name())));
        all.extend(SONG.map(|s| Place::Setting(Tab::Song, s)));
        all
    }

    /// What Find calls a place: its own name, and after a colon where it is. Nothing if it isn't there
    /// any more.
    pub(super) fn place_name(&self, p: &Place) -> Option<String> {
        Some(match p {
            Place::Track(t) => format!("{}: go to the track", self.set.track(*t)?.name),
            Place::Clip(c) => {
                let (t, clip) = self.set.clip(*c)?;
                let name = if clip.name.is_empty() { "Clip" } else { &clip.name };
                if self.in_grid(*c) {
                    format!("{name}: a clip in the grid, on {}", t.name)
                } else {
                    format!("{name}: a clip on {}, bar {}", t.name, time::position(&self.set, clip.start).0)
                }
            }
            Place::Control(t, target) => {
                let t = self.set.track(*t)?;
                match target {
                    Target::Volume => format!("Volume: how loud {} is", t.name),
                    Target::Pan => format!("Pan: how far left or right {} is", t.name),
                    Target::Instrument { id } => {
                        let (p, real) = knob(t, id)?;
                        let label = tips::plain(&real.label);
                        if p.group == MAIN || p.group.is_empty() {
                            format!("{label}: on {}'s sound", t.name)
                        } else {
                            format!("{label}: {}, on {}'s sound", tips::plain_group(&t.instrument, &p.group), t.name)
                        }
                    }
                    Target::Device { device, param } => {
                        let spec = devices::spec(&t.devices.iter().find(|d| d.id == *device)?.kind)?;
                        let p = spec.params.get(*param)?;
                        let band = if p.group.starts_with("Band ") { format!("{}, ", p.group) } else { String::new() };
                        format!("{}: {band}on {}, {}", tips::plain(&p.label), spec.name, t.name)
                    }
                    _ => return None,
                }
            }
            Place::Dial(t, page, part, i) => self.dial_name(self.set.track(*t)?, *page, *part, *i)?,
            Place::Effect(t, d) => {
                let t = self.set.track(*t)?;
                let d = t.devices.iter().find(|x| x.id == *d)?;
                format!("{}: an effect on {}", devices::spec(&d.kind)?.name, t.name)
            }
            Place::NoteFx(t, f) => {
                let t = self.set.track(*t)?;
                format!("{}: on {}'s notes", t.note_fx.iter().find(|x| x.id == *f)?.does.name(), t.name)
            }
            Place::Setting(Tab::Song, name) => format!("{name}: a setting in Song"),
            Place::Setting(_, name) => format!("{name}: a setting in Setup"),
            Place::Bar(n) => format!("Go to bar {n}"),
        })
    }

    /// How things are there now: what a knob's at, how long a clip is.
    pub(super) fn place_now(&self, p: &Place) -> String {
        let now = || {
            Some(match p {
                Place::Track(t) => {
                    let t = self.set.track(*t)?;
                    match t.kind {
                        Kind::Instrument => t.sound(),
                        Kind::Audio => "Recordings".into(),
                        Kind::Group => "Group".into(),
                        Kind::Return => "Shared effect".into(),
                        Kind::Master => "The whole song".into(),
                    }
                }
                Place::Clip(c) if !self.in_grid(*c) => {
                    let (_, c) = self.set.clip(*c)?;
                    super::panel::stretch(&self.set, c.start, c.start + c.length)
                }
                Place::Control(t, target) => {
                    let t = self.set.track(*t)?;
                    match target {
                        Target::Volume if t.volume <= -60.0 => "Silent".into(),
                        Target::Volume => format!("{:+.1} dB", t.volume),
                        Target::Pan => say::side(t.pan),
                        Target::Instrument { id } => {
                            let (p, real) = knob(t, id)?;
                            let v = real.show(t.instrument.at(id, p.def));
                            tips::plain_choice(&real.label, &devices::instead_inside(&t.instrument, id).unwrap_or(v))
                        }
                        Target::Device { device, param } => {
                            let d = t.devices.iter().find(|d| d.id == *device)?;
                            let p = devices::spec(&d.kind)?.params.get(*param)?;
                            let v = p.show(d.params.get(*param).copied().unwrap_or(p.def));
                            tips::plain_choice(&p.label, &devices::instead(d, *param).unwrap_or(v))
                        }
                        _ => return None,
                    }
                }
                Place::Dial(t, page, part, i) => self.dial_now(self.set.track(*t)?, *page, *part, *i)?,
                Place::Effect(t, d) => {
                    let on = self.set.track(*t)?.devices.iter().find(|x| x.id == *d)?.on;
                    if on { "On" } else { "Off" }.into()
                }
                _ => return None,
            })
        };
        now().unwrap_or_default()
    }

    /// Where Find has taken someone lately, to go again.
    pub(super) fn been_places(&self) -> impl Iterator<Item = (String, Message)> {
        self.ways.been.iter().filter_map(|p| Some((self.place_name(p)?, Message::GoTo(p.clone())))).take(AGAIN)
    }

    fn in_grid(&self, clip: u64) -> bool {
        self.set.tracks.iter().any(|t| t.slots.iter().any(|s| s.clip.id == clip))
    }

    fn stood(&self) -> Stood {
        Stood {
            view: self.view,
            tab: self.tab,
            panel: self.panel,
            track: self.track,
            open: self.open,
            selected: self.selected.clone(),
            group: self.inst_group.clone(),
            more_setup: self.more_setup,
            playhead: self.playhead,
            scroll: self.scroll,
            lanes_y: self.lanes_y,
            bench: self.at_bench(),
        }
    }

    /// Go somewhere, and light it up.
    pub(super) fn go_to(&mut self, p: Place) -> Task<Message> {
        let Some(name) = self.place_name(&p) else {
            self.status = "That isn't there any more".into();
            return Task::none();
        };
        self.remember_here();
        self.ways.been.retain(|x| *x != p);
        self.ways.been.insert(0, p.clone());
        self.ways.been.truncate(AGAIN * 2);
        let went = self.set_out(&p);
        if matches!(p, Place::Bar(_)) {
            self.status = format!("Bar {}", time::position(&self.set, self.playhead).0);
            return went;
        }
        let now = self.place_now(&p);
        let words = if now.is_empty() { name } else { format!("{name} · {now}") };
        let look = self.light(Sought::Place(p), words, vec![], None);
        went.chain(look)
    }

    fn remember_here(&mut self) {
        let here = self.stood();
        if self.ways.back.last() != Some(&here) {
            self.ways.back.push(here);
        }
        if self.ways.back.len() > BACK {
            self.ways.back.remove(0);
        }
    }

    /// Have what's to be seen in the window.
    fn set_out(&mut self, p: &Place) -> Task<Message> {
        match p {
            Place::Track(t) => {
                let there = self.have_view(&[View::Arrange, View::Mixer]);
                self.select_only(*t);
                Task::batch([there, self.show_track()])
            }
            Place::Clip(c) => {
                let view = if self.in_grid(*c) { View::Clips } else { View::Arrange };
                let there = self.have_view(&[view]);
                let open = self.update(Message::OpenClip(*c));
                self.selected = vec![*c];
                self.track = self.set.clip(*c).map(|(t, _)| t.id).or(self.track);
                self.clip_in_sight(*c);
                Task::batch([there, open, self.show_track()])
            }
            Place::Control(t, Target::Volume | Target::Pan) => {
                let there = self.have_view(&[View::Arrange, View::Mixer]);
                self.select_only(*t);
                Task::batch([there, self.show_track()])
            }
            Place::Control(t, target) => {
                let there = self.have_sound(*t);
                match target {
                    Target::Instrument { id } => {
                        self.filter.clear();
                        let group = self.set.track(*t).and_then(|t| knob(t, id)).map(|k| k.0.group.clone());
                        self.inst_group = group.unwrap_or_default();
                    }
                    Target::Device { device, .. } => self.show_part_of(*t, *device),
                    _ => {}
                }
                there
            }
            Place::Dial(t, page, part, i) => self.have_dial(*t, *page, *part, *i),
            Place::Effect(t, d) => {
                self.show_part_of(*t, *d);
                self.have_sound(*t)
            }
            Place::NoteFx(t, _) => self.have_sound(*t),
            Place::Setting(tab, name) => {
                let more = SETUP.iter().find(|s| s.0 == *name).is_none_or(|s| s.1);
                self.more_setup |= *tab == Tab::Setup && more;
                let there = self.have_view(&[View::Arrange, View::Mixer, View::Clips]);
                (self.tab, self.panel) = (*tab, true);
                there
            }
            Place::Bar(n) => {
                let there = self.have_view(&[View::Arrange]);
                let at = time::bar_start(&self.set, n.saturating_sub(1));
                Task::batch([there, self.update(Message::Seek(at))])
            }
        }
    }

    /// To the first of these views, unless it's one of them already.
    fn have_view(&mut self, any: &[View]) -> Task<Message> {
        if any.contains(&self.view) { Task::none() } else { self.update(Message::SetView(any[0])) }
    }

    fn select_only(&mut self, t: u64) {
        let _ = self.update(Message::SelectTrack(t));
    }

    /// To a track's sound and effects.
    fn have_sound(&mut self, t: u64) -> Task<Message> {
        let there = self.have_view(&[View::Arrange, View::Mixer, View::Clips]);
        self.select_only(t);
        (self.tab, self.panel) = (Tab::Devices, true);
        there
    }

    /// Of a split's effects only one part's are shown: that's to be this one's.
    fn show_part_of(&mut self, t: u64, device: u64) {
        let Some(t) = self.set.track(t) else { return };
        let Some(at) = t.devices.iter().position(|d| d.id == device) else { return };
        let split = t.devices[..at].iter().rev().find(|d| d.part.is_none());
        if let (Some(part), Some(split)) = (t.devices[at].part, split) {
            self.shown_part.insert(split.id, part);
        }
    }

    /// Along the timeline to a clip, whether or not the song's playing.
    fn clip_in_sight(&mut self, c: u64) {
        let Some((_, c)) = self.set.clip(c) else { return };
        let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
        if c.start < self.scroll || (c.start + c.length).min(c.start + wide * 0.5) > self.scroll + wide {
            self.scroll = (c.start - wide * 0.1).max(0.0);
        }
    }

    /// Back to where someone was before Find took them somewhere.
    pub(super) fn go_back(&mut self) -> Task<Message> {
        self.ways.spot = None;
        let here = self.stood();
        while let Some(was) = self.ways.back.pop() {
            if was != here {
                self.status = "Back where you were".into();
                return self.stand(was);
            }
        }
        self.status = "There's nowhere to go back to: Find hasn't taken you anywhere yet".into();
        Task::none()
    }

    fn stand(&mut self, was: Stood) -> Task<Message> {
        if self.view != View::Studio {
            self.studio.page = was.bench.page;
        }
        let there = self.have_view(&[was.view]);
        // It may have gone since.
        let clip = |c: &u64| self.set.clip(*c).is_some();
        let (open, selected) = (was.open.filter(clip), was.selected.iter().copied().filter(clip).collect());
        let opened = match open {
            Some(c) if self.open != open => self.update(Message::OpenClip(c)),
            _ => Task::none(),
        };
        (self.open, self.selected) = (open, selected);
        self.track = was.track.filter(|t| self.set.track(*t).is_some());
        (self.tab, self.panel, self.more_setup) = (was.tab, was.panel, was.more_setup);
        self.inst_group = was.group;
        self.back_at_bench(was.bench);
        // While it plays, it goes on from where it is.
        if !self.playing && self.playhead != was.playhead {
            let _ = self.update(Message::Seek(was.playhead));
        }
        (self.scroll, self.lanes_y) = (was.scroll, was.lanes_y);
        let to = iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: was.lanes_y };
        Task::batch([there, opened]).chain(iced::widget::operation::scroll_to("lanes", to))
    }

    /// Show where the button for something is, without doing it.
    pub(super) fn show_where(&mut self, name: String, m: Message) -> Task<Message> {
        if let Message::GoTo(p) = m {
            return self.go_to(p);
        }
        let keys = super::keys::of(&m).map(tips::keys);
        let words = keys.map_or(name.clone(), |k| format!("{name} · {k}"));
        let mut pages = vec![Tab::Song, Tab::Setup, Tab::Script, Tab::History];
        if self.track.is_some() {
            pages.insert(0, Tab::Devices);
        }
        if self.open_clip().is_some() {
            pages.insert(0, Tab::Editor);
        }
        pages.reverse();
        let from = self.stood();
        self.light(Sought::Press(format!("{m:?}")), words, pages, Some(from))
    }

    fn light(&mut self, sought: Sought, words: String, pages: Vec<Tab>, from: Option<Stood>) -> Task<Message> {
        self.ways.spot = Some(Spot { sought, words, since: None, at: None, pages, from });
        self.look_for_spot()
    }

    fn look_for_spot(&self) -> Task<Message> {
        let Some(s) = &self.ways.spot else { return Task::none() };
        operate(say::find(s.sought.clone())).map(Message::Spotted)
    }

    /// What's lit is followed if it moves, till it's been lit for long enough.
    pub(super) fn follow_spot(&mut self) -> Task<Message> {
        match self.ways.spot.as_ref().map(|s| s.since) {
            Some(Some(since)) if since.elapsed() > LIT => self.ways.spot = None,
            Some(Some(_)) => return self.look_for_spot(),
            _ => {}
        }
        Task::none()
    }

    /// Whether what was looked for is there, and where.
    pub(super) fn spotted(&mut self, found: Option<Spotted>) -> Task<Message> {
        let Some(s) = &mut self.ways.spot else { return Task::none() };
        let first = s.since.is_none();
        if let Some(f) = found {
            s.at = f.seen;
            s.since.get_or_insert_with(Instant::now);
            if !first || f.scrolls.is_empty() {
                return self.take_note(first);
            }
            // It may be further along than can be seen.
            let noted = self.take_note(true);
            return noted.chain(operate(say::reveal_at(f.at, &f.scrolls)).discard()).chain(self.look_for_spot());
        }
        if !first {
            s.at = None;
            return Task::none();
        }
        if let Some(page) = s.pages.pop() {
            (self.tab, self.panel) = (page, true);
            self.more_setup |= page == Tab::Setup;
            return self.look_for_spot();
        }
        // It's nowhere: everything's as it was, and it's said what there is instead.
        let Some(Spot { words, from, .. }) = self.ways.spot.take() else { return Task::none() };
        let Some(from) = from else { return Task::none() };
        self.status = match words.rsplit_once(" · ") {
            Some((name, keys)) => format!("{name} has no button of its own. Its keys are {keys}, or find it here"),
            None => format!("{words} has no button to show just now. Find it, and press Enter to do it"),
        };
        self.stand(from)
    }

    /// Once it's found, there's somewhere to go back to.
    fn take_note(&mut self, first: bool) -> Task<Message> {
        if first && let Some(s) = &mut self.ways.spot {
            self.status = s.words.clone();
            if let Some(from) = s.from.take()
                && from != self.stood()
            {
                self.ways.back.push(from);
            }
        }
        Task::none()
    }
}
