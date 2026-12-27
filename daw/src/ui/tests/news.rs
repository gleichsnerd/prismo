// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;

#[test]
fn what_is_said_goes_when_it_has_been_read() {
    let mut app = App::new(Set::demo(), None, false);
    let secs = Duration::from_secs;
    let mut old = |s: &str, after: u64| {
        app.status = s.into();
        app.is_old_news(secs(after))
    };
    assert!(!old("Its notes are above", 5) && old("Its notes are above", 9));
    // Trouble's there for longer, and what isn't done yet till it is.
    assert!(!old("Couldn't open it: it's damaged", 15) && old("Couldn't open it: it's damaged", 21));
    assert!(!old("Exporting…", 500));
    // The next thing that happens takes it down, whatever that is; until then, nothing does.
    app.status = "Its notes are above".into();
    let _ = app.update(Message::Noop);
    assert!(!app.status.is_empty());
    app.said -= secs(9);
    let _ = app.update(Message::Noop);
    assert!(app.status.is_empty());
    // And what's new starts afresh, the same words or not.
    let q = || Message::Paste;
    let _ = app.update(q());
    app.said -= secs(30);
    let _ = app.update(q());
    assert!(app.status.starts_with("Nothing to paste"), "{}", app.status);
    let _ = app.update(Message::ToggleLoop);
    let _ = app.update(Message::Noop);
    assert!(!app.status.is_empty());
}
