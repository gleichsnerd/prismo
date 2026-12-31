// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors

use super::*;

#[test]
fn saves_and_loads() {
    let s = Set::demo();
    let back = Set::from_json(&s.to_json()).unwrap();
    assert_eq!(s, back);
    assert_eq!(back.tracks.len(), 4);
    assert_eq!(back.length(), 16.0);
}

#[test]
fn refuses_a_newer_format() {
    let mut s = Set::demo();
    s.version = FORMAT_VERSION + 1;
    assert!(Set::from_json(&s.to_json()).is_err());
    assert!(Set::from_json("{ not json").is_err());
}

#[test]
fn undo_and_redo() {
    let mut h = History::default();
    let a = Set::default();
    let mut b = a.clone();
    b.tempo = 90.0;
    h.push(a.clone());
    assert_eq!(h.undo(&b).unwrap(), a);
    assert_eq!(h.redo(&a).unwrap(), b);
    assert!(!h.can_redo());
}

#[test]
fn ids_and_clips() {
    let mut s = Set::default();
    let t = s.add_track("A", Instrument::kit());
    let c = s.add_clip(t, 4.0, 4.0).unwrap();
    assert_ne!(t, c);
    assert_eq!(s.clip(c).unwrap().0.id, t);
    assert_eq!(s.length(), 8.0);
    assert_eq!(s.seconds(4.0), 2.0);
}

#[test]
fn snapshots_bring_a_mix_back() {
    let mut s = Set::demo();
    let bass = s.tracks[1].id;
    let d = s.add_device(bass, "delay").unwrap();
    let snap = s.snapshot("Verse");
    let t = s.track_mut(bass).unwrap();
    t.volume = -30.0;
    t.mute = true;
    t.devices[0].on = false;
    t.devices[0].params[0] = 0.9;
    s.master.volume = -6.0;
    s.recall(&snap);
    let t = s.track(bass).unwrap();
    assert_eq!((t.volume, t.mute, t.devices[0].on), (snap.tracks[1].volume, false, true));
    assert_eq!(t.devices[0].id, d);
    assert_eq!(t.devices[0].params, snap.tracks[1].devices[0].2);
    assert_eq!(s.master.volume, 0.0);
}

/// A layer's a new track, and the shared effects are left as they were.
#[test]
fn a_layer_beside_a_shared_effect() {
    let mut s = Set::demo();
    let fx = s.add_track_of("Reverb", Kind::Return, Instrument::kit());
    let was = s.track(fx).cloned();
    let of = s.tracks[0].id;
    let l = s.add_layer(of, "l", Instrument::kit(), Hears::all_of(of)).unwrap();
    assert_eq!((s.track(fx).cloned(), s.tracks.len(), s.tracks[1].id), (was, 6, l));
}
