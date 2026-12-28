// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Code that goes wrong: what's said by it, and the way to the line.

use super::*;

fn with_script(src: &str) -> App {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::UseScript(src.into()));
    app.panel = true;
    let _ = app.update(Message::ScriptRun);
    app
}

#[test]
fn the_line_thats_gone_wrong() {
    let mut app = with_script(
        "seq.tempo(120)\nseq.loop(\"a\", {every = 1}, function(t)\n  t:ply(\"Bass\", \"c3\")\nend)\ntempo(3)",
    );
    let t = app.script_trouble.clone().unwrap();
    assert_eq!((t.line, t.hint.as_deref()), (Some(5), Some("Did you mean seq.tempo?")));
    let _ = app.update(Message::CodeLine(false, 5));
    assert_eq!(app.editor.selection().as_deref(), Some("tempo(3)"));
    // One that's past the end goes to the last.
    let _ = app.update(Message::CodeLine(false, 99));
    assert_eq!(app.editor.selection().as_deref(), Some("tempo(3)"));
    // Put right, there's nothing more said of it.
    let _ = app.update(Message::UseScript("seq.tempo(120)".into()));
    let _ = app.update(Message::ScriptRun);
    assert!(app.script_trouble.is_none(), "{:?}", app.script_trouble);
    // What's typed under the console says so there, not by the script.
    let _ = app.update(Message::ReplInput("tempo(3)".into()));
    let _ = app.update(Message::ReplRun);
    assert!(app.script_trouble.is_none() && matches!(app.script_log.last(), Some(Said::Trouble(_))));
}

/// Turning it into clips says what's wrong as well, and leaves the song as it was.
#[test]
fn turned_into_clips() {
    let mut app = with_script("");
    let before = app.set.clone();
    let _ = app.update(Message::UseScript("\nseq.lop()".into()));
    let _ = app.update(Message::ScriptBake);
    assert_eq!(app.script_trouble.as_ref().and_then(|t| t.line), Some(2));
    assert_eq!(app.set.tracks, before.tracks);
}

/// A clip's code has its own lines: the first is the first that's seen.
#[test]
fn a_clips_code() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::ClipWish);
    let mut run = |code: &str| {
        app.clip_code = iced::widget::text_editor::Content::with_text(code);
        let notes = app.set.clip(clip).unwrap().1.notes.clone();
        let _ = app.update(Message::ClipRun(false));
        let now = &app.set.clip(clip).unwrap().1.notes;
        (app.clip_trouble.clone().map(|t| (t.line, t.to_string())), *now == notes)
    };
    let line = |r: &(Option<(Option<usize>, String)>, bool)| r.0.as_ref().and_then(|t| t.0);
    let bad = run("t:ply(here, \"c3\")");
    assert!(line(&bad) == Some(1) && bad.1, "{bad:?}");
    let bad = run("t:play(here, \"c3\")\nif t:chance(1) then");
    assert!(line(&bad) == Some(2) && bad.1 && bad.0.as_ref().unwrap().1.contains("end missing"), "{bad:?}");
    // A slip's said, and the notes are there.
    let slip = run("\nt:play(here, \"c3\", {velocity = 1})\n-- done");
    assert!(line(&slip) == Some(2) && !slip.1, "{slip:?}");
    let good = run("t:play(here, \"d3\")");
    assert!(good.0.is_none() && !good.1, "{good:?}");
}

/// Each sound there is to choose is known for one, and so is all of a song that's written as code.
#[test]
fn whats_right_isnt_called_wrong() {
    let mut w = crate::script::runtime();
    for sound in choices() {
        w.run(&format!("host.add(\"One\", {sound:?})"), "script").unwrap();
        assert_eq!(w.take_log(), [], "{sound}");
    }
    let src: String = crate::script::describe(&Set::demo()).into_iter().map(|(_, b)| b + "\n").collect();
    let mut back = Set::default();
    assert_eq!(crate::script::bake(&mut back, &src, 0.0, 0.0).unwrap(), []);
    for (name, src) in SCRIPTS {
        let mut set = Set::demo();
        let said = crate::script::bake(&mut set, src, 0.0, 16.0).unwrap();
        assert!(!said.iter().any(|s| matches!(s, Said::Trouble(_))), "{name}: {said:?}");
    }
    // And the reference's examples, with everything as it is here.
    for e in wish::reference::SECTIONS.iter().flat_map(|s| s.entries) {
        let mut set = Set::demo();
        let said = crate::script::bake(&mut set, e.example, 0.0, 16.0).unwrap_or_else(|t| panic!("{}: {t}", e.how));
        assert!(
            e.how.starts_with("seq.stop") || !said.iter().any(|s| matches!(s, Said::Trouble(_))),
            "{}: {said:?}",
            e.how
        );
    }
}
