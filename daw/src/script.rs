// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish in the DAW. A script thread owns a Wish runtime: it runs the set's script, follows the
//! playhead, and a window ahead of it asks the loops what they play, sending those notes and
//! parameter moves to the player (which plays them to the frame, like clips). What scripts ask
//! of the set (tracks, clips, the tempo) comes back to the UI thread as calls, made into edits
//! by [`apply`]. The same pieces render a script offline ([`bake`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use rtrb::Producer;
use wish::{Call, Event, ParamInfo, Runtime, TrackInfo};

use crate::audio::Shared;
use crate::model::{Instrument, Kind, Marker, Note, Set};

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
    Log(Vec<String>),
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
    w
}

pub fn tracks(set: &Set) -> Vec<TrackInfo> {
    set.tracks
        .iter()
        .map(|t| TrackInfo {
            name: t.name.clone(),
            kind: format!("{:?}", t.kind).to_lowercase(),
            instrument: t.instrument.label(),
            volume: t.volume,
            pan: t.pan,
            mute: t.mute,
            solo: t.solo,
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
            let mut horizon: Option<f64> = None;
            let mut last = 0.0f64;
            let lookahead = 0.12; // seconds
            let _ = rate;
            loop {
                // What the UI says.
                loop {
                    match from_ui.try_recv() {
                        Ok(ToScript::Run(src)) => {
                            w.set_tracks(tracks(&set));
                            match w.run(&src, "script") {
                                Ok(()) => {
                                    let _ =
                                        to_ui.send(FromScript::Log(vec![format!("ran · {} loops", w.loops().len())]));
                                }
                                Err(e) => {
                                    let _ = to_ui.send(FromScript::Log(vec![e]));
                                }
                            }
                            let _ = to_ui.send(FromScript::Loops(w.loops()));
                        }
                        Ok(ToScript::Eval(line)) => {
                            w.set_tracks(tracks(&set));
                            let r = w.eval(&line).unwrap_or_else(|e| e);
                            let _ = to_ui.send(FromScript::Log(vec![format!("> {line}"), r]));
                            let _ = to_ui.send(FromScript::Loops(w.loops()));
                        }
                        Ok(ToScript::Stop) => {
                            w.stop();
                            horizon = None;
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
                        horizon = None;
                    } else {
                        if beat < last - 1e-3 || horizon.is_none() {
                            // A jump (or a start): begin here.
                            w.seek(beat);
                            horizon = Some(beat);
                        }
                        last = beat;
                        let ahead = lookahead * crate::time::tempo_at(&set, beat) / 60.0;
                        let mut from = horizon.unwrap();
                        let to = beat + ahead;
                        // Inside a loop, the window wraps round it.
                        let looping = set.looping && set.loop_end > set.loop_start && !set.punch;
                        let mut pieces = vec![];
                        if looping && from < set.loop_end && to >= set.loop_end {
                            pieces.push((from, set.loop_end));
                            pieces.push((set.loop_start, set.loop_start + (to - set.loop_end)));
                            from = set.loop_start + (to - set.loop_end);
                            horizon = Some(from);
                        } else if to > from {
                            pieces.push((from, to));
                            horizon = Some(to);
                        }
                        for (i, (a, b)) in pieces.iter().enumerate() {
                            if i > 0 {
                                w.seek(*a);
                            }
                            for e in w.tick(*a, *b) {
                                if let Some(p) = resolve(&set, &e) {
                                    let _ = out.push(p);
                                }
                            }
                        }
                        if looping && pieces.len() > 1 {
                            last = set.loop_start;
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

/// A note's name as Wish writes it (c3 is 60).
pub fn note_name(k: u8) -> String {
    const N: [&str; 12] = ["c", "c#", "d", "d#", "e", "f", "f#", "g", "g#", "a", "a#", "b"];
    format!("{}{}", N[k as usize % 12], k as i32 / 12 - 2)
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
    for c in calls {
        match c {
            Call::Tempo(b) => set.tempo = b.clamp(20.0, 400.0),
            Call::Volume(n, v) | Call::Pan(n, v) => match id_of(set, n) {
                Some(id) => {
                    let t = set.track_mut(id).unwrap();
                    if matches!(c, Call::Volume(..)) {
                        t.volume = v.clamp(-70.0, 6.0)
                    } else {
                        t.pan = v.clamp(-1.0, 1.0)
                    }
                }
                None => problems.push(format!("no track {n}")),
            },
            Call::Mute(n, v) | Call::Solo(n, v) => match id_of(set, n) {
                Some(id) => {
                    let t = set.track_mut(id).unwrap();
                    if matches!(c, Call::Mute(..)) { t.mute = *v } else { t.solo = *v }
                }
                None => problems.push(format!("no track {n}")),
            },
            Call::Instrument(n, label) => match (id_of(set, n), crate::ui::instrument_from(label)) {
                (Some(id), Some(inst)) => {
                    let t = set.track_mut(id).unwrap();
                    t.instrument = inst;
                    t.mine = label.strip_prefix(crate::mine::MINE).map(Into::into);
                }
                _ => problems.push(format!("can't set {n} to {label}")),
            },
            Call::Patch(n, base, values) => match id_of(set, n) {
                Some(id) => {
                    let t = set.track_mut(id).unwrap();
                    t.instrument = Instrument::Prism { patch: base.clone(), values: values.clone(), drawn: None };
                    t.mine = None;
                }
                None => problems.push(format!("no track {n}")),
            },
            Call::Param(n, pid, v) => match id_of(set, n) {
                Some(id) => set.track_mut(id).unwrap().instrument.set_value(pid, *v),
                None => problems.push(format!("no track {n}")),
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
                None => problems.push(format!("no track called {n} that plays notes")),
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
            Call::Device(n, kind) => {
                let id = if n == "Master" { Some(crate::model::MASTER) } else { id_of(set, n) };
                match id {
                    Some(id) if crate::devices::spec(kind).is_some() => {
                        set.add_device(id, kind);
                    }
                    _ => problems.push(format!("can't put {kind} on {n}")),
                }
            }
            Call::Marker(n, b) => {
                set.markers.push(Marker { beat: *b, name: n.clone() });
                set.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            }
            Call::Command(_) | Call::Play | Call::Stop => {}
        }
    }
    problems
}

/// Run a script against a set and write what its loops play from `from` to `to` into clips
/// (one per track, named "Wish"): a script frozen into the arrangement, and how a script
/// renders offline. Returns the log.
/// A clip written as Wish: `code` is the body of a loop as long as the clip, `t` its cursor;
/// what it plays on `track` becomes the clip's notes. `round` picks which time round (each one
/// rolls its chances again).
pub fn clip_notes(set: &Set, track: u64, code: &str, length: f64, round: u32) -> Result<Vec<Note>, String> {
    let mut w = runtime();
    w.set_tracks(tracks(set));
    let here = set.track(track).map(|t| t.name.clone()).unwrap_or_default();
    let src = format!("local here = {here:?}\nseq.loop(\"__clip\", {{every = {length}}}, function(t)\n{code}\nend)");
    w.run(&src, "clip")?;
    let _ = w.take_calls();
    w.seek(0.0);
    let from = round as f64 * length;
    if round > 0 {
        let _ = w.tick(0.0, from);
    }
    let events = w.tick(from, from + length);
    if let Some(e) = w.take_log().into_iter().next() {
        return Err(e);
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
    Ok(notes)
}

pub fn bake(set: &mut Set, source: &str, from: f64, to: f64) -> Result<Vec<String>, String> {
    let mut w = runtime();
    w.set_tracks(tracks(set));
    w.run(source, "script")?;
    let mut log = apply(set, &w.take_calls());
    w.set_tracks(tracks(set));
    w.seek(from);
    let events = w.tick(from, to);
    log.extend(w.take_log());
    for e in &events {
        if let Event::Note { track, .. } = e
            && player(set, track).is_none()
        {
            let said = format!("no track called {track} that plays notes");
            if !log.contains(&said) {
                log.push(said);
            }
        }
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
        assert!(s.tracks[0].clips.is_empty() && log.len() == 1 && log[0].contains("Drums"), "{log:?}");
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
            assert!(!log.iter().any(|l| l.contains("error") || l.contains("attempt")), "{name}: {log:?}");
            let _ = before;
        }
    }
}
