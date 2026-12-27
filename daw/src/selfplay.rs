// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's Player: toys that play by themselves: dots on a grid, planets that ring as
//! they come round, balls that ring as they bounce, rain, pendulums, and a frog on its lily pads. Each says what it plays between any
//! two beats, always the same for the same beats: so the audio thread, the picture and a clip
//! made from it all agree, and nothing has to be remembered.

use crate::studio::Dial;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toy {
    Dots,
    Planets,
    Balls,
    Rain,
    Pendulums,
    Frog,
}

pub const TOYS: [(&str, Toy); 6] = [
    ("Dots", Toy::Dots),
    ("Orbits", Toy::Planets),
    ("Bounce", Toy::Balls),
    ("Rain", Toy::Rain),
    ("Pendulums", Toy::Pendulums),
    ("Wander", Toy::Frog),
];

/// Notes that go together: a mood, and its steps up from the lowest.
pub const MOODS: [(&str, &[u8]); 4] = [
    ("Happy", &[0, 2, 4, 7, 9]),
    ("Sad", &[0, 3, 5, 7, 10]),
    ("Dreamy", &[0, 2, 4, 6, 9, 11]),
    ("Spooky", &[0, 1, 5, 7, 8]),
];

/// Rows on the grid, and as many notes for any toy to play.
pub const ROWS: usize = 8;
pub const STEPS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player {
    pub toy: Toy,
    /// Each toy's four dials, 0 .. 1.
    pub dials: [[f32; 4]; 6],
    /// The grid: a column a step, a bit a row (the lowest first).
    pub dots: [u8; STEPS],
    pub mood: usize,
    /// What the rows play, from the lowest.
    pub keys: [u8; ROWS],
}

impl Default for Player {
    fn default() -> Self {
        let mut p = Player {
            toy: Toy::Dots,
            dials: [
                [0.5, 0.4, 0.0, 0.0],
                [0.4, 0.5, 0.3, 0.3],
                [0.4, 0.5, 0.7, 0.3],
                [0.4, 0.6, 0.7, 0.0],
                [0.8, 0.4, 0.5, 0.0],
                [0.4, 0.5, 0.2, 0.5],
            ],
            dots: [0; STEPS],
            mood: 0,
            keys: [0; ROWS],
        };
        // Something to hear, and to change.
        for (step, row) in [(0, 0), (2, 2), (3, 4), (5, 3), (6, 5), (0, 4)] {
            p.dots[step] |= 1 << row;
        }
        p.tune(57);
        p
    }
}

/// Notes a beat, for the grid.
const PACES: [f64; 6] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0];
/// Beats before the balls are dropped again.
const DROP: f64 = 4.0;

/// The same number for the same place, 0 .. 1.
fn chance(a: i64, b: usize) -> f32 {
    let mut x = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (b as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

impl Player {
    /// Its rows to the mood, up from a key.
    pub fn tune(&mut self, lowest: u8) {
        let steps = MOODS[self.mood % MOODS.len()].1;
        self.keys = std::array::from_fn(|i| {
            (lowest as usize + i / steps.len() * 12 + steps[i % steps.len()] as usize).min(127) as u8
        });
    }

    fn which(&self) -> usize {
        TOYS.iter().position(|t| t.1 == self.toy).unwrap_or(0)
    }
    pub fn at(&self) -> [f32; 4] {
        self.dials[self.which()]
    }
    pub fn turn(&mut self, i: usize, x: f32) {
        self.dials[self.which()][i % 4] = x.clamp(0.0, 1.0);
    }

    /// Steps before the grid goes round.
    pub fn steps(&self) -> usize {
        2 + (self.dials[0][0] * 14.0).round() as usize
    }
    fn pace(&self) -> f64 {
        PACES[(self.dials[0][1] * 5.0).round() as usize % 6]
    }
    /// How many planets, or balls.
    pub fn count(&self) -> usize {
        1 + (self.at()[0] * 5.0).round() as usize
    }
    /// Beats a planet takes to come round.
    pub fn year(&self, k: usize) -> f64 {
        let d = self.dials[1];
        let base = 8.0 * 0.0625f64.powf(d[1] as f64);
        // To an eighth of a beat: they drift apart, and meet again.
        ((base * (1.0 + k as f64 * d[2] as f64) * 8.0).round() / 8.0).max(0.25)
    }
    fn row(&self, k: usize, reach: f32) -> usize {
        (k as f32 * (1.0 + reach * 3.0)).round() as usize % ROWS
    }
    /// What planet or ball `k` plays (a ball climbs as it bounces).
    pub fn plays(&self, k: usize) -> u8 {
        self.keys[self.row(k, self.at()[3])]
    }
    fn fall(&self) -> f64 {
        0.2 + 1.3 * self.dials[2][1] as f64
    }
    fn spring(&self) -> f64 {
        0.35 + 0.57 * self.dials[2][2] as f64
    }
    /// When ball `k` is dropped, in each time round.
    fn drop(&self, k: usize) -> f64 {
        k as f64 * DROP / self.count() as f64
    }

    fn pace_of(x: f32) -> f64 {
        PACES[(x * 5.0).round() as usize % 6]
    }
    /// Steps before chance repeats itself (None: it never does), from a Memory dial.
    fn memory(x: f32) -> Option<i64> {
        [None, Some(32), Some(16), Some(8), Some(4)][(x * 4.0).round() as usize % 5]
    }
    fn remembered(&self, x: f32) -> String {
        Self::memory(x).map_or("Never repeats".into(), |n| format!("{n} steps"))
    }

    /// Beats a pendulum takes to swing there and back.
    pub fn swing(&self, k: usize) -> f64 {
        let d = self.dials[4];
        let round = 24.0 * 0.125f64.powf(d[1] as f64);
        // They set off together, fall out of step, and come back into it.
        round / (4.0 + k as f64 * ((d[2] * 4.0).round() / 4.0) as f64)
    }

    /// Beats between the frog's hops.
    pub fn hop(&self) -> f64 {
        1.0 / Self::pace_of(self.dials[5][0])
    }
    /// The lily pad the frog's on after hop `n`.
    pub fn pad(&self, n: i64) -> usize {
        let [_, daring, _, memory] = self.dials[5];
        let n = Self::memory(memory).map_or(n, |m| n.rem_euclid(m));
        // A timid one takes a while to get anywhere.
        let slow = 1 + ((1.0 - daring) * 5.0).round() as i64;
        let (a, b) = (chance(n.div_euclid(slow), 90), chance(n.div_euclid(slow) + 1, 90));
        let x = a + (b - a) * n.rem_euclid(slow) as f32 / slow as f32;
        ((x * ROWS as f32) as usize).min(ROWS - 1)
    }

    /// How long since ball `k` was dropped, in beats.
    pub fn falling(&self, k: usize, beat: f64) -> f64 {
        (beat - self.drop(k)).rem_euclid(DROP)
    }

    /// How high ball `k` is at a beat (0 the floor, 1 where it's dropped from), and how many
    /// times it's bounced.
    pub fn height(&self, k: usize, beat: f64) -> (f32, usize) {
        let (fall, spring) = (self.fall(), self.spring());
        let mut t = (beat - self.drop(k)).rem_euclid(DROP);
        if t < fall {
            return (1.0 - ((t / fall) * (t / fall)) as f32, 0);
        }
        t -= fall;
        let (mut up, mut n) = (fall * spring, 1);
        while up > 0.03 && n < 40 {
            if t < 2.0 * up {
                let x = t / up - 1.0;
                return ((up / fall).powi(2) as f32 * (1.0 - (x * x) as f32), n);
            }
            t -= 2.0 * up;
            up *= spring;
            n += 1;
        }
        (0.0, n)
    }

    /// What starts from one beat up to another: key, beat, length and velocity.
    pub fn each(&self, from: f64, to: f64, mut play: impl FnMut(u8, f64, f64, f32)) {
        let mut give = |key: u8, start: f64, len: f64, vel: f32| {
            if start >= from && start < to {
                play(key, start, len, vel);
            }
        };
        match self.toy {
            Toy::Dots => {
                let [_, _, skips, swing] = self.dials[0];
                let step = 1.0 / self.pace();
                let first = (from / step).floor() as i64 - 1;
                for n in first.max(0)..=(to / step).ceil() as i64 {
                    let late = if n % 2 == 1 { swing as f64 * step * 0.45 } else { 0.0 };
                    let col = self.dots[n as usize % self.steps()];
                    for r in (0..ROWS).filter(|r| col >> r & 1 == 1) {
                        // Never quite all of them.
                        if chance(n, r) >= skips * 0.85 {
                            give(self.keys[r], n as f64 * step + late, step * 0.85, if n % 4 == 0 { 0.9 } else { 0.7 });
                        }
                    }
                }
            }
            Toy::Planets => {
                for k in 0..self.count() {
                    let year = self.year(k);
                    for n in (from / year).floor() as i64..=(to / year).ceil() as i64 {
                        give(self.plays(k), n as f64 * year, (year * 0.6).min(1.0), 0.8);
                    }
                }
            }
            Toy::Balls => {
                let (fall, spring) = (self.fall(), self.spring());
                for k in 0..self.count() {
                    for round in (from / DROP).floor() as i64 - 1..=(to / DROP).ceil() as i64 {
                        let dropped = round as f64 * DROP + self.drop(k);
                        let (mut at, mut up, mut n) = (fall, fall * spring, 0usize);
                        while up > 0.03 && at < DROP && n < 40 {
                            let row = (self.row(k, self.dials[2][3]) + n) % ROWS;
                            let vel = (0.95 * (up / (fall * spring)) as f32).max(0.2);
                            if dropped + at >= 0.0 {
                                give(self.keys[row], dropped + at, (up * 1.6).clamp(0.05, 0.5), vel);
                            }
                            at += 2.0 * up;
                            up *= spring;
                            n += 1;
                        }
                    }
                }
            }
            Toy::Rain => {
                let [much, pace, reach, memory] = self.dials[3];
                let step = 1.0 / Self::pace_of(pace);
                let rows = 2 + (reach * 6.0).round() as usize;
                let often = (0.25 + much * 1.6) / rows as f32;
                for n in ((from / step).floor() as i64).max(0)..=(to / step).ceil() as i64 {
                    let which = Self::memory(memory).map_or(n, |m| n % m);
                    for r in (0..rows).filter(|r| chance(which, r + 20) < often) {
                        give(self.keys[r], n as f64 * step, step.max(0.4), 0.45 + 0.45 * chance(which, r + 40));
                    }
                }
            }
            Toy::Pendulums => {
                for k in 0..self.count() {
                    // Each time it passes the middle.
                    let half = self.swing(k) / 2.0;
                    for n in (from / half - 0.5).floor() as i64..=(to / half).ceil() as i64 {
                        if n >= 0 {
                            give(self.plays(k), (n as f64 + 0.5) * half, (half * 0.7).min(0.6), 0.75);
                        }
                    }
                }
            }
            Toy::Frog => {
                let [_, _, rests, memory] = self.dials[5];
                let step = self.hop();
                for n in ((from / step).floor() as i64).max(0)..=(to / step).ceil() as i64 {
                    let which = Self::memory(memory).map_or(n, |m| n % m);
                    if chance(which, 91) >= rests * 0.8 {
                        give(self.keys[self.pad(n)], n as f64 * step, step * 0.8, 0.6 + 0.3 * chance(which, 92));
                    }
                }
            }
        }
    }

    pub fn dials(&self) -> [Dial; 4] {
        let d = self.at();
        let say = |i: usize, name, says: String, about| Dial { name, at: d[i], says, about };
        let share = |x: f32| if x < 0.005 { "Off".to_string() } else { format!("{:.0}%", x * 100.0) };
        let many =
            |what: &str| if self.count() == 1 { format!("1 {what}") } else { format!("{} {what}s", self.count()) };
        match self.toy {
            Toy::Dots => [
                say(0, "Steps", format!("{} steps", self.steps()), "How many before it goes round. Odd numbers wander"),
                say(1, "Speed", format!("{:.0} a beat", self.pace()), "How fast it goes along"),
                say(2, "Skips", share(d[2]), "Leaves some out, different ones each time"),
                say(3, "Swing", share(d[3]), "Every other one comes late"),
            ],
            Toy::Planets => [
                say(0, "Points", many("point"), "How many go round"),
                say(1, "Speed", format!("{:.1} beats", self.year(0)), "How long the nearest takes to come round"),
                say(2, "Drift", share(d[2]), "How much longer each takes than the one inside it"),
                say(3, "Reach", share(d[3]), "How far apart their notes are"),
            ],
            Toy::Balls => [
                say(0, "Points", many("point"), "How many are dropped"),
                say(1, "Height", format!("{:.0}%", 20.0 + d[1] * 80.0), "How far they fall"),
                say(2, "Bounce", format!("{:.0}%", self.spring() * 100.0), "How much of its height each keeps"),
                say(3, "Reach", share(d[3]), "How far apart their notes are"),
            ],
            Toy::Rain => [
                say(0, "How hard", format!("{:.0}%", d[0] * 100.0), "A drizzle, or a downpour"),
                say(1, "Speed", format!("{:.0} a beat", Self::pace_of(d[1])), "How fast drops can fall"),
                say(2, "Reach", format!("{} notes", 2 + (d[2] * 6.0).round() as usize), "How many notes it falls on"),
                say(3, "Memory", self.remembered(d[3]), "Makes the same rain fall again and again"),
            ],
            Toy::Pendulums => [
                say(0, "Pendulums", many("pendulum"), "How many swing"),
                say(1, "Speed", format!("{:.1} beats", self.swing(0)), "How long the slowest takes, there and back"),
                say(2, "Apart", share((d[2] * 4.0).round() / 4.0), "How much quicker each is than the last"),
                say(3, "Reach", share(d[3]), "How far apart their notes are"),
            ],
            Toy::Frog => [
                say(0, "Speed", format!("{:.0} a beat", 1.0 / self.hop()), "How often it moves"),
                say(1, "Daring", format!("{:.0}%", d[1] * 100.0), "Little steps, or great leaps"),
                say(2, "Rests", share(d[2]), "How often it stops to think"),
                say(3, "Memory", self.remembered(d[3]), "Makes it take the same way again and again"),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = Player> {
        TOYS.iter().flat_map(|t| {
            [0.0, 0.3, 0.7, 1.0].map(|x| {
                let mut p = Player { toy: t.1, ..Default::default() };
                (0..4).for_each(|i| p.turn(i, x));
                p
            })
        })
    }

    #[test]
    fn however_its_cut_up_it_plays_the_same() {
        for p in all() {
            let mut whole = vec![];
            p.each(0.0, 16.0, |k, s, l, v| whole.push((s, k, l, v)));
            let mut bits = vec![];
            let mut at = 0.0;
            while at < 16.0 {
                let to = f64::min(at + 0.0107, 16.0);
                p.each(at, to, |k, s, l, v| bits.push((s, k, l, v)));
                at = to;
            }
            let order = |a: &(f64, u8, f64, f32), b: &(f64, u8, f64, f32)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
            whole.sort_by(order);
            bits.sort_by(order);
            assert_eq!(whole, bits, "{p:?}");
            assert!(!whole.is_empty() || p.dials[0][2] > 0.9, "{p:?}");
            assert!(whole.len() < 16 * 8 * 8 && whole.iter().all(|n| n.2 > 0.0 && (0.1..=1.0).contains(&n.3)));
        }
    }

    #[test]
    fn balls_ring_as_they_land() {
        let p = Player { toy: Toy::Balls, ..Default::default() };
        let mut n = 0;
        p.each(4.0, 8.0, |key, start, _, _| {
            // Some ball is on the floor right then.
            let low = (0..p.count()).map(|k| p.height(k, start).0).fold(1.0, f32::min);
            assert!(low < 0.02, "{start}: {low}");
            assert!(p.keys.contains(&key));
            n += 1;
        });
        assert!(n > 4);
    }

    #[test]
    fn moods_are_scales_up_from_a_key() {
        for (mood, (_, steps)) in MOODS.iter().enumerate() {
            let mut p = Player { mood, ..Default::default() };
            p.tune(48);
            assert_eq!(p.keys[0], 48);
            assert!(p.keys.windows(2).all(|w| w[1] > w[0]));
            assert!(p.keys.iter().all(|k| steps.contains(&((k - 48) % 12))));
        }
    }
}
