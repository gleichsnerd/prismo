// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's tape: a loop that's recorded onto a layer at a time, and played back at any
//! speed, forwards or backwards. It behaves as tape does: what's recorded at half speed is
//! twice as high at full speed, and changing speed takes it a moment. A layer is written by
//! the audio thread while the window draws it, so its samples are atomics.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

/// The most layers a tape has.
pub const LAYERS: usize = 6;

/// A stretch of stereo sound being recorded, or that has been.
pub struct Layer {
    data: Box<[AtomicU32]>,
    /// Frames recorded so far.
    filled: AtomicUsize,
}

impl std::fmt::Debug for Layer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Layer({} of {})", self.filled(), self.frames())
    }
}

impl Layer {
    pub fn new(frames: usize) -> Arc<Layer> {
        Arc::new(Layer { data: (0..frames * 2).map(|_| AtomicU32::new(0)).collect(), filled: AtomicUsize::new(0) })
    }
    pub fn frames(&self) -> usize {
        self.data.len() / 2
    }
    pub fn filled(&self) -> usize {
        self.filled.load(Relaxed)
    }
    fn get(&self, i: usize) -> f32 {
        f32::from_bits(self.data[i].load(Relaxed))
    }
    fn add(&self, frame: usize, v: [f32; 2]) {
        for (c, v) in v.into_iter().enumerate() {
            // One thread writes
            let x = &self.data[frame * 2 + c];
            x.store((f32::from_bits(x.load(Relaxed)) + v).to_bits(), Relaxed);
        }
    }
    /// Take what comes in, from where it's got to. False once it's full.
    pub fn take(&self, input: &[f32]) -> bool {
        let at = self.filled();
        let n = (input.len() / 2).min(self.frames() - at);
        for i in 0..n {
            self.add(at + i, [input[i * 2], input[i * 2 + 1]]);
        }
        self.filled.store(at + n, Relaxed);
        at + n < self.frames()
    }
    /// What's been recorded.
    pub fn sound(&self) -> Vec<f32> {
        (0..self.filled().min(self.frames()) * 2).map(|i| self.get(i)).collect()
    }
    /// How loud it's been in the last `n` short whiles, for watching it come in.
    pub fn sound_so_far(&self, n: usize) -> Vec<f32> {
        let step = 1024;
        let whole = self.filled() / step;
        (whole.saturating_sub(n)..whole)
            .map(|k| (k * step..(k + 1) * step).step_by(16).fold(0f32, |m, i| m.max(self.get(i * 2).abs())))
            .collect()
    }
    /// How loud it is in each of `n` equal parts.
    pub fn outline(&self, n: usize) -> Vec<f32> {
        let step = (self.frames() / n.max(1)).max(1);
        // A look every few frames is plenty to draw.
        let look = (step / 24).max(1);
        (0..n)
            .map(|k| {
                let end = ((k + 1) * step).min(self.frames());
                (k * step..end)
                    .step_by(look)
                    .fold(0f32, |m, i| m.max(self.get(i * 2).abs().max(self.get(i * 2 + 1).abs())))
            })
            .collect()
    }
}

/// What a tape's asked to do. The window makes a new one for every change.
#[derive(Clone, Debug)]
pub struct Tape {
    pub layers: [Option<Arc<Layer>>; LAYERS],
    /// Ones that are heard.
    pub on: [bool; LAYERS],
    pub frames: usize,
    /// 1 as recorded, negative for backwards, 0 stopped.
    pub speed: f32,
    /// 0 .. 1 each.
    pub wobble: f32,
    pub warmth: f32,
    pub loudness: f32,
    /// The layer being recorded onto, if one is.
    pub onto: Option<usize>,
    /// From the microphone, or from this track.
    pub mic: bool,
    pub track: u64,
    /// Where it's got to (frames, as bits), for drawing.
    pub at: Arc<AtomicU64>,
}

impl Tape {
    pub fn new(frames: usize) -> Tape {
        Tape {
            layers: Default::default(),
            on: [true; LAYERS],
            frames: frames.max(1),
            speed: 1.0,
            wobble: 0.0,
            warmth: 0.0,
            loudness: 0.8,
            onto: None,
            mic: false,
            track: 0,
            at: Arc::default(),
        }
    }
    pub fn position(&self) -> f64 {
        f64::from_bits(self.at.load(Relaxed))
    }
    pub fn empty(&self) -> bool {
        self.layers.iter().all(|l| l.is_none())
    }
    /// Once round, as it's heard now, at its loudest whatever Loudness is.
    pub fn mixed(&self, rate: f64) -> Vec<f32> {
        let mut t = self.clone();
        t.onto = None;
        t.loudness = 1.0;
        t.at = Arc::default();
        if t.speed.abs() < 0.01 {
            t.speed = 1.0;
        }
        let frames = (t.frames as f64 / t.speed.abs() as f64).round() as usize;
        let mut d = Deck::new(rate);
        d.speed = t.speed;
        d.at = if t.speed < 0.0 { t.frames as f64 - 1.0 } else { 0.0 };
        let mut out = vec![0f32; frames * 2];
        d.play(&t, &[], &mut out);
        out
    }
}

/// How long a layer's end takes to give way to its start, in seconds, so it goes round
/// without a click.
const SEAM: f64 = 0.006;

/// The machine itself, in the audio thread.
pub struct Deck {
    rate: f64,
    pub at: f64,
    speed: f32,
    /// How much of the layer being recorded has been (frames), once it's begun.
    done: Option<f64>,
    onto: Option<usize>,
    sway: f32,
    low: [f32; 2],
}

/// Louder than this starts the first layer.
const STARTS: f32 = 0.004;

impl Deck {
    pub fn new(rate: f64) -> Deck {
        Deck { rate, at: 0.0, speed: 0.0, done: None, onto: None, sway: 0.0, low: [0.0; 2] }
    }

    /// Play what's on it over `out`, and record `input` (as long as `out`, or nothing) if it's
    /// to. True on the block the first layer begins in.
    pub fn play(&mut self, t: &Tape, input: &[f32], out: &mut [f32]) -> bool {
        let n = t.frames as f64;
        let seam = (SEAM * self.rate).min(n / 4.0);
        if self.onto != t.onto {
            self.onto = t.onto;
            self.done = None;
        }
        let writing = t.onto.and_then(|i| t.layers[i].as_deref());
        // The first layer waits for something to record, and its start is the tape's.
        let mut began = false;
        let first = t.layers.iter().flatten().count() == 1;
        if writing.is_some_and(|l| l.filled() == 0) && self.done.is_none() {
            if first && !input.iter().any(|x| x.abs() > STARTS) {
                return false;
            }
            self.done = Some(0.0);
            if first {
                self.speed = t.speed;
                self.at = if t.speed < 0.0 { n - 1.0 } else { 0.0 };
                began = true;
            }
        }
        let slew = 1.0 - (-1.0 / (0.07 * self.rate as f32)).exp();
        let cut = 18000.0 * (1200f32 / 18000.0).powf(t.warmth);
        let soft = 1.0 - (-std::f32::consts::TAU * cut / self.rate as f32).exp();
        let drive = 1.0 + 2.5 * t.warmth;
        for (i, o) in out.chunks_exact_mut(2).enumerate() {
            self.speed += (t.speed - self.speed) * slew;
            self.sway = (self.sway + 1.0 / self.rate as f32) % 1000.0;
            let sway = (self.sway * 5.3).sin() * 0.6 + (self.sway * 13.7).sin() * 0.4;
            let v = (self.speed * (1.0 + t.wobble * t.wobble * 0.05 * sway)) as f64;
            // What's under the head.
            let (a, f) = (self.at as usize % t.frames, self.at.fract() as f32);
            let b = (a + 1) % t.frames;
            let mut x = [0f32; 2];
            for (k, l) in t.layers.iter().enumerate() {
                let Some(l) = l.as_deref().filter(|_| t.on[k]) else { continue };
                for (c, x) in x.iter_mut().enumerate() {
                    *x += l.get(a * 2 + c) * (1.0 - f) + l.get(b * 2 + c) * f;
                }
            }
            // A stopped tape is silent, and a slowing one goes quiet at the last.
            let moving = (self.speed.abs() * 12.0).min(1.0);
            for c in 0..2 {
                self.low[c] += (x[c] - self.low[c]) * soft;
                let y = if t.warmth > 0.0 { (self.low[c] * drive).tanh() / drive.sqrt() } else { x[c] };
                o[c] += y * t.loudness * moving;
            }
            // What comes in, laid along the tape that passes.
            if let (Some(l), Some(done)) = (writing, self.done)
                && done < n + seam
                && let Some(s) = input.get(i * 2..i * 2 + 2)
            {
                let g = (done / seam).min((n + seam - done) / seam).clamp(0.0, 1.0) as f32;
                let (from, to) = if v >= 0.0 { (self.at, self.at + v) } else { (self.at + v, self.at) };
                let mut c = from.floor();
                while c < to {
                    let share = ((c + 1.0).min(to) - c.max(from)) as f32 * g;
                    l.add(c.rem_euclid(n) as usize % t.frames, [s[0] * share, s[1] * share]);
                    c += 1.0;
                }
                let now = done + v.abs();
                self.done = Some(now);
                l.filled.store((now.min(n) as usize).max(1), Relaxed);
            }
            self.at = (self.at + v).rem_euclid(n);
        }
        t.at.store(self.at.to_bits(), Relaxed);
        began
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48000.0;

    fn tone(hz: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let x = (i as f64 / RATE * hz * std::f64::consts::TAU).cos() as f32 * 0.5;
                [x, x]
            })
            .collect()
    }

    fn hz(x: &[f32]) -> f32 {
        let mono: Vec<f32> = x.chunks_exact(2).take(4096).map(|f| f[0]).collect();
        crate::ui::yin(&mono, RATE as f32).unwrap()
    }

    fn record(t: &mut Tape, d: &mut Deck, slot: usize, sound: &[f32]) {
        t.layers[slot] = Some(Layer::new(t.frames));
        t.onto = Some(slot);
        for c in sound.chunks(512) {
            let mut out = vec![0f32; c.len()];
            d.play(t, c, &mut out);
        }
        t.onto = None;
    }

    #[test]
    fn a_layer_goes_round_without_a_click() {
        // A whole number of turns of the wave go by, so the seam should be invisible.
        let mut t = Tape::new(24000);
        let mut d = Deck::new(RATE);
        t.loudness = 1.0;
        let mut sound = vec![0f32; 2048];
        sound.extend(tone(240.0, 40000));
        record(&mut t, &mut d, 0, &sound);
        assert_eq!(t.layers[0].as_ref().unwrap().filled(), 24000);
        let once = t.mixed(RATE);
        assert_eq!(once.len(), 48000);
        let steepest =
            once.chunks_exact(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0f32, f32::max);
        assert!(steepest < 0.025, "{steepest}");
        assert!((once[0] - once[once.len() - 2]).abs() < 0.03, "and from its end to its start");
        assert!(once.chunks(4800).all(|c| c.iter().any(|x| x.abs() > 0.45)));
    }

    #[test]
    fn speed_is_pitch_when_played_and_when_recorded() {
        let mut t = Tape::new(24000);
        let mut d = Deck::new(RATE);
        record(&mut t, &mut d, 0, &tone(220.0, 26000));
        for (speed, want) in [(1.0, 220.0), (0.5, 110.0), (2.0, 440.0), (-1.0, 220.0), (-0.5, 110.0)] {
            t.speed = speed;
            let got = hz(&t.mixed(RATE)[2000..]);
            assert!((got - want).abs() < want * 0.01, "{speed}: {got}");
        }
        // Recorded with the tape at half speed, it's twice as high at full speed.
        let mut t = Tape::new(24000);
        let mut d = Deck::new(RATE);
        t.speed = 0.5;
        record(&mut t, &mut d, 0, &tone(220.0, 52000));
        t.speed = 1.0;
        let x = t.mixed(RATE);
        assert!((hz(&x[2000..]) - 440.0).abs() < 5.0);
        let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!((0.4..0.6).contains(&peak), "as loud as it was: {peak}");
    }

    #[test]
    fn layers_add_up_and_come_off() {
        let mut t = Tape::new(12000);
        let mut d = Deck::new(RATE);
        t.loudness = 1.0;
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        record(&mut t, &mut d, 0, &tone(200.0, 13000));
        let one = rms(&t.mixed(RATE));
        record(&mut t, &mut d, 1, &tone(300.0, 13000));
        let two = rms(&t.mixed(RATE));
        assert!((two / one - 2f32.sqrt()).abs() < 0.05, "{one} {two}");
        t.on[1] = false;
        assert!((rms(&t.mixed(RATE)) - one).abs() < 1e-4);
    }

    #[test]
    fn the_first_layer_waits_for_a_sound() {
        let mut t = Tape::new(4800);
        let mut d = Deck::new(RATE);
        t.layers[0] = Some(Layer::new(4800));
        t.onto = Some(0);
        let mut out = vec![0f32; 1024];
        assert!(!d.play(&t, &[0.0; 1024], &mut out));
        assert_eq!(t.layers[0].as_ref().unwrap().filled(), 0);
        assert!(d.play(&t, &tone(300.0, 512), &mut out));
        assert!(t.layers[0].as_ref().unwrap().filled() > 500);
    }

    #[test]
    fn a_take_stops_when_its_full() {
        let l = Layer::new(1000);
        assert!(l.take(&tone(100.0, 600)));
        assert!(!l.take(&tone(100.0, 600)));
        assert_eq!((l.filled(), l.sound().len()), (1000, 2000));
    }
}
