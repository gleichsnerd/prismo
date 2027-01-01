// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a song used to be, kept in its own file after the song itself: each save as a version, and the steps there are
//! to undo and redo. It's in `docs/set-format.md`, under "What came before".
//!
//! Only the last save is there whole, and packed. All else is how it differs from the one after it, a line each, and
//! so the song above can be changed by something that knows nothing of this, and what came before still be read.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};

use super::history::{Step, from_file};
use super::patch::{apply, between};
use super::{Instrument, Set, Track};

/// Its name in the file.
const KEY: &str = "history";
/// The longest a song is once it's unpacked, in bytes.
const LONGEST: u64 = 1 << 30;

/// A song as JSON, read already or not.
pub(super) enum Json {
    Zipped(Arc<str>),
    Open(Value),
    Song(Box<Set>),
}

impl Json {
    pub fn open(&self) -> Option<Value> {
        match self {
            Json::Zipped(z) => unzip(z),
            Json::Open(v) => Some(v.clone()),
            Json::Song(s) => Some(plain(s)),
        }
    }
}

fn zip(v: &Value) -> Arc<str> {
    let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
    let _ = z.write_all(v.to_string().as_bytes());
    STANDARD.encode(z.finish().unwrap_or_default()).into()
}

fn unzip(z: &str) -> Option<Value> {
    let bytes = STANDARD.decode(z).ok()?;
    let mut text = String::new();
    flate2::read::ZlibDecoder::new(&bytes[..]).take(LONGEST).read_to_string(&mut text).ok()?;
    serde_json::from_str(&text).ok()
}

/// A song as its file says it. (It goes by way of text, which is how numbers come to be written as they are.)
pub(super) fn plain(set: &Set) -> Value {
    let mut sure = set.clone();
    crate::mend::mend(&mut sure);
    read_back(&sure)
}

fn read_back(set: &Set) -> Value {
    serde_json::to_string(set).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// What makes `from` into `to`, without going through the tracks that are the same in both.
pub(super) fn between_songs(from: &Set, to: &Set) -> Value {
    let (mut a, mut b) = (from.clone(), to.clone());
    crate::mend::mend(&mut a);
    crate::mend::mend(&mut b);
    fn bare(t: &mut Track) {
        t.clips.clear();
        t.slots.clear();
        t.automation.clear();
        t.devices.clear();
        t.instrument = Instrument::kit();
    }
    let at: std::collections::HashMap<u64, usize> = b.tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    for x in &mut a.tracks {
        if let Some(y) = at.get(&x.id).map(|i| &mut b.tracks[*i]).filter(|y| **y == *x) {
            bare(x);
            bare(y);
        }
    }
    between(&read_back(&a), &read_back(&b))
}

/// A step as it's written.
pub struct Line {
    pub(super) did: String,
    pub(super) to: String,
    pub(super) patch: Arc<str>,
}

impl Line {
    fn written(&self) -> String {
        format!(r#"{{"did":{},"to":{},"patch":{}}}"#, json!(self.did), json!(self.to), self.patch)
    }
}

/// A save, as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// Seconds since 1970
    pub when: u64,
    /// What it's been called, if it has.
    pub name: String,
    /// It was an agent that saved it.
    pub agent: bool,
    /// What makes it of the one after it.
    patch: Arc<str>,
}

/// Every save there's been, the oldest first. The last is how the song was last saved.
#[derive(Clone, Default)]
pub struct Versions {
    list: Vec<Version>,
    last: Option<Arc<str>>,
}

impl Versions {
    pub fn list(&self) -> &[Version] {
        &self.list
    }

    /// The song's being saved. If it's as it was last time, that's the same version.
    pub fn add(&mut self, song: &Set, when: u64, agent: bool) {
        let now = plain(song);
        if let (Some(was), Some(last)) = (self.last.as_ref().and_then(|z| unzip(z)), self.list.last_mut()) {
            if was == now {
                return;
            }
            last.patch = between(&now, &was).to_string().into();
        } else {
            self.list.clear();
        }
        self.last = Some(zip(&now));
        self.list.push(Version { when, name: String::new(), agent, patch: "null".into() });
    }

    /// How many have no name, but for the last, and about how many bytes those take.
    pub fn bare(&self) -> (usize, usize) {
        let before = self.list.split_last().map_or(&[][..], |x| x.1);
        before.iter().filter(|v| v.name.is_empty()).fold((0, 0), |(n, all), v| (n + 1, all + v.patch.len()))
    }

    /// About how many bytes they all take.
    pub fn size(&self) -> usize {
        self.last.as_ref().map_or(0, |z| z.len())
            + self.list.iter().map(|v| v.name.len() + v.patch.len()).sum::<usize>()
    }

    /// Let go of those without names, but for the last. Nothing's done if one can't be read.
    pub fn compress(&mut self) -> Option<()> {
        let mut v = unzip(self.last.as_ref()?)?;
        let (last, before) = self.list.split_last()?;
        let (mut after, mut kept) = (v.clone(), vec![last.clone()]);
        for x in before.iter().rev() {
            apply(&mut v, &serde_json::from_str(&x.patch).ok()?)?;
            if !x.name.is_empty() {
                kept.push(Version { patch: between(&after, &v).to_string().into(), ..x.clone() });
                after.clone_from(&v);
            }
        }
        kept.reverse();
        self.list = kept;
        Some(())
    }

    fn json(&self, i: usize) -> Option<Value> {
        let mut v = unzip(self.last.as_ref()?)?;
        for x in self.list.get(i..)?.iter().rev() {
            apply(&mut v, &serde_json::from_str(&x.patch).ok()?)?;
        }
        Some(v)
    }

    /// The song as it was then.
    pub fn song(&self, i: usize) -> Option<Set> {
        Set::from_value(&self.json(i)?).ok()
    }

    /// Call one something: whether that's new.
    pub fn name(&mut self, i: usize, name: &str) -> bool {
        let Some(v) = self.list.get_mut(i).filter(|v| v.name != name.trim()) else { return false };
        v.name = name.trim().into();
        true
    }
}

/// What came before, as it's written. What's different is left as it is until it's wanted: there can be a lot of it.
#[derive(Deserialize)]
struct Written<'a> {
    saved: String,
    #[serde(borrow)]
    versions: Vec<WrittenVersion<'a>>,
    #[serde(borrow, default)]
    undo: Vec<WrittenStep<'a>>,
    #[serde(borrow, default)]
    redo: Vec<WrittenStep<'a>>,
}

#[derive(Deserialize)]
struct WrittenVersion<'a> {
    when: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    by: String,
    #[serde(borrow)]
    patch: &'a RawValue,
}

#[derive(Deserialize)]
struct WrittenStep<'a> {
    #[serde(default)]
    did: String,
    #[serde(default)]
    to: String,
    #[serde(borrow)]
    patch: &'a RawValue,
}

/// What came before a song, from its file.
#[derive(Default)]
pub struct Past {
    pub versions: Versions,
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
}

/// What's in a song's file: the song, and what came before it, which isn't read.
fn halves(text: &str) -> Result<(Value, Option<&RawValue>), String> {
    let mut all: BTreeMap<String, &RawValue> = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let before = all.remove(KEY);
    let song: Result<_, String> =
        all.into_iter().map(|(k, v)| Ok((k, serde_json::from_str(v.get()).map_err(|e| e.to_string())?))).collect();
    Ok((Value::Object(song?), before))
}

/// The song in a file, and nothing of what came before.
pub(super) fn only_song(text: &str) -> Result<Value, String> {
    Ok(halves(text)?.0)
}

/// A song from its file, and what came before it. If that can't be read there's none of it, and the song's still there.
pub fn open(text: &str) -> Result<(Set, Past), String> {
    let (v, before) = halves(text)?;
    let song = Set::from_value(&v)?;
    let past = before.and_then(|b| read(b.get(), &v, &song)).unwrap_or_default();
    Ok((song, past))
}

fn read(before: &str, v: &Value, song: &Set) -> Option<Past> {
    let before: Written = serde_json::from_str(before).ok()?;
    let z: Arc<str> = before.saved.into();
    let was = unzip(&z)?;
    let version =
        |v: WrittenVersion| Version { when: v.when, name: v.name, agent: v.by == "agent", patch: v.patch.get().into() };
    let list: Vec<Version> = before.versions.into_iter().map(version).collect();
    if list.is_empty() {
        return None;
    }
    let lines = |l: Vec<WrittenStep>| -> Vec<Line> {
        l.into_iter().map(|s| Line { did: s.did, to: s.to, patch: s.patch.get().into() }).collect()
    };
    let (mut undo, mut redo) = (lines(before.undo), lines(before.redo));
    // Changed since by something else, a handheld or by hand: that's a step too, and there's nothing to redo.
    if was != *v && Set::from_value(&was).ok()? != *song {
        undo.push(Line { did: "Changed outside Prismo".into(), to: String::new(), patch: "null".into() });
        redo.clear();
    }
    let steps = |lines: Vec<Line>| {
        let next = lines.len().saturating_sub(1);
        let after = |i| (i == next).then(|| Json::Zipped(z.clone()));
        lines.into_iter().enumerate().map(|(i, l)| from_file(l, after(i))).collect()
    };
    Some(Past { undo: steps(undo), redo: steps(redo), versions: Versions { list, last: Some(z.clone()) } })
}

/// The last save, from a file that's damaged somewhere else. (It's all on one line.)
pub fn salvage(text: &str) -> Option<(Set, u64)> {
    let of = |k: &str| text.split_once(&format!("\n    \"{k}\": ")).map(|x| x.1);
    let z = of("saved")?.strip_prefix('"')?.split('"').next()?;
    let last = of("versions").and_then(|v| v.split("\n    ]").next()?.lines().last());
    let when = last.and_then(|l| serde_json::from_str::<Value>(l.trim()).ok()?.get("when")?.as_u64());
    Some((Set::from_value(&unzip(z)?).ok()?, when.unwrap_or(0)))
}

/// A song's file, with what came before it: a line for each thing, so that a save adds lines and changes few.
pub fn written(song: &Set, versions: &Versions, (undo, redo): &(Vec<Line>, Vec<Line>)) -> String {
    let text = song.to_json();
    let (Some(last), Some(whole)) = (&versions.last, text.trim_end().strip_suffix('}')) else { return text };
    let version = |v: &Version| {
        let mut line = json!({"when": v.when});
        if !v.name.is_empty() {
            line["name"] = json!(v.name);
        }
        if v.agent {
            line["by"] = json!("agent");
        }
        let line = line.to_string();
        format!("{},\"patch\":{}}}", &line[..line.len() - 1], v.patch)
    };
    let mut out = format!("{},\n  \"{KEY}\": {{\n    \"saved\": \"{last}\"", whole.trim_end());
    let steps = |l: &[Line]| l.iter().map(Line::written).collect();
    let all: [(&str, Vec<String>); 3] =
        [("versions", versions.list.iter().map(version).collect()), ("undo", steps(undo)), ("redo", steps(redo))];
    for (name, lines) in all.into_iter().filter(|(_, l)| !l.is_empty()) {
        out += &format!(",\n    \"{name}\": [\n      {}\n    ]", lines.join(",\n      "));
    }
    out + "\n  }\n}"
}

#[cfg(test)]
mod tests {
    use super::super::History;
    use super::*;

    #[test]
    fn every_version_stays_until_its_compressed() {
        let (mut v, mut s) = (Versions::default(), Set::demo());
        for i in 0..200 {
            s.tempo = 60.0 + i as f64;
            s.tracks[i as usize % 3].volume = -(i as f32) / 10.0;
            v.add(&s, i, i % 2 == 1);
            v.add(&s, i + 1000, false);
            if i % 10 == 3 {
                v.name(v.list().len() - 1, " Kept ");
            }
        }
        assert_eq!((v.list().len(), v.bare().0), (200, 179));
        for left in [200, 21] {
            let text = written(&s, &v, &Default::default());
            // The handheld reads as far as this, and copies the rest: see docs/set-format.md.
            let (song, rest) = text.split_once(",\n  \"history\": {\n").unwrap();
            assert!(Set::from_json(&format!("{song}\n}}")).unwrap() == s && rest.ends_with("\n  }\n}"));
            let (again, past) = open(&text).unwrap();
            assert!(again == s && past.versions.list() == v.list() && v.list().len() == left);
            for (i, x) in v.list().iter().enumerate() {
                assert_eq!(past.versions.song(i).unwrap().tempo, 60.0 + x.when as f64);
                assert_eq!((x.agent, x.when % 10 == 3), (x.when % 2 == 1, x.name == "Kept"));
            }
            // A version's a line, and a short one.
            let long = text.lines().filter(|l| l.contains("\"when\"")).map(str::len).max().unwrap();
            assert!(long < 500, "{long}");
            assert_eq!(salvage(&text).unwrap(), (s.clone(), 199));
            v.compress().unwrap();
        }
        assert_eq!(v.bare(), (0, 0));
    }

    /// Thousands of steps, most of them packed away: each is there to go back to, in the song and from its file.
    #[test]
    fn as_many_steps_as_there_are() {
        let (mut h, mut s) = (History::default(), Set::demo());
        let step = |h: &mut History, s: &mut Set, i: usize| {
            h.push_named(s.clone(), format!("{i}"), String::new());
            s.tempo = 60.0 + i as f64 / 10.0;
            s.tracks[i % 4].volume = -(i as f32 % 50.0);
        };
        let mut all = vec![];
        for i in 0..2000 {
            all.push(s.clone());
            step(&mut h, &mut s, i);
        }
        // A good many at once can be one, however far they go back.
        let mark = h.mark();
        let was = s.clone();
        (0..300).for_each(|i| step(&mut h, &mut s, i));
        h.as_one(mark);
        assert_eq!((h.mark(), h.names().next()), (mark + 1, Some("299")));
        s = h.undo(&s).unwrap();
        assert!(s == was);
        for i in (500..2000).rev() {
            s = h.undo(&s).unwrap();
            assert!(s == all[i], "{i}");
        }
        for x in &all[501..1000] {
            s = h.redo(&s).unwrap();
            assert!(s == *x);
        }
        let mut v = Versions::default();
        v.add(&s, 1, false);
        let text = written(&s, &v, &h.packed(&s));
        let past = open(&text).unwrap().1;
        assert_eq!((past.undo.len(), past.redo.len()), (999, 1002));
        let mut again = History::default();
        again.take_up(past.undo, past.redo, false);
        let mut t = s.clone();
        for i in (900..999).rev() {
            (s, t) = (h.undo(&s).unwrap(), again.undo(&t).unwrap());
            assert!(s == all[i] && t == s, "{i}");
        }
        assert_eq!(h.beyond(40).0, 860 + 1061);
        h.compress(40);
        assert_eq!((h.mark(), h.beyond(0).0, h.beyond(40)), (40, 80, (0, 0)));
        for i in (860..900).rev() {
            s = h.undo(&s).unwrap();
            assert!(s == all[i]);
        }
        assert!(h.undo(&s).is_none());
    }
}
