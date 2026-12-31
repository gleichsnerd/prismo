// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The song's key: all of it higher or lower, minor or major, and what's been sung brought along.

use super::has_tune;
use crate::model::{AudioPart, Set};
use crate::time;

/// Move the whole song up or down by semitones: every tune, wherever it's kept. False, and nothing
/// moved, if some note would go off the end of the keys.
pub fn shift_song(set: &mut Set, by: i32) -> bool {
    let mut s = set.clone();
    let mut fits = true;
    for t in s.tracks.iter_mut().filter(|t| has_tune(t)) {
        for f in &mut t.note_fx {
            // Or it'd be put back into the scale it was in.
            if let crate::notefx::Does::Scale { root, .. } = &mut f.does {
                *root = (*root as i32 + by).rem_euclid(12) as u8;
            }
        }
        let clips = t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip));
        for c in clips {
            for n in c.notes.iter_mut().chain(c.takes.iter_mut().flat_map(|t| &mut t.notes)) {
                let key = n.key as i32 + by;
                fits &= (0..=127).contains(&key);
                n.key = key.clamp(0, 127) as u8;
            }
        }
    }
    if fits {
        sung(&mut s).for_each(|(_, a)| a.behind += by);
        *set = s;
    }
    fits
}

/// Turn a song in a major key minor, or the other way, from the same first note: the three notes that differ
/// between them go down or up a semitone, wherever they are.
pub fn turn_song(set: &mut Set, root: u8, to_minor: bool) {
    // Steps above the first note, in major and in minor.
    const DIFFER: [(u8, u8); 3] = [(4, 3), (9, 8), (11, 10)];
    let turned = |key: u8| {
        let step = (key + 12 - root % 12) % 12;
        let differs = DIFFER.iter().find(|d| step == if to_minor { d.0 } else { d.1 });
        match differs {
            Some(_) if to_minor => key.saturating_sub(1),
            Some(_) => (key + 1).min(127),
            None => key,
        }
    };
    let (was, now) = if to_minor { (0, 1) } else { (1, 0) };
    for t in set.tracks.iter_mut().filter(|t| has_tune(t)) {
        for f in &mut t.note_fx {
            // Or it'd be put back into the scale it was in.
            if let crate::notefx::Does::Scale { root: r, scale } = &mut f.does
                && (*r, *scale) == (root % 12, was)
            {
                *scale = now;
            }
        }
        for c in t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)) {
            for n in c.notes.iter_mut().chain(c.takes.iter_mut().flat_map(|t| &mut t.notes)) {
                n.key = turned(n.key);
            }
        }
    }
}

/// Whether there's singing or playing recorded, which can't be turned with the notes.
pub fn has_sung(set: &Set) -> bool {
    sung(&mut set.clone()).next().is_some()
}

/// The recordings there are to go up or down with the song: singing and playing, not drums.
fn sung(set: &mut Set) -> impl Iterator<Item = (f64, &mut AudioPart)> {
    let drums = |n: &str| ["drum", "beat", "perc", "kick", "snare", "clap", "hat"].iter().any(|d| n.contains(d));
    let tracks = set.tracks.iter_mut().filter(move |t| !drums(&t.name.to_lowercase()));
    let clips = tracks.flat_map(|t| t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)));
    clips.filter(move |c| !drums(&c.name.to_lowercase())).flat_map(|c| {
        let at = c.start;
        c.audio.iter_mut().chain(c.takes.iter_mut().filter_map(|t| t.audio.as_mut())).map(move |a| (at, a))
    })
}

/// Whether any of it's in another key than the song, which has been moved without it.
pub fn left_behind_key(set: &Set) -> bool {
    sung(&mut set.clone()).any(|(_, a)| a.behind != 0)
}

/// Move what's been sung and played to the song to the key the song's in now, each by as much as it's
/// out, and no faster or slower.
pub fn shift_sung(set: &mut Set) {
    let was = Set { tempo_changes: set.tempo_changes.clone(), tempo: set.tempo, ..Set::default() };
    for (at, a) in sung(set).filter(|(_, a)| a.behind != 0) {
        a.transpose = (a.transpose + std::mem::take(&mut a.behind) as f32).clamp(-24.0, 24.0);
        // At its own speed, it'd go faster or slower with its pitch, as a tape does.
        a.warp = a.warp.or(Some(time::tempo_at(&was, at)));
    }
}
