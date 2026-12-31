// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Beats and tunes to start from: drum beats, and bass lines, chords and melodies over one
//! round of chords, so any of them fit any others: the song's own, where it has some, or A minor,
//! F, C and G. They go in as ordinary notes, to change like any.

use crate::model::{Clip, Instrument, Kind, Note, Set};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Drums,
    Bass,
    Chords,
    Melody,
}

impl Part {
    pub const ALL: [Part; 4] = [Part::Drums, Part::Bass, Part::Chords, Part::Melody];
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
    // In bars of three.
    p(Part::Drums, "Waltz beat", "36 X........... 38 ....x...x... 40 x...x...x..."),
    p(Part::Bass, "Waltz bass", "0.4.0"),
    p(Part::Chords, "Waltz chords", "4.3.0 8.3.0"),
];

/// Those of a kind, for bars that long: the ones made for them first.
pub fn of(part: Part, bar: f64) -> Vec<&'static Pattern> {
    let mut all: Vec<_> = ALL.iter().filter(|p| p.part == part && p.suits(bar)).collect();
    all.sort_by_key(|p| !p.waltz());
    all
}

/// A song that's all ready-made, each clip as it came and on the bars, made to fit bars of another
/// length. Whether it was one; nothing's changed if not.
pub fn refit(set: &mut Set, was: f64, now: f64) -> bool {
    let whole = |b: f64| (b / was - (b / was).round()).abs() < 1e-6;
    let timed = set.all_tracks().any(|t| t.automation.iter().any(|l| !l.points.is_empty()));
    if timed
        || !set.meters.is_empty()
        || !set.tempo_changes.is_empty()
        || set.tracks.iter().any(|t| !t.slots.is_empty())
    {
        return false;
    }
    let mut made = vec![];
    for c in set.tracks.iter().flat_map(|t| &t.clips) {
        let Some(p) = ALL.iter().find(|p| p.name == c.name) else { return false };
        let with = [None, Harmony::of(set, c.start), Harmony::of_all_but(set, c.start, Some(c.id))];
        let Some(with) = with.into_iter().find(|w| p.notes_in(*w, was) == c.notes) else { return false };
        if !whole(c.start)
            || !whole(c.length)
            || c.looped.is_some_and(|l| !whole(l.end) || l.start != 0.0 || l.from != 0.0)
        {
            return false;
        }
        made.push((c.id, p.notes_in(with, now)));
    }
    let by = now / was;
    for (id, notes) in made {
        if let Some(c) = set.clip_mut(id) {
            (c.start, c.length, c.notes) = (c.start * by, c.length * by, notes);
            c.looped.iter_mut().for_each(|l| l.end *= by);
        }
    }
    set.markers.iter_mut().for_each(|m| m.beat *= by);
    (set.loop_start, set.loop_end) = (set.loop_start * by, set.loop_end * by);
    true
}

/// Steps up a major scale.
const SCALE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];

/// The key a tune's in, and the four chords it goes over, a bar each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Harmony {
    /// The major scale whose notes it has, by its first (0 is C). A minor key's are its relative's.
    pub scale: u8,
    /// The chords' roots, as steps up that scale.
    pub chords: [u8; 4],
}

impl Default for Harmony {
    /// A minor, F, C, G.
    fn default() -> Self {
        Harmony { scale: 0, chords: [5, 3, 0, 4] }
    }
}

/// How much of each of the twelve notes there is between two beats, and how low each gets.
pub fn heard(clips: &[&Clip], from: f64, to: f64) -> ([f64; 12], Option<u8>) {
    let (mut much, mut low) = ([0.0; 12], None::<u8>);
    for c in clips {
        for pass in c.passes(from - c.start, to - c.start) {
            for n in c.notes.iter().filter(|n| n.start >= pass.from - 1e-6 && n.start < pass.to - 1e-6) {
                let a = c.start + pass.at + n.start - pass.from;
                let long = (a + n.length).min(to) - a.max(from);
                if long > 1e-3 {
                    much[n.key as usize % 12] += long;
                    low = Some(low.map_or(n.key, |l| l.min(n.key)));
                }
            }
        }
    }
    (much, low)
}

impl Harmony {
    /// What a song has at a beat: its key, and the chords over the four bars from there (or over
    /// its first, if there's nothing there to go with). None if it has no notes to tell by.
    pub fn of(set: &Set, at: f64) -> Option<Harmony> {
        Harmony::of_all_but(set, at, None)
    }

    /// The same, going by everything but one clip: what that one's to go with.
    pub fn of_all_but(set: &Set, at: f64, skip: Option<u64>) -> Option<Harmony> {
        let tracks: Vec<_> = set
            .tracks
            .iter()
            .filter(|t| t.kind == Kind::Instrument && !matches!(t.instrument, Instrument::Kit { .. }))
            .filter(|t| !t.name.to_lowercase().contains("drum"))
            .collect();
        let mut clips: Vec<&Clip> =
            tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.mute && Some(c.id) != skip).collect();
        // None on the timeline: what's first on each track of the grid.
        if clips.iter().all(|c| c.notes.is_empty()) {
            clips =
                tracks.iter().filter_map(|t| t.slots.first().map(|s| &s.clip)).filter(|c| Some(c.id) != skip).collect();
        }
        let end = clips.iter().map(|c| c.start + c.length.min(1e6)).fold(0.0, f64::max);
        let (all, _) = heard(&clips, 0.0, end);
        let total: f64 = all.iter().sum();
        if total <= 0.0 {
            return None;
        }
        // The scale with the most of it. Where several have as much, the one whose main notes are the
        // most used: how much each step matters in a major key, and in its relative minor.
        const MAJOR: [f64; 7] = [6.4, 3.5, 4.4, 4.1, 5.2, 3.7, 2.9];
        const MINOR: [f64; 7] = [5.4, 3.5, 4.8, 4.0, 3.3, 6.3, 2.7];
        let scale = (0..12u8)
            .map(|k| {
                let of = |step: usize| all[(k as usize + SCALE[step] as usize) % 12] / total;
                let inside: f64 = (0..7).map(of).sum();
                let main = |w: [f64; 7]| (0..7).map(|i| of(i) * w[i]).sum::<f64>();
                (k, inside * 100.0 + main(MAJOR).max(main(MINOR)))
            })
            // The first of those that are the same.
            .fold((0, f64::MIN), |best, x| if x.1 > best.1 + 1e-9 { x } else { best })
            .0;
        let first = clips.iter().filter(|c| !c.notes.is_empty()).map(|c| c.start).fold(f64::MAX, f64::min);
        let bar = crate::time::bar_of(set, at + 1e-6).2;
        let chord = |from: f64| {
            let (much, low) = heard(&clips, from, from + bar);
            let sum: f64 = much.iter().sum();
            // A passing note isn't a chord.
            (sum > 0.4).then(|| {
                let note = |step: usize| (scale as usize + SCALE[step % 7] as usize) % 12;
                let fits = |s: usize| {
                    let deep = low.is_some_and(|l| l as usize % 12 == note(s)) as u8 as f64;
                    // The one with a flat fifth's hardly ever what's meant.
                    let odd = if s == 6 { 0.25 } else { 0.0 };
                    (much[note(s)] * 1.1 + much[note(s + 2)] + much[note(s + 4)]) / sum + deep * 0.3 - odd
                };
                (0..7).fold((0, f64::MIN), |b, s| if fits(s) > b.1 + 1e-9 { (s, fits(s)) } else { b }).0 as u8
            })
        };
        let usual = Harmony::default().chords;
        let mut chords: [Option<u8>; 4] = std::array::from_fn(|i| chord(at + i as f64 * bar));
        if chords.iter().all(Option::is_none) {
            chords = std::array::from_fn(|i| chord(first + i as f64 * 4.0));
        }
        // A bar with nothing in it goes on with the chord before; a loop goes round.
        let last = chords.iter().rev().flatten().next().copied();
        let mut now = last;
        let chords = std::array::from_fn(|i| {
            now = chords[i].or(now);
            now.unwrap_or(usual[i])
        });
        Some(Harmony { scale, chords })
    }

    /// Whether it's the minor key with those notes that it's in, going by where its chords set off.
    pub fn minor(&self) -> bool {
        self.chords[0] == 5 || self.chords[0] != 0 && self.chords.contains(&5) && !self.chords.contains(&0)
    }

    /// The first note of its key (0 is C).
    pub fn first(&self) -> u8 {
        if self.minor() { (self.scale + 9) % 12 } else { self.scale }
    }

    /// Its key, as it's said: "A minor".
    pub fn key_name(&self) -> String {
        use crate::ui::roll::{NAMES, SCALES};
        format!("{} {}", NAMES[self.first() as usize % 12], SCALES[self.minor() as usize].0.to_lowercase())
    }

    /// The key so many steps of the scale above the first in an octave.
    fn key(&self, step: i32) -> i32 {
        step.div_euclid(7) * 12 + SCALE[step.rem_euclid(7) as usize] + self.scale as i32
    }

    /// A chord's root, in the octave from middle C down, as steps of the scale.
    fn root(&self, chord: u8) -> i32 {
        let at = |o: i32| chord as i32 + o * 7;
        (0..9).map(at).find(|s| self.key(*s) >= 48).unwrap_or(28)
    }

    /// A chord's notes, near each other and near middle C.
    fn chord(&self, chord: u8) -> [u8; 4] {
        let root = self.root(chord) - 14;
        let all = (0..12).map(|i| self.key(root + i / 3 * 7 + [0, 2, 4][i as usize % 3]));
        let mut near = all.filter(|k| *k >= 55);
        std::array::from_fn(|_| near.next().unwrap_or(60) as u8)
    }
}

impl Pattern {
    /// How long it is, in beats, in bars of four.
    pub fn length(&self) -> f64 {
        self.length_in(4.0)
    }

    /// And in bars of any number of beats.
    pub fn length_in(&self, bar: f64) -> f64 {
        bar * if self.part == Part::Drums { 2.0 } else { 4.0 }
    }

    /// Whether it's to be offered in bars that long: a waltz is only one in bars of three.
    pub fn suits(&self, bar: f64) -> bool {
        !self.waltz() || (bar - 3.0).abs() < 1e-6
    }

    pub fn waltz(&self) -> bool {
        self.name.starts_with("Waltz")
    }

    /// Its notes, over the chords it's to go with (or the usual ones).
    pub fn notes(&self, with: Option<Harmony>) -> Vec<Note> {
        self.notes_in(with, 4.0)
    }

    /// The same in bars of another length: each as much of the bar as there's room for, or what
    /// begins it again after that.
    pub fn notes_in(&self, with: Option<Harmony>, bar_long: f64) -> Vec<Note> {
        let steps = (bar_long * 4.0).round().max(1.0) as i32;
        let with = with.unwrap_or_default();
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
                for i in 0..2 * steps {
                    // A line may be more than a bar.
                    let (bar, step) = ((i / steps) as usize, (i % steps) as usize);
                    let from = bar % (line.len() / 16).max(1) * 16;
                    let v = match line[from + step % line.len().min(16)] {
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
        for (bar, chord) in with.chords.iter().enumerate() {
            let (root, chord) = (with.root(*chord), with.chord(*chord));
            for w in bars[bar % bars.len()].split_whitespace() {
                let n: Vec<i32> = w.split('.').map(|x| x.parse().expect("step.length.which")).collect();
                let which = n[2];
                for n0 in (n[0]..steps).step_by(16) {
                    let (at, long) = ((bar as i32 * steps + n0) as f64, n[1].min(steps - n0) as f64 - 0.1);
                    // A little weight on the beat.
                    let v = if n[0] % 8 == 0 { 0.85 } else { 0.72 };
                    match self.part {
                        Part::Bass => out.push(note(
                            with.key(root + which - if with.key(root) > 50 { 7 } else { 0 }) as u8,
                            at,
                            long,
                            v,
                        )),
                        Part::Melody => out.push(note(with.key(root + which + 7).min(88) as u8, at, long, v)),
                        _ if which == 0 => out.extend(chord.iter().map(|k| note(*k, at, long, v - 0.1))),
                        _ => out.push(note(chord[which as usize - 1], at, long, v)),
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(bars: &[&[u8]]) -> Set {
        let mut s = Set::default();
        let t = s.add_track("Chords", Instrument::prism(None));
        let c = s.add_clip(t, 0.0, bars.len() as f64 * 4.0).unwrap();
        for (i, keys) in bars.iter().enumerate() {
            let start = i as f64 * 4.0;
            s.clip_mut(c).unwrap().notes.extend(keys.iter().map(|k| Note {
                key: *k,
                start,
                length: 3.9,
                ..Default::default()
            }));
        }
        s
    }

    /// On its own a tune's over A minor, F, C and G, as they always were.
    #[test]
    fn the_usual_chords() {
        let h = Harmony::default();
        assert_eq!(h.chords.map(|c| h.key(h.root(c))), [57, 53, 48, 55]);
        let all = [[57, 60, 64, 69], [57, 60, 65, 69], [55, 60, 64, 67], [55, 59, 62, 67]];
        assert_eq!(h.chords.map(|c| h.chord(c)), all);
        assert_eq!(Harmony::of(&Set::default(), 0.0), None);
        // And a song of just those is heard to be.
        let s = song(&[&[57, 60, 64], &[53, 57, 60], &[48, 52, 55], &[55, 59, 62]]);
        assert_eq!(Harmony::of(&s, 0.0), Some(h));
    }

    /// Whatever key and chords a song has, what's added is of its notes, over its chords.
    #[test]
    fn tunes_go_with_the_song() {
        let rounds: [&[[i32; 3]]; 4] = [
            // I V vi IV, and i VI III VII, and ii V I I, and i iv v i.
            &[[0, 4, 7], [7, 11, 14], [9, 12, 16], [5, 9, 12]],
            &[[9, 12, 16], [5, 9, 12], [0, 4, 7], [7, 11, 14]],
            &[[2, 5, 9], [7, 11, 14], [0, 4, 7], [0, 4, 7]],
            &[[9, 12, 16], [2, 5, 9], [4, 7, 11], [9, 12, 16]],
        ];
        for round in rounds {
            for up in 0..12 {
                let bars: Vec<Vec<u8>> =
                    round.iter().map(|c| c.iter().map(|k| (k + 48 + up) as u8).collect()).collect();
                let s = song(&bars.iter().map(|b| &b[..]).collect::<Vec<_>>());
                let h = Harmony::of(&s, 0.0).unwrap();
                for (bar, chord) in h.chords.iter().enumerate() {
                    assert_eq!((h.key(*chord as i32) % 12) as u8, bars[bar][0] % 12, "{round:?} up {up}, bar {bar}");
                }
                let major: Vec<u8> = SCALE.iter().map(|x| ((x + up) % 12) as u8).collect();
                for p in ALL.iter().filter(|p| p.part != Part::Drums) {
                    for n in p.notes(Some(h)) {
                        // Four chords may leave one note of the scale open.
                        let bar = &bars[(n.start / 4.0) as usize];
                        let near = major.contains(&(n.key % 12)) || bar.iter().any(|b| b % 12 == n.key % 12);
                        assert!(near, "{} up {up}: {}", p.name, n.key);
                        if p.part != Part::Melody && n.start % 4.0 < 0.01 {
                            assert!(bar.iter().any(|b| b % 12 == n.key % 12), "{}: on the chord", p.name);
                        }
                        let range = if p.part == Part::Bass { 28..=62 } else { 47..=88 };
                        assert!(range.contains(&n.key), "{} up {up}: {}", p.name, n.key);
                    }
                }
            }
        }
    }

    /// A bass line's enough to go by; a gap goes on with what was before; past the end, it's the
    /// loop again.
    #[test]
    fn a_little_is_enough() {
        // E, C, G, D: E minor.
        let s = song(&[&[40, 47], &[36, 43], &[43, 50], &[38, 45]]);
        let h = Harmony::of(&s, 0.0).unwrap();
        let roots = |h: &Harmony| h.chords.map(|c| h.key(c as i32) % 12);
        assert_eq!((h.scale, roots(&h)), (7, [4, 0, 7, 2]));
        assert!(h.minor() && h.first() == 4);
        assert_eq!(Harmony::of(&s, 64.0), Some(h));
        let s = song(&[&[41, 48, 57], &[], &[46, 53, 62], &[]]);
        assert_eq!(roots(&Harmony::of(&s, 0.0).unwrap()), [5, 5, 10, 10]);
    }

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
                s.clip_mut(c).unwrap().notes = p.notes(None);
            }
            let out = crate::audio::bounce(&s, &Default::default(), 48000.0, 0.5);
            let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!((0.2..=0.95).contains(&peak), "band {n} peaks at {peak}");
        }
    }

    /// In bars of any length the chords change with the bar, and nothing runs past it.
    #[test]
    fn they_fit_other_bars() {
        for bar in [2.0, 3.0, 3.5, 5.0, 6.0] {
            for p in ALL.iter().filter(|p| p.suits(bar)) {
                let notes = p.notes_in(None, bar);
                assert!(notes.iter().all(|n| n.start + n.length <= p.length_in(bar) + 1e-6), "{} in {bar}", p.name);
                if p.part != Part::Drums {
                    let over = |n: &Note| (n.start / bar + 1e-6).floor() < ((n.start + n.length) / bar - 1e-3).floor();
                    assert!(!notes.iter().any(over), "{} in {bar}", p.name);
                }
                let first = |b: usize| notes.iter().any(|n| (n.start - b as f64 * bar).abs() < bar - 0.1);
                assert!(first(0) && first(1), "{} in {bar}", p.name);
            }
        }
        assert_eq!(of(Part::Drums, 3.0)[0].name, "Waltz beat");
        assert!(of(Part::Drums, 4.0).iter().all(|p| !p.waltz()));
        // And a song in three is heard bar by bar.
        let heard = |n: u32| {
            let mut s = Set { beats_per_bar: n, ..Set::default() };
            let t = s.add_track("Bass", Instrument::prism(None));
            let c = s.add_clip(t, 0.0, 4.0 * n as f64).unwrap();
            s.clip_mut(c).unwrap().notes = ALL.iter().find(|p| p.part == Part::Bass).unwrap().notes_in(None, n as f64);
            Harmony::of(&s, 0.0).unwrap()
        };
        assert_eq!(heard(3), heard(4));
    }

    #[test]
    fn patterns_are_in_key_and_in_their_bars() {
        let pads: Vec<u8> = crate::instrument::kit_pads().iter().map(|p| p.0).collect();
        for p in ALL {
            let notes = p.notes(None);
            assert!(!notes.is_empty());
            for n in &notes {
                assert!(n.start + n.length <= p.length() + 1e-6, "{}", p.name);
                match p.part {
                    // Every beat here is kick, snare, clap and hats: a tom would be a slip.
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
        let h = Harmony::default();
        let above = |chord: u8, steps: i32| h.key(h.root(chord) + steps);
        assert_eq!((above(5, 1), above(5, 7), above(6, 1)), (59, 69, 60));
    }
}
