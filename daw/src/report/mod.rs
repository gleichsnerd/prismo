// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a song sounds like, for whoever can't hear it: a script, a program, or somebody looking for what's
//! wrong. The song's played once, to nobody, with an ear on each track (`ear.rs`). What they heard is put
//! together with what's written in the song: here as facts, in `words.rs` as sentences, in `faults.rs` as what
//! might be worth a listen, in `picture.rs` as a picture, and in `against.rs` beside another song.

pub mod against;
mod ear;
mod faults;
pub mod picture;
mod words;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use serde::Serialize;

use crate::audio::{self, Listened};
use crate::load::Song;
use crate::model::{Instrument, Kind, MASTER, Set, Track};
use crate::patterns::{self, Harmony};
use crate::time;

use ear::{Bands, Ear, HOP, Tools};
pub use faults::{Fault, What};

/// How long the end of a song is listened to after its last note, in seconds.
const RINGS: f64 = 2.0;
/// Bars to a part, in a song whose parts have no names.
const PART: u32 = 8;

/// Bars of a song, by their numbers as they're said: the first is 1, and the last is one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Bars {
    pub from: u32,
    pub to: u32,
}

impl Bars {
    /// "9-16", or "9".
    pub fn read(said: &str) -> Option<Bars> {
        let (from, to) = said.split_once('-').unwrap_or((said, said));
        let bars = Bars { from: from.trim().parse().ok()?, to: to.trim().parse().ok()? };
        (bars.from >= 1 && bars.to >= bars.from).then_some(bars)
    }

    fn has(self, bar: u32) -> bool {
        (self.from..=self.to).contains(&bar)
    }
}

/// How much of a sound is where, in dB: 0 is as loud as a file can be.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Spectrum {
    /// Under 60 Hz
    pub sub: f32,
    /// 60 to 150 Hz
    pub bass: f32,
    /// 150 to 500 Hz
    pub low_mids: f32,
    /// 500 to 2000 Hz
    pub mids: f32,
    /// 2000 to 6000 Hz
    pub high_mids: f32,
    /// Over 6000 Hz
    pub highs: f32,
}

/// Where each of those ends, in Hz.
const ENDS: [f64; 6] = [60.0, 150.0, 500.0, 2000.0, 6000.0, f64::MAX];

impl Spectrum {
    fn of(b: &Bands) -> Spectrum {
        let mut all = [0f32; 6];
        for (i, p) in b.iter().enumerate() {
            let hz = ear::edge(i as f64 + 0.5);
            all[ENDS.iter().position(|e| hz < *e).unwrap_or(5)] += p;
        }
        let [sub, bass, low_mids, mids, high_mids, highs] = all.map(|p| tenth(ear::db(p)));
        Spectrum { sub, bass, low_mids, mids, high_mids, highs }
    }

    /// Each with what it's called.
    pub fn named(&self) -> [(&'static str, f32); 6] {
        [
            ("sub (under 60 Hz)", self.sub),
            ("bass (60 to 150 Hz)", self.bass),
            ("low mids (150 to 500 Hz)", self.low_mids),
            ("mids (500 Hz to 2 kHz)", self.mids),
            ("high mids (2 to 6 kHz)", self.high_mids),
            ("highs (over 6 kHz)", self.highs),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    pub name: String,
    pub bars: Bars,
    pub seconds: f64,
    /// Beats a minute, as it begins and as it ends.
    pub tempo: [f64; 2],
    pub meter: String,
    pub key: Option<String>,
    /// LUFS. None: there's nothing to hear.
    pub loudness: Option<f32>,
    /// dB: over 0 is more than a file can hold.
    pub peak: Option<f32>,
    /// How much of it is different on the two sides: 0 is mono, and 1 has nothing in the middle.
    pub width: Option<f32>,
    pub spectrum: Spectrum,
    pub parts: Vec<Part>,
    pub tracks: Vec<Heard>,
    /// What might be worth a listen.
    pub check: Vec<Fault>,
    /// What the song has that couldn't be loaded: it isn't in any of this.
    pub missing: Vec<String>,
}

/// A part of the song.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Part {
    pub name: String,
    pub bars: Bars,
    pub loudness: Option<f32>,
    pub peak: Option<f32>,
    pub spectrum: Spectrum,
    /// The tracks that can be heard in it.
    pub tracks: Vec<String>,
    /// Its chords, a bar at a time. None: there isn't one, or it can't be told.
    pub chords: Vec<Option<String>>,
}

/// A track, by itself: after its effects and its fader, with the master's left out.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Heard {
    pub id: u64,
    pub name: String,
    /// "instrument" or "audio"
    pub kind: String,
    pub sound: Option<String>,
    pub effects: Vec<String>,
    pub fader: f32,
    pub muted: bool,
    /// Notes written in its clips, with those that go round counted once.
    pub notes: usize,
    pub loudness: Option<f32>,
    pub peak: Option<f32>,
    pub width: Option<f32>,
    pub spectrum: Spectrum,
    /// How much louder it is than Balance would have it. None: Balance leaves it alone.
    pub over_balance: Option<f32>,
    /// The bars it can be heard in.
    pub plays: Vec<Bars>,
}

fn tenth(x: f32) -> f32 {
    (x * 10.0).round() / 10.0
}

/// A bar of the song, and the frames of it.
#[derive(Clone, Copy)]
struct Bar {
    /// Its number, as it's said
    n: u32,
    beat: f64,
    from: usize,
    to: usize,
}

/// A song that's been listened to.
pub struct Listening {
    set: Set,
    pool: crate::pool::Pool,
    missing: Vec<String>,
    rate: f64,
    bars: Vec<Bar>,
    parts: Vec<(String, Bars)>,
    /// The whole song, then each track that plays.
    whole: Ear,
    tracks: Vec<(u64, Ear)>,
    /// When each track's notes begin, in frames.
    notes: HashMap<u64, Vec<usize>>,
}

/// An ear, what it hasn't listened to yet, and how much louder the groups it's in make it.
struct Waiting {
    id: u64,
    ear: Ear,
    sound: Vec<f32>,
    groups: f32,
}

/// Several ears at once, each on what's waiting for it.
fn catch_up(all: &mut [Waiting], tools: &Tools) {
    let each = all.len().div_ceil(crate::cores::available().max(1)).max(1);
    std::thread::scope(|s| {
        for some in all.chunks_mut(each) {
            s.spawn(|| {
                for w in some {
                    w.sound.iter_mut().for_each(|x| *x *= w.groups);
                    w.ear.hear(&w.sound, tools);
                    w.sound.clear();
                }
            });
        }
    });
}

impl Listening {
    /// Listen to a song, or to some bars of it. (It's played from the beginning even so, for what rings on into
    /// them.)
    pub fn to(song: Song, only: Option<Bars>) -> Result<Listening, String> {
        let Song { set, pool, lost } = song;
        let rate = pool.rate;
        let last = time::bar_of(&set, (set.length() - 1e-6).max(0.0)).0 + 1;
        let some = only.unwrap_or(Bars { from: 1, to: last });
        if some.from > last {
            return Err(format!("there's no bar {}: the song has {last}", some.from));
        }
        let some = Bars { to: some.to.min(last), ..some };
        let frame = |beat: f64| (set.seconds(beat) * rate).round() as usize;
        let ring = if some.to == last { (RINGS * rate) as usize } else { 0 };
        let bars: Vec<Bar> = (some.from..=some.to)
            .map(|n| {
                let beat = time::bar_start(&set, n - 1);
                Bar { n, beat, from: frame(beat), to: frame(time::bar_start(&set, n)) }
            })
            .collect();
        let parts = parts(&set, some);
        let from = bars[0].from;
        let starts: Vec<usize> = parts.iter().map(|p| bars[(p.1.from - some.from) as usize].from).collect();
        let tools = Tools::new(rate);
        let plays = |t: &&Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        let mut ears: Vec<Waiting> = std::iter::once(MASTER)
            .chain(set.tracks.iter().filter(plays).map(|t| t.id))
            .map(|id| {
                let above = set.up_from(id).skip(1).map(|g| if g.volume <= -60.0 { -200.0 } else { g.volume });
                let groups = if id == MASTER { 1.0 } else { 10f32.powf(above.sum::<f32>() / 20.0) };
                Waiting { id, ear: Ear::new(rate, from, &starts), sound: vec![], groups }
            })
            .collect();
        let mut notes: HashMap<u64, Vec<usize>> = HashMap::new();
        let frames = bars.last().map_or(0, |b| b.to) + ring;
        let mut waiting = 0;
        let mut missing = audio::listen(&set, &pool, rate, frames, |heard| match heard {
            Listened::Note(id, at) => notes.entry(id).or_default().push(at),
            Listened::Sound(id, x) => {
                if let Some(w) = ears.iter_mut().find(|w| w.id == id) {
                    w.sound.extend_from_slice(x);
                }
                waiting += x.len();
                // A few seconds at a time, however many tracks there are.
                if waiting > rate as usize * 4 * ears.len() {
                    waiting = 0;
                    catch_up(&mut ears, &tools);
                }
            }
        });
        catch_up(&mut ears, &tools);
        ears.iter_mut().for_each(|w| w.ear.end(&tools));
        missing.splice(0..0, lost);
        let mut ears = ears.into_iter().map(|w| (w.id, w.ear));
        let whole = ears.next().expect("the master's always there").1;
        let tracks = ears.collect();
        Ok(Listening { set, pool, missing, rate, bars, parts, whole, tracks, notes })
    }

    fn track(&self, id: u64) -> &Track {
        self.set.track(id).expect("it's one of the song's")
    }

    /// The frames of some bars, from the first there is.
    fn frames(&self, bars: Bars) -> (usize, usize) {
        let start = self.bars[0].from;
        let of = |n: u32| &self.bars[((n - self.bars[0].n) as usize).min(self.bars.len() - 1)];
        (of(bars.from).from - start, of(bars.to).to - start)
    }

    /// What an ear kept of those bars, of what it keeps this often (in seconds). The last bar has what rings on
    /// after it.
    fn during<'a, T>(&self, all: &'a [T], every: f64, bars: Bars) -> &'a [T] {
        let (from, to) = self.frames(bars);
        let at = |f: usize| ((f as f64 / self.rate / every).round() as usize).min(all.len());
        let last = bars.to == self.bars[self.bars.len() - 1].n;
        &all[at(from)..if last { all.len() } else { at(to) }]
    }

    fn looks<'a>(&self, ear: &'a Ear, bars: Bars) -> &'a [Bands] {
        self.during(&ear.looks, HOP as f64 / self.rate, bars)
    }

    /// How much of each band there is in some bars, on the whole.
    fn bands(&self, ear: &Ear, bars: Bars) -> Bands {
        mean(self.looks(ear, bars))
    }

    fn peak(&self, ear: &Ear, bars: Bars) -> Option<f32> {
        let top = self.during(&ear.tops, ear::STEP, bars).iter().fold(0f32, |m, x| m.max(*x));
        (top > 0.001).then(|| tenth(20.0 * top.log10()))
    }

    fn width(&self, ear: &Ear, bars: Bars) -> Option<f32> {
        let sides = self.during(&ear.sides, ear::STEP, bars);
        let (all, one) = sides.iter().fold((0.0, 0.0), |a, s| (a.0 + s.0, a.1 + s.1));
        (all > 1e-6).then(|| ((1.0 - one / all).clamp(0.0, 1.0) * 100.0).round() / 100.0)
    }

    fn all(&self) -> Bars {
        Bars { from: self.bars[0].n, to: self.bars[self.bars.len() - 1].n }
    }

    /// Whether anything's to be heard of a track in a bar.
    fn sounds(&self, ear: &Ear, bar: u32) -> bool {
        // (The last step may have the very start of the next bar in it, and a kick's enough to be heard.)
        let sides = self.during(&ear.sides, ear::STEP, Bars { from: bar, to: bar });
        let sides = &sides[..sides.len().saturating_sub(1)];
        sides.iter().map(|s| s.0).sum::<f32>() / sides.len().max(1) as f32 > ear.least
    }

    pub fn report(&self) -> Report {
        let all = self.all();
        let balance: HashMap<u64, f32> =
            crate::balance::balance(&self.set, &self.pool, self.rate as u32).into_iter().collect();
        let (first, last) = (self.bars[0], self.bars[self.bars.len() - 1]);
        let (num, den) = time::meter_at_bar(&self.set, first.n - 1);
        let tempo = |beat: f64| (time::tempo_at(&self.set, beat) * 100.0).round() / 100.0;
        Report {
            name: self.set.name.clone(),
            bars: all,
            seconds: ((last.to - first.from) as f64 / self.rate * 10.0).round() / 10.0,
            tempo: [tempo(first.beat), tempo(time::bar_start(&self.set, last.n) - 1e-6)],
            meter: format!("{num}/{den}"),
            key: Harmony::of(&self.set, 0.0).map(|h| h.key_name()),
            loudness: self.whole.loudness().map(tenth),
            peak: self.peak(&self.whole, all),
            width: self.width(&self.whole, all),
            spectrum: Spectrum::of(&self.bands(&self.whole, all)),
            parts: (0..self.parts.len()).map(|i| self.part(i)).collect(),
            tracks: self.tracks.iter().map(|(id, ear)| self.heard(*id, ear, &balance)).collect(),
            check: faults::find(self),
            missing: self.missing.clone(),
        }
    }

    fn part(&self, i: usize) -> Part {
        let (name, bars) = self.parts[i].clone();
        let in_it = |ear: &Ear| (bars.from..=bars.to).any(|b| self.sounds(ear, b));
        Part {
            name,
            bars,
            loudness: self.whole.loudness_in(i).map(tenth),
            peak: self.peak(&self.whole, bars),
            spectrum: Spectrum::of(&self.bands(&self.whole, bars)),
            tracks: self.tracks.iter().filter(|t| in_it(&t.1)).map(|t| self.track(t.0).name.clone()).collect(),
            chords: chords(&self.set, bars),
        }
    }

    fn heard(&self, id: u64, ear: &Ear, balance: &HashMap<u64, f32>) -> Heard {
        let (t, all) = (self.track(id), self.all());
        let effect = |d: &crate::model::Device| {
            let name = crate::devices::spec(&d.kind).map_or(d.kind.as_str(), |s| s.name);
            if d.on { name.to_string() } else { format!("{name} (off)") }
        };
        let written = (t.kind == Kind::Instrument).then(|| t.instrument.label());
        Heard {
            id,
            name: t.name.clone(),
            kind: if t.kind == Kind::Audio { "audio" } else { "instrument" }.into(),
            sound: written.map(|label| match &t.instrument {
                Instrument::Plugin { name, .. } => name.clone(),
                _ => label,
            }),
            effects: t.devices.iter().map(effect).collect(),
            fader: tenth(t.volume),
            muted: self.set.muted(id),
            notes: t.clips.iter().filter(|c| !c.mute).map(|c| c.notes.len()).sum(),
            loudness: ear.loudness().map(tenth),
            peak: self.peak(ear, all),
            width: self.width(ear, all),
            spectrum: Spectrum::of(&self.bands(ear, all)),
            over_balance: balance.get(&id).map(|to| tenth(t.volume - to)),
            plays: runs(self.bars.iter().map(|b| b.n).filter(|b| self.sounds(ear, *b)), 0),
        }
    }
}

fn mean(looks: &[Bands]) -> Bands {
    let n = looks.len().max(1) as f32;
    std::array::from_fn(|b| looks.iter().map(|l| l[b]).sum::<f32>() / n)
}

/// Bars that come one after another, together: with so many between two of them at most.
fn runs(bars: impl Iterator<Item = u32>, between: u32) -> Vec<Bars> {
    let mut all: Vec<Bars> = vec![];
    for b in bars {
        match all.last_mut() {
            Some(r) if b <= r.to + 1 + between => r.to = b,
            _ => all.push(Bars { from: b, to: b }),
        }
    }
    all
}

/// The song's parts, by its markers: or if there are none, so many bars at a time.
fn parts(set: &Set, some: Bars) -> Vec<(String, Bars)> {
    let mut starts: Vec<(u32, String)> = set
        .markers
        .iter()
        .map(|m| (time::bar_of(set, m.beat.max(0.0) + 1e-6).0 + 1, m.name.clone()))
        .filter(|m| m.0 <= some.to)
        .collect();
    starts.sort_by_key(|s| s.0);
    // Of two in a bar, the later.
    starts.reverse();
    starts.dedup_by_key(|s| s.0);
    starts.reverse();
    if starts.is_empty() {
        starts = (some.from..=some.to).step_by(PART as usize).map(|b| (b, String::new())).collect();
    }
    if starts[0].0 > some.from {
        starts.insert(0, (some.from, "Start".into()));
    }
    let ends: Vec<u32> = starts.iter().skip(1).map(|s| s.0 - 1).chain([some.to]).collect();
    let within = |((from, name), to): ((u32, String), u32)| {
        (to >= some.from).then_some((name, Bars { from: from.max(some.from), to }))
    };
    starts.into_iter().zip(ends).filter_map(within).collect()
}

/// The chord in each of some bars, by what's written: of the tracks that have chords, or of them all if none
/// does.
fn chords(set: &Set, bars: Bars) -> Vec<Option<String>> {
    use crate::edit::Role;
    let sung = |t: &&Track| t.kind == Kind::Instrument && crate::edit::role(t) != Role::Drums && !set.muted(t.id);
    let (bed, rest): (Vec<&Track>, Vec<&Track>) =
        set.tracks.iter().filter(sung).partition(|t| crate::edit::role(t) == Role::Bed);
    let clips = |of: &[&'_ Track]| -> Vec<crate::model::Clip> {
        of.iter().flat_map(|t| t.clips.iter().filter(|c| !c.mute).cloned()).collect()
    };
    let (bed, rest) = (clips(&bed), clips(&rest));
    let within = |clips: &[crate::model::Clip], n: u32| {
        let clips: Vec<_> = clips.iter().collect();
        let (much, low) = patterns::heard(&clips, time::bar_start(set, n - 1), time::bar_start(set, n));
        chord(&much, low?)
    };
    let both: Vec<_> = bed.iter().chain(&rest).cloned().collect();
    (bars.from..=bars.to).map(|n| within(&bed, n).or_else(|| within(&both, n))).collect()
}

/// What chord it is, with so much of each of the twelve notes, and this one the lowest.
fn chord(much: &[f64; 12], low: u8) -> Option<String> {
    let sum: f64 = much.iter().sum();
    let up = |k: usize| low + ((k + 12 - low as usize % 12) % 12) as u8;
    // As it's written, passing notes aside.
    let mut keys: Vec<u8> = (0..12).filter(|k| much[*k] >= sum * 0.08).map(up).collect();
    keys.sort();
    if let Some(name) = crate::chords::name(&keys) {
        return Some(name);
    }
    // Or the plain one that most of it's in.
    let of = |root: usize, minor: bool| {
        let third = much[(root + if minor { 3 } else { 4 }) % 12];
        let (first, fifth) = (much[root], much[(root + 7) % 12]);
        (first > 0.0 && third > 0.0).then_some((first + third + fifth) / sum)
    };
    let all = (0..12).flat_map(|r| [(r, false), (r, true)]);
    let (share, root, minor) = all
        .filter_map(|(r, m)| Some((of(r, m)?, r, m)))
        .fold((0.0, 0, false), |best, x| if x.0 > best.0 + 1e-9 { x } else { best });
    let kind = if minor { "minor" } else { "major" };
    (share >= 0.75).then(|| format!("{} {kind}", crate::ui::roll::NAMES[root]))
}
