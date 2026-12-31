// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Tracks brought into a song from another: which go along with the ones that were chosen, what those
//! listened to that stays behind, and putting them in with everything that's theirs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::edit;
use crate::model::{AudioPart, Clip, Device, From, Instrument, Kind, Scene, Set, Shared, Sound, Source, Target, Track};
use crate::time;

/// Another song, ready to take tracks from.
#[derive(Clone, Debug)]
pub struct Other {
    pub song: Set,
    /// What it's called: its file's name, or what's written in it.
    pub name: String,
    /// The tracks that were chosen.
    pub picked: Vec<u64>,
    /// Only what they sound like, with nothing on them.
    pub bare: bool,
    /// What another DAW's song has that Prismo couldn't read.
    pub left: Option<String>,
}

impl Other {
    /// A song that's been read from `file`, its sounds found from here.
    pub fn new(mut song: Set, file: &Path, left: &[String]) -> Other {
        let base = file.parent().map(Path::to_path_buf).unwrap_or_default();
        crate::mend::mend(&mut song);
        edit::tidy(&mut song);
        crate::mine::locate(&mut song, &base);
        for s in &mut song.sounds {
            s.path = base.join(&s.path).to_string_lossy().into_owned();
        }
        let name = file.file_stem().map_or_else(|| song.name.clone(), |n| n.to_string_lossy().into_owned());
        Other { song, name, picked: vec![], bare: false, left: crate::als::left_words(left) }
    }

    /// The tracks there are to choose from. The shared effects and layers aren't: they come with those
    /// that use them.
    pub fn tracks(&self) -> impl Iterator<Item = &Track> {
        self.song.tracks.iter().filter(|t| t.kind != Kind::Return && self.song.source(t.id).is_none())
    }

    /// Choose a track, or don't after all. A group goes with all that's in it.
    pub fn pick(&mut self, id: u64) {
        let of_it: Vec<u64> = edit::family(&self.song, id);
        let of_it: Vec<u64> = self.tracks().map(|t| t.id).filter(|t| of_it.contains(t)).collect();
        if self.picked.contains(&id) {
            // A group isn't whole without it, so it isn't brought as one.
            let up: Vec<u64> = self.song.up_from(id).map(|t| t.id).collect();
            self.picked.retain(|t| !of_it.contains(t) && !up.contains(t));
        } else {
            self.picked.extend(of_it);
            self.picked.sort_unstable();
            self.picked.dedup();
        }
    }
}

/// Whether a send is on, or ever is.
fn sends(t: &Track, to: u64) -> bool {
    let moved = |g: &Target| *g == Target::Send { to };
    t.sends.iter().any(|s| s.to == to && s.level > -59.5)
        || t.automation.iter().any(|l| moved(&l.target))
        || t.mods.iter().flat_map(|m| &m.routes).any(|r| moved(&r.target))
}

/// All that's brought when these are, in the order they're listed: their layers, the plugin whose
/// other outputs they are, and the shared effects they go through.
pub fn along(song: &Set, picked: &[u64]) -> Vec<u64> {
    let mut all: HashSet<u64> = HashSet::new();
    let mut left = picked.to_vec();
    while let Some(id) = left.pop() {
        let Some(t) = song.track(id).filter(|t| t.kind != Kind::Master) else { continue };
        if !all.insert(id) {
            continue;
        }
        left.extend(song.layers(id).map(|t| t.id));
        left.extend(song.source(id).map(|t| t.id));
        left.extend(song.behind(t));
        left.extend(song.tracks.iter().filter(|x| song.behind(x) == Some(id)).map(|x| x.id));
        left.extend(song.tracks.iter().filter(|r| r.kind == Kind::Return && sends(t, r.id)).map(|r| r.id));
    }
    song.tracks.iter().map(|t| t.id).filter(|t| all.contains(t)).collect()
}

/// Every other track this one listens to, and what of it does.
fn listens(t: &mut Track) -> Vec<(&mut Option<u64>, String)> {
    let mut out = vec![];
    for d in &mut t.devices {
        let name = crate::devices::spec(&d.kind).map_or_else(|| "An effect".into(), |s| s.name.to_string());
        out.push((&mut d.sidechain, name));
    }
    for m in &mut t.mods {
        if let Source::Follower { track, .. } = &mut m.source {
            out.push((track, m.name.clone()));
        }
    }
    if let Some(voice) = t.instrument.voice_mut() {
        out.push((voice, "The vocoder".into()));
    }
    out
}

/// What the ones that come would listen to and that isn't coming, in words.
pub fn missed(song: &Set, picked: &[u64]) -> Vec<String> {
    let all = along(song, picked);
    let mut out = vec![];
    for id in &all {
        let Some(mut t) = song.track(*id).cloned() else { continue };
        let name = t.name.clone();
        let mut of = |x: u64, what: &str| {
            if let Some(gone) = song.track(x).filter(|_| !all.contains(&x)) {
                out.push(format!("{what} on {name} listens to {}", gone.name));
            }
        };
        if let From::Track(x) = t.from {
            of(x, "Recording");
        }
        for (x, what) in listens(&mut t) {
            if let Some(x) = *x {
                of(x, &what);
            }
        }
    }
    out.dedup();
    out
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    /// The new tracks, in order: those that were chosen, and what came with them.
    pub tracks: Vec<u64>,
    /// Sounds new to this song, to be read.
    pub sounds: Vec<u64>,
    /// The shared effects they use that this song had already.
    pub had: Vec<u64>,
    /// There was nothing here yet, so the song goes at the other's speed.
    pub speed: bool,
}

/// Whether two shared effects would sound the same.
fn same_effects(a: &[Device], b: &[Device]) -> bool {
    let plain = |d: &Device| Device { id: 0, sidechain: None, other: None, ..d.clone() };
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| plain(a) == plain(b))
}

/// Put another song's tracks in this one, under the ones it has. `home` is the folder this song's in.
pub fn bring(set: &mut Set, other: &Other, home: Option<&Path>) -> Brought {
    let song = &other.song;
    let mut out = Brought::default();
    let empty = |t: &Track| t.clips.is_empty() && t.slots.is_empty();
    if !other.bare && set.tracks.iter().all(empty) {
        set.tempo = song.tempo;
        set.beats_per_bar = song.beats_per_bar;
        set.tempo_changes.clone_from(&song.tempo_changes);
        set.meters.clone_from(&song.meters);
        set.swing = song.swing;
        out.speed = true;
    }
    let mut now: HashMap<u64, u64> = HashMap::new();
    let mut sounds: HashMap<u64, u64> = HashMap::new();
    let mut nets: HashMap<u8, Option<u8>> = HashMap::new();
    let mut made = vec![];
    for id in along(song, &other.picked) {
        let Some(t) = song.track(id) else { continue };
        let here = |x: &&Track| {
            x.kind == Kind::Return && x.name == t.name && same_effects(&x.devices, &t.devices) && x.mods == t.mods
        };
        if t.kind == Kind::Return
            && let Some(x) = set.tracks.iter().find(here)
        {
            now.insert(id, x.id);
            out.had.push(x.id);
            continue;
        }
        let mut t = edit::renew(set, t.clone());
        now.insert(id, t.id);
        if set.tracks.iter().chain(&made).any(|x: &Track| x.name == t.name) {
            t.name = edit::next_name(set, &t.name);
        }
        (t.cue, t.folded) = (false, false);
        // A keyboard plays one track.
        t.keyboard = t.keyboard.filter(|k| set.tracks.iter().all(|x| x.keyboard.as_ref() != Some(k)));
        if other.bare {
            t.clips.clear();
            t.slots.clear();
            t.automation.clear();
        }
        for s in &mut t.slots {
            let row = song.scene_at(s.scene).unwrap_or(0);
            while set.scenes.len() <= row {
                // As they're called there, where there weren't any here.
                let (id, name) = (set.new_id(), song.scenes.get(set.scenes.len()).map(|x| x.name.clone()));
                set.scenes.push(Scene { id, name: name.unwrap_or_else(|| "Scene".into()) });
            }
            s.scene = set.scenes[row].id;
            at_its_speed(&mut s.clip, song, set, 0.0);
        }
        for c in &mut t.clips {
            let at = c.start;
            at_its_speed(c, song, set, at);
        }
        for c in t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)) {
            for a in c.audio.iter_mut().chain(c.takes.iter_mut().filter_map(|t| t.audio.as_mut())) {
                a.sound = *sounds.entry(a.sound).or_insert_with(|| sound(set, song, a.sound, home, &mut out.sounds));
            }
            if let Some(g) = &c.groove
                && crate::groove::find(set, g).is_none()
                && let Some(g) = song.grooves.iter().find(|x| x.name == *g)
            {
                set.grooves.push(g.clone());
            }
        }
        let mut net = |from: &mut From| {
            if let From::Net(i) = *from {
                *from = nets.entry(i).or_insert_with(|| shared(set, song, i)).map_or(From::Main, From::Net);
            }
        };
        net(&mut t.from);
        if let Instrument::Gear { hear: Some(from), .. } = &mut t.instrument {
            net(from);
        }
        made.push(t);
    }
    for t in &mut made {
        link(t, &now);
        out.tracks.push(t.id);
    }
    // The shared effects are under all the others.
    let (returns, rest): (Vec<Track>, Vec<Track>) = made.into_iter().partition(|t| t.kind == Kind::Return);
    let at = set.tracks.iter().position(|t| t.kind == Kind::Return).unwrap_or(set.tracks.len());
    set.tracks.splice(at..at, rest);
    set.tracks.extend(returns);
    edit::tidy(set);
    out
}

/// What a track had to do with the others is so of the new ones. What's to do with one that isn't
/// here is let go of.
fn link(t: &mut Track, now: &HashMap<u64, u64>) {
    let to = |x: u64| now.get(&x).copied();
    t.output = t.output.and_then(to);
    t.hears = t.hears.and_then(|h| Some(crate::model::Hears { track: to(h.track)?, ..h }));
    for (x, _) in listens(t) {
        *x = x.and_then(to);
    }
    let from = |f: From| match f {
        From::Track(x) => to(x).map_or(From::Main, From::Track),
        From::Out(x, k) => to(x).map_or(From::Main, |x| From::Out(x, k)),
        f => f,
    };
    if let Instrument::Gear { hear, .. } = &mut t.instrument {
        *hear = hear.map(from);
    }
    t.from = from(t.from);
    t.sends.retain_mut(|s| to(s.to).map(|x| s.to = x).is_some());
    let stays = |g: &mut Target| match g {
        Target::Send { to: x } => to(*x).map(|n| *x = n).is_some(),
        _ => true,
    };
    t.automation.retain_mut(|l| stays(&mut l.target));
    t.mods.iter_mut().for_each(|m| m.routes.retain_mut(|r| stays(&mut r.target)));
    for c in t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)) {
        c.carries.retain_mut(|x| stays(&mut x.target));
    }
}

/// A recording that keeps its own speed lasts as long as it did, however many beats that is now.
fn at_its_speed(c: &mut Clip, song: &Set, set: &Set, at: f64) {
    let own = |a: &AudioPart| a.warp.is_none();
    if !c.audio.as_ref().is_some_and(own) {
        return;
    }
    let secs = time::seconds(song, at + c.length) - time::seconds(song, at);
    let long = time::beat_at(set, time::seconds(set, at) + secs) - at;
    let by = long / c.length;
    if !by.is_finite() || (by - 1.0).abs() < 1e-9 {
        return;
    }
    c.length = long;
    if let Some(l) = &mut c.looped {
        (l.start, l.end, l.from) = (l.start * by, l.end * by, l.from * by);
    }
    for a in c.audio.iter_mut().chain(c.takes.iter_mut().filter_map(|t| t.audio.as_mut())) {
        (a.fade_in, a.fade_out) = (a.fade_in * by, a.fade_out * by);
    }
    for p in c.carries.iter_mut().flat_map(|x| &mut x.points) {
        p.beat *= by;
    }
}

/// A sound of the other song's, by its number in this one. One that's the same file is the same sound.
fn sound(set: &mut Set, song: &Set, id: u64, home: Option<&Path>, new: &mut Vec<u64>) -> u64 {
    let Some(s) = song.sound(id) else { return set.new_id() };
    let file = PathBuf::from(&s.path);
    let here = |p: &str| home.map_or_else(|| PathBuf::from(p), |h| h.join(p));
    if let Some(x) = set.sounds.iter().find(|x| here(&x.path) == file) {
        return x.id;
    }
    // Beside the song, it's said from there: they can move together.
    let near = home.and_then(|h| file.strip_prefix(h).ok()).unwrap_or(&file).to_string_lossy().into_owned();
    let id = set.new_id();
    set.sounds.push(Sound { id, name: s.name.clone(), path: near });
    new.push(id);
    id
}

/// A sound that comes over the network, by its place in this song's list (none, if that's full).
fn shared(set: &mut Set, song: &Set, i: u8) -> Option<u8> {
    let s: &Shared = song.network.get(i as usize)?;
    let at = set.network.iter().position(|x| x == s).or_else(|| {
        (set.network.len() < crate::network::NETS).then(|| {
            set.network.push(s.clone());
            set.network.len() - 1
        })
    })?;
    Some(at as u8)
}

#[cfg(test)]
#[path = "bring/tests.rs"]
mod tests;
