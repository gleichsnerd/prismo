// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! `prismo --headless`, as whoever runs it has it: requests in, answers out, and nothing left behind.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use prismo_daw::model::{AudioPart, Instrument, Kind, Set, Sound};
use serde_json::{Value, json};

#[path = "plugins/mod.rs"]
mod plugins;

struct Prismo {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
}

impl Prismo {
    /// With somewhere of its own for what it keeps between songs.
    fn start(dir: &Path, args: &[&str]) -> Prismo {
        let mut child = Command::new(env!("CARGO_BIN_EXE_prismo"))
            .arg("--headless")
            .args(args)
            .env("XDG_DATA_HOME", dir.join("data"))
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (to, from) = (child.stdin.take(), BufReader::new(child.stdout.take().unwrap()));
        Prismo { child, to, from }
    }

    fn line(&mut self, line: &str) -> Value {
        let to = self.to.as_mut().unwrap();
        writeln!(to, "{line}").unwrap();
        to.flush().unwrap();
        let mut said = String::new();
        self.from.read_line(&mut said).unwrap();
        serde_json::from_str(&said).unwrap_or_else(|e| panic!("{e}: {said:?}"))
    }

    fn ask(&mut self, what: Value) -> Value {
        self.line(&what.to_string())
    }

    #[track_caller]
    fn done(&mut self, what: Value) -> Value {
        let a = self.ask(what);
        assert_eq!(a["ok"], true, "{a}");
        a
    }

    /// It ends by itself, before long.
    fn ends(mut self) -> bool {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            if self.child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        false
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prismo-headless-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn files(dir: &Path) -> Vec<String> {
    let mut all: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).collect();
    all.sort();
    all
}

#[test]
fn a_song_is_worked_on() {
    let dir = folder("work");
    let song = dir.join("song.prismo");
    std::fs::write(&song, Set::demo().to_json()).unwrap();
    // Somebody has it open in a window, and hasn't saved.
    let backup = dir.join("song.autosave.prismo");
    std::fs::write(&backup, "theirs").unwrap();
    let was = std::fs::read(&song).unwrap();
    let new = dir.join("new.prismo");

    // As it's told, or because there's no sound card here.
    let mut p = Prismo::start(&dir, &[song.to_str().unwrap()]);
    let a = p.done(json!({"id": "a", "do": "wish", "wish": "host.add('Lead', 'Kit'):clip(0, 4, 'c1 d1')"}));
    assert_eq!(a["id"], "a");
    assert!(a["changed"][0].as_str().unwrap().starts_with("Added the track Lead"), "{a}");
    assert_eq!(p.done(json!({"do": "play"}))["playing"], true);
    let from = p.done(json!({"do": "song"}))["beat"].as_f64().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let on = p.done(json!({"do": "song"}))["beat"].as_f64().unwrap() - from;
    assert!((0.3..4.0).contains(&on), "{on} beats in half a second");
    assert_eq!(p.done(json!({"do": "stop"}))["playing"], false);
    p.done(json!({"do": "undo"}));
    p.done(json!({"do": "wish", "wish": "host.track('Bass').volume = -21"}));

    // What can't be asked is answered, and it goes on.
    let a = p.line("what?");
    assert!(a["ok"] == false && a["bar"].as_u64() > Some(0), "{a}");
    assert_eq!(p.line("[1]")["ok"], false);
    let a = p.ask(json!({"id": 7, "do": "dance"}));
    assert!(a["ok"] == false && a["id"] == 7, "{a}");
    assert_eq!(p.ask(json!({"do": "wish", "wsh": "x"}))["ok"], false);
    assert_eq!(p.ask(json!({"do": "command", "name": "Save"}))["ok"], false);

    // Only ever to a new file.
    let a = p.ask(json!({"do": "save", "to": song}));
    assert!(a["ok"] == false && a["wrong"]["what"].as_str().unwrap().contains("already"), "{a}");
    p.done(json!({"do": "save", "to": new}));
    assert_eq!(p.ask(json!({"do": "save", "to": new}))["ok"], false);
    p.done(json!({"do": "quit"}));
    assert!(p.ends());

    let saved = Set::from_json(&std::fs::read_to_string(&new).unwrap()).unwrap();
    assert!(saved.tracks.iter().any(|t| t.name == "Bass" && t.volume == -21.0));
    assert!(saved.tracks.iter().all(|t| t.name != "Lead"));
    assert_eq!(std::fs::read(&song).unwrap(), was);
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), "theirs");
    assert_eq!(files(&dir), ["new.prismo", "song.autosave.prismo", "song.prismo"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recording beside the song still plays from a copy that's somewhere else, and a plugin's process goes when
/// Prismo's does, however that comes about.
#[test]
fn recordings_and_plugins_come_along() {
    let dir = folder("sounds");
    let (home, away) = (dir.join("home"), dir.join("away"));
    for d in [&home, &away, &dir.join("data/prismo")] {
        std::fs::create_dir_all(d).unwrap();
    }
    // As it's switched on in Setup.
    std::fs::write(dir.join("data/prismo/sandbox"), "on").unwrap();
    let tone: Vec<f32> = (0..48000).flat_map(|i| [(i as f32 * 0.05).sin() * 0.3; 2]).collect();
    prismo_daw::pool::write_wav(&home.join("take.wav"), &tone, 48000).unwrap();
    let mut set = Set::default();
    let voice = set.add_track_of("Voice", Kind::Audio, Instrument::kit());
    let sound = set.new_id();
    set.sounds.push(Sound { id: sound, name: "take".into(), path: "take.wav".into() });
    let clip = set.add_clip(voice, 0.0, 2.0).unwrap();
    set.clip_mut(clip).unwrap().audio = Some(AudioPart { sound, ..AudioPart::default() });
    let plugin = plugins::parts();
    if let Some(p) = &plugin {
        let id = prismo_daw::clap_host::list(p).unwrap()[0].id.clone();
        let path = p.to_string_lossy().into_owned();
        set.add_track("Parts", Instrument::Plugin { path, id, name: "Parts".into(), state: None, values: vec![] });
    }
    let song = home.join("song.prismo");
    std::fs::write(&song, set.to_json()).unwrap();

    let mut p = Prismo::start(&dir, &[song.to_str().unwrap(), "--silent"]);
    let a = p.done(json!({"do": "song"}));
    assert_eq!(a["answer"]["missing"], json!([]), "{a}");
    let a = p.done(json!({"do": "report"}));
    assert!(a["answer"]["words"].as_str().unwrap().contains("Voice"), "{a}");
    p.done(json!({"do": "save", "to": away.join("copy")}));
    let children = hosts(p.child.id());
    if cfg!(target_os = "linux") {
        assert_eq!(children.is_empty(), plugin.is_none(), "a plugin's in a process of its own");
    }
    // Whoever was asking stops, without a word.
    drop(p.to.take());
    assert!(p.ends());
    assert!(gone(&children));

    let copy = away.join("copy.prismo");
    let mut p = Prismo::start(&dir, &[copy.to_str().unwrap(), "--silent"]);
    assert_eq!(p.done(json!({"do": "song"}))["answer"]["missing"], json!([]));
    // And here it's stopped in the middle of things.
    let children = hosts(p.child.id());
    p.child.kill().unwrap();
    assert!(p.ends() && gone(&children));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = plugin.map(std::fs::remove_file);
}

/// The processes that one started. (None that can be told, except on Linux.)
fn hosts(of: u32) -> Vec<u32> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|p| {
        let pid = p.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(p.path().join("stat")).ok()?;
        // Its name's in brackets, then how it is, then whose it is.
        let parent = stat.rsplit_once(") ")?.1.split(' ').nth(1)?.parse::<u32>().ok()?;
        (parent == of).then_some(pid)
    })
    .collect()
}

fn gone(all: &[u32]) -> bool {
    let there = |p: &u32| {
        // One that's ended and hasn't been asked after is as good as gone.
        std::fs::read_to_string(format!("/proc/{p}/stat")).is_ok_and(|s| !s.contains(") Z "))
    };
    let until = Instant::now() + Duration::from_secs(10);
    while all.iter().any(there) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    !all.iter().any(there)
}
