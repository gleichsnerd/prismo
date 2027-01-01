// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What an agent asks for, with no window and no sound card.

use super::*;
use crate::ask::{Answer, Ask};
use crate::script::{FromScript, Whose};
use wish::Call;

fn app() -> App {
    App::new(Set::demo(), None, false)
}

fn wish(app: &mut App, src: &str) -> Answer {
    app.request(Ask::Wish { wish: src.into() })
}

fn song() -> Ask {
    Ask::Song { tracks: None, bars: None }
}

fn command(name: &str) -> Ask {
    Ask::Command { name: name.into(), track: None }
}

fn why(a: &Answer) -> String {
    assert!(!a.ok);
    let w = a.wrong.as_ref().unwrap();
    format!("{} {}", w.what, w.hint.clone().unwrap_or_default())
}

#[test]
fn a_script_that_fails_changes_nothing() {
    let mut app = app();
    let _ = app.update(Message::Mute(app.set.tracks[0].id));
    let _ = app.update(Message::Undo);
    let (before, steps) = (app.set.clone(), app.history.names().count());
    for (src, line) in [
        ("host.add('Lead', 'Kit')\nseq.loop('a', {every = 1}, function(t) end)\nnonsense()", Some(3)),
        // What's only a slip in the Wish tab is something not done.
        ("host.add('Lead', 'Kit')\nhost.track('Bas').volume = -3", Some(2)),
        ("host.add('Lead', 'Kit')\nhost.command('Lead the way')", None),
        ("host.add('Lead', 'Kit')\nhost.command('Save')", None),
        ("host.play() host.add('Lead', 'Kit')\nhost.command('New project')", None),
    ] {
        let a = wish(&mut app, src);
        assert!(!a.ok && a.changed.is_empty() && a.loops.is_empty(), "{src}: {a:?}");
        assert_eq!(a.wrong.unwrap().line, line, "{src}");
        assert_eq!(app.set, before, "{src}");
        assert!(app.history.names().count() == steps && app.history.can_redo() && !app.playing);
    }
    assert!(wish(&mut app, "assert(#host.tracks() > 0 and #seq.loops() == 0) host.add('Lead', 'Kit')").ok);
}

/// Something's done to a track once it's there, and it's all one step.
#[test]
fn its_done_in_order_and_undone_at_once() {
    let mut app = app();
    let before = app.set.clone();
    let steps = app.history.names().count();
    let src = "host.add('Lead', 'Kit') host.command('Mute Lead') host.track('Lead').volume = -9
        host.command('Hear only Lead (solo)') print('done')";
    let a = wish(&mut app, src);
    assert!(a.ok && a.said == ["done"], "{a:?}");
    assert!(a.changed.iter().any(|c| c.starts_with("Added the track Lead")), "{a:?}");
    let lead = app.set.tracks.iter().find(|t| t.name == "Lead").unwrap();
    assert!(lead.mute && lead.solo && lead.volume == -9.0);
    assert_eq!(app.history.names().count(), steps + 1);
    let a = app.request(Ask::Undo);
    assert!(a.ok && a.changed.contains(&"Removed the track Lead".to_string()), "{a:?}");
    assert_eq!(app.set.tracks, before.tracks);
    assert!(app.request(Ask::Redo).ok && app.set.tracks.iter().any(|t| t.name == "Lead"));
}

/// The song's own script goes in order too, and is one step.
#[test]
fn the_wish_tabs_script_goes_in_order() {
    let mut app = app();
    let before = app.set.clone();
    let _ = app.update(Message::ReplInput(
        "host.add('Lead', 'Kit') host.command('Mute Lead') host.track('Lead').volume = -9 host.track('Bas').pan = 1"
            .into(),
    ));
    let _ = app.update(Message::ReplRun);
    // What could be done was, as it is there.
    assert!(app.set.tracks.iter().any(|t| t.name == "Lead" && t.mute && t.volume == -9.0));
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks, before.tracks);
}

#[test]
fn an_agent_goes_on_from_what_it_made() {
    let mut app = app();
    assert!(wish(&mut app, "eq = host.track('Bass'):device('limiter') eq.gain = 3").ok);
    let a = wish(&mut app, "assert(eq.gain == 3) eq.gain = 5");
    assert!(a.changed.len() == 1 && a.changed[0].contains("Limiter: gain 5"), "{a:?}");
    // One that's taken back is as it was for the script as well.
    assert!(!wish(&mut app, "eq.gain = 9 host.command('Save')").ok);
    assert!(wish(&mut app, "assert(eq.gain == 5)").ok);
}

#[test]
fn trying_some_out_changes_nothing() {
    let mut app = app();
    let before = app.set.clone();
    let check = |app: &mut App, src: &str| app.request(Ask::Check { wish: src.into() });
    let a = check(&mut app, "host.track('Bass').volume = -20 seq.loop('a', {}, function(t) t:play('Bass', 'c2') end)");
    assert!(a.ok && a.changed.iter().any(|c| c.contains("volume -20 dB")), "{a:?}");
    assert!(a.said.iter().any(|s| s.contains("play 16 notes")), "{a:?}");
    // A loop's looked into as well.
    let a = check(&mut app, "seq.loop('a', {}, function(t)\n t:play('Bass')\nend)");
    assert_eq!((a.wrong.clone().unwrap().line, a.wrong.unwrap().within.as_deref()), (Some(2), Some("a")));
    assert!(!check(&mut app, "host.command('Save')").ok);
    assert!(app.set == before && !app.history.can_undo() && app.request(song()).loops.is_empty());
}

#[test]
fn what_isnt_for_agents_is_refused() {
    let dir = std::env::temp_dir().join(format!("prismo-asked-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("song.prismo");
    std::fs::write(&file, Set::demo().to_json()).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let mut app = App::new(Set::demo(), Some(file.clone()), false);
    app.dirty = true;
    let before = app.set.clone();
    for name in [
        "Save",
        "New project",
        "Open a project",
        "Close Prismo",
        "Export the song as audio",
        "Record",
        "Setup: audio and MIDI input",
        "Import audio",
        "Run the script",
        "Undo",
        "Copy",
    ] {
        let direct = app.request(command(name));
        assert!(why(&direct).contains("isn't for agents"), "{name}: {direct:?}");
        let by_script = wish(&mut app, &format!("host.command({name:?})"));
        assert!(why(&by_script).contains("isn't for agents"), "{name}: {by_script:?}");
        // From a loop, whenever it comes round.
        app.agent_says(FromScript::Calls(Whose::Agent, vec![wish::Call::Command(name.into())]));
        app.hear_scripts();
        let later = app.request(song());
        assert!(later.said.iter().any(|s| s.contains("isn't for agents")), "{name}: {later:?}");
        assert!(app.set == before && !app.recording && app.export.is_none() && app.closing.is_none(), "{name}");
    }
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    // The one whose song it is can, in a script of their own.
    let _ = app.update(Message::ReplInput("host.track('Bass').volume = -20 host.command('Save')".into()));
    let _ = app.update(Message::ReplRun);
    assert!(!app.dirty && std::fs::read_to_string(&file).unwrap().contains("-20"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Undo can't be used to open what was open before.
#[test]
fn undo_stays_in_the_song() {
    let mut app = app();
    let _ = app.update(Message::New);
    assert!(wish(&mut app, "host.add('Lead', 'Kit')").ok);
    assert!(app.request(Ask::Undo).ok);
    assert!(why(&app.request(Ask::Undo)).contains("another song"));
    let _ = app.update(Message::Undo);
    assert!(why(&app.request(Ask::Redo)).contains("another song"));
}

/// Nobody's script loads one, whoever ran it: a script can come from anybody.
#[test]
fn a_plugin_thats_only_a_file_isnt_loaded() {
    let mut app = app();
    let label = |path: &std::path::Path| {
        let (path, id, name) = (path.to_string_lossy().into_owned(), "x".into(), "X".into());
        let i = Instrument::Plugin { path, id, name, state: None, values: vec![] };
        format!("{OUTSIDE}{}", serde_json::to_string(&i).unwrap())
    };
    let folder = crate::clap_host::folders().pop().unwrap();
    let was = app.set.tracks.clone();
    for path in ["/tmp/x.clap".into(), "x.clap".into(), folder.join("../x.clap"), folder.clone()] {
        let l = label(&path);
        let a = wish(&mut app, &format!("host.track('Bass').instrument = {l:?}"));
        assert!(!a.ok, "{a:?}");
        app.apply_calls(vec![Call::Add("New".into(), l.clone()), Call::Instrument("Bass".into(), l)]);
        assert_eq!(app.set.tracks, was, "{path:?}");
    }
    // One that's installed, and then the same again from wherever the song has it.
    app.apply_calls(vec![Call::Add("New".into(), label(&folder.join("Maker/x.clap")))]);
    assert_eq!(app.set.tracks.len(), was.len() + 1);
    let odd = std::path::Path::new("/tmp/odd.clap");
    let Some(i) = instrument_from(&label(odd)) else { panic!() };
    app.set.tracks.last_mut().unwrap().instrument = i;
    app.apply_calls(vec![Call::Add("Newer".into(), label(odd))]);
    assert_eq!(app.set.tracks.len(), was.len() + 2);
}

#[test]
fn commands_for_a_track_that_isnt_chosen() {
    let mut app = app();
    let (chosen, bass) = (app.track, app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().id);
    assert_ne!(chosen, Some(bass));
    let n = app.set.tracks.len();
    let a = app.request(Ask::Command { name: "Delete the track".into(), track: Some("Bass".into()) });
    assert!(a.ok && a.changed == ["Removed the track Bass"], "{a:?}");
    assert!(app.track == chosen && app.set.tracks.len() == n - 1);
    // What takes a while is waited for.
    let a = app.request(command("Balance the tracks: how loud each is"));
    assert!(a.ok && a.changed.iter().any(|c| c.contains("volume")), "{a:?}");
    assert!(app.request(Ask::Undo).ok && app.request(Ask::Undo).ok);
    assert!(app.set.track(bass).is_some());
    let Some(serde_json::Value::Array(names)) = app.request(Ask::Commands { find: None }).answer else { panic!() };
    assert!(names.iter().any(|n| n == "Mute Bass") && !names.iter().any(|n| n == "Save"));
}

#[test]
fn whats_in_the_song_and_how_it_sounds() {
    let mut app = app();
    let song = app.request(song()).answer.unwrap();
    assert!(song["tracks"].as_array().unwrap().iter().any(|t| t["name"] == "Bass" && t["clips"][0]["notes"] != 0));
    let code = app.request(Ask::Code { tracks: None, bars: None }).answer.unwrap();
    assert!(code.as_str().unwrap().contains("host.add(\"Bass\""));
    let report = |app: &mut App, bars: &str| {
        app.request(Ask::Report { bars: Some(bars.into()), picture: false, track: None, against: None })
    };
    let heard = report(&mut app, "1-2").answer.unwrap();
    assert!(heard["words"].as_str().unwrap().contains("Bass") && heard["report"].is_object());
    assert!(!report(&mut app, "900").ok && !report(&mut app, "soon").ok);
    assert!(app.request(Ask::GoTo { bar: 2 }).bar == 2 && !app.request(Ask::GoTo { bar: 900 }).ok);
}

/// Groups, sends, lines, motion and time signatures: told when asked, said when they change, and all one step.
#[test]
fn how_its_mixed_and_moved() {
    let mut app = app();
    let (before, steps) = (app.set.clone(), app.history.names().count());
    let src = "host.time_signature('6/8', 5)
        host.add('Room', 'Return'):device('reverb')
        host.add('Low', 'Group')
        local bass = host.track('Bass')
        bass.group = 'Low'
        bass:send('Room', -12):automate('volume', {{0, -20}, {16, -6}})
        bass:motion('lfo', {beats = 2}):move('f1_cutoff', 0.25)";
    let a = wish(&mut app, src);
    assert!(a.ok, "{a:?}");
    for said in [
        "in the group Low",
        "sends -12 dB to Room",
        "volume follows a line of 2 points",
        "added motion, Motion 1 (lfo), that moves f1_cutoff",
        "6/8",
    ] {
        assert!(a.changed.iter().any(|c| c.contains(said)), "{said}: {:#?}", a.changed);
    }
    let all = app.request(song()).answer.unwrap();
    assert_eq!(all["time_signatures"][1], serde_json::json!({"bar": 5, "signature": "6/8"}));
    let bass = all["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Bass").unwrap();
    assert!(bass["group"] == "Low" && bass["sends"][0]["to"] == "Room" && bass["automation"][0]["to"] == 16.0);
    assert_eq!(bass["motion"][0]["moves"][0]["control"], "f1_cutoff");
    assert_eq!(app.history.names().count(), steps + 1);
    assert!(app.request(Ask::Undo).ok);
    assert_eq!((&app.set.tracks, &app.set.meters), (&before.tracks, &before.meters));
    let a = wish(&mut app, &format!("{src}\nbass:motion('lfo'):move('f1_cutof', 1)"));
    assert!(!a.ok && a.wrong.as_ref().unwrap().line == Some(8) && why(&a).contains("f1_cutoff"), "{a:?}");
    assert_eq!(app.set.tracks, before.tracks);
}

/// Its tempo along the way, its swing and its tuning: the same.
#[test]
fn how_fast_it_goes_and_what_its_tuned_to() {
    let mut app = app();
    let (before, steps) = (app.set.clone(), app.history.names().count());
    let src = "seq.tempo(100) seq.tempo(100, 8) seq.tempo(140, 16, {smooth = true})
        seq.swing(0.5) host.tuning('just', 'a')";
    let a = wish(&mut app, src);
    for said in [
        "The tempo is 100",
        "the tempo is 100 at beat 8, gets to 140 at beat 16",
        "The swing is 0.5",
        "tuned to Just: chords ring pure, built up from a",
    ] {
        assert!(a.changed.iter().any(|c| c.contains(said)), "{said}: {:#?}", a.changed);
    }
    let all = app.request(song()).answer.unwrap();
    assert!(all["tempo"] == 100.0 && all["swing"] == 0.5 && all["tuning"]["root"] == "a", "{all}");
    assert_eq!(all["tempo_changes"][1], serde_json::json!({"beat": 16.0, "tempo": 140.0, "smooth": true}));
    assert_eq!(app.history.names().count(), steps + 1);
    assert!(app.request(Ask::Undo).ok && app.set == before);
}

/// A control of an instrument that motion moved goes back to where it's set once the motion's gone, also by Undo, and
/// while it plays.
#[test]
fn what_moved_goes_back() {
    let mut app = App::new(Set::default(), None, false);
    assert!(wish(&mut app, "host.add('A', 'Lead · Wide lead'):set('f1_cutoff', 12000):clip(0, 64, 'c2')").ok);
    let (mut player, handle) = audio::player_with_input(app.rate, None);
    app.player = Some(handle);
    app.sync();
    app.send(Command::Play);
    // How much of it is high up, once it's settled.
    let mut bright = |app: &mut App| {
        let mut out = vec![0.0; 9600];
        for _ in 0..4 {
            player.process(&mut out);
        }
        let _ = app.update(Message::Tick);
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        let power = |x: f32| x * x;
        left.windows(2).map(|w| power(w[1] - w[0])).sum::<f32>() / left.iter().map(|x| power(*x)).sum::<f32>()
    };
    let open = bright(&mut app);
    for (how, back) in [
        ("host.track('A'):motion('knob', {value = 1}):move('f1_cutoff', -1)", "host.track('A'):motions()[1]:remove()"),
        ("host.track('A'):automate('f1_cutoff', {{0, 60}})", "host.track('A'):automate('f1_cutoff', {})"),
    ] {
        assert!(wish(&mut app, how).ok);
        let shut = bright(&mut app);
        assert!(shut < open / 4.0, "{shut} {open}: {how}");
        assert!(app.request(Ask::Undo).ok);
        assert!(bright(&mut app) > open / 2.0, "undone: {how}");
        assert!(app.request(Ask::Redo).ok);
        assert!(bright(&mut app) < open / 4.0, "done again: {how}");
        assert!(wish(&mut app, back).ok);
        assert!(bright(&mut app) > open / 2.0, "{back}");
    }
}

/// It plays with nobody to hear it, loops and all, and what a loop asks for later is held to the same limits.
#[test]
fn it_plays_in_silence() {
    let mut app = App::headless(Set::demo(), None, true);
    let src = "seq.loop('later', {every = 0.25}, function(t)
        if t.n == 0 then host.track('Bass').volume = -30 host.command('Save') host.command('Close Prismo') end
    end)";
    assert_eq!(wish(&mut app, src).loops, ["later"]);
    assert!(app.request(Ask::Play).playing);
    let mut said = vec![];
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(20));
        let _ = app.update(Message::Tick);
        said.extend(app.request(song()).said);
        if said.len() >= 2 && app.playhead > 0.5 {
            break;
        }
    }
    assert!(app.playhead > 0.5, "{}", app.playhead);
    assert!(said.iter().filter(|s| s.contains("isn't for agents")).count() == 2, "{said:?}");
    assert!(app.set.tracks.iter().any(|t| t.name == "Bass" && t.volume == -30.0));
    let a = app.request(Ask::StopLoops);
    assert!(a.ok && a.loops.is_empty());
    let _ = app.request(Ask::Stop);
    assert!(!app.playing);
}

/// A clean slate leaves nothing of the song but its name and its script, and is one step back.
#[test]
fn a_clean_slate() {
    let mut app = app();
    let a = wish(
        &mut app,
        "host.marker('Drop', 8) host.marker('Out', 16) host.time_signature('3/4', 3)
         host.track('Master'):device('limiter') host.track('Master').volume = -3",
    );
    assert!(a.ok, "{a:?}");
    app.set.script = "-- mine".into();
    app.set.swing = 0.5;
    let before = app.set.clone();
    let steps = app.history.names().count();
    let a = wish(&mut app, "host.clear() host.tempo(90) host.marker('New', 0) host.add('Bass', 'Kit')");
    assert!(a.ok, "{a:?}");
    let s = &app.set;
    assert_eq!((s.tracks.len(), s.markers.len(), s.meters.len(), s.tempo, s.swing), (1, 1, 0, 90.0, 0.0));
    assert!(s.master.devices.is_empty() && s.master.volume == 0.0);
    assert!(s.name == before.name && s.script == "-- mine");
    assert!(before.track(s.tracks[0].id).is_none());
    assert_eq!(app.history.names().count(), steps + 1);
    assert!(app.request(Ask::Undo).ok);
    assert_eq!(app.set, before);
    // One marker by itself, and one given another name.
    assert!(wish(&mut app, "host.remove_marker('Drop') host.marker('End', 16)").ok);
    assert_eq!(app.set.markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["End"]);
    assert!(why(&wish(&mut app, "host.remove_marker('Drop')")).contains("no part called Drop"));
}
