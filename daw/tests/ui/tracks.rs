// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Tracks: naming, moving, grouping and clearing them away.

use super::*;

#[test]
fn a_tracks_name_picks_it_and_a_double_click_renames_it() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    drive(&mut app, |ui| {
        ui.click("Bass").unwrap();
    });
    assert_eq!((app.track, app.renaming), (Some(bass), None));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "sound-synth");
    let _ = app.update(Message::Rename(Some(bass)));
    let _ = app.update(Message::RenameTrack(bass, "Low".into()));
    let _ = app.update(Message::RenameTrack(bass, "Low end".into()));
    // Going to another track is an end to it, and the whole of it is one step to undo.
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::SelectTrack(drums));
    assert_eq!((app.renaming, app.set.tracks[1].name.as_str()), (None, "Low end"));
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks[1].name, "Bass");
    let _ = app.update(Message::SelectTrack(drums));
    shot(&app, "sound-drums");
}

/// Delete, with a track just clicked: an empty one goes; one with music on it doesn't, and it says what to do.
#[test]
fn delete_for_a_track() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, prismo_daw::model::Instrument::sampler("Grand piano")));
    let (full, bare) = (app.set.tracks[0].id, app.track.unwrap());
    let has = |app: &App, id| app.set.track(id).is_some();
    let _ = app.update(Message::SelectTrack(full));
    key(&mut app, "Delete");
    assert!(has(&app, full) && app.status.contains("has music on it"), "{}", app.status);
    let _ = app.update(Message::SelectTrack(bare));
    key(&mut app, "Delete");
    assert!(!has(&app, bare) && app.status.starts_with("Deleted Grand piano"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert!(has(&app, bare));
    // The last clip on a track, and pressed once too often: the track stays.
    let _ = app.update(Message::AddMarker(0.0));
    let made = app.set.tracks.iter().find(|t| t.id == full).unwrap().clips.iter().map(|c| c.id).collect::<Vec<_>>();
    let _ = app.update(Message::SelectTrack(full));
    let _ = app.update(Message::SelectClips(made));
    key(&mut app, "Delete");
    assert!(app.set.track(full).unwrap().clips.is_empty());
    key(&mut app, "Delete");
    assert!(has(&app, full) && app.status.starts_with("Nothing's chosen"), "{}", app.status);
}

/// Who's silenced is on show for as long as they are, in a small window too.
#[test]
fn silenced_tracks_are_on_show() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Solo(app.set.tracks[1].id));
    shot(&app, "hushed");
    let _ = app.update(Message::Resized(Size::new(1100.0, 700.0)));
    {
        let mut ui = Simulator::with_size(settings(), Size::new(1100.0, 700.0), app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/little-hushed-tiny-skia.png");
        let _ = std::fs::remove_file(&file);
        assert!(snap.matches_image(file.with_file_name("little-hushed.png")).unwrap());
        let _ = ui.click("Only Bass is heard. Hear all").expect("the notice");
        assert!(ui.into_messages().any(|m| matches!(m, Message::HearAll)));
    }
}

/// A track that's made where it can't be seen is brought into sight, and one that can be leaves the view be.
#[test]
fn a_new_track_is_shown() {
    use iced_test::futures::futures::{FutureExt, StreamExt};
    // A scroll's asked of the widgets themselves.
    let moves = |app: &mut App, m: Message| {
        let Some(mut s) = iced_test::runtime::task::into_stream(app.update(m)) else { return false };
        let mut any = false;
        while let Some(Some(a)) = s.next().now_or_never() {
            any |= matches!(a, iced_test::runtime::Action::Widget(_));
        }
        any
    };
    let piano = || Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano"));
    let mut app = App::new(Set::demo(), None, false);
    assert!(!moves(&mut app, piano()), "there's room for a fifth");
    for _ in 0..6 {
        let _ = app.update(piano());
    }
    assert!(moves(&mut app, piano()), "a twelfth is below");
    let last = app.track.unwrap();
    assert!(moves(&mut app, Message::DuplicateTrack(last)));
    let first = app.set.tracks[0].id;
    let _ = app.update(Message::LanesScrolled(600.0));
    assert!(moves(&mut app, Message::SelectTrack(first)));
}

/// Playing a track that can't be heard says why.
#[test]
fn playing_a_muted_track_says_so() {
    use prismo_daw::ui::piano::Press;
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::TogglePiano);
    let play = |app: &mut App| {
        app.status.clear();
        let _ = app.update(Message::Piano(Press::Note(0, true)));
        let _ = app.update(Message::Piano(Press::Note(0, false)));
        app.status.clone()
    };
    assert_eq!(play(&mut app), "");
    let _ = app.update(Message::Mute(pad));
    assert_eq!(play(&mut app), "Pad is muted, so what you play is silent");
    let _ = app.update(Message::Mute(pad));
    let _ = app.update(Message::Solo(bass));
    assert_eq!(play(&mut app), "Only Bass is heard, so what you play is silent");
    let _ = app.update(Message::HearAll);
    assert_eq!(play(&mut app), "");
    // And on a keyboard that's plugged in.
    let keyboard = |app: &mut App| {
        app.status.clear();
        let _ = app.update(Message::MidiIn([0x90, 60, 100]));
        app.status.clone()
    };
    assert_eq!(keyboard(&mut app), "");
    let _ = app.update(Message::Mute(pad));
    assert_eq!(keyboard(&mut app), "Pad is muted, so what you play is silent");
    // It goes to the one with Rec lit, whichever's chosen.
    let _ = app.update(Message::Arm(bass));
    assert_eq!(keyboard(&mut app), "");
    let _ = app.update(Message::Mute(bass));
    assert_eq!(keyboard(&mut app), "Bass is muted, so what you play is silent");
    let _ = app.update(Message::Arm(bass));
    let _ = app.update(Message::AddTrack(Kind::Audio, prismo_daw::model::Instrument::kit()));
    assert!(keyboard(&mut app).contains("nowhere to go"), "{}", app.status);
}

/// A track's dragged up or down by its header, as one step; and a click only picks it.
#[test]
fn tracks_are_dragged_into_place() {
    let mut app = App::new(Set::demo(), None, false);
    let was = app.set.clone();
    let names = |app: &App| app.set.tracks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let head = |lane: usize| Point::new(60.0, row_y(lane) - 22.0);
    let press_at = |app: &mut App, p: Point| drive(app, |ui| press(ui, p));
    let over = |app: &mut App, p: Point| {
        drive(app, |ui| {
            ui.point_at(p);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        })
    };
    // A click
    press_at(&mut app, head(1));
    drive(&mut app, |ui| release(ui, head(1)));
    assert!(app.set == was && app.carry.is_none() && app.track == Some(was.tracks[1].id));
    // The first, down to the third.
    press_at(&mut app, head(0));
    over(&mut app, head(1));
    over(&mut app, head(2));
    shot(&app, "track-carried");
    drive(&mut app, |ui| release(ui, head(2)));
    assert_eq!(names(&app), ["Bass", "Drums", "Pad", "Keys"]);
    assert!(app.carry.is_none() && app.status.starts_with("Moved"), "{}", app.status);
    // Over the master, it's the last of the tracks.
    press_at(&mut app, head(0));
    over(&mut app, head(4));
    drive(&mut app, |ui| release(ui, head(4)));
    assert_eq!(names(&app), ["Drums", "Pad", "Keys", "Bass"]);
    let _ = app.update(Message::Undo);
    assert_eq!(names(&app), ["Bass", "Drums", "Pad", "Keys"]);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
}

/// Whatever's let go of from Browse, one Undo has it all back.
#[test]
fn a_drop_is_one_step() {
    use prismo_daw::{preview::Hear, ui::View};
    let sound = std::sync::Arc::new(prismo_daw::pool::Audio::new(vec![0.1; 96000]));
    for view in [View::Arrange, View::Clips] {
        for what in [Hear::Sound("Real · Marimba".into()), Hear::Pattern(0), Hear::File("words.wav".into())] {
            for on in [Some(0), Some(2), None] {
                let mut app = App::new(Set::demo(), None, false);
                let _ = app.update(Message::SetView(view));
                let was = app.set.clone();
                let on = on.map(|i: usize| app.set.tracks[i].id);
                let _ = app.update(Message::PickUp(what.clone()));
                let _ =
                    app.update(if view == View::Clips { Message::DropIn(on, 3) } else { Message::DropOn(on, 20.0) });
                if matches!(what, Hear::File(_)) {
                    let _ = app.update(Message::AudioLoaded(vec![("words.wav".into(), Ok(sound.clone()))]));
                }
                assert_ne!(app.set, was, "{view:?} {what:?} {on:?}");
                let _ = app.update(Message::Undo);
                assert!(app.set == was, "{view:?} {what:?} {on:?}: more than one step");
            }
        }
    }
}

/// Groups are like folders: tracks are dragged in and out, and one takes its own along.
#[test]
fn tracks_are_dragged_into_a_group() {
    let mut app = App::new(Set::demo(), None, false);
    let list = |app: &App| {
        let one =
            |t: &prismo_daw::model::Track| if t.output.is_some() { format!("({})", t.name) } else { t.name.clone() };
        app.set.tracks.iter().map(one).collect::<Vec<_>>().join(" ")
    };
    let carry = |app: &mut App, from: usize, to: &[usize]| {
        // By the name: the buttons are to its right.
        let head = |lane: usize| Point::new(70.0, row_y(lane) - 22.0);
        drive(app, |ui| press(ui, head(from)));
        for l in to {
            drive(app, |ui| {
                ui.point_at(head(*l));
                ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: head(*l) })]);
            });
        }
        let last = head(*to.last().unwrap());
        drive(app, |ui| release(ui, last));
    };
    // A new group's where the chosen track was, with it inside.
    let _ = app.update(Message::SelectTrack(app.set.tracks[1].id));
    let _ = app.update(Message::AddTrack(Kind::Group, Instrument::kit()));
    assert_eq!(list(&app), "Pad Group (Bass) Drums Keys");
    let was = app.set.clone();
    carry(&mut app, 3, &[2]);
    assert_eq!(list(&app), "Pad Group (Drums) (Bass) Keys");
    assert!(app.status.starts_with("Moved into Group"), "{}", app.status);
    shot(&app, "grouped");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
    // The group itself, with what's in it, to the top.
    carry(&mut app, 1, &[0]);
    assert_eq!(list(&app), "Group (Bass) Pad Drums Keys");
    // The first in it, out over the top.
    carry(&mut app, 1, &[0]);
    assert_eq!(list(&app), "Bass Group Pad Drums Keys");
    // In by the list of where it goes, and the group deleted from round it.
    let (bass, group) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::Output(app.set.tracks[4].id, "Group".into()));
    let _ = app.update(Message::Output(bass, "Group".into()));
    assert_eq!(list(&app), "Group (Keys) (Bass) Pad Drums");
    let _ = app.update(Message::MoveTrack(bass, 1));
    assert_eq!(list(&app), "Group (Keys) Pad Bass Drums");
    let _ = app.update(Message::RemoveTrack(group));
    assert_eq!(list(&app), "Keys Pad Bass Drums");
    assert!(app.status.contains("not the tracks in it"), "{}", app.status);
}

/// A group that's silent is why what's in it is, and one that's folded away isn't holding what's chosen.
#[test]
fn a_silent_group_is_the_reason() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let _ = app.update(Message::AddTrack(Kind::Group, Instrument::kit()));
    let g = app.set.tracks[0].id;
    for t in app.set.tracks.iter().skip(2).map(|t| t.id).collect::<Vec<_>>() {
        let _ = app.update(Message::Output(t, "Group".into()));
    }
    assert_eq!(app.hushed(), None);
    let _ = app.update(Message::Mute(g));
    assert_eq!(app.hushed().as_deref(), Some("Every track is muted"));
    let _ = app.update(Message::HearAll);
    assert!(app.hushed().is_none() && !app.set.track(g).unwrap().mute);
    let _ = app.update(Message::Volume(g, -60.0));
    assert_eq!(app.hushed().as_deref(), Some("Every track is turned all the way down"));
    let _ = app.update(Message::HearAll);
    assert_eq!(app.hushed(), None);
    let pad = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::Fold(g));
    assert_eq!(app.track, Some(g));
}

/// A track frozen sounds as it did, is beside what it was made from, and is one step to undo.
#[test]
fn freezing_keeps_the_sound() {
    use iced_test::futures::futures::StreamExt;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[1].id));
    let _ = app.update(Message::AddTrack(Kind::Group, Instrument::kit()));
    let bass = app.set.tracks[2].id;
    let loud = |app: &App| -> Vec<f32> {
        let mut s = app.set.clone();
        s.looping = false;
        prismo_daw::audio::bounce(&s, &app.pool, app.rate, 0.0)
    };
    let before = loud(&app);
    // An audio track that's chosen has nothing to do with it.
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let audio = app.set.tracks.last().unwrap().clone();
    let was = app.set.clone();
    let mut next = vec![Message::Freeze(bass)];
    while let Some(m) = next.pop() {
        let task = app.update(m);
        if let Some(s) = iced_test::runtime::task::into_stream(task) {
            let all: Vec<_> = iced_test::futures::futures::executor::block_on(s.collect());
            for a in all.into_iter().rev() {
                if let iced_test::runtime::Action::Output(m) = a {
                    next.push(m);
                }
            }
        }
    }
    let names: Vec<_> = app.set.tracks.iter().map(|t| (t.name.as_str(), t.mute, t.output.is_some())).collect();
    assert_eq!(
        names[..4],
        [("Pad", false, false), ("Group", false, false), ("Bass", true, true), ("Bass (frozen)", false, false)]
    );
    assert!(app.status.starts_with("Bass is a recording now"), "{}", app.status);
    let after = loud(&app);
    let n = before.len().min(after.len());
    let far = before[..n].iter().zip(&after[..n]).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    let peak = before.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert_eq!(app.set.track(audio.id), Some(&audio));
    assert!(far < peak * 0.05, "{far} of {peak}");
    let mut steps = 0;
    while app.set != was && steps < 5 {
        let _ = app.update(Message::Undo);
        steps += 1;
    }
    assert_eq!(steps, 1);
}

/// A track's deleted with its layers, which would be silent without it.
#[test]
fn layers_go_with_their_track() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::AddLayer(bass));
    let layer = app.set.tracks[2].id;
    let was = app.set.clone();
    let _ = app.update(Message::Mute(bass));
    assert!(app.set.muted(layer));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::TrackHold(layer));
    let _ = app.update(Message::TrackOver(app.set.tracks[0].id));
    assert!(app.status.contains("stays under it") && app.set == was, "{}", app.status);
    let _ = app.update(Message::TrackDrop);
    let _ = app.update(Message::RemoveTrack(bass));
    assert!(app.set.tracks.len() == 3 && app.status.starts_with("Deleted Bass and its layer"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    let _ = app.update(Message::RemoveTrack(layer));
    assert!(app.set.tracks.len() == 4 && app.set.track(bass).is_some());
}

/// Tracks added one after another leave room for each other.
#[test]
fn new_tracks_leave_room() {
    let mut app = App::new(prismo_daw::ui::template("beat"), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Warm pad"))));
    for t in app.set.tracks.iter().filter(|t| t.kind == Kind::Instrument) {
        assert_eq!(t.volume, prismo_daw::model::ROOM, "{}", t.name);
    }
}

/// A layer that's frozen goes beside the sound it's a layer of, not in among its other layers.
#[test]
fn freezing_a_layer() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddLayer(pad));
    let _ = app.update(Message::AddLayer(pad));
    let layers: Vec<u64> = app.set.layers(pad).map(|t| t.id).collect();
    // One that has something of its own to freeze.
    let c = app.set.add_clip(layers[0], 0.0, 4.0).unwrap();
    app.set.clip_mut(c).unwrap().notes.push(prismo_daw::model::Note { key: 60, length: 1.0, ..Default::default() });
    let _ = app.update(Message::Freeze(layers[0]));
    let order: Vec<u64> = app.set.tracks.iter().map(|t| t.id).collect();
    assert_eq!(order[..3], [pad, layers[0], layers[1]]);
    assert!(app.set.tracks[3].name.ends_with("(frozen)"), "{}", app.set.tracks[3].name);
}

/// With more tracks than fit, the one that's chosen is in sight on whichever screen's gone to, and
/// nothing's under a scrollbar.
#[test]
fn many_tracks_stay_in_reach() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let first = app.track.unwrap();
    for _ in 0..11 {
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Pluck"))));
    }
    for v in [View::Mixer, View::Clips] {
        let _ = app.update(Message::SetView(v));
        assert!(app.chosen_at().unwrap() > 300.0, "{v:?}: {:?}", app.chosen_at());
    }
    let last = app.track;
    app.track = Some(first);
    for v in [View::Mixer, View::Clips] {
        let _ = app.update(Message::SetView(v));
        assert_eq!(app.chosen_at(), Some(0.0), "{v:?}");
    }
    app.track = last;
    let _ = app.update(Message::SetView(View::Stage));
    shot(&app, "stage-of-many");
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "mixer-of-many");
}
