// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sound over the network, by Link Audio: what Prismo plays, for Live and anything else that has it
//! to take in, and what they play, for Prismo's tracks to record. Every piece of it says which beat
//! it belongs to, so however long it was on its way it can be put where it goes.

use crate::together::Link;
use rtrb::{Consumer, Producer, RingBuffer};
use std::ffi::{CString, c_char, c_void};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

type Got = extern "C" fn(*mut c_void, *const i16, usize, usize, u32, f64, f64);

unsafe extern "C" {
    fn prismo_link_audio(l: *mut c_void, on: bool);
    fn prismo_link_channels(l: *mut c_void, out: *mut u8, most: usize) -> usize;
    fn prismo_link_sink_new(l: *mut c_void, name: *const c_char, samples: usize) -> *mut c_void;
    fn prismo_link_sink_free(s: *mut c_void);
    fn prismo_link_sink_name(s: *mut c_void, name: *const c_char);
    fn prismo_link_send(
        l: *mut c_void,
        s: *mut c_void,
        x: *const f32,
        frames: usize,
        t: i64,
        quantum: f64,
        rate: u32,
    ) -> bool;
    fn prismo_link_source_new(
        l: *mut c_void,
        hex: *const c_char,
        to: *mut c_void,
        got: Got,
        done: extern "C" fn(*mut c_void),
    ) -> *mut c_void;
    fn prismo_link_source_free(s: *mut c_void);
}

/// How many of others' sounds are heard at once, at most.
pub const NETS: usize = 8;

/// A sound somebody on the network shares.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    id: String,
    pub what: String,
    pub who: String,
}

/// Whether sound is shared at all, either way.
pub fn on(link: &Link, on: bool) {
    unsafe { prismo_link_audio(link.0, on) }
}

/// What others share.
pub fn channels(link: &Link) -> Vec<Channel> {
    let mut b = vec![0u8; 16384];
    let mut n = unsafe { prismo_link_channels(link.0, b.as_mut_ptr(), b.len()) };
    if n > b.len() {
        b.resize(n * 2, 0);
        n = unsafe { prismo_link_channels(link.0, b.as_mut_ptr(), b.len()) }.min(b.len());
    }
    let all = String::from_utf8_lossy(&b[..n]);
    let mut v: Vec<Channel> = all
        .lines()
        .filter_map(|l| {
            let mut p = l.split('\u{1f}').map(String::from);
            Some(Channel { id: p.next().filter(|i| i.len() == 16)?, what: p.next()?, who: p.next()? })
        })
        .collect();
    v.sort_by(|a, b| (&a.who, &a.what, &a.id).cmp(&(&b.who, &b.what, &b.id)));
    v
}

fn plain(s: &str) -> CString {
    CString::new(s.replace('\0', " ")).unwrap_or_default()
}

/// A sound of Prismo's, for others to hear for as long as this is kept.
pub struct Sink {
    s: *mut c_void,
    link: Arc<Link>,
}
unsafe impl Send for Sink {}

/// What a beat's place is counted in: any will do, if both ends of it use the same.
const QUANTUM: f64 = 4.0;

impl Sink {
    pub fn new(link: &Arc<Link>, name: &str) -> Option<Sink> {
        let s = unsafe { prismo_link_sink_new(link.0, plain(name).as_ptr(), crate::instrument::MAX_BLOCK * 2) };
        (!s.is_null()).then(|| Sink { s, link: link.clone() })
    }
    /// Stereo frames, heard from `t` on. Whether anybody listens. (Audio thread.).
    pub fn send(&mut self, x: &[f32], t: Instant, rate: f64) -> bool {
        let t = self.link.when(t);
        unsafe { prismo_link_send(self.link.0, self.s, x.as_ptr(), x.len() / 2, t, QUANTUM, rate as u32) }
    }
    pub fn rename(&self, name: &str) {
        unsafe { prismo_link_sink_name(self.s, plain(name).as_ptr()) }
    }
}
impl Drop for Sink {
    fn drop(&mut self) {
        unsafe { prismo_link_sink_free(self.s) }
    }
}

/// Where what comes of a channel is put, on Link's thread.
struct Coming {
    to: Producer<[f32; 2]>,
    /// When the frame after the last is heard, by Link's clock, in microseconds; and its rate.
    end: Arc<AtomicU64>,
    rate: Arc<AtomicU64>,
}

impl Coming {
    fn got(&mut self, x: &[i16], channels: usize, rate: u32, from: f64, to: f64) {
        let each = 1e6 / rate as f64;
        let end = f64::from_bits(self.end.load(Relaxed));
        let was = f64::from_bits(self.rate.load(Relaxed));
        // Some that never came: as long a silence, so what follows is where it belongs.
        let gone = ((from - end) / each).round();
        if was == rate as f64 && gone > 1.0 && gone < rate as f64 {
            for _ in 0..gone as usize {
                let _ = self.to.push([0.0; 2]);
            }
        }
        for f in x.chunks_exact(channels) {
            let v = |i: usize| f[i.min(channels - 1)] as f32 / 32767.0;
            // Nobody's reading: they'll find their place again when they do.
            let _ = self.to.push([v(0), v(1)]);
        }
        self.rate.store((rate as f64).to_bits(), Relaxed);
        self.end.store(to.to_bits(), std::sync::atomic::Ordering::Release);
    }
}

extern "C" fn got(to: *mut c_void, x: *const i16, channels: usize, frames: usize, rate: u32, from: f64, end: f64) {
    if channels == 0 || rate == 0 {
        return;
    }
    // One at a time: Link sees to that.
    let c = unsafe { &mut *(to as *mut Coming) };
    c.got(unsafe { std::slice::from_raw_parts(x, channels * frames) }, channels, rate, from, end);
}
extern "C" fn done(to: *mut c_void) {
    drop(unsafe { Box::from_raw(to as *mut Coming) });
}

/// Frames either side of a moment that's between two of them.
const REACH: usize = 8;
/// How long it listens to how they come before it starts, and what it keeps in hand, in seconds.
const LISTEN: f64 = 0.4;
const SPARE: f64 = 0.012;

/// Somebody else's sound, turned to this sound card's time.
pub struct Reader {
    from: Consumer<[f32; 2]>,
    end: Arc<AtomicU64>,
    theirs: Arc<AtomicU64>,
    rate: f64,
    /// The last few frames, and how far past the middle of them it is.
    near: [[f32; 2]; REACH * 2],
    part: f64,
    /// How much later than it was meant it's heard, in seconds: long enough for it to have come.
    pub late: f64,
    going: bool,
    /// Seconds listened, and the latest anything's been.
    listened: f64,
    worst: f64,
}

impl Reader {
    fn new(rate: f64) -> (Coming, Reader) {
        let (to, from) = RingBuffer::new(96000 * 2);
        let (end, theirs) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let c = Coming { to, end: end.clone(), rate: theirs.clone() };
        let r = Reader {
            from,
            end,
            theirs,
            rate,
            near: [[0.0; 2]; REACH * 2],
            part: 0.0,
            late: 0.0,
            going: false,
            listened: 0.0,
            worst: f64::MIN,
        };
        (c, r)
    }
    fn step(&mut self) -> bool {
        let Ok(f) = self.from.pop() else { return false };
        self.near.copy_within(1.., 0);
        self.near[REACH * 2 - 1] = f;
        true
    }
    /// The frame it's at: a sum of those around it, as steep as there's room for.
    fn now(&self) -> [f32; 2] {
        let mut o = [0f32; 2];
        for (i, f) in self.near.iter().enumerate() {
            let x = i as f64 - (REACH - 1) as f64 - self.part;
            let w = if x.abs() < 1e-9 {
                1.0
            } else {
                let p = std::f64::consts::PI * x;
                p.sin() / p * (0.5 + 0.5 * (p / REACH as f64).cos())
            } as f32;
            o[0] += f[0] * w;
            o[1] += f[1] * w;
        }
        o
    }
    /// The next frames, into every `step`th pair of `out` from `at`. They're heard at `t`, in
    /// microseconds by Link's clock.
    pub fn read(&mut self, out: &mut [f32], step: usize, at: usize, t: f64) {
        let frames = out.len() / step;
        let end = f64::from_bits(self.end.load(std::sync::atomic::Ordering::Acquire));
        let theirs = f64::from_bits(self.theirs.load(Relaxed));
        let secs = frames as f64 / self.rate;
        if theirs == 0.0 {
            return;
        }
        // How far behind now the newest of it is.
        let behind = (t - end) / 1e6 + secs;
        if !self.going {
            if behind.abs() > 2.0 {
                // It's stopped coming, or not begun.
                (self.listened, self.worst) = (0.0, f64::MIN);
                while self.from.pop().is_ok() {}
                return;
            }
            self.listened += secs;
            self.worst = self.worst.max(behind);
            if self.listened < LISTEN {
                return;
            }
            // Never later than it need be; it's only ever put back, or it'd wander.
            self.late = self.late.max(self.worst + SPARE + REACH as f64 / theirs).max(0.0);
        }
        // The moment it's at, and the moment it should be.
        let there = |r: &Reader| end - (r.from.slots() as f64 + (REACH + 1) as f64 - r.part) / theirs * 1e6;
        let want = t - self.late * 1e6;
        let mut off = (want - there(self)) / 1e6;
        if !self.going || off.abs() > 0.005 {
            // To its place at once.
            while off > 0.0 && self.step() {
                off -= 1.0 / theirs;
            }
            off = (want - there(self)) / 1e6;
            self.going = off.abs() < 0.005;
            if !self.going {
                // Too early for it, or there's none that late.
                (self.listened, self.worst) = (LISTEN * 0.5, f64::MIN);
                if off > 0.0 && behind < 2.0 {
                    self.late += 0.01;
                }
                return;
            }
        }
        // A hair faster or slower than it says, to keep with the clock.
        let by = theirs / self.rate * (1.0 + (off * 2.0).clamp(-0.003, 0.003));
        for f in out.chunks_exact_mut(step) {
            [f[at], f[at + 1]] = self.now();
            self.part += by;
            while self.part >= 1.0 {
                if !self.step() {
                    // It hasn't come: wait a little longer for it from now on.
                    self.going = false;
                    self.near = [[0.0; 2]; REACH * 2];
                    self.part = 0.0;
                    self.late = (self.late + 0.01).min(1.0);
                    (self.listened, self.worst) = (LISTEN * 0.5, f64::MIN);
                    return;
                }
                self.part -= 1.0;
            }
        }
    }
}

/// Somebody's channel, listened to for as long as this is kept.
pub struct Source {
    s: *mut c_void,
    link: Arc<Link>,
    pub reader: Reader,
}
unsafe impl Send for Source {}

impl Source {
    pub fn new(link: &Arc<Link>, c: &Channel, rate: f64) -> Option<Source> {
        let (coming, reader) = Reader::new(rate);
        let to = Box::into_raw(Box::new(coming)) as *mut c_void;
        let s = unsafe { prismo_link_source_new(link.0, plain(&c.id).as_ptr(), to, got, done) };
        (!s.is_null()).then(|| Source { s, link: link.clone(), reader })
    }
    /// The next frames, which are heard at `t`. (Audio thread.).
    pub fn read(&mut self, out: &mut [f32], step: usize, at: usize, t: Instant) {
        let t = self.link.when(t) as f64;
        self.reader.read(out, step, at, t);
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        unsafe { prismo_link_source_free(self.s) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A tone played by another at one rate, coming in pieces and unevenly, heard at another.
    fn heard(theirs: u32, ours: f64, drop: Option<usize>) -> (Vec<f32>, Vec<f64>, f64) {
        let (mut c, mut r) = Reader::new(ours);
        let tone = |t: f64| (0.5 * (t * 440.0 * std::f64::consts::TAU).sin() * 32767.0) as i16;
        let (piece, block) = (290usize, 256usize);
        let (mut out, mut when) = (vec![], vec![]);
        let (mut sent, mut k) = (0usize, 0usize);
        let mut last = 0.0;
        for b in 0..(3.0 * ours) as usize / block {
            // It's asked for thirty milliseconds before it's heard; theirs is sent just as long
            // before, and is up to nine on its way.
            let now = b as f64 * block as f64 / ours;
            loop {
                let made = sent as f64 / theirs as f64 - 0.03;
                let came = made + 0.001 + 0.008 * ((k * 7919) % 97) as f64 / 97.0;
                if came.max(last) > now {
                    break;
                }
                last = came.max(last);
                if drop != Some(k) {
                    let t0 = sent as f64 / theirs as f64;
                    let x: Vec<i16> = (0..piece).flat_map(|i| [tone(t0 + i as f64 / theirs as f64); 2]).collect();
                    let us = |f: usize| 1e9 + f as f64 / theirs as f64 * 1e6;
                    c.got(&x, 2, theirs, us(sent), us(sent + piece));
                }
                (sent, k) = (sent + piece, k + 1);
            }
            let mut o = vec![0f32; block * 4];
            let t = now + 0.03;
            r.read(&mut o, 4, 2, 1e9 + t * 1e6);
            assert!(o.chunks(4).all(|f| f[0] == 0.0 && f[1] == 0.0));
            out.extend(o.chunks(4).map(|f| f[2]));
            when.extend((0..block).map(|i| t + i as f64 / ours));
        }
        (out, when, r.late)
    }

    #[test]
    fn others_sound_is_put_in_time() {
        for (theirs, ours) in [(48000, 48000.0), (44100, 48000.0), (48000, 44100.0)] {
            let (x, t, late) = heard(theirs, ours, None);
            assert!((0.005..0.05).contains(&late), "{late}");
            // It's the tone, as late as it says and no other way different.
            let from = ours as usize;
            let mut worst = 0f64;
            for (x, t) in x.iter().zip(&t).skip(from) {
                let want = 0.5 * ((t - late) * 440.0 * std::f64::consts::TAU).sin();
                worst = worst.max((*x as f64 - want).abs());
            }
            assert!(worst < 0.02, "{theirs} {ours}: {worst}");
        }
    }

    #[test]
    fn whats_lost_leaves_a_gap_and_no_more() {
        let (x, t, late) = heard(48000, 48000.0, Some(330));
        // The piece that never came.
        let gap = 330.0 * 290.0 / 48000.0 + late;
        let far = |t: f64| t < gap - 0.001 || t > gap + 290.0 / 48000.0 + 0.001;
        for (x, t) in x.iter().zip(&t).skip(48000).filter(|p| far(*p.1)) {
            let want = 0.5 * ((t - late) * 440.0 * std::f64::consts::TAU).sin();
            assert!((*x as f64 - want).abs() < 0.02, "{t}: {x} {want}");
        }
    }

    #[test]
    fn over_a_real_network() {
        let _turn = crate::together::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        // This computer's with itself, if it has one.
        let (Some(a), Some(b)) = (Link::join(120.0), Link::join(120.0)) else { return };
        let (a, b) = (Arc::new(a), Arc::new(b));
        on(&a, true);
        on(&b, true);
        let mut out = Sink::new(&a, "Drums").unwrap();
        let began = Instant::now();
        let there = loop {
            if let Some(c) = channels(&b).first() {
                break c.clone();
            }
            if began.elapsed() > Duration::from_secs(5) {
                eprintln!("no network to try it on");
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(there.what, "Drums");
        assert!(there.who.starts_with("Prismo"));
        let mut hear = Source::new(&b, &there, 48000.0).unwrap();
        // A click every quarter of a second by the clock on the wall.
        let start = Instant::now();
        let each = Duration::from_secs_f64(256.0 / 48000.0);
        let mut got = vec![];
        let mut sent = false;
        // It's asked for every five seconds: asked before the two know each other, it's the second
        // time that counts.
        let mut heard = None;
        for k in 0..2000u32 {
            if heard.is_some_and(|h| k > h + 700) {
                break;
            }
            let t = start + each * k;
            std::thread::sleep(t.saturating_duration_since(Instant::now()));
            let ahead = t + Duration::from_millis(20);
            let mut x = [0f32; 512];
            for i in 0..256 {
                if (k as usize * 256 + i) % 12000 < 4 {
                    (x[i * 2], x[i * 2 + 1]) = (0.8, -0.4);
                }
            }
            sent |= out.send(&x, ahead, 48000.0);
            let mut y = [0f32; 512];
            hear.read(&mut y, 2, 0, ahead);
            got.extend(y.chunks(2).map(|f| (f[0], f[1])));
            if heard.is_none() && y.iter().any(|v| *v != 0.0) {
                heard = Some(k);
            }
        }
        assert!(sent, "somebody was listening");
        let late = (hear.reader.late * 48000.0) as usize;
        let clicks: Vec<usize> = (1..got.len()).filter(|i| got[*i].0 > 0.4 && got[*i - 1].0 <= 0.4).collect();
        assert!(clicks.len() >= 8, "{clicks:?}, {late} late");
        for c in &clicks[clicks.len() - 6..] {
            let off = (c - late) % 12000;
            assert!(off.min(12000 - off) < 48, "{off} frames out, {late} late");
            assert!(got[c + 1].1 < -0.2, "left's left and right's right");
        }
    }
}
