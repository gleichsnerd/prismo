// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish in the DAW. A script thread owns a Wish runtime: it runs the set's script, follows the
//! playhead, and a window ahead of it asks the loops what they play, sending those notes and
//! parameter moves to the player (which plays them to the frame, like clips). What scripts ask
//! of the set (tracks, clips, the tempo) comes back to the UI thread as calls, made into edits
//! by [`apply`]. The same pieces render a script offline ([`bake`]).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rtrb::Producer;
use wish::{
    Call, ClipInfo, EffectInfo, Event, Inside, Kept, Knob, LookIn, Names, NoteInfo, ParamInfo, Place, Runtime, Said,
    TrackInfo, Trouble,
};

use crate::audio::Shared;
use crate::devices::DeviceSpec;
use crate::model::{Clip, Device, Instrument, Kind, MOST_SHIFT, Marker, Note, Set, Touch, Track};

pub(crate) mod routing;
pub(crate) mod song;

/// What the script thread sends the player: notes and parameter moves at beats.
#[derive(Clone, Copy, Debug)]
pub enum Played {
    Note { track: u64, beat: f64, key: u8, velocity: f32, length: f64 },
    Param { track: u64, index: usize, value: f32, beat: f64 },
}

impl Played {
    pub fn beat(&self) -> f64 {
        match self {
            Played::Note { beat, .. } | Played::Param { beat, .. } => *beat,
        }
    }
}

/// Whose script it is. Each has a runtime of its own, so that neither can change what the other's loops do, and
/// what an agent's asks for is known to be an agent's, however much later it asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The song's, or what's been typed under the console.
    Own,
    Agent,
}

pub enum ToScript {
    Run(String),
    Eval(String),
    /// Run an agent's, and answer.
    Ask(String),
    /// What came of that isn't to be: have the agent's loops as they were.
    PutBack,
    Stop,
    Set(Arc<Set>),
    /// The ids of what it's made, by the numbers it gave them.
    Made(Vec<(i64, u64)>),
    /// A message from a MIDI controller, for the script's handlers.
    Midi([u8; 3]),
}

pub enum FromScript {
    Calls(Whose, Vec<Call>),
    Log(Whose, Vec<Said>),
    Loops(Whose, Vec<String>),
    Answer(Answer),
    /// What's about to be played, for the code to show. (Only for the song's own.)
    Lit(Vec<Lit>),
    /// And for the arrangement to: all that the loops play in these stretches.
    Sounds(Whose, Vec<Stretch>),
}

/// A note that's played from a place in a script, and when.
#[derive(Clone, Debug)]
pub struct Lit {
    pub from: f64,
    pub to: f64,
    pub place: Place,
}

/// A note that a loop plays, or is going to: the track's name, and the note, from the start of the song.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub track: String,
    pub note: Note,
}

impl Sound {
    fn of(e: Event) -> Option<Sound> {
        let Event::Note { track, beat, key, velocity, length, .. } = e else { return None };
        Some(Sound { track, note: Note { key, start: beat, length, velocity, ..Default::default() } })
    }
}

/// Some of the song, and all there is from loops in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    pub sounds: Vec<Sound>,
}

/// What came of an agent's script.
#[derive(Debug)]
pub struct Answer {
    pub ran: Result<(), Trouble>,
    pub said: Vec<Said>,
    pub calls: Vec<Call>,
    pub loops: Vec<String>,
}

/// The UI's end of the script thread.
pub struct Script {
    pub tx: Sender<ToScript>,
    pub rx: Receiver<FromScript>,
    /// What's to be played along with its loops, from another thread.
    beside: Sender<Played>,
}

/// A runtime told about Prism's parameters and the factory patches.
pub fn runtime() -> Runtime {
    let mut w = Runtime::new();
    let params = crate::params::prism()
        .iter()
        .map(|p| ParamInfo { id: p.id.clone(), min: p.min, max: p.max, def: p.def, choices: p.choices.clone() })
        .collect();
    let mut factory = HashMap::new();
    let ours = crate::instrument::PRISM_PATCHES.iter().map(|p| p.0);
    for name in ours.chain(crate::sounds::SYNTH.iter().map(|s| s.1)) {
        // By its own name, and as it's listed in Prismo.
        let i = Instrument::prism(Some(name));
        let values = crate::sounds::values(&i).to_vec();
        factory.insert(i.label(), values.clone());
        factory.insert(name.to_string(), values);
    }
    w.set_patches(params, factory);
    w.set_names(Names {
        instrument: Some(is_a_sound),
        instruments: Some(crate::ui::choices),
        device: Some(|kind| crate::devices::spec(kind).is_some()),
        devices: crate::devices::all().iter().map(|d| d.kind.to_string()).collect(),
        effect_name: Some(|kind| crate::devices::spec(kind).map(|s| s.name.to_string())),
        knobs: Some(|kind| crate::devices::spec(kind).map(|s| knobs(s, &s.defaults())).unwrap_or_default()),
        motions: routing::kinds(),
        tunings: song::tunings(),
    });
    w
}

/// Whether there's an instrument of this name, and a sound if it's one of the synth's.
fn is_a_sound(label: &str) -> bool {
    match crate::ui::instrument_from(label) {
        Some(Instrument::Prism { patch: Some(p), .. }) => {
            crate::instrument::PRISM_PATCHES.iter().any(|x| x.0 == p) || crate::sounds::SYNTH.iter().any(|x| x.1 == p)
        }
        i => i.is_some(),
    }
}

/// The ids of an instrument's parameters, kept from one time to the next.
fn param_ids(i: &Instrument) -> Option<Arc<[String]>> {
    static KNOWN: OnceLock<Mutex<HashMap<usize, Arc<[String]>>>> = OnceLock::new();
    let specs = crate::params::instrument(i);
    // (A plugin that couldn't be loaded has none, which says nothing of what it has.)
    if specs.is_empty() {
        return None;
    }
    let mut known = KNOWN.get_or_init(Default::default).lock().ok()?;
    let ids = known.entry(specs.as_ptr() as usize).or_insert_with(|| specs.iter().map(|p| p.id.clone()).collect());
    Some(ids.clone())
}

/// An effect's knobs as scripts have them.
pub fn knobs(spec: &DeviceSpec, values: &[f32]) -> Vec<Knob> {
    let all = spec.params.iter().zip(spec.knob_names()).enumerate();
    all.filter_map(|(i, (p, name))| {
        Some(Knob {
            name: name?,
            unit: p.unit.clone(),
            min: p.said(p.min),
            max: p.said(p.max),
            choices: p.choices.clone(),
            value: p.said(values.get(i).copied().unwrap_or(p.def)),
        })
    })
    .collect()
}

fn effect_info(set: &Set, d: &Device) -> EffectInfo {
    let spec = crate::devices::spec(&d.kind);
    EffectInfo {
        id: d.id as i64,
        kind: d.kind.clone(),
        name: spec.map_or(d.kind.as_str(), |s| s.name).into(),
        on: d.on,
        part: d.part.map(|p| p + 1),
        listens_to: d.sidechain.and_then(|t| set.track(t)).map(|t| t.name.clone()),
        knobs: spec.map(|s| knobs(s, &d.params)).unwrap_or_default(),
    }
}

fn clip_info(c: &Clip) -> ClipInfo {
    let note = |n: &Note| NoteInfo {
        key: n.key,
        start: n.start,
        length: n.length,
        velocity: n.velocity,
        chance: n.chance,
        flam: n.flam,
        touch: n.touch.clone().map(|t| Kept(t)),
    };
    ClipInfo {
        id: c.id as i64,
        name: c.name.clone(),
        start: c.start,
        length: c.length,
        mute: c.mute,
        recording: c.audio.is_some(),
        notes: c.notes.iter().map(note).collect(),
    }
}

/// A clip's notes, from a script's.
fn notes_from(notes: &[NoteInfo]) -> Vec<Note> {
    let note = |n: &NoteInfo| Note {
        key: n.key,
        start: n.start,
        length: n.length,
        velocity: n.velocity,
        chance: n.chance,
        flam: n.flam,
        touch: n.touch.clone().and_then(|t| t.0.downcast::<Touch>().ok()),
    };
    notes.iter().map(note).collect()
}

/// For a script to look in a song's tracks. A track's only gone through once it does.
fn look_in(set: Arc<Set>) -> LookIn {
    Rc::new(move |id| {
        let Some(t) = set.track(id) else { return Inside::default() };
        Inside {
            effects: t.devices.iter().map(|d| effect_info(&set, d)).collect(),
            clips: t.clips.iter().map(clip_info).collect(),
            ..routing::inside(&set, t)
        }
    })
}

/// Tell a script what's in the song.
pub fn show(w: &mut Runtime, set: Arc<Set>) {
    w.set_tracks(tracks(&set));
    w.set_song(song::info(&set));
    w.set_look_in(look_in(set));
}

pub fn tracks(set: &Set) -> Vec<TrackInfo> {
    set.tracks
        .iter()
        .chain([&set.master])
        .map(|t| TrackInfo {
            id: t.id,
            name: t.name.clone(),
            kind: format!("{:?}", t.kind).to_lowercase(),
            instrument: t.instrument.label(),
            volume: t.volume,
            pan: t.pan,
            shift: t.shift,
            mute: t.mute,
            solo: t.solo,
            params: (t.kind == Kind::Instrument).then(|| param_ids(&t.instrument)).flatten(),
        })
        .collect()
}

/// The track of this name that plays notes (a recording's, or a group, may be called the same).
pub fn player<'a>(set: &'a Set, name: &str) -> Option<&'a crate::model::Track> {
    set.tracks.iter().find(|t| t.name == name && t.kind == Kind::Instrument)
}

/// What a loop's event is, for the player (names to ids, parameter ids to indices).
fn resolve(set: &Set, e: &Event) -> Option<Played> {
    let find = |name: &str| set.tracks.iter().find(|t| t.name == name);
    match e {
        Event::Note { track, beat, key, velocity, length, .. } => Some(Played::Note {
            track: player(set, track)?.id,
            beat: *beat,
            key: *key,
            velocity: *velocity,
            length: *length,
        }),
        Event::Param { track, id, value, beat } => {
            let t = find(track)?;
            Some(Played::Param {
                track: t.id,
                index: crate::params::index_of(&t.instrument, id)?,
                value: *value,
                beat: *beat,
            })
        }
    }
}

/// Beats to ask the loops for. Afresh: they start again from its first.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    from: f64,
    to: f64,
    afresh: bool,
}

/// How far the loops have been asked, so that each beat's asked for once, a little before it's played.
#[derive(Default)]
struct Asked {
    until: Option<f64>,
    /// That's in the next time round the song's loop, and the playhead's still in this one.
    round: bool,
    /// Where the playhead was last.
    last: f64,
}

impl Asked {
    /// The song isn't playing: it will from here.
    fn stopped(&mut self, beat: f64) {
        *self = Asked { until: None, round: false, last: beat };
    }

    /// What there is to ask, with the playhead at `beat`, for everything until `ahead` beats after it.
    /// It's looked at now and then, so it may have been going for `late` beats when it's first seen.
    fn next(&mut self, beat: f64, ahead: f64, late: f64, round: Option<(f64, f64)>) -> Vec<Piece> {
        let last = std::mem::replace(&mut self.last, beat);
        let back = beat < last - 1e-3;
        let round = round.filter(|r| beat < r.1);
        let asked = self.until.filter(|until| match (self.round, back) {
            // Round it goes, to what's been asked for already.
            (true, true) => round.is_some_and(|r| beat >= r.0 && beat <= until + late),
            (true, false) => round.is_some(),
            (false, back) => !back && beat <= until + late,
        });
        self.round &= !back && asked.is_some();
        let afresh = asked.is_none();
        let from = asked.unwrap_or_else(|| {
            let started = self.until.is_none() && (last..last + 0.25).contains(&beat);
            let from = if started { last } else { beat - late };
            // Not from before a loop that it's only now gone round.
            round.filter(|r| beat >= r.0).map_or(from, |r| from.max(r.0)).max(0.0)
        });
        let mut pieces = vec![];
        let mut ask = |from: f64, to: f64, afresh: bool| {
            if to > from {
                pieces.push(Piece { from, to, afresh });
            }
        };
        let to = match round {
            Some((start, end)) => {
                let to = beat + ahead.min(end - start);
                let over = start + (to - end).max(0.0);
                if self.round {
                    ask(from, over, false);
                    over.max(from)
                } else if to > end {
                    ask(from, end, afresh);
                    ask(start, over, true);
                    self.round = true;
                    over
                } else {
                    ask(from, to, afresh);
                    to.max(from)
                }
            }
            None => {
                ask(from, beat + ahead, afresh);
                (beat + ahead).max(from)
            }
        };
        self.until = Some(to);
        pieces
    }
}

/// Start the script thread: it follows `shared`'s playhead and sends what loops play to
/// `out` (the player's script ring).
pub fn spawn(shared: Option<Arc<Shared>>, mut out: Option<Producer<Played>>, _rate: f64) -> Script {
    let (beside, more) = channel::<Played>();
    let play = move |p: Option<Played>| {
        let Some(out) = &mut out else { return };
        // An agent's loops come this way as well: the ring has room for one to write in it.
        for p in p.into_iter().chain(more.try_iter()) {
            let _ = out.push(p);
        }
    };
    start(Whose::Own, shared, play, beside)
}

/// And another beside it for an agent, so that however long its scripts take, the song's own loops are in time.
pub fn spawn_beside(own: Option<&Script>, shared: Option<Arc<Shared>>) -> Script {
    let (beside, _) = channel();
    let to = own.map(|s| s.beside.clone());
    let play = move |p: Option<Played>| {
        if let (Some(to), Some(p)) = (&to, p) {
            let _ = to.send(p);
        }
    };
    start(Whose::Agent, shared, play, beside)
}

/// `play` is given each thing to be played, and is called with nothing now and then.
fn start(
    whose: Whose,
    shared: Option<Arc<Shared>>,
    mut play: impl FnMut(Option<Played>) + Send + 'static,
    beside: Sender<Played>,
) -> Script {
    let (tx, from_ui) = channel::<ToScript>();
    let (to_ui, rx) = channel::<FromScript>();
    std::thread::Builder::new()
        .name("wish".into())
        .spawn(move || {
            let mut w = runtime();
            if whose == Whose::Own {
                w.follow();
            }
            let mut set = Arc::new(Set::default());
            let mut asked = Asked::default();
            let lookahead = 0.12; // seconds
            loop {
                // What the UI says.
                loop {
                    match from_ui.try_recv() {
                        Ok(ToScript::Run(src)) => {
                            show(&mut w, set.clone());
                            let _ = to_ui.send(FromScript::Log(whose, vec![ran(&mut w, &src)]));
                            let _ = to_ui.send(FromScript::Loops(whose, w.loops()));
                        }
                        Ok(ToScript::Eval(line)) => {
                            show(&mut w, set.clone());
                            let _ = to_ui.send(FromScript::Log(whose, typed(&mut w, &line)));
                            let _ = to_ui.send(FromScript::Loops(whose, w.loops()));
                        }
                        Ok(ToScript::Ask(src)) => {
                            // What its loops had to say before this isn't about this.
                            tell(&to_ui, whose, &mut w);
                            show(&mut w, set.clone());
                            w.hold();
                            let ran = w.run(&src, if whose == Whose::Own { "script" } else { "request" });
                            let (said, calls, loops) = (w.take_log(), w.take_calls(), w.loops());
                            let _ = to_ui.send(FromScript::Answer(Answer { ran, said, calls, loops }));
                        }
                        Ok(ToScript::PutBack) => {
                            w.put_back();
                            show(&mut w, set.clone());
                        }
                        Ok(ToScript::Stop) => {
                            w.stop();
                            let _ = to_ui.send(FromScript::Loops(whose, vec![]));
                        }
                        Ok(ToScript::Midi(m)) => w.midi(m),
                        Ok(ToScript::Set(s)) => {
                            set = s;
                            show(&mut w, set.clone());
                        }
                        Ok(ToScript::Made(ids)) => w.made(&ids),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                    }
                }
                // A window ahead of the playhead.
                if let Some(sh) = &shared {
                    let beat = sh.beat();
                    if !sh.playing() {
                        asked.stopped(beat);
                    } else {
                        let per_second = crate::time::tempo_at(&set, beat) / 60.0;
                        let round = (set.looping && set.loop_end > set.loop_start && !set.punch)
                            .then_some((set.loop_start, set.loop_end));
                        let (mut lit, mut stretches) = (vec![], vec![]);
                        for piece in asked.next(beat, lookahead * per_second, 0.03 * per_second, round) {
                            if piece.afresh {
                                w.seek(piece.from);
                            }
                            let mut sounds = vec![];
                            for e in w.tick(piece.from, piece.to) {
                                let Some(p) = resolve(&set, &e) else { continue };
                                // What's been changed by hand plays from its clip.
                                if matches!(p, Played::Note { track, .. } if set.track(track).is_some_and(|t| t.by_hand)) {
                                    sounds.extend(Sound::of(e));
                                    continue;
                                }
                                play(Some(p));
                                if let Event::Note { beat, length, from: Some(place), .. } = &e {
                                    lit.push(Lit { from: *beat, to: beat + length, place: place.clone() });
                                }
                                sounds.extend(Sound::of(e));
                            }
                            stretches.push(Stretch { from: piece.from, to: piece.to, sounds });
                        }
                        if !lit.is_empty() {
                            let _ = to_ui.send(FromScript::Lit(lit));
                        }
                        if !stretches.is_empty() {
                            let _ = to_ui.send(FromScript::Sounds(whose, stretches));
                        }
                    }
                }
                play(None);
                tell(&to_ui, whose, &mut w);
                std::thread::sleep(Duration::from_millis(5));
            }
        })
        .expect("the script thread starts");
    Script { tx, rx, beside }
}

/// Pass on what a script's asked for and said.
fn tell(to_ui: &Sender<FromScript>, whose: Whose, w: &mut Runtime) {
    let calls = w.take_calls();
    if !calls.is_empty() {
        let _ = to_ui.send(FromScript::Calls(whose, calls));
    }
    let log = w.take_log();
    if !log.is_empty() {
        let _ = to_ui.send(FromScript::Log(whose, log));
    }
}

/// Run a song's script, and how that went.
pub fn ran(w: &mut Runtime, source: &str) -> Said {
    match w.run(source, "script") {
        Ok(()) => Said::Words(match w.loops().len() {
            1 => "Ran it: 1 loop".into(),
            n => format!("Ran it: {n} loops"),
        }),
        Err(e) => Said::Trouble(e),
    }
}

/// Run a line that's been typed: the line, what it said, and what it came to.
pub fn typed(w: &mut Runtime, line: &str) -> Vec<Said> {
    let came_to = match w.eval(line) {
        Ok(v) => Said::Words(v),
        Err(e) => Said::Trouble(e),
    };
    let mut all = vec![Said::Words(format!("> {line}"))];
    all.extend(w.take_log());
    all.extend(Some(came_to).filter(|c| *c != Said::Words(String::new())));
    all
}

/// A note's name as Wish writes it (c3 is 60).
pub fn note_name(k: u8) -> String {
    const N: [&str; 12] = ["c", "c#", "d", "d#", "e", "f", "f#", "g", "g#", "a", "a#", "b"];
    format!("{}{}", N[k as usize % 12], k as i32 / 12 - 2)
}

/// And the note a name's of.
pub fn note_key(name: &str) -> Option<u8> {
    (0..=127).find(|k| note_name(*k) == name)
}

/// The song as a Wish script that builds it again: its tracks, devices, markers, and each
/// section's clips. Sections are the stretches between markers. Audio clips can't be
/// written as Wish, so they're named in comments.
pub fn describe(set: &Set) -> Vec<(String, String)> {
    let mut parts: Vec<(String, String)> = Vec::new();
    let q = quoted;
    // One name for each effect in turn, that no track has. And for what moves them.
    let free = |name: &str| {
        let mut name = name.to_string();
        while set.tracks.iter().any(|t| ident(&t.name) == name) {
            name.push('_');
        }
        name
    };
    let (effect, motion) = (free("effect"), free("motion"));
    // The set
    let (beats, of) = crate::time::meter_at_bar(set, 0);
    let mut head = format!("-- {} · {:.0} BPM · {beats}/{of}\n", set.name, set.tempo);
    head.push_str(&song::written(set));
    for t in &set.tracks {
        let what = match t.kind {
            Kind::Instrument => crate::ui::written(&t.instrument),
            Kind::Audio => "Audio".into(),
            Kind::Group => "Group".into(),
            Kind::Return => "Return".into(),
            Kind::Master => continue,
        };
        head.push_str(&format!("local {} = host.add({}, {})", ident(&t.name), q(&t.name), q(&what)));
        head.push_str(&format!("\n{}.volume = {}", ident(&t.name), num(t.volume as f64)));
        if t.pan != 0.0 {
            head.push_str(&format!("\n{}.pan = {}", ident(&t.name), num(t.pan as f64)));
        }
        if t.shift != 0.0 {
            head.push_str(&format!("\n{}.shift = {}", ident(&t.name), num(t.shift as f64)));
        }
        head.push('\n');
        // (A group's before what's in it.)
        if let Some(g) = t.output.and_then(|g| set.track(g)) {
            head.push_str(&format!("{}.group = {}\n", ident(&t.name), q(&g.name)));
        }
        if t.kind == Kind::Instrument && !matches!(t.instrument, Instrument::Plugin { .. }) {
            for (id, v) in t.instrument.values() {
                head.push_str(&format!("{}:set({}, {})\n", ident(&t.name), q(id), num(*v as f64)));
            }
        }
        for (on, what) in [(t.mute, "mute"), (t.solo, "solo")] {
            if on {
                head.push_str(&format!("{}.{what} = true\n", ident(&t.name)));
            }
        }
        head.push_str(&effects_written(t, &ident(&t.name), &effect));
    }
    // The master, if anything's been done to it.
    let (m, plain) = (&set.master, Set::default().master);
    for (now, was, what) in [(m.volume, plain.volume, "volume"), (m.pan, plain.pan, "pan")] {
        if now != was {
            head.push_str(&format!("host.track(\"Master\").{what} = {}\n", num(now as f64)));
        }
    }
    head.push_str(&effects_written(m, "host.track(\"Master\")", &effect));
    // Once they're all there, who listens to whom.
    for t in set.all_tracks() {
        for (i, d) in t.devices.iter().enumerate() {
            if let Some(to) = d.sidechain.and_then(|to| set.track(to)) {
                let of = q(if t.kind == Kind::Master { "Master" } else { &t.name });
                head.push_str(&format!("host.track({of}):devices()[{}].listens_to = {}\n", i + 1, q(&to.name)));
            }
        }
    }
    // And what goes to them, and moves.
    for t in set.all_tracks() {
        let of = if t.kind == Kind::Master { "host.track(\"Master\")".into() } else { ident(&t.name) };
        head.push_str(&routing::written(set, t, &of, &motion));
    }
    for m in &set.markers {
        head.push_str(&format!("host.marker({}, {})\n", q(&m.name), num(m.beat)));
    }
    let left = left_out(set);
    if !left.is_empty() {
        head.push_str("-- This isn't all of the song. Wish can't write these yet:\n");
        left.iter().for_each(|l| head.push_str(&format!("--   {}\n", l.replace('\n', " "))));
    }
    parts.push(("The project".into(), head));
    // Sections: from the start, and from each marker.
    let mut cuts: Vec<(f64, String)> = vec![(0.0, "Start".into())];
    for m in &set.markers {
        if m.beat <= 0.0 {
            cuts[0].1 = m.name.clone();
        } else {
            cuts.push((m.beat, m.name.clone()));
        }
    }
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (i, (from, name)) in cuts.iter().enumerate() {
        let to = cuts.get(i + 1).map(|c| c.0).unwrap_or(f64::MAX);
        let mut body = String::new();
        for t in &set.tracks {
            for c in t.clips.iter().filter(|c| c.start >= *from && c.start < to) {
                if c.audio.is_some() {
                    body.push_str(&format!(
                        "-- {}: audio clip {} at {} ({} beats)\n",
                        t.name,
                        q(&c.name),
                        num(c.start),
                        num(c.length)
                    ));
                    continue;
                }
                let c = &c.written_out();
                let notes: Vec<String> = c
                    .notes
                    .iter()
                    .map(|n| {
                        format!(
                            "{{{}, {}, {}, {}{}{}}}",
                            q(&note_name(n.key)),
                            num(n.start),
                            num(n.length),
                            num(n.velocity as f64),
                            if n.chance < 1.0 { format!(", chance = {}", num(n.chance as f64)) } else { String::new() },
                            if n.flam { ", flam = true" } else { "" }
                        )
                    })
                    .collect();
                let rows: Vec<String> = notes.chunks(6).map(|r| format!("  {},", r.join(", "))).collect();
                body.push_str(&format!(
                    "{}:clip({}, {}, {{\n{}\n}}, {})\n",
                    ident(&t.name),
                    num(c.start),
                    num(c.length),
                    rows.join("\n"),
                    q(&c.name)
                ));
                if c.mute {
                    let t = ident(&t.name);
                    body.push_str(&format!("{t}:clips()[#{t}:clips()].mute = true\n"));
                }
            }
        }
        if !body.is_empty() {
            let (bar, _, _) = crate::time::position(set, *from);
            parts.push((format!("{name} · bar {bar}"), body));
        }
    }
    parts
}

/// A track's effects as Wish, each with what's been changed on it since it was added.
fn effects_written(t: &Track, track: &str, effect: &str) -> String {
    let mut out = String::new();
    // What they'd be, just added.
    let mut new = Set::default();
    let on = new.add_track_of("new", t.kind, Instrument::kit());
    for d in &t.devices {
        let kind = format!("{:?}", d.kind);
        let mut lines = vec![];
        if let Some(spec) = crate::devices::spec(&d.kind)
            && let Some(was) = new.add_device(on, &d.kind).and_then(|id| new.device(id)).map(|x| x.1.params.clone())
        {
            for (i, (p, name)) in spec.params.iter().zip(spec.knob_names()).enumerate() {
                let (Some(name), Some(v), Some(was)) = (name, d.params.get(i), was.get(i)) else { continue };
                if (p.to_norm(*v) - p.to_norm(*was)).abs() < 1e-5 {
                    continue;
                }
                let plain = name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') && ident(&name) == name;
                let of = if plain { format!(".{name}") } else { format!("[{name:?}]") };
                let said = p.said(*v);
                let said = p.choices.get(said as usize).map_or(said.to_string(), |c| format!("{c:?}"));
                lines.push(format!("{effect}{of} = {said}\n"));
            }
        }
        if !d.on {
            lines.push(format!("{effect}.on = false\n"));
        }
        if let Some(part) = d.part {
            lines.push(format!("{effect}.part = {}\n", part + 1));
        }
        let begins = if lines.is_empty() { String::new() } else { format!("{effect} = ") };
        out += &format!("{begins}{track}:device({kind})\n");
        out.extend(lines);
    }
    out
}

/// What a song has that can't be written as Wish: a line for each track that has any.
fn left_out(set: &Set) -> Vec<String> {
    let mut all = vec![];
    let mut line = |of: &str, what: &[(bool, &str)]| {
        let has: Vec<&str> = what.iter().filter(|w| w.0).map(|w| w.1).collect();
        if !has.is_empty() {
            all.push(format!("{of}: {}", has.join(", ")));
        }
    };
    for t in set.all_tracks() {
        let in_clips = |f: &dyn Fn(&Clip) -> bool| t.clips.iter().any(f);
        let has = [
            (t.hears.is_some(), "the track it plays along with"),
            (!t.note_fx.is_empty(), "what its notes go through"),
            (!t.slots.is_empty(), "clips in the grid"),
            (in_clips(&|c| c.audio.is_some()), "recordings"),
            (
                in_clips(&|c| {
                    !c.moved.is_empty() || !c.carries.is_empty() || c.notes.iter().any(|n| n.touch.is_some())
                }),
                "bends and slides in its clips",
            ),
            (in_clips(&|c| c.groove.is_some()), "the feel of its clips"),
            (
                t.kind == Kind::Instrument && matches!(t.instrument, Instrument::Plugin { .. }),
                "what's set in its plugin",
            ),
            (t.devices.iter().any(|d| d.state.is_some()), "what's set in its effects' own windows"),
            (t.devices.iter().any(|d| d.room.is_some()), "the room of its Convolution"),
            (t.devices.iter().any(|d| d.other.is_some()), "its effects' other settings (A and B)"),
        ];
        line(&t.name, &has);
    }
    all
}

/// Some text in quotes, as Lua reads it.
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r"))
}

fn num(x: f64) -> String {
    let s = format!("{x:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A line's points as a list, a few to a row if there are many. `choices`: what its control can be, if it's one of
/// several things.
fn written_points(l: &wish::Line, choices: &[String]) -> String {
    let point = |p: &wish::Point| {
        let value = choices.get(p.value as usize).map_or(p.value.to_string(), |c| quoted(c));
        match p.bend {
            0.0 => format!("{{{}, {value}}}", num(p.beat)),
            bend => format!("{{{}, {value}, {bend}}}", num(p.beat)),
        }
    };
    let off = if l.on { "" } else { "on = false, " };
    let all: Vec<String> = l.points.iter().map(point).collect();
    if all.len() <= 8 {
        return format!("{{{off}{}}}", all.join(", "));
    }
    let rows: Vec<String> = all.chunks(8).map(|r| format!("  {},", r.join(", "))).collect();
    format!("{{{off}\n{}\n}}", rows.join("\n"))
}

/// A track's name as a Lua variable.
fn ident(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    const KEYWORDS: &[&str] = &[
        "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil",
        "not", "or", "repeat", "return", "then", "true", "until", "while", "seq", "host", "patch", "pattern", "midi",
    ];
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) || KEYWORDS.contains(&s.as_str()) {
        s.insert(0, '_');
    }
    s
}

/// What a script's effects and clips became, by the numbers it gave them (below 0).
pub type Made = HashMap<i64, u64>;

/// Those of what these calls asked for. (0: it couldn't be made.)
pub fn newly_made(calls: &[Call], made: &Made) -> Vec<(i64, u64)> {
    let id = |c: &Call| match c {
        Call::Device(_, _, id) | Call::Clip(.., id) | Call::Motion(_, _, id) => {
            Some((*id, made.get(id).copied().unwrap_or(0)))
        }
        _ => None,
    };
    calls.iter().filter_map(id).collect()
}

/// The app's number for something a script has one for.
fn real(id: i64, made: &Made) -> u64 {
    u64::try_from(id).ok().or(made.get(&id).copied()).unwrap_or(0)
}

/// Turn a knob, as a script says it.
fn turn(d: &mut Device, name: &str, said: f32) -> bool {
    let Some(spec) = crate::devices::spec(&d.kind) else { return false };
    let Some(i) = spec.knob_names().iter().position(|n| n.as_deref() == Some(name)) else { return false };
    let defaults = spec.defaults();
    d.params.extend(defaults.into_iter().skip(d.params.len()));
    d.params[i] = spec.params[i].meant(said);
    true
}

/// Put an effect in a part of the split before it, if there's one that has it.
fn put_in_part(devices: &mut [Device], id: u64, part: Option<u8>) -> bool {
    let Some(i) = devices.iter().position(|d| d.id == id) else { return false };
    let split = devices[..i].iter().rposition(|d| d.part.is_none()).filter(|s| devices[*s].kind == "split");
    if devices[i].kind == "split" || part.is_some_and(|p| !(1..=4).contains(&p) || split.is_none()) {
        return false;
    }
    // Taken out of the middle of one, it'd cut the rest off from it.
    if part.is_none() && devices.get(i + 1).is_some_and(|d| d.part.is_some()) {
        return false;
    }
    devices[i].part = part.map(|p| p - 1);
    true
}

/// A plugin's a program, and a script can come from anybody: it can have one that's installed, or that the song has
/// already, and not a file from just anywhere.
fn may_load(set: &Set, label: &str) -> bool {
    let Some(Instrument::Plugin { path, .. }) = crate::ui::instrument_from(label) else { return true };
    crate::clap_host::installed(std::path::Path::new(&path))
        || set.tracks.iter().any(|t| matches!(&t.instrument, Instrument::Plugin { path: p, .. } if *p == path))
}

/// Make a script's calls into changes to the set. Returns what it couldn't do.
pub fn apply(set: &mut Set, calls: &[Call], made: &mut Made) -> Vec<String> {
    let mut problems = Vec::new();
    let id_of = |set: &Set, name: &str| set.tracks.iter().find(|t| t.name == name).map(|t| t.id);
    let master = |n: &str| (n == "Master").then_some(crate::model::MASTER);
    for c in calls {
        match c {
            Call::Add(n, label) | Call::Instrument(n, label) if !may_load(set, label) => problems.push(format!(
                "{n} can't have that plugin: a script can only load those in the folders where plugins are kept"
            )),
            Call::Tempo(_) | Call::RemoveTempo(_) | Call::Meter(_) | Call::Swing(_) | Call::Tuning(_) => {
                problems.extend(song::apply(set, c).err());
            }
            Call::Volume(n, v) | Call::Pan(n, v) => match id_of(set, n).or(master(n)) {
                Some(id) => {
                    let t = set.track_mut(id).unwrap();
                    if matches!(c, Call::Volume(..)) {
                        t.volume = v.clamp(-70.0, 6.0)
                    } else {
                        t.pan = v.clamp(-1.0, 1.0)
                    }
                }
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::Shift(n, ms) => match id_of(set, n).and_then(|id| set.track_mut(id)) {
                Some(t) if t.can_shift() => t.shift = ms.clamp(-MOST_SHIFT, MOST_SHIFT),
                Some(_) => problems.push(format!("{n} is shared, so it can't be played earlier or later")),
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::Mute(n, v) | Call::Solo(n, v) => match id_of(set, n).or(master(n)) {
                Some(id) => {
                    let t = set.track_mut(id).unwrap();
                    if matches!(c, Call::Mute(..)) { t.mute = *v } else { t.solo = *v }
                }
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::Instrument(n, label) => match (id_of(set, n), crate::ui::instrument_from(label)) {
                (Some(id), Some(inst)) => {
                    let t = set.track_mut(id).unwrap();
                    t.instrument = inst;
                    t.mine = label.strip_prefix(crate::mine::MINE).map(Into::into);
                }
                _ => problems.push(format!("{n} can't be set to {label}")),
            },
            Call::Patch(n, base, values) => match id_of(set, n) {
                Some(id) => {
                    let t = set.track_mut(id).unwrap();
                    let listed = base.as_deref().filter(|b| b.contains(" · ")).and_then(crate::ui::instrument_from);
                    t.instrument = listed.unwrap_or_else(|| Instrument::prism(base.as_deref()));
                    *t.instrument.values_mut() = values.clone();
                    t.mine = None;
                }
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::Param(n, pid, v) => match id_of(set, n) {
                Some(id) => {
                    let sound = &mut set.track_mut(id).unwrap().instrument;
                    // (Wish says so itself of a track that was there before the script.)
                    if param_ids(sound).is_some_and(|all| !all.contains(pid)) {
                        problems.push(format!("{n}'s sound has no control called {pid}"));
                    } else {
                        sound.set_value(pid, *v);
                    }
                }
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::Clip(n, start, length, notes, name, here) => match player(set, n).map(|t| t.id) {
                Some(id) => {
                    if let Some(c) = set.add_clip(id, *start, length.max(0.25)) {
                        let clip = set.clip_mut(c).unwrap();
                        if !name.is_empty() {
                            clip.name = name.clone();
                        }
                        clip.notes = notes_from(notes);
                        made.insert(*here, c);
                    }
                }
                None => problems.push(format!("There's no track called {n} that plays notes")),
            },
            Call::Add(n, label) => {
                if id_of(set, n).is_none() {
                    let (kind, inst) = match label.as_str() {
                        "Audio" => (Kind::Audio, Instrument::kit()),
                        "Group" => (Kind::Group, Instrument::kit()),
                        "Return" => (Kind::Return, Instrument::kit()),
                        l => (
                            Kind::Instrument,
                            crate::ui::instrument_from(l).unwrap_or(Instrument::prism(Some("Pluck"))),
                        ),
                    };
                    set.add_track_of(n, kind, inst);
                }
            }
            Call::ClipName(..)
            | Call::ClipStart(..)
            | Call::ClipMute(..)
            | Call::ClipNotes(..)
            | Call::RemoveClip(_) => {
                let (Call::ClipName(id, _)
                | Call::ClipStart(id, _)
                | Call::ClipMute(id, _)
                | Call::ClipNotes(id, _)
                | Call::RemoveClip(id)) = c
                else {
                    continue;
                };
                let id = real(*id, made);
                let Some(clip) = set.clip_mut(id) else {
                    problems.push("A clip that was to be changed isn't in the song any more".into());
                    continue;
                };
                match c {
                    Call::ClipName(_, name) => clip.name = name.clone(),
                    Call::ClipStart(_, start) => clip.start = start.max(0.0),
                    Call::ClipMute(_, mute) => clip.mute = *mute,
                    Call::ClipNotes(_, notes) => clip.notes = notes_from(notes),
                    _ => set.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.id != id)),
                }
            }
            Call::Rename(n, to) => match id_of(set, n).and_then(|id| set.track_mut(id)) {
                Some(t) => t.name = to.clone(),
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::RemoveTrack(n) => match id_of(set, n) {
                Some(id) => crate::edit::remove_track(set, id),
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::Knob(..)
            | Call::EffectOn(..)
            | Call::EffectPart(..)
            | Call::ListensTo(..)
            | Call::RemoveEffect(_) => {
                let (Call::Knob(id, ..)
                | Call::EffectOn(id, _)
                | Call::EffectPart(id, _)
                | Call::ListensTo(id, _)
                | Call::RemoveEffect(id)) = c
                else {
                    continue;
                };
                let id = real(*id, made);
                let Some(kind) = set.device(id).map(|(_, d)| d.kind.clone()) else {
                    problems.push("An effect that was to be changed isn't in the song any more".into());
                    continue;
                };
                let name = crate::devices::spec(&kind).map_or(kind.as_str(), |s| s.name);
                match c {
                    Call::Knob(_, knob, v) => {
                        if !set.device_mut(id).is_some_and(|d| turn(d, knob, *v)) {
                            problems.push(format!("{name} has no knob called {knob}"));
                        }
                    }
                    Call::EffectOn(_, on) => set.device_mut(id).into_iter().for_each(|d| d.on = *on),
                    Call::EffectPart(_, part) => {
                        let mut all = set.tracks.iter_mut().chain([&mut set.master]);
                        if !all.any(|t| put_in_part(&mut t.devices, id, *part)) {
                            problems.push(format!("{name} can't go there: a part needs a split right before it, and only the last can leave one"));
                        }
                    }
                    Call::ListensTo(_, to) => {
                        let from = to.as_ref().and_then(|n| id_of(set, n));
                        if to.is_some() && (from.is_none() || !crate::devices::spec(&kind).is_some_and(|s| s.sidechain))
                        {
                            problems.push(format!("{name} can't listen to {}", to.as_deref().unwrap_or_default()));
                        } else if let Some(d) = set.device_mut(id) {
                            d.sidechain = from;
                        }
                    }
                    _ => {
                        crate::edit::remove_device(set, id);
                    }
                }
            }
            Call::Device(n, kind, here) => match id_of(set, n).or(master(n)) {
                Some(id) if crate::devices::spec(kind).is_some() => {
                    if let Some(id) = set.add_device(id, kind) {
                        made.insert(*here, id);
                    }
                }
                _ => problems.push(format!("{kind} can't be put on {n}")),
            },
            Call::Clear => crate::edit::clean_slate(set),
            Call::RemoveMarker(n) => {
                let were = set.markers.len();
                set.markers.retain(|m| m.name != *n);
                if set.markers.len() == were {
                    problems.push(format!("There's no part called {n}"));
                }
            }
            Call::Marker(n, b) => {
                // One that's there already is given the name: two in one place can't be told apart.
                set.markers.retain(|m| (m.beat - b).abs() > 1e-6);
                set.markers.push(Marker { beat: *b, name: n.clone() });
                set.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            }
            Call::Command(_) | Call::Play | Call::Stop => {}
            c => problems.extend(routing::apply(set, c, made).err()),
        }
    }
    problems
}

/// What a clip written as Wish came to.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub notes: Vec<Note>,
    /// Where in the code each of them is, beside `notes`.
    pub places: Vec<Option<Place>>,
    /// Whatever's wrong that didn't stop it.
    pub amiss: Vec<Trouble>,
}

/// A clip written as Wish: `code` is the body of a loop as long as the clip, `t` its cursor;
/// what it plays on `track` becomes the clip's notes. `round` picks which time round (each one
/// rolls its chances again).
pub fn write_clip(set: &Set, track: u64, code: &str, length: f64, round: u32) -> Result<Written, Trouble> {
    let mut w = runtime();
    w.follow();
    show(&mut w, Arc::new(set.clone()));
    let here = set.track(track).map(|t| t.name.clone()).unwrap_or_default();
    // By itself first, so that what's said of it is about what was written and no more. And then
    // what's put round it is on its first line, so that the lines are counted as they're seen.
    w.check(code, "clip")?;
    let before = format!("local here = {here:?} seq.loop(\"clip\", {{every = {length}}}, function(t) ");
    w.run(&format!("{before}{code}\nend)"), "clip")?;
    let _ = w.take_calls();
    w.seek(0.0);
    let from = round as f64 * length;
    if round > 0 {
        let _ = w.tick(0.0, from);
    }
    let events = w.tick(from, from + length);
    let mut amiss: Vec<Trouble> = troubles(w.take_log());
    if let Some(i) = amiss.iter().position(|t| t.within.is_some()) {
        return Err(Trouble { within: None, ..amiss.swap_remove(i) });
    }
    let source: Arc<str> = code.into();
    // (What's put before it isn't there to be seen.)
    let seen = |p: &Place| {
        let cut = if p.line == 0 { before.len() } else { 0 };
        let at = p.at.start.checked_sub(cut)?..p.at.end - cut;
        Some(Place { source: source.clone(), line: p.line, at })
    };
    let mut all = Written { amiss, ..Written::default() };
    for e in &events {
        if let Some(Played::Note { track: t, beat, key, velocity, length: len }) = resolve(set, e)
            && t == track
            && beat - from < length
        {
            all.notes.push(Note { key, start: beat - from, length: len, velocity, ..Default::default() });
            all.places.push(if let Event::Note { from: Some(p), .. } = e { seen(p) } else { None });
        }
    }
    Ok(all)
}

fn troubles(said: Vec<Said>) -> Vec<Trouble> {
    said.into_iter().filter_map(|s| if let Said::Trouble(t) = s { Some(t) } else { None }).collect()
}

/// What running a script would come to, without running it on the song.
#[derive(Clone, Debug, Default)]
pub struct LookedOver {
    pub amiss: Vec<Trouble>,
    /// It can be run over and over, as a number in it is turned: all it asks for is that things be set, and to the
    /// same each time.
    pub again: bool,
    /// What its loops would play.
    pub sounds: Vec<Sound>,
}

/// How far loops are followed when they're to be seen or made into clips, as they go on for ever: to the end of the
/// song, and for sixteen bars at the least.
pub fn reach(set: &Set) -> f64 {
    let clips = set.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start + c.length);
    // (A part that's only a marker so far has some room as well.)
    let parts = set.markers.iter().map(|m| m.beat + 32.0);
    let end = clips.chain(parts).chain([set.loop_end, 64.0]).fold(0.0, f64::max);
    let (_, bar, long) = crate::time::bar_of(set, end);
    if end - bar < 1e-6 { bar } else { bar + long }
}

/// Look a script over as it's written: on a copy of the song, for long enough to have been through what its loops
/// do now and then. `running` are the song's loops, which a script may stop without having started them.
pub fn look_over(set: &Set, source: &str, running: &[String]) -> LookedOver {
    /// For how long its loops are followed at the most.
    const LONG: Duration = Duration::from_millis(500);
    let mut w = runtime();
    let mut song = set.clone();
    show(&mut w, Arc::new(song.clone()));
    let ran = w.run(source, "script");
    let (calls, mut made) = (w.take_calls(), Made::new());
    let (mut again, mut sounds) = (ran.is_ok(), vec![]);
    if ran.is_ok() {
        apply(&mut song, &calls, &mut made);
        w.made(&newly_made(&calls, &made));
        let end = reach(&song);
        show(&mut w, Arc::new(song));
        w.seek(0.0);
        let began = std::time::Instant::now();
        let mut beat = 0.0;
        while beat < end && began.elapsed() < LONG {
            let to = (beat + 4.0).min(end);
            sounds.extend(w.tick(beat, to).into_iter().filter_map(Sound::of));
            beat = to;
        }
    }
    let mut amiss = troubles(w.take_log());
    amiss.extend(ran.err());
    let stops = |t: &Trouble| running.iter().any(|l| t.what == format!("There's no loop called {l} to stop"));
    amiss.retain(|t| !stops(t));
    if again && !calls.is_empty() {
        let _ = w.take_calls();
        again = calls.iter().all(only_sets) && w.run(source, "script").is_ok() && w.take_calls() == calls;
    }
    LookedOver { again: again && amiss.is_empty(), amiss, sounds }
}

/// Whether it's the same done twice as done once.
fn only_sets(c: &Call) -> bool {
    use Call as C;
    matches!(
        c,
        C::Tempo(..)
            | C::Swing(..)
            | C::Tuning(..)
            | C::Volume(..)
            | C::Pan(..)
            | C::Shift(..)
            | C::Mute(..)
            | C::Solo(..)
            | C::Instrument(..)
            | C::Patch(..)
            | C::Param(..)
            | C::Knob(..)
            | C::EffectOn(..)
            | C::Automate(..)
            | C::Send(..)
            | C::MotionKnob(..)
    )
}

/// Run a script against a set and write what its loops play from `from` to `to` into clips
/// (one per track, named "Wish"): a script frozen into the arrangement, and how a script
/// renders offline. Returns the log.
pub fn bake(set: &mut Set, source: &str, from: f64, to: f64) -> Result<Vec<Said>, Trouble> {
    let mut w = runtime();
    show(&mut w, Arc::new(set.clone()));
    w.run(source, "script")?;
    let mut log = w.take_log();
    let (calls, mut made) = (w.take_calls(), Made::new());
    log.extend(apply(set, &calls, &mut made).into_iter().map(Said::Words));
    w.made(&newly_made(&calls, &made));
    show(&mut w, Arc::new(set.clone()));
    w.seek(from);
    let events = w.tick(from, to);
    log.extend(w.take_log());
    let moved = |e: &wish::Event| matches!(e, wish::Event::Param { .. });
    if events.iter().any(moved) {
        let why = "What t:set and t:ramp do is only heard while a loop's playing. It isn't in the clips made of it. \
                   track:automate is for what's to stay in the song";
        log.push(Said::Words(why.into()));
    }
    let mut by_track: HashMap<u64, Vec<Note>> = HashMap::new();
    for e in &events {
        if let Some(Played::Note { track, beat, key, velocity, length }) = resolve(set, e)
            && beat < to
        {
            by_track.entry(track).or_default().push(Note {
                key,
                start: beat - from,
                length,
                velocity,
                ..Default::default()
            });
        }
    }
    for (track, notes) in by_track {
        if let Some(c) = set.add_clip(track, from, to - from) {
            let clip = set.clip_mut(c).unwrap();
            clip.name = "Wish".into();
            clip.notes = notes;
        }
    }
    Ok(log)
}

/// A clip of what loops have been seen to play on a track, from the start of the song.
pub fn clip_of(set: &mut Set, track: u64, sounds: &[Sound]) -> Option<u64> {
    let notes: Vec<Note> = sounds
        .iter()
        .filter(|s| player(set, &s.track).is_some_and(|t| t.id == track))
        .map(|s| s.note.clone())
        .collect();
    let last = notes.iter().map(|n| n.start).fold(0.0, f64::max);
    let (_, bar, long) = crate::time::bar_of(set, last + 1e-6);
    let end = reach(set).max(bar + long);
    let id = set.add_clip(track, 0.0, end)?;
    let c = set.clip_mut(id)?;
    (c.name, c.notes) = ("Wish".into(), notes);
    Some(id)
}

/// Have some clips be what a script played, and its loops leave their tracks alone from here on.
pub fn taken(set: &mut Set, clips: &[u64]) {
    for t in &mut set.tracks {
        for c in t.clips.iter_mut().filter(|c| clips.contains(&c.id)) {
            (c.from_wish, c.live, t.by_hand) = (true, false, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Notes go to a track that plays them, though something else has its name.
    #[test]
    fn notes_go_where_theyre_played() {
        let mut s = Set::default();
        s.add_track_of("Drums", Kind::Audio, Instrument::kit());
        let src = "seq.loop(\"d\", {every = 1}, function(t) t:play(\"Drums\", \"c1\") end)";
        let log = bake(&mut s, src, 0.0, 4.0).unwrap();
        assert!(s.tracks[0].clips.is_empty() && log.len() == 1 && log[0].to_string().contains("Drums"), "{log:?}");
        s.add_track_of("Drums", Kind::Instrument, Instrument::kit());
        assert!(bake(&mut s, src, 0.0, 4.0).unwrap().is_empty());
        assert!(s.tracks[0].clips.is_empty() && s.tracks[1].clips[0].notes.len() == 4);
    }

    #[test]
    fn what_isnt_done_is_said() {
        let said = |src: &str| {
            let log = bake(&mut Set::default(), src, 0.0, 8.0).unwrap();
            log.iter().map(|s| s.to_string()).collect::<Vec<_>>().join("\n")
        };
        assert!(
            said("host.add(\"A\", \"Bass · Deep sub\"):set(\"f1_cutof\", 300)").contains("no control called f1_cutof")
        );
        assert_eq!(said("host.add(\"A\", \"Bass · Deep sub\"):set(\"f1_type\", \"ladder\")"), "");
        let ramp = "host.add(\"A\", patch.load(\"Bass · Deep sub\"))\n\
                    seq.loop(\"a\", {every = 4}, function(t) t:play(\"A\", \"c2\"):ramp(\"A\", \"f1_cutoff\", 90, 900) end)";
        assert!(said(ramp).contains("t:ramp"), "{}", said(ramp));
    }

    #[test]
    fn a_script_builds_and_bakes_a_song() {
        let mut s = Set::default();
        let src = r#"
            seq.tempo(100)
            local bass = host.add("Bass", patch.load("Reese"))
            bass.volume = -6
            host.add("Drums", "Kit")
            host.track("Drums"):clip(0, 4, "c1 ~ d1 ~")
            seq.loop("bass", {every = 2}, function(t)
              t:play("Bass", "a1", {len = 0.5}):wait(1):play("Bass", "e2")
            end)
        "#;
        let log = bake(&mut s, src, 0.0, 8.0).unwrap();
        assert!(log.is_empty(), "{log:?}");
        assert_eq!(s.tempo, 100.0);
        assert_eq!(s.tracks.len(), 2);
        let bass = &s.tracks[0];
        assert!(matches!(&bass.instrument, Instrument::Prism { patch: Some(p), .. } if p == "Reese"));
        assert_eq!(bass.volume, -6.0);
        let wish = bass.clips.iter().find(|c| c.name == "Wish").unwrap();
        assert_eq!(wish.notes.len(), 8);
        assert_eq!(s.tracks[1].clips[0].notes.len(), 2);
        // And it plays
        let out = crate::audio::bounce(&s, &crate::pool::Pool { rate: 48000.0, ..Default::default() }, 48000.0, 0.5);
        assert!(out.iter().any(|x| x.abs() > 1e-3));
    }

    #[test]
    fn the_thread_feeds_the_player() {
        let mut s = Set::default();
        let t = s.add_track("Lead", Instrument::kit());
        let (mut p, mut h) = crate::audio::player(48000.0);
        let (ring_tx, ring_rx) = rtrb::RingBuffer::new(4096);
        h.send(crate::audio::Command::Script(ring_rx));
        let (i, d) = crate::audio::engines(&s, 48000.0);
        h.send(crate::audio::Command::Song {
            set: Arc::new(s.clone()),
            plan: Arc::new(crate::plan::plan(&s)),
            instruments: i,
            devices: d,
            values: vec![],
        });
        let script = spawn(Some(h.shared.clone()), Some(ring_tx), 48000.0);
        script.tx.send(ToScript::Set(Arc::new(s))).unwrap();
        script
            .tx
            .send(ToScript::Run(r#"seq.loop("k", {every = 1}, function(t) t:play("Lead", 36) end)"#.into()))
            .unwrap();
        std::thread::sleep(Duration::from_millis(50));
        h.send(crate::audio::Command::Play);
        let mut out = vec![0f32; 2 * 4800];
        let mut heard = 0.0f32;
        for _ in 0..20 {
            p.process(&mut out);
            heard = heard.max(out.iter().fold(0.0, |m, x| m.max(x.abs())));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(heard > 0.01, "the loop's kick plays: {heard}");
        let _ = t;
        // And the window's told what's being played, for the code to show.
        let lit = script.rx.try_iter().find_map(|m| if let FromScript::Lit(l) = m { Some(l) } else { None });
        let place = &lit.expect("it's been said")[0].place;
        assert_eq!((place.line, &place.source[place.at.clone()]), (0, "36"));
    }

    #[test]
    fn each_beat_is_asked_for_once() {
        let piece = |from, to, afresh| Piece { from, to, afresh };
        let mut a = Asked::default();
        a.stopped(0.0);
        let on = Some((0.0, 4.0));
        // Seen a little after it began, it's from where it did.
        assert_eq!(a.next(0.125, 0.5, 0.0625, on), [piece(0.0, 0.625, true)]);
        assert_eq!(a.next(0.25, 0.5, 0.0625, on), [piece(0.625, 0.75, false)]);
        assert_eq!(a.next(0.25, 0.5, 0.0625, on), []);
        // Held up for so long that it's past what was asked for: from here, and nothing that's gone.
        assert_eq!(a.next(3.25, 0.5, 0.0625, on), [piece(3.1875, 3.75, true)]);
        // Into the next time round, and then only what's new of that.
        assert_eq!(a.next(3.75, 0.5, 0.0625, on), [piece(3.75, 4.0, false), piece(0.0, 0.25, true)]);
        assert_eq!(a.next(3.875, 0.5, 0.0625, on), [piece(0.25, 0.375, false)]);
        assert_eq!(a.next(0.125, 0.5, 0.0625, on), [piece(0.375, 0.625, false)]);
        // Taken back by hand.
        assert_eq!(a.next(0.25, 0.5, 0.0625, None), [piece(0.625, 0.75, false)]);
        assert_eq!(a.next(0.0, 0.5, 0.0625, None), [piece(0.0, 0.5, true)]);
    }

    /// A loop plays its notes once each, on every time round the song's own.
    #[test]
    fn a_loop_goes_round_with_the_song() {
        let mut s = Set { tempo: 240.0, looping: true, loop_start: 0.0, loop_end: 2.0, ..Set::default() };
        s.add_track("Lead", Instrument::kit());
        let (mut p, mut h) = crate::audio::player(48000.0);
        let (to, from) = rtrb::RingBuffer::new(4096);
        h.send(crate::audio::Command::Script(from));
        let (instruments, devices) = crate::audio::engines(&s, 48000.0);
        let (set, plan) = (Arc::new(s.clone()), Arc::new(crate::plan::plan(&s)));
        h.send(crate::audio::Command::Song { set, plan, instruments, devices, values: vec![] });
        let script = spawn(Some(h.shared.clone()), Some(to), 48000.0);
        script.tx.send(ToScript::Set(Arc::new(s))).unwrap();
        let src = r#"seq.loop("k", {every = 1}, function(t) t:play("Lead", 37, {len = 0.05}) end)"#;
        script.tx.send(ToScript::Run(src.into())).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        h.send(crate::audio::Command::Play);
        // Two seconds of it, as fast as it's heard: four times round, two hits in each.
        let (began, mut all) = (std::time::Instant::now(), vec![]);
        for i in 0..400 {
            let mut out = vec![0f32; 2 * 240];
            p.process(&mut out);
            all.extend(out);
            std::thread::sleep(Duration::from_millis(5 * (i + 1)).saturating_sub(began.elapsed()));
        }
        let on = crate::edit::onsets(&all, 48000.0);
        assert!((7..=8).contains(&on.len()), "{on:?}");
        assert!(on.windows(2).all(|w| (w[1] - w[0] - 0.25).abs() < 0.03), "a hit every beat: {on:?}");
    }

    #[test]
    fn a_song_written_as_wish_builds_itself_again() {
        let mut s = Set::demo();
        s.markers.push(Marker { beat: 8.0, name: "Drop".into() });
        let parts = describe(&s);
        assert!(parts.len() >= 2, "{parts:?}");
        let src: String = parts.iter().map(|(_, b)| b.as_str()).collect::<Vec<_>>().join("\n");
        let mut back = Set { name: s.name.clone(), ..Set::default() };
        bake(&mut back, &src, 0.0, 0.0).unwrap();
        assert_eq!(back.tempo, s.tempo);
        assert_eq!(back.markers.len(), 1);
        for (a, b) in s.tracks.iter().zip(&back.tracks) {
            assert_eq!((&a.name, a.kind, a.instrument.label()), (&b.name, b.kind, b.instrument.label()));
            assert!((a.volume - b.volume).abs() < 1e-3);
            assert_eq!(a.clips.len(), b.clips.len(), "{}", a.name);
            for (x, y) in a.clips.iter().zip(&b.clips) {
                assert_eq!((x.start, x.length, x.notes.len()), (y.start, y.length, y.notes.len()));
                for (n, m) in x.notes.iter().zip(&y.notes) {
                    assert_eq!((n.key, n.start, n.length), (m.key, m.start, m.length));
                }
            }
        }
    }

    fn written(s: &Set) -> String {
        describe(s).into_iter().map(|(_, b)| b + "\n").collect()
    }

    fn run(s: &mut Set, src: &str) {
        let log = bake(s, src, 0.0, 0.0).unwrap_or_else(|t| panic!("{t}\n{src}"));
        assert!(log.is_empty(), "{log:?}\n{src}");
    }

    fn alike(a: &Set, b: &Set) {
        for (t, u) in a.all_tracks().zip(b.all_tracks()) {
            assert_eq!(t.devices.len(), u.devices.len(), "{}", t.name);
            for (d, e) in t.devices.iter().zip(&u.devices) {
                assert_eq!((&d.kind, d.on, d.part), (&e.kind, e.on, e.part));
                let to = |s: &Set, d: &Device| d.sidechain.and_then(|t| s.track(t)).map(|t| t.name.clone());
                assert_eq!(to(a, d), to(b, e));
                let spec = crate::devices::spec(&d.kind).unwrap();
                for (i, p) in spec.params.iter().enumerate().filter(|(_, p)| !p.hidden) {
                    let (x, y) = (p.to_norm(d.params[i]), p.to_norm(e.params[i]));
                    assert!((x - y).abs() < 1e-4, "{} {}: {x} {y}", d.kind, p.label);
                }
            }
        }
    }

    /// Every knob of every effect can be set, is read back as it was set, and is written in the Code view.
    #[test]
    fn a_script_turns_every_knob() {
        for (kind, spec) in crate::devices::all().iter().map(|s| (s.kind, s)) {
            let mut s = Set::default();
            let mut src = format!("host.add(\"T\", \"Kit\")\nlocal fx = host.track(\"T\"):device({kind:?})\n");
            let shown = spec.params.iter().zip(spec.knob_names());
            for (i, (p, name)) in shown.enumerate() {
                assert_eq!(name.is_none(), p.hidden, "{kind} {}", p.label);
                let Some(name) = name else { continue };
                assert!(name.starts_with(|c: char| c.is_ascii_lowercase()), "{kind}: {name}");
                let v = p.from_norm([0.3, 0.8, 0.55][i % 3]);
                let said = p.said(v);
                src += &match p.choices.get(said as usize) {
                    Some(c) => format!("fx.{name} = {c:?} assert(fx.{name} == {c:?})\n"),
                    None => format!("fx.{name} = {said} assert(fx.{name} == {said}, {name:?} .. fx.{name})\n"),
                };
            }
            run(&mut s, &src);
            for (i, p) in spec.params.iter().enumerate().filter(|(_, p)| !p.hidden) {
                let want = p.to_norm(p.from_norm([0.3, 0.8, 0.55][i % 3]));
                let got = p.to_norm(s.tracks[0].devices[0].params[i]);
                assert!((want - got).abs() < 1e-4, "{kind} {}: {want} {got}", p.label);
            }
            let mut back = Set::default();
            run(&mut back, &written(&s));
            alike(&s, &back);
        }
    }

    #[test]
    fn a_songs_effects_are_all_written() {
        let mut s = Set::demo();
        let src = r#"
            local bass, drums = host.track("Bass"), host.track("Drums")
            bass:device("split").split_into = "Lows and highs"
            local echo = bass:device("delay")
            echo.part = 2
            echo.feedback = 0.6
            bass:device("compressor").listens_to = "Drums"
            bass:device("chorus"):device("reverb").on = false
            local eq = host.track("Master"):device("eq4")
            eq.band_2_gain = -4.5
            host.track("Master").volume = -2
            host.add("Room", "Return"):device("reverb").decay = 3
            host.add("effect", "Kit"):device("limiter").gain = 6
            bass.solo = true
        "#;
        run(&mut s, src);
        let bass = s.tracks.iter().find(|t| t.name == "Bass").unwrap();
        assert!(bass.devices.iter().any(|d| d.part == Some(1)) && bass.devices.iter().any(|d| d.sidechain.is_some()));
        let src = written(&s);
        let mut back = Set::default();
        run(&mut back, &src);
        alike(&s, &back);
        assert_eq!(back.master.volume, -2.0);
        assert!(back.tracks.iter().any(|t| t.name == "Bass" && t.solo));
        // And what can't be is said, in a comment.
        assert!(!src.contains("This isn't all"), "{src}");
        s.tracks[0].clips[0].groove = Some("Shuffle".into());
        let src = written(&s);
        assert!(src.contains(&format!("--   {}: the feel of its clips", s.tracks[0].name)), "{src}");
    }

    #[test]
    fn a_clip_goes_up_an_octave_and_nothing_else_changes() {
        let mut s = Set::demo();
        let t = s.tracks.iter().position(|t| t.name == "Bass").unwrap();
        let n = &mut s.tracks[t].clips[0].notes[0];
        n.chance = 0.4;
        n.flam = true;
        let bend = vec![crate::model::Point { beat: 0.0, value: 1.0, bend: 0.0 }];
        n.touch = Some(Arc::new(Touch { bend, ..Touch::default() }));
        let name = s.tracks[t].clips[0].name.clone();
        let mut want = s.clone();
        want.tracks[t].clips[0].notes.iter_mut().for_each(|n| n.key += 12);
        let src = format!(
            "local c = host.track('Bass'):find({name:?}) local notes = c.notes
            for i, n in ipairs(notes) do n.key = n.key + 12 end c.notes = notes"
        );
        run(&mut s, &src);
        assert_eq!(s, want);
        // Put back as it was read, it's as it was.
        run(&mut s, &format!("local c = host.track('Bass'):find({name:?}) c.notes = c.notes"));
        assert_eq!(s, want);
    }

    #[test]
    fn clips_and_tracks_are_moved_named_and_taken_out() {
        let mut s = Set::demo();
        let src = r#"
            local bass = host.track("Bass")
            bass:clip(32, 4, "c2 e2", "New")
            local new = bass:find("New")
            new.start = 40
            new.mute = true
            new.name = "Later"
            bass.name = "Low"
            for i, c in ipairs(bass:clips()) do if c.name ~= "Later" then c:remove() end end
            host.track("Pad"):remove()
        "#;
        run(&mut s, src);
        let low = s.tracks.iter().find(|t| t.name == "Low").unwrap();
        let [c] = low.clips.as_slice() else { panic!("{:?}", low.clips) };
        assert_eq!((c.name.as_str(), c.start, c.mute, c.notes.len()), ("Later", 40.0, true, 2));
        assert!(!s.tracks.iter().any(|t| t.name == "Pad"));
    }

    /// What a script's made, it can go on changing once the song has it.
    #[test]
    fn what_a_script_made_stays_its_own() {
        let (mut s, mut made) = (Set::demo(), Made::new());
        let script = spawn(None, None, 48000.0);
        let calls = || loop {
            if let FromScript::Calls(_, c) = script.rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                return c;
            }
        };
        let tell = |m| script.tx.send(m).unwrap();
        tell(ToScript::Set(Arc::new(s.clone())));
        tell(ToScript::Run("lim = host.track('Bass'):device('limiter') lim.gain = 3".into()));
        let first = calls();
        assert!(apply(&mut s, &first, &mut made).is_empty());
        tell(ToScript::Set(Arc::new(s.clone())));
        tell(ToScript::Made(newly_made(&first, &made)));
        tell(ToScript::Eval("assert(lim.gain == 3) lim.gain = 5".into()));
        assert!(apply(&mut s, &calls(), &mut made).is_empty());
        let limiter = s.tracks.iter().find(|t| t.name == "Bass").unwrap().devices.last().unwrap();
        assert_eq!((limiter.kind.as_str(), limiter.params[0]), ("limiter", 5.0));
    }

    /// A big song is told to a script at every change, so that's not to take long.
    #[test]
    fn a_big_song_is_told_quickly() {
        let mut s = Set::default();
        for i in 0..100 {
            let t = s.add_track(&format!("T{i}"), Instrument::kit());
            for k in 0..50 {
                let c = s.add_clip(t, k as f64 * 4.0, 4.0).unwrap();
                s.clip_mut(c).unwrap().notes =
                    (0..64).map(|n| Note { start: n as f64 / 16.0, ..Default::default() }).collect();
            }
        }
        let (mut w, s) = (runtime(), Arc::new(s));
        let began = std::time::Instant::now();
        (0..20).for_each(|_| show(&mut w, s.clone()));
        let each = began.elapsed() / 20;
        assert!(each < Duration::from_millis(5), "{each:?}");
        w.run("assert(#host.track('T99'):clips() == 50)", "x").unwrap();
    }

    #[test]
    fn the_help_lessons_run() {
        for (name, _, code) in crate::ui::help::LESSONS {
            let mut s = Set::demo();
            let before: usize = s.tracks.iter().map(|t| t.clips.len()).sum();
            let log = bake(&mut s, code, 0.0, 8.0).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!log.iter().any(|l| matches!(l, Said::Trouble(_))), "{name}: {log:?}");
            let _ = before;
        }
    }
}
