// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing gear outside the computer: notes and knobs out over MIDI, each at its moment rather
//! than when the sound card asked, and the beat for drum machines and sequencers to keep to.
//! Every port has a thread of its own that waits for each message's time; the audio thread only
//! puts messages in a ring.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::model::Ctl;
use crate::params::ParamSpec;

/// A message and when it's to go.
#[derive(Clone, Copy, Debug)]
pub struct Out {
    pub when: Instant,
    pub bytes: [u8; 3],
    pub len: u8,
}

/// How long after it's asked for a sound comes out of the speakers, in microseconds: what's
/// played by gear heard by itself waits as long. (The sound card says; see audio/card.rs.)
pub static SPEAKERS: AtomicU32 = AtomicU32::new(0);

// ---- ports

/// Something MIDI is sent to.
pub struct Port {
    pub name: String,
    new: Mutex<mpsc::Sender<Consumer<Out>>>,
    /// Whether it's there
    there: AtomicBool,
    pub trip: Trip,
}

/// How long a note takes to come back as sound: asked for, then measured by whoever plays it.
#[derive(Default)]
pub struct Trip {
    asked: AtomicBool,
    /// Frames, plus one (0: not known yet).
    found: AtomicU64,
}

impl Trip {
    pub fn wanted(&self) -> bool {
        self.asked.swap(false, Relaxed)
    }
    pub fn tell(&self, frames: Option<u32>) {
        self.found.store(frames.map_or(u64::MAX, |f| f as u64 + 1), Relaxed);
    }
    pub fn ask(&self) {
        self.found.store(0, Relaxed);
        self.asked.store(true, Relaxed);
    }
    /// What was found, once: frames, or None in it if nothing came back.
    pub fn take(&self) -> Option<Option<u32>> {
        match self.found.swap(0, Relaxed) {
            0 => None,
            u64::MAX => Some(None),
            n => Some(Some((n - 1) as u32)),
        }
    }
}

pub type Sink = Box<dyn FnMut(&[u8]) -> bool + Send>;

/// Some MIDI, and when it goes.
type Sent = (Instant, Vec<u8>);

static PORTS: Mutex<Option<HashMap<String, Weak<Port>>>> = Mutex::new(None);
/// Ports that aren't: what's sent to them can be read (for tests).
static PRETEND: Mutex<Option<HashMap<String, mpsc::Sender<Sent>>>> = Mutex::new(None);

/// A port that's only pretend: what's sent to it, and when.
pub fn pretend(name: &str) -> mpsc::Receiver<Sent> {
    let (tx, rx) = mpsc::channel();
    PRETEND.lock().unwrap().get_or_insert_with(HashMap::new).insert(name.into(), tx);
    rx
}

/// The names of what there is to send to, but for what isn't gear.
pub fn ports() -> Vec<String> {
    // A port that plays back what's sent to it isn't.
    let mut v = every_port();
    v.retain(|n| !n.contains("Through") && !n.to_lowercase().contains("prismo"));
    v
}

/// Everything there is to send to.
pub fn every_port() -> Vec<String> {
    let mut v: Vec<String> = PRETEND.lock().unwrap().iter().flatten().map(|p| p.0.clone()).collect();
    static OUT: OnceLock<Mutex<Option<midir::MidiOutput>>> = OnceLock::new();
    let out = OUT.get_or_init(|| Mutex::new(midir::MidiOutput::new("prismo").ok())).lock().unwrap();
    if let Some(o) = &*out {
        v.extend(o.ports().into_iter().filter_map(|p| o.port_name(&p).ok()));
    }
    v.sort();
    v.dedup();
    v
}

pub fn connect(name: &str) -> Option<Sink> {
    // Those go by the sound card, not by here.
    if crate::volts::pair(name).is_some() {
        return Some(Box::new(|_| true));
    }
    if let Some(tx) = PRETEND.lock().unwrap().as_ref().and_then(|p| p.get(name)).cloned() {
        return Some(Box::new(move |m| tx.send((Instant::now(), m.to_vec())).is_ok()));
    }
    let out = midir::MidiOutput::new("prismo").ok()?;
    let port = out.ports().into_iter().find(|p| out.port_name(p).is_ok_and(|n| n == name))?;
    let mut c = out.connect(&port, "prismo-out").ok()?;
    Some(Box::new(move |m| c.send(m).is_ok()))
}

/// The port by a name, whether or not it's there: it's looked for till it is.
pub fn port(name: &str) -> Arc<Port> {
    let mut all = PORTS.lock().unwrap();
    let all = all.get_or_insert_with(HashMap::new);
    if let Some(p) = all.get(name).and_then(Weak::upgrade) {
        return p;
    }
    let (tx, rx) = mpsc::channel();
    let p =
        Arc::new(Port { name: name.into(), new: Mutex::new(tx), there: AtomicBool::new(false), trip: Trip::default() });
    all.insert(name.into(), Arc::downgrade(&p));
    let (weak, name) = (Arc::downgrade(&p), name.to_string());
    let _ = std::thread::Builder::new().name("gear".into()).spawn(move || post(&name, rx, weak));
    p
}

impl Port {
    pub fn there(&self) -> bool {
        self.there.load(Relaxed)
    }
}

/// A port's thread: each message at its time, till nobody uses it and all's been sent.
fn post(name: &str, new: mpsc::Receiver<Consumer<Out>>, port: Weak<Port>) {
    let mut sink = connect(name);
    let mut tried = Instant::now();
    let mut from: Vec<Consumer<Out>> = vec![];
    // By when, then in the order they came.
    let mut waiting: BTreeMap<(Instant, u64), Out> = BTreeMap::new();
    let mut n = 0u64;
    loop {
        let done = loop {
            match new.try_recv() {
                Ok(c) => from.push(c),
                Err(mpsc::TryRecvError::Empty) => break false,
                Err(mpsc::TryRecvError::Disconnected) => break true,
            }
        };
        for c in &mut from {
            while let Ok(m) = c.pop() {
                n += 1;
                waiting.insert((m.when, n), m);
            }
        }
        from.retain(|c| !(c.is_abandoned() && c.is_empty()));
        let now = Instant::now();
        while let Some(e) = waiting.first_entry().filter(|e| e.key().0 <= now) {
            let m = e.remove();
            if let Some(s) = &mut sink
                && !s(&m.bytes[..m.len as usize])
            {
                sink = None;
            }
        }
        if sink.is_none() && tried.elapsed() > Duration::from_secs(2) {
            tried = now;
            sink = connect(name);
        }
        if let Some(p) = port.upgrade() {
            p.there.store(sink.is_some(), Relaxed);
        }
        if done && from.is_empty() && waiting.is_empty() {
            return;
        }
        let next =
            waiting.first_key_value().map_or(Duration::from_millis(1), |(k, _)| k.0.saturating_duration_since(now));
        std::thread::sleep(next.min(Duration::from_millis(1)));
    }
}

// ---- keeping time

/// When each frame that's played is, by the clock on the wall. The sound card asks for a few at
/// a time and not quite regularly: this is steady, and never early.
#[derive(Default)]
pub(crate) struct Wall {
    start: Option<Instant>,
    pub frames: u64,
}

impl Wall {
    pub fn now(&mut self, rate: f64) -> Instant {
        let now = Instant::now();
        let gone = Duration::from_secs_f64(self.frames as f64 / rate);
        let start = match self.start {
            Some(s) => s,
            None => now - gone.min(Duration::from_secs(1)),
        };
        let t = start + gone;
        let start = if now > t {
            // Behind: it was asked for later than ever yet.
            start + (now - t)
        } else if t - now > Duration::from_millis(500) {
            // It stopped for a while.
            self.frames = 0;
            now
        } else {
            start - (t - now).mul_f64(0.0005)
        };
        self.start = Some(start);
        start + Duration::from_secs_f64(self.frames as f64 / rate)
    }
}

/// A way to a port, for the audio thread.
pub struct Line {
    port: Arc<Port>,
    tx: Producer<Out>,
    wall: Wall,
    rate: f64,
    /// When the frame it's at is.
    at: Instant,
}

impl Line {
    pub fn new(name: &str, rate: f64) -> Line {
        let port = port(name);
        let (tx, rx) = RingBuffer::new(4096);
        let _ = port.new.lock().unwrap().send(rx);
        Line { port, tx, wall: Wall::default(), rate, at: Instant::now() }
    }
    /// Frames are about to be played.
    fn step(&mut self, frames: usize) {
        self.at = self.wall.now(self.rate);
        self.wall.frames += frames as u64;
    }
    fn send(&mut self, after: f64, bytes: &[u8]) {
        let when = self.at + Duration::from_secs_f64(after.max(0.0));
        let mut b = [0; 3];
        b[..bytes.len()].copy_from_slice(bytes);
        let _ = self.tx.push(Out { when, bytes: b, len: bytes.len() as u8 });
    }
}

// ---- gear as an instrument

/// The knobs most gear knows, by the numbers they go by; the rest follow by number.
const KNOWN: &[(u8, &str, f32)] = &[
    (74, "Brightness", 64.0),
    (71, "Resonance", 0.0),
    (73, "Fade in", 0.0),
    (72, "Fade out", 32.0),
    (1, "Wobble", 0.0),
    (7, "Loudness", 100.0),
    (10, "Pan", 64.0),
    (91, "Reverb", 0.0),
    (93, "Chorus", 0.0),
];

/// Which number each of its controls goes by.
fn numbers() -> &'static [u8] {
    static N: OnceLock<Vec<u8>> = OnceLock::new();
    N.get_or_init(|| {
        let known: Vec<u8> = KNOWN.iter().map(|k| k.0).collect();
        // The pedal's played, not turned, and from 120 on they're orders.
        let rest = (0..120).filter(|n| !known.contains(n) && !matches!(n, 0 | 6 | 32 | 38 | 64 | 98..=101));
        known.iter().copied().chain(rest).collect()
    })
}

pub fn specs() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| {
        numbers()
            .iter()
            .map(|n| {
                let known = KNOWN.iter().find(|k| k.0 == *n);
                let label = known.map_or(format!("Knob {n}"), |k| k.1.into());
                let group = if known.is_some() { "Most gear has these" } else { "By number" };
                let def = known.map_or(0.0, |k| k.2);
                ParamSpec::new(&format!("cc{n}"), &label, "#", 0.0, 127.0, def).group(group)
            })
            .collect()
    })
}

pub fn main() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| specs()[..KNOWN.len()].iter().cloned().map(|p| p.group(crate::params::MAIN)).collect())
}

/// A synth or a drum machine outside the computer, played as an instrument is.
pub struct Gear {
    line: Line,
    /// A modular: it's sent voltages, not messages.
    volts: Option<Box<crate::volts::Volts>>,
    channel: u8,
    /// Seconds a message waits, so it's heard with everything else.
    wait: f64,
    /// Frames its sound takes to come back, if it does.
    pub late: usize,
    /// Frames everything else is held back by, which it waits for too.
    more: usize,
    back: bool,
    down: u128,
    knobs: Vec<u8>,
    bend: u16,
    /// A trip being timed: frames since its note went.
    trip: Option<usize>,
}

/// How loud what comes back has to be, to be it.
const HEARD: f32 = 0.02;

impl Gear {
    /// `back`: its sound comes back in, this many milliseconds after its note; otherwise it's
    /// heard by itself, and `ms` is how much longer to make it wait.
    pub fn new(port: &str, channel: u8, program: Option<u8>, back: bool, ms: f32, rate: f32) -> Gear {
        let mut g = Gear {
            line: Line::new(port, rate as f64),
            volts: crate::volts::pair(port)
                .map(|p| Box::new(crate::volts::Volts::new(Some(crate::effects::way_out(p)), rate))),
            channel: channel & 15,
            wait: if back { 0.0 } else { ms as f64 / 1000.0 },
            late: if back { (ms.max(0.0) / 1000.0 * rate) as usize } else { 0 },
            more: 0,
            back,
            down: 0,
            knobs: vec![255; numbers().len()],
            bend: 8192,
            trip: None,
        };
        g.behind(0);
        if let Some(p) = program {
            g.say(&[0xc0, p & 127]);
        }
        g
    }
    fn say(&mut self, m: &[u8]) {
        if self.volts.is_some() {
            return;
        }
        let mut b = [0; 3];
        b[..m.len()].copy_from_slice(m);
        b[0] |= self.channel;
        // One whose sound comes back is made up for after; one that's heard by itself waits.
        let speakers = SPEAKERS.load(Relaxed) as f64 / 1e6;
        let wait = if self.back { 0.0 } else { speakers + self.more as f64 / self.line.rate + self.wait };
        self.line.send(wait, &b[..m.len()]);
    }
    /// How late the whole song comes out of the player, in frames.
    pub fn behind(&mut self, frames: usize) {
        self.more = frames;
        // By the same sound card as the song, it waits for neither the speakers nor the clock.
        if let Some(v) = &mut self.volts {
            v.delay(if self.back { 0 } else { frames + (self.wait * self.line.rate) as usize });
        }
    }
    pub fn set(&mut self, i: usize, v: f32) {
        if let Some(x) = &mut self.volts {
            return x.set(i, v);
        }
        let v = v.round().clamp(0.0, 127.0) as u8;
        if let (Some(n), Some(had)) = (numbers().get(i), self.knobs.get_mut(i))
            && *had != v
        {
            *had = v;
            self.say(&[0xb0, *n, v]);
        }
    }
    pub fn control(&mut self, ctl: Ctl, v: f32) {
        match ctl {
            Ctl::Bend => self.pitch_bend(v * 2.0),
            Ctl::Pressure => self.say(&[0xd0, (v.clamp(0.0, 1.0) * 127.0) as u8]),
            Ctl::Cc(n) => self.say(&[0xb0, n & 127, (v.clamp(0.0, 1.0) * 127.0).round() as u8]),
        }
    }
    /// Nearly all gear bends two semitones, till it's told otherwise.
    pub fn pitch_bend(&mut self, semitones: f32) {
        if let Some(x) = &mut self.volts {
            return x.bend(semitones);
        }
        let v = (8192.0 + semitones / 2.0 * 8192.0).round().clamp(0.0, 16383.0) as u16;
        if v != self.bend {
            self.bend = v;
            self.say(&[0xe0, (v & 127) as u8, (v >> 7) as u8]);
        }
    }
    pub fn note_on(&mut self, key: u8, velocity: f32) {
        let k = key & 127;
        if self.down >> k & 1 == 1 {
            self.say(&[0x80, k, 0]);
        }
        self.down |= 1 << k;
        if let Some(x) = &mut self.volts {
            x.note_on(k, velocity);
        }
        self.say(&[0x90, k, (velocity * 127.0).round().clamp(1.0, 127.0) as u8]);
    }
    pub fn note_off(&mut self, key: u8) {
        let k = key & 127;
        if self.down >> k & 1 == 1 {
            self.down &= !(1 << k);
            if let Some(x) = &mut self.volts {
                x.note_off(k);
            }
            self.say(&[0x80, k, 0]);
        }
    }
    pub fn all_notes_off(&mut self) {
        for k in 0..128 {
            self.note_off(k);
        }
    }
    pub fn render(&mut self, frames: usize) {
        self.line.step(frames);
        let trip = &self.line.port.trip;
        if self.trip.is_none() && trip.asked.swap(false, Relaxed) {
            self.trip = Some(0);
            self.note_on(60, 0.9);
        }
        if let Some(x) = &mut self.volts {
            x.render(frames);
        }
    }
    /// Its sound, come back in: heard, and timed if that's been asked for. (It's called once a
    /// block, after its frames have been rendered.)
    pub fn back(&mut self, sound: impl Iterator<Item = (f32, f32)>) {
        let Some(gone) = &mut self.trip else { return };
        let from = *gone;
        let mut found = None;
        for (l, r) in sound {
            if found.is_none() && l.abs().max(r.abs()) > HEARD {
                found = Some(*gone);
            }
            *gone += 1;
        }
        let given_up = (*gone as f64) > self.line.rate;
        if found.is_some() || given_up {
            self.trip = None;
            self.note_off(60);
            // What was sounding as it was asked isn't it.
            let n = found.filter(|f| *f > 0 || from > 0).map_or(u64::MAX, |f| f as u64 + 1);
            self.line.port.trip.found.store(n, Relaxed);
        }
    }
}

impl Drop for Gear {
    fn drop(&mut self) {
        // Nothing's left sounding
        self.line.step(0);
        self.all_notes_off();
    }
}

// ---- the beat, for gear that keeps time

/// Sends the beat: twenty-four ticks to each, and when to start and stop.
pub struct Beat {
    line: Line,
    going: bool,
    /// Ticks sent while stopped keep the time without it going anywhere.
    idle: f64,
    more: usize,
}

pub const TICKS: f64 = 24.0;

impl Beat {
    pub fn new(port: &str, rate: f64) -> Beat {
        Beat { line: Line::new(port, rate), going: false, idle: 0.0, more: 0 }
    }
    pub fn behind(&mut self, frames: usize) {
        self.more = frames;
    }
    pub fn port(&self) -> &str {
        &self.line.port.name
    }
    /// A block of frames from beat `b0`, each `per_frame` beats.
    pub fn block(&mut self, playing: bool, b0: f64, per_frame: f64, frames: usize) {
        self.line.step(frames);
        let rate = self.line.rate;
        let wait = SPEAKERS.load(Relaxed) as f64 / 1e6 + self.more as f64 / rate;
        let b1 = b0 + per_frame * frames as f64;
        let after = |b: f64| wait + ((b - b0) / per_frame).max(0.0) / rate;
        if !playing {
            if self.going {
                self.going = false;
                self.line.send(wait, &[0xfc]);
                self.idle = 0.0;
            }
            // So its tempo can be seen, and it's ready.
            self.idle += per_frame * frames as f64 * TICKS;
            while self.idle >= 1.0 {
                self.idle -= 1.0;
                self.line.send(wait + (frames as f64 - self.idle / per_frame / TICKS).max(0.0) / rate, &[0xf8]);
            }
            return;
        }
        // From the first tick that's in it (a count-in isn't the song yet).
        let mut k = (b0 * TICKS - 1e-6).ceil().max(0.0);
        while k / TICKS < b1 - 1e-9 {
            let at = after(k / TICKS);
            if !self.going {
                // It can only start on a sixteenth.
                if k % 6.0 != 0.0 {
                    k += 1.0;
                    continue;
                }
                self.going = true;
                if k == 0.0 {
                    self.line.send(at, &[0xfa]);
                } else {
                    let place = (k / 6.0) as u32 & 0x3fff;
                    self.line.send(at, &[0xf2, (place & 127) as u8, (place >> 7) as u8]);
                    self.line.send(at, &[0xfb]);
                }
            }
            self.line.send(at, &[0xf8]);
            k += 1.0;
        }
    }
}

impl Drop for Beat {
    fn drop(&mut self) {
        if self.going {
            self.line.step(0);
            self.line.send(0.0, &[0xfc]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(rx: &mpsc::Receiver<(Instant, Vec<u8>)>, ms: u64) -> Vec<(Instant, Vec<u8>)> {
        std::thread::sleep(Duration::from_millis(ms));
        rx.try_iter().collect()
    }

    #[test]
    fn notes_go_at_their_moment() {
        let rx = pretend("test notes");
        let mut g = Gear::new("test notes", 2, Some(5), false, 20.0, 48000.0);
        let began = Instant::now();
        // Half a second of sound asked for a lump at a time, as a sound card does, a note
        // every 4800 frames (a tenth of a second).
        let mut at = 0;
        for lump in 0..24 {
            for _ in 0..4 {
                if at % 4608 == 0 {
                    g.note_on(60, 1.0);
                    g.note_off(60);
                }
                g.render(256);
                at += 256;
            }
            let due = began + Duration::from_secs_f64((lump + 1) as f64 * 1024.0 / 48000.0);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        }
        let got = all(&rx, 150);
        assert_eq!(got[0].1, [0xc2, 5]);
        let ons: Vec<Instant> = got.iter().filter(|m| m.1[0] == 0x92).map(|m| m.0).collect();
        assert_eq!(ons.len(), 6);
        assert!(got.iter().filter(|m| m.1 == [0x82, 60, 0]).count() == 6);
        for w in ons.windows(2).skip(1) {
            let ms = (w[1] - w[0]).as_secs_f64() * 1000.0;
            assert!((ms - 96.0).abs() < 8.0, "{ms} ms apart, not 96");
        }
    }

    #[test]
    fn nothing_is_left_sounding() {
        let rx = pretend("test off");
        let mut g = Gear::new("test off", 0, None, false, 0.0, 48000.0);
        g.note_on(50, 0.5);
        g.note_on(53, 0.5);
        g.set(0, 100.0);
        g.set(0, 100.0);
        g.pitch_bend(-2.0);
        drop(g);
        let got: Vec<Vec<u8>> = all(&rx, 60).into_iter().map(|m| m.1).collect();
        assert_eq!(
            got,
            [
                vec![0x90, 50, 64],
                vec![0x90, 53, 64],
                vec![0xb0, 74, 100],
                vec![0xe0, 0, 0],
                vec![0x80, 50, 0],
                vec![0x80, 53, 0]
            ]
        );
    }

    #[test]
    fn a_trip_is_timed() {
        let _rx = pretend("test trip");
        let mut g = Gear::new("test trip", 0, None, true, 0.0, 48000.0);
        port("test trip").trip.ask();
        // It comes back 700 frames later.
        let mut n = 0;
        for _ in 0..10 {
            g.render(256);
            g.back((n..n + 256).map(|i| if i >= 700 { (0.5, 0.5) } else { (0.001, 0.0) }));
            n += 256;
        }
        assert_eq!(port("test trip").trip.take(), Some(Some(700)));
        assert_eq!(port("test trip").trip.take(), None);
        // Or it doesn't
        port("test trip").trip.ask();
        for _ in 0..200 {
            g.render(256);
            g.back((0..256).map(|_| (0.0, 0.0)));
        }
        assert_eq!(port("test trip").trip.take(), Some(None));
    }

    #[test]
    fn the_beat_is_kept() {
        let rx = pretend("test beat");
        let mut b = Beat::new("test beat", 48000.0);
        // A beat is twenty-five blocks.
        let per = 480.0 / 60.0 / 48000.0;
        // Stopped: ticks, but no start.
        for _ in 0..25 {
            b.block(false, 0.0, per, 240);
        }
        // From the start for a beat, then stopped, then from bar 2.
        for i in 0..25 {
            b.block(true, i as f64 * 240.0 * per, per, 240);
        }
        b.block(false, 1.0, per, 240);
        for i in 0..5 {
            b.block(true, 4.0 + i as f64 * 240.0 * per, per, 240);
        }
        drop(b);
        // It's been handed all of it at once: wait for its end.
        let got: Vec<Vec<u8>> = all(&rx, 500).into_iter().map(|m| m.1).collect();
        let start = got.iter().position(|m| m[0] == 0xfa).unwrap();
        assert!((23..=25).contains(&start), "{start} ticks in the beat before it");
        let stop = got.iter().position(|m| m[0] == 0xfc).unwrap();
        assert_eq!(stop - start - 1, 24, "a beat's worth");
        let on = got.iter().position(|m| m[0] == 0xfb).unwrap();
        assert_eq!(got[on - 1], [0xf2, 16, 0], "sixteen sixteenths in");
        assert_eq!(got.last().unwrap(), &[0xfc]);
    }
}
