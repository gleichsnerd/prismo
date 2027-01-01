// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! An agent on the song that's open in the window.

use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::link::Way;

struct Agent {
    to: std::sync::mpsc::Sender<String>,
    from: Receiver<Value>,
}

/// A window that lets agents in, and one that has something to ask.
fn both(name: &str) -> (App, Agent) {
    let mut app = App::new(Set::demo(), None, false);
    let dir = std::env::temp_dir().join(format!("prismo-letting-{name}-{}", std::process::id()));
    app.let_agents(Some(dir.join("socket")));
    let mut way = Way::to(dir.join("socket")).unwrap();
    let ((to, asked), (say, from)) = (channel::<String>(), channel());
    std::thread::spawn(move || {
        for line in asked {
            let _ = say.send(serde_json::from_str(&way.ask(&line)).unwrap());
        }
    });
    (app, Agent { to, from })
}

/// The window goes on for this long, or until there's an answer.
fn wait(app: &mut App, agent: &Agent, ms: u64) -> Option<Value> {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        let _ = app.update(Message::Tick);
        if let Ok(v) = agent.from.recv_timeout(Duration::from_millis(3)) {
            return Some(v);
        }
    }
    None
}

fn ask(app: &mut App, agent: &Agent, what: Value) -> Value {
    agent.to.send(what.to_string()).unwrap();
    wait(app, agent, 20_000).expect("an answer")
}

fn volume(app: &App) -> f32 {
    app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().volume
}

#[test]
fn it_works_on_the_song_thats_open() {
    let (mut app, agent) = both("works");
    let was = app.set.clone();
    let a = ask(&mut app, &agent, json!({"do": "wish", "wish": "host.track('Bass').volume = -20"}));
    assert!(a["ok"] == true && volume(&app) == -20.0, "{a}");
    assert_eq!(app.history.names().next(), Some("Run an agent's code"));
    assert!(app.script_log.last().unwrap().to_string().starts_with("An agent ran: host.track"));
    let a = ask(&mut app, &agent, json!({"do": "command", "name": "Delete the track", "track": "Bass"}));
    assert_eq!(a["ok"], true, "{a}");
    assert_eq!(app.history.names().next(), Some("Delete the track (an agent)"));

    // Listening's done elsewhere, and the window goes on.
    agent.to.send(json!({"id": 5, "do": "report", "bars": "1-8", "against": "start"}).to_string()).unwrap();
    let heard = wait(&mut app, &agent, 60_000).unwrap();
    assert!(heard["id"] == 5 && heard["answer"]["words"].as_str().unwrap().contains("Bass"), "{heard}");

    for (what, why) in [
        (json!({"do": "command", "name": "Save"}), "isn't for agents"),
        (json!({"do": "report", "bars": "900"}), "no bar 900"),
        (json!({"do": "dance"}), "can't be asked"),
    ] {
        let a = ask(&mut app, &agent, what);
        assert!(a["ok"] == false && a["wrong"]["what"].as_str().unwrap().contains(why), "{a}");
    }
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks, was.tracks);
}

/// What it asks waits for the mouse to be let go of, so what's dragged is one step and what it did is another.
#[test]
fn it_waits_for_a_drag_to_end() {
    let (mut app, agent) = both("drag");
    let bass = app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().id;
    let was = volume(&app);
    let _ = app.update(Message::ButtonDown);
    let _ = app.update(Message::Volume(bass, -10.0));
    agent.to.send(json!({"do": "wish", "wish": "host.track('Bass').volume = -30"}).to_string()).unwrap();
    assert!(wait(&mut app, &agent, 150).is_none());
    let _ = app.update(Message::Volume(bass, -12.0));
    assert_eq!(volume(&app), -12.0);
    let _ = app.update(Message::Released);
    let _ = app.update(Message::ButtonUp);
    assert_eq!(wait(&mut app, &agent, 20_000).unwrap()["ok"], true);
    assert_eq!(volume(&app), -30.0);
    let _ = app.update(Message::Undo);
    assert_eq!(volume(&app), -12.0);
    let _ = app.update(Message::Undo);
    assert_eq!(volume(&app), was);
}

#[test]
fn it_can_be_sent_away() {
    let (mut app, agent) = both("away");
    let what = json!({"do": "wish", "wish": "seq.loop('l', {every = 1}, function(t) end)"});
    assert_eq!(ask(&mut app, &agent, what)["loops"], json!(["l"]));
    assert_eq!(app.agents_here(), 1);
    let _ = app.update(Message::SendAgentsAway);
    let a = ask(&mut app, &agent, json!({"do": "song"}));
    assert!(a["wrong"]["what"].as_str().unwrap().contains("disconnected"), "{a}");
    // (It's told a moment before it's counted out.)
    let until = Instant::now() + Duration::from_secs(5);
    while app.agents_here() > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(app.agents_here() == 0 && app.agent.script.is_none());
}

#[test]
fn what_to_paste() {
    let paste = |p: &str| crate::ui::letting::to_paste(std::path::Path::new(p));
    assert_eq!(paste("/usr/bin/prismo"), "claude mcp add prismo -- /usr/bin/prismo --mcp");
    assert_eq!(paste("/My Apps/prismo"), "claude mcp add prismo -- \"/My Apps/prismo\" --mcp");
}

/// The plugin's own `prismo` is the program that was opened last, or whichever it's told.
#[cfg(unix)]
#[test]
fn the_plugin_finds_prismo() {
    use std::process::Command;
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/bin/prismo");
    let dir = std::env::temp_dir().join(format!("prismo-plugin it's {}", std::process::id()));
    let run = |path: &str, prismo: Option<&std::path::Path>| {
        let mut c = Command::new(&script);
        c.arg("--list").env_clear().env("HOME", &dir).env("PATH", format!("{path}/usr/bin:/bin"));
        c.envs(prismo.map(|p| ("PRISMO", p)));
        let out = c.output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned())
    };
    std::fs::create_dir_all(&dir).unwrap();
    // Nowhere: it says so, and doesn't go round and round by way of itself.
    let (code, said) = run(&format!("{}:", script.parent().unwrap().display()), None);
    assert!(code == Some(127) && said.contains("Open it once"), "{said}");
    // This program is the one that's open, and it lists its tests.
    crate::ui::letting::note_where(&dir.join(".local/share/prismo"));
    let (code, said) = run("", None);
    assert!(code == Some(0) && said.contains("the_plugin_finds_prismo"), "{said}");
    // One that's open comes before it: here `ps` says what a Mac's would.
    let (bin, opened) = (dir.join("bin"), dir.join("My Apps/prismo"));
    for (at, says) in [
        (bin.join("ps"), format!("echo /bin/zsh; echo prismo; echo \"{}\"", opened.display())),
        (opened, "echo the open one $1".into()),
    ] {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, format!("#!/bin/sh\n{says}\n")).unwrap();
        std::fs::set_permissions(&at, PermissionsExt::from_mode(0o755)).unwrap();
    }
    let (code, said) = run(&format!("{}:", bin.display()), None);
    assert!(code == Some(0) && said == "the open one --list\n", "{said}");
    let (code, said) = run("", Some(&dir.join("gone")));
    assert!(code == Some(127) && said.contains("isn't there"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// It saves as whoever's there would, and never so that a song's lost.
#[test]
fn it_saves_the_song() {
    let (mut app, agent) = both("saves");
    let dir = std::env::temp_dir().join(format!("prismo-agent-saves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (song, new) = (dir.join("song.prismo"), dir.join("new.prismo"));
    let on_disk = |p: &Path| Set::from_json(&std::fs::read_to_string(p).unwrap()).unwrap();
    let save = |app: &mut App, to: Option<&str>| {
        let a = ask(app, &agent, json!({"do": "save", "to": to}));
        let w = &a["wrong"];
        if a["ok"] == true { a["answer"]["file"].to_string() } else { format!("no: {} {}", w["what"], w["try"]) }
    };
    // A new song has no file, and nowhere for a name alone to go.
    assert!(save(&mut app, None).contains("no file yet"));
    assert!(save(&mut app, Some("song")).contains("whole path"));
    // One that was there before, and was never saved from here.
    std::fs::write(&song, app.set.to_json()).unwrap();
    assert!(save(&mut app, song.to_str()).contains("already"));
    app.path = Some(song.clone());
    let quieter = |app: &mut App| {
        let id = app.set.tracks[1].id;
        app.edit(|s| s.track_mut(id).unwrap().volume = -33.0);
    };
    quieter(&mut app);
    assert!(save(&mut app, None).contains("song.prismo") && !app.dirty);
    assert_eq!(on_disk(&song).tracks[1].volume, -33.0);
    // What it was before is kept.
    let kept = app.versions.list();
    assert!(kept.len() == 2 && app.versions.song(0).unwrap().tracks[1].volume != -33.0);
    assert!(!kept[0].agent && kept[1].agent, "and who saved it");

    // After a clean slate it's another song, until there's something of the old one again.
    let a = ask(&mut app, &agent, json!({"do": "wish", "wish": "host.clear() host.add('Bass', 'Kit')"}));
    assert_eq!(a["ok"], true, "{a}");
    assert!(save(&mut app, None).contains("new file") && save(&mut app, song.to_str()).contains("new file"));
    assert_eq!(on_disk(&song).tracks[1].volume, -33.0);
    assert!(save(&mut app, Some("new")).contains("new.prismo"));
    assert!(app.path.as_ref() == Some(&new) && on_disk(&new).tracks.len() == 1);
    assert!(save(&mut app, None).contains("new.prismo"));

    // Nor can it in the middle of a recording, or by way of a script.
    app.recording = true;
    assert!(save(&mut app, None).contains("recorded"));
    app.recording = false;
    assert_eq!(ask(&mut app, &agent, json!({"do": "wish", "wish": "host.command('Save')"}))["ok"], false);
    let _ = std::fs::remove_dir_all(&dir);
}

/// It finds its way about the song's saves, and goes back to one.
#[test]
fn it_goes_back_to_a_version() {
    let (mut app, agent) = both("versions");
    let dir = std::env::temp_dir().join(format!("prismo-agent-versions-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let song = dir.join("song.prismo");
    let refused = |a: &Value, why: &str| a["ok"] == false && a["wrong"]["what"].as_str().unwrap().contains(why);
    assert!(refused(&ask(&mut app, &agent, json!({"do": "go_back", "version": 1})), "no saved versions"));

    let bass = |v: i32| json!({"do": "wish", "wish": format!("host.track('Bass').volume = {v}")});
    app.write(song.clone());
    ask(&mut app, &agent, bass(-20));
    assert_eq!(ask(&mut app, &agent, json!({"do": "save"}))["ok"], true);
    app.write(song.clone());
    ask(&mut app, &agent, bass(-30));
    assert!(app.versions.name(0, "First"));
    let a = ask(&mut app, &agent, json!({"do": "versions"}))["answer"].take();
    assert!(a["unsaved_changes"] == true && a["versions"].as_array().unwrap().len() == 2, "{a}");
    assert!(a["versions"][0]["version"] == 2 && a["versions"][0]["by_an_agent"] == true, "{a}");
    assert!(a["versions"][1]["name"] == "First" && a["versions"][1]["saved"] == "just now", "{a}");

    // What it'd change is said, and nothing's changed.
    let was = app.set.clone();
    let a = ask(&mut app, &agent, json!({"do": "versions", "version": 2}));
    let would = a["answer"]["going_back_would_change"].to_string();
    assert!(would.contains("volume -20 dB, from -30 dB") && app.set == was, "{a}");
    for n in [0, 3] {
        assert!(refused(&ask(&mut app, &agent, json!({"do": "go_back", "version": n})), "from 1 to 2"));
    }

    let on_disk = std::fs::read_to_string(&song).unwrap();
    let a = ask(&mut app, &agent, json!({"do": "go_back", "version": 2}));
    assert!(a["ok"] == true && a["changed"].to_string().contains("Bass") && volume(&app) == -20.0, "{a}");
    assert!(app.dirty);
    assert_eq!(std::fs::read_to_string(&song).unwrap(), on_disk);
    assert_eq!(ask(&mut app, &agent, json!({"do": "undo"}))["ok"], true);
    assert!(volume(&app) == -30.0 && app.set.tracks == was.tracks);

    // A new song saved over it has nothing of the first. It can go back to that all the same, and keep it.
    ask(&mut app, &agent, json!({"do": "wish", "wish": "host.clear() host.add('New', 'Kit')"}));
    app.write(song.clone());
    assert_eq!(ask(&mut app, &agent, json!({"do": "go_back", "version": 1}))["ok"], true);
    let a = ask(&mut app, &agent, json!({"do": "save"}));
    assert!(a["ok"] == true && app.versions.list().len() == 4, "{a}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// It writes in the Wish tab where it's seen, runs that within its limits, and Undo has what was there before.
#[test]
fn it_writes_in_the_wish_tab() {
    let (mut app, agent) = both("tab");
    let no = |a: &Value, why: &str| {
        assert!(a["ok"] == false && a["wrong"].to_string().contains(why), "{a}");
    };
    let text = |app: &App| app.editor.text().trim_end().to_string();
    let example = text(&app);
    app.tab = Tab::Setup;
    let a = ask(&mut app, &agent, json!({"do": "script"}));
    assert!(a["answer"]["only_an_example"] == true && a["answer"]["mistakes"] == json!([]), "{a}");
    no(&ask(&mut app, &agent, json!({"do": "run_script"})), "only the example");

    // Written and not run, with a mistake to put right.
    let a = ask(&mut app, &agent, json!({"do": "write_script", "script": "-- one\nhost.track('Bas').volume = -20"}));
    assert!(a["ok"] == true && a["answer"]["mistakes"][0]["line"] == 2, "{a}");
    assert!(text(&app).starts_with("-- one") && app.panel && app.tab == Tab::Script && volume(&app) != -20.0);
    no(&ask(&mut app, &agent, json!({"do": "run_script"})), "Bas");
    no(&ask(&mut app, &agent, json!({"do": "write_script", "replace": "nothing", "with": "x"})), "isn't in");
    no(&ask(&mut app, &agent, json!({"do": "write_script"})), "whole script");
    let a = ask(&mut app, &agent, json!({"do": "write_script", "replace": "'Bas'", "with": "'Bass'", "run": true}));
    assert!(a["ok"] == true && volume(&app) == -20.0, "{a}");
    assert!(text(&app) == "-- one\nhost.track('Bass').volume = -20" && app.set.script == text(&app));

    // What can't be run isn't written.
    for (script, why) in [("nonsense()", "nonsense"), ("host.command('Save')", "isn't for agents")] {
        no(&ask(&mut app, &agent, json!({"do": "write_script", "script": script, "run": true})), why);
        assert!(text(&app).starts_with("-- one") && app.loops.is_empty());
    }

    // Its loops are the song's own, and held to an agent's limits until somebody there runs it.
    let code = "seq.loop('beat', {every = 1}, function(t) end)";
    let a = ask(&mut app, &agent, json!({"do": "write_script", "script": code, "run": true}));
    assert!(a["answer"]["playing_loops"] == json!(["beat"]) && app.loops == ["beat"] && a["loops"].is_null(), "{a}");
    app.apply_calls(vec![wish::Call::Command("New project".into())]);
    assert!(!app.set.tracks.is_empty() && app.wish_by_agent);

    // Each was a step, back to there being nothing but the example.
    for now in ["-- one\nhost.track('Bass')", "-- one\nhost.track('Bas')", &example] {
        let _ = app.update(Message::Undo);
        assert!(text(&app).starts_with(now), "{}", text(&app));
    }
    assert!(text(&app) == example && app.set.script.is_empty());
    let _ = app.update(Message::Redo);
    assert!(text(&app).starts_with("-- one"));
    let _ = app.update(Message::ScriptRun);
    assert!(!app.wish_by_agent);
}
