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
    // nobody taps a tenth of a beat a minute: whole numbers, once it's near one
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
        // (a name can round its tempo, so what the length makes it is the truer one)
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
        // how far hits are from the sixteenths, in sixteenths (a quarter, if they've nothing to do with it)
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
        // both a tempo and twice it fit: the one people would count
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
        // a human hand
        assert_eq!(of_taps(&[0.0, 0.66, 1.33, 1.98, 2.67, 3.33]), Some(90.0));
        // one missed
        assert_eq!(of_taps(&[0.0, 0.5, 1.0, 2.0, 2.5, 3.0]), Some(120.0));
    }

    #[test]
    fn loops_tell_their_tempo() {
        let rock = [0, 4, 6, 8, 12, 14];
        for bpm in [70.0, 92.0, 120.0, 128.0, 140.0, 174.0] {
            let (got, beats) = of_loop("loop", &beat(bpm, 16.0, &rock), 48000.0).unwrap_or_else(|| panic!("{bpm}"));
            // itself, or half or twice it (the same loop counted another way)
            let times = got / bpm;
            assert!([0.5, 1.0, 2.0].iter().any(|t| (times - t).abs() < 0.01), "{bpm} came out {got}");
            assert!((beats * 60.0 / got - 16.0 * 60.0 / bpm).abs() < 0.01);
        }
        // the name settles which
        assert!((of_loop("dnb 174bpm", &beat(174.0, 16.0, &rock), 48000.0).unwrap().0 - 174.0).abs() < 0.1);
        // a name that doesn't fit the length isn't believed
        let a = beat(120.0, 8.0, &rock);
        assert!((of_loop("kit 101", &a, 48000.0).unwrap().0 - 120.0).abs() < 0.1);
    }

    #[test]
    fn what_isnt_a_loop_is_left_alone() {
        // one hit, and hits nowhere near a beat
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

    #[test]
    fn names_say_tempos() {
        assert_eq!(named("Drums 92bpm"), Some(92.0));
        assert_eq!(named("BPM_128 01 kick"), Some(128.0));
        assert_eq!(named("loop_120_Am"), Some(120.0));
        assert_eq!(named("Take 3"), None);
    }
}
