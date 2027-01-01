// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clips: notes or a recording, on the timeline or in the grid.

use serde::{Deserialize, Serialize};

use super::{Ctl, Note, Point, Target, along, is_none_at_all};

/// The part of a clip that repeats, in beats of what's in the clip.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Looped {
    pub start: f64,
    pub end: f64,
    /// Where it sets off from (before the start: what's there is played once).
    #[serde(default)]
    pub from: f64,
}

/// A stretch of what's in a clip, played through once: `from .. to` of it, `at` beats after the
/// clip starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    pub at: f64,
    pub from: f64,
    pub to: f64,
    /// Which time round
    pub round: u32,
}

impl Clip {
    /// How much there is in it, in beats: what an editor shows.
    pub fn extent(&self) -> f64 {
        match &self.looped {
            Some(l) => l.end.max(l.from),
            None => self.length,
        }
    }

    /// Which of its takes plays, if it's still as it was recorded (however loud or faded it's been
    /// made since).
    pub fn playing(&self) -> Option<usize> {
        let from = |a: &Option<AudioPart>| a.as_ref().map(|a| (a.sound, (a.offset * 1e4).round() as i64));
        let same = |t: &Take| t.notes == self.notes && (t.audio.is_none() || from(&t.audio) == from(&self.audio));
        self.takes.iter().position(same)
    }

    /// Its passes that play some of `a .. b` (beats from the clip's start).
    pub fn passes(&self, a: f64, b: f64) -> impl Iterator<Item = Pass> + use<> {
        self.passes_for(self.length, a, b)
    }

    /// The same, if it lasted this long.
    pub fn passes_for(&self, length: f64, a: f64, b: f64) -> impl Iterator<Item = Pass> + use<> {
        let (length, looped) = (length, self.looped.filter(|l| l.end - l.start > 1e-3));
        let first = looped.map_or(length, |l| if l.from < l.end { l.end - l.from } else { length });
        let round = looped.map_or(length, |l| l.end - l.start);
        // The first that reaches `a`
        let k0 = if a < first { 0 } else { 1 + ((a - first) / round + 1e-9).floor() as u32 };
        (k0..).map_while(move |k| {
            let at = if k == 0 { 0.0 } else { first + (k - 1) as f64 * round };
            if at >= length - 1e-9 || at >= b || (k > 0 && looped.is_none()) {
                return None;
            }
            let from = match looped {
                Some(l) if k == 0 => l.from,
                Some(l) => l.start,
                None => 0.0,
            };
            let long = if k == 0 { first } else { round };
            Some(Pass { at, from, to: from + long.min(length - at), round: k })
        })
    }

    /// What's playing `rel` beats after its start, in beats of what's in it.
    pub fn content_at(&self, rel: f64) -> f64 {
        let length = if self.looped.is_some() { f64::INFINITY } else { self.length };
        match self.passes_for(length, rel, rel + 1e-9).next() {
            Some(p) if rel >= 0.0 => p.from + rel - p.at,
            _ => rel,
        }
    }

    /// The same clip with its repeats written out as notes.
    pub fn written_out(&self) -> Clip {
        let mut c = self.clone();
        if self.looped.is_none() || self.audio.is_some() {
            return c;
        }
        c.looped = None;
        c.notes.clear();
        c.moved.iter_mut().for_each(|m| m.points.clear());
        c.carries.iter_mut().for_each(|m| m.points.clear());
        for p in self.passes(0.0, self.length) {
            for n in self.notes.iter().filter(|n| n.start >= p.from - 1e-9 && n.start < p.to - 1e-9) {
                let start = p.at + n.start - p.from;
                c.notes.push(Note { start, length: n.length.min(p.to - n.start), ..n.clone() });
            }
            let moved = self.moved.iter().map(|m| &m.points).zip(c.moved.iter_mut().map(|m| &mut m.points));
            let carried = self.carries.iter().map(|m| &m.points).zip(c.carries.iter_mut().map(|m| &mut m.points));
            for (points, out) in moved.chain(carried) {
                let mut l = crate::edit::piece(points, p.from, p.to);
                // A jump back to the start is a jump, not a slope.
                let end = (p.to - p.from - 0.002).max(0.0);
                if let Some(value) = along(points, p.from + end) {
                    l.retain(|x| x.beat < end);
                    l.push(Point { beat: end, value, bend: 0.0 });
                }
                out.extend(l.into_iter().map(|x| Point { beat: x.beat + p.at, ..x }));
            }
        }
        c
    }
}

/// A control of the track that a clip moves while it plays: points over the clip's beats, from
/// the bottom of the control's range (0) to its top (1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Carried {
    pub target: Target,
    /// Where it was when it was first drawn, and goes back to.
    pub rest: f32,
    #[serde(default)]
    pub points: Vec<Point>,
}

/// One of those, moving through a clip: points over the clip's beats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    pub ctl: Ctl,
    pub points: Vec<Point>,
}

/// Audio in a clip: a stretch of a sound in the set's pool.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioPart {
    /// The sound, by id in `Set::sounds`
    pub sound: u64,
    /// Where in the sound the clip starts, in seconds: the moment it plays from, whichever way it
    /// goes from there.
    #[serde(default)]
    pub offset: f64,
    #[serde(default)]
    pub gain: f32,
    /// Fades, in beats
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    #[serde(default, rename = "backwards", skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    /// In a song from before that: backwards, with the offset counted from the sound's end. Put
    /// right once how long the sound is is known (`Set::settle`).
    #[serde(default, rename = "reverse", skip_serializing_if = "std::ops::Not::not")]
    pub from_end: bool,
    /// How many semitones the song's been moved since this was sung to it, without it.
    #[serde(default, skip_serializing_if = "is_none_at_all")]
    pub behind: i32,
    /// Warp: the sound's own tempo. Played at the set's tempo, stretched (pitch kept). None:
    /// it plays at its own speed, whatever the tempo.
    #[serde(default)]
    pub warp: Option<f64>,
    /// Semitones, by resampling (with warp off) or on top of the stretch.
    #[serde(default)]
    pub transpose: f32,
    /// Moments of the sound pinned to beats, in order (with warp on).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<Pin>,
    /// How it's stretched
    #[serde(default, skip_serializing_if = "Stretch::is_any")]
    pub stretch: Stretch,
}

/// A moment in a sound (seconds) and the beat it falls on. Beats count along the sound, from
/// anywhere: a clip plays from the beat its offset falls on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub at: f64,
    pub beat: f64,
}

/// How a recording is stretched to the song.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stretch {
    /// Chords, whole songs, anything.
    #[default]
    Any,
    /// Drums: the hits are kept as they are.
    Beats,
    /// One voice, or one line.
    Voice,
    /// Faster is higher, like a tape.
    Tape,
}

impl Stretch {
    pub const ALL: [Stretch; 4] = [Stretch::Any, Stretch::Beats, Stretch::Voice, Stretch::Tape];
    fn is_any(&self) -> bool {
        *self == Stretch::Any
    }
}

impl std::fmt::Display for Stretch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Stretch::Any => "Anything",
            Stretch::Beats => "Drums",
            Stretch::Voice => "One voice or line",
            Stretch::Tape => "A tape",
        })
    }
}

/// A clip on a track: where it starts on the timeline and how long it lasts, in beats. Notes
/// for an instrument track, audio for an audio track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub name: String,
    pub start: f64,
    pub length: f64,
    #[serde(default)]
    pub notes: Vec<Note>,
    /// It goes round a part of itself, for as long as it lasts on the timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looped: Option<Looped>,
    /// The pitch wheel and other controllers, moving with the notes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<Moved>,
    /// Controls of the track that move with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub carries: Vec<Carried>,
    /// The feel it's played with, by name (none: the song's swing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioPart>,
    /// A colour of its own (else the track's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    #[serde(default)]
    pub mute: bool,
    /// Takes recorded into it (going round a loop), to choose from or comp.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<Take>,
    /// Wish that writes its notes (the body of a loop as long as the clip, `t` its cursor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// It's what a loop of the song's script played, until somebody changed it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_wish: bool,
    /// Only a look at what a loop's playing. It isn't in the song: it's not played from here, or saved.
    #[serde(skip)]
    pub live: bool,
}

/// One time round: what a clip held, kept to choose from later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Take {
    pub name: String,
    #[serde(default)]
    pub notes: Vec<Note>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioPart>,
}
