// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;

/// However often notes are pasted or copied, no two are in one place.
#[test]
fn notes_do_not_pile_up() {
    for how in [Message::Paste, Message::Duplicate] {
        let mut app = App::new(Set::demo(), None, false);
        let clip = app.set.tracks[3].clips[0].id;
        let _ = app.update(Message::SelectTrack(app.set.tracks[3].id));
        let _ = app.update(Message::OpenClip(clip));
        let _ = app.update(Message::SelectNotes(vec![0, 1]));
        let _ = app.update(Message::Copy);
        for _ in 0..6 {
            let _ = app.update(how.clone());
            let n = &app.open_clip().unwrap().1.notes;
            for (i, a) in n.iter().enumerate() {
                assert!(!n[i + 1..].iter().any(|b| same_place(b, a.key, a.start)), "{how:?}: {a:?} twice");
            }
        }
        assert!(app.open_clip().unwrap().1.notes.len() > 9, "{how:?}: some were put in");
        assert!(app.status.contains("No room left"), "{how:?}: {}", app.status);
    }
    // Dragged onto another, it's said.
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let (a, b) = {
        let n = &app.open_clip().unwrap().1.notes;
        (n[0].clone(), n[1].clone())
    };
    let _ = app.update(Message::SelectNotes(vec![0]));
    let keys = b.key as i32 - a.key as i32;
    let _ = app.update(Message::MoveNotes { keys, beats: b.start - a.start, copy: false });
    assert!(app.status.contains("on top of another note"), "{}", app.status);
}
