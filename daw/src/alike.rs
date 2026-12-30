// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Which sounds sound like one another, by listening to them and not by what they're called.
//!
//! A sound is boiled down to a print: how much there is of each part of hearing's range, from the moment it
//! begins to a couple of seconds on, and how long, how busy and how noisy it is. Two sounds are as alike as
//! their prints are near. A print's small and quickly compared, but making one means reading the file, so
//! those that have been made are kept.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, MutexGuard};

use rustfft::num_complex::Complex;

use crate::library::Going;

/// As much of a sound as is listened to, in seconds.
pub const LISTEN: f64 = 10.0;
/// Bands, each a little under half an octave.
const BANDS: usize = 20;
const LOWEST: f64 = 40.0;
const HIGHEST: f64 = 16000.0;
/// Where each moment of a sound ends, in seconds from its beginning. A drum's mostly over by the third.
const MOMENTS: [f64; 6] = [0.025, 0.07, 0.16, 0.35, 0.8, 2.0];
/// What's this far under the loudest there is (dB) counts as nothing.
const FLOOR: f32 = 60.0;
/// After the moments: all of it together, then its length, how busy it is, and how noisy as it begins and
/// after.
const WHOLE: usize = MOMENTS.len() * BANDS;
const REST: usize = WHOLE + BANDS;
const SIZE: usize = REST + 4;

/// What a sound's like.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Print([u8; SIZE]);

impl Print {
    /// Listen to a sound (interleaved, so many channels to a frame). None: there's nothing to hear in it.
    pub fn of(x: &[f32], channels: usize, rate: f64) -> Option<Print> {
        let channels = channels.max(1);
        let mono: Vec<f32> = x
            .chunks_exact(channels)
            .take((LISTEN * rate) as usize)
            .map(|f| f.iter().sum::<f32>() / channels as f32)
            .map(|v| if v.is_finite() { v } else { 0.0 })
            .collect();
        let peak = mono.iter().fold(0f32, |m, v| m.max(v.abs()));
        if peak < 1e-4 {
            return None;
        }
        // From where it begins, however long the file waits first.
        let first = mono.iter().position(|v| v.abs() > peak * 0.02)?;
        let x = &mono[first.saturating_sub((rate * 0.001) as usize)..];

        let mut out = [0u8; SIZE];
        let mut ear = Ear::new(rate);
        let mut moments = [[0f32; BANDS]; MOMENTS.len()];
        let mut noisy = [0f32; 2];
        let mut from = 0.0;
        for (i, (to, bands)) in MOMENTS.into_iter().zip(&mut moments).enumerate() {
            let noise;
            (*bands, noise) = ear.listen(x, from, to);
            if i < 2 {
                noisy[0] += noise / 2.0;
            } else if i < 4 {
                noisy[1] += noise / 2.0;
            }
            from = to;
        }
        write(&mut out[..WHOLE], moments.as_flattened());
        write(&mut out[WHOLE..REST], &ear.listen(x, 0.0, LISTEN).0);
        let (long, hits) = shape(x, rate);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        // Twice as long is as much of a difference anywhere from a click to all that's listened to.
        out[REST] = byte((long / 0.02).log2() / (LISTEN as f32 / 0.02).log2());
        out[REST + 1] = byte((hits as f32).log2() / 6.0);
        out[REST + 2] = byte(noisy[0]);
        out[REST + 3] = byte(noisy[1]);
        Some(Print(out))
    }

    /// How far it is from another: nothing if they're the same, and about 1 if they've nothing in common.
    pub fn from(&self, other: &Print) -> f32 {
        let apart = |a: usize, b: usize| -> f32 {
            let sum: u32 = self.0[a..b].iter().zip(&other.0[a..b]).map(|(x, y)| (x.abs_diff(*y) as u32).pow(2)).sum();
            sum as f32 / (b - a) as f32 / (255.0 * 255.0)
        };
        let moments: f32 = (0..MOMENTS.len()).map(|i| apart(i * BANDS, (i + 1) * BANDS) * MATTERS[i]).sum::<f32>();
        let rest: f32 = (0..4).map(|i| apart(REST + i, REST + i + 1) * COUNTS[i]).sum();
        let all = MATTERS.iter().sum::<f32>() + OVERALL + COUNTS.iter().sum::<f32>();
        ((moments + apart(WHOLE, REST) * OVERALL + rest) / all).sqrt()
    }
}

/// How much each moment matters, beside one another; then the sound as a whole; and its length, how busy it is
/// and how noisy.
const MATTERS: [f32; MOMENTS.len()] = [1.0, 1.0, 1.0, 0.8, 0.6, 0.4];
const OVERALL: f32 = 1.5;
const COUNTS: [f32; 4] = [1.5, 1.5, 0.7, 0.7];

/// Powers as bytes, from the loudest of them down to FLOOR.
fn write(to: &mut [u8], power: &[f32]) {
    let most = power.iter().copied().fold(1e-20, f32::max);
    for (b, p) in to.iter_mut().zip(power) {
        let under = 10.0 * (most / p.max(1e-20)).log10();
        *b = ((1.0 - under / FLOOR).max(0.0) * 255.0).round() as u8;
    }
}

/// Takes a stretch of sound apart into bands.
struct Ear {
    rate: f64,
    fft: Arc<dyn rustfft::Fft<f32>>,
    buf: Vec<Complex<f32>>,
    edges: [usize; BANDS + 1],
}

impl Ear {
    fn new(rate: f64) -> Ear {
        // Long enough to tell a low kick from a high one.
        let n = ((rate * 0.085) as usize).next_power_of_two().max(64);
        let edges = std::array::from_fn(|i| {
            let hz = LOWEST * (HIGHEST / LOWEST).powf(i as f64 / BANDS as f64);
            ((hz / rate * n as f64).round() as usize).clamp(1, n / 2)
        });
        Ear { rate, fft: rustfft::FftPlanner::new().plan_fft_forward(n), buf: vec![Complex::default(); n], edges }
    }

    /// How much there is in each band from one time to another, and how noisy that is (0: a pure tone).
    fn listen(&mut self, x: &[f32], from: f64, to: f64) -> ([f32; BANDS], f32) {
        let n = self.buf.len();
        let at = |s: f64| ((s * self.rate) as usize).min(x.len());
        let (from, to) = (at(from), at(to));
        let mut power = vec![0f32; n / 2];
        let long = (to - from).min(n);
        if long < 16 {
            return ([0.0; BANDS], 0.0);
        }
        // Half over one another, so nothing falls between two.
        let count = (to - from - long).div_ceil(long / 2) + 1;
        for k in 0..count {
            let start = (from + k * (long / 2)).min(to - long);
            for (i, b) in self.buf.iter_mut().enumerate() {
                let w = 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / long as f32).cos();
                *b = Complex::new(if i < long { x[start + i] * w } else { 0.0 }, 0.0);
            }
            self.fft.process(&mut self.buf);
            for (p, c) in power.iter_mut().zip(&self.buf) {
                *p += c.norm_sqr() / (count * long) as f32;
            }
        }
        let each: [f32; BANDS] = std::array::from_fn(|b| {
            let (lo, hi) = (self.edges[b], self.edges[b + 1].max(self.edges[b] + 1).min(n / 2));
            power.get(lo..hi).map_or(0.0, |p| p.iter().sum())
        });
        // Each a little into the ones beside it: a drum tuned a shade higher is still like it.
        let near = std::array::from_fn(|b| {
            let beside = |i: Option<usize>| i.and_then(|i| each.get(i)).copied().unwrap_or(0.0);
            0.25 * beside(b.checked_sub(1)) + 0.5 * each[b] + 0.25 * beside(Some(b + 1))
        });
        (near, noise(&power[self.edges[0]..self.edges[BANDS]]))
    }
}

/// How evenly a spectrum's spread: a hiss is, and a note isn't.
fn noise(power: &[f32]) -> f32 {
    let most = power.iter().copied().fold(0.0, f32::max);
    if most <= 0.0 {
        return 0.0;
    }
    let logs = power.iter().map(|p| (p / most).max(1e-6).ln()).sum::<f32>() / power.len() as f32;
    // From a millionth of the loudest, all through, to as loud as it all through.
    1.0 + logs / 1e6f32.ln()
}

/// How long it sounds for, in seconds, and how many times something begins in it.
fn shape(x: &[f32], rate: f64) -> (f32, usize) {
    let step = ((rate * 0.01) as usize).max(1);
    let loud: Vec<f32> =
        x.chunks(step).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let most = loud.iter().copied().fold(0.0, f32::max);
    let last = loud.iter().rposition(|l| *l > most * 0.01).unwrap_or(0) + 1;
    let (mut hits, mut since) = (1, 0);
    for i in 1..loud.len() {
        since += 1;
        let before = loud[i.saturating_sub(6)..i].iter().copied().fold(f32::MAX, f32::min);
        if loud[i] > most * 0.15 && loud[i] > before * 2.0 && since > 8 {
            (hits, since) = (hits + 1, 0);
        }
    }
    (last as f32 * 0.01, hits)
}

/// How loud a sound is at its loudest (dB, over a twentieth of a second), to put one in another's place.
pub fn loud(x: &[f32], channels: usize, rate: f64) -> f32 {
    let step = ((rate * 0.005) as usize).max(1) * channels.max(1);
    let each: Vec<f32> = x.chunks(step).map(|c| c.iter().map(|v| v * v).sum::<f32>() / step as f32).collect();
    // (Wherever it falls: a drum's over before long.)
    let most = (0..each.len()).map(|i| each[i..(i + 10).min(each.len())].iter().sum::<f32>() / 10.0);
    10.0 * most.fold(1e-12, f32::max).log10()
}

/// How alike, in words.
pub fn words(apart: f32) -> &'static str {
    match apart {
        d if d < 0.01 => "The same",
        d if d < 0.09 => "Very close",
        d if d < 0.15 => "Close",
        d if d < 0.22 => "A bit like it",
        _ => "Not much like",
    }
}

// ---- all the sounds there are

/// A file as it was when it was listened to; and what it's like, if it could be read.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Heard {
    size: u64,
    changed: u64,
    print: Option<Print>,
}

type All = HashMap<PathBuf, Heard>;

/// What every file that's been listened to is like.
pub struct Ears {
    /// The file they're kept in.
    kept: PathBuf,
    heard: Mutex<All>,
}

/// How a file of them begins. Another way of listening has another.
const HEAD: &[u8] = b"Prismo prints 1\n";
/// How many are listened to between one time they're kept and the next.
const KEEP_EVERY: usize = 2000;

impl Ears {
    pub fn new(kept: PathBuf) -> Ears {
        Ears { kept, heard: Default::default() }
    }

    fn all(&self) -> MutexGuard<'_, All> {
        self.heard.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How far each of these is from a sound; none for those that haven't been listened to, or can't be.
    pub fn apart<'a>(&self, from: &Print, files: impl Iterator<Item = &'a Path>) -> Vec<Option<f32>> {
        let all = self.all();
        files.map(|f| all.get(f)?.print.map(|p| p.from(from))).collect()
    }

    /// Listen to those of these that haven't been, or have changed since, in order, on some of the
    /// computer's cores.
    pub fn listen(&self, files: Vec<PathBuf>, going: &Going) {
        if self.all().is_empty()
            && let Some(all) = std::fs::read(&self.kept).ok().and_then(|b| read(&b))
        {
            *self.all() = all;
        }
        let new = |f: PathBuf| {
            if going.stop.load(Relaxed) {
                return None;
            }
            let m = std::fs::metadata(&f).ok()?;
            let since = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            let (size, changed) = (m.len(), since.map_or(0, |d| d.as_nanos() as u64));
            let known = self.all().get(&f).is_some_and(|h| (h.size, h.changed) == (size, changed));
            (!known).then_some((f, size, changed))
        };
        let want: Vec<_> = files.into_iter().filter_map(new).collect();
        going.of.store(want.len(), Relaxed);
        if want.is_empty() {
            return;
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        // One's left for the song that may be playing.
        let hands = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).clamp(1, 8);
        std::thread::scope(|s| {
            for _ in 0..hands {
                s.spawn(|| {
                    while !going.stop.load(Relaxed) {
                        let Some((f, size, changed)) = want.get(next.fetch_add(1, Relaxed)) else { break };
                        // (One that's damaged is no reason to stop at it.)
                        let print = std::panic::catch_unwind(|| print_of(f)).ok().flatten();
                        self.all().insert(f.clone(), Heard { size: *size, changed: *changed, print });
                        if (going.done.fetch_add(1, Relaxed) + 1).is_multiple_of(KEEP_EVERY) {
                            self.keep();
                        }
                    }
                });
            }
        });
        self.keep();
    }

    /// Write them down. (If they can't be, they're only listened to again another time.)
    fn keep(&self) {
        let to = &self.kept;
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let bytes = written(&self.all());
        if let Some(d) = to.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let part = to.with_extension("part");
        if std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, to)).is_err() {
            let _ = std::fs::remove_file(&part);
        }
    }
}

/// What a file sounds like.
fn print_of(f: &Path) -> Option<Print> {
    let file = std::fs::File::open(f).ok()?;
    let (x, channels, rate) =
        crate::pool::decode_some(Box::new(file), f.extension().and_then(|e| e.to_str()), LISTEN).ok()?;
    Print::of(&x, channels, rate)
}

fn written(all: &All) -> Vec<u8> {
    let mut out = HEAD.to_vec();
    for (path, h) in all {
        // (A name that isn't text is listened to again each time.)
        let Some(path) = path.to_str() else { continue };
        out.extend((path.len() as u32).to_le_bytes());
        out.extend(path.as_bytes());
        out.extend(h.size.to_le_bytes());
        out.extend(h.changed.to_le_bytes());
        out.push(h.print.is_some() as u8);
        out.extend(h.print.map_or([0; SIZE], |p| p.0));
    }
    out
}

/// None if it isn't one of ours, or was cut short.
fn read(b: &[u8]) -> Option<All> {
    let mut b = b.strip_prefix(HEAD)?;
    let mut all = All::new();
    let mut take = |n: usize| -> Option<&[u8]> {
        let (a, rest) = b.split_at_checked(n)?;
        b = rest;
        Some(a)
    };
    loop {
        let Some(n) = take(4) else { return Some(all) };
        let path = std::str::from_utf8(take(u32::from_le_bytes(n.try_into().ok()?) as usize)?).ok()?;
        let size = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let changed = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let there = take(1)? == [1];
        let print = Print(take(SIZE)?.try_into().ok()?);
        all.insert(path.into(), Heard { size, changed, print: there.then_some(print) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48000.0;

    /// A tone that falls from one pitch to another and dies away, with so much of a hiss in it.
    fn drum(from: f32, to: f32, secs: f32, hiss: f32, rate: f64) -> Vec<f32> {
        let (mut turn, mut seed) = (0f32, 1u32);
        (0..(secs as f64 * rate) as usize)
            .map(|i| {
                let t = i as f32 / rate as f32;
                turn += (to + (from - to) * (-t * 30.0).exp()) / rate as f32;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (seed >> 16) as f32 / 32768.0 - 1.0;
                let tone = (turn * std::f32::consts::TAU).sin();
                (tone * (1.0 - hiss) + noise * hiss) * (-t * 5.0 / secs).exp() * 0.8
            })
            .collect()
    }

    fn print(x: &[f32]) -> Print {
        Print::of(x, 1, RATE).unwrap()
    }

    #[test]
    fn a_kick_is_like_a_kick() {
        let kick = print(&drum(180.0, 50.0, 0.4, 0.02, RATE));
        let kick_2 = print(&drum(200.0, 55.0, 0.5, 0.03, RATE));
        let tom = print(&drum(260.0, 140.0, 0.5, 0.02, RATE));
        let snare = print(&drum(300.0, 190.0, 0.25, 0.6, RATE));
        let hat = print(&drum(9000.0, 9000.0, 0.06, 0.95, RATE));
        let d = |x: &Print| kick.from(x);
        assert_eq!(d(&kick), 0.0);
        let all = [&kick_2, &tom, &snare, &hat].map(d);
        assert!(all[0] < all[1] && all[1] < all[2].min(all[3]), "{all:?}");
        assert!(d(&kick_2) < 0.15 && d(&hat) > 0.3);
        assert_eq!(hat.from(&kick), d(&hat), "the same both ways");
    }

    /// How loud it is, how long the file waits first, its channels and its rate don't matter.
    #[test]
    fn the_same_sound_kept_otherwise() {
        let x = drum(180.0, 50.0, 0.4, 0.1, RATE);
        let is = print(&x);
        let near = |p: Print| assert!(is.from(&p) < 0.03, "{}", is.from(&p));
        near(print(&x.iter().map(|v| v * 0.05).collect::<Vec<_>>()));
        near(print(&[vec![0.0; 9000], x.clone()].concat()));
        near(Print::of(&x.iter().flat_map(|v| [*v, *v]).collect::<Vec<_>>(), 2, RATE).unwrap());
        near(Print::of(&drum(180.0, 50.0, 0.4, 0.1, 44100.0), 1, 44100.0).unwrap());
    }

    #[test]
    fn nothing_to_hear() {
        for x in [vec![], vec![0.0; 48000], vec![1e-6; 100]] {
            assert_eq!(Print::of(&x, 1, RATE), None);
        }
        // Next to nothing, and nonsense, are no trouble.
        for x in [vec![0.5], vec![0.5; 20], vec![f32::NAN, 0.3, f32::INFINITY, 0.2]] {
            assert!(Print::of(&x, 2, 8000.0).is_none_or(|p| p.from(&p) == 0.0));
        }
    }

    /// Each file's listened to once, until it changes; what's been heard is there the next time.
    #[test]
    fn heard_once() {
        let dir = std::env::temp_dir().join(format!("prismo-alike-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, x: Vec<f32>| {
            let x: Vec<f32> = x.into_iter().flat_map(|v| [v, v]).collect();
            crate::pool::write_wav(&dir.join(name), &x, 48000).unwrap();
        };
        write("kick.wav", drum(180.0, 50.0, 0.4, 0.02, RATE));
        write("hat.wav", drum(9000.0, 9000.0, 0.06, 0.95, RATE));
        std::fs::write(dir.join("broken.wav"), "not a sound").unwrap();
        let files = || ["kick.wav", "hat.wav", "broken.wav"].map(|n| dir.join(n)).to_vec();
        let listen = |ears: &Ears| {
            let going = Going::default();
            ears.listen(files(), &going);
            going.done.load(Relaxed)
        };
        let ears = Ears::new(dir.join("prints"));
        assert_eq!((listen(&ears), listen(&ears)), (3, 0));
        let kick = print(&drum(180.0, 50.0, 0.4, 0.02, RATE));
        let apart = |ears: &Ears| ears.apart(&kick, files().iter().map(|f| f.as_path()));
        let was = apart(&ears);
        assert!(was[0].unwrap() < 0.02 && was[1].unwrap() > 0.3 && was[2].is_none(), "{was:?}");
        let later = Ears::new(dir.join("prints"));
        assert_eq!((listen(&later), apart(&later)), (0, was));
        write("hat.wav", drum(180.0, 50.0, 0.4, 0.02, RATE));
        assert_eq!(listen(&later), 1);
        assert!(apart(&later)[1].unwrap() < 0.02);
        // What's been spoiled is only made again.
        let kept = std::fs::read(dir.join("prints")).unwrap();
        std::fs::write(dir.join("prints"), &kept[..kept.len() - 9]).unwrap();
        assert_eq!(listen(&Ears::new(dir.join("prints"))), 3);
        // Told to stop, it does.
        let going = Going::default();
        going.stop.store(true, Relaxed);
        Ears::new(dir.join("none")).listen(files(), &going);
        assert_eq!(going.done.load(Relaxed), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How well it does on Prismo's own library, which knows what each of its sounds is:
    /// LIBRARY=/tmp/library cargo test --lib alike::tests::the_library -- --ignored --nocapture.
    #[test]
    #[ignore]
    fn the_library_by_ear() {
        let dir = PathBuf::from(std::env::var("LIBRARY").expect("LIBRARY: a folder to make it in"));
        crate::library::make(&dir, &Going::default()).unwrap();
        let files: Vec<PathBuf> = crate::shelf::find(&[(dir.clone(), 9)]).into_iter().map(|f| f.path).collect();
        let ears = Ears::new(dir.join("prints"));
        let began = std::time::Instant::now();
        ears.listen(files.clone(), &Going::default());
        println!("{} sounds in {:.1?}", files.len(), began.elapsed());
        // What it is: its folder, or the drum it is.
        let what = |p: &Path| {
            let s = p.strip_prefix(&dir).unwrap().with_extension("").to_string_lossy().into_owned();
            let drum = s.strip_prefix("Drums/").and_then(|s| {
                let drums = [
                    "kick",
                    "rim",
                    "snare",
                    "clap",
                    "closed hat",
                    "open hat",
                    "tom",
                    "crash",
                    "ride",
                    "cowbell",
                    "shaker",
                ];
                drums.iter().find(|d| s.contains(*d)).copied()
            });
            drum.map_or_else(|| s.split('/').next().unwrap_or("").to_string(), Into::into)
        };
        let mut score: std::collections::BTreeMap<String, (f32, f32, usize)> = Default::default();
        let all = ears.all().clone();
        let mut spread = vec![];
        for f in &files {
            let Some(p) = all[f].print else { panic!("{f:?} wasn't heard") };
            let mut near: Vec<(f32, &PathBuf)> = files
                .iter()
                .filter(|g| *g != f)
                .map(|g| (ears.apart(&p, std::iter::once(g.as_path()))[0].unwrap(), g))
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let right = |n: usize| near[..n].iter().filter(|x| what(x.1) == what(f)).count() as f32 / n as f32;
            let s = score.entry(what(f)).or_default();
            *s = (s.0 + right(1), s.1 + right(5), s.2 + 1);
            spread.push([near[0].0, near[4].0, near[19].0, near[99].0, near[near.len() / 2].0]);
            if std::env::var("SHOW").is_ok_and(|w| f.to_string_lossy().contains(&w)) {
                println!("\n{}", f.display());
                for (d, g) in &near[..12] {
                    println!("  {d:.3} {:14} {}", words(*d), g.strip_prefix(&dir).unwrap().display());
                }
            }
        }
        for (k, (a, b, n)) in &score {
            println!("{k:12} {n:4}  nearest {:3.0}%  first five {:3.0}%", 100.0 * a / *n as f32, 100.0 * b / *n as f32);
        }
        for (i, name) in ["nearest", "5th", "20th", "100th", "middle"].iter().enumerate() {
            let mut v: Vec<f32> = spread.iter().map(|s| s[i]).collect();
            v.sort_by(f32::total_cmp);
            println!("{name:8} {:.3} {:.3} {:.3}", v[v.len() / 10], v[v.len() / 2], v[v.len() * 9 / 10]);
        }
    }
}
