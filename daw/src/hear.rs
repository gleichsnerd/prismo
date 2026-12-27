// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Hearing notes in a recording: a beat as drums, a tune as a line of notes, or chords.

use rustfft::num_complex::Complex;

use crate::pool::resample;

/// What to listen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Beat,
    Tune,
    Chords,
}

/// A note heard, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub key: u8,
    pub at: f64,
    pub length: f64,
    pub velocity: f32,
}

/// The kit's keys a beat is heard as.
pub const KICK: u8 = 36;
pub const SNARE: u8 = 38;
pub const HAT: u8 = 40;
pub const OPEN: u8 = 41;

/// Stereo sound, as notes.
pub fn notes(x: &[f32], rate: f64, what: What) -> Vec<Heard> {
    if x.len() < 4096 {
        return vec![];
    }
    match what {
        What::Beat => beat(x, rate),
        What::Tune => tune(x, rate),
        What::Chords => chords(x, rate),
    }
}

/// When something begins, in seconds, however quietly: where how new the sound is peaks.
fn begins(x: &[f32], rate: f64, least: f32) -> Vec<f64> {
    let (new, _) = crate::tempo::novelty(x, rate);
    let most = new.iter().copied().fold(0.0, f32::max);
    if most <= 0.0 {
        return vec![];
    }
    let mut v: Vec<f64> = vec![];
    for i in 0..new.len() {
        let near = &new[i.saturating_sub(3)..(i + 4).min(new.len())];
        let round = &new[i.saturating_sub(20)..(i + 20).min(new.len())];
        let usual = round.iter().sum::<f32>() / round.len() as f32;
        if new[i] > most * least && new[i] > usual * 2.0 && near.iter().all(|n| *n <= new[i]) {
            let t = crate::stretch::sharpest(x, i as f64 / 100.0, rate);
            if v.last().is_none_or(|l| t - l > 0.04) {
                v.push(t);
            }
        }
    }
    v
}

/// How loud each bin is in a window of the sound (both sides together).
struct Look {
    n: usize,
    fft: std::sync::Arc<dyn rustfft::Fft<f32>>,
    buf: Vec<Complex<f32>>,
}

impl Look {
    fn new(n: usize) -> Look {
        Look { n, fft: rustfft::FftPlanner::new().plan_fft_forward(n), buf: vec![Complex::default(); n] }
    }
    /// `long` frames from `at`, padded out.
    fn at(&mut self, x: &[f32], at: usize, long: usize) -> Vec<f32> {
        let long = long.min(self.n);
        for (k, b) in self.buf.iter_mut().enumerate() {
            let v =
                if k < long { x.get(2 * (at + k)..2 * (at + k) + 2).map_or(0.0, |f| 0.5 * (f[0] + f[1])) } else { 0.0 };
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * k as f32 / long as f32).cos();
            *b = Complex::new(v * w, 0.0);
        }
        self.fft.process(&mut self.buf);
        self.buf[..self.n / 2].iter().map(|c| c.norm() * 4.0 / long as f32).collect()
    }
}

/// Drums: which of a low thump, a crack and a hiss each hit has in it.
fn beat(x: &[f32], rate: f64) -> Vec<Heard> {
    let n = 2048;
    let mut look = Look::new(n);
    let bands = [(35.0, 120.0), (160.0, 2500.0), (6000.0, 15000.0)];
    let power = |s: &[f32]| {
        bands.map(|(a, b): (f64, f64)| {
            let bin = |hz: f64| ((hz / rate * n as f64) as usize).min(s.len() - 1);
            s[bin(a)..=bin(b)].iter().map(|v| v * v).sum::<f32>().sqrt()
        })
    };
    let hits = begins(x, rate, 0.04);
    // What each adds to what was there.
    let parts: Vec<[f32; 3]> = hits
        .iter()
        .map(|t| {
            let at = (t * rate) as usize;
            let was = if at > n + 64 { power(&look.at(x, at - n - 64, n)) } else { [0.0; 3] };
            let is = power(&look.at(x, at, n));
            std::array::from_fn(|i| (is[i] - 0.7 * was[i]).max(0.0))
        })
        .collect();
    let most: [f32; 3] = std::array::from_fn(|i| parts.iter().map(|p| p[i]).fold(1e-6, f32::max));
    // A hat's as loud as the other hats, not as the snare.
    let hats = parts.iter().filter(|p| p[1] < 0.25 * most[1]).map(|p| p[2]).fold(most[2] * 0.05, f32::max);
    let mut out = vec![];
    for (i, (t, p)) in hits.iter().zip(&parts).enumerate() {
        let [low, mid, high] = *p;
        let room = hits.get(i + 1).map_or(0.25, |n| n - t);
        let mut hit = |key, of: f32| {
            let velocity = (of.sqrt() * 0.95).clamp(0.15, 1.0);
            out.push(Heard { key, at: *t, length: room.min(0.12), velocity });
        };
        // A thump is as low as the lowest there is; a crack is as much in the
        // middle as above, where a hat is all above and a kick's click all in the middle.
        let thump = low > 0.35 * most[0] && low > 0.15 * mid;
        let crack = high > 0.3 * most[2] && mid > 0.25 * high && high > 0.3 * mid;
        if thump {
            hit(KICK, low / most[0]);
        }
        if crack {
            hit(SNARE, mid / most[1]);
        } else if high > 0.05 * most[2] && (high > mid || !thump) {
            // Still hissing a while after: it's open.
            let later = power(&look.at(x, ((t + 0.09) * rate) as usize, n))[2];
            let open = room > 0.12 && later > high * 0.45;
            hit(if open { OPEN } else { HAT }, (high / hats).min(1.0) * 0.6);
        }
    }
    out
}

/// One note at a time: the pitch every hundredth of a second, and where it settles.
fn tune(x: &[f32], rate: f64) -> Vec<Heard> {
    let down = 16000.0;
    let y = resample(x, rate, down);
    let mono: Vec<f32> = y.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])).collect();
    let (hop, n) = (160, 960);
    let loud: Vec<f32> = mono
        .windows(n)
        .step_by(hop)
        .map(|w| (w[n / 2 - 200..n / 2 + 200].iter().map(|v| v * v).sum::<f32>() / 400.0).sqrt())
        .collect();
    let most = loud.iter().copied().fold(0.0, f32::max);
    if most < 1e-4 {
        return vec![];
    }
    // Brought up first: a quiet recording is no harder to hear.
    let mut raw: Vec<Option<f32>> = mono
        .windows(n)
        .step_by(hop)
        .zip(&loud)
        .map(|(w, l)| {
            if *l < most * 0.03 {
                return None;
            }
            let up: Vec<f32> = w.iter().map(|v| v * 0.3 / l).collect();
            let hz = crate::ui::yin(&up, down as f32)?;
            Some(69.0 + 12.0 * (hz / 440.0).log2()).filter(|m| (24.0..100.0).contains(m))
        })
        .collect();
    // A frame that jumps and comes back isn't a note.
    for i in 2..raw.len().saturating_sub(2) {
        let mut near: Vec<f32> = raw[i - 2..=i + 2].iter().flatten().copied().collect();
        if near.len() >= 3 {
            near.sort_by(f32::total_cmp);
            raw[i] = Some(near[near.len() / 2]);
        }
    }
    let struck: Vec<usize> = begins(x, rate, 0.12).iter().map(|t| (t * 100.0) as usize).collect();
    // A window is centred this many hops on from where it starts.
    let mid = n / 2 / hop;
    let mut out: Vec<Heard> = vec![];
    let mut held: Vec<f32> = vec![];
    let mut from = 0;
    let mut end = |held: &mut Vec<f32>, from: usize, to: usize| {
        if held.len() >= 5 {
            let mut v = held.clone();
            v.sort_by(f32::total_cmp);
            let l = loud[from..to.min(loud.len())].iter().copied().fold(0.0, f32::max);
            out.push(Heard {
                key: v[v.len() / 2].round() as u8,
                at: (from + mid) as f64 / 100.0,
                length: (to - from) as f64 / 100.0,
                velocity: (l / most).sqrt().clamp(0.2, 1.0),
            });
        }
        held.clear();
    };
    let middle = |v: &[f32]| {
        let mut v = v[v.len().saturating_sub(20)..].to_vec();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    let mut i = 0;
    while i < raw.len() {
        let Some(p) = raw[i] else {
            end(&mut held, from, i);
            i += 1;
            continue;
        };
        if held.is_empty() {
            from = i;
        } else {
            // It's another note once it's stayed there; vibrato and a slide's way there aren't.
            let was = middle(&held);
            let moved = |k: usize| raw.get(k).copied().flatten().is_some_and(|q| (q - was).abs() > 0.65);
            let again = held.len() > 8
                && struck.contains(&(i + mid))
                && loud[i.saturating_sub(4)] < 0.7 * loud[(i + 5).min(loud.len() - 1)];
            if (i..i + 4).all(moved) || again {
                end(&mut held, from, i);
                from = i;
            }
        }
        held.push(p);
        i += 1;
    }
    let last = raw.len();
    end(&mut held, from, last);
    // A moment an octave or more away, and back, is the ear slipping.
    let mut i = 1;
    while i + 1 < out.len() {
        let (a, b, c) = (out[i - 1], out[i], out[i + 1]);
        if a.key == c.key && b.length < 0.15 && a.key.abs_diff(b.key) >= 12 && c.at - (b.at + b.length) < 0.08 {
            out[i - 1].length = c.at + c.length - a.at;
            out.drain(i..=i + 1);
        } else {
            i += 1;
        }
    }
    // Where a note was struck is where it starts, though a low one takes a while to make out.
    let hits = begins(x, rate, 0.08);
    let mut free = 0.0;
    for h in &mut out {
        let near = hits.iter().copied().filter(|t| *t > h.at - 0.14 && *t < h.at + 0.05 && *t > free - 0.05);
        let end = h.at + h.length;
        let struck = near.min_by(|a, b| (a - h.at).abs().total_cmp(&(b - h.at).abs())).unwrap_or(h.at);
        // No gap before it, only a while with no pitch to be heard: it began where the last ended.
        let gap = &loud[((free * 100.0) as usize).saturating_sub(mid).min(loud.len())..];
        let gap = &gap[..(((struck - free).max(0.0) * 100.0) as usize).min(gap.len())];
        let on = free > 0.0 && struck - free < 0.12 && gap.iter().all(|l| *l > 0.35 * h.velocity.powi(2) * most);
        h.at = if on { free } else { struck };
        h.length = (end - h.at).max(0.03);
        free = end;
    }
    out
}

/// A peak of a spectrum: its pitch, as a key, and how loud.
type Peak = (f32, f32);

fn peaks(s: &[f32], bin: f64) -> Vec<Peak> {
    let most = s.iter().copied().fold(0.0, f32::max);
    let lowest = (40.0 / bin) as usize;
    (lowest.max(2)..s.len().min((5000.0 / bin) as usize) - 1)
        .filter(|i| s[*i] > most * 0.004 && s[*i] >= s[i - 1] && s[*i] > s[i + 1])
        .map(|i| {
            let (a, b, c) = (s[i - 1].ln(), s[i].ln(), s[i + 1].ln());
            let by = (0.5 * (a - c) / (a - 2.0 * b + c)).clamp(-0.5, 0.5);
            let hz = (i as f64 + by as f64) * bin;
            ((69.0 + 12.0 * (hz / 440.0).log2()) as f32, s[i])
        })
        .collect()
}

const HARMONICS: usize = 10;

/// The keys whose harmonics a set of peaks is made of, the plainest first, and how loud each is.
fn keys_of(mut peaks: Vec<Peak>) -> Vec<(u8, f32)> {
    let mut got: Vec<(u8, f32)> = vec![];
    let most = peaks.iter().map(|p| p.1).fold(0.0, f32::max);
    let mut best_ever = 0.0;
    while got.len() < 7 {
        let mut best: Option<(f32, u8, [Option<usize>; HARMONICS])> = None;
        for key in 28..=88u8 {
            if got.iter().any(|g| g.0 == key) {
                continue;
            }
            let at: [Option<usize>; HARMONICS] = std::array::from_fn(|h| {
                let want = key as f32 + 12.0 * ((h + 1) as f32).log2();
                let near = peaks.iter().enumerate().filter(|(_, p)| (p.0 - want).abs() < 0.4);
                near.max_by(|a, b| a.1.1.total_cmp(&b.1.1)).map(|p| p.0)
            });
            // It's there itself, and not only as part of something.
            let level = |i: Option<usize>| i.map_or(0.0, |i: usize| peaks[i].1);
            if level(at[0]) < most * 0.2 || level(at[0]) < 0.25 * level(at[1]).max(level(at[2])) {
                continue;
            }
            let score: f32 =
                at.iter().enumerate().filter_map(|(h, i)| Some(0.8f32.powi(h as i32) * peaks[(*i)?].1.sqrt())).sum();
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, key, at));
            }
        }
        let Some((score, key, at)) = best else { break };
        best_ever = f32::max(best_ever, score);
        if score < best_ever * 0.2 {
            break;
        }
        let level = |h: usize| at.get(h).copied().flatten().map_or(0.0, |i| peaks[i].1);
        let loud = level(0);
        // Its share of each peak goes: as much as a bright sound's harmonics would have. What's
        // over that is another note's, that happens to be in the same place.
        let mut share = vec![loud];
        for h in 1..HARMONICS {
            let most = share[h - 1].max(0.25 * loud) * 1.15 * h as f32 / (h + 1) as f32;
            share.push(level(h).min(most));
        }
        for (i, s) in at.iter().zip(share) {
            if let Some(i) = i {
                peaks[*i].1 = (peaks[*i].1 - s).max(0.0);
            }
        }
        got.push((key, loud));
    }
    got
}

/// Several notes at once: between one beginning and the next the sound is one chord, taken apart
/// by its harmonics. A key heard on through a beginning that isn't its own is one long note.
fn chords(x: &[f32], rate: f64) -> Vec<Heard> {
    let long = x.len() as f64 / 2.0 / rate;
    let mut cuts = begins(x, rate, 0.3);
    // Two hands never land quite together.
    cuts.dedup_by(|b, a| *b - *a < 0.07);
    if cuts.first().is_none_or(|c| *c > 0.15) {
        cuts.insert(0, 0.0);
    }
    cuts.push(long);
    let n = 32768;
    let mut look = Look::new(n);
    let mut out: Vec<Heard> = vec![];
    // Sounding now: the note, by where it is in `out`, and how loud it was.
    let mut on: Vec<(u8, usize, f32)> = vec![];
    let mut most = 0f32;
    let mut levels: Vec<f32> = vec![];
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let from = ((a + 0.015) * rate) as usize;
        let frames = (((b - a - 0.02).clamp(0.03, 0.45)) * rate) as usize;
        let s = look.at(x, from, frames);
        let loudest = s.iter().copied().fold(0.0, f32::max);
        most = most.max(loudest);
        let keys = if loudest < 0.02 * most || loudest < 1e-4 { vec![] } else { keys_of(peaks(&s, rate / n as f64)) };
        let mut now = vec![];
        for (key, loud) in keys {
            match on.iter().find(|o| o.0 == key) {
                // Carried on, unless it's grown: then it was struck again.
                Some((_, i, was)) if loud < was * 1.3 => {
                    out[*i].length = b - out[*i].at;
                    now.push((key, *i, loud));
                }
                _ => {
                    now.push((key, out.len(), loud));
                    out.push(Heard { key, at: a, length: b - a, velocity: 0.0 });
                    levels.push(loud);
                }
            }
        }
        on = now;
    }
    // One that dies away before the next begins ends there.
    let step = (0.02 * rate) as usize;
    let quiet: Vec<f32> =
        x.chunks(2 * step).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let floor = quiet.iter().copied().fold(0.0, f32::max) * 0.02;
    let top = levels.iter().copied().fold(1e-6, f32::max);
    for (h, l) in out.iter_mut().zip(levels) {
        h.velocity = (l / top).sqrt().clamp(0.2, 1.0);
        let (a, b) = ((h.at / 0.02) as usize + 2, ((h.at + h.length) / 0.02) as usize);
        if let Some(i) = (a..b.min(quiet.len())).find(|i| quiet[*i] < floor) {
            h.length = (i as f64 * 0.02 - h.at).max(0.05);
        }
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.key.cmp(&b.key)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Instrument, Note, Set};

    /// Notes played on an instrument, as sound: (key, beat, length), at 120.
    fn played(inst: Instrument, notes: &[(u8, f64, f64)]) -> Vec<f32> {
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track("T", inst);
        let end = notes.iter().map(|n| n.1 + n.2).fold(0.0, f64::max);
        let c = s.add_clip(t, 0.0, end).unwrap();
        s.clip_mut(c).unwrap().notes = notes
            .iter()
            .map(|n| Note { key: n.0, start: n.1, length: n.2, velocity: 0.8, ..Default::default() })
            .collect();
        crate::audio::bounce(&s, &Default::default(), 48000.0, 0.5)
    }

    /// How many were found, and how many of what was found were there: by key, within 50 ms.
    fn judge(got: &[Heard], notes: &[(u8, f64, f64)]) -> (usize, usize) {
        let same = |h: &Heard, n: &(u8, f64, f64)| h.key == n.0 && (h.at - n.1 * 0.5).abs() < 0.05;
        (
            notes.iter().filter(|n| got.iter().any(|h| same(h, n))).count(),
            got.iter().filter(|h| notes.iter().any(|n| same(h, n))).count(),
        )
    }

    #[test]
    fn a_beat_is_heard_as_drums() {
        let mut notes = vec![];
        for bar in 0..2 {
            let b = bar as f64 * 4.0;
            for k in [0.0, 2.0, 2.5] {
                notes.push((KICK, b + k, 0.25));
            }
            for k in [1.0, 3.0] {
                notes.push((SNARE, b + k, 0.25));
            }
            for k in 0..8 {
                notes.push((HAT, b + k as f64 * 0.5, 0.25));
            }
        }
        for kit in ["", "Deep", "Tight", "Crunchy"] {
            let inst = if kit.is_empty() { Instrument::kit() } else { Instrument::drums(kit) };
            let got = super::notes(&played(inst, &notes), 48000.0, What::Beat);
            // A hat under a snare can't be told from it.
            let clear: Vec<_> =
                notes.iter().copied().filter(|n| n.0 != HAT || n.1 % 1.0 == 0.5 && n.1 % 4.0 != 2.5).collect();
            let (found, _) = judge(&got, &clear);
            let (_, right) = judge(&got, &notes);
            assert!(found >= clear.len() - 1, "{kit}: {found} of {}\n{got:?}", clear.len());
            assert!(right + 2 >= got.len(), "{kit}: {right} right of {}\n{got:?}", got.len());
        }
    }

    #[test]
    fn a_tune_is_heard_note_by_note() {
        let tune = [
            (60, 0.0, 1.0),
            (62, 1.0, 0.5),
            (64, 1.5, 0.5),
            (67, 2.0, 1.5),
            (67, 4.0, 0.5),
            (65, 4.5, 0.5),
            (48, 5.0, 2.0),
        ];
        for sound in ["Electric keys", "Glass keys"] {
            let got = super::notes(&played(Instrument::prism(Some(sound)), &tune), 48000.0, What::Tune);
            let (found, right) = judge(&got, &tune);
            assert_eq!((found, right), (tune.len(), got.len()), "{sound}: {got:?}");
        }
    }

    #[test]
    fn chords_are_taken_apart() {
        let mut notes = vec![];
        for (i, chord) in [[48, 60, 64, 67], [45, 57, 60, 64], [41, 57, 60, 65], [43, 59, 62, 67]].iter().enumerate() {
            notes.extend(chord.iter().map(|k| (*k as u8, i as f64 * 2.0, 1.8)));
        }
        for sound in ["Electric keys", "Toy piano", "Glass keys"] {
            let got = super::notes(&played(Instrument::prism(Some(sound)), &notes), 48000.0, What::Chords);
            let (found, right) = judge(&got, &notes);
            eprintln!("{sound}: {found} of {}, {right} right of {}", notes.len(), got.len());
            assert!(found >= 12, "{sound}: {found} of {}\n{got:?}", notes.len());
            assert!(right * 10 >= got.len() * 7, "{sound}: {right} right of {}\n{got:?}", got.len());
        }
    }

    #[test]
    fn silence_is_nothing() {
        for what in [What::Beat, What::Tune, What::Chords] {
            assert!(super::notes(&vec![0.0; 96000 * 2], 48000.0, what).is_empty());
        }
    }
}
