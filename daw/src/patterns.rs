// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Beats and tunes to start from: drum beats, and bass lines, chords and melodies over one
//! round of chords (A minor, F, C, G), so any of them fit any others. They go in as ordinary
//! notes, to change like any.

use crate::model::Note;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Drums,
    Bass,
    Chords,
    Melody,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Part::Drums => "Drums",
            Part::Bass => "Bass",
            Part::Chords => "Chords",
            Part::Melody => "Melody",
        }
    }
    /// How loud (dB) a new track for one starts, so all four together don't clip.
    pub fn level(self) -> f32 {
        match self {
            Part::Drums => -6.0,
            Part::Bass => -7.0,
            Part::Chords => -12.0,
            Part::Melody => -12.0,
        }
    }
    /// The sound a new track for one starts with.
    pub fn sound(self) -> &'static str {
        match self {
            Part::Drums => "Drum kit",
            Part::Bass => "Bass · Round bass",
            Part::Chords => "Keys · Warm keys",
            Part::Melody => "Pluck · Music box",
        }
    }
}

pub struct Pattern {
    pub name: &'static str,
    pub part: Part,
    /// Drums: a line a drum, by its key, a letter a sixteenth (`X` hard, `x` as usual, `-` soft),
    /// a bar or more. The rest: how each chord's bar goes, as `step.length.which` in sixteenths;
    /// `which` counts up the scale from the chord's root (bass, melody) or picks its notes
    /// (chords: 0 all, 1 to 4 one of them).
    text: &'static str,
}

const fn p(part: Part, name: &'static str, text: &'static str) -> Pattern {
    Pattern { name, part, text }
}

pub const ALL: &[Pattern] = &[
    p(
        Part::Drums,
        "Four on the floor",
        "36 X...X...X...X... 38 ....x.......x... 40 ..x...x...x...x. 41 ..............x.",
    ),
    p(Part::Drums, "Classic rock", "36 X.......X.x..... 38 ....X.......X... 40 x.x.x.x.x.x.x.x."),
    p(Part::Drums, "Laid-back hip hop", "36 X..x...x..X..... 38 ....X.......X..- 40 x.x-x.x.x.x-x.x."),
    p(Part::Drums, "Trap", "36 X.....x...X..... 39 ........X....... 38 ........X....... 40 x.x.x.xxx.x.xxxx"),
    p(Part::Drums, "Reggaeton", "36 X...X...X...X... 38 ...x..x....x..x. 40 x.x.x.x.x.x.x.x."),
    p(Part::Drums, "Drum and bass", "36 X.........X..... 38 ....X..-.-..X... 40 x.x.x.x.x.x.x.x."),
    p(Part::Drums, "Half-time", "36 X.........x..... 38 ........X....... 40 x.-.x.-.x.-.x.-."),
    p(Part::Drums, "Funk", "36 X.x...x...x..x.. 38 ....X..-.-..X..- 40 x-x-x-x-x-x-x-x- 41 ..........x....."),
    p(Part::Bass, "Steady eighths", "0.2.0 2.2.0 4.2.0 6.2.0 8.2.0 10.2.0 12.2.0 14.2.0"),
    p(Part::Bass, "Long notes", "0.15.0"),
    p(Part::Bass, "Bounce", "0.3.0 6.1.0 8.2.7 11.1.0 12.2.4 14.2.0"),
    p(Part::Bass, "Off-beat", "2.2.0 6.2.0 10.2.0 14.2.7"),
    p(Part::Bass, "Walking", "0.4.0 4.4.2 8.4.4 12.4.5"),
    p(Part::Chords, "Held chords", "0.16.0"),
    p(Part::Chords, "Pulsing chords", "0.3.0 4.3.0 8.3.0 12.3.0"),
    p(Part::Chords, "Off-beat stabs", "2.1.0 6.1.0 10.1.0 14.1.0"),
    p(Part::Chords, "Syncopated chords", "0.3.0 3.3.0 6.4.0 11.4.0"),
    p(Part::Chords, "Rolling chords", "0.4.1 2.4.2 4.4.3 6.4.4 8.4.3 10.4.2 12.4.3 14.2.2"),
    p(
        Part::Chords,
        "Fast climb",
        "0.1.1 1.1.2 2.1.3 3.1.4 4.1.1 5.1.2 6.1.3 7.1.4 8.1.1 9.1.2 10.1.3 11.1.4 12.1.1 13.1.2 14.1.3 15.1.4",
    ),
    p(Part::Melody, "Simple tune", "0.4.4 4.2.2 6.2.4 8.6.7"),
    p(Part::Melody, "Question and answer", "0.2.2 2.2.4 4.6.7|8.2.7 10.2.4 12.4.2"),
    p(Part::Melody, "Falling tune", "0.3.9 3.3.7 6.2.4 8.8.2"),
    p(Part::Melody, "Busy tune", "0.1.0 1.1.2 2.2.4 4.1.7 5.1.4 6.2.2 8.1.4 9.1.7 10.2.9 12.4.7"),
];

/// The chords, a bar each: the root in the middle octave, and its notes near each other.
const CHORDS: [(u8, [u8; 4]); 4] =
    [(57, [57, 60, 64, 69]), (53, [57, 60, 65, 69]), (48, [55, 60, 64, 67]), (55, [55, 59, 62, 67])];
/// Steps up the C major scale.
const SCALE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];

/// So many white keys above one.
fn above(root: u8, steps: i32) -> u8 {
    let from = root as i32 / 12 * 7 + SCALE.iter().position(|s| *s == root as i32 % 12).unwrap_or(0) as i32;
    let to = from + steps;
    (to.div_euclid(7) * 12 + SCALE[to.rem_euclid(7) as usize]) as u8
}

impl Pattern {
    /// How long it is, in beats.
    pub fn length(&self) -> f64 {
        if self.part == Part::Drums { 8.0 } else { 16.0 }
    }

    pub fn notes(&self) -> Vec<Note> {
        let note = |key: u8, at: f64, long: f64, velocity: f32| Note {
            key,
            start: at / 4.0,
            length: long / 4.0,
            velocity,
            ..Default::default()
        };
        let mut out = vec![];
        if self.part == Part::Drums {
            let words: Vec<&str> = self.text.split_whitespace().collect();
            for w in words.chunks(2) {
                let key: u8 = w[0].parse().expect("a drum's key");
                let line: Vec<char> = w[1].chars().collect();
                for i in 0..32 {
                    let v = match line[i % line.len()] {
                        'X' => 1.0,
                        'x' => 0.75,
                        '-' => 0.4,
                        _ => continue,
                    };
                    out.push(note(key, i as f64, 1.0, v));
                }
            }
            return out;
        }
        let bars: Vec<&str> = self.text.split('|').collect();
        for (bar, (root, chord)) in CHORDS.iter().enumerate() {
            for w in bars[bar % bars.len()].split_whitespace() {
                let n: Vec<i32> = w.split('.').map(|x| x.parse().expect("step.length.which")).collect();
                let (at, long, which) = ((bar as i32 * 16 + n[0]) as f64, n[1] as f64 - 0.1, n[2]);
                // a little weight on the beat
                let v = if n[0] % 8 == 0 { 0.85 } else { 0.72 };
                match self.part {
                    Part::Bass => out.push(note(above(root - if *root > 50 { 12 } else { 0 }, which), at, long, v)),
                    Part::Melody => out.push(note(above(*root, which + 7).min(88), at, long, v)),
                    _ if which == 0 => out.extend(chord.iter().map(|k| note(*k, at, long, v - 0.1))),
                    _ => out.push(note(chord[which as usize - 1], at, long, v)),
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Any of each kind, all at once, at the levels they start with.
    #[test]
    fn a_band_of_them_doesnt_clip() {
        use crate::model::Set;
        for n in 0..4 {
            let mut s = Set::default();
            for part in [Part::Drums, Part::Bass, Part::Chords, Part::Melody] {
                let of: Vec<&Pattern> = ALL.iter().filter(|p| p.part == part).collect();
                let p = of[n % of.len()];
                let t = s.add_track(part.name(), crate::ui::instrument_from(part.sound()).unwrap());
                s.track_mut(t).unwrap().volume = part.level();
                let c = s.add_clip(t, 0.0, p.length()).unwrap();
                s.clip_mut(c).unwrap().notes = p.notes();
            }
            let out = crate::audio::bounce(&s, &Default::default(), 48000.0, 0.5);
            let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!((0.2..=0.95).contains(&peak), "band {n} peaks at {peak}");
        }
    }

    #[test]
    fn patterns_are_in_key_and_in_their_bars() {
        let pads: Vec<u8> = crate::instrument::kit_pads().iter().map(|p| p.0).collect();
        for p in ALL {
            let notes = p.notes();
            assert!(!notes.is_empty());
            for n in &notes {
                assert!(n.start + n.length <= p.length() + 1e-6, "{}", p.name);
                match p.part {
                    // (every beat here is kick, snare, clap and hats: a tom would be a slip)
                    Part::Drums => {
                        assert!(pads.contains(&n.key), "{}: no drum on {}", p.name, n.key);
                        assert!([36, 38, 39, 40, 41].contains(&n.key), "{}: {}", p.name, n.key);
                    }
                    _ => assert!(SCALE.contains(&(n.key as i32 % 12)), "{}: {} is out of key", p.name, n.key),
                }
                if p.part == Part::Bass {
                    assert!((36..=60).contains(&n.key), "{}: {}", p.name, n.key);
                }
            }
            assert!(crate::ui::instrument_from(p.part.sound()).is_some());
        }
        assert_eq!((above(57, 1), above(57, 7), above(59, 1)), (59, 69, 60));
    }
}
