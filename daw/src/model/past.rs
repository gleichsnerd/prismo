// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a song used to be, kept in its own file after the song itself: each save as a version, and the steps there are
//! to undo and redo. It's in `docs/set-format.md`, under "What came before".
//!
//! Only the last save is there whole, and packed. All else is how it differs from the one after it, a line each, and
//! so the song above can be changed by something that knows nothing of this, and what came before still be read.

use std::io::{Read, Write};
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::history::{Step, from_file};
use super::patch::{apply, between};
use super::{Instrument, Set, Track};

/// Its name in the file.
const KEY: &str = "history";
/// The most versions there are without names. One with a name stays.
const MOST: usize = 50;
/// And the most letters there are of all those together.
const MOST_LETTERS: usize = 16 << 20;
/// The longest a song is once it's unpacked, in bytes.
const LONGEST: u64 = 1 << 30;

/// A song as JSON, read already or not.
pub(super) enum Json {
    Zipped(Arc<str>),
    Open(Value),
}

impl Json {
    pub fn open(&self) -> Option<Value> {
        match self {
            Json::Zipped(z) => unzip(z),
            Json::Open(v) => Some(v.clone()),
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
    pub(super) fn size(&self) -> usize {
        self.did.len() + self.to.len() + self.patch.len()
    }

    fn read(v: &Value) -> Option<Line> {
        let words = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        Some(Line { did: words("did"), to: words("to"), patch: v.get("patch")?.to_string().into() })
    }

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
        self.let_go();
    }

    /// Let go of the oldest there's no room for.
    fn let_go(&mut self) {
        loop {
            let last = self.list.len().saturating_sub(1);
            let bare = || self.list[..last].iter().filter(|v| v.name.is_empty());
            if bare().count() < MOST && bare().map(|v| v.patch.len()).sum::<usize>() < MOST_LETTERS {
                return;
            }
            let Some(i) = self.list[..last].iter().position(|v| v.name.is_empty()) else { return };
            // The one before it is to be made of the one after it.
            if i > 0 {
                let (Some(before), Some(after)) = (self.json(i - 1), self.json(i + 1)) else { return };
                self.list[i - 1].patch = between(&after, &before).to_string().into();
            }
            self.list.remove(i);
        }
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

    fn read(v: &Value) -> Option<Versions> {
        let one = |v: &Value| {
            Some(Version {
                when: v.get("when")?.as_u64()?,
                name: v.get("name").and_then(Value::as_str).unwrap_or_default().into(),
                agent: v.get("by").and_then(Value::as_str) == Some("agent"),
                patch: v.get("patch").unwrap_or(&Value::Null).to_string().into(),
            })
        };
        let list: Vec<Version> = v.get("versions")?.as_array()?.iter().map(one).collect::<Option<_>>()?;
        let last = v.get("saved")?.as_str()?.into();
        (!list.is_empty()).then_some(Versions { list, last: Some(last) })
    }
}

/// What came before a song, from its file.
#[derive(Default)]
pub struct Past {
    pub versions: Versions,
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
}

/// A song from its file, and what came before it. If that can't be read there's none of it, and the song's still there.
pub fn open(text: &str) -> Result<(Set, Past), String> {
    let mut v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let before = v.as_object_mut().and_then(|o| o.remove(KEY));
    let song = Set::from_value(&v)?;
    let past = before.and_then(|b| read(&b, &v, &song)).unwrap_or_default();
    Ok((song, past))
}

fn read(before: &Value, v: &Value, song: &Set) -> Option<Past> {
    let versions = Versions::read(before)?;
    let z = versions.last.clone()?;
    let was = unzip(&z)?;
    let lines = |k: &str| -> Vec<Line> {
        before.get(k).and_then(Value::as_array).map(|l| l.iter().map_while(Line::read).collect()).unwrap_or_default()
    };
    let (mut undo, mut redo) = (lines("undo"), lines("redo"));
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
    Some(Past { undo: steps(undo), redo: steps(redo), versions })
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
    use super::*;

    #[test]
    fn versions_are_let_go_of_but_for_those_with_names() {
        let (mut v, mut s) = (Versions::default(), Set::demo());
        for i in 0..MOST as u64 * 2 {
            s.tempo = 60.0 + i as f64;
            s.tracks[i as usize % 3].volume = -(i as f32) / 10.0;
            v.add(&s, i, i % 2 == 1);
            v.add(&s, i + 1000, false);
            if i % 10 == 3 {
                v.name(v.list().len() - 1, " Kept ");
            }
        }
        let bare = v.list().iter().filter(|x| x.name.is_empty()).count();
        assert!((MOST - 1..=MOST).contains(&bare) && v.list().len() == bare + 10, "{bare}");
        let text = written(&s, &v, &Default::default());
        let (again, past) = open(&text).unwrap();
        assert!(again == s && past.versions.list() == v.list());
        for (i, x) in v.list().iter().enumerate() {
            assert_eq!(past.versions.song(i).unwrap().tempo, 60.0 + x.when as f64);
            assert_eq!((x.agent, x.when % 10 == 3), (x.when % 2 == 1, x.name == "Kept"));
        }
        // A version's a line, and a short one.
        let long = text.lines().filter(|l| l.contains("\"when\"")).map(str::len).max().unwrap();
        assert!(long < 400, "{long}");
        assert!(text.len() < s.to_json().len() * 2);
        assert_eq!(salvage(&text).unwrap(), (s, MOST as u64 * 2 - 1));
    }
}
