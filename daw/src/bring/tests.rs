// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;
use crate::model::{Hears, Launching, Modulator, Point, Route, Send, Slot};

fn other(song: Set, picked: &[u64]) -> Other {
    Other { name: song.name.clone(), song, picked: picked.to_vec(), bare: false, left: None }
}

fn named(s: &Set, name: &str) -> Track {
    s.tracks.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no {name}")).clone()
}

/// Every number in a song is its own.
fn no_two_the_same(s: &Set) {
    let clips = |t: &Track| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).map(|c| c.id).collect::<Vec<_>>();
    let mut all: Vec<u64> = s
        .tracks
        .iter()
        .flat_map(|t| {
            [vec![t.id], clips(t), t.devices.iter().map(|d| d.id).collect(), t.mods.iter().map(|m| m.id).collect()]
        })
        .flatten()
        .chain(s.sounds.iter().map(|x| x.id))
        .chain(s.scenes.iter().map(|x| x.id))
        .collect();
    let n = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), n);
    assert!(all.iter().all(|x| *x < s.next_id));
}

/// A group of a bass (with a layer) and a kick; the bass goes through a room, and ducks under the kick.
fn band() -> (Set, [u64; 5]) {
    let mut s = Set { name: "Band".into(), tempo: 100.0, ..Set::default() };
    let group = s.add_track_of("Low", Kind::Group, Instrument::kit());
    let kick = s.add_track("Kick", Instrument::kit());
    let bass = s.add_track("Bass", Instrument::prism(Some("Reese")));
    let layer = s.add_layer(bass, "Bass layer 1", Instrument::prism(None), Hears::all_of(bass)).unwrap();
    let room = s.add_track_of("Room", Kind::Return, Instrument::kit());
    s.add_device(room, "reverb").unwrap();
    let comp = s.add_device(bass, "compressor").unwrap();
    s.device_mut(comp).unwrap().sidechain = Some(kick);
    let mut lfo = Modulator::lfo(s.new_id());
    lfo.routes = vec![
        Route { target: Target::Device { device: comp, param: 0 }, depth: 0.5 },
        Route { target: Target::Send { to: room }, depth: 0.1 },
    ];
    let t = s.track_mut(bass).unwrap();
    t.sends.push(Send { to: room, level: -6.0, pre: false });
    t.mods.push(lfo);
    t.lane_mut(&Target::Device { device: comp, param: 1 }).points = vec![Point { beat: 1.0, value: 2.0, bend: 0.0 }];
    for t in [kick, bass, layer] {
        s.track_mut(t).unwrap().output = Some(group);
    }
    s.add_clip(bass, 8.0, 4.0).unwrap();
    s.add_clip(kick, 0.0, 4.0).unwrap();
    edit::tidy(&mut s);
    (s, [group, kick, bass, layer, room])
}

#[test]
fn what_points_inside_still_does() {
    let (song, [group, kick, ..]) = band();
    let mut set = Set::demo();
    let before = set.clone();
    let mut o = other(song, &[]);
    o.pick(group);
    assert!(o.picked.contains(&kick), "a group goes with what's in it");
    assert!(missed(&o.song, &o.picked).is_empty());
    let got = bring(&mut set, &o, None);
    no_two_the_same(&set);
    assert_eq!(got.tracks.len(), 5);
    assert!(!got.speed && set.tempo == before.tempo);
    // What was here is as it was.
    for t in &before.tracks {
        assert_eq!(set.track(t.id), Some(t));
    }
    // The demo has a bass, a kick or neither of its own: a name that's taken gets a number.
    let new: Vec<Track> = got.tracks.iter().map(|t| set.track(*t).unwrap().clone()).collect();
    let find = |n: &str| new.iter().find(|t| t.name.starts_with(n)).unwrap().clone();
    let (low, kick, room) = (find("Low"), find("Kick"), find("Room"));
    let bass = new.iter().find(|t| !t.mods.is_empty()).unwrap().clone();
    let mut names: Vec<_> = set.tracks.iter().map(|t| &t.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), set.tracks.len());
    assert_eq!((bass.output, kick.output, low.output), (Some(low.id), Some(low.id), None));
    let layers: Vec<_> = set.layers(bass.id).collect();
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].output, Some(low.id));
    assert_eq!(bass.sends[0].to, room.id);
    let comp = &bass.devices[0];
    assert_eq!(comp.sidechain, Some(kick.id));
    assert_eq!(bass.automation[0].target, Target::Device { device: comp.id, param: 1 });
    assert_eq!(bass.mods[0].routes[0].target, Target::Device { device: comp.id, param: 0 });
    assert_eq!(bass.mods[0].routes[1].target, Target::Send { to: room.id });
    assert_eq!(bass.clips[0].start, 8.0);
    assert_eq!(set.tracks.last().unwrap().kind, Kind::Return);
}

#[test]
fn what_isnt_brought_is_said_and_let_go() {
    let (song, [_, _, bass, _, room]) = band();
    let mut o = other(song, &[]);
    o.pick(bass);
    assert_eq!(o.picked, [bass]);
    assert_eq!(along(&o.song, &o.picked).len(), 3, "its layer and its room come too");
    assert_eq!(missed(&o.song, &o.picked), ["Compressor on Bass listens to Kick"]);
    let mut set = Set::default();
    let got = bring(&mut set, &o, None);
    // There was nothing here: it goes at the other's speed.
    assert!(got.speed && set.tempo == 100.0);
    let t = named(&set, "Bass");
    assert_eq!((t.output, t.devices[0].sidechain), (None, None));
    // Again, and the room's the one there is.
    o.bare = true;
    let got = bring(&mut set, &o, None);
    assert_eq!((got.had.len(), got.tracks.len()), (1, 2));
    assert_eq!(set.tracks.iter().filter(|t| t.kind == Kind::Return).count(), 1);
    let again = named(&set, "Bass 2");
    assert!(again.clips.is_empty() && again.automation.is_empty() && again.devices.len() == 1);
    assert_eq!(again.sends[0].to, named(&set, "Room").id);
    // One with other effects isn't the same room.
    let dev = o.song.track_mut(room).unwrap().devices[0].id;
    o.song.device_mut(dev).unwrap().params[0] = 0.9;
    bring(&mut set, &o, None);
    assert_eq!(set.tracks.iter().filter(|t| t.kind == Kind::Return).count(), 2);
    // A send that's all the way down brings nothing.
    let t = o.song.track_mut(bass).unwrap();
    (t.sends[0].level, t.mods) = (-60.0, vec![]);
    assert!(!along(&o.song, &[bass]).contains(&room));
    no_two_the_same(&set);
}

#[test]
fn recordings_come_with_their_sounds() {
    let mut song = Set { tempo: 60.0, ..Set::default() };
    let t = song.add_track_of("Voice", Kind::Audio, Instrument::kit());
    let near = song.new_id();
    song.sounds.push(Sound { id: near, name: "a".into(), path: "Recordings/a.wav".into() });
    let far = song.new_id();
    song.sounds.push(Sound { id: far, name: "b".into(), path: "/elsewhere/b.wav".into() });
    let free = song.add_clip(t, 4.0, 4.0).unwrap();
    song.clip_mut(free).unwrap().audio = Some(AudioPart { sound: near, fade_in: 1.0, ..Default::default() });
    let kept = song.add_clip(t, 12.0, 4.0).unwrap();
    song.clip_mut(kept).unwrap().audio = Some(AudioPart { sound: far, warp: Some(60.0), ..Default::default() });
    // And one in the grid, on its second row.
    song.add_scene();
    let row = song.add_scene();
    song.scenes[1].name = "Chorus".into();
    let clip = Clip { id: song.new_id(), ..song.clip(free).unwrap().1.clone() };
    song.track_mut(t).unwrap().slots.push(Slot { scene: row, clip, launch: Launching::default() });

    let mut o = Other::new(song, Path::new("/songs/old/tune.prismo"), &[]);
    assert_eq!((o.name.as_str(), o.song.sounds[0].path.as_str()), ("tune", "/songs/old/Recordings/a.wav"));
    o.pick(t);
    let mut set = Set::demo();
    set.tempo = 120.0;
    let had = set.new_id();
    set.sounds.push(Sound { id: had, name: "b".into(), path: "/elsewhere/b.wav".into() });
    let got = bring(&mut set, &o, Some(Path::new("/songs/old")));
    no_two_the_same(&set);
    let v = named(&set, "Voice");
    // Four seconds of it are eight beats here; the one that's stretched is still four beats.
    assert_eq!((v.clips[0].start, v.clips[0].length), (4.0, 8.0));
    assert_eq!((v.clips[1].start, v.clips[1].length), (12.0, 4.0));
    let part = |c: &Clip| c.audio.clone().unwrap();
    assert_eq!(part(&v.clips[0]).fade_in, 2.0);
    // The file that was here already is the same sound, and one beside the song is said from there.
    assert_eq!(part(&v.clips[1]).sound, had);
    assert_eq!(got.sounds, [part(&v.clips[0]).sound]);
    assert_eq!(set.sound(got.sounds[0]).unwrap().path, "Recordings/a.wav");
    assert_eq!(part(&v.slots[0].clip).sound, got.sounds[0]);
    assert_eq!(set.scene_at(v.slots[0].scene), Some(1));
    assert_eq!(set.scenes[1].name, "Chorus");
}

#[test]
fn choosing_goes_by_groups() {
    let (song, [group, kick, bass, ..]) = band();
    let mut o = other(song, &[]);
    assert_eq!(o.tracks().map(|t| t.id).collect::<Vec<_>>(), [group, kick, bass]);
    o.pick(group);
    o.pick(kick);
    assert_eq!(o.picked, [bass], "without one of them, it's not the group");
    o.pick(group);
    assert_eq!(o.picked.len(), 3);
    o.pick(group);
    assert!(o.picked.is_empty());
}

/// The same to the ear, wherever it's played.
#[test]
fn it_sounds_the_same() {
    let song = Set::demo();
    let picked: Vec<u64> = song.tracks.iter().filter(|t| t.kind != Kind::Return).map(|t| t.id).collect();
    let mut set = Set { master: song.master.clone(), ..Set::default() };
    bring(&mut set, &other(song.clone(), &picked), None);
    let pool = crate::pool::Pool::default();
    let (a, b) = (crate::audio::bounce(&song, &pool, 48000.0, 0.0), crate::audio::bounce(&set, &pool, 48000.0, 0.0));
    assert!(a.iter().any(|x| x.abs() > 0.05));
    let off = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(a.len() == b.len() && off < 1e-4, "{off}");
}
