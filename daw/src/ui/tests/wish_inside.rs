// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a script does to a song's clips and effects, undone.

use super::*;

#[test]
fn a_clip_a_script_took_out_comes_back() {
    let mut app = App::new(Set::demo(), None, false);
    let before = app.set.clone();
    let _ = app.update(Message::ReplInput(
        "local b = host.track('Bass') b:clips()[1]:remove() b:device('reverb').decay = 2".into(),
    ));
    let _ = app.update(Message::ReplRun);
    assert_ne!(app.set.tracks, before.tracks);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks, before.tracks);
    assert_eq!(app.set.master, before.master);
}
