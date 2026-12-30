// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sounds of one's own: ones kept after turning their knobs, instruments made from a recording,
//! and variations made by chance. A kept sound is a small file in the data folder; songs hold
//! all of a sound themselves, so changing or deleting a kept one leaves them be.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::model::{Instrument, Kind, Modulator, Recorded, Set, Target, Zone};

/// What their names start with where sounds are listed.
pub const MINE: &str = "Mine · ";

/// The longest recording that becomes an instrument, in seconds; and the longest a drone's given,
/// which the handheld app keeps to as well.
pub const LONGEST: f64 = 30.0;
pub const LONGEST_DRONE: f64 = 60.0;

#[derive(Serialize, Deserialize)]
struct Kept {
    name: String,
    instrument: Instrument,
    /// Knobs of one's own that turn it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    knobs: Vec<Modulator>,
    /// Kept since the built-in sounds were made as loud as each other.
    #[serde(default)]
    levelled: bool,
}

static ELSEWHERE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Keep them in this folder instead (tests do).
pub fn keep_in(dir: PathBuf) {
    *ELSEWHERE.lock().unwrap() = Some(dir);
}

pub fn dir() -> PathBuf {
    ELSEWHERE.lock().unwrap().clone().unwrap_or_else(|| crate::ui::data_dir().join("sounds"))
}

fn file(name: &str) -> PathBuf {
    dir().join(format!("{}.json", crate::ui::sanitize(name.trim())))
}

/// Whether one by this name is kept already.
pub fn exists(name: &str) -> bool {
    !name.trim().is_empty() && file(name).exists()
}

/// Keep an instrument by a name, in place of any that has it, with the knobs that turn it.
pub fn keep(name: &str, inst: &Instrument, mods: &[Modulator]) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("it needs a name".into());
    }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let mut inst = inst.clone();
    // Its recordings stay with it, whatever becomes of the song it's from. (A SoundFont stays where it is:
    // it's big, and not the song's.)
    let own = !matches!(inst, Instrument::Font { .. });
    for path in inst.files_mut().into_iter().filter(|_| own) {
        let from = PathBuf::from(&*path);
        if from.parent() != Some(dir().as_path()) {
            let to = free_path(&dir(), name);
            std::fs::copy(&from, &to).map_err(|e| format!("its recording: {e}"))?;
            *path = to.to_string_lossy().into_owned();
        }
    }
    if let Instrument::Sampler { instrument, sample: Some(r), .. } = &mut inst {
        if let Some(z) = r.zones.first() {
            r.path = z.path.clone();
        }
        *instrument = name.into();
    }
    // Only what they do to the sound itself: the rest is the track's.
    let mut knobs: Vec<Modulator> = mods.iter().filter(|m| m.turned().is_some()).cloned().collect();
    for k in &mut knobs {
        k.routes.retain(|r| matches!(r.target, Target::Instrument { .. }));
    }
    knobs.retain(|k| !k.routes.is_empty());
    let text = serde_json::to_string_pretty(&Kept { name: name.into(), instrument: inst, knobs, levelled: true })
        .map_err(|e| e.to_string())?;
    // All of it or none: a full disk mustn't spoil the one that was there.
    let part = file(name).with_extension("part");
    std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, file(name))).map_err(|e| e.to_string())
}

fn read(p: &Path) -> Option<Kept> {
    let mut k: Kept = serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?;
    if !k.levelled {
        crate::sounds::as_loud_as_before(&mut k.instrument);
    }
    Some(k)
}

pub fn get(name: &str) -> Option<Instrument> {
    Some(read(&file(name))?.instrument)
}

/// The knobs of one's own a kept sound comes with.
pub fn knobs(name: &str) -> Vec<Modulator> {
    read(&file(name)).map(|k| k.knobs).unwrap_or_default()
}

/// The names of those kept, in order.
pub fn names() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| Some(read(&p)?.name))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// Forget one. A recording it plays is left: songs may be playing it.
pub fn forget(name: &str) -> Result<(), String> {
    std::fs::remove_file(file(name)).map_err(|e| e.to_string())
}

/// A path for a new WAV that nothing has yet.
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let name = crate::ui::sanitize(name);
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{name}.wav") } else { format!("{name} {n}.wav") }))
        .find(|p| !p.exists())
        .unwrap()
}

// ---- instruments from recordings

/// A recording made ready to be an instrument: the quiet at both ends cut, a good level, and
/// the note it sounds (a MIDI note, with cents as its fraction), if it has one.
pub fn prepare(audio: &[f32], rate: f64) -> Option<(Vec<f32>, Option<f32>)> {
    prepare_up_to(LONGEST, audio, rate)
}

/// The same, of no more than so many seconds.
pub fn prepare_up_to(longest: f64, audio: &[f32], rate: f64) -> Option<(Vec<f32>, Option<f32>)> {
    let most = ((longest * rate) as usize * 2).min(audio.len() / 2 * 2);
    let peak = audio.iter().fold(0f32, |m, x| m.max(x.abs()));
    if peak < 1e-4 {
        return None;
    }
    let loud = |f: &[f32]| f.iter().any(|x| x.abs() > peak * 0.02);
    let first = audio.chunks_exact(2).position(loud)?;
    let last = audio.chunks_exact(2).rposition(loud)?;
    // A little before the start, so its attack is whole, and a little after the end.
    let first = first.saturating_sub((rate * 0.003) as usize);
    let last = (last + (rate * 0.05) as usize).min(audio.len() / 2);
    let mut out = audio[first * 2..(last * 2).min(first * 2 + most)].to_vec();
    let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
    let frames = out.len() / 2;
    let (fade_in, fade_out) = ((rate * 0.002) as usize, (rate * 0.01) as usize);
    for (i, f) in out.chunks_exact_mut(2).enumerate() {
        let g = (i as f32 / fade_in as f32).min((frames - i) as f32 / fade_out as f32).min(1.0) * 0.7 / peak;
        f[0] *= g;
        f[1] *= g;
    }
    let note = note_of(&out, rate);
    Some((out, note))
}

/// The note a recording sounds: the middle of what's heard over it, if enough agrees.
fn note_of(audio: &[f32], rate: f64) -> Option<f32> {
    let mono: Vec<f32> = audio.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])).collect();
    let n = ((rate * 0.085) as usize).min(mono.len());
    if n < (rate * 0.02) as usize {
        return None;
    }
    let spots = 12.min(1 + (mono.len() - n) / (n / 2).max(1));
    let mut heard: Vec<f32> = (0..spots)
        .filter_map(|i| {
            let at = (mono.len() - n) * i / spots.max(2).saturating_sub(1);
            let hz = crate::ui::yin(&mono[at..at + n], rate as f32)?;
            Some(69.0 + 12.0 * (hz / 440.0).log2())
        })
        .filter(|m| (12.0..=115.0).contains(m))
        .collect();
    heard.sort_by(f32::total_cmp);
    let mid = *heard.get(heard.len() / 2)?;
    let agree = heard.iter().filter(|m| (*m - mid).abs() < 0.8).count();
    (agree * 2 >= spots.max(2)).then_some((mid * 100.0).round() / 100.0)
}

/// An instrument's recording, read once and kept while anything uses it.
pub fn recording(path: &str, rate: f32) -> Result<Arc<crate::pool::Audio>, String> {
    type Read = HashMap<(String, u32), std::sync::Weak<crate::pool::Audio>>;
    static READ: OnceLock<Mutex<Read>> = OnceLock::new();
    // The last one, so turning its note while nothing else holds it doesn't read it again.
    static LAST: Mutex<Option<Arc<crate::pool::Audio>>> = Mutex::new(None);
    let key = (path.to_string(), rate as u32);
    let read = READ.get_or_init(Default::default);
    if let Some(a) = read.lock().unwrap().get(&key).and_then(|w| w.upgrade()) {
        return Ok(a);
    }
    let a = Arc::new(crate::pool::load(Path::new(path), rate as f64)?);
    read.lock().unwrap().insert(key, Arc::downgrade(&a));
    *LAST.lock().unwrap() = Some(a.clone());
    Ok(a)
}

/// Find the recordings a song's instruments and effects play if its folder has moved: beside it, by
/// name. Says which instruments' are nowhere, and which rooms.
pub fn locate(set: &mut Set, base: &Path) -> Vec<String> {
    let mut lost = Vec::new();
    for t in set.all_tracks_mut() {
        let sounds = if t.kind == Kind::Instrument { t.instrument.files().len() } else { 0 };
        let mut gone = false;
        for (i, path) in t.files_mut().into_iter().enumerate() {
            if Path::new(&*path).exists() {
                continue;
            }
            let name = Path::new(&*path).file_name().unwrap_or_default().to_owned();
            // (An .sfz has its recordings about it, so it's in a folder of its own.)
            let parts: Vec<_> = Path::new(&*path).components().collect();
            let deeper =
                (2..=5.min(parts.len())).map(|n| base.join(parts[parts.len() - n..].iter().collect::<PathBuf>()));
            let beside = ["Recordings", "Samples", ""].iter().map(|d| base.join(d).join(&name));
            match beside.chain(deeper).find(|p| p.is_file()) {
                Some(p) => *path = p.to_string_lossy().into_owned(),
                None if i < sounds => gone = true,
                None => lost.push(crate::rooms::called(path)),
            }
        }
        if gone {
            lost.push(match &t.instrument {
                Instrument::Sampler { instrument, .. } => instrument.clone(),
                i => i.label(),
            });
        }
    }
    lost
}

/// An instrument that plays a recording.
pub fn from_recording(name: &str, path: &Path, note: Option<f32>) -> Instrument {
    Instrument::Sampler {
        instrument: name.into(),
        // A filter that's open, so Brightness does something.
        values: vec![("filter".into(), 2.0)],
        sample: Some(Recorded {
            path: path.to_string_lossy().into_owned(),
            note: note.unwrap_or(60.0),
            hold: false,
            chops: vec![],
            zones: vec![],
            turns: false,
        }),
    }
}

// ---- instruments of several recordings

/// Which note a file's name says it is ("Piano C#4 soft"), as a MIDI note with C4 in the middle
/// of the keyboard. Some count an octave lower: what's heard in it settles which.
pub fn note_in(name: &str) -> Option<u8> {
    let c: Vec<char> = name.chars().collect();
    (0..c.len()).rev().find_map(|i| {
        if i > 0 && c[i - 1].is_alphanumeric() {
            return None;
        }
        let step = "C D EF G A B".find(c[i].to_ascii_uppercase()).filter(|_| c[i].is_ascii_alphabetic())? as i32;
        let mut j = i + 1;
        let bend = match c.get(j) {
            Some('#' | 's' | '♯') => 1,
            Some('b' | '♭') => -1,
            _ => 0,
        };
        j += (bend != 0) as usize;
        let below = c.get(j) == Some(&'-');
        j += below as usize;
        let octave = c.get(j)?.to_digit(10)? as i32;
        if c.get(j + 1).is_some_and(|x| x.is_alphanumeric()) {
            return None;
        }
        u8::try_from((if below { -octave } else { octave } + 1) * 12 + step + bend).ok().filter(|k| *k < 128)
    })
}

/// The note a recording is, from what's heard in it and what it's called.
pub fn which_note(name: &str, heard: Option<f32>) -> f32 {
    match (note_in(name), heard) {
        (Some(k), Some(h)) => {
            // Its name says which of the twelve, unless that's plainly wrong; its sound, how high.
            let off = (h - k as f32 + 6.0).rem_euclid(12.0) - 6.0;
            if off.abs() < 0.8 { h } else { k as f32 }
        }
        (Some(k), None) => k as f32,
        (None, h) => h.unwrap_or(60.0),
    }
}

/// How loud a recording is, in decibels.
pub fn loud(audio: &[f32]) -> f32 {
    let peak = audio.iter().fold(1e-6f32, |m, x| m.max(x.abs()));
    20.0 * peak.log10()
}

/// Spread recordings over the keyboard: each plays the keys nearest its own note, and of those
/// on the same note the loudest is for playing hard (or they take turns).
pub fn spread(zones: &mut [Zone], turns: bool) {
    let key = |z: &Zone| z.note.round().clamp(0.0, 127.0) as u8;
    zones.sort_by(|a, b| key(a).cmp(&key(b)).then(a.loud.total_cmp(&b.loud)));
    let mut notes: Vec<u8> = zones.iter().map(key).collect();
    notes.dedup();
    for (i, k) in notes.iter().enumerate() {
        let lo = if i == 0 { 0 } else { notes[i - 1] + (k - notes[i - 1]) / 2 + 1 };
        let hi = notes.get(i + 1).map_or(127, |n| k + (n - k) / 2);
        let these: Vec<&mut Zone> = zones.iter_mut().filter(|z| key(z) == *k).collect();
        let n = these.len();
        for (j, z) in these.into_iter().enumerate() {
            (z.lo, z.hi) = (lo, hi);
            (z.soft, z.hard) = if turns { (0, 127) } else { ((j * 128 / n) as u8, ((j + 1) * 128 / n - 1) as u8) };
        }
    }
}

/// Which side of a zone is moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Low,
    High,
    Soft,
    Hard,
}

/// Move a side of a zone, and with it the side of any it touches there.
pub fn move_edge(zones: &mut [Zone], i: usize, edge: Edge, to: u8) {
    let Some(z) = zones.get(i).cloned() else { return };
    let (lo, hi) = (z.lo, z.hi);
    // The two sides of one line: what ends at `was` ends at `to`, and what begins after it, after.
    let (was, to) = match edge {
        Edge::Low if lo == 0 => return,
        Edge::Soft if z.soft == 0 => return,
        Edge::High if hi == 127 => return,
        Edge::Hard if z.hard >= 127 => return,
        Edge::Low => (lo - 1, to.max(1) - 1),
        Edge::High => (hi, to),
        Edge::Soft => (z.soft - 1, to.max(1) - 1),
        Edge::Hard => (z.hard, to),
    };
    let keys = matches!(edge, Edge::Low | Edge::High);
    // One above or below another only moves with those over the same keys.
    let part: Vec<usize> = (0..zones.len())
        .filter(|&j| {
            let o = &zones[j];
            let (a, b) = if keys { (o.lo, o.hi) } else { (o.soft, o.hard) };
            (keys || (o.lo <= hi && o.hi >= lo)) && (b == was || a == was + 1)
        })
        .collect();
    // None gets thinner than one.
    let mut to = to.min(126);
    for &j in &part {
        let o = &zones[j];
        let (a, b) = if keys { (o.lo, o.hi) } else { (o.soft, o.hard) };
        if b == was {
            to = to.max(a);
        } else {
            to = to.min(b - 1);
        }
    }
    for j in part {
        let o = &mut zones[j];
        let (a, b) = if keys { (&mut o.lo, &mut o.hi) } else { (&mut o.soft, &mut o.hard) };
        if *b == was {
            *b = to;
        } else {
            *a = to + 1;
        }
    }
}

/// The key a chopped recording's first piece is on, and the most pieces it has.
pub const FIRST: u8 = 60;
pub const PIECES: usize = 16;

/// Where to cut a recording into `n` pieces (None: as many as it seems to have), in seconds:
/// at its loudest beginnings, and halfway along the longest pieces if there aren't enough.
pub fn chop(audio: &[f32], rate: f64, n: Option<usize>) -> Vec<f32> {
    let secs = audio.len() as f64 / 2.0 / rate;
    let near = |t: f64, by: f64| {
        let (a, b) = (((t * rate) as usize) * 2, (((t + by) * rate) as usize) * 2);
        audio[a.min(audio.len())..b.min(audio.len())].iter().fold(0f32, |m, x| m.max(x.abs()))
    };
    // The first piece is from the very start, so what begins there isn't a cut.
    let mut hits: Vec<f64> = crate::edit::onsets(audio, rate).into_iter().filter(|t| *t > 0.06).collect();
    let n = n.unwrap_or(if hits.is_empty() { 8 } else { hits.len() + 1 }).clamp(1, PIECES);
    hits.sort_by(|a, b| near(*b, 0.05).total_cmp(&near(*a, 0.05)));
    hits.truncate(n - 1);
    // A touch early, so the start of each is whole.
    let mut cuts: Vec<f64> = std::iter::once(0.0).chain(hits.into_iter().map(|t| (t - 0.006).max(0.0))).collect();
    cuts.sort_by(f64::total_cmp);
    while cuts.len() < n {
        let end = |i: usize| cuts.get(i + 1).copied().unwrap_or(secs);
        let Some(i) = (0..cuts.len()).max_by(|a, b| (end(*a) - cuts[*a]).total_cmp(&(end(*b) - cuts[*b]))) else {
            break;
        };
        let mid = (cuts[i] + end(i)) / 2.0;
        cuts.insert(i + 1, mid);
    }
    cuts.into_iter().map(|t| t as f32).collect()
}

// ---- variations

struct Dice(u64);

impl Dice {
    /// 0 .. 1
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    /// -1 .. 1
    fn sway(&mut self) -> f32 {
        self.roll() * 2.0 - 1.0
    }
}

/// How loud an instrument is, played a little.
fn loudness(inst: &Instrument) -> f32 {
    let a = crate::preview::raw(inst.clone(), 24000.0);
    (a.iter().map(|x| x * x).sum::<f32>() / a.len().max(1) as f32).sqrt()
}

/// A cousin of a sound: what shapes it most, moved by chance, and as loud as it was. The same
/// `seed` gives the same one.
pub fn surprise(inst: &Instrument, seed: u64) -> Instrument {
    if matches!(inst, Instrument::Plugin { .. } | Instrument::Gear { .. }) {
        return inst.clone();
    }
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let was = loudness(inst);
    for _ in 0..6 {
        let mut new = inst.clone();
        // Its id, how far as octaves, how far as a part of its range.
        let mut turn = |id: &str, octaves: f32, part: f32| {
            let Some(p) = crate::params::instrument(inst).iter().find(|p| p.id == id) else { return };
            let v = inst.at(id, p.def);
            let v = v * 2f32.powf(dice.sway() * octaves) + dice.sway() * part * (p.max - p.min);
            new.set_value(id, v.clamp(p.min, p.max));
        };
        match inst {
            Instrument::Prism { .. } => {
                turn("a_position", 0.0, 0.5);
                turn("a_warp", 0.0, 0.2);
                turn("a_detune", 1.0, 0.0);
                turn("a_width", 0.5, 0.0);
                turn("sub_level", 0.0, 0.2);
                turn("f1_cutoff", 1.5, 0.0);
                turn("f1_reso", 0.0, 0.2);
                turn("f1_drive", 0.0, 0.15);
                turn("env_attack", 1.0, 0.0);
                turn("env_decay", 1.0, 0.0);
                turn("env_release", 1.0, 0.0);
                turn("env2_decay", 1.0, 0.0);
                turn("lfo1_rate", 1.0, 0.0);
            }
            Instrument::Kit { .. } => {
                for n in 1..=16 {
                    turn(&format!("pad{n}.tune"), 0.0, 0.08);
                    turn(&format!("pad{n}.decay"), 0.8, 0.0);
                }
            }
            Instrument::Own { synth: crate::model::Synth::Bodies, .. } => {
                for (id, octaves, part) in [
                    ("ring", 1.0, 0.0),
                    ("bright", 0.0, 0.25),
                    ("stiff", 0.0, 0.3),
                    ("box", 0.0, 0.3),
                    ("where", 0.8, 0.0),
                    ("hard", 0.0, 0.3),
                    ("growl", 0.0, 0.15),
                ] {
                    turn(id, octaves, part);
                }
            }
            Instrument::Model { model, .. } => {
                // What's its own; how it comes and goes and how loud it is are as they were.
                for p in crate::params::main(inst).iter().filter(|p| !p.stepped()) {
                    match p.id.as_str() {
                        "level" | "env_attack" => {}
                        "env_release" => turn(&p.id, 0.6, 0.0),
                        // Its tones have to stay in tune with each other.
                        "frequency" if model == "fm" => {}
                        _ if p.log => turn(&p.id, 0.8, 0.0),
                        _ => turn(&p.id, 0.0, 0.25),
                    }
                }
            }
            Instrument::Own { .. } => {
                for t in 2..=4 {
                    turn(&format!("t{t}_decay"), 1.5, 0.0);
                    turn(&format!("{t}>1"), 0.0, 0.12);
                }
                turn("2>2", 0.0, 0.1);
                turn("bright", 0.6, 0.0);
                turn("env_release", 1.0, 0.0);
                // In whole steps, or it's out of tune with itself.
                let r = 1.0 + (dice.roll() * 7.0).floor();
                new.set_value("t2_ratio", r);
            }
            _ => {
                turn("cutoff", 2.0, 0.0);
                turn("resonance", 0.0, 0.25);
                turn("amp_attack", 1.5, 0.004);
                turn("amp_release", 1.5, 0.0);
                turn("fenv_amount", 0.0, 0.1);
                if inst.value("filter").or_else(|| crate::sounds::resting(inst, "filter")).unwrap_or(0.0) < 0.5 {
                    new.set_value("filter", 2.0);
                    new.set_value("cutoff", 700.0 * 2f32.powf(dice.roll() * 4.0));
                }
            }
        }
        let is = loudness(&new);
        if was < 1e-6 {
            return new;
        }
        // Near silent: not a sound to give anyone.
        if is < was * 0.05 {
            continue;
        }
        let gain = was / is;
        let id = if matches!(inst, Instrument::Prism { .. }) { "out_gain" } else { "volume" };
        if let Some(p) = crate::params::instrument(inst).iter().find(|p| p.id == id) {
            let v = inst.at(id, p.def) + 20.0 * gain.log10();
            new.set_value(id, v.clamp(p.min, p.max));
        }
        return new;
    }
    inst.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, secs: f64) -> Vec<f32> {
        let quiet = vec![0f32; 48000];
        let mut v = quiet.clone();
        for i in 0..(secs * 48000.0) as usize {
            let p = i as f64 / 48000.0 * hz * std::f64::consts::TAU;
            let x = (0.3 * (p.sin() + 0.4 * (2.0 * p).sin())) as f32;
            v.extend([x, x]);
        }
        v.extend(quiet);
        v
    }

    fn zone(name: &str, note: f32, loud: f32) -> Zone {
        let path = format!("{name}.wav");
        Zone { path, name: name.into(), note, lo: 0, hi: 127, soft: 0, hard: 127, loud }
    }

    #[test]
    fn a_files_name_says_its_note() {
        for (name, note) in [
            ("Piano C4", Some(60)),
            ("piano_c#3_soft", Some(49)),
            ("A0", Some(21)),
            ("Bb2 long", Some(46)),
            ("Cello-Fs3-v2", Some(54)),
            ("Bass 1", None),
            ("Sample 12", None),
            ("Dog", None),
            ("D-1", Some(2)),
        ] {
            assert_eq!(note_in(name), note, "{name}");
        }
        // Its sound says which octave, and which note when the name's plainly wrong.
        assert_eq!(which_note("Piano C4", Some(72.1)), 72.1);
        assert_eq!(which_note("Piano C4", Some(65.0)), 60.0);
        assert_eq!(which_note("Hum", Some(57.2)), 57.2);
        assert_eq!(which_note("Hum", None), 60.0);
    }

    #[test]
    fn recordings_share_out_the_keys() {
        let mut z = vec![
            zone("high", 72.0, -3.0),
            zone("mid loud", 60.0, -2.0),
            zone("low", 48.2, -3.0),
            zone("mid soft", 59.8, -20.0),
        ];
        spread(&mut z, false);
        let at: Vec<_> = z.iter().map(|z| (z.name.as_str(), z.lo, z.hi, z.soft, z.hard)).collect();
        assert_eq!(
            at,
            [
                ("low", 0, 54, 0, 127),
                ("mid soft", 55, 66, 0, 63),
                ("mid loud", 55, 66, 64, 127),
                ("high", 67, 127, 0, 127)
            ]
        );
        // Every key at every strength is one's, and only one's.
        let one = |z: &[Zone]| {
            (0..128u32).all(|k| {
                (0..128u32).all(|v| {
                    z.iter()
                        .filter(|z| {
                            (z.lo as u32..=z.hi as u32).contains(&k) && (z.soft as u32..=z.hard as u32).contains(&v)
                        })
                        .count()
                        == 1
                })
            })
        };
        assert!(one(&z));
        // A side moved takes those it touches with it, and squashes none away.
        move_edge(&mut z, 0, Edge::High, 50);
        assert_eq!((z[0].hi, z[1].lo, z[2].lo), (50, 51, 51));
        move_edge(&mut z, 1, Edge::Hard, 100);
        assert_eq!((z[1].hard, z[2].soft), (100, 101));
        move_edge(&mut z, 3, Edge::Low, 0);
        assert_eq!((z[1].lo, z[1].hi, z[2].hi, z[3].lo), (51, 51, 51, 52));
        move_edge(&mut z, 0, Edge::Low, 9);
        move_edge(&mut z, 3, Edge::High, 9);
        assert!(one(&z), "{z:?}");
        spread(&mut z, true);
        assert_eq!((z[1].soft, z[1].hard, z[2].soft, z[2].hard), (0, 127, 0, 127));
    }

    #[test]
    fn a_recording_is_trimmed_and_its_note_found() {
        for (hz, note) in [(220.0, 57.0f32), (98.0, 43.0), (660.0, 76.0)] {
            let (a, n) = prepare(&tone(hz, 1.0), 48000.0).unwrap();
            let secs = a.len() as f64 / 96000.0;
            assert!((1.0..1.1).contains(&secs), "{secs}");
            assert!((n.unwrap() - note).abs() < 0.15, "{hz}: {n:?}");
        }
        // Noise has no note, and silence is nothing.
        let mut d = Dice(7);
        let noise: Vec<f32> = (0..96000).map(|_| d.sway()).collect();
        assert_eq!(prepare(&noise, 48000.0).unwrap().1, None);
        assert!(prepare(&[0.0; 9600], 48000.0).is_none());
    }

    #[test]
    fn a_recording_plays_in_tune_up_and_down() {
        let dir = std::env::temp_dir().join(format!("prismo-mine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, n) = prepare(&tone(233.0, 2.0), 48000.0).unwrap();
        let path = free_path(&dir, "Hum");
        crate::pool::write_wav(&path, &a, 48000).unwrap();
        for hold in [false, true] {
            let mut inst = from_recording("Hum", &path, n);
            if let Instrument::Sampler { sample: Some(r), .. } = &mut inst {
                r.hold = hold;
            }
            for key in [45u8, 57, 69] {
                let mut r = crate::instrument::Running::new(&inst, 48000.0).unwrap();
                r.note_on(key, 0.8);
                let mut out = vec![0f32; 2 * 48000 * 6];
                for b in out.chunks_mut(512) {
                    let n = b.len() / 2;
                    r.render_add(b, n);
                }
                let at = |s: f64| {
                    let i = (s * 48000.0) as usize * 2;
                    out[i..i + 8192].chunks_exact(2).map(|f| f[0]).collect::<Vec<f32>>()
                };
                let hz = crate::ui::yin(&at(0.5), 48000.0).unwrap();
                let got = 69.0 + 12.0 * (hz / 440.0).log2();
                assert!((got - key as f32).abs() < 0.15, "{key}: {got}");
                // Held on past its end, or not.
                let late = at(5.5).iter().fold(0f32, |m, x| m.max(x.abs()));
                assert_eq!(late > 0.01, hold, "{key}: {late}");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_recording_is_chopped_where_things_start() {
        // Four hits, each its own note, at uneven times.
        let starts = [0.0, 0.5, 0.8, 1.4];
        let mut v = vec![0f32; 96000 * 2];
        for (k, s) in starts.iter().enumerate() {
            for i in 0..9600 {
                let t = i as f32 / 48000.0;
                let x = (t * [220.0, 330.0, 440.0, 550.0][k] * std::f32::consts::TAU).sin() * (-t * 18.0).exp() * 0.8;
                let at = (s * 48000.0) as usize + i;
                v[at * 2] += x;
                v[at * 2 + 1] += x;
            }
        }
        let c = chop(&v, 48000.0, None);
        assert_eq!(c.len(), 4, "{c:?}");
        assert!(c.iter().zip(starts).all(|(a, b)| (*a as f64 - b).abs() < 0.03), "{c:?}");
        for n in 1..=PIECES {
            let c = chop(&v, 48000.0, Some(n));
            assert!(c.len() == n && c.windows(2).all(|w| w[1] > w[0]), "{n}: {c:?}");
        }
        // Each key plays its own piece, at its own pitch, and no other key plays anything.
        let dir = std::env::temp_dir().join(format!("prismo-chop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = free_path(&dir, "Hits");
        crate::pool::write_wav(&path, &v, 48000).unwrap();
        let mut inst = from_recording("Hits", &path, None);
        if let Instrument::Sampler { sample: Some(r), .. } = &mut inst {
            r.chops = c;
        }
        for (k, want) in [220.0f32, 330.0, 440.0, 550.0, 0.0].into_iter().enumerate() {
            let mut r = crate::instrument::Running::new(&inst, 48000.0).unwrap();
            r.note_on(FIRST + k as u8, 0.9);
            let mut out = vec![0f32; 8192];
            r.render_add(&mut out, 4096);
            let mono: Vec<f32> = out.chunks_exact(2).skip(400).map(|f| f[0]).collect();
            match crate::ui::yin(&mono, 48000.0) {
                Some(hz) => assert!((hz - want).abs() < want * 0.02, "{k}: {hz}"),
                None => assert_eq!(want, 0.0, "{k}"),
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_surprise_is_new_heard_and_as_loud() {
        for inst in [
            Instrument::prism(Some("Reese")),
            Instrument::prism(Some("Deep sub")),
            Instrument::prism(None),
            Instrument::kit(),
            Instrument::sampler("Keys"),
            Instrument::sampler("Choir"),
        ] {
            let was = loudness(&inst);
            for seed in 1..6 {
                let s = surprise(&inst, seed);
                assert!(s != inst && s.same_base(&inst), "{}", inst.label());
                assert_eq!(s, surprise(&inst, seed));
                let db = 20.0 * (loudness(&s) / was).log10();
                assert!(db.abs() < 1.5, "{} {seed}: {db} dB", inst.label());
            }
        }
    }
}
