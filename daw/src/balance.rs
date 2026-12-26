// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A balance to start from: each track's listened to by itself, and turned to where what it's for
//! usually sits. The drums and the tune are in front, the bass is just behind them, and the chords
//! are under it all.

use crate::edit::Role;
use crate::model::{Kind, Set, Target, Track};
use crate::pool::Pool;
use crate::time;

/// How much of each track's listened to, in beats, from where it first plays.
const LISTEN: f64 = 32.0;

/// How loud a track is to be by itself (LUFS), so that together they're a song with room left.
fn place(role: Role) -> f32 {
    match role {
        Role::Drums => -20.0,
        Role::Tune => -20.0,
        // (a meter hears low notes as less than they are: about as much of it as of the drums)
        Role::Bass => -23.0,
        Role::Bed => -25.0,
    }
}

/// Whether a track's one to balance: it plays, it's to be heard, and its fader's its own to move.
fn ours(set: &Set, t: &Track) -> bool {
    let plays = |t: &Track| t.clips.iter().any(|c| !c.mute && (c.audio.is_some() || !c.notes.is_empty()));
    let moves = t.automation.iter().any(|l| l.target == Target::Volume && !l.points.is_empty());
    matches!(t.kind, Kind::Instrument | Kind::Audio) && plays(t) && !t.mute && !moves && set.source(t.id).is_none()
}

/// How loud a track is by itself where it first plays, with whatever's layered on it.
fn loudness(set: &Set, pool: &Pool, id: u64, rate: u32) -> Option<f32> {
    let first = set.track(id)?.clips.iter().filter(|c| !c.mute).map(|c| c.start).reduce(f64::min)?;
    let from = time::bar_of(set, first).1;
    let mut s = set.clone();
    let with: Vec<u64> = set.layers(id).map(|t| t.id).chain([id]).collect();
    (s.tempo, s.master.mute, s.master.volume) = (time::tempo_at(set, from), false, 0.0);
    s.tempo_changes.clear();
    s.meters.clear();
    s.master.devices.clear();
    s.master.automation.clear();
    // (only what it goes through is there to be worked out)
    let through: Vec<u64> = with.iter().flat_map(|x| set.up_from(*x)).map(|t| t.id).collect();
    s.tracks.retain(|t| through.contains(&t.id) || t.kind == Kind::Return);
    for t in &mut s.tracks {
        t.solo = with.contains(&t.id);
        if !t.solo {
            t.clips.clear();
        }
        t.clips.retain(|c| c.start < from + LISTEN && c.start + c.length > from + 1e-6);
        for c in &mut t.clips {
            c.start -= from;
            c.length = c.length.min(LISTEN - c.start);
        }
    }
    let heard = crate::export::loudness(&crate::audio::bounce(&s, pool, rate as f64, 0.5), rate);
    (heard > -60.0).then_some(heard)
}

/// Where each track's fader would go (dB).
pub fn balance(set: &Set, pool: &Pool, rate: u32) -> Vec<(u64, f32)> {
    let ours: Vec<(&Track, Role)> =
        set.tracks.iter().filter(|t| ours(set, t)).map(|t| (t, crate::edit::role(t))).collect();
    // (as many at a time as there are cores to listen with, but one, which plays)
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).max(1);
    let heard: Vec<Option<f32>> = ours
        .chunks(cores)
        .flat_map(|some| {
            std::thread::scope(|s| {
                let all: Vec<_> = some.iter().map(|(t, _)| s.spawn(|| loudness(set, pool, t.id, rate))).collect();
                all.into_iter().map(|h| h.join().unwrap_or(None)).collect::<Vec<_>>()
            })
        })
        .collect();
    let mut out = vec![];
    for ((t, role), now) in ours.iter().zip(heard) {
        // (several for one thing share its place)
        let beside = ours.iter().filter(|o| o.1 == *role).count() as f32;
        let Some(now) = now else { continue };
        let by = place(*role) - 7.0 * beside.log10() - now;
        for x in set.layers(t.id).chain([*t]) {
            out.push((x.id, ((x.volume + by) * 2.0).round() / 2.0));
        }
    }
    out.iter_mut().for_each(|x| x.1 = x.1.clamp(-40.0, 6.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Instrument;

    fn together(s: &Set) -> (f32, f32) {
        let o = crate::audio::bounce(s, &Pool { rate: 48000.0, ..Default::default() }, 48000.0, 0.0);
        (crate::export::loudness(&o, 48000), o.iter().fold(0f32, |m, x| m.max(x.abs())))
    }

    /// Wherever the faders are, and whatever the sounds, it comes to the same balance, which fits.
    #[test]
    fn it_comes_to_a_balance() {
        let pool = Pool { rate: 48000.0, ..Default::default() };
        for (pad, bass) in [("Glass pad", "Reese"), ("Warm pad", "Round bass"), ("Glass choir", "Deep sub")] {
            for faders in [[-7.0, -13.0, -5.0, -6.0], [6.0, -30.0, 0.0, -20.0]] {
                let mut s = Set::demo();
                s.tracks[0].instrument = Instrument::prism(Some(pad));
                s.tracks[1].instrument = Instrument::prism(Some(bass));
                s.tracks.iter_mut().zip(faders).for_each(|(t, v)| t.volume = v);
                for (id, v) in balance(&s, &pool, 48000) {
                    s.track_mut(id).unwrap().volume = v;
                }
                let at = |i: usize| loudness(&s, &pool, s.tracks[i].id, 48000).unwrap();
                let (bed, low, drums, tune) = (at(0), at(1), at(2), at(3));
                assert!(
                    (drums - tune).abs() < 1.0 && low < drums && low > bed && bed < tune - 4.0,
                    "{pad} {faders:?}: {bed} {low} {drums} {tune}"
                );
                let (loud, peak) = together(&s);
                assert!((-20.0..=-13.0).contains(&loud) && peak < 1.0, "{pad} {faders:?}: {loud} {peak}");
                // and again it stays as it is
                assert!(
                    balance(&s, &pool, 48000).iter().all(|(id, v)| (s.track(*id).unwrap().volume - v).abs() <= 0.5)
                );
            }
        }
    }

    /// A fader that's drawn, a muted track, and one with nothing on it are left alone.
    #[test]
    fn some_are_left_alone() {
        let mut s = Set::demo();
        s.tracks[0].mute = true;
        s.tracks[1].clips.clear();
        s.tracks[2].automation.push(crate::model::Lane {
            target: Target::Volume,
            points: vec![crate::model::Point { beat: 0.0, value: -3.0, bend: 0.0 }],
            on: true,
        });
        let moved = balance(&s, &Pool { rate: 48000.0, ..Default::default() }, 48000);
        assert_eq!(moved.iter().map(|m| m.0).collect::<Vec<_>>(), [s.tracks[3].id]);
    }
}
