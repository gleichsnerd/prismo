// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! `prismo --mcp`, as an agent has it: every tool, and nothing said but MCP.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use prismo_daw::model::{Instrument, Note, Set};
use serde_json::{Value, json};

#[path = "plugins/mod.rs"]
mod plugins;

struct Agent {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    id: u64,
    /// The tools it was told of that it hasn't used.
    left: Vec<String>,
}

impl Agent {
    fn start(dir: &Path, args: &[&str]) -> Agent {
        let mut child = Command::new(env!("CARGO_BIN_EXE_prismo"))
            .arg("--mcp")
            .args(args)
            .env("XDG_DATA_HOME", dir.join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (to, from) = (child.stdin.take(), BufReader::new(child.stdout.take().unwrap()));
        let mut a = Agent { child, to, from, id: 0, left: vec![] };
        let hello = json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}});
        let said = a.ask("initialize", hello);
        assert_eq!(said["serverInfo"]["name"], "prismo");
        a.say(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        let tools = a.ask("tools/list", json!({}))["tools"].as_array().unwrap().clone();
        assert!(
            tools
                .iter()
                .all(|t| t["inputSchema"]["type"] == "object" && !t["description"].as_str().unwrap().is_empty())
        );
        a.left = tools.iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        a
    }

    fn say(&mut self, what: Value) {
        writeln!(self.to.as_mut().unwrap(), "{what}").unwrap();
    }

    /// What's answered. Every line there is has to be MCP, or this stops.
    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.say(json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            self.from.read_line(&mut line).unwrap();
            let mut v: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"));
            assert_eq!(v["jsonrpc"], "2.0", "{line}");
            if v["id"] == self.id {
                assert!(v["error"].is_null(), "{line}");
                return v["result"].take();
            }
        }
    }

    fn call(&mut self, tool: &str, args: Value) -> (bool, Value) {
        self.left.retain(|t| t != tool);
        let mut a = self.ask("tools/call", json!({"name": tool, "arguments": args}));
        (a["isError"] != true, a["content"].take())
    }

    /// What a tool says, when it does what it's asked.
    #[track_caller]
    fn done(&mut self, tool: &str, args: Value) -> String {
        let (ok, said) = self.call(tool, args);
        assert!(ok, "{tool}: {said}");
        said[0]["text"].as_str().unwrap().into()
    }

    #[track_caller]
    fn refused(&mut self, tool: &str, args: Value) -> String {
        let (ok, said) = self.call(tool, args);
        assert!(!ok, "{tool}: {said}");
        said[0]["text"].as_str().unwrap().into()
    }

    /// It goes when whoever's asking does.
    fn ends(mut self) {
        drop(self.to.take());
        for _ in 0..500 {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = self.child.kill();
        panic!("it's still going");
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prismo-mcp-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn an_agent_uses_every_tool() {
    let dir = folder("tools");
    let song = dir.join("song.prismo");
    let mut set = Set::demo();
    let was = set.to_json();
    std::fs::write(&song, &was).unwrap();
    let mut a = Agent::start(&dir, &[song.to_str().unwrap(), "--silent"]);

    let page = a.done("wish_reference", json!({}));
    assert_eq!(page, include_str!("../../wish/docs/reference.md"));
    let same = a.ask("resources/read", json!({"uri": "prismo://wish-reference"}));
    assert_eq!(same["contents"][0]["text"], page);

    // It looks about.
    let all = a.done("read_song", json!({}));
    assert!(all.contains("\"Bass\"") && all.contains("\"Drums\""), "{all}");
    let some = a.done("read_song", json!({"tracks": ["Bass"], "bars": "1-4", "as_wish": true}));
    assert!(some.contains("host.add(\"Bass\"") && !some.contains("host.add(\"Drums\""), "{some}");
    assert!(a.refused("read_song", json!({"tracks": ["Bess"]})).contains("no track called Bess"));
    assert!(a.done("find_sounds", json!({})).contains("such_as"));
    assert!(a.done("find_sounds", json!({"find": "bass"})).contains("Bass"));
    assert!(a.done("find_effects", json!({})).contains("eq4"));
    assert!(a.done("find_effects", json!({"kind": "eq4"})).contains("band_1_gain"));
    assert!(a.done("find_commands", json!({"find": "duplicate"})).contains("Duplicate"));

    // It tries something, puts it right, and does it.
    let slip = "host.track('Bass').volume = -30\nhost.trck('Bass')";
    let said = a.refused("check_wish", json!({"wish": slip}));
    assert!(said.contains("line 2") && said.contains("as it was"), "{said}");
    a.refused("run_wish", json!({"wish": slip}));
    a.refused("run_wish", json!({}));
    let code = "host.add('New', 'Kit'):clip(0, 4, 'c1 d1')\nhost.track('Bass').volume = -30";
    assert!(a.done("check_wish", json!({"wish": code})).starts_with("It would change"));
    assert!(!a.done("read_song", json!({})).contains("\"New\""));
    let said = a.done("run_wish", json!({"wish": code}));
    assert!(said.contains("Added the track New") && said.contains("volume -30"), "{said}");
    assert!(a.done("do_command", json!({"name": "Duplicate the track", "track": "New"})).starts_with("Changed"));
    assert!(a.refused("do_command", json!({"name": "Save"})).contains("isn't for agents"));

    assert!(a.done("go_to_bar", json!({"bar": 3})).contains("at bar 3"));
    assert!(a.done("play", json!({})).contains("Playing"));
    let looped = a.done("run_wish", json!({"wish": "seq.loop('l', {every = 1}, function(t) end)"}));
    assert!(looped.contains("going: l"), "{looped}");
    assert!(!a.done("stop_loops", json!({})).contains("going"));
    assert!(a.done("stop", json!({})).contains("Stopped"));

    // It writes where whoever's there would see it.
    assert!(a.done("read_script", json!({})).contains("only_an_example"));
    let wrote = a.done("write_script", json!({"script": "seq.loop('tab', {every = 1}, function(t) end)", "run": true}));
    assert!(wrote.contains("script changed") && wrote.contains("\"tab\""), "{wrote}");
    assert!(a.done("run_script", json!({})).contains("\"tab\""));
    a.done("undo", json!({}));

    // It listens.
    let (ok, heard) = a.call("report", json!({"bars": "1-4", "picture": true}));
    assert!(ok && heard[0]["text"].as_str().unwrap().contains("LUFS"), "{}", heard[0]);
    assert!(heard[1]["mimeType"] == "image/png" && heard[1]["data"].as_str().unwrap().starts_with("iVBOR"));
    let changes = a.done("report", json!({"bars": "1-4", "against": "start"}));
    assert!(changes.contains("Bass") && changes.contains("quieter"), "{changes}");

    // The file's how it was last saved, and there's going back to that.
    assert!(a.done("list_versions", json!({})).contains("\"last_save\":true"));
    assert!(a.done("list_versions", json!({"version": 1})).contains("going_back_would_change"));
    assert!(a.done("go_back_to_version", json!({"version": 1})).contains("New"));
    a.done("undo", json!({}));

    // And lets it go.
    assert!(a.done("undo", json!({})).contains("New"));
    a.done("redo", json!({}));
    a.done("undo", json!({}));
    a.done("undo", json!({}));
    a.refused("undo", json!({}));
    assert!(a.refused("save", json!({"to": song})).contains("already"));
    let new = dir.join("new.prismo");
    assert!(a.done("save", json!({"to": new})).contains("new.prismo"));
    assert!(a.left.is_empty(), "nothing here uses {:?}", a.left);
    a.ends();
    assert_eq!(std::fs::read_to_string(&song).unwrap(), was);
    set = Set::from_json(&std::fs::read_to_string(&new).unwrap()).unwrap();
    assert!(set.tracks.iter().all(|t| t.name != "New" && t.volume != -30.0));
    let _ = std::fs::remove_dir_all(&dir);
}

fn note(start: f64) -> Note {
    Note { key: 36, start, length: 0.25, velocity: 0.8, chance: 1.0, flam: false, touch: None }
}

/// A hundred tracks, one of them a plugin that talks: it's read a bit at a time, and nothing gets among the answers.
#[test]
fn a_big_song_with_a_noisy_plugin() {
    let dir = folder("big");
    let mut set = Set::default();
    for n in 0..100 {
        let t = set.add_track(&format!("Track {n}"), Instrument::kit());
        for bar in 0..32 {
            let c = set.add_clip(t, bar as f64 * 4.0, 4.0).unwrap();
            let clip = set.clip_mut(c).unwrap();
            clip.notes = (0..16).map(|i| note(i as f64 * 0.25)).collect();
        }
    }
    let plugin = plugins::parts();
    if let Some(p) = &plugin {
        let id = prismo_daw::clap_host::list(p).unwrap()[0].id.clone();
        let path = p.to_string_lossy().into_owned();
        set.add_track("Noisy", Instrument::Plugin { path, id, name: "Parts".into(), state: None, values: vec![] });
    }
    let song = dir.join("song.prismo");
    std::fs::write(&song, set.to_json()).unwrap();
    let mut a = Agent::start(&dir, &[song.to_str().unwrap(), "--silent"]);
    for args in [json!({}), json!({"as_wish": true}), json!({"tracks": ["Track 7"]})] {
        let said = a.done("read_song", args.clone());
        assert!(said.len() < 42_000, "{args}: {}", said.len());
    }
    let all = a.done("read_song", json!({}));
    assert!((0..100).all(|n| all.contains(&format!("\"Track {n}\""))));
    let some = a.done("read_song", json!({"tracks": ["Track 7", "Track 8"], "bars": "9-10", "as_wish": true}));
    assert!(some.contains("track_7:clip(32") && some.matches(":clip(").count() == 4, "{some}");
    a.ends();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = plugin.map(std::fs::remove_file);
}

/// With no song named it's for the one in Prismo's window, once whoever's there lets it in.
#[cfg(unix)]
#[test]
fn the_song_that_is_open() {
    use prismo_daw::ui::{App, Message};
    let dir = folder("open");
    let mut a = Agent::start(&dir, &[]);
    let said = a.refused("read_song", json!({}));
    assert!(said.contains("Setup") && said.contains("Let agents use Prismo"), "{said}");

    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::LetAgents(true));
    // (A test's window has its door out of the way. This is where the real one's is.)
    let at = std::env::temp_dir().join(format!("prismo-agents-{}", std::process::id())).join("socket");
    let place = std::fs::read_dir(dir.join("data")).ok().and_then(|mut d| d.next()).map(|d| d.unwrap().path());
    let place = place.unwrap_or(dir.join("data/prismo")).join("agents.d");
    std::fs::create_dir_all(&place).unwrap();
    std::os::unix::fs::symlink(&at, place.join("socket")).unwrap();
    let agent = std::thread::spawn(move || {
        let song = a.done("read_song", json!({}));
        let did = a.done("run_wish", json!({"wish": "host.track('Bass').volume = -30"}));
        let heard = a.done("report", json!({"bars": "1-2"}));
        let kept = a.refused("save", json!({}));
        (a, song, did, heard, kept)
    });
    while !agent.is_finished() {
        let _ = app.update(Message::Tick);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (mut a, song, did, heard, _) = agent.join().unwrap();
    assert!(song.contains("\"Bass\"") && did.contains("Bass: volume -30 dB") && heard.contains("LUFS"));
    assert_eq!(app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().volume, -30.0);
    let _ = app.update(Message::Undo);
    assert_ne!(app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().volume, -30.0);

    // Shut again, it's told.
    let _ = app.update(Message::LetAgents(false));
    assert!(a.refused("play", json!({})).contains("agents"));
    a.ends();
    let _ = std::fs::remove_dir_all(&dir);
}
