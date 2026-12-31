// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The song played as fast as it'll go, into memory: the whole mix, or each track by itself.

use super::*;

/// Instruments by their track, and effects by their own id.
pub type Engines = (Vec<(u64, Running)>, Vec<(u64, devices::Running)>);

/// The engines a set needs: an instrument per instrument track, a device per device.
pub fn engines(set: &Set, rate: f64) -> Engines {
    let mut inst = Vec::new();
    let mut devs = Vec::new();
    for t in set.all_tracks() {
        // Gear can't be hurried: a song's written out without it.
        if t.kind == Kind::Instrument
            && !matches!(t.instrument, crate::model::Instrument::Gear { .. })
            && let Some(r) = Running::new(&t.instrument, rate as f32)
        {
            inst.push((t.id, r));
        }
        for d in &t.devices {
            // A box outside can't be hurried: without it.
            if d.kind == "outside" {
                continue;
            }
            if let Some((r, _)) = devices::Running::for_device(d, rate as f32) {
                devs.push((d.id, r));
            }
        }
    }
    (inst, devs)
}

/// Render a set offline: from beat 0 to its end at `rate` (stereo interleaved), plus a tail.
/// Loops are ignored: a bounce plays the arrangement through once.
pub fn bounce(set: &Set, pool: &Pool, rate: f64, tail_seconds: f64) -> Vec<f32> {
    bounce_on(crate::cores::available(), set, pool, rate, tail_seconds)
}

/// The plugins that wouldn't load, each with the track it's on.
fn missing(set: &Set, (instruments, devices): &Engines) -> Vec<String> {
    let mut all = vec![];
    for t in set.all_tracks() {
        if let (Kind::Instrument, crate::model::Instrument::Plugin { name, .. }) = (t.kind, &t.instrument)
            && !instruments.iter().any(|i| i.0 == t.id)
        {
            all.push(format!("{name} couldn't be loaded, so {} is silent", t.name));
        }
        for d in t.devices.iter().filter(|d| !devices.iter().any(|x| x.0 == d.id)) {
            if let Some((_, id)) = devices::plugin_kind(&d.kind) {
                all.push(format!("{id} couldn't be loaded, so {} plays without it", t.name));
            }
        }
    }
    all
}

/// A player with the song in it, about to play it through once from the start, how long that is in seconds, and
/// what couldn't be loaded.
fn ready(cores: usize, set: &Set, pool: &Pool, rate: f64) -> (Player, Handle, f64, Vec<String>) {
    let (mut p, mut h) = player(rate);
    p.use_cores(cores, true);
    let mut s = set.clone();
    s.looping = false;
    s.metronome = false;
    s.punch = false;
    let mut pool = pool.clone();
    pool.rate = rate;
    fill_variants(&s, &mut pool);
    let made = engines(&s, rate);
    let missing = missing(&s, &made);
    let (instruments, devices) = made;
    let length = s.seconds(s.length());
    let plan = Arc::new(crate::plan::plan(&s));
    h.send(Command::Pool(Arc::new(pool)));
    h.send(Command::Song { set: Arc::new(s), plan, instruments, devices, values: vec![] });
    p.take_commands();
    h.send(Command::Play);
    (p, h, length, missing)
}

/// The same, on this many cores. However many, the sound is the same.
pub fn bounce_on(cores: usize, set: &Set, pool: &Pool, rate: f64, tail_seconds: f64) -> Vec<f32> {
    let (mut p, mut h, length, _) = ready(cores, set, pool, rate);
    // The set comes out late by its slowest path: render that much more, and cut it off the front.
    let late = p.latency();
    let frames = ((length + tail_seconds) * rate).ceil() as usize + late;
    let mut out = vec![0f32; frames * 2];
    let stop_at = (length * rate).ceil() as usize;
    let mut done = 0;
    while done < frames {
        let n = (frames - done).min(1024);
        if done < stop_at && done + n >= stop_at {
            // Stop right at the end: everything still held lets go into the tail.
            let k = stop_at - done;
            p.process(&mut out[done * 2..(done + k) * 2]);
            h.send(Command::Stop);
            done += k;
            h.collect();
            continue;
        }
        p.process(&mut out[done * 2..(done + n) * 2]);
        h.collect();
        done += n;
    }
    drop(p);
    out.drain(..late * 2);
    out
}

/// What's heard as a song's listened to.
pub enum Listened<'a> {
    /// The next of a track's sound, after its fader (stereo interleaved), or of the whole song's if it's the
    /// master's. Each begins where the song does, however late it came out.
    Sound(u64, &'a [f32]),
    /// A track has a note begin, this many frames into the song.
    Note(u64, usize),
}

/// Play a song through once, for so many frames, hearing each track by itself as well as all of them together.
/// It's all in one go, so it takes no longer than playing the song. Gives back what couldn't be loaded.
pub fn listen(set: &Set, pool: &Pool, rate: f64, frames: usize, mut hear: impl FnMut(Listened)) -> Vec<String> {
    let (mut p, mut h, length, missing) = ready(crate::cores::available(), set, pool, rate);
    let stop_at = (length * rate).ceil() as usize;
    let ids: Vec<u64> = p.plan.slots.iter().map(|s| s.id).take(MAX_SLOTS + 1).collect();
    let heard = |i: &usize| {
        let kind = p.plan.slots[*i].kind;
        matches!(kind, Kind::Instrument | Kind::Audio | Kind::Master)
    };
    let which: Vec<usize> = (0..ids.len()).filter(heard).collect();
    // How much of each is still to go by before its beginning.
    let mut early: Vec<usize> = which
        .iter()
        .map(|i| match p.plan.slots[*i].kind {
            Kind::Master => p.latency(),
            _ => (f32::from_bits(p.shared.held[*i].1.load(Ordering::Relaxed)) as f64 * rate).round() as usize,
        })
        .collect();
    let all = frames + early.iter().max().copied().unwrap_or(0);
    let mut out = vec![0f32; MAX_BLOCK * 2];
    let mut left = vec![frames; which.len()];
    let mut done = 0;
    p.take_commands();
    while done < all {
        let until = if done < stop_at { stop_at.min(all) } else { all };
        let n = p.block(&mut out[..(until - done).min(MAX_BLOCK) * 2]);
        for (k, &i) in which.iter().enumerate() {
            for e in p.strips[i].events.iter().filter(|e| e.on && ids[i] != crate::model::MASTER) {
                hear(Listened::Note(ids[i], done + e.frame as usize));
            }
            let skip = early[k].min(n);
            early[k] -= skip;
            let take = (n - skip).min(left[k]);
            left[k] -= take;
            if take > 0 {
                hear(Listened::Sound(ids[i], &p.bufs[i][skip * 2..(skip + take) * 2]));
            }
        }
        done += n;
        if done == stop_at {
            h.send(Command::Stop);
            p.take_commands();
        }
        h.collect();
    }
    missing
}

/// Each track's own bounce (its sound alone, through its chain, fader and groups, with the
/// master's chain left out), by track id: stems.
pub fn stems(set: &Set, pool: &Pool, rate: f64, tail_seconds: f64) -> Vec<(u64, Vec<f32>)> {
    set.tracks
        .iter()
        // One that's muted would be a file of nothing.
        .filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio) && !t.mute)
        .map(|t| {
            let mut s = set.clone();
            s.master.mute = false;
            for x in &mut s.tracks {
                x.solo = x.id == t.id;
            }
            s.master.devices.clear();
            s.master.automation.clear();
            s.master.volume = 0.0;
            (t.id, bounce(&s, pool, rate, tail_seconds))
        })
        .collect()
}

/// Turn them all down alike if any's louder than a file can hold, so they still add up to the song.
/// By how much, in dB.
pub fn fit(stems: &mut [(u64, Vec<f32>)]) -> Option<f32> {
    let peak = stems.iter().flat_map(|s| &s.1).fold(0f32, |m, x| m.max(x.abs()));
    if peak <= 1.0 {
        return None;
    }
    let by = 0.98 / peak;
    stems.iter_mut().flat_map(|s| &mut s.1).for_each(|x| *x *= by);
    Some(-20.0 * by.log10())
}

/// 32-bit float WAV bytes for stereo interleaved audio.
pub fn wav(audio: &[f32], rate: u32) -> Vec<u8> {
    let data = (audio.len() * 4) as u32;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 8).to_le_bytes());
    w.extend_from_slice(&8u16.to_le_bytes());
    w.extend_from_slice(&32u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for x in audio {
        w.extend_from_slice(&x.to_le_bytes());
    }
    w
}
