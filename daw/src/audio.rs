// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing a set. [`Player`] is the audio side: it holds a frozen copy of the set and each
//! track's running instrument, schedules notes to the exact frame, and mixes the tracks
//! through their strips. The UI talks to it over a lock-free ring ([`Command`]) and reads the
//! playhead from [`Shared`]; instruments it lets go of go back over a second ring, so freeing
//! (and making) them happens on the UI thread, never the audio one. The same player renders
//! offline for bouncing and for the tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::instrument::{MAX_BLOCK, Running};
use crate::model::Set;

/// What the UI asks of the player.
pub enum Command {
    /// Play this set from now on. `instruments` carries a new engine for each track whose
    /// instrument changed (by track id); the others keep theirs.
    Song {
        set: Arc<Set>,
        instruments: Vec<(u64, Running)>,
    },
    Play,
    Stop,
    /// move the playhead (beats)
    Seek(f64),
    /// sound a note on a track now (the piano roll's keys), and let it go
    NoteOn {
        track: u64,
        key: u8,
        velocity: f32,
    },
    NoteOff {
        track: u64,
        key: u8,
    },
}

/// What the player shows the UI: the playhead, and whether it's moving.
#[derive(Default)]
pub struct Shared {
    beat: AtomicU64,
    playing: AtomicBool,
    /// the loudest sample of the last block, for the meter (f32 bits)
    peak: AtomicU64,
}

impl Shared {
    pub fn beat(&self) -> f64 {
        f64::from_bits(self.beat.load(Ordering::Relaxed))
    }
    pub fn playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }
    pub fn peak(&self) -> f32 {
        f64::from_bits(self.peak.load(Ordering::Relaxed)) as f32
    }
}

#[derive(Clone, Copy)]
struct Event {
    frame: u32,
    on: bool,
    key: u8,
    velocity: f32,
}

#[derive(Clone, Copy)]
struct Held {
    key: u8,
    /// the beats it starts and ends at
    start: f64,
    end: f64,
}

struct Lane {
    id: u64,
    inst: Option<Running>,
    events: Vec<Event>,
    held: Vec<Held>,
    buf: Vec<f32>,
    /// the strip's gains, smoothed per block: left, right
    gain: [f32; 2],
}

impl Lane {
    fn new(id: u64, inst: Option<Running>) -> Lane {
        Lane {
            id,
            inst,
            events: Vec::with_capacity(1024),
            held: Vec::with_capacity(512),
            buf: vec![0.0; MAX_BLOCK * 2],
            gain: [0.0; 2],
        }
    }
}

pub struct Player {
    rate: f64,
    set: Arc<Set>,
    lanes: Vec<Lane>,
    /// the playhead: a beat, and frames played since it (so it never drifts)
    anchor: f64,
    since: u64,
    playing: bool,
    click_phase: f32,
    click_left: u32,
    click_accent: bool,
    commands: Consumer<Command>,
    /// instruments and sets let go of, for the UI thread to drop
    trash: Producer<Garbage>,
    shared: Arc<Shared>,
}

/// What the player hands back to be freed off the audio thread.
pub enum Garbage {
    Instrument(Running),
    Set(Arc<Set>),
}

/// The UI's end of a player.
pub struct Handle {
    pub commands: Producer<Command>,
    pub trash: Consumer<Garbage>,
    pub shared: Arc<Shared>,
    pub rate: f64,
}

impl Handle {
    /// Send a command; false if the ring is full (the player isn't keeping up).
    pub fn send(&mut self, c: Command) -> bool {
        self.commands.push(c).is_ok()
    }
    /// Drop whatever the player has let go of.
    pub fn collect(&mut self) {
        while self.trash.pop().is_ok() {}
    }
}

/// A player and its handle, at `rate`.
pub fn player(rate: f64) -> (Player, Handle) {
    let (cp, cc) = RingBuffer::new(256);
    let (tp, tc) = RingBuffer::new(1024);
    let shared = Arc::new(Shared::default());
    let p = Player {
        rate,
        set: Arc::new(Set::default()),
        lanes: Vec::with_capacity(256),
        anchor: 0.0,
        since: 0,
        playing: false,
        click_phase: 0.0,
        click_left: 0,
        click_accent: false,
        commands: cc,
        trash: tp,
        shared: shared.clone(),
    };
    (p, Handle { commands: cp, trash: tc, shared, rate })
}

fn db(x: f32) -> f32 {
    if x <= -60.0 { 0.0 } else { 10f32.powf(x / 20.0) }
}

impl Player {
    fn throw(&mut self, g: Garbage) {
        // a full trash ring means the UI hasn't collected in a long while: drop it here
        // rather than block (it frees, but only in that rare case)
        let _ = self.trash.push(g);
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Song { set, instruments } => {
                let mut instruments = instruments;
                // keep lanes in the set's order, reusing each track's lane
                let mut lanes = std::mem::take(&mut self.lanes);
                for t in &set.tracks {
                    let fresh =
                        instruments.iter().position(|(id, _)| *id == t.id).map(|i| instruments.swap_remove(i).1);
                    let lane = match lanes.iter().position(|l| l.id == t.id) {
                        Some(i) => {
                            let mut l = lanes.swap_remove(i);
                            if let Some(inst) = fresh {
                                if let Some(old) = l.inst.replace(inst) {
                                    self.throw(Garbage::Instrument(old));
                                }
                                l.held.clear();
                            }
                            l
                        }
                        None => Lane::new(t.id, fresh),
                    };
                    self.lanes.push(lane);
                }
                for l in lanes {
                    if let Some(inst) = l.inst {
                        self.throw(Garbage::Instrument(inst));
                    }
                }
                for (_, inst) in instruments {
                    self.throw(Garbage::Instrument(inst));
                }
                if set.tempo != self.set.tempo {
                    // keep the playhead where it is under the new tempo
                    self.anchor = self.beat();
                    self.since = 0;
                }
                let tempo = set.tempo as f32;
                for l in &mut self.lanes {
                    if let Some(i) = &mut l.inst {
                        i.set_tempo(tempo);
                    }
                }
                let old = std::mem::replace(&mut self.set, set);
                self.throw(Garbage::Set(old));
            }
            Command::Play => {
                self.playing = true;
                // a beat at the playhead counts in the click
                self.click_left = 0;
            }
            Command::Stop => {
                self.playing = false;
                self.release_all();
            }
            Command::Seek(b) => {
                self.anchor = b.max(0.0);
                self.since = 0;
                self.release_all();
            }
            Command::NoteOn { track, key, velocity } => {
                if let Some(l) = self.lanes.iter_mut().find(|l| l.id == track)
                    && let Some(i) = &mut l.inst
                {
                    i.note_on(key, velocity);
                }
            }
            Command::NoteOff { track, key } => {
                if let Some(l) = self.lanes.iter_mut().find(|l| l.id == track)
                    && let Some(i) = &mut l.inst
                {
                    i.note_off(key);
                }
            }
        }
    }

    fn release_all(&mut self) {
        for l in &mut self.lanes {
            if let Some(i) = &mut l.inst {
                for h in &l.held {
                    i.note_off(h.key);
                }
                i.all_notes_off();
            }
            l.held.clear();
        }
    }

    fn per_frame(&self) -> f64 {
        self.set.tempo / 60.0 / self.rate
    }

    /// the playhead, in beats
    pub fn beat(&self) -> f64 {
        self.anchor + self.since as f64 * self.per_frame()
    }

    /// Render `out.len() / 2` frames, stereo interleaved, replacing what's there.
    pub fn process(&mut self, out: &mut [f32]) {
        while let Ok(c) = self.commands.pop() {
            self.command(c);
        }
        out.fill(0.0);
        let frames = out.len() / 2;
        let mut done = 0;
        let mut peak = 0f32;
        while done < frames {
            let n = (frames - done).min(MAX_BLOCK);
            let n = self.block(&mut out[done * 2..(done + n) * 2]);
            done += n;
        }
        for x in out.iter() {
            peak = peak.max(x.abs());
        }
        self.shared.beat.store(self.beat().to_bits(), Ordering::Relaxed);
        self.shared.playing.store(self.playing, Ordering::Relaxed);
        self.shared.peak.store((peak as f64).to_bits(), Ordering::Relaxed);
    }

    /// One block of at most MAX_BLOCK frames, cut short at the loop end. Returns its length.
    fn block(&mut self, out: &mut [f32]) -> usize {
        let mut n = out.len() / 2;
        let set = self.set.clone();
        let per_frame = set.tempo / 60.0 / self.rate;
        let b0 = self.beat();
        // events land on the first frame at or after their beat, counted from the anchor
        let (anchor, f0) = (self.anchor, self.since as i64);
        let abs = |b: f64| ((b - anchor) / per_frame - 1e-7).ceil() as i64;
        let mut wrap = false;
        if self.playing && set.looping && set.loop_end > set.loop_start && b0 < set.loop_end {
            let left = (abs(set.loop_end) - f0).max(1) as usize;
            if left <= n {
                n = left;
                wrap = true;
            }
        }
        let b1 = b0 + n as f64 * per_frame;
        let f1 = f0 + n as i64;
        let inside = |b: f64| {
            let f = abs(b);
            f >= f0 && f < f1
        };
        let frame_of = |b: f64| (abs(b) - f0).clamp(0, n as i64 - 1) as u32;

        // schedule
        if self.playing {
            for lane in &mut self.lanes {
                lane.events.clear();
                let Some(track) = set.tracks.iter().find(|t| t.id == lane.id) else { continue };
                // endings first, so a note that ends where the next starts retriggers
                lane.held.retain(|h| {
                    if abs(h.end) < f1 {
                        if lane.events.len() < lane.events.capacity() {
                            lane.events.push(Event { frame: frame_of(h.end), on: false, key: h.key, velocity: 0.0 });
                        }
                        false
                    } else {
                        true
                    }
                });
                for clip in &track.clips {
                    if clip.start >= b1 + per_frame || clip.start + clip.length <= b0 - per_frame {
                        continue;
                    }
                    let clip_end = clip.start + clip.length;
                    for note in &clip.notes {
                        if note.start >= clip.length {
                            continue;
                        }
                        let s = clip.start + note.start;
                        if s >= anchor && inside(s) && lane.events.len() < lane.events.capacity() {
                            let end = (s + note.length.max(1e-6)).min(clip_end);
                            lane.events.push(Event {
                                frame: frame_of(s),
                                on: true,
                                key: note.key,
                                velocity: note.velocity,
                            });
                            if lane.held.len() < lane.held.capacity() {
                                lane.held.push(Held { key: note.key, start: s, end });
                            }
                        }
                    }
                }
                // a note shorter than the block ends in it too
                let mut i = 0;
                while i < lane.held.len() {
                    let h = lane.held[i];
                    // (one that would end on the frame it starts ends a block later, at its first frame)
                    let after_start = h.start < b0 || frame_of(h.end) > frame_of(h.start);
                    if abs(h.end) < f1 && after_start && lane.events.len() < lane.events.capacity() {
                        lane.events.push(Event { frame: frame_of(h.end), on: false, key: h.key, velocity: 0.0 });
                        lane.held.swap_remove(i);
                    } else {
                        i += 1;
                    }
                }
                lane.events.sort_by_key(|e| (e.frame, e.on));
            }
        } else {
            for lane in &mut self.lanes {
                lane.events.clear();
            }
        }

        // render and mix
        let any_solo = set.tracks.iter().any(|t| t.solo);
        for lane in &mut self.lanes {
            let Some(track) = set.tracks.iter().find(|t| t.id == lane.id) else { continue };
            let Some(inst) = &mut lane.inst else { continue };
            let buf = &mut lane.buf[..n * 2];
            buf.fill(0.0);
            let mut at = 0usize;
            for e in &lane.events {
                let f = e.frame as usize;
                if f > at {
                    inst.render_add(&mut buf[at * 2..f * 2], f - at);
                    at = f;
                }
                if e.on { inst.note_on(e.key, e.velocity) } else { inst.note_off(e.key) }
            }
            if n > at {
                inst.render_add(&mut buf[at * 2..n * 2], n - at);
            }
            let audible = !track.mute && (!any_solo || track.solo);
            let g = if audible { db(track.volume) } else { 0.0 };
            let pan = track.pan.clamp(-1.0, 1.0);
            let a = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            let target = [g * a.cos() * std::f32::consts::SQRT_2, g * a.sin() * std::f32::consts::SQRT_2];
            for c in 0..2 {
                let (from, to) = (lane.gain[c], target[c]);
                for i in 0..n {
                    let k = from + (to - from) * (i + 1) as f32 / n as f32;
                    out[i * 2 + c] += buf[i * 2 + c] * k;
                }
                lane.gain[c] = to;
            }
        }

        // the click
        if self.playing && set.metronome {
            for i in 0..n {
                let b = b0 + i as f64 * per_frame;
                if b.floor() > (b - per_frame).floor() {
                    self.click_left = (0.03 * self.rate) as u32;
                    self.click_phase = 0.0;
                    self.click_accent = (b.floor() as i64).rem_euclid(set.beats_per_bar as i64) == 0;
                }
                if self.click_left > 0 {
                    let hz = if self.click_accent { 1760.0 } else { 1320.0 };
                    self.click_phase += hz / self.rate as f32;
                    let env = self.click_left as f32 / (0.03 * self.rate) as f32;
                    let v = 0.25 * env * env * (self.click_phase * std::f32::consts::TAU).sin();
                    out[i * 2] += v;
                    out[i * 2 + 1] += v;
                    self.click_left -= 1;
                }
            }
        }

        if self.playing {
            if wrap {
                self.release_all();
                self.anchor = set.loop_start;
                self.since = 0;
            } else {
                self.since += n as u64;
            }
        }
        n
    }
}

/// Render a set offline: `seconds` of it from beat 0 at `rate` (stereo interleaved), plus
/// its tail. Loops are ignored: a bounce plays the arrangement through once.
pub fn bounce(set: &Set, rate: f64, tail_seconds: f64) -> Vec<f32> {
    let (mut p, mut h) = player(rate);
    let mut s = set.clone();
    s.looping = false;
    s.metronome = false;
    let mut instruments = Vec::new();
    for t in &s.tracks {
        if let Some(r) = Running::new(&t.instrument, rate as f32) {
            instruments.push((t.id, r));
        }
    }
    let length = s.seconds(s.length());
    h.send(Command::Song { set: Arc::new(s), instruments });
    h.send(Command::Play);
    let frames = ((length + tail_seconds) * rate).ceil() as usize;
    let mut out = vec![0f32; frames * 2];
    let stop_at = (length * rate).ceil() as usize;
    let mut done = 0;
    while done < frames {
        let n = (frames - done).min(1024);
        if done < stop_at && done + n >= stop_at {
            // stop right at the end: everything still held lets go into the tail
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
    out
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

/// The sound card. Holds the stream; dropping it stops the audio.
pub struct Output {
    _stream: cpal::Stream,
}

/// Open the default output and play `player` through it. Returns the stream and its rate,
/// or why there's no audio.
pub fn open(make: impl FnOnce(f64) -> (Player, Handle)) -> Result<(Output, Handle), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no audio output device")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let channels = config.channels() as usize;
    let rate = config.sample_rate() as f64;
    let (mut p, h) = make(rate);
    let mut scratch = vec![0f32; 8192 * 2];
    let stream = device
        .build_output_stream(
            config.into(),
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels;
                let mut done = 0;
                while done < frames {
                    let n = (frames - done).min(scratch.len() / 2);
                    p.process(&mut scratch[..n * 2]);
                    for i in 0..n {
                        let frame = &mut data[(done + i) * channels..(done + i + 1) * channels];
                        for (c, x) in frame.iter_mut().enumerate() {
                            *x = if c < 2 { scratch[i * 2 + c] } else { 0.0 };
                        }
                        if channels == 1 {
                            frame[0] = 0.5 * (scratch[i * 2] + scratch[i * 2 + 1]);
                        }
                    }
                    done += n;
                }
            },
            |e| eprintln!("prismo: audio: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Output { _stream: stream }, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Instrument, Note};

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    /// The frame the first sound starts at (left channel above `floor`).
    fn onset(x: &[f32], floor: f32) -> Option<usize> {
        x.chunks(2).position(|f| f[0].abs() > floor)
    }

    fn one_note_set(inst: Instrument, at: f64) -> Set {
        let mut s = Set { tempo: 120.0, ..Set::default() };
        let t = s.add_track("T", inst);
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        s.clip_mut(c).unwrap().notes.push(Note { key: 60, start: at, length: 0.5, velocity: 1.0 });
        s
    }

    #[test]
    fn notes_land_on_their_frame() {
        // a kit hit (instant attack) at beat 1.0 at 120 BPM, 48 kHz: frame 24000 exactly
        let mut s = one_note_set(Instrument::Kit, 1.0);
        s.tracks[0].clips[0].notes[0].key = 36;
        let out = bounce(&s, 48000.0, 0.5);
        let at = onset(&out, 1e-4).expect("the kick sounds");
        assert!((24000..24000 + 4).contains(&at), "kick at frame {at}");
        assert!(rms(&out[..24000 * 2]) == 0.0, "silence before it");
    }

    #[test]
    fn every_instrument_sounds() {
        for inst in [
            Instrument::Prism { patch: Some("Pluck".into()), values: vec![] },
            Instrument::Prism { patch: None, values: vec![] },
            Instrument::Kit,
            Instrument::Sampler { instrument: "Keys".into() },
            Instrument::Sampler { instrument: "Choir".into() },
        ] {
            let label = inst.label();
            let mut s = one_note_set(inst, 0.0);
            if matches!(s.tracks[0].instrument, Instrument::Kit) {
                s.tracks[0].clips[0].notes[0].key = 38;
            }
            let out = bounce(&s, 48000.0, 0.5);
            let r = rms(&out);
            assert!(r > 1e-3 && r < 1.0, "{label}: rms {r}");
            assert!(out.iter().all(|x| x.is_finite()), "{label}: finite");
        }
    }

    #[test]
    fn mute_solo_and_volume() {
        let mut s = Set::demo();
        let all = rms(&bounce(&s, 48000.0, 0.0));
        for t in &mut s.tracks {
            t.mute = true;
        }
        assert_eq!(rms(&bounce(&s, 48000.0, 0.0)), 0.0);
        for t in &mut s.tracks {
            t.mute = false;
        }
        s.tracks[2].solo = true;
        let drums = rms(&bounce(&s, 48000.0, 0.0));
        assert!(drums > 0.0 && drums < all * 1.5);
        s.tracks[2].volume -= 6.0;
        let quieter = rms(&bounce(&s, 48000.0, 0.0));
        assert!((quieter / drums - 0.501).abs() < 0.01, "-6 dB halves it: {}", quieter / drums);
    }

    #[test]
    fn pan_moves_it() {
        let mut s = one_note_set(Instrument::Kit, 0.0);
        s.tracks[0].clips[0].notes[0].key = 38;
        s.tracks[0].pan = 1.0;
        let out = bounce(&s, 48000.0, 0.2);
        let l: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
        let r: Vec<f32> = out.chunks(2).map(|f| f[1]).collect();
        assert!(rms(&l) < rms(&r) * 0.01, "hard right");
    }

    #[test]
    fn notes_stop_at_the_clip_end_and_on_stop() {
        // a long pad note in a one-beat clip: quiet well after the clip ends
        let mut s = one_note_set(Instrument::Prism { patch: Some("Pluck".into()), values: vec![] }, 0.0);
        s.tracks[0].clips[0].length = 1.0;
        s.tracks[0].clips[0].notes[0].length = 100.0;
        let out = bounce(&s, 48000.0, 3.0);
        let end = &out[out.len() - 48000..];
        assert!(rms(end) < 1e-4, "released: {}", rms(end));
    }

    #[test]
    fn loops_back() {
        let s = Set { looping: true, loop_start: 0.0, loop_end: 2.0, ..one_note_set(Instrument::Kit, 0.0) };
        let (mut p, mut h) = player(48000.0);
        let inst = vec![(s.tracks[0].id, Running::new(&Instrument::Kit, 48000.0).unwrap())];
        h.send(Command::Song { set: Arc::new(s), instruments: inst });
        h.send(Command::Play);
        let mut out = vec![0f32; 48000 * 2 * 3 / 2]; // 1.5 s = 3 beats
        p.process(&mut out);
        let b = h.shared.beat();
        assert!((b - 1.0).abs() < 1e-6, "wrapped to beat {b}");
        assert!(h.shared.playing());
    }

    #[test]
    fn swaps_instruments_without_dropping_them_on_the_audio_side() {
        let mut s = Set::default();
        let t = s.add_track("A", Instrument::Kit);
        let (mut p, mut h) = player(48000.0);
        let one = Running::new(&Instrument::Kit, 48000.0).unwrap();
        h.send(Command::Song { set: Arc::new(s.clone()), instruments: vec![(t, one)] });
        let mut out = vec![0f32; 512];
        p.process(&mut out);
        let two = Running::new(&Instrument::Kit, 48000.0).unwrap();
        h.send(Command::Song { set: Arc::new(s), instruments: vec![(t, two)] });
        p.process(&mut out);
        let mut back = 0;
        while let Ok(g) = h.trash.pop() {
            if matches!(g, Garbage::Instrument(_)) {
                back += 1;
            }
        }
        assert_eq!(back, 1, "the first kit came back to be freed");
    }

    #[test]
    fn writes_a_wav() {
        let w = wav(&[0.0, 0.5, -0.5, 1.0], 48000);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 16);
        assert_eq!(f32::from_le_bytes(w[48..52].try_into().unwrap()), 0.5);
    }
}
