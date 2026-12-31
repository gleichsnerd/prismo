// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish in the DAW. A script thread owns a Wish runtime: it runs the set's script, follows the
//! playhead, and a window ahead of it asks the loops what they play, sending those notes and
//! parameter moves to the player (which plays them to the frame, like clips). What scripts ask
//! of the set (tracks, clips, the tempo) comes back to the UI thread as calls, made into edits
//! by [`apply`]. The same pieces render a script offline ([`bake`]).

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rtrb::Producer;
use wish::{Call, Event, Names, ParamInfo, Runtime, Said, TrackInfo, Trouble};

use crate::audio::Shared;
use crate::model::{Instrument, Kind, MOST_SHIFT, Marker, Note, Set};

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

pub enum ToScript {
    Run(String),
    Eval(String),
    Stop,
    Set(Arc<Set>),
    /// A message from a MIDI controller, for the script's handlers.
    Midi([u8; 3]),
}

pub enum FromScript {
    Calls(Vec<Call>),
    Log(Vec<Said>),
    Loops(Vec<String>),
}

/// The UI's end of the script thread.
pub struct Script {
    pub tx: Sender<ToScript>,
    pub rx: Receiver<FromScript>,
}

/// A runtime told about Prism's parameters and the factory patches.
pub fn runtime() -> Runtime {
    let mut w = Runtime::new();
    let params = crate::params::prism()
        .iter()
        .map(|p| ParamInfo { id: p.id.clone(), min: p.min, max: p.max, def: p.def, choices: p.choices.clone() })
        .collect();
    let mut factory = HashMap::new();
    for (name, json) in crate::instrument::PRISM_PATCHES {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(json)
            && let Some(values) = v.get("values").and_then(|x| x.as_object())
        {
            factory.insert(
                name.to_string(),
                values.iter().filter_map(|(k, x)| x.as_f64().map(|f| (k.clone(), f as f32))).collect(),
            );
        }
    }
    w.set_patches(params, factory);
    w.set_names(Names {
        instrument: Some(is_a_sound),
        instruments: Some(crate::ui::choices),
        device: Some(|kind| crate::devices::spec(kind).is_some()),
        devices: crate::devices::all().iter().map(|d| d.kind.to_string()).collect(),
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

pub fn tracks(set: &Set) -> Vec<TrackInfo> {
    set.tracks
        .iter()
        .chain([&set.master])
        .map(|t| TrackInfo {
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
fn player<'a>(set: &'a Set, name: &str) -> Option<&'a crate::model::Track> {
    set.tracks.iter().find(|t| t.name == name && t.kind == Kind::Instrument)
}

/// What a loop's event is, for the player (names to ids, parameter ids to indices).
fn resolve(set: &Set, e: &Event) -> Option<Played> {
    let find = |name: &str| set.tracks.iter().find(|t| t.name == name);
    match e {
        Event::Note { track, beat, key, velocity, length } => Some(Played::Note {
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
pub fn spawn(shared: Option<Arc<Shared>>, mut out: Option<Producer<Played>>, rate: f64) -> Script {
    let (tx, from_ui) = channel::<ToScript>();
    let (to_ui, rx) = channel::<FromScript>();
    std::thread::Builder::new()
        .name("wish".into())
        .spawn(move || {
            let mut w = runtime();
            let mut set = Arc::new(Set::default());
            let mut asked = Asked::default();
            let lookahead = 0.12; // seconds
            let _ = rate;
            loop {
                // What the UI says.
                loop {
                    match from_ui.try_recv() {
                        Ok(ToScript::Run(src)) => {
                            w.set_tracks(tracks(&set));
                            let _ = to_ui.send(FromScript::Log(vec![ran(&mut w, &src)]));
                            let _ = to_ui.send(FromScript::Loops(w.loops()));
                        }
                        Ok(ToScript::Eval(line)) => {
                            w.set_tracks(tracks(&set));
                            let _ = to_ui.send(FromScript::Log(typed(&mut w, &line)));
                            let _ = to_ui.send(FromScript::Loops(w.loops()));
                        }
                        Ok(ToScript::Stop) => {
                            w.stop();
                            let _ = to_ui.send(FromScript::Loops(vec![]));
                        }
                        Ok(ToScript::Midi(m)) => w.midi(m),
                        Ok(ToScript::Set(s)) => {
                            set = s;
                            w.set_tracks(tracks(&set));
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                    }
                }
                // A window ahead of the playhead.
                if let (Some(sh), Some(out)) = (&shared, &mut out) {
                    let beat = sh.beat();
                    if !sh.playing() {
                        asked.stopped(beat);
                    } else {
                        let per_second = crate::time::tempo_at(&set, beat) / 60.0;
                        let round = (set.looping && set.loop_end > set.loop_start && !set.punch)
                            .then_some((set.loop_start, set.loop_end));
                        for piece in asked.next(beat, lookahead * per_second, 0.03 * per_second, round) {
                            if piece.afresh {
                                w.seek(piece.from);
                            }
                            for e in w.tick(piece.from, piece.to) {
                                if let Some(p) = resolve(&set, &e) {
                                    let _ = out.push(p);
                                }
                            }
                        }
                    }
                }
                let calls = w.take_calls();
                if !calls.is_empty() {
                    let _ = to_ui.send(FromScript::Calls(calls));
                }
                let log = w.take_log();
                if !log.is_empty() {
                    let _ = to_ui.send(FromScript::Log(log));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
        .expect("the script thread starts");
    Script { tx, rx }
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
    let q = |s: &str| format!("{s:?}");
    let num = |x: f64| {
        let s = format!("{x:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    // The set
    let mut head =
        format!("-- {} · {:.0} BPM · {}/4\nseq.tempo({})\n", set.name, set.tempo, set.beats_per_bar, num(set.tempo));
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
        if t.kind == Kind::Instrument && !matches!(t.instrument, Instrument::Plugin { .. }) {
            for (id, v) in t.instrument.values() {
                head.push_str(&format!("{}:set({}, {})\n", ident(&t.name), q(id), num(*v as f64)));
            }
        }
        for d in &t.devices {
            head.push_str(&format!("{}:device({})\n", ident(&t.name), q(&d.kind)));
        }
    }
    for m in &set.markers {
        head.push_str(&format!("host.marker({}, {})\n", q(&m.name), num(m.beat)));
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
                            "{{{}, {}, {}, {}}}",
                            q(&note_name(n.key)),
                            num(n.start),
                            num(n.length),
                            num(n.velocity as f64)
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
            }
        }
        if !body.is_empty() {
            let (bar, _, _) = crate::time::position(set, *from);
            parts.push((format!("{name} · bar {bar}"), body));
        }
    }
    parts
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

/// Make a script's calls into changes to the set. Returns what it couldn't do.
pub fn apply(set: &mut Set, calls: &[Call]) -> Vec<String> {
    let mut problems = Vec::new();
    let id_of = |set: &Set, name: &str| set.tracks.iter().find(|t| t.name == name).map(|t| t.id);
    let master = |n: &str| (n == "Master").then_some(crate::model::MASTER);
    for c in calls {
        match c {
            Call::Tempo(b) => set.tempo = b.clamp(20.0, 400.0),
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
                    t.instrument = Instrument::prism(base.as_deref());
                    *t.instrument.values_mut() = values.clone();
                    t.mine = None;
                }
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::Param(n, pid, v) => match id_of(set, n) {
                Some(id) => set.track_mut(id).unwrap().instrument.set_value(pid, *v),
                None => problems.push(format!("There's no track called {n}")),
            },
            Call::Clip(n, start, length, notes, name) => match player(set, n).map(|t| t.id) {
                Some(id) => {
                    if let Some(c) = set.add_clip(id, *start, length.max(0.25)) {
                        let clip = set.clip_mut(c).unwrap();
                        if !name.is_empty() {
                            clip.name = name.clone();
                        }
                        clip.notes = notes
                            .iter()
                            .map(|(k, s, l, v)| Note {
                                key: *k,
                                start: *s,
                                length: *l,
                                velocity: *v,
                                ..Default::default()
                            })
                            .collect();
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
            Call::Device(n, kind) => match id_of(set, n).or(master(n)) {
                Some(id) if crate::devices::spec(kind).is_some() => {
                    set.add_device(id, kind);
                }
                _ => problems.push(format!("{kind} can't be put on {n}")),
            },
            Call::Marker(n, b) => {
                set.markers.push(Marker { beat: *b, name: n.clone() });
                set.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            }
            Call::Command(_) | Call::Play | Call::Stop => {}
        }
    }
    problems
}

/// A clip written as Wish: `code` is the body of a loop as long as the clip, `t` its cursor;
/// what it plays on `track` becomes the clip's notes. `round` picks which time round (each one
/// rolls its chances again). With the notes, whatever's amiss that didn't stop them.
pub fn clip_notes(
    set: &Set,
    track: u64,
    code: &str,
    length: f64,
    round: u32,
) -> Result<(Vec<Note>, Option<Trouble>), Trouble> {
    let mut w = runtime();
    w.set_tracks(tracks(set));
    let here = set.track(track).map(|t| t.name.clone()).unwrap_or_default();
    // By itself first, so that what's said of it is about what was written and no more. And then
    // what's put round it is on its first line, so that the lines are counted as they're seen.
    w.check(code, "clip")?;
    let src = format!("local here = {here:?} seq.loop(\"clip\", {{every = {length}}}, function(t) {code}\nend)");
    w.run(&src, "clip")?;
    let _ = w.take_calls();
    w.seek(0.0);
    let from = round as f64 * length;
    if round > 0 {
        let _ = w.tick(0.0, from);
    }
    let events = w.tick(from, from + length);
    let said = w.take_log().into_iter().find_map(|s| if let Said::Trouble(t) = s { Some(t) } else { None });
    if said.as_ref().is_some_and(|t| t.within.is_some()) {
        return Err(said.map(|t| Trouble { within: None, ..t }).unwrap_or_default());
    }
    let mut notes = vec![];
    for e in &events {
        if let Some(Played::Note { track: t, beat, key, velocity, length: len }) = resolve(set, e)
            && t == track
            && beat - from < length
        {
            notes.push(Note { key, start: beat - from, length: len, velocity, ..Default::default() });
        }
    }
    Ok((notes, said))
}

/// Run a script against a set and write what its loops play from `from` to `to` into clips
/// (one per track, named "Wish"): a script frozen into the arrangement, and how a script
/// renders offline. Returns the log.
pub fn bake(set: &mut Set, source: &str, from: f64, to: f64) -> Result<Vec<Said>, Trouble> {
    let mut w = runtime();
    w.set_tracks(tracks(set));
    w.run(source, "script")?;
    let mut log = w.take_log();
    log.extend(apply(set, &w.take_calls()).into_iter().map(Said::Words));
    w.set_tracks(tracks(set));
    w.seek(from);
    let events = w.tick(from, to);
    log.extend(w.take_log());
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
