// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What Browse plays to let a sound be heard before it's used: a short phrase that suits it, at
//! the song's tempo, rendered the way a bounce is. The song isn't touched.

use std::path::PathBuf;

use crate::model::{Instrument, Note, Set};
use crate::pool::{Audio, Pool};

/// Something in Browse that can be heard, or dragged onto the song.
#[derive(Clone, Debug, PartialEq)]
pub enum Hear {
    /// An instrument, by its label.
    Sound(String),
    File(PathBuf),
    /// A beat or a tune (patterns::ALL), on whatever it would go on.
    Pattern(usize),
    /// A plugin found (by its place in the list), and whether it's an instrument or an effect.
    /// It's heard only by playing it.
    Plugin {
        at: usize,
        name: String,
        plays: bool,
    },
}

impl Hear {
    /// Whether a track can take it, dragged there (what it can't gets a track of its own).
    pub fn suits(&self, t: &crate::model::Track) -> bool {
        use crate::model::Kind;
        match self {
            Hear::Sound(_) | Hear::Plugin { plays: true, .. } => t.kind == Kind::Instrument,
            Hear::Plugin { .. } => true,
            Hear::File(_) => t.kind == Kind::Audio,
            Hear::Pattern(i) => {
                let drums = crate::patterns::ALL.get(*i).is_some_and(|p| p.part == crate::patterns::Part::Drums);
                t.kind == Kind::Instrument && t.instrument.is_drums() == drums
            }
        }
    }
    /// Whether it's for all of a track, rather than for a place on it.
    pub fn whole(&self) -> bool {
        matches!(self, Hear::Sound(_) | Hear::Plugin { .. })
    }
    /// An effect: it needs a track that's there.
    pub fn effect(&self) -> bool {
        matches!(self, Hear::Plugin { plays: false, .. })
    }
    /// What it's called.
    pub fn name(&self) -> String {
        match self {
            Hear::Sound(s) => s.rsplit(" · ").next().unwrap_or(s).to_string(),
            Hear::File(p) => p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            Hear::Pattern(i) => crate::patterns::ALL.get(*i).map_or(String::new(), |p| p.name.into()),
            Hear::Plugin { name, .. } => name.clone(),
        }
    }
    /// What its star's kept by.
    pub fn key(&self) -> String {
        match self {
            Hear::Sound(s) => format!("sound:{s}"),
            Hear::File(p) => format!("file:{}", p.display()),
            Hear::Pattern(i) => format!("pattern:{}", crate::patterns::ALL.get(*i).map_or("", |p| p.name)),
            Hear::Plugin { name, .. } => format!("plugin:{name}"),
        }
    }
}

/// A song of one track that shows an instrument off.
fn phrase(inst: Instrument, tempo: f64) -> Set {
    let label = inst.label().to_lowercase();
    // Key, beat, length
    let chopped = matches!(&inst, Instrument::Sampler { sample: Some(r), .. } if !r.chops.is_empty());
    let notes: &[(u8, f64, f64)] = if chopped {
        crate::studio::Tune::Order.notes(false)
    } else if matches!(inst, Instrument::Font { .. }) && inst.is_drums() {
        // (Kick, snare and hats where General MIDI has them.)
        &[
            (36, 0.0, 0.25),
            (42, 0.0, 0.25),
            (42, 0.5, 0.25),
            (38, 1.0, 0.25),
            (42, 1.0, 0.25),
            (42, 1.5, 0.25),
            (36, 2.0, 0.25),
            (42, 2.0, 0.25),
            (36, 2.5, 0.25),
            (42, 2.5, 0.25),
            (38, 3.0, 0.25),
            (42, 3.0, 0.25),
            (46, 3.5, 0.5),
        ]
    } else if inst.is_drums() {
        &[
            (36, 0.0, 0.25),
            (40, 0.0, 0.25),
            (40, 0.5, 0.25),
            (38, 1.0, 0.25),
            (40, 1.0, 0.25),
            (40, 1.5, 0.25),
            (36, 2.0, 0.25),
            (40, 2.0, 0.25),
            (36, 2.5, 0.25),
            (40, 2.5, 0.25),
            (38, 3.0, 0.25),
            (40, 3.0, 0.25),
            (46, 3.5, 0.5),
        ]
    } else if label.starts_with("bass") {
        &[(45, 0.0, 0.9), (45, 1.5, 0.4), (57, 2.0, 0.45), (52, 2.5, 0.45), (45, 3.0, 1.0)]
    } else if label.starts_with("pad") || label.contains("choir") || label.starts_with("effect") {
        &[(57, 0.0, 3.8), (60, 0.0, 3.8), (64, 0.0, 3.8), (69, 0.0, 3.8)]
    } else {
        // Up a chord, and all of it.
        &[
            (57, 0.0, 0.45),
            (60, 0.5, 0.45),
            (64, 1.0, 0.45),
            (69, 1.5, 0.45),
            (57, 2.0, 1.8),
            (60, 2.0, 1.8),
            (64, 2.0, 1.8),
        ]
    };
    let mut s = Set { tempo, ..Set::default() };
    let speaks = inst.wants_voice();
    let t = s.add_track("Preview", inst);
    if speaks {
        // It has nothing to say by itself: a beat says it, unheard but for that.
        let beat = s.add_track("Voice", Instrument::kit());
        if let Some(c) = s.add_clip(beat, 0.0, 4.0).and_then(|c| s.clip_mut(c)) {
            let hit = |i: u8| Note {
                key: if i % 4 == 2 { 38 } else { 42 + 4 * (i % 2) },
                start: i as f64 * 0.5,
                length: 0.25,
                velocity: 0.9,
                ..Default::default()
            };
            c.notes = (0..8).map(hit).collect();
        }
        if let Some(b) = s.track_mut(beat) {
            b.mute = true;
        }
        if let Some(v) = s.track_mut(t).and_then(|t| t.instrument.voice_mut()) {
            *v = Some(beat);
        }
    }
    if let Some(clip) = s.add_clip(t, 0.0, 4.0).and_then(|c| s.clip_mut(c)) {
        clip.notes = notes
            .iter()
            .map(|&(key, start, length)| Note { key, start, length, velocity: 0.8, ..Default::default() })
            .collect();
    }
    s
}

/// A beat or a tune, played by an instrument.
pub fn pattern(
    p: &crate::patterns::Pattern,
    inst: Instrument,
    with: Option<crate::patterns::Harmony>,
    bar: f64,
    tempo: f64,
    rate: f64,
) -> Audio {
    let mut s = Set { tempo, ..Set::default() };
    let t = s.add_track("Preview", inst);
    if let Some(clip) = s.add_clip(t, 0.0, p.length_in(bar)).and_then(|c| s.clip_mut(c)) {
        clip.notes = p.notes_in(with, bar);
    }
    render(&s, rate)
}

/// The same phrase as it comes, for measuring.
pub(crate) fn raw(inst: Instrument, rate: f64) -> Vec<f32> {
    crate::audio::bounce_on(1, &phrase(inst, 120.0), &Pool::default(), rate, 0.1)
}

/// An instrument's phrase, all at much the same loudness.
pub fn sound(inst: Instrument, tempo: f64, rate: f64) -> Audio {
    render(&phrase(inst, tempo), rate)
}

fn render(set: &Set, rate: f64) -> Audio {
    // One core: the song may be playing on the rest.
    let mut out = crate::audio::bounce_on(1, set, &Pool::default(), rate, 0.8);
    let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
    let gain = if peak > 1e-4 { 0.6 / peak } else { 1.0 };
    // The end fades, whatever's still ringing.
    let frames = out.len() / 2;
    let fade = ((rate * 0.3) as usize).clamp(1, frames.max(1));
    for (i, f) in out.chunks_exact_mut(2).enumerate() {
        let g = gain * ((frames - i) as f32 / fade as f32).min(1.0);
        f[0] *= g;
        f[1] *= g;
    }
    Audio::new(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_sound_can_be_heard() {
        for c in crate::ui::choices().iter().filter(|c| !c.starts_with(crate::model::GEAR)) {
            let a = super::sound(crate::ui::instrument_from(c).unwrap(), 120.0, 48000.0);
            // A bar at 120 and its tail.
            assert_eq!(a.frames, (2.8 * 48000.0) as usize, "{c}");
            let peak = (0..a.frames * 2).map(|i| a.data[i].abs()).fold(0.0, f32::max);
            assert!((0.4..=0.61).contains(&peak), "{c} peaks at {peak}");
        }
    }
}
