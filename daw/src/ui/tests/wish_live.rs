// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Code as it's used: mistakes that are found as it's written, notes that light up as they play, and numbers that are
//! turned.

use super::live::{Turn, place_now};
use super::marks::{Code, Mark, Why};
use super::*;
use iced::widget::text_editor::{Action, Edit, Motion};

const SONG: &str =
    "seq.tempo(118)\nseq.loop(\"a\", {every = 4}, function(t)\n  t:steps(\"Bass\", \"a1 c2 ~ e2\", {vel = 0.5})\nend)";

fn with(src: &str) -> App {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::UseScript(src.into()));
    app.panel = true;
    app
}

fn write(app: &mut App, words: &str) {
    for c in words.chars() {
        let _ = app.update(Message::ScriptEdit(Action::Edit(Edit::Insert(c))));
    }
    let _ = app.update(Message::Suggest(super::writing::Pick::Close));
}

/// What's marked, as it reads.
fn marked(app: &App, clip: bool, why: impl Fn(Why) -> bool) -> Vec<String> {
    let code = if clip { &app.clip_code } else { &app.editor };
    let all = app.marks(clip).into_iter().filter(|m| why(m.why));
    all.map(|Mark { line, at, .. }| format!("{}:{}", line + 1, &code.line(line).unwrap().text[at])).collect()
}

fn wrong(app: &App) -> Vec<String> {
    marked(app, false, |w| w == Why::Wrong)
}

#[test]
fn mistakes_as_its_written() {
    let mut app = with("seq.loop(\"a\", {every = 1}, function(t)\n\nend)\nhost.track(\"Bas\").volume = -3");
    let steps = app.history.mark();
    app.look_over_here(false);
    assert_eq!(wrong(&app), ["4:\"Bas\""]);
    // It's only been looked at: nothing's been done to the song.
    assert!(app.history.mark() == steps && app.loops.is_empty() && app.script_log.is_empty());
    // A line more, and it's still on its own.
    app.editor.perform(Action::Move(Motion::Down));
    write(&mut app, "  t:ply(\"Bass\", \"c3\")");
    let _ = app.update(Message::ScriptEdit(Action::Edit(Edit::Enter)));
    assert_eq!(wrong(&app), ["5:\"Bas\""]);
    app.look_over_here(false);
    assert_eq!(wrong(&app), ["5:\"Bas\"", "2:ply"]);
    // Nor is what's being chosen from the list wrong yet.
    app.editor.perform(Action::Move(Motion::Up));
    app.editor.perform(Action::Move(Motion::End));
    write(&mut app, " t:st");
    let _ = app.update(Message::Suggest(super::writing::Pick::Open(false)));
    assert!(app.suggest.is_some());
    app.look_over_here(false);
    assert!(wrong(&app).is_empty(), "{:?}", wrong(&app));
    let _ = app.update(Message::Suggest(super::writing::Pick::Close));
    assert_eq!(wrong(&app).len(), 1);
    // Other code isn't wrong for what the last had in it.
    let _ = app.update(Message::UseScript(SONG.into()));
    assert!(wrong(&app).is_empty());
    app.look_over_here(false);
    assert!(wrong(&app).is_empty());
}

/// What's come back too late is about code that isn't there any more.
#[test]
fn only_the_last_of_it_is_looked_over() {
    let mut app = with("seq.lop()");
    let late = app.looking(false)();
    write(&mut app, "-- ");
    let _ = app.update(Message::LookedOver(false, Some(Box::new(late))));
    assert!(wrong(&app).is_empty());
}

/// Each script there is to choose, and each in the help, is right, and can be looked over without being run.
#[test]
fn whats_right_isnt_marked() {
    for (name, src) in SCRIPTS {
        let app = &mut with(src);
        app.look_over_here(false);
        assert!(wrong(app).is_empty(), "{name}: {:?}", app.wrong(false));
    }
    // A script may stop a loop that it didn't start.
    let mut app = with("seq.stop(\"old\")");
    app.loops = vec!["old".into()];
    app.look_over_here(false);
    assert!(wrong(&app).is_empty());
    app.loops.clear();
    app.look_over_here(false);
    assert_eq!(wrong(&app), ["1:\"old\""]);
}

/// What the thread that plays the loops says is being played.
fn lights(src: &str, to: f64) -> Vec<crate::script::Lit> {
    let mut w = crate::script::runtime();
    w.follow();
    w.set_tracks(crate::script::tracks(&Set::demo()));
    w.run(src, "script").unwrap();
    let lit = w.tick(0.0, to).into_iter().filter_map(|e| match e {
        wish::Event::Note { beat, length, from: Some(place), .. } => {
            Some(crate::script::Lit { from: beat, to: beat + length, place })
        }
        _ => None,
    });
    lit.collect()
}

#[test]
fn notes_light_up_as_they_play() {
    let mut app = with(SONG);
    let lit = |app: &mut App, at: f64| {
        app.playhead = at;
        app.lights_tick();
        marked(app, false, |w| matches!(w, Why::Played(_)))
    };
    app.playing = true;
    app.script_lights(lights(SONG, 4.0));
    assert_eq!(lit(&mut app, 0.1), ["3:a1"]);
    assert_eq!(lit(&mut app, 1.5), ["3:c2"]);
    assert!(lit(&mut app, 2.5).is_empty());
    // Written in since, the lines that are as they were still light.
    app.editor.perform(Action::Move(Motion::DocumentStart));
    let _ = app.update(Message::ScriptEdit(Action::Edit(Edit::Enter)));
    assert_eq!(lit(&mut app, 3.5), ["4:e2"]);
    // Near the end of the song's loop, what's next is from its start.
    app.playhead = 3.95;
    app.script_lights(lights(SONG, 1.0));
    assert_eq!(lit(&mut app, 3.97).len(), 0);
    assert_eq!(lit(&mut app, 0.02), ["4:a1"]);
    app.playing = false;
    assert!(lit(&mut app, 0.03).is_empty() && marked(&app, false, |_| true).is_empty());
}

#[test]
fn a_clips_notes_light_up_in_its_code() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::ClipWish);
    app.clip_code = Code::with_text("t:steps(here, \"c3 ~ e3 g3\")\nt:ply()");
    app.look_over_here(true);
    assert_eq!(marked(&app, true, |w| w == Why::Wrong), ["2:ply"]);
    app.clip_code = Code::with_text("t:steps(here, \"c3 ~ e3 g3\")");
    let _ = app.update(Message::ClipRun(false));
    app.look_over_here(true);
    let (start, length) = app.set.clip(clip).map(|(_, c)| (c.start, c.extent())).unwrap();
    app.playing = true;
    let lit = |app: &mut App, at: f64| {
        app.playhead = start + at * length;
        marked(app, true, |w| matches!(w, Why::Played(_)))
    };
    assert_eq!(lit(&mut app, 0.01), ["1:c3"]);
    assert!(lit(&mut app, 0.3).is_empty());
    assert_eq!(lit(&mut app, 0.55), ["1:e3"]);
    // Code that hasn't been made into the clip's notes isn't what's playing.
    app.clip_code = Code::with_text("t:steps(here, \"d3 ~ e3 g3\")");
    app.look_over_here(true);
    assert!(lit(&mut app, 0.01).is_empty());
    assert_eq!(lit(&mut app, 0.55), ["1:e3"]);
}

/// Turn the number that's first in some words of the script.
fn turn(app: &mut App, clip: bool, from: &str, to: &str) {
    let code = if clip { &app.clip_code } else { &app.editor };
    let found = code.lines().enumerate().find_map(|(i, l)| l.text.find(from).map(|at| (i, at)));
    let (line, at) = found.unwrap_or_else(|| panic!("{from}"));
    let at = at + from.find(|c: char| c.is_ascii_digit()).unwrap()..at + from.len();
    let _ = app.update(Message::TurnNumber(Turn::To(clip, line, at, to.into())));
    app.look_over_here(clip);
}

#[test]
fn a_number_is_heard_as_its_turned() {
    let mut app = with(SONG);
    let _ = app.update(Message::ScriptRun);
    assert_eq!(app.set.tempo, 118.0);
    let steps = app.history.mark();
    for tempo in ["119", "120", "121"] {
        let from = format!("seq.tempo({}", app.set.tempo);
        turn(&mut app, false, &from, tempo);
        assert_eq!(app.set.tempo.to_string(), tempo);
    }
    let _ = app.update(Message::TurnNumber(Turn::Done(false)));
    assert!(app.editor.text().starts_with("seq.tempo(121)") && app.set.script == app.editor.text());
    // It's one step for Undo, and the code goes back along with the song.
    assert_eq!(app.history.mark(), steps + 1);
    let _ = app.update(Message::Undo);
    assert!(app.set.tempo == 118.0 && app.editor.text() == SONG, "{}", app.editor.text());
}

#[test]
fn what_cant_be_done_over_and_over_isnt() {
    let src = format!("{SONG}\nhost.track(\"Bass\"):clip(0, 4, \"c3\")");
    let mut app = with(&src);
    // Nothing's run that hadn't been.
    turn(&mut app, false, "vel = 0.5", "0.6");
    let _ = app.update(Message::TurnNumber(Turn::Done(false)));
    assert!(app.loops.is_empty() && app.editor.text().contains("vel = 0.6"));
    let _ = app.update(Message::ScriptRun);
    let clips = |app: &App| app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let (before, ran) = (clips(&app), app.script_log.len());
    turn(&mut app, false, "vel = 0.6", "0.7");
    let _ = app.update(Message::TurnNumber(Turn::Done(false)));
    app.look_over_here(false);
    assert!(clips(&app) == before && app.script_log.len() == ran && app.editor.text().contains("vel = 0.7"));
    assert!(app.status.contains("Run"), "{}", app.status);
}

#[test]
fn a_clips_number_writes_its_notes() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::ClipWish);
    let code = "t:play(here, \"c3\", {vel = 0.5})";
    app.clip_code = Code::with_text(code);
    let _ = app.update(Message::ClipRun(false));
    let vel = |app: &App| app.set.clip(clip).unwrap().1.notes[0].velocity;
    let steps = app.history.mark();
    turn(&mut app, true, "vel = 0.5", "0.6");
    turn(&mut app, true, "vel = 0.6", "0.7");
    assert_eq!(vel(&app), 0.7);
    let _ = app.update(Message::TurnNumber(Turn::Done(true)));
    app.look_over_here(true);
    assert_eq!(app.history.mark(), steps + 1);
    let _ = app.update(Message::Undo);
    assert!(vel(&app) == 0.5 && app.clip_code.text() == code, "{}", app.clip_code.text());
}

/// With the keys: the one by the caret.
#[test]
fn a_number_goes_up_and_down() {
    let mut app = with("x = 9");
    app.editor.perform(Action::Move(Motion::DocumentEnd));
    for (by, is) in [(1, "x = 10"), (1, "x = 11"), (-1, "x = 10")] {
        let _ = app.update(Message::TurnNumber(Turn::Nudge(false, by)));
        assert_eq!(app.editor.text(), is);
    }
    let _ = app.update(Message::ScriptEdit(Action::Move(Motion::DocumentStart)));
    let _ = app.update(Message::TurnNumber(Turn::Nudge(false, 1)));
    assert_eq!(app.editor.text(), "x = 10");
}

#[test]
fn where_things_go_as_lines_come_and_go() {
    let p = |line| wish::Place { source: "a\nb\nc\nd".into(), line, at: 0..1 };
    let now = |line, code: &str| place_now(&p(line), code).map(|x| x.0);
    assert_eq!((now(0, "a\nb\nc\nd"), now(3, "a\nb\nc\nd")), (Some(0), Some(3)));
    assert_eq!(
        (now(0, "a\nx\nb\nc\nd"), now(1, "a\nx\nb\nc\nd"), now(3, "a\nx\nb\nc\nd")),
        (Some(0), Some(2), Some(4))
    );
    assert_eq!((now(1, "a\nB\nc\nd"), now(2, "a\nB\nc\nd")), (None, Some(2)));
    assert_eq!((now(1, "a\nd"), now(3, "a\nd"), now(3, "")), (None, Some(1), None));
}

/// All the way round: a pause, a look at it on another thread, and what it found.
#[test]
fn its_looked_over_after_a_pause() {
    let mut app = with("seq.lop(");
    app.editor.perform(Action::Move(Motion::DocumentEnd));
    let task = app.update(Message::ScriptEdit(Action::Edit(Edit::Insert(')'))));
    assert!(wrong(&app).is_empty());
    app.suggest = None;
    app.finish(task);
    assert_eq!(wrong(&app), ["1:lop"]);
}

const TWO: &str = "host.add(\"Beat\", \"Kit\")\nhost.add(\"Low\", \"Prism · Reese\")\n\
    seq.loop(\"b\", {every = 4}, function(t) t:steps(\"Beat\", \"c1 d1 c1 d1\") end)\n\
    seq.loop(\"l\", {every = 2, offset = 1}, function(t) if t.n > 3 then t:play(\"Low\", t:pick({\"c2\", \"e2\", \"g2\"})) end end)";

fn ran(src: &str) -> App {
    let mut app = with(src);
    let _ = app.update(Message::ScriptRun);
    app.look_over_here(false);
    app
}

/// What's seen of the loops on a track: the bars they're in, and how many notes.
fn seen(app: &App, track: &str) -> Option<(f64, f64, usize)> {
    let id = app.set.tracks.iter().find(|t| t.name == track)?.id;
    app.looped().into_iter().find(|l| l.track == id).map(|l| (l.from, l.to, l.notes.len()))
}

#[test]
fn loops_are_seen_in_the_arrangement() {
    let mut app = with(TWO);
    // Looked over, it isn't playing yet.
    app.look_over_here(false);
    assert!(app.looped().is_empty());
    let mut app = ran(TWO);
    let end = crate::script::reach(&app.set);
    assert_eq!(seen(&app, "Beat"), Some((0.0, end, end as usize)));
    assert_eq!(seen(&app, "Low"), Some((8.0, end, (end as usize - 8) / 2)));
    // It isn't in the song, and goes when the loops do.
    assert!(app.set.tracks.iter().filter(|t| t.name == "Beat").all(|t| t.clips.is_empty()));
    let _ = app.update(Message::ScriptStop);
    assert!(app.looped().is_empty());
}

/// What's played takes the place of what was thought would be, and that's what's kept.
#[test]
fn whats_seen_is_what_becomes_clips() {
    use crate::script::{Sound, Stretch, Whose};
    let mut app = ran(TWO);
    let note = Note { key: 99, start: 8.0, length: 1.0, velocity: 0.5, ..Default::default() };
    let sounds = vec![Sound { track: "Low".into(), note: note.clone() }];
    app.loops_sound(Whose::Own, vec![Stretch { from: 8.0, to: 10.0, sounds }]);
    let (_, end, n) = seen(&app, "Low").unwrap();
    let steps = app.history.mark();
    let _ = app.update(Message::ScriptBake);
    let low = app.set.tracks.iter().find(|t| t.name == "Low").unwrap();
    let c = &low.clips[0];
    assert!(low.clips.len() == 1 && c.notes.len() == n && c.notes.contains(&note), "{:?}", c.notes);
    assert_eq!((c.start, c.length), (0.0, end));
    // They'd be played twice if the script didn't leave them alone.
    assert!(app.looped().is_empty() && app.selected.len() == 2 && low.by_hand && c.from_wish);
    assert_eq!(app.history.mark(), steps + 1);
}

/// A clip that a script's written isn't written again when its loops become clips.
#[test]
fn clips_arent_written_twice() {
    let mut app = ran(&format!("{TWO}\nhost.track(\"Low\"):clip(0, 4, \"c2 c2 c2 c2\", \"Mine\")"));
    let _ = app.update(Message::ScriptBake);
    let low = app.set.tracks.iter().find(|t| t.name == "Low").unwrap();
    assert_eq!(low.clips.iter().filter(|c| c.name == "Mine").count(), 1);
}

/// A line a script draws is opened up under its track.
#[test]
fn automation_is_seen() {
    let app = ran("local t = host.add(\"Low\", \"Prism · Reese\")\nt:automate(\"volume\", {{0, -20}, {16, 0}})");
    let id = app.set.tracks.iter().find(|t| t.name == "Low").unwrap().id;
    assert_eq!(app.shown.get(&id).map(Vec::as_slice), Some(&[Target::Volume][..]));
}

/// What's really played is seen, though nothing was known of it before.
#[test]
fn loops_are_seen_as_they_play() {
    let mut app = App::headless(Set::demo(), None, true);
    let line = "seq.loop('x', {every = 0.5}, function(t) t:play('Bass', 'c2', {len = 0.25}) end)";
    let _ = app.update(Message::ReplInput(line.into()));
    let _ = app.update(Message::ReplRun);
    let _ = app.update(Message::TogglePlay);
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let _ = app.update(Message::Tick);
        if app.playhead > 1.6 {
            break;
        }
    }
    let starts: Vec<f64> = app.loops_sounds().map(|s| s.note.start).collect();
    assert!(app.playhead > 1.6 && starts.starts_with(&[0.0, 0.5, 1.0, 1.5]), "{} {starts:?}", app.playhead);
    let _ = app.update(Message::ScriptStop);
    // Nor does one that was on its way bring them back.
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let _ = app.update(Message::Tick);
    }
    assert!(app.looped().is_empty(), "{:?}", app.loops_sounds().collect::<Vec<_>>());
}

/// An agent's loops are seen as well, whether it writes them in the Wish tab or not.
#[test]
fn an_agents_loops_are_seen() {
    for asked in ["wish", "write_script"] {
        let mut app = App::headless(Set::demo(), None, true);
        let code = "seq.loop('x', {every = 1}, function(t) t:play('Bass', 'c2') end)";
        let what = match asked {
            "wish" => serde_json::json!({"do": "wish", "wish": code}),
            _ => serde_json::json!({"do": "write_script", "script": code, "run": true}),
        };
        let a = app.request(serde_json::from_value(what).unwrap());
        assert!(a.ok && seen(&app, "Bass").is_some_and(|s| s.2 == s.1 as usize), "{asked}: {a:?}");
        // Put in place of the last, and not beside it.
        let again = serde_json::json!({"do": "wish", "wish": code.replace("every = 1", "every = 2")});
        if asked == "wish" {
            assert!(app.request(serde_json::from_value(again).unwrap()).ok);
            assert!(seen(&app, "Bass").is_some_and(|s| s.2 == s.1 as usize / 2));
        }
        let _ = app.update(Message::ScriptBake);
        assert!(app.looped().is_empty());
    }
}

fn track<'a>(app: &'a App, name: &str) -> &'a crate::model::Track {
    app.set.tracks.iter().find(|t| t.name == name).unwrap()
}

/// A loop's notes are open to look at, and nothing's different for it till one's changed. Then it's a clip.
#[test]
fn a_loop_is_yours_once_its_changed() {
    let mut app = ran(TWO);
    let (low, before, steps) = (track(&app, "Low").id, app.set.clone(), app.history.mark());
    let notes = seen(&app, "Low").unwrap().2;
    let _ = app.update(Message::OpenLoops(low));
    let id = app.open.unwrap();
    assert_eq!(app.open_clip().unwrap().1.notes.len(), notes);
    // It's neither in what's played nor in what's saved.
    assert!(app.set.real().tracks == before.tracks && app.kept().tracks == before.tracks);
    assert!(app.history.mark() == steps && seen(&app, "Low").is_some());
    // What's done to another track has nothing to do with it.
    let _ = app.update(Message::Mute(track(&app, "Beat").id));
    assert!(app.open_clip().unwrap().1.live && !track(&app, "Low").by_hand);
    let _ = app.update(Message::Undo);
    assert!(app.open_clip().is_some_and(|(_, c)| c.live && c.id == id));
    // Closed, it's as if nothing had been.
    let _ = app.update(Message::CloseEditor);
    assert!(app.set.tracks == before.tracks);

    let _ = app.update(Message::OpenLoops(low));
    let _ = app.update(Message::SelectNotes(vec![0]));
    let _ = app.update(Message::Transpose(12));
    let t = track(&app, "Low");
    assert!(t.by_hand && t.clips.len() == 1 && t.clips[0].from_wish && !t.clips[0].live, "{}", app.status);
    assert!(app.kept().tracks.iter().any(|t| t.by_hand && t.clips.len() == 1));
    // The other's still the script's, and running it again changes nothing of this one.
    let yours = t.clips.clone();
    let _ = app.update(Message::ScriptRun);
    app.look_over_here(false);
    assert!(seen(&app, "Low").is_none() && seen(&app, "Beat").is_some() && track(&app, "Low").clips == yours);

    // One Undo and it's the script's, with its notes still open. And Redo.
    let _ = app.update(Message::Undo);
    assert!(!track(&app, "Low").by_hand && seen(&app, "Low").is_some());
    assert!(app.open_clip().is_some_and(|(t, c)| c.live && t.id == low));
    let _ = app.update(Message::Redo);
    assert!(track(&app, "Low").clips == yours && track(&app, "Low").by_hand);
    // Or it's given back, and Undo has it yours again.
    let _ = app.update(Message::GiveBack(low));
    assert!(track(&app, "Low").clips.iter().all(|c| c.live) && seen(&app, "Low").is_some(), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(track(&app, "Low").clips, yours);
}

/// A note that's turned little by little is one step, with the part's being yours.
#[test]
fn a_loops_note_is_dragged() {
    let mut app = ran(TWO);
    let low = track(&app, "Low").id;
    let steps = app.history.mark();
    let _ = app.update(Message::OpenLoops(low));
    for name in ["A", "AB"] {
        let _ = app.update(Message::RenameClip(name.into()));
    }
    let _ = app.update(Message::Released);
    assert!(track(&app, "Low").by_hand && app.history.mark() == steps + 1);
    let _ = app.update(Message::Undo);
    assert!(!track(&app, "Low").by_hand);
    // A copy's a clip of its own, and the loop goes on.
    let _ = app.update(Message::OpenLoops(low));
    let _ = app.update(Message::Duplicate);
    assert!(track(&app, "Low").clips.iter().filter(|c| !c.live).count() == 1 && seen(&app, "Low").is_some());
    // When the loops stop, there's nothing to look at.
    let _ = app.update(Message::OpenLoops(low));
    let _ = app.update(Message::ScriptStop);
    assert!(app.open.is_none() && track(&app, "Low").clips.iter().all(|c| !c.live));
}

/// What's been changed by hand isn't played by the script as well.
#[test]
fn the_script_leaves_yours_alone() {
    let mut app = App::headless(Set::demo(), None, true);
    let code = "seq.loop('x', {every = 0.5}, function(t) t:play('Bass', 'c2') t:play('Pad', 'c4') end)";
    let _ = app.update(Message::UseScript(code.into()));
    app.set.tracks.iter_mut().find(|t| t.name == "Bass").unwrap().by_hand = true;
    let _ = app.update(Message::ScriptRun);
    let (tx, rx) = (app.script.as_ref().unwrap().tx.clone(), app.player.is_some());
    assert!(rx && tx.send(crate::script::ToScript::Set(Arc::new(app.set.clone()))).is_ok());
    let _ = app.update(Message::TogglePlay);
    let mut lit = 0;
    for _ in 0..150 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let _ = app.update(Message::Tick);
        lit = lit.max(app.marks(false).iter().filter(|m| matches!(m.why, Why::Played(_))).count());
        if app.playhead > 1.2 && lit > 0 {
            break;
        }
    }
    assert_eq!(lit, 1);
    // (Its lights are for what's played. What it would have played is still known, for when it's given back.)
    assert!(app.loops_sounds().any(|s| s.track == "Bass") && seen(&app, "Bass").is_none());
    assert!(seen(&app, "Pad").is_some());
}
