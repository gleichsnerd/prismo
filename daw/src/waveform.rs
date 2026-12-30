// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wavetables: a row of waves the synth goes between, which the Wave dial moves along. Some
//! ready made, ways to change one, its harmonics, and a table made from a recording.

use std::f32::consts::TAU;
use std::sync::Arc;

use base64::Engine as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Points in each wave (one turn of it), and the most waves in a table.
pub const POINTS: usize = 512;
pub const MOST: usize = 32;
/// Harmonics that can be turned up and down by themselves.
pub const PARTIALS: usize = 64;

pub type Wave = Vec<f32>;

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub name: String,
    /// At least one, each of POINTS.
    pub waves: Arc<Vec<Wave>>,
}

/// What a table's called once it's been changed.
pub const YOURS: &str = "Yours";

impl Table {
    pub fn new(name: &str, waves: Vec<Wave>) -> Table {
        let mut waves: Vec<Wave> = waves.into_iter().take(MOST).map(fitted).collect();
        if waves.is_empty() {
            waves.push(shape("Sine"));
        }
        Table { name: name.into(), waves: Arc::new(waves) }
    }
    /// The same with its waves changed, so its owner's now.
    pub fn with(&self, change: impl FnOnce(&mut Vec<Wave>)) -> Table {
        let mut waves = (*self.waves).clone();
        change(&mut waves);
        Table::new(YOURS, waves)
    }
    /// Whether it's the very same one: quicker than looking at every point.
    pub fn is(&self, other: &Table) -> bool {
        Arc::ptr_eq(&self.waves, &other.waves)
    }
    /// Which wave is nearest a place along the dial, and where along it a wave is.
    pub fn nearest(&self, at: f32) -> usize {
        (at.clamp(0.0, 1.0) * (self.waves.len() - 1) as f32).round() as usize
    }
    pub fn place(&self, i: usize) -> f32 {
        i as f32 / (self.waves.len() - 1).max(1) as f32
    }
    /// All of it for the engine, one wave after another, each about its own middle.
    pub fn samples(&self) -> Vec<f32> {
        let mut v = Vec::with_capacity(self.waves.len() * POINTS);
        for w in self.waves.iter() {
            let mid = w.iter().sum::<f32>() / POINTS as f32;
            v.extend(w.iter().map(|x| x - mid));
        }
        v
    }

    /// As text, for projects and songs written as code, and back.
    pub fn to_text(&self) -> String {
        let b = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mut s = format!("w1.{}", b.encode(&self.name));
        for w in self.waves.iter() {
            let bytes: Vec<u8> =
                w.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect();
            s.push('.');
            s.push_str(&b.encode(bytes));
        }
        s
    }
    pub fn from_text(s: &str) -> Option<Table> {
        let Some(rest) = s.strip_prefix("w1.") else { return old_text(s).map(|d| grown("Drawn", &d)) };
        let b = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mut parts = rest.split('.');
        let name = String::from_utf8(b.decode(parts.next()?).ok()?).ok()?;
        let waves: Option<Vec<Wave>> = parts
            .take(MOST)
            .map(|p| {
                let bytes = b.decode(p).ok()?;
                (bytes.len() == POINTS * 2)
                    .then(|| bytes.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32767.0).collect())
            })
            .collect();
        waves.filter(|w| !w.is_empty()).map(|w| Table::new(&name, w))
    }
}

impl Serialize for Table {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_text())
    }
}

impl<'de> Deserialize<'de> for Table {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Table, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            Text(String),
            /// One drawing, as they first were.
            Points(Vec<f32>),
        }
        match Either::deserialize(d)? {
            Either::Text(s) => {
                Table::from_text(&s).ok_or_else(|| serde::de::Error::custom("a wavetable that can't be read"))
            }
            Either::Points(p) => Ok(grown("Drawn", &p)),
        }
    }
}

/// A drawing in the text it was first kept in: two digits a point.
fn old_text(s: &str) -> Option<Vec<f32>> {
    let b = s.as_bytes();
    if b.is_empty() || !b.len().is_multiple_of(2) || b.len() > 1024 {
        return None;
    }
    b.chunks(2).map(|c| Some(u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()? as f32 / 127.5 - 1.0)).collect()
}

/// A wave with as many points as there should be, all of them numbers.
fn fitted(w: Wave) -> Wave {
    let n = w.len().max(1);
    let at = |i: usize| w.get(i % n).copied().filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-1.0, 1.0);
    if w.len() == POINTS && w.iter().all(|v| v.is_finite() && v.abs() <= 1.0) {
        return w;
    }
    (0..POINTS)
        .map(|j| {
            let p = j as f32 * n as f32 / POINTS as f32;
            let i = p as usize;
            at(i) + (at(i + 1) - at(i)) * (p - i as f32)
        })
        .collect()
}

// ---- harmonics

/// How much there is of each harmonic, and where in its turn it starts.
pub fn partials(w: &[f32], most: usize) -> Vec<(f32, f32)> {
    let n = w.len();
    let turn: Vec<(f32, f32)> = (0..n).map(|j| (TAU * j as f32 / n as f32).sin_cos()).collect();
    (1..=most.min(n / 2 - 1))
        .map(|h| {
            let (mut s, mut c) = (0.0, 0.0);
            for (j, v) in w.iter().enumerate() {
                let (sin, cos) = turn[j * h % n];
                s += v * sin;
                c += v * cos;
            }
            let k = 2.0 / n as f32;
            ((s * k).hypot(c * k), c.atan2(s))
        })
        .collect()
}

/// A wave of these harmonics, as tall as it'll go.
fn of_partials(parts: impl IntoIterator<Item = (usize, f32, f32)>) -> Wave {
    let mut w = vec![0f32; POINTS];
    for (h, amp, phase) in parts {
        if amp.abs() > 1e-5 && h > 0 && h < POINTS / 2 {
            for (j, v) in w.iter_mut().enumerate() {
                *v += amp * (TAU * (j * h % POINTS) as f32 / POINTS as f32 + phase).sin();
            }
        }
    }
    full(w)
}

/// Turn one harmonic (counted from 1) to another strength, leaving the rest as they were. The
/// wave can come out too tall: `within` brings it down once they've all been turned.
pub fn turn_partial(w: &mut [f32], h: usize, amp: f32) {
    let Some(&(had, phase)) = partials(w, h).last() else { return };
    let phase = if had < 1e-4 { 0.0 } else { phase };
    let n = w.len();
    for (j, v) in w.iter_mut().enumerate() {
        *v += (amp - had) * (TAU * (j * h % n) as f32 / n as f32 + phase).sin();
    }
}

/// Brought down, all of it, if any of it's too tall: with its top cut off it'd be another sound.
pub fn within(w: Wave) -> Wave {
    if w.iter().any(|v| v.abs() > 1.0) { full(w) } else { w }
}

/// As tall as it'll go.
fn full(mut w: Wave) -> Wave {
    let peak = w.iter().fold(0f32, |m, v| m.max(v.abs()));
    if peak > 1e-4 {
        w.iter_mut().for_each(|v| *v = (*v / peak * 0.98).clamp(-1.0, 1.0));
    }
    w
}

/// From a pure tone to all there is of a wave, a little more of it each time.
pub fn grown(name: &str, w: &[f32]) -> Table {
    let w = fitted(w.to_vec());
    let parts = partials(&w, POINTS / 2 - 1);
    // One with nothing at its own note (two turns drawn, say) starts from the first it has.
    let first = parts.iter().position(|p| p.0 > 0.02).unwrap_or(0) + 1;
    let n = 8;
    let waves = (0..n)
        .map(|k| {
            let upto = first as f32 * (parts.len() as f32 / first as f32).powf(k as f32 / (n - 1) as f32);
            // The last of them comes in gradually.
            of_partials(parts.iter().enumerate().map(|(i, p)| (i + 1, p.0 * (upto - i as f32).clamp(0.0, 1.0), p.1)))
        })
        .collect();
    Table::new(name, waves)
}

// ---- shapes and changes

pub const SHAPES: [&str; 8] = ["Sine", "Triangle", "Saw", "Square", "Thin pulse", "Half circles", "Steps", "Noise"];

/// A plain wave to start from.
pub fn shape(name: &str) -> Wave {
    let of = |f: &dyn Fn(f32) -> f32| -> Wave { (0..POINTS).map(|j| f(j as f32 / POINTS as f32)).collect() };
    full(match name {
        "Triangle" => of(&|x| 1.0 - 4.0 * ((x + 0.25).fract() - 0.5).abs()),
        "Saw" => of(&|x| 1.0 - 2.0 * x),
        "Square" => of(&|x| if x < 0.5 { 1.0 } else { -1.0 }),
        "Thin pulse" => of(&|x| if x < 0.1 { 1.0 } else { -0.4 }),
        "Half circles" => of(&|x| {
            let y = (1.0 - (4.0 * (x * 2.0).fract() / 2.0 - 1.0).powi(2)).max(0.0).sqrt();
            if x < 0.5 { y } else { -y }
        }),
        "Steps" => of(&|x| ((TAU * x).sin() * 3.0).round() / 3.0),
        "Noise" => {
            let mut r = Chance(7);
            of_partials((1..80).map(|h| (h, r.next() / (h as f32).sqrt(), r.next() * TAU)))
        }
        _ => of(&|x| (TAU * x).sin()),
    })
}

/// What can be done to a wave in one go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Smooth,
    Sharpen,
    Taller,
    Over,
    Backwards,
    Octave,
    Surprise,
}

pub const CHANGES: [(&str, Change); 7] = [
    ("Smooth it", Change::Smooth),
    ("Sharpen it", Change::Sharpen),
    ("Make it full height", Change::Taller),
    ("Turn it upside down", Change::Over),
    ("Turn it backwards", Change::Backwards),
    ("Up an octave", Change::Octave),
    ("Surprise me", Change::Surprise),
];

pub fn changed(w: &[f32], how: Change, seed: u32) -> Wave {
    let n = w.len();
    let soft = || {
        let mut v = w.to_vec();
        for _ in 0..24 {
            v = (0..n).map(|i| (v[(i + n - 1) % n] + 2.0 * v[i] + v[(i + 1) % n]) / 4.0).collect();
        }
        v
    };
    match how {
        Change::Smooth => soft(),
        Change::Sharpen => full(w.iter().zip(soft()).map(|(a, b)| a + (a - b) * 1.5).collect()),
        Change::Taller => full(w.to_vec()),
        Change::Over => w.iter().map(|v| -v).collect(),
        Change::Backwards => w.iter().rev().copied().collect(),
        Change::Octave => (0..n).map(|i| w[i * 2 % n]).collect(),
        Change::Surprise => {
            let mut r = Chance(seed);
            // A few strong ones over a slope: random all the way is only a buzz.
            let (slope, many) = (0.8 + r.next() * 1.2, 4 + (r.next() * 40.0) as usize);
            let keep = 0.35 + r.next() * 0.5;
            of_partials((1..=many).map(|h| {
                let on = h == 1 || r.next() < keep;
                (h, if on { (0.3 + r.next()) / (h as f32).powf(slope) } else { 0.0 }, r.next() * TAU)
            }))
        }
    }
}

struct Chance(u32);
impl Chance {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.0
    }
}

// ---- tables ready made

pub const TABLES: [(&str, &str); 12] = [
    ("Soft to sharp", "From a pure tone to a bright saw"),
    ("Square to thin", "A square that narrows to a nasal pulse"),
    ("Hollow", "Woody, like a clarinet, then reedier"),
    ("Organ", "Drawbars, one more pulled out each time"),
    ("Voices", "Ooh, oh, ah, eh, ee"),
    ("Bells", "Far-apart tones, like struck metal"),
    ("Glass", "A pure tone with a bright one gliding over it"),
    ("Growl", "Turns in on itself, more and more. For basses"),
    ("Tearing", "A tone torn faster and faster. For leads"),
    ("Crunch", "Fewer and fewer steps, like an old computer"),
    ("Sweeping", "A bright buzz with gaps that move through it"),
    ("Strings", "Many bows, from soft to digging in"),
];

pub fn made(name: &str) -> Option<Table> {
    TABLES.iter().find(|t| t.0 == name)?;
    let n = 8;
    let bump = |h: f32, at: f32, wide: f32| (-((h - at) / wide).powi(2)).exp();
    let of = |f: &dyn Fn(f32, f32) -> f32| -> Wave { (0..POINTS).map(|j| f(j as f32 / POINTS as f32, 0.0)).collect() };
    let one = |k: usize| -> Wave {
        let x = k as f32 / (n - 1) as f32;
        let sum = |f: &dyn Fn(usize) -> f32| of_partials((1..160).map(|h| (h, f(h), 0.0)));
        match name {
            "Soft to sharp" => {
                let edge = 160f32.powf(x);
                sum(&|h| 1.0 / h as f32 * (edge - h as f32 + 1.0).clamp(0.0, 1.0))
            }
            "Square to thin" => {
                let wide = 0.5 - 0.44 * x;
                of_partials((1..160).map(|h| {
                    let h_ = h as f32;
                    (h, (std::f32::consts::PI * h_ * wide).sin() / h_, std::f32::consts::FRAC_PI_2)
                }))
            }
            "Hollow" => sum(&|h| {
                let even = if h % 2 == 0 { 0.04 + 0.5 * x * x } else { 1.0 };
                even / (h as f32).powf(1.9 - 0.9 * x)
            }),
            "Organ" => {
                let bars = [1usize, 2, 3, 4, 6, 8, 10, 12, 16];
                sum(&|h| match bars.iter().position(|b| *b == h) {
                    Some(i) => (1.0 + x * 7.0 - i as f32).clamp(0.0, 1.0) * 0.9f32.powi(i as i32),
                    None => 0.0,
                })
            }
            "Voices" => {
                // Where the mouth makes it strong, in harmonics of a low A.
                let mouths =
                    [(2.8, 6.5, 20.0), (4.2, 7.8, 22.0), (6.6, 10.5, 23.0), (4.9, 16.5, 23.5), (2.6, 21.0, 27.5)];
                let at = x * 4.0;
                let (i, t) = ((at as usize).min(3), at - (at as usize).min(3) as f32);
                let go = |a: f32, b: f32| a + (b - a) * t;
                let (p, q) = (mouths[i], mouths[i + 1]);
                let (a, b, c) = (go(p.0, q.0), go(p.1, q.1), go(p.2, q.2));
                sum(&|h| {
                    let h = h as f32;
                    (bump(h, a, 1.5) + 0.55 * bump(h, b, 1.7) + 0.3 * bump(h, c, 2.2) + 0.08) / h.powf(0.35)
                        * if h > 40.0 { 0.0 } else { 1.0 }
                })
            }
            "Bells" => {
                let far = [1.0f32, 3.0, 7.0, 11.0, 16.0, 22.0, 29.0, 37.0];
                of_partials(far.iter().enumerate().map(|(i, h)| {
                    let moved = h + (x * i as f32 * 1.6).round();
                    (moved as usize, 1.0 / (1.0 + i as f32 * (1.4 - x)), i as f32 * 1.3)
                }))
            }
            "Glass" => sum(&|h| if h == 1 { 1.0 } else { 0.45 * bump(h as f32, 3.0 + x * 22.0, 1.1) }),
            "Growl" => full(of(&|t, _| {
                let a = TAU * t;
                (a + x * 5.5 * (a + x * 1.2 * (2.0 * a).sin()).sin()).sin()
            })),
            "Tearing" => {
                let fast = 1.0 + x * 7.0;
                full(of(&|t, _| (TAU * t * fast).sin() * (1.0 - t).powf(0.7)))
            }
            "Crunch" => {
                let (steps, hold) = (12.0 - x * 10.5, 64.0 - x * 54.0);
                full(of(&|t, _| {
                    let t = (t * hold).floor() / hold;
                    ((TAU * t).sin() * steps).round() / steps
                }))
            }
            "Sweeping" => sum(&|h| {
                let h = h as f32;
                (0.5 + 0.5 * (h * (0.35 + x * 0.9)).cos()).powi(2) / h.powf(0.75)
            }),
            _ => {
                let mut r = Chance(11);
                let edge = 14.0 * 10f32.powf(x);
                of_partials((1..160).map(|h| {
                    let h_ = h as f32;
                    let uneven = 0.6 + 0.8 * r.next();
                    (h, uneven / h_ / (1.0 + (h_ / edge).powi(2)), r.next() * TAU)
                }))
            }
        }
    };
    Some(Table::new(name, (0..n).map(one).collect()))
}

// ---- from a sound

/// A table of what a recording does: turns of it from all along its length, each starting at
/// the same place in its turn so that going from one to the next is smooth.
pub fn from_sound(name: &str, mono: &[f32], rate: f32) -> Result<Table, String> {
    let loud = mono.iter().fold(0f32, |m, v| m.max(v.abs()));
    let heard = |v: &f32| v.abs() > loud * 0.05;
    let (Some(a), Some(b)) = (mono.iter().position(heard), mono.iter().rposition(heard)) else {
        return Err("There's nothing in it to hear".into());
    };
    let part = &mono[a..=b];
    // The note where it's steadiest: a little way in.
    let look = &part[(part.len() / 5).min(part.len().saturating_sub(8192))..];
    let hz = crate::ui::yin(&look[..look.len().min(8192)], rate).filter(|h| (25.0..2000.0).contains(h));
    let turn = rate / hz.unwrap_or(110.0);
    if (part.len() as f32) < turn * 2.0 {
        return Err("It's too short: there isn't one whole turn of a wave in it".into());
    }
    let n = ((part.len() as f32 / turn / 2.0) as usize).clamp(1, 16);
    let waves = (0..n)
        .map(|k| {
            let from = (part.len() as f32 - turn - 2.0).max(0.0) * k as f32 / n.max(2) as f32;
            let w: Wave = (0..POINTS)
                .map(|j| {
                    let p = from + turn * j as f32 / POINTS as f32;
                    let (i, t) = (p as usize, p.fract());
                    part[i] + (part.get(i + 1).unwrap_or(&0.0) - part[i]) * t
                })
                .collect();
            full(seamless(turned(w)))
        })
        .collect();
    Ok(Table::new(name, waves))
}

/// Turned round so its own note starts at nought, going up.
fn turned(w: Wave) -> Wave {
    let phase = partials(&w, 1)[0].1;
    let by = ((-phase / TAU).rem_euclid(1.0) * POINTS as f32) as usize;
    (0..POINTS).map(|j| w[(j + by) % POINTS]).collect()
}

/// Its end brought to meet its beginning.
fn seamless(mut w: Wave) -> Wave {
    let mid = w.iter().sum::<f32>() / POINTS as f32;
    w.iter_mut().for_each(|v| *v -= mid);
    // What's left of the join is smoothed over.
    let worst = (0..POINTS)
        .max_by(|a, b| {
            let jump = |i: usize| (w[(i + 1) % POINTS] - w[i]).abs();
            jump(*a).total_cmp(&jump(*b))
        })
        .unwrap_or(0);
    let gap = w[(worst + 1) % POINTS] - w[worst];
    for k in 0..24 {
        let g = gap / 2.0 * (1.0 - (k as f32 + 0.5) / 24.0);
        w[(worst + POINTS - k) % POINTS] += g;
        w[(worst + 1 + k) % POINTS] -= g;
    }
    w
}

/// A file that's a wavetable already: waves of 2048 samples end to end, as other synths keep them.
pub fn from_table_file(name: &str, samples: &[f32]) -> Option<Table> {
    const EACH: usize = 2048;
    let n = samples.len() / EACH;
    if n == 0 || n > 256 || !samples.len().is_multiple_of(EACH) {
        return None;
    }
    let keep = n.min(MOST);
    let waves = (0..keep)
        .map(|k| {
            let i = if keep > 1 { k * (n - 1) / (keep - 1) } else { 0 };
            samples[i * EACH..(i + 1) * EACH]
                .chunks(EACH / POINTS)
                .map(|c| c.iter().sum::<f32>() / c.len() as f32)
                .collect()
        })
        .collect();
    Some(Table::new(name, waves))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Instrument;

    fn near(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn a_table_survives_being_kept() {
        let t = made("Voices").unwrap();
        let back = Table::from_text(&t.to_text()).unwrap();
        assert_eq!((back.name.as_str(), back.waves.len()), ("Voices", 8));
        assert!(t.waves.iter().zip(back.waves.iter()).all(|(a, b)| near(a, b) < 1e-3));
        let j = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<Table>(&j).unwrap(), back);
        assert!(Table::from_text("w1.zz").is_none() && Table::from_text("").is_none());
    }

    #[test]
    fn drawings_from_before_still_open() {
        let points: Vec<f32> = (0..64).map(|i| if i < 32 { 0.8 } else { -0.8 }).collect();
        let t: Table = serde_json::from_str(&serde_json::to_string(&points).unwrap()).unwrap();
        assert!(near(&t.waves[0], &shape("Sine")) < 0.05, "a tone to start with");
        assert!(partials(&t.waves[7], 9)[8].0 > 0.05, "and all of it to end");
        let text: String = points.iter().map(|v| format!("{:02x}", ((v + 1.0) * 127.5).round() as u8)).collect();
        assert_eq!(Table::from_text(&text).unwrap().waves.len(), 8);
    }

    #[test]
    fn tables_shapes_and_changes_are_all_sound() {
        for (name, _) in TABLES {
            let t = made(name).unwrap();
            for (i, w) in t.waves.iter().enumerate() {
                let peak = w.iter().fold(0f32, |m, v| m.max(v.abs()));
                assert!((0.9..=1.0).contains(&peak), "{name} {i}: {peak}");
            }
            assert!(near(&t.waves[0], &t.waves[7]) > 0.1, "{name} goes nowhere");
        }
        for s in SHAPES {
            let w = shape(s);
            assert_eq!(w.len(), POINTS);
            for (_, c) in CHANGES {
                let v = changed(&w, c, 5);
                assert!(v.len() == POINTS && v.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{s} {c:?}");
            }
        }
    }

    #[test]
    fn a_harmonic_can_be_turned_by_itself() {
        let w: Wave = shape("Saw").iter().map(|v| v * 0.5).collect();
        let before = partials(&w, 8);
        let mut v = w.clone();
        turn_partial(&mut v, 5, 0.3);
        let after = partials(&v, 8);
        for h in 0..8 {
            let want = if h == 4 { 0.3 } else { before[h].0 };
            assert!((after[h].0 - want).abs() < 0.01, "{h}: {} {want}", after[h].0);
        }
        // A lot of them turned right up keep to each other's strength, and to the space there is.
        (1..=20).for_each(|h| turn_partial(&mut v, h, 0.5));
        let v = within(v);
        let p = partials(&v, 20);
        assert!(v.iter().all(|x| x.abs() <= 1.0) && p.iter().all(|x| (x.0 - p[0].0).abs() < 0.001));
    }

    #[test]
    fn a_table_is_heard_in_tune_and_changes_along_the_dial() {
        let mut i = Instrument::prism(None);
        if let Instrument::Prism { drawn, .. } = &mut i {
            *drawn = made("Square to thin");
        }
        i.set_value("f1_type", 0.0);
        let mut heard = vec![];
        for at in [0.0, 1.0] {
            i.set_value("a_position", at);
            let mut r = crate::instrument::Running::new(&i, 48000.0).unwrap();
            r.note_on(57, 0.8);
            let mut out = vec![0f32; 48000];
            for b in out.chunks_mut(512) {
                let n = b.len() / 2;
                r.render_add(b, n);
            }
            let mono: Vec<f32> = out[20000..28192].chunks_exact(2).map(|f| f[0]).collect();
            let hz = crate::ui::yin(&mono, 48000.0).unwrap();
            assert!((hz - 220.0).abs() < 2.0, "{hz}");
            heard.push(mono);
        }
        assert_ne!(heard[0], heard[1]);
    }

    #[test]
    fn a_table_comes_out_of_a_sound() {
        // A tone that gets brighter, at a note that isn't a round number of samples.
        let sound: Vec<f32> = (0..48000)
            .map(|i| {
                let (t, x) = (i as f32 / 48000.0, i as f32 / 48000.0);
                (TAU * 187.3 * t).sin() * 0.5 + (TAU * 187.3 * 3.0 * t).sin() * 0.4 * x
            })
            .collect();
        let t = from_sound("Hum", &sound, 48000.0).unwrap();
        assert_eq!(t.waves.len(), 16);
        let third = |i: usize| {
            let p = partials(&t.waves[i], 3);
            p[2].0 / p[0].0
        };
        assert!(third(0) < 0.1 && third(15) > 0.5, "{} {}", third(0), third(15));
        // Each starts where the others do, so none cancels the next.
        assert!(t.waves.iter().all(|w| w[..64].iter().sum::<f32>() > 0.0));
        assert!(from_sound("Nothing", &[0.0; 4000], 48000.0).is_err());
        // And one that's a table already is taken as it is.
        let file: Vec<f32> =
            (0..3).flat_map(|k| (0..2048).map(move |j| (TAU * (k + 1) as f32 * j as f32 / 2048.0).sin())).collect();
        let t = from_table_file("Three", &file).unwrap();
        assert_eq!(t.waves.len(), 3);
        assert!(partials(&t.waves[2], 3)[2].0 > 0.9);
        assert!(from_table_file("No", &file[1..]).is_none());
    }
}
