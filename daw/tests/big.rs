// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A song of a hundred tracks: does it play, draw, change, save and open again in good time?
//! Slow, and it's a release build that counts: cargo test --release --test big -- --ignored --nocapture

use std::sync::Arc;
use std::time::{Duration, Instant};

use iced_test::core::Size;
use iced_test::core::renderer::Headless;
use iced_test::futures::futures::executor::block_on;
use iced_test::runtime::user_interface::{Cache, UserInterface};
use prismo_daw::audio::{self, Command};
use prismo_daw::model::{AudioPart, Instrument, Kind, Note, SOUNDS, Set, Sound};
use prismo_daw::pool::{Audio, Pool};
use prismo_daw::ui::{App, Message, View, style};

type Renderer = iced::Renderer;

const RATE: f64 = 48000.0;
const BARS: usize = 96;

fn big() -> (Set, Pool) {
    let mut s = Set { looping: false, ..Set::default() };
    let mut pool = Pool { rate: RATE, ..Pool::default() };
    let sounds: Vec<u64> = (0..10)
        .map(|k| {
            let id = s.new_id();
            let data = (0..2 * 48000 * 8).map(|i| ((i / 2) as f32 * (0.01 + k as f32 * 0.003)).sin() * 0.2).collect();
            pool.sounds.insert(id, Arc::new(Audio::new(data)));
            s.sounds.push(Sound { id, name: format!("Take {k}"), path: format!("take {k}.wav") });
            id
        })
        .collect();
    for t in 0..100 {
        let audio = t % 5 >= 3;
        let id = if audio {
            s.add_track_of(&format!("Audio {t}"), Kind::Audio, Instrument::kit())
        } else if t % 5 == 0 {
            s.add_track(&format!("Drums {t}"), Instrument::kit())
        } else {
            s.add_track(&format!("Synth {t}"), Instrument::prism(Some(SOUNDS[t % SOUNDS.len()].0)))
        };
        for b in (0..BARS).step_by(4) {
            // Not everything all the time: a part rests one time in three.
            if (b / 4 + t) % 3 == 0 {
                continue;
            }
            let c = s.add_clip(id, b as f64 * 4.0, 16.0).unwrap();
            let c = s.clip_mut(c).unwrap();
            if audio {
                c.audio = Some(AudioPart { sound: sounds[t % 10], ..AudioPart::default() });
            } else {
                c.notes = (0..32)
                    .map(|n| Note {
                        key: if t % 5 == 0 { 36 + (n * 7 % 12) as u8 } else { 40 + ((n * 5 + t) % 30) as u8 },
                        start: n as f64 * 0.5,
                        length: 0.45,
                        velocity: 0.7,
                        ..Note::default()
                    })
                    .collect();
            }
        }
        for kind in ["eq4", "compressor"] {
            s.add_device(id, kind);
        }
        s.track_mut(id).unwrap().volume = -24.0;
    }
    (s, pool)
}

#[test]
#[ignore]
fn a_hundred_tracks() {
    let (s, pool) = big();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let time = |name: &str, n: u32, f: &mut dyn FnMut()| {
        let t = Instant::now();
        (0..n).for_each(|_| f());
        println!("{name:<34}{:9.2} ms", ms(t.elapsed()) / n as f64);
    };
    let notes: usize = s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.notes.len()).sum();
    println!(
        "{} tracks, {} clips, {notes} notes",
        s.tracks.len(),
        s.tracks.iter().map(|t| t.clips.len()).sum::<usize>()
    );
    let json = s.to_json();
    println!("its file is {} KB", json.len() / 1024);
    time("writing it", 5, &mut || drop(s.to_json()));
    time("reading it", 5, &mut || assert_eq!(Set::from_json(&json).unwrap().tracks.len(), 100));
    time("a copy of it (each undo step)", 20, &mut || drop(s.clone()));
    // Saved with five hundred steps to undo, opened again, and gone back in.
    {
        let file = std::env::temp_dir().join(format!("prismo-big-{}.prismo", std::process::id()));
        let mut app = prismo_daw::ui::App::new(s.clone(), None, false);
        for i in 0..500 {
            let _ = app.update(Message::Volume(s.tracks[i % 100].id, -(i as f32) / 20.0));
            let _ = app.update(Message::Released);
            // As it does every few seconds.
            if i % 2 == 0 {
                let _ = app.update(Message::BackUp);
            }
        }
        time("saving it, 500 steps done", 1, &mut || drop(app.update(Message::Saved(Some(file.clone())))));
        let _ = app.update(Message::Volume(s.tracks[0].id, -33.0));
        time("saving it again", 1, &mut || drop(app.update(Message::Save)));
        println!("its file is {} KB", std::fs::metadata(&file).unwrap().len() / 1024);
        time("opening it", 1, &mut || drop(app.update(Message::OpenPath(file.clone()))));
        time("undoing what was done before", 10, &mut || drop(app.update(Message::Undo)));
        let _ = std::fs::remove_file(&file);
    }

    // Playing, in blocks of 512 (10.7 ms each).
    for cores in [1, prismo_daw::cores::available()] {
        let (mut p, mut h) = audio::player(RATE);
        p.use_cores(cores, false);
        let t = Instant::now();
        let (instruments, devices) = audio::engines(&s, RATE);
        println!("making its instruments             {:9.2} ms", ms(t.elapsed()));
        h.send(Command::Pool(Arc::new(pool.clone())));
        let plan = Arc::new(prismo_daw::plan::plan(&s));
        h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
        h.send(Command::Play);
        let mut out = vec![0f32; 1024];
        let mut took: Vec<f64> = (0..3000)
            .map(|_| {
                let t = Instant::now();
                p.process(&mut out);
                ms(t.elapsed())
            })
            .collect();
        let worst = (0..3000).max_by(|a, b| took[*a].total_cmp(&took[*b])).unwrap();
        println!("(the slowest is block {worst})");
        took.sort_by(f64::total_cmp);
        println!(
            "a block on {cores} cores: usually {:.2} ms, 99 in 100 under {:.2}, worst {:.2} (there's 10.67)",
            took[1500], took[2970], took[2999]
        );
    }

    // The window. The simulator is the only way in for the fonts.
    drop(iced_test::simulator::Simulator::<Message>::with_settings(
        iced::Settings { fonts: style::FONTS.iter().map(|f| (*f).into()).collect(), ..Default::default() },
        iced::widget::space(),
    ));
    let mut app = App::new(s.clone(), None, false);
    app.pool = pool;
    let first = app.set.tracks[0].id;
    time("one change (a fader moved)", 50, &mut || drop(app.update(Message::Volume(first, -10.0))));
    time("one change of its own to undo", 30, &mut || drop(app.update(Message::Mute(first))));
    time("undoing one", 20, &mut || drop(app.update(Message::Undo)));
    time("a tick", 100, &mut || drop(app.update(Message::Tick)));
    for view in [View::Arrange, View::Clips, View::Mixer] {
        let _ = app.update(Message::SetView(view));
        // The first time it's shown, and then each frame after, with what's kept from the last.
        let mut renderer = block_on(Renderer::new(style::SANS, 14.0.into(), Some("tiny-skia"))).unwrap();
        let size = Size::new(1480.0, 940.0);
        let mut kept = Some(Cache::default());
        for (name, n) in [("the first time", 1), ("each time after", 30)] {
            time(&format!("laying out {view:?}, {name}"), n, &mut || {
                let ui: UserInterface<'_, Message, _, _> =
                    UserInterface::build(app.view(), size, kept.take().unwrap(), &mut renderer);
                kept = Some(ui.into_cache());
            });
        }
    }
}

/// How much memory this program has now, in MB.
fn memory() -> f64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    s.split(' ').nth(1).and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0) * 4096.0 / 1e6
}

/// It goes round and round, changed, saved and opened as it does. SOAK is how many minutes.
#[test]
#[ignore]
fn for_hours() {
    let minutes: f64 = std::env::var("SOAK").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let (mut s, pool) = big();
    (s.looping, s.loop_start, s.loop_end) = (true, 0.0, BARS as f64 * 4.0);
    let (mut p, mut h) = audio::player(RATE);
    p.use_cores(prismo_daw::cores::available(), true);
    let (instruments, devices) = audio::engines(&s, RATE);
    let plan = Arc::new(prismo_daw::plan::plan(&s));
    h.send(Command::Pool(Arc::new(pool)));
    h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
    h.send(Command::Play);
    let mut out = vec![0f32; 1024];
    let from = Instant::now();
    let (mut blocks, mut slow, mut bad, mut first) = (0u64, 0u64, 0u64, 0.0);
    while from.elapsed().as_secs_f64() < minutes * 60.0 {
        let t = Instant::now();
        p.process(&mut out);
        slow += (t.elapsed().as_secs_f64() > 512.0 / RATE) as u64;
        bad += out.iter().any(|x| !x.is_finite() || x.abs() > 8.0) as u64;
        blocks += 1;
        // Every ten seconds of it, a change; every minute, there and back through its file.
        if blocks % 940 == 0 {
            let k = (blocks / 940) as usize;
            s.tracks[k % 100].volume = -24.0 - (k % 5) as f32;
            if k.is_multiple_of(6) {
                let back = Set::from_json(&s.to_json()).unwrap();
                assert!(back == s, "it came back as it was");
                s = back;
            }
            let plan = Arc::new(prismo_daw::plan::plan(&s));
            let (instruments, devices) = (vec![], vec![]);
            h.send(Command::Song { set: Arc::new(s.clone()), plan, instruments, devices, values: vec![] });
            h.collect();
        }
        if blocks == 5000 {
            first = memory();
        }
        if blocks % 10000 == 0 {
            println!("  after {:.0} minutes of it, {:.0} MB", blocks as f64 * 512.0 / RATE / 60.0, memory());
        }
    }
    let played = blocks as f64 * 512.0 / RATE / 60.0;
    println!("{played:.0} minutes of it played in {minutes}: {slow} of {blocks} blocks were late, {bad} were wrong");
    println!("memory: {first:.0} MB near the start, {:.0} MB at the end", memory());
    assert_eq!(bad, 0);
    assert!(memory() < first * 1.1 + 20.0);
}

/// It plays, a block at a time as a sound card asks for them, while an agent has the open window
/// read it, change it and listen to it. Are more blocks late than with no agent there?
#[test]
#[ignore]
fn an_agent_meanwhile() {
    let (s, pool) = big();
    let cores = prismo_daw::cores::available();
    let play = |until: Arc<std::sync::atomic::AtomicBool>, least: usize| {
        let (s, pool) = (s.clone(), pool.clone());
        std::thread::spawn(move || {
            let (mut p, mut h) = audio::player(RATE);
            p.use_cores(cores, true);
            let (instruments, devices) = audio::engines(&s, RATE);
            h.send(Command::Pool(Arc::new(pool)));
            let plan = Arc::new(prismo_daw::plan::plan(&s));
            h.send(Command::Song { set: Arc::new(s), plan, instruments, devices, values: vec![] });
            h.send(Command::Play);
            let mut out = vec![0f32; 1024];
            // The first blocks set everything up.
            (0..50).for_each(|_| p.process(&mut out));
            let block = Duration::from_secs_f64(512.0 / RATE);
            let mut took = vec![];
            while took.len() < least || !until.load(std::sync::atomic::Ordering::Relaxed) {
                let t = Instant::now();
                p.process(&mut out);
                took.push(t.elapsed().as_secs_f64() * 1000.0);
                std::thread::sleep(block.saturating_sub(t.elapsed()));
            }
            took.sort_by(f64::total_cmp);
            let late = took.iter().filter(|t| **t > block.as_secs_f64() * 1000.0).count();
            let n = took.len();
            println!(
                "{n} blocks: usually {:.2} ms, 99 in 100 under {:.2}, worst {:.2}, {late} late",
                took[n / 2],
                took[n * 99 / 100],
                took[n - 1]
            );
        })
    };
    let done = Arc::new(std::sync::atomic::AtomicBool::new(true));
    println!("alone");
    play(done.clone(), 1500).join().unwrap();

    done.store(false, std::sync::atomic::Ordering::Relaxed);
    let mut app = App::new(s.clone(), None, false);
    app.pool = pool.clone();
    let _ = app.update(Message::LetAgents(true));
    let at = std::env::temp_dir().join(format!("prismo-agents-{}", std::process::id())).join("socket");
    let mut way = prismo_daw::link::Way::to(at).unwrap();
    println!("with an agent");
    let playing = play(done.clone(), 1500);
    let agent = std::thread::spawn(move || {
        for ask in [
            r#"{"do": "song"}"#,
            r#"{"do": "wish", "wish": "host.track(\"Drums 0\").volume = -20"}"#,
            r#"{"do": "report", "bars": "1-24"}"#,
        ] {
            let t = Instant::now();
            let said = way.ask(ask);
            println!("{:.1} s for {ask}: {}", t.elapsed().as_secs_f64(), said.chars().take(60).collect::<String>());
        }
    });
    let mut longest = Duration::ZERO;
    while !agent.is_finished() {
        let t = Instant::now();
        let _ = app.update(Message::Tick);
        longest = longest.max(t.elapsed());
        std::thread::sleep(Duration::from_millis(16));
    }
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    playing.join().unwrap();
    println!("the window was held up for {:.0} ms at most", ms_of(longest));
    let _ = app.update(Message::LetAgents(false));
}

fn ms_of(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// What a very long history costs: thousands of steps, and a plugin whose state is big and new each time.
#[test]
#[ignore]
fn a_long_history() {
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let memory = || {
        let all = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let kb = all.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().split(' ').next()?.parse::<usize>().ok());
        kb.unwrap_or(0) / 1024
    };
    let file = std::env::temp_dir().join(format!("prismo-long-{}.prismo", std::process::id()));
    for (what, song, steps, states) in [
        ("a small song", Set::demo(), 20_000, 0),
        ("a big plugin", Set::demo(), 2_000, 300),
        ("a hundred tracks", big().0, 2_000, 0),
    ] {
        let mut app = App::new(song, None, false);
        let owner = app.set.tracks[0].id;
        if states > 0 {
            let _ = app.update(Message::AddDevice(owner, "eq4".into()));
        }
        let mut seed = 1u64;
        let (began, mut slowest) = (Instant::now(), 0f64);
        for i in 0..steps {
            if states > 0 && i % (steps / states) == 0 {
                // A megabyte that can't be packed any smaller, as base64.
                let state: String = (0..1_000_000)
                    .map(|_| {
                        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"[(seed >> 58) as usize]
                            as char
                    })
                    .collect();
                app.set.tracks[0].devices[0].state = Some(state);
            }
            let t = Instant::now();
            let id = app.set.tracks[i % app.set.tracks.len()].id;
            let _ = app.update(Message::Volume(id, -((i % 400) as f32) / 10.0));
            let _ = app.update(Message::Released);
            slowest = slowest.max(ms(t));
            if i % 4 == 0 {
                let _ = app.update(Message::BackUp);
            }
        }
        println!(
            "{what}, {steps} steps: {:.1} ms each, {slowest:.0} at the worst, {} MB in use",
            ms(began) / steps as f64,
            memory()
        );
        for name in ["saving it", "and again"] {
            let t = Instant::now();
            let _ = app.update(Message::Saved(Some(file.clone())));
            println!("  {name}: {:.0} ms. {}", ms(t), app.status);
            let _ = app.update(Message::Volume(owner, -33.0));
            let _ = app.update(Message::Released);
        }
        println!("  its file is {} MB", std::fs::metadata(&file).unwrap().len() / 1_000_000);
        drop(app);
        let mut app = App::new(Set::default(), None, false);
        let t = Instant::now();
        let _ = app.update(Message::OpenPath(file.clone()));
        println!("  opening it: {:.0} ms, {} MB in use", ms(t), memory());
        let t = Instant::now();
        (0..50).for_each(|_| drop(app.update(Message::Undo)));
        println!("  an undo: {:.1} ms", ms(t) / 50.0);
        let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::History));
        let t = Instant::now();
        let _ = app.view();
        println!("  the History page: {:.1} ms", ms(t));
        let t = Instant::now();
        let _ = app.update(Message::Compress(50));
        println!("  compressing it: {:.0} ms", ms(t));
    }
    let _ = std::fs::remove_file(&file);
}
