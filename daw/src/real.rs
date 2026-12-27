// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recordings of real instruments and drums, carried inside the program: so a song that uses one
//! only has to say its name. They're from the Versilian Community Sample Library, which its makers
//! gave to everybody (CC0); tools/recordings.py is how they were chosen, trimmed and tuned.

use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::OnceLock;

static PACK: &[u8] = include_bytes!("../recordings/recordings.zip");
pub const RATE: u32 = 48000;

/// The instruments, as they're listed.
pub const INSTRUMENTS: &[&str] = &[
    "Grand piano",
    "Upright piano",
    "Harpsichord",
    "Pipe organ",
    "Harp",
    "Strumstick",
    "Saxophone",
    "Recorder",
    "Ocarina",
    "Harmonica",
    "Vibraphone",
    "Marimba",
    "Xylophone",
    "Glockenspiel",
    "Tubular bells",
    "Thumb piano",
    "Balafon",
];

#[derive(Deserialize)]
struct Index {
    instruments: Vec<Real>,
    kits: Vec<Kit>,
    hits: Vec<Hit>,
}

/// An instrument: its recordings, and how the sampler's set for it.
#[derive(Deserialize)]
pub struct Real {
    name: String,
    pub values: HashMap<String, f32>,
    pub zones: Vec<Zone>,
}

#[derive(Deserialize)]
pub struct Zone {
    pub file: String,
    /// What it sounds as it is, by MIDI note.
    pub note: f32,
    pub lo: u8,
    pub hi: u8,
    /// How softly and how hard a key's struck to be its.
    pub soft: u8,
    pub hard: u8,
    /// Where it goes round while a key's held, in frames, and over how many it's joined.
    #[serde(default, rename = "loop")]
    pub round: Option<[i32; 3]>,
}

/// A drum kit: each pad's recordings, soft to hard.
#[derive(Deserialize)]
pub struct Kit {
    name: String,
    pub pads: Vec<Pad>,
}
#[derive(Deserialize)]
pub struct Pad {
    pub layers: Vec<Layer>,
}
#[derive(Deserialize)]
pub struct Layer {
    pub file: String,
    pub soft: f32,
    pub hard: f32,
    /// Its turn among those just as hard (0: it has none to share with).
    pub take: i32,
}

/// One for the library, by its folder and name.
#[derive(Deserialize)]
pub struct Hit {
    pub name: String,
    pub file: String,
}

fn index() -> &'static Index {
    static I: OnceLock<Index> = OnceLock::new();
    I.get_or_init(|| {
        let none = Index { instruments: vec![], kits: vec![], hits: vec![] };
        serde_json::from_slice(&file("index.json").unwrap_or_default()).unwrap_or(none)
    })
}

pub fn instrument(name: &str) -> Option<&'static Real> {
    index().instruments.iter().find(|i| i.name == name)
}
pub fn kit(name: &str) -> Option<&'static Kit> {
    index().kits.iter().find(|k| k.name == name)
}
pub fn hits() -> &'static [Hit] {
    &index().hits
}

fn file(name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(PACK)).ok()?;
    let mut f = z.by_name(name).ok()?;
    let mut b = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut b).ok()?;
    Some(b)
}

/// One of the recordings: its samples, interleaved, and how many to a frame.
pub fn sound(name: &str) -> Option<(Vec<f32>, usize)> {
    let mut d = vorbis_rs::VorbisDecoder::<Cursor<Vec<u8>>>::new(Cursor::new(file(name)?)).ok()?;
    let ch = d.channels().get() as usize;
    let mut out = vec![];
    while let Ok(Some(b)) = d.decode_audio_block() {
        let b = b.samples();
        for i in 0..b.first().map_or(0, |c| c.len()) {
            out.extend(b.iter().map(|c| c[i]));
        }
    }
    (!out.is_empty()).then_some((out, ch))
}

/// The same, on as many cores as there are: an instrument has a couple of dozen.
pub fn sounds(names: &[&str]) -> Vec<Option<(Vec<f32>, usize)>> {
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<OnceLock<_>> = names.iter().map(|_| OnceLock::new()).collect();
    std::thread::scope(|s| {
        for _ in 0..hands {
            s.spawn(|| {
                while let Some(n) = names.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let i = names.iter().position(|x| x == n).unwrap_or(0);
                    let _ = out[i].set(sound(n));
                }
            });
        }
    });
    out.into_iter().map(|o| o.into_inner().flatten()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instrument::Running;
    use crate::model::Instrument;

    /// A key held for so many seconds, and what's heard of it (left).
    fn play(i: &Instrument, key: u8, velocity: f32, held: f64, secs: f64) -> Vec<f32> {
        play_both(i, key, velocity, held, secs).iter().step_by(2).copied().collect()
    }
    fn play_both(i: &Instrument, key: u8, velocity: f32, held: f64, secs: f64) -> Vec<f32> {
        let mut r = Running::new(i, 48000.0).unwrap();
        r.note_on(key, velocity);
        let mut out = vec![];
        let mut down = true;
        while (out.len() as f64) < secs * 96000.0 {
            if down && out.len() as f64 >= held * 96000.0 {
                r.note_off(key);
                down = false;
            }
            let mut b = [0f32; 512];
            r.render_add(&mut b, 256);
            out.extend(b);
        }
        out
    }
    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }
    /// How strong one frequency is.
    fn at(x: &[f32], hz: f64) -> f64 {
        let (mut c, mut s) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let w = std::f64::consts::TAU * hz * i as f64 / 48000.0;
            let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
            c += *v as f64 * h * w.cos();
            s += *v as f64 * h * w.sin();
        }
        (c * c + s * s).sqrt()
    }

    #[test]
    fn everything_in_the_pack_is_there() {
        assert_eq!(index().instruments.len(), INSTRUMENTS.len());
        for n in INSTRUMENTS {
            let r = instrument(n).unwrap();
            for z in &r.zones {
                let (x, ch) = sound(&z.file).unwrap_or_else(|| panic!("{}", z.file));
                let frames = (x.len() / ch) as i32;
                assert!(z.lo <= z.hi && z.soft < z.hard && frames > 4800, "{}", z.file);
                if let Some([a, b, f]) = z.round {
                    assert!(f <= a && a < b && b <= frames, "{}: {a} {b} {f} of {frames}", z.file);
                }
            }
            // Every key, however it's struck, has one.
            for k in 0..=127u8 {
                for v in [1u8, 72, 73, 127] {
                    let on = |z: &&Zone| (z.lo..=z.hi).contains(&k) && (z.soft..=z.hard).contains(&v);
                    assert_eq!(r.zones.iter().filter(on).count(), 1, "{n}: {k} {v}");
                }
            }
        }
        for k in &index().kits {
            assert_eq!(k.pads.len(), 16);
            assert!(k.pads.iter().all(|p| !p.layers.is_empty() && p.layers.iter().all(|l| sound(&l.file).is_some())));
        }
        assert!(hits().iter().all(|h| sound(&h.file).is_some()));
    }

    #[test]
    fn real_instruments_are_in_tune_and_even() {
        for n in INSTRUMENTS {
            let i = Instrument::sampler(n);
            let mut levels = vec![];
            for key in [60u8, 64, 67, 72] {
                let x = play(&i, key, 0.8, 0.8, 0.9);
                let x = &x[2400..];
                levels.push(20.0 * rms(x).log10());
                // A tubular bell's note isn't any of its own tones, but what they add up to.
                if *n != "Tubular bells" {
                    let hz = 440.0 * 2f64.powf((key as f64 - 69.0) / 12.0);
                    let near = |r: f64| (1..=2).map(|h| at(x, hz * h as f64 * r)).sum::<f64>();
                    let (own, off) = (near(1.0), near(2f64.powf(1.0 / 12.0)).max(near(2f64.powf(-1.0 / 12.0))));
                    assert!(own > off * 3.0, "{n} {key}: {own:.1} {off:.1}");
                }
            }
            let (low, high) = levels.iter().fold((0f32, -99f32), |m, l| (m.0.min(*l), m.1.max(*l)));
            println!("{n}: {levels:.1?}");
            assert!(high - low < 7.0 && low > -44.0 && high < -12.0, "{n}: {levels:?}");
        }
    }

    #[test]
    fn what_goes_round_has_no_seam() {
        for n in ["Pipe organ", "Saxophone", "Recorder", "Ocarina", "Harmonica"] {
            for key in [55u8, 62, 69, 76] {
                let x = play_both(&Instrument::sampler(n), key, 0.8, 9.0, 9.5);
                // As loud all along, but for how it breathes.
                let l: Vec<f32> = x[96000..9 * 96000].chunks(9600).map(|c| 20.0 * rms(c).log10()).collect();
                let (a, b) = l.iter().fold((0f32, -99f32), |m, v| (m.0.min(*v), m.1.max(*v)));
                assert!(b - a < 7.0, "{n} {key}: {a} to {b}");
                assert!(rms(&x[x.len() - 2000..]) < 0.05 * rms(&x[192000..200000]), "{n} {key}: it stops");
            }
        }
    }

    #[test]
    fn real_drums_are_as_loud_as_the_rest() {
        let pads = crate::instrument::kit_pads();
        for name in ["Real drums", "Real hand drums"] {
            for (i, (key, pad)) in pads.iter().enumerate() {
                let peak = |k: &Instrument, v: f32| play(k, *key, v, 0.1, 1.0).iter().fold(0f32, |m, x| m.max(x.abs()));
                let db = |x: f32| 20.0 * x.log10();
                let real = Instrument::drums(name);
                let (soft, hard, ours) =
                    (db(peak(&real, 0.3)), db(peak(&real, 1.0)), db(peak(&Instrument::kit(), 1.0)));
                println!("{name} {i} {pad}: {soft:.0} {hard:.0}, ours {ours:.0}");
                assert!(hard > soft + 2.0 && hard < 7.0 && hard > -20.0, "{name} {pad}: {soft} {hard}");
            }
        }
    }
}
