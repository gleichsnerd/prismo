// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Finding a tempo: from taps, and from a loop someone drops in.

/// Beats a minute from when taps came (seconds, in order): the pace of them all, a stray early
/// or late one not counting for much. None with fewer than two.
pub fn of_taps(at: &[f64]) -> Option<f64> {
    if at.len() < 2 {
        return None;
    }
    let mut gaps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_by(f64::total_cmp);
    let mid = gaps[gaps.len() / 2];
    let near: Vec<f64> = gaps.into_iter().filter(|g| (g / mid - 1.0).abs() < 0.2).collect();
    let bpm = 60.0 * near.len() as f64 / near.iter().sum::<f64>().max(1e-3);
    // Nobody taps a tenth of a beat a minute: whole numbers, once it's near one.
    Some(if (bpm - bpm.round()).abs() < 0.35 || at.len() < 8 { bpm.round() } else { (bpm * 2.0).round() / 2.0 })
        .map(|b| b.clamp(20.0, 400.0))
}

/// A loop's tempo and how many beats it is, if it seems to be one: from its name if that says,
/// and else from its length, when a whole number of bars puts its hits on the beat.
pub fn of_loop(name: &str, audio: &[f32], rate: f64) -> Option<(f64, f64)> {
    let secs = audio.len() as f64 / 2.0 / rate;
    if !(0.9..=60.0).contains(&secs) {
        return None;
    }
    let whole = |bpm: f64| {
        let beats = (secs * bpm / 60.0).round();
        // A name can round its tempo, so what the length makes it is the truer one.
        (beats >= 2.0 && ((beats * 60.0 / secs) / bpm - 1.0).abs() < 0.012).then_some((beats * 60.0 / secs, beats))
    };
    if let Some(bpm) = named(name)
        && let Some(found) = whole(bpm)
    {
        return Some(found);
    }
    let hits = crate::edit::onsets(audio, rate);
    if hits.len() < 3 {
        return None;
    }
    let mut best: Option<(f64, (f64, f64))> = None;
    for beats in [4.0, 8.0, 16.0, 32.0, 64.0] {
        let bpm = beats * 60.0 / secs;
        if !(65.0..=185.0).contains(&bpm) {
            continue;
        }
        // How far hits are from the sixteenths, in sixteenths (a quarter, if they've nothing to do with it).
        let off = hits
            .iter()
            .map(|t| {
                let x = t * bpm / 60.0 * 4.0;
                (x - x.round()).abs()
            })
            .sum::<f64>()
            / hits.len() as f64;
        if off > 0.14 {
            continue;
        }
        // Both a tempo and twice it fit: the one people would count.
        let odd = (bpm / 112.0).log2().abs();
        if best.is_none_or(|(o, _)| odd < o) {
            best = Some((odd, (bpm, beats)));
        }
    }
    best.map(|b| b.1)
}

/// A tempo said in a file's name: "drums 92bpm", "92 BPM drums", "loop_120_Am".
fn named(name: &str) -> Option<f64> {
    let low = name.to_lowercase();
    let mut plain = None;
    let digits = |s: &str| s.parse::<f64>().ok().filter(|b| (50.0..=220.0).contains(b));
    let mut i = 0;
    let b = low.as_bytes();
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let from = i;
        while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))) {
            i += 1;
        }
        let Some(bpm) = digits(&low[from..i]) else { continue };
        if low[i..].trim_start_matches([' ', '_', '-']).starts_with("bpm")
            || low[..from].trim_end_matches([' ', '_', '-']).ends_with("bpm")
        {
            return Some(bpm);
        }
        plain = plain.or(Some(bpm));
    }
    plain
}

/// The beats of a whole recording, in seconds, and which of them begins the first bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Beats {
    pub at: Vec<f64>,
    pub first: usize,
}

/// How suddenly new each hundredth of a second is, and how much of that is low down.
pub fn novelty(audio: &[f32], rate: f64) -> (Vec<f32>, Vec<f32>) {
    use rustfft::num_complex::Complex;
    const N: usize = 1024;
    let hop = (rate / 100.0) as usize;
    let frames = audio.len() / 2;
    let count = frames / hop.max(1);
    let fft = rustfft::FftPlanner::<f32>::new().plan_fft_forward(N);
    let shape: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect();
    let mut buf = vec![Complex::default(); N];
    // Bands as wide as hearing's, so a hiss of many bins counts no more than a drum of a few.
    let mut edges: Vec<usize> =
        (0..=24).map(|i| (40.0 * 350f64.powf(i as f64 / 24.0) / rate * N as f64) as usize).collect();
    edges[0] = 0;
    for i in 1..edges.len() {
        edges[i] = edges[i].max(edges[i - 1] + 1).min(N / 2);
    }
    edges.dedup();
    let mut was = vec![0f32; edges.len() - 1];
    let low = edges.iter().filter(|e| **e as f64 * rate / N as f64 <= 150.0).count();
    let (mut new, mut deep) = (vec![0f32; count], vec![0f32; count]);
    for h in 0..count {
        // Centred a little before, so what begins here is just coming in.
        let from = (h * hop) as i64 - N as i64 / 2;
        for (k, (b, w)) in buf.iter_mut().zip(&shape).enumerate() {
            let i = from + k as i64;
            let v =
                if i >= 0 && (i as usize) < frames { audio[2 * i as usize] + audio[2 * i as usize + 1] } else { 0.0 };
            *b = Complex::new(v * w, 0.0);
        }
        fft.process(&mut buf);
        for (k, w) in was.iter_mut().enumerate() {
            let power: f32 = buf[edges[k]..edges[k + 1]].iter().map(|c| c.norm_sqr()).sum();
            let l = (1.0 + 40.0 * power.sqrt() / N as f32).ln();
            let up = (l - *w).max(0.0);
            new[h] += up;
            if k < low {
                deep[h] += up;
            }
            *w = l;
        }
    }
    (new, deep)
}

/// Follow a recording's beats, however its tempo drifts. `bar`: beats in a bar.
///
/// How suddenly each hundredth of a second is new gives a curve; how that curve matches itself a
/// little later gives the pace, every half second; and the beats are the path along the curve
/// that hits the most while keeping to that pace.
pub fn follow(audio: &[f32], rate: f64, bar: usize) -> Option<Beats> {
    let (mut new, deep) = novelty(audio, rate);
    new.iter_mut().take(2).for_each(|x| *x = 0.0);
    let (count, frames) = (new.len(), audio.len() / 2);
    if frames < 4 * rate as usize {
        return None;
    }
    // Less what's usual round it.
    let sums: Vec<f32> = std::iter::once(0.0)
        .chain(new.iter().scan(0.0, |a, x| {
            *a += x;
            Some(*a)
        }))
        .collect();
    let mut env: Vec<f32> = (0..count)
        .map(|i| {
            let (a, b) = (i.saturating_sub(50), (i + 50).min(count));
            (new[i] - (sums[b] - sums[a]) / (b - a) as f32).max(0.0)
        })
        .collect();
    let dev = (env.iter().map(|x| x * x).sum::<f32>() / count as f32).sqrt();
    if dev < 1e-6 {
        return None;
    }
    env.iter_mut().for_each(|x| *x /= dev);

    // The pace, every half second: 55 to 200 beats a minute, a fiftieth apart.
    let paces: Vec<f64> = (0..).map(|i| 55.0 * 1.02f64.powi(i)).take_while(|b| *b < 200.0).collect();
    // Blurred a little, for nobody plays to a hundredth of a second.
    let soft: Vec<f32> = (0..count)
        .map(|i| {
            let near = env[i.saturating_sub(3)..(i + 4).min(count)].iter().enumerate();
            near.map(|(k, e)| e * (4 - (k + i.saturating_sub(3)).abs_diff(i)) as f32 / 4.0).sum()
        })
        .collect();
    let at = |i: f64| {
        let k = i as usize;
        if k + 1 >= count { 0.0 } else { soft[k] + (soft[k + 1] - soft[k]) * (i - k as f64) as f32 }
    };
    let step = 50;
    let rows: Vec<Vec<f32>> = (0..count.div_ceil(step))
        .map(|r| {
            let (a, b) = ((r * step).saturating_sub(400), (r * step + 400).min(count));
            let mut row: Vec<f32> = paces
                .iter()
                .map(|bpm| {
                    let lag = 6000.0 / bpm;
                    let s: f32 = (a..b)
                        .map(|i| {
                            soft[i]
                                * (at(i as f64 + lag)
                                    + 0.5 * at(i as f64 + 2.0 * lag)
                                    + 0.25 * at(i as f64 + 4.0 * lag))
                        })
                        .sum();
                    // What people would tap: near 115, and seldom twice or half it.
                    s / (b - a) as f32 * (-0.5 * ((bpm / 115.0).log2() / 0.7).powi(2)).exp() as f32
                })
                .collect();
            let most = row.iter().copied().fold(1e-6, f32::max);
            row.iter_mut().for_each(|x| *x /= most);
            row
        })
        .collect();
    let mut best = rows[0].clone();
    let mut back: Vec<Vec<usize>> = vec![];
    for row in &rows[1..] {
        let from: Vec<usize> = (0..paces.len())
            .map(|j| {
                let near = j.saturating_sub(3)..(j + 4).min(paces.len());
                near.max_by(|a, b| {
                    let v = |k: usize| best[k] - 0.05 * k.abs_diff(j) as f32;
                    v(*a).total_cmp(&v(*b))
                })
                .unwrap_or(j)
            })
            .collect();
        best = from.iter().enumerate().map(|(j, k)| best[*k] - 0.05 * k.abs_diff(j) as f32 + row[j]).collect();
        back.push(from);
    }
    let mut j = (0..paces.len()).max_by(|a, b| best[*a].total_cmp(&best[*b]))?;
    let mut path = vec![j];
    for from in back.iter().rev() {
        j = from[j];
        path.push(j);
    }
    path.reverse();
    let gap = |i: usize| {
        let x = i as f64 / step as f64;
        let k = (x as usize).min(path.len() - 1);
        let (a, b) = (paces[path[k]], paces[path[(k + 1).min(path.len() - 1)]]);
        6000.0 / (a + (b - a) * (x - k as f64).min(1.0))
    };

    // The beats: the path that hits the most at that pace.
    let mut score = env.clone();
    let mut prev = vec![usize::MAX; count];
    for i in 1..count {
        let g = gap(i);
        let (lo, hi) = ((i as f64 - 1.6 * g).max(0.0) as usize, (i as f64 - 0.6 * g) as usize);
        let mut top = (0.0f32, usize::MAX);
        for (k, so_far) in score.iter().enumerate().take(hi.min(i)).skip(lo) {
            let v = so_far - 100.0 * (((i - k) as f64 / g).ln().powi(2)) as f32;
            if v > top.0 {
                top = (v, k);
            }
        }
        score[i] += top.0;
        prev[i] = top.1;
    }
    let tail = count.saturating_sub(gap(count - 1) as usize + 1)..count;
    let mut i = tail.max_by(|a, b| score[*a].total_cmp(&score[*b]))?;
    let mut ticks = vec![i];
    while prev[i] != usize::MAX {
        i = prev[i];
        ticks.push(i);
    }
    ticks.reverse();
    // A beat nobody plays, at either end, is only a guess.
    let mean = ticks.iter().map(|t| env[*t]).sum::<f32>() / ticks.len() as f32;
    let heard = |t: &usize| env[t.saturating_sub(2)..(t + 3).min(count)].iter().any(|e| *e > mean * 0.3);
    let a = ticks.iter().position(heard)?;
    let b = ticks.iter().rposition(heard)?;
    let ticks = &ticks[a..=b];
    // No beat to it: as much happens off the beats as on them.
    if ticks.len() < 8 || mean < 1.0 {
        return None;
    }
    let bar = bar.max(1);
    let weight = |t: usize, v: &[f32]| v[t.saturating_sub(2)..(t + 3).min(count)].iter().copied().fold(0.0, f32::max);
    let first = (0..bar)
        .max_by(|a, b| {
            let of = |k: usize| {
                let on = ticks.iter().skip(k).step_by(bar);
                let n = on.clone().count().max(1) as f32;
                on.map(|t| weight(*t, &deep) + 0.05 * weight(*t, &new)).sum::<f32>() / n
            };
            // The first, if there's nothing in it.
            of(*a).total_cmp(&(of(*b) * 1.02)).then(b.cmp(a))
        })
        .unwrap_or(0);
    // Each onto the hit it's nearest, exactly.
    let hits = crate::stretch::starts(audio, rate);
    let at = ticks
        .iter()
        .map(|t| {
            let t = *t as f64 / 100.0;
            let i = hits.partition_point(|h| *h < t);
            let near = hits[i.saturating_sub(1)..(i + 1).min(hits.len())].iter().copied();
            near.filter(|h| (h - t).abs() < 0.03).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).unwrap_or(t)
        })
        .collect();
    Some(Beats { at, first })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clicks on a pattern of sixteenths, at a tempo.
    fn beat(bpm: f64, beats: f64, hits: &[usize]) -> Vec<f32> {
        let rate = 48000.0;
        let mut a = vec![0f32; (beats * 60.0 / bpm * rate) as usize * 2];
        for bar in 0..(beats / 4.0) as usize {
            for h in hits {
                let at = ((bar * 16 + h) as f64 / 4.0 * 60.0 / bpm * rate) as usize;
                for i in 0..2000 {
                    let v = 0.8 * (-(i as f32) / 400.0).exp() * if i % 40 < 20 { 1.0 } else { -1.0 };
                    if let Some(x) = a.get_mut((at + i) * 2) {
                        *x += v;
                    }
                }
            }
        }
        a
    }

    #[test]
    fn taps_make_a_tempo() {
        assert_eq!(of_taps(&[0.0]), None);
        assert_eq!(of_taps(&[0.0, 0.5, 1.0, 1.5]), Some(120.0));
        // A human hand
        assert_eq!(of_taps(&[0.0, 0.66, 1.33, 1.98, 2.67, 3.33]), Some(90.0));
        // One missed
        assert_eq!(of_taps(&[0.0, 0.5, 1.0, 2.0, 2.5, 3.0]), Some(120.0));
    }

    #[test]
    fn loops_tell_their_tempo() {
        let rock = [0, 4, 6, 8, 12, 14];
        for bpm in [70.0, 92.0, 120.0, 128.0, 140.0, 174.0] {
            let (got, beats) = of_loop("loop", &beat(bpm, 16.0, &rock), 48000.0).unwrap_or_else(|| panic!("{bpm}"));
            // Itself, or half or twice it (the same loop counted another way).
            let times = got / bpm;
            assert!([0.5, 1.0, 2.0].iter().any(|t| (times - t).abs() < 0.01), "{bpm} came out {got}");
            assert!((beats * 60.0 / got - 16.0 * 60.0 / bpm).abs() < 0.01);
        }
        // The name settles which.
        assert!((of_loop("dnb 174bpm", &beat(174.0, 16.0, &rock), 48000.0).unwrap().0 - 174.0).abs() < 0.1);
        // A name that doesn't fit the length isn't believed.
        let a = beat(120.0, 8.0, &rock);
        assert!((of_loop("kit 101", &a, 48000.0).unwrap().0 - 120.0).abs() < 0.1);
    }

    #[test]
    fn what_isnt_a_loop_is_left_alone() {
        // One hit, and hits nowhere near a beat.
        let mut one = vec![0f32; 48000 * 4];
        one[1000..1200].fill(0.5);
        assert_eq!(of_loop("hit", &one, 48000.0), None);
        let mut talk = vec![0f32; 48000 * 2 * 5];
        for t in [0.31, 0.77, 1.41, 1.93, 2.22, 2.89, 3.37, 4.11, 4.63] {
            let at = (t * 48000.0) as usize * 2;
            talk[at..at + 3000].fill(0.5);
        }
        assert_eq!(of_loop("voice", &talk, 48000.0), None);
    }

    /// A drummer who speeds up: a kick on one and three, a snare on two and four, hats between.
    fn drummer(from: f64, to: f64, beats: usize, lead: f64) -> (Vec<f32>, Vec<f64>) {
        let rate = 48000.0;
        let mut at = vec![];
        let mut t = lead;
        for i in 0..beats {
            at.push(t);
            t += 60.0 / (from + (to - from) * i as f64 / beats as f64);
        }
        let mut x = vec![0f32; ((t + 0.5) * rate) as usize * 2];
        let mut rng = 1u32;
        let mut hit = |x: &mut Vec<f32>, t: f64, hz: f32, noise: f32, level: f32, ring: f32| {
            let from = (t * rate) as usize;
            for i in 0..12000 {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                let n = (rng >> 16) as f32 / 32768.0 - 1.0;
                let s = (i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin();
                let v = level * (s * (1.0 - noise) + n * noise) * (-(i as f32) / ring).exp();
                if let Some(f) = x.get_mut(2 * (from + i)..2 * (from + i) + 2) {
                    f[0] += v;
                    f[1] += v;
                }
            }
        };
        for (i, t) in at.iter().enumerate() {
            match i % 4 {
                0 => hit(&mut x, *t, 55.0, 0.02, 0.8, 5000.0),
                2 => hit(&mut x, *t, 55.0, 0.02, 0.5, 4000.0),
                _ => hit(&mut x, *t, 190.0, 0.7, 0.5, 2500.0),
            }
            let next = at.get(i + 1).copied().unwrap_or(t + 0.5);
            hit(&mut x, (t + next) / 2.0, 8000.0, 0.95, 0.12, 700.0);
        }
        (x, at)
    }

    #[test]
    fn a_song_that_drifts_is_followed() {
        for (from, to) in [(96.0, 112.0), (128.0, 118.0), (84.0, 84.0)] {
            let (x, truth) = drummer(from, to, 64, 0.7);
            let got = follow(&x, 48000.0, 4).unwrap();
            for t in &truth[2..truth.len() - 2] {
                let off = got.at.iter().map(|g| (g - t).abs()).fold(f64::MAX, f64::min);
                assert!(off < 0.02, "{from} to {to}: the beat at {t:.2} is {off:.3} out");
            }
            assert!(got.at.len().abs_diff(truth.len()) <= 2, "{} beats of {}", got.at.len(), truth.len());
            let one = got.at[got.first];
            let bar = truth.iter().position(|t| (t - one).abs() < 0.02).unwrap();
            assert_eq!(bar % 4, 0, "{from} to {to}: a bar begins on its kick");
        }
        // Nothing to follow
        assert_eq!(follow(&vec![0.0; 48000 * 20], 48000.0, 4), None);
    }

    #[test]
    fn a_followed_song_is_in_time() {
        use crate::model::{AudioPart, Instrument, Kind, Set};
        let (x, truth) = drummer(100.0, 116.0, 64, 0.7);
        let secs = x.len() as f64 / 96000.0;
        let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
        let t = s.add_track_of("Song", Kind::Audio, Instrument::kit());
        let c = s.add_clip(t, 0.0, secs * 2.0).unwrap();
        s.clip_mut(c).unwrap().audio = Some(AudioPart { sound: 1, ..Default::default() });
        let found = follow(&x, 48000.0, 4).unwrap();
        assert!(crate::edit::pin_beats(&mut s, c, &found));
        // Each of its beats is on one of the song's, and its bars are the song's.
        let beat = |s: &Set, secs: f64| {
            let c = s.clip(c).unwrap().1;
            c.start + crate::stretch::content_of(s, c, c.audio.as_ref().unwrap(), secs)
        };
        for (i, t) in truth.iter().enumerate().skip(4).step_by(4).take(14) {
            let b = beat(&s, *t);
            assert!((b / 4.0 - (b / 4.0).round()).abs() < 0.01, "bar {}: {b}", i / 4);
        }
        // Or the song goes with it, and it's heard as it was.
        assert!(crate::edit::follow_clip(&mut s, c));
        let (a, b) = (beat(&s, truth[8]), beat(&s, truth[48]));
        let took = crate::time::seconds(&s, b) - crate::time::seconds(&s, a);
        assert!((took - (truth[48] - truth[8])).abs() < 0.03, "{took}");
    }

    #[test]
    fn names_say_tempos() {
        assert_eq!(named("Drums 92bpm"), Some(92.0));
        assert_eq!(named("BPM_128 01 kick"), Some(128.0));
        assert_eq!(named("loop_120_Am"), Some(120.0));
        assert_eq!(named("Take 3"), None);
    }
}
