// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Rooms for Convolution: a recording of how a space rings, which everything played through the
//! effect then rings like. It can be an impulse response somebody made, or a clap or a burst
//! balloon recorded on a telephone: what's before it and the hiss it dies away into are cut.
//! Songs keep where the file is, and the file stays where it was.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::pool::{self, Audio};

/// The longest a room rings, in seconds: as much as the engine takes.
pub const LONGEST: f64 = 12.0;
/// How much of a file is looked through for one.
const LOOKED_THROUGH: f64 = 60.0;
/// Rooms kept ready, those used last.
const KEPT: usize = 16;

/// A room that's been read: from which file, as it was when, and for which rate.
struct Ready {
    path: String,
    changed: Option<SystemTime>,
    rate: u32,
    room: Arc<Audio>,
}

static READY: Mutex<Vec<Ready>> = Mutex::new(Vec::new());

/// What a room's called: its file, without the ending.
pub fn called(path: &str) -> String {
    let name = crate::lost::name(path);
    name.rsplit_once('.').map_or(name, |n| n.0).to_string()
}

/// A room, made ready to play at this rate. Quick if it's been read before.
pub fn read(path: &str, rate: f64) -> Result<Arc<Audio>, String> {
    let there = std::fs::metadata(path).inspect_err(|_| READY.lock().unwrap().retain(|r| r.path != path));
    let changed = there.map_err(|e| e.to_string())?.modified().ok();
    if let Some(room) = kept(|r| r.path == path && r.changed == changed && r.rate == rate as u32) {
        return Ok(room);
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let ext = Path::new(path).extension().and_then(|e| e.to_str());
    let (mut x, channels, own) = pool::decode_some(Box::new(file), ext, LOOKED_THROUGH)?;
    if channels == 1 {
        x = x.into_iter().flat_map(|v| [v, v]).collect();
    }
    let x = prepare(&x, own).ok_or("there's nothing to hear in it")?;
    let room = Arc::new(Audio::new(pool::resample(&x, own, rate)));
    let mut ready = READY.lock().unwrap();
    ready.retain(|r| r.path != path || r.rate != rate as u32);
    if ready.len() >= KEPT {
        ready.remove(0);
    }
    ready.push(Ready { path: path.into(), changed, rate: rate as u32, room: room.clone() });
    Ok(room)
}

/// One that's been read already, for a picture of it.
pub fn seen(path: &str, rate: f64) -> Option<Arc<Audio>> {
    kept(|r| r.path == path && r.rate == rate as u32)
}

/// The one that's this, which is then the last that was used.
fn kept(is: impl Fn(&Ready) -> bool) -> Option<Arc<Audio>> {
    let mut ready = READY.lock().unwrap();
    let at = ready.iter().position(is)?;
    let r = ready.remove(at);
    let room = r.room.clone();
    ready.push(r);
    Some(room)
}

/// Only the room's own sound (stereo, interleaved): from just before the clap to where it's died away.
fn prepare(x: &[f32], rate: f64) -> Option<Vec<f32>> {
    let loud = |f: &[f32]| f[0].abs().max(f[1].abs());
    let peak = x.chunks_exact(2).map(loud).filter(|v| v.is_finite()).fold(0f32, f32::max);
    if peak < 1e-5 {
        return None;
    }
    // A twentieth as loud as the loudest is the clap, and not somebody getting ready to.
    let first = x.chunks_exact(2).position(|f| loud(f) >= peak * 0.05)?;
    let from = first.saturating_sub((rate * 0.001) as usize);
    let x = &x[from * 2..];

    let step = (rate * 0.02) as usize;
    let power: Vec<f32> =
        x.chunks_exact(step * 2).map(|w| w.iter().map(|v| v * v).sum::<f32>() / w.len() as f32).collect();
    let end = dies_away(&power).map_or(x.len() / 2, |w| w * step).min((LONGEST * rate) as usize).max(2);
    // It goes out over a tenth of its length, or it'd stop with a click.
    let fade = (end / 10).max(1);
    let mut out = x[..end.min(x.len() / 2) * 2].to_vec();
    let frames = out.len() / 2;
    for (i, f) in out.chunks_exact_mut(2).enumerate() {
        let left = ((frames - i) as f32 / fade as f32).min(1.0);
        f.iter_mut().for_each(|v| *v = if v.is_finite() { *v * left } else { 0.0 });
    }
    Some(out)
}

/// The longest there's nothing between two echoes, in fiftieths of a second.
const GAP: usize = 50;

/// Where a sound has sunk into the hiss that was there anyway, from how strong it is over time. None,
/// if it's still dying away at the end.
fn dies_away(power: &[f32]) -> Option<usize> {
    let tenth = power.len() / 10;
    if tenth < 3 {
        return None;
    }
    let middle = |p: &[f32]| {
        let mut p = p.to_vec();
        p.sort_by(f32::total_cmp);
        p[p.len() / 2]
    };
    let most = power.iter().fold(0f32, |m, p| m.max(*p));
    let last = middle(&power[power.len() - tenth..]);
    let before = middle(&power[power.len() - 2 * tenth..power.len() - tenth]);
    // 90 dB down it's as good as silent; else it's hiss if it's stopped falling.
    let silent = most * 1e-9;
    if last > silent && before > last * 1.4 {
        return None;
    }
    let hiss = last.max(silent) * 2.0;
    // An echo may be some way behind the one before. What comes a second after them all isn't one: it's
    // whoever clapped, reaching to stop the recording.
    let mut end = 0;
    for (w, _) in power.iter().enumerate().filter(|(_, p)| **p >= hiss) {
        if w > end + GAP {
            break;
        }
        end = w + 1;
    }
    Some(end + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48000.0;

    /// Noise that falls by 60 dB in so long, after some quiet, with a hiss under it all.
    fn clap(quiet: f64, ring: f64, long: f64, hiss: f32) -> Vec<f32> {
        let mut seed = 1u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as f32 / 32768.0 - 1.0
        };
        (0..(long * RATE) as usize * 2)
            .map(|i| {
                let t = (i / 2) as f64 / RATE - quiet;
                let room = if t < 0.0 { 0.0 } else { 10f64.powf(-3.0 * t / ring) as f32 * 0.8 };
                noise() * room + noise() * hiss
            })
            .collect()
    }
    fn seconds(x: &[f32]) -> f64 {
        x.len() as f64 / 2.0 / RATE
    }

    #[test]
    fn a_clap_is_cut_to_the_room() {
        // It's 54 dB over the hiss, so it's under it after nine tenths of its fall.
        let x = prepare(&clap(1.5, 1.0, 8.0, 0.0016), RATE).unwrap();
        assert!((0.7..1.2).contains(&seconds(&x)), "{}", seconds(&x));
        assert!(x[..200].iter().any(|v| v.abs() > 0.4), "it starts at once");
        assert!(x[x.len() - 2].abs() < 1e-4, "and ends without a click");
        // So does a knock when it's long gone, but an echo stays.
        let mut long = clap(0.5, 1.0, 8.0, 0.0016);
        let at = |t: f64| (t * RATE) as usize * 2;
        long[at(6.0)..at(6.1)].iter_mut().for_each(|v| *v *= 200.0);
        assert!(seconds(&prepare(&long, RATE).unwrap()) < 1.2);
        long[at(1.9)..at(2.0)].iter_mut().for_each(|v| *v *= 50.0);
        let x = seconds(&prepare(&long, RATE).unwrap());
        assert!((1.45..1.6).contains(&x), "{x}");
        // Digital silence after it goes too.
        let x = prepare(&clap(0.5, 1.0, 9.0, 0.0), RATE).unwrap();
        assert!((1.2..2.5).contains(&seconds(&x)), "{}", seconds(&x));
    }

    #[test]
    fn one_thats_ready_is_left_whole() {
        // Still falling where the file ends.
        let x = prepare(&clap(0.0, 3.0, 2.0, 0.0), RATE).unwrap();
        assert!((seconds(&x) - 2.0).abs() < 0.01, "{}", seconds(&x));
        // As much as the engine takes, and no more.
        assert_eq!(seconds(&prepare(&clap(0.0, 60.0, 30.0, 0.0), RATE).unwrap()), LONGEST);
        // Too short to tell, and nothing at all.
        assert!(prepare(&[0.5, 0.5, 0.2, 0.2], RATE).is_some());
        assert!(prepare(&vec![0.0; 9600], RATE).is_none() && prepare(&[], RATE).is_none());
    }

    #[test]
    fn read_once_till_it_changes() {
        let p = std::env::temp_dir().join(format!("prismo-room-{}.wav", std::process::id()));
        let path = p.to_string_lossy().into_owned();
        pool::write_wav(&p, &clap(0.2, 0.5, 2.0, 0.0), 48000).unwrap();
        let a = read(&path, RATE).unwrap();
        assert!(Arc::ptr_eq(&a, &read(&path, RATE).unwrap()) && Arc::ptr_eq(&a, &seen(&path, RATE).unwrap()));
        // Another rate, as long.
        let b = read(&path, 96000.0).unwrap();
        assert!((b.frames as i64 - 2 * a.frames as i64).abs() < 4);
        std::fs::remove_file(&p).unwrap();
        assert!(read(&path, RATE).is_err() && seen(&path, RATE).is_none());
    }
}
