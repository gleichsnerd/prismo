// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Find: asking for things in everyday words.

use super::*;

/// The ready-made parts are found by what they are and what they're called.
#[test]
fn ready_made_by_asking() {
    let mut app = App::new(Set::default(), None, false);
    for (asked, want) in [("held chords", "Held chords"), ("reggaeton", "Reggaeton"), ("rock beat", "Classic rock")] {
        let found = prismo_daw::ui::palette::matches(&app, asked);
        assert!(found[0].0.contains(want), "{asked}: {:?}", found[0].0);
        let _ = app.update(found[0].2.clone());
        assert!(app.set.tracks.iter().any(|t| t.clips.iter().any(|c| c.name == want)));
    }
}

/// What somebody new would type, and a word that has to be in the first few things found.
#[test]
fn find_knows_everyday_words() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    for e in prismo_daw::ui::early::Early::ALL {
        let _ = app.update(Message::Early(e, true));
    }
    let mut lost = vec![];
    for (asked, want) in [
        ("mp3", "xport"),
        ("share", "xport"),
        ("echo", "Delay"),
        ("slow down", "Slower"),
        ("faster", "Faster"),
        ("speed", "empo"),
        ("click", "etronome"),
        ("record", "ecord"),
        ("microphone", "udio track"),
        ("sing", "udio track"),
        ("piano", "piano"),
        ("drums", "Drums: go to the track"),
        ("delete track", "Delete the track"),
        ("remove", "Delete"),
        ("louder", "turn Pad up"),
        ("quieter", "turn Pad down"),
        ("volume", "Volume: how loud Pad is"),
        ("repeat", "oop"),
        ("copy", "Copy"),
        ("undo", "Undo"),
        ("oops", "Undo"),
        ("help", "Help"),
        ("tutorial", "First steps"),
        ("dark mode", "Dark"),
        ("light mode", "Light"),
        ("headphones", "Setup"),
        ("no sound", "Setup"),
        ("speakers", "Setup"),
        ("settings", "Setup"),
        ("save", "Save"),
        ("open", "Open"),
        ("ableton", "Live"),
        ("midi keyboard", "eyboard"),
        ("cut", "Split"),
        ("room", "Reverb"),
        ("reverb", "Reverb"),
        ("mute", "Mute Pad"),
        ("start over", "New"),
        ("shortcuts", "Keyboard shortcuts"),
        ("video", "film"),
        ("autotune", "In tune"),
        ("vocals", "udio track"),
        ("zoom", "whole song"),
        ("how do i record my voice", "udio track"),
        ("equalizer", "EQ"),
        ("crackle", "Buffer"),
        ("solo", "Hear only"),
        ("stems", "separately"),
    ] {
        let found = prismo_daw::ui::palette::matches(&app, asked);
        let top: Vec<String> = found.iter().take(5).map(|f| f.0.clone()).collect();
        if !top.iter().any(|n| n.contains(want)) {
            lost.push(format!("{asked:?} wants {want:?}: {top:?}"));
        }
    }
    assert!(lost.is_empty(), "{} not found:\n{}", lost.len(), lost.join("\n"));
}

/// The commands Find gained do what they say.
#[test]
fn find_turns_things_up_and_faster() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    let (vol, tempo) = (app.set.tracks[0].volume, app.set.tempo);
    for asked in ["quieter", "faster", "mute pad"] {
        let m = prismo_daw::ui::palette::matches(&app, asked)[0].2.clone();
        let _ = app.update(m);
    }
    assert!((app.set.tracks[0].volume - (vol - 3.0)).abs() < 0.01);
    assert!((app.set.tempo - (tempo + 5.0)).abs() < 0.01);
    assert!(app.set.tracks[0].mute);
    let quiet = app.set.tracks[0].volume;
    let m = prismo_daw::ui::palette::matches(&app, "louder")[0].2.clone();
    let _ = app.update(m);
    assert!(app.set.tracks[0].volume > quiet);
    let m = prismo_daw::ui::palette::matches(&app, "slow down")[0].2.clone();
    let _ = app.update(m);
    assert!((app.set.tempo - tempo).abs() < 0.01);
}

/// Slips of the fingers are forgiven, and Find never comes up empty.
#[test]
fn find_forgives_and_never_gives_up() {
    use prismo_daw::ui::palette::{How, find};
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    for (asked, want) in [
        ("revreb", "Reverb"),
        ("expotr", "Export"),
        ("metranome", "Metronome"),
        ("compresser", "Compressor"),
        ("recrod", "Record"),
    ] {
        let (of, how) = find(&app, asked);
        assert!(how == How::Near && of.iter().any(|f| f.0.contains(want)), "{asked}: {of:?}");
    }
    // What's called that comes before what only mentions it.
    for asked in ["compresser", "compressor"] {
        assert!(find(&app, asked).0[0].0.starts_with("Add Compressor"), "{asked}");
    }
    // Most of what was asked.
    let (of, how) = find(&app, "reverb zzzz");
    assert!(how == How::Near && of[0].0.contains("Reverb"), "{of:?}");
    // A right spelling isn't guessed at.
    assert_eq!(find(&app, "reverb").1, How::Found);
    let (of, how) = find(&app, "qqqq");
    assert!(how == How::Lost && of[0].0.contains("in Browse") && of[1].0.starts_with("First steps"), "{of:?}");
    let _ = app.update(Message::OpenPalette);
    let _ = app.update(Message::PaletteQuery("compresser".into()));
    shot(&app, "find-near");
    let _ = app.update(Message::PaletteQuery("qqqq".into()));
    shot(&app, "find-lost");
}

/// What's found is done, or says what it needs: nothing that's picked just does nothing. What's for notes
/// opens the chosen track's.
#[test]
fn whats_found_does_something() {
    let ask = |q: &str, open: bool| {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Template("beat".into()));
        let _ = app.update(Message::ReadyMade(app.set.tracks[1].id));
        if !open {
            let _ = app.update(Message::SelectClip(None));
            let _ = app.update(Message::CloseEditor);
        }
        app.status.clear();
        let was = app.set.clone();
        let _ = app.update(Message::OpenPalette);
        let _ = app.update(Message::PaletteQuery(q.into()));
        let _ = app.update(Message::PaletteRun(0));
        (app.status.clone(), app.set != was, app.open)
    };
    for open in [true, false] {
        for q in ["sounds robotic", "legato", "transpose", "quantize"] {
            let (said, changed, clip) = ask(q, open);
            assert!(!said.is_empty() && changed && clip.is_some(), "{q} {open}: {said}");
        }
        for (q, says) in [
            ("note louder", "Each line at the bottom"),
            ("volume slowly up", "Click the volume line under Bass"),
            ("play backwards", "There are no recordings"),
            ("step input", "Play a key"),
            ("notes into the scale", ""),
        ] {
            let (said, _, _) = ask(q, open);
            assert!(!said.is_empty() && said.starts_with(says), "{q} {open}: {said}");
        }
    }
}

/// One press of Escape puts Find away, though it's being written in.
#[test]
fn one_escape_is_enough() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::OpenPalette);
    drive(&mut app, |ui| {
        ui.click(iced_test::selector::id("palette")).unwrap();
        ui.typewrite("sil");
    });
    assert_eq!(app.palette.as_ref().unwrap().0, "sil");
    drive(&mut app, |ui| {
        ui.click(iced_test::selector::id("palette")).unwrap();
        ui.tap_key(iced::keyboard::key::Named::Escape);
    });
    assert!(app.palette.is_none());
}

/// What someone new would type comes to what they'd want.
#[test]
fn find_knows_what_people_ask() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let mut lost = vec![];
    for (asked, want) in [
        ("make it faster", "Faster"),
        ("slow down song", "Slower"),
        ("double speed", "Faster"),
        ("make drums louder", "Louder: turn Drums up"),
        ("turn down bass", "Quieter: turn Bass down"),
        ("change pitch of voice", "Add In tune"),
        ("fade out", "Change a recording"),
        ("crossfade", "Change a recording"),
        ("play backwards", "Change a recording"),
        ("reverse", "Change a recording"),
        ("trim", "Change a recording"),
        ("rename", "Rename the track"),
        ("change color", "Colour the track"),
        ("move track", "Move the track"),
        ("count in", "Swing, count-in"),
        ("chord", "Add Chord"),
        ("arpeggiator", "Add Arpeggiator"),
        ("sidechain", "Add Compressor"),
        ("automate volume", "Draw changes to the track's volume"),
        ("stereo", "Add Utility"),
        ("3/4", "Add a time signature"),
        ("waltz", "Add a time signature"),
        ("violin", "New track: Lead · Violin"),
        ("808", "New track: Drum kit"),
        ("kick", "New track: Drum kit"),
        ("record my voice", "Add an audio track"),
        ("install plugin", "Look for plugins"),
        ("vst", "Look for plugins"),
        ("midi learn", "Tie a knob"),
        ("connect keyboard", "Setup"),
        ("save as mp3", "Export the song"),
        ("spotify", "Export the song"),
        ("verse", "Name a part"),
        ("quit", "Close Prismo"),
        ("make my own sound", "Studio"),
        ("crash recover", "History"),
        // Said the way it's said, where the words alone would mislead.
        ("too quiet", "Louder"),
        ("it's too loud", "Quieter"),
        ("no sound", "Setup"),
        ("i can't hear anything", "Setup"),
        ("it crackles", "Buffer"),
        ("delay when i play", "Buffer"),
        ("make it longer", "Make it a song"),
        ("make a beat", "Ready-made"),
        ("chord progression", "Ready-made"),
        ("fade out ending", "Fade out the end"),
        ("fade in", "Draw changes"),
        ("add intro", "Make room"),
        ("move everything later", "Make room"),
        ("stop looping", "Loop on or off"),
        ("loop a clip", "Loop this clip"),
        ("where is my song saved", "Show where"),
        ("mute everything else", "Hear only"),
        ("microphone", "Add an audio track"),
        ("midi keyboard not working", "Setup"),
        ("use my own sample", "Import audio"),
        ("make it sound like a church", "Add Reverb"),
        ("zoom in", "Zoom in"),
        ("muddy", "Add Parametric EQ"),
        ("remove the first bar", "Take out the first bar"),
        ("too much echo", "Sound and effects"),
        ("cut out a mistake", "Change a recording"),
        ("add bass", "New track: Bass"),
        ("add hi hats", "Add a drum track"),
        ("what key is this", "Tempo, key"),
        ("change instrument", "Find a sound"),
        ("tune my guitar", "Add Tuner"),
        ("slow down without changing pitch", "Slower"),
        ("make it professional", "Make the whole song sound finished"),
        ("master", "Make the whole song sound finished"),
        ("cpu", "Freeze"),
        ("how do i start", "First steps"),
        ("bass is too quiet", "Louder: turn Bass"),
    ] {
        let found = prismo_daw::ui::palette::matches(&app, asked);
        let top: Vec<String> = found.iter().take(3).map(|f| f.0.clone()).collect();
        if !top.iter().any(|n| n.starts_with(want)) {
            lost.push(format!("{asked:?} wants {want:?}: {top:?}"));
        }
    }
    assert!(lost.is_empty(), "{} not found:\n{}", lost.len(), lost.join("\n"));
    // And what isn't there to do may be the name of a sound.
    let m = prismo_daw::ui::palette::matches(&app, "zither").iter().find(|m| m.0.contains("Browse")).unwrap().2.clone();
    let _ = app.update(m);
    assert_eq!((app.tab, app.browse_query.as_str()), (prismo_daw::ui::Tab::Browse, "zither"));
}

/// What's wrong with a voice, or a song that isn't finished, is put right from Find.
#[test]
fn find_puts_a_voice_right() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let voice = app.track.unwrap();
    app.set.track_mut(voice).unwrap().name = "Vocals".into();
    let first = |app: &App, q: &str| prismo_daw::ui::palette::matches(app, q)[0].clone();
    assert_eq!(first(&app, "vocals too quiet").0, "Louder: turn Vocals up");
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let f = first(&app, "my voice sounds bad");
    assert_eq!(f.0, "Clear voice: ready-made effects for Vocals");
    let _ = app.update(f.2);
    assert!(app.track == Some(voice) && app.set.track(voice).unwrap().devices.len() == 3);
    app.panel = false;
    let _ = app.update(first(&app, "make it sound professional").2);
    assert!(app.set.master.devices.len() == 2 && app.panel && app.tab == Tab::Devices);
    assert!(app.status.starts_with("Finished song is on Master") && app.status.contains("None"), "{}", app.status);
    drive(&mut app, |ui| {
        ui.click("None").unwrap();
    });
    assert!(app.set.master.devices.is_empty() && app.status.contains("The song sounds as it was"), "{}", app.status);
    let f = first(&app, "delete a section");
    assert!(f.0.starts_with("Take out"), "{}", f.0);
}

/// Tracks, clips, knobs, effects, settings and bars are found by name, beside what can be done.
#[test]
fn find_goes_to_places() {
    use prismo_daw::ui::palette::matches;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let mut lost = vec![];
    for (asked, want) in [
        ("bass", "Bass: go to the track"),
        ("drums", "Drums: go to the track"),
        ("line", "Line: a clip on Bass"),
        ("brightness", "Brightness: on Pad's sound"),
        ("bass brightness", "Brightness: on Bass's sound"),
        ("volume", "Volume: how loud Pad is"),
        ("bass volume", "Volume: how loud Bass is"),
        ("sample rate", "Sample rate: a setting"),
        ("bar 3", "Go to bar 3"),
        ("3", "Go to bar 3"),
        // What's to be done still comes first where that's what was said.
        ("record", "Record"),
        ("mute bass", "Mute Bass"),
        ("add reverb", "Add Reverb"),
        // The Studio's dials.
        ("twist", "Twist: Wave A in the Studio, on Pad"),
        ("bass twist", "Twist: Wave A in the Studio, on Bass"),
        ("hold shape", "Hold: Shape in the Studio, on Pad"),
        ("tape wobble", "Wobble: Tape in the Studio"),
    ] {
        let top: Vec<String> = matches(&app, asked).iter().take(3).map(|f| f.0.clone()).collect();
        if !top[0].starts_with(want) {
            lost.push(format!("{asked:?} wants {want:?}: {top:?}"));
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
    // How a knob is now is beside it.
    let volume = matches(&app, "volume")[0].clone();
    assert!(volume.1.ends_with(" dB"), "{volume:?}");
    let _ = app.update(Message::OpenPalette);
    let _ = app.update(Message::PaletteQuery("bright".into()));
    shot(&app, "find-places");
}

/// In the Studio, its dials are what's meant first, and the one that's gone to is lit.
#[test]
fn find_has_the_studios_dials_first_there() {
    use prismo_daw::ui::palette::matches;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let _ = app.update(Message::SetView(View::Studio));
    for (asked, want) in [("brightness", "Brightness: Light"), ("room", "Room: Space"), ("speed", "Speed: Motion")] {
        let first = matches(&app, asked)[0].0.clone();
        assert!(first.starts_with(want), "{asked}: {first}");
    }
    let _ = app.update(Message::OpenPalette);
    let _ = app.update(Message::PaletteQuery("twist".into()));
    shot(&app, "find-dial");
}
