// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;

#[test]
fn play_finds_something_to_play() {
    let mut app = App::new(Set::demo(), None, false);
    app.set.looping = false;
    for (at, from) in [(0.0, None), (15.0, None), (16.0, Some(0.0)), (90.0, Some(0.0))] {
        app.playhead = at;
        assert_eq!(app.nothing_after(), from, "from {at}");
    }
    // What's just been pasted at the end is heard, with all before it.
    let _ = app.update(Message::SelectTrack(app.set.tracks[3].id));
    let _ = app.update(Message::SelectClip(Some(app.set.tracks[3].clips[0].id)));
    for m in [Message::Copy, Message::Seek(16.0), Message::Paste] {
        let _ = app.update(m);
    }
    assert_eq!(app.nothing_after(), Some(0.0));
    // Round a loop, silence at its end is only a rest.
    (app.set.looping, app.set.loop_start, app.set.loop_end) = (true, 8.0, 40.0);
    app.playhead = 30.0;
    assert_eq!(app.nothing_after(), None);
    app.playhead = 50.0;
    assert_eq!(app.nothing_after(), Some(8.0), "back into the loop");
    // Played to its end, it stops, a little after; but not for someone who may go on.
    let mut app = App::new(Set::demo(), None, false);
    (app.set.looping, app.playing) = (false, true);
    for (at, over) in [(8.0, None), (17.0, None), (21.0, Some(0.0))] {
        app.playhead = at;
        assert_eq!(app.over(), over, "at {at}");
    }
    for hold in [
        |a: &mut App| a.set.metronome = true,
        |a: &mut App| a.recording = true,
        |a: &mut App| {
            a.set.tracks[0].arm = true;
        },
    ] {
        let mut app = App::new(Set::demo(), None, false);
        (app.set.looping, app.playing, app.playhead) = (false, true, 90.0);
        hold(&mut app);
        assert_eq!(app.over(), None);
    }
    let _ = app.update(Message::MidiIn([0x90, 60, 100]));
    let _ = app.update(Message::Tick);
    assert!(app.playing, "someone's playing along");
    app.touched = app.touched.map(|t| t - Duration::from_secs(20));
    let _ = app.update(Message::Tick);
    assert_eq!((app.playing, app.playhead), (false, 0.0), "{}", app.status);
    // What recording leaves on doesn't keep it from stopping: the letters, and the track's light.
    let mut app = App::new(Set::demo(), None, false);
    let id = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(id));
    app.set_piano(true);
    app.arm_for_piano();
    assert!(app.set.tracks[0].arm && app.piano_on());
    (app.set.looping, app.playing, app.playhead) = (false, true, 90.0);
    assert!(app.over().is_some());
    // But playing with the letters does, for as long as that goes on.
    let _ = app.piano_press(piano::Press::Note(0, true));
    let _ = app.piano_press(piano::Press::Note(0, false));
    assert_eq!(app.over(), None);
    app.touched = app.touched.map(|t| t - Duration::from_secs(20));
    assert!(app.over().is_some());
    // And what was played for the recording isn't playing along with it.
    let _ = app.piano_press(piano::Press::Note(0, true));
    let _ = app.piano_press(piano::Press::Note(0, false));
    let _ = app.update(Message::TogglePlay);
    assert!(app.touched.is_none());
    // And wherever it's put, it's in sight.
    for (from, to) in [(400.0, 0.0), (0.0, 400.0), (400.0, 90.0)] {
        app.scroll = from;
        let _ = app.update(Message::Seek(to));
        assert!(app.scroll <= to && to < app.scroll + 20.0, "{to} from {from}: {}", app.scroll);
    }
    app.scroll = 2.0;
    let _ = app.update(Message::Seek(6.0));
    assert_eq!(app.scroll, 2.0, "in sight already, nothing moves");
    // With nothing to play at all, the clock may as well run.
    let mut app = App::new(Set::default(), None, false);
    app.playhead = 8.0;
    assert_eq!(app.nothing_after(), None);
}
