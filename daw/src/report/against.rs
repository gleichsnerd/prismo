// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What's different in a song from how it was: only what's different, and only what's enough to be heard.

use std::fmt::{self, Display, Formatter};

use serde::Serialize;

use super::words::{all_bars, chords, listed, short, width};
use super::{Fault, Heard, Part, Report, Spectrum};

/// The least that loudness has to change by to be told of (dB). Few people would hear less.
pub const LEAST: f32 = 0.5;
/// And one part of the range from low to high.
pub const LEAST_THERE: f32 = 1.5;
/// How far under the strongest part of its range (dB) a sound has nothing that matters.
const UNDER: f32 = 30.0;

/// What changed, each as a sentence.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Changes {
    pub song: Vec<String>,
    pub parts: Vec<String>,
    pub tracks: Vec<String>,
    /// What was worth a listen and isn't now, what is and wasn't, and what's still there.
    pub gone: Vec<String>,
    pub new: Vec<String>,
    pub still: Vec<String>,
    /// What couldn't be loaded, in either.
    pub missing: Vec<String>,
}

impl Changes {
    /// How the first is different from the second.
    pub fn between(now: &Report, was: &Report) -> Changes {
        let (gone, new, still) = faults(&now.check, &was.check);
        let mut missing = now.missing.clone();
        missing.extend(was.missing.iter().filter(|m| !now.missing.contains(m)).map(|m| format!("{m} (before)")));
        Changes { song: song(now, was), parts: parts(now, was), tracks: tracks(now, was), gone, new, still, missing }
    }

    pub fn none(&self) -> bool {
        [&self.song, &self.parts, &self.tracks, &self.gone, &self.new].iter().all(|x| x.is_empty())
    }
}

/// "3.0 dB louder", if it's enough to say.
fn louder(now: f32, was: f32) -> Option<String> {
    let by = now - was;
    (by.abs() >= LEAST - 1e-3).then(|| format!("{:.1} dB {}", by.abs(), if by > 0.0 { "louder" } else { "quieter" }))
}

fn loudness(now: Option<f32>, was: Option<f32>) -> Option<String> {
    match (now, was) {
        (Some(now), Some(was)) => louder(now, was),
        (Some(_), None) => Some("heard now, and wasn't before".into()),
        (None, Some(_)) => Some("silent now".into()),
        (None, None) => None,
    }
}

/// How its sound's different, apart from being louder or quieter.
fn tone(now: &Spectrum, was: &Spectrum, by: f32) -> Vec<String> {
    let top = now.named().iter().chain(&was.named()).map(|x| x.1).fold(f32::MIN, f32::max);
    let each = now.named().into_iter().zip(was.named());
    each.filter(|(n, w)| n.1.max(w.1) > top - UNDER)
        .filter_map(|((name, now), (_, was))| {
            let more = now - was;
            let own = (more - by).abs() >= LEAST_THERE && more.abs() >= LEAST_THERE;
            let way = if more > 0.0 { "more" } else { "less" };
            own.then(|| format!("{:.1} dB {way} in the {name}", more.abs().min(60.0)))
        })
        .collect()
}

fn by(now: Option<f32>, was: Option<f32>) -> f32 {
    now.zip(was).map_or(0.0, |(n, w)| n - w)
}

/// "it's this, with that"
fn together(first: Option<String>, rest: Vec<String>) -> Option<String> {
    match (first, rest.is_empty()) {
        (None, true) => None,
        (Some(f), true) => Some(f),
        (Some(f), false) => Some(format!("{f}, with {}", listed(&rest))),
        (None, false) => Some(format!("has {}", listed(&rest))),
    }
}

fn song(now: &Report, was: &Report) -> Vec<String> {
    let mut all = vec![];
    let mut turned = |what: &str, now: String, was: String| {
        if now != was {
            all.push(format!("The {what} is {now}. It was {was}."));
        }
    };
    let tempo = |r: &Report| r.tempo.map(short).join(" to ");
    let tempo = |r: &Report| if r.tempo[0] == r.tempo[1] { short(r.tempo[0]) } else { tempo(r) };
    turned("tempo", tempo(now), tempo(was));
    turned("time signature", now.meter.clone(), was.meter.clone());
    let key = |r: &Report| r.key.clone().unwrap_or("not clear".into());
    turned("key", key(now), key(was));
    let long = |r: &Report| r.bars.to - r.bars.from + 1;
    turned("length", format!("{} bars", long(now)), format!("{} bars", long(was)));
    if let (Some(n), Some(w)) = (now.width, was.width)
        && width(n) != width(w)
        && (n - w).abs() > 0.03
    {
        turned("song", width(n).into(), width(w).into());
    }
    let more = tone(&now.spectrum, &was.spectrum, by(now.loudness, was.loudness));
    if let Some(is) = together(loudness(now.loudness, was.loudness), more) {
        all.push(format!("The whole song: {is}."));
    }
    if let (Some(n), Some(w)) = (now.peak, was.peak)
        && (n - w).abs() >= 1.0
    {
        all.push(format!("Its highest peak is {n:.1} dB. It was {w:.1} dB."));
    }
    all
}

fn part_name(p: &Part) -> String {
    let bars = all_bars(&[p.bars]);
    if p.name.is_empty() { bars } else { format!("{} ({bars})", p.name) }
}

fn parts(now: &Report, was: &Report) -> Vec<String> {
    let mut all = vec![];
    // By name where they've names, and in turn where several have the same.
    let nth = |of: &[Part], i: usize| of[..i].iter().filter(|p| p.name == of[i].name).count();
    let find = |of: &[Part], name: &str, n: usize| of.iter().filter(|p| p.name == name).nth(n).cloned();
    for (i, p) in now.parts.iter().enumerate() {
        let Some(w) = find(&was.parts, &p.name, nth(&now.parts, i)) else {
            all.push(format!("{} is new.", part_name(p)));
            continue;
        };
        let mut said = vec![];
        let more = tone(&p.spectrum, &w.spectrum, by(p.loudness, w.loudness));
        said.extend(together(loudness(p.loudness, w.loudness), more));
        let not_in = |a: &Part, b: &Part| -> Vec<String> {
            a.tracks.iter().filter(|t| !b.tracks.contains(t)).cloned().collect()
        };
        // Only where a track that's in both songs comes or goes: one that's new is told of by itself.
        let known = |of: &Report, t: &String| of.tracks.iter().any(|x| x.name == *t);
        let come: Vec<String> = not_in(p, &w).into_iter().filter(|t| known(was, t)).collect();
        let left: Vec<String> = not_in(&w, p).into_iter().filter(|t| known(now, t)).collect();
        if !come.is_empty() {
            said.push(format!("{} can be heard in it now", listed(&come)));
        }
        if !left.is_empty() {
            said.push(format!("{} can't be heard in it any more", listed(&left)));
        }
        if p.chords != w.chords {
            let say = |c: &Part| chords(&c.chords).unwrap_or("none".into());
            if say(p) != say(&w) {
                said.push(format!("its chords are {}, and were {}", say(p), say(&w)));
            }
        }
        if !said.is_empty() {
            all.push(format!("{}: {}.", part_name(p), said.join("; ")));
        }
    }
    for (i, w) in was.parts.iter().enumerate() {
        if find(&now.parts, &w.name, nth(&was.parts, i)).is_none() {
            all.push(format!("{} is gone.", part_name(w)));
        }
    }
    all
}

/// Each track with what it was, if it was there: by its id if it's plainly the same one, and then by name.
fn pairs<'a>(now: &'a Report, was: &'a Report) -> Vec<(&'a Heard, Option<&'a Heard>)> {
    let same = |a: &Heard, b: &Heard| a.id == b.id && (a.name == b.name || a.kind == b.kind && a.sound == b.sound);
    let mut taken: Vec<u64> = vec![];
    let mut found: Vec<Option<&Heard>> = vec![];
    for t in &now.tracks {
        let w = was.tracks.iter().find(|w| same(t, w));
        taken.extend(w.map(|w| w.id));
        found.push(w);
    }
    for (t, f) in now.tracks.iter().zip(&mut found).filter(|x| x.1.is_none()) {
        *f = was.tracks.iter().find(|w| w.name == t.name && !taken.contains(&w.id));
        taken.extend(f.map(|w| w.id));
    }
    now.tracks.iter().zip(found).collect()
}

fn tracks(now: &Report, was: &Report) -> Vec<String> {
    let mut all = vec![];
    let pairs = pairs(now, was);
    for (t, w) in &pairs {
        let Some(w) = w else {
            let loud = t.loudness.map_or("silent".into(), |l| format!("{l:.1} LUFS"));
            let sound = t.sound.as_deref().unwrap_or("recordings");
            all.push(format!("{} is new: {sound}, {loud}.", t.name));
            continue;
        };
        let mut said = vec![];
        if t.name != w.name {
            said.push(format!("was called {}", w.name));
        }
        if t.sound != w.sound {
            let sound = |h: &Heard| h.sound.clone().unwrap_or("recordings".into());
            said.push(format!("plays {}, and played {}", sound(t), sound(w)));
        }
        if t.effects != w.effects {
            let effects = |h: &Heard| if h.effects.is_empty() { "none".into() } else { listed(&h.effects) };
            said.push(format!("its effects are {}, and were {}", effects(t), effects(w)));
        }
        if t.notes != w.notes {
            said.push(format!("has {} notes written, and had {}", t.notes, w.notes));
        }
        if t.muted != w.muted {
            said.push(if t.muted { "is muted" } else { "isn't muted any more" }.into());
        } else {
            let more = tone(&t.spectrum, &w.spectrum, by(t.loudness, w.loudness));
            said.extend(together(loudness(t.loudness, w.loudness), more));
        }
        if t.plays != w.plays && t.loudness.is_some() && w.loudness.is_some() {
            said.push(format!("plays in {}, and played in {}", all_bars(&t.plays), all_bars(&w.plays)));
        }
        if !said.is_empty() {
            all.push(format!("{}: {}.", t.name, said.join("; ")));
        }
    }
    for w in &was.tracks {
        if !pairs.iter().any(|p| p.1.is_some_and(|x| x.id == w.id)) {
            all.push(format!("{} is gone.", w.name));
        }
    }
    all
}

/// What was there to listen for that's gone, what's new, and what's as it was.
fn faults(now: &[Fault], was: &[Fault]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let same = |a: &Fault, b: &Fault| a.what == b.what && a.tracks == b.tracks;
    let not_in = |a: &[Fault], b: &[Fault]| -> Vec<String> {
        a.iter().filter(|x| !b.iter().any(|y| same(x, y))).map(Fault::to_string).collect()
    };
    let still = now.iter().filter(|x| was.iter().any(|y| same(x, y))).map(Fault::to_string).collect();
    (not_in(was, now), not_in(now, was), still)
}

impl Display for Changes {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let mut some = |title: &str, all: &[String]| -> fmt::Result {
            if all.is_empty() {
                return Ok(());
            }
            writeln!(f, "{title}")?;
            all.iter().try_for_each(|x| writeln!(f, "- {x}"))?;
            writeln!(f)
        };
        some("Missing, so not compared", &self.missing)?;
        some("The song", &self.song)?;
        some("Parts", &self.parts)?;
        some("Tracks", &self.tracks)?;
        some("Not worth a listen any more", &self.gone)?;
        some("Newly worth a listen", &self.new)?;
        some("Still worth a listen", &self.still)?;
        if self.none() {
            writeln!(f, "Nothing you'd hear has changed.")?;
        }
        Ok(())
    }
}
