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
    let mut pool = Pool::default();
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
