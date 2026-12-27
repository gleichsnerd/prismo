// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Songs to begin with: the demo, and the start screen's.

use super::*;

/// The demo as a whole song: the four bars laid out from start to end, and a second tune that
/// comes in for the last of it.
pub(super) fn demo_song() -> Set {
    use crate::patterns::ALL;
    let mut s = Set::demo();
    if edit::make_song(&mut s).is_err() {
        return s;
    }
    // (a shorter wait for the drums)
    edit::remove_bars(&mut s, 0.0, 4);
    let last = s.markers.iter().find(|m| m.name == "Main again").map(|m| m.beat);
    if let (Some(at), Some(p)) = (last, ALL.iter().find(|p| p.name == "Falling tune")) {
        let notes = p.notes(Harmony::of(&s, at));
        let t = s.add_player("Music box", Instrument::prism(Some("Music box")));
        if let Some(c) = s.add_clip(t, at, p.length()).and_then(|c| s.clip_mut(c)) {
            (c.name, c.notes) = (p.name.into(), notes);
            let c = c.id;
            edit::fill_part(&mut s, c);
        }
        if let Some(d) = crate::presets::get(Some("hall"), "Concert hall").and_then(|d| d.into_iter().next()) {
            let d = crate::model::Device { id: s.new_id(), ..d };
            s.track_mut(t).into_iter().for_each(|t| t.devices.push(d.clone()));
        }
    }
    // (as "Balance it" has them)
    s.tracks.iter_mut().zip([-7.5, -3.0, -6.0, -3.0, -3.5]).for_each(|(t, v)| t.volume = v);
    s
}

/// A set to start from.
pub fn template(name: &str) -> Set {
    match name {
        "demo" => demo_song(),
        // what the first steps start from: a drum clip waiting to be filled, looping
        "first" => {
            let mut s = Set { name: "My first song".into(), loop_end: 4.0, ..Set::default() };
            let drums = s.add_player("Drums", Instrument::kit());
            s.add_player("Bass", Instrument::prism(Some("Reese")));
            s.add_player("Piano", Instrument::sampler("Grand piano"));
            // (a bar of it: all of what's looping is there to be filled, so none of it's silent)
            s.add_clip(drums, 0.0, 4.0);
            s
        }
        "beat" => {
            let mut s = Set { name: "Beat".into(), ..Set::default() };
            let drums = s.add_player("Drums", Instrument::kit());
            s.add_player("Bass", Instrument::prism(Some("Reese")));
            s.add_player("Piano", Instrument::sampler("Grand piano"));
            // (it's called a beat, so there is one: the rest is waiting to go with it)
            if let Some(p) = crate::patterns::ALL.iter().find(|p| p.part == crate::patterns::Part::Drums)
                && let Some(c) = s.add_clip(drums, 0.0, p.length())
            {
                if let Some(c) = s.clip_mut(c) {
                    (c.name, c.notes) = (p.name.into(), p.notes(None));
                }
                edit::fill_loop(&mut s, c);
            }
            s
        }
        "band" => {
            let mut s = Set { name: "Band".into(), ..Set::default() };
            for n in ["Vocal", "Guitar", "Bass", "Drums"] {
                s.add_track_of(n, Kind::Audio, Instrument::kit());
            }
            let r = s.add_track_of("Room", Kind::Return, Instrument::kit());
            s.add_device(r, "reverb");
            s.count_in = 1;
            s.metronome = true;
            // a take goes on till it's stopped
            s.looping = false;
            s
        }
        "live" => {
            let mut s = Set { name: "Live coding".into(), ..Set::default() };
            s.add_player("Drums", Instrument::kit());
            s.add_player("Bass", Instrument::prism(Some("Reese")));
            s.script = EXAMPLE.into();
            s
        }
        _ => Set::default(),
    }
}
