// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing a modular synth by voltage. A sound card that holds a steady voltage (one whose
//! outputs are "DC coupled") can say which note as a voltage, one volt an octave, and when it's
//! held as another. They go by a pair of the card's spare outputs: the left's the note, and the
//! right's whichever of a few things is wanted.

use std::sync::OnceLock;

use rtrb::Producer;

use crate::params::ParamSpec;

/// What they're called among gear, by pair.
pub const PORTS: [&str; 3] = ["Modular, outputs 3 and 4", "Modular, outputs 5 and 6", "Modular, outputs 7 and 8"];

/// Which pair a port of gear is, if it's one of these.
pub fn pair(port: &str) -> Option<usize> {
    PORTS.iter().position(|p| *p == port)
}

/// Those a sound card has the outputs for.
pub fn ports(channels: u16) -> impl Iterator<Item = &'static str> {
    PORTS.into_iter().take((channels.saturating_sub(2) / 2) as usize)
}

const RIGHT: [&str; 4] = ["Held", "Struck", "How hard", "Shape"];

pub fn specs() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| {
        vec![
            ParamSpec::new("right", "Right says", "", 0.0, 3.0, 0.0).choices(&RIGHT),
            ParamSpec::new("octave", "Octave", "", -4.0, 4.0, 0.0),
            ParamSpec::new("tune", "Tune", "cents", -100.0, 100.0, 0.0),
            ParamSpec::new("glide", "Glide", "ms", 0.0, 2000.0, 0.0),
            ParamSpec::new("attack", "Fade in", "ms", 0.0, 4000.0, 5.0),
            ParamSpec::new("release", "Fade out", "ms", 0.0, 8000.0, 200.0),
            ParamSpec::new("gate", "Held is", "V", 1.0, 12.0, 5.0),
            ParamSpec::new("full", "Card gives", "V", 1.0, 20.0, 10.0),
        ]
        .into_iter()
        .map(|p| p.group(crate::params::MAIN))
        .collect()
    })
}

/// One voice of voltages.
pub struct Volts {
    rate: f32,
    p: [f32; 8],
    to: Option<Producer<f32>>,
    /// The keys down, the last pressed last, and how hard each was.
    down: Vec<(u8, f32)>,
    bend: f32,
    note: f32,
    /// The note there now, in volts (none yet: the first doesn't glide).
    now: Option<f32>,
    hard: f32,
    /// Frames since it was struck.
    since: usize,
    shape: f32,
    /// What's held back, so it's heard with everything else.
    line: Vec<[f32; 2]>,
    at: usize,
    delay: usize,
}

/// How long a strike is, and the gap in what's held as one note takes over from another, in
/// seconds: enough for any module to see.
const STRIKE: f32 = 0.005;
const GAP: f32 = 0.001;

impl Volts {
    pub fn new(to: Option<Producer<f32>>, rate: f32) -> Volts {
        Volts {
            rate,
            p: std::array::from_fn(|i| specs()[i].def),
            to,
            down: Vec::with_capacity(128),
            bend: 0.0,
            note: 60.0,
            now: None,
            hard: 0.0,
            since: usize::MAX,
            shape: 0.0,
            line: vec![[0.0; 2]; (rate * 2.0) as usize],
            at: 0,
            delay: 0,
        }
    }
    pub fn set(&mut self, i: usize, v: f32) {
        if let Some(p) = self.p.get_mut(i) {
            *p = v;
        }
    }
    pub fn delay(&mut self, frames: usize) {
        self.delay = frames.min(self.line.len() - 1);
    }
    pub fn bend(&mut self, semitones: f32) {
        self.bend = semitones;
    }
    pub fn note_on(&mut self, key: u8, velocity: f32) {
        self.down.retain(|k| k.0 != key);
        if self.down.len() < self.down.capacity() {
            self.down.push((key, velocity));
        }
        (self.note, self.hard, self.since) = (key as f32, velocity, 0);
    }
    /// Let go of: the one pressed before it is played again, if it's still down.
    pub fn note_off(&mut self, key: u8) {
        self.down.retain(|k| k.0 != key);
        if let Some((k, _)) = self.down.last() {
            self.note = *k as f32;
        }
    }
    pub fn render(&mut self, frames: usize) {
        let [right, octave, tune, glide, attack, release, gate, full] = self.p;
        // Middle C is no volts.
        let want = (self.note + self.bend + tune / 100.0 - 60.0) / 12.0 + octave.round();
        let near = |ms: f32| if ms < 0.1 { 1.0 } else { 1.0 - (-1.0 / (ms / 1000.0 / 3.0 * self.rate)).exp() };
        let (glide, up, down) = (near(glide), near(attack), near(release));
        let held = !self.down.is_empty();
        let (strike, gap) = ((STRIKE * self.rate) as usize, (GAP * self.rate) as usize);
        for _ in 0..frames {
            let now = self.now.map_or(want, |n| n + (want - n) * glide);
            self.now = Some(now);
            let on = held && self.since >= gap;
            let (aim, by) = if held { (self.hard, up) } else { (0.0, down) };
            self.shape += (aim - self.shape) * by;
            let second = match right.round() as usize {
                0 => on as u8 as f32,
                1 => (self.since >= gap && self.since < gap + strike) as u8 as f32,
                2 => self.hard,
                _ => self.shape,
            } * gate;
            self.since = self.since.saturating_add(1);
            let len = self.line.len();
            self.line[self.at] = [now, second].map(|v| (v / full).clamp(-1.0, 1.0));
            let out = self.line[(self.at + len - self.delay) % len];
            self.at = (self.at + 1) % len;
            if let Some(to) = &mut self.to
                && to.slots() >= 2
            {
                let _ = to.push(out[0]);
                let _ = to.push(out[1]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_volts() {
        let (tx, mut rx) = rtrb::RingBuffer::new(1 << 16);
        let mut v = Volts::new(Some(tx), 48000.0);
        let mut run = |v: &mut Volts, n: usize| -> Vec<(f32, f32)> {
            v.render(n);
            // Ten volts at its loudest.
            (0..n).map(|_| (rx.pop().unwrap() * 10.0, rx.pop().unwrap() * 10.0)).collect()
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
        assert_eq!(run(&mut v, 10)[9], (0.0, 0.0));
        // An octave over middle C is a volt; a fifth more, seven twelfths; under it, less than none.
        v.note_on(72, 1.0);
        let x = run(&mut v, 480);
        near(x[0].0, 1.0);
        assert_eq!((x[10].1, x[470].1), (0.0, 5.0), "a gap, then it's held");
        v.note_on(79, 1.0);
        let x = run(&mut v, 480);
        near(x[0].0, 1.0 + 7.0 / 12.0);
        assert_eq!((x[10].1, x[470].1), (0.0, 5.0), "it's struck again");
        v.note_off(79);
        near(run(&mut v, 480)[0].0, 1.0);
        v.note_off(72);
        let x = run(&mut v, 10);
        assert_eq!(x[0].1, 0.0);
        near(x[0].0, 1.0);
        v.note_on(48, 0.5);
        near(run(&mut v, 10)[0].0, -1.0);
        // Bent, tuned, moved an octave.
        v.bend(2.0);
        v.set(1, 1.0);
        v.set(2, 50.0);
        near(run(&mut v, 10)[0].0, 2.5 / 12.0);
        // Gliding, it gets there.
        v.bend(0.0);
        v.set(2, 0.0);
        v.set(3, 100.0);
        v.note_on(60, 0.5);
        let x = run(&mut v, 9600);
        assert!(x[1000].0 > 0.2 && x[1000].0 < 0.99 && (x[9599].0 - 1.0).abs() < 0.01, "{} {}", x[1000].0, x[9599].0);
        // As it's struck: five thousandths of a second, however long it's held.
        v.set(0, 1.0);
        v.note_on(62, 1.0);
        assert_eq!(run(&mut v, 9600).iter().filter(|f| f.1 > 4.9).count(), 240);
        v.set(0, 2.0);
        v.note_on(62, 0.4);
        near(run(&mut v, 10)[9].1, 2.0);
        // Kept back, to be heard with the rest.
        v.set(0, 0.0);
        v.set(3, 0.0);
        v.note_off(62);
        v.note_off(60);
        v.note_off(48);
        v.delay(1000);
        run(&mut v, 4000);
        v.note_on(84, 1.0);
        let x = run(&mut v, 2000);
        let came = x.iter().position(|f| (f.0 - 3.0).abs() < 1e-3).unwrap();
        assert_eq!(came, 1000);
    }
}
