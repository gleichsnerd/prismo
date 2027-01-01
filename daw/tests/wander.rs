// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Somebody clicking about at random, for as long as they're let: `STEPS=2000 SEEDS=50 cargo test
//! --test wander`. By itself in here, for it has a folder of its own to put things in.

use iced::Point;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::{Operation, Outcome, black_box};
use iced::keyboard::{Event as Key, Modifiers};
use iced::mouse::{Button, Event as Mouse, ScrollDelta};
use iced_test::runtime::{UserInterface, user_interface::Cache};
use iced_test::simulator::Simulator;
use prismo_daw::model::{Instrument, Kind, Set};
use prismo_daw::ui::say::{self, Ask, Node, Role};
use prismo_daw::ui::{App, Message, View};

fn through<T>(app: &App, mut op: impl Operation<T>) -> T {
    let mut renderer = iced_test::futures::futures::executor::block_on(<iced::Renderer as Headless>::new(
        prismo_daw::ui::style::SANS,
        13.0.into(),
        Some("tiny-skia"),
    ))
    .expect("a renderer");
    let mut ui = UserInterface::build(app.view(), iced::Size::new(1480.0, 940.0), Cache::new(), &mut renderer);
    ui.operate(&renderer, &mut black_box(&mut op));
    match op.finish() {
        Outcome::Some(t) => t,
        _ => panic!("it came back with nothing"),
    }
}

fn look(app: &App) -> Vec<Node> {
    through(app, say::look())
}

/// What comes of something done with the mouse: a click, two, a right one, a drag there or thereabouts,
/// a drag that's called off, a turn of the wheel.
fn mouse(app: &App, size: iced::Size, how: usize, a: Point, b: Point, held: Modifiers) -> Vec<Message> {
    let settings = iced::Settings { default_font: prismo_daw::ui::style::SANS, ..iced::Settings::default() };
    let mut ui = Simulator::with_size(settings, size, app.view());
    let go = |ui: &mut Simulator<'_, Message>, to: Point, e: Mouse| {
        ui.point_at(to);
        let _ = ui.simulate([iced::Event::Mouse(e)]);
    };
    let _ = ui.simulate([iced::Event::Keyboard(Key::ModifiersChanged(held))]);
    let button = if how == 2 { Button::Right } else { Button::Left };
    let near = Point::new(a.x + (b.x - a.x) / 20.0, a.y + (b.y - a.y) / 20.0);
    match how {
        0..=2 => {
            for _ in 0..if how == 1 { 2 } else { 1 } {
                go(&mut ui, a, Mouse::ButtonPressed(button));
                go(&mut ui, a, Mouse::ButtonReleased(button));
            }
        }
        3..=5 => {
            let to = if how == 4 { near } else { b };
            go(&mut ui, a, Mouse::ButtonPressed(button));
            for i in 1..=4 {
                let p = Point::new(a.x + (to.x - a.x) * i as f32 / 4.0, a.y + (to.y - a.y) * i as f32 / 4.0);
                go(&mut ui, p, Mouse::CursorMoved { position: p });
            }
            if how == 5 {
                let _ = ui.tap_key(iced::keyboard::key::Named::Escape);
            }
            go(&mut ui, to, Mouse::ButtonReleased(button));
        }
        _ => {
            let delta = ScrollDelta::Lines { x: 0.0, y: if b.y > a.y { -3.0 } else { 3.0 } };
            go(&mut ui, a, Mouse::WheelScrolled { delta });
        }
    }
    ui.into_messages().collect()
}

/// Whether a message is one to open windows of the computer's own, or to make hundreds of files.
fn elsewhere(m: &Message) -> bool {
    use Message::*;
    matches!(
        m,
        Open | Save
            | SaveAs
            | ImportAudio
            | ImportMidi
            | ImportProject
            | BringFind
            | ExportMidi
            | ExportProject
            | ExportStems
            | ExportGo
            | FilmPick
            | WishOpen
            | SaveWish(_)
            | MakeLibrary
            | ScanPlugins
            | AddFolder
            | Collect
    )
}

/// A song with some of everything in it.
fn full() -> App {
    let mut app = App::new(Set::demo(), None, false);
    let t: Vec<u64> = app.set.tracks.iter().map(|t| t.id).collect();
    let sound: Vec<f32> = (0..96_000).map(|i| (i as f32 * 0.03).sin() * 0.3).collect();
    let sound = std::sync::Arc::new(prismo_daw::pool::Audio::new(sound));
    for m in [
        Message::AddLayer(t[1]),
        Message::AddLayer(t[1]),
        Message::SelectTrack(t[2]),
        Message::AddTrack(Kind::Group, Instrument::kit()),
        Message::AddTrack(Kind::Return, Instrument::kit()),
        Message::AddTrack(Kind::Audio, Instrument::kit()),
        Message::AudioLoaded(vec![("words.wav".into(), Ok(sound))]),
        Message::GridFromSong,
    ] {
        let _ = app.update(m);
    }
    let to = app.set.tracks.iter().find(|t| t.kind == Kind::Return).unwrap().name.clone();
    let _ = app.update(Message::AddSend(t[0], to));
    app
}

/// Something done to the song as a whole, or to clips that are there several times.
fn to_song(app: &App, dice: &mut dyn FnMut(usize) -> usize) -> Vec<Message> {
    use Message::*;
    let clips: Vec<(u64, usize)> =
        app.set.tracks.iter().flat_map(|t| &t.clips).map(|c| (c.id, c.notes.len())).collect();
    let clip = clips.get(dice(clips.len())).copied();
    let part = dice(app.set.markers.len());
    match (dice(15), clip) {
        (13, Some((c, _))) => vec![OpenClip(c), LoopClip],
        (14, _) => vec![LoopAlone],
        (6, _) if app.set.length() < 1500.0 => vec![PartTwice(part)],
        (7, _) => vec![PartLater(part, part)],
        (8, _) => vec![PartOut(part)],
        (9, _) => vec![MoveMarker(part, dice(40) as f64 * 4.0)],
        (10, _) => vec![ShiftSong(dice(5) as i32 - 2), ShiftSung],
        (11, _) => vec![FadeOut],
        (12, _) => vec![AddMarker(dice(40) as f64 * 4.0)],
        (0, _) => vec![MakeSong],
        (1, _) => vec![UsePattern(dice(prismo_daw::patterns::ALL.len()))],
        (2, Some((c, _))) => vec![FillPart(c)],
        (3, Some((c, n))) if n > 0 => vec![OpenClip(c), DeleteNote(dice(n)), MatchTwins],
        (4, Some((c, _))) => vec![OpenClip(c), ClipReverse, Idea(prismo_daw::edit::Idea::Tune)],
        (_, Some((c, _))) => vec![OpenClip(c), Split, MatchTwins, ClipBars(if dice(2) == 0 { 1 } else { -1 })],
        _ => vec![MakeSong],
    }
}

/// Something done to the tracks themselves, which a click at random seldom is.
fn to_tracks(app: &App, dice: &mut dyn FnMut(usize) -> usize) -> Vec<Message> {
    use Message::*;
    let s = &app.set;
    let Some(a) = s.tracks.get(dice(s.tracks.len())).map(|t| t.id) else { return vec![] };
    let b = s.tracks[dice(s.tracks.len())].id;
    let c = if dice(8) == 0 { s.master.id } else { s.tracks[dice(s.tracks.len())].id };
    let groups: Vec<String> = s.tracks.iter().filter(|t| t.kind == Kind::Group).map(|t| t.name.clone()).collect();
    let mut into = groups;
    into.push("Master".into());
    match dice(12) {
        0..=3 => vec![TrackHold(a), TrackOver(b), TrackOver(c), TrackDrop],
        4 => vec![DuplicateTrack(a)],
        5 => vec![RemoveTrack(a)],
        6 => vec![Output(a, into.swap_remove(dice(into.len())))],
        7 => vec![MoveTrack(a, if dice(2) == 0 { 1 } else { -1 })],
        8 => vec![Fold(a)],
        9 => vec![AddLayer(a)],
        10 => vec![SelectTrack(a), AddTrack(Kind::Group, Instrument::kit())],
        _ => {
            let what = prismo_daw::preview::Hear::Pattern(dice(prismo_daw::patterns::ALL.len()));
            vec![
                PickUp(what),
                if app.view == View::Clips { DropIn(Some(b), dice(6)) } else { DropOn(Some(b), dice(40) as f64) },
            ]
        }
    }
}

/// What's always so of a song, whatever's been done to it: what isn't.
fn amiss(app: &App) -> Vec<String> {
    let s = &app.set;
    let mut bad = vec![];
    let mut say = |x: String| bad.push(x);
    let place = |id: u64| s.tracks.iter().position(|t| t.id == id);
    let mut ids = std::collections::HashSet::new();
    let mut names = |id: u64| ids.insert(id);
    for t in s.all_tracks() {
        let devices = t.devices.iter().map(|d| d.id);
        let clips = t.clips.iter().map(|c| c.id).chain(t.slots.iter().map(|x| x.clip.id));
        for id in std::iter::once(t.id).chain(devices).chain(clips) {
            if !names(id) {
                say(format!("two things called {id}, on {}", t.name));
            }
        }
    }
    for (i, t) in s.tracks.iter().enumerate() {
        let n = &t.name;
        if let Some(g) = t.output {
            match s.track(g) {
                Some(x) if x.kind == Kind::Group => {}
                _ => say(format!("{n} is in a group that isn't there")),
            }
            if s.up_from(t.id).count() > 60 {
                say(format!("{n} is in itself"));
            }
        }
        // What's in a group, and what plays along with a track, is right under it.
        let own = prismo_daw::edit::family(s, t.id);
        let under: Vec<u64> = s.tracks[i..].iter().take(own.len()).map(|t| t.id).collect();
        if own != under {
            say(format!("{n} is parted from what's in it"));
        }
        if let Some(h) = t.hears {
            match s.source(t.id) {
                Some(of) if of.output != t.output => say(format!("{n} isn't in the group {} is in", of.name)),
                Some(_) => {}
                None => say(format!("{n} plays along with {}, which it can't", h.track)),
            }
        }
        if t.kind == Kind::Return && s.tracks[i..].iter().any(|x| x.kind != Kind::Return) {
            say(format!("{n} isn't under the rest"));
        }
        for x in &t.sends {
            if s.track(x.to).is_none_or(|r| r.kind != Kind::Return) {
                say(format!("{n} sends to what isn't there"));
            }
        }
        if t.devices.iter().filter_map(|d| d.sidechain).any(|x| place(x).is_none()) {
            say(format!("an effect on {n} listens to what isn't there"));
        }
        for c in t.clips.iter().chain(t.slots.iter().map(|x| &x.clip)) {
            if c.audio.is_some() != (t.kind == Kind::Audio) {
                say(format!("{} can't be on {n}", c.name));
            }
            if c.audio.as_ref().is_some_and(|a| s.sound(a.sound).is_none()) {
                say(format!("{} has no sound", c.name));
            }
            if !(c.length > 0.0 && c.start >= 0.0 && c.start.is_finite()) {
                say(format!("{} is at {} for {}", c.name, c.start, c.length));
            }
        }
    }
    // And what's chosen can be seen.
    if let Some(t) = app.track {
        if s.track(t).is_none() {
            say("the chosen track isn't there".into());
        } else if s.hidden(t) && matches!(app.view, View::Arrange | View::Clips) {
            say("the chosen track is folded away".into());
        }
    }
    if app.selected.iter().any(|c| s.clip(*c).is_none()) {
        say("a chosen clip isn't there".into());
    }
    match app.open.map(|c| s.clip(c)) {
        Some(None) => say("the open clip isn't there".into()),
        Some(Some((_, c))) if app.notes.iter().any(|n| *n >= c.notes.len()) => say("a chosen note isn't there".into()),
        _ => {}
    }
    bad
}

/// Someone clicking about at random: nothing breaks, and undoing it all leads back to the start.
#[test]
fn a_wanderer_breaks_nothing() {
    let own = std::env::temp_dir().join(format!("prismo-wander-{}", std::process::id()));
    // Nothing else runs in this process.
    unsafe { std::env::set_var("XDG_DATA_HOME", &own) };
    let steps: usize = std::env::var("STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(150);
    let seeds: u64 = std::env::var("SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let first: u64 = std::env::var("FIRST").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let (mut changed, mut songs, mut gone_back) = (0, 0, 0);
    for seed in first..first + seeds {
        let _ = std::fs::remove_dir_all(&own);
        let mut r = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut dice = |n: usize| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            (r % n.max(1) as u64) as usize
        };
        // Every other one with some of everything in it.
        let mut app = if seed % 2 == 0 { App::new(Set::demo(), None, false) } else { full() };
        assert!(amiss(&app).is_empty(), "{:?}", amiss(&app));
        let keys =
            ["Space", "Escape", "Delete", "Up", "Down", "Left", "Right", "Cmd+D", "Cmd+C", "Cmd+V", "Cmd+Z", "M"];
        let mut trail: Vec<String> = vec![];
        for _ in 0..steps {
            let what = if dice(12) == 0 {
                let m = to_song(&app, &mut dice);
                trail.push(format!("{m:?}"));
                m
            } else if dice(5) == 0 {
                let m = to_tracks(&app, &mut dice);
                trail.push(format!("{m:?}"));
                m
            } else if dice(2) == 0 {
                // The mouse, anywhere at all.
                let size = iced::Size::new(1480.0, 940.0);
                let mut spot = || Point::new(dice(1480) as f32, dice(940) as f32);
                let (a, b) = (spot(), spot());
                let how = dice(7);
                let held = [Modifiers::empty(), Modifiers::SHIFT, Modifiers::ALT, Modifiers::CTRL][dice(12).min(3)];
                trail.push(format!("mouse {how} {a:?} {b:?} {held:?} on {:?} {:?}", app.view, app.tab));
                mouse(&app, size, how, a, b, held)
            } else if dice(6) == 0 {
                let k = keys[dice(keys.len())];
                trail.push(format!("key {k}"));
                vec![Message::Key(k.into())]
            } else {
                let all = look(&app);
                let does: Vec<&Node> = all.iter().filter(|n| n.does()).collect();
                let Some(n) = does.get(dice(does.len())) else { continue };
                // They'd open windows of the computer's own, or make hundreds of files.
                if n.name.ends_with('…') || ["Save", "Look for plugins", "Look again"].contains(&n.name.as_str()) {
                    continue;
                }
                let how = match n.role {
                    Role::Slider => Ask::Step(if dice(2) == 0 { 1.0 } else { -3.0 }),
                    Role::Choice => Ask::Step(if dice(2) == 0 { 1.0 } else { -1.0 }),
                    _ => Ask::Press,
                };
                trail.push(format!("{:?} {:?} {how:?}", n.role, n.name));
                through(&app, say::ask(n.key, how)).into_iter().map(|m| m.1).collect()
            };
            let song = what.iter().any(|m| matches!(m, Message::MakeSong));
            let last = trail[trail.len().saturating_sub(12)..].join("\n  ");
            // Stepping about in what's been done isn't something done, and a song begun afresh has no before.
            let steps_about = what.iter().any(|m| {
                let s = format!("{m:?}");
                ["Undo", "Redo", "Key(", "Template", "ScriptRun", "New", "Lesson", "Palette"]
                    .iter()
                    .any(|w| s.starts_with(w))
            });
            // The speed, pressed again at once, goes with the press before: they're one step.
            let again = what.iter().all(|m| matches!(m, Message::Nudge(_)));
            let _ = app.update(Message::Released);
            // Without a clip that goes round while it's worked on: that's no part of the song.
            let (before, had) = (app.kept(), app.history_names().len());
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for m in what.into_iter().filter(|m| !elsewhere(m)) {
                    let _ = app.update(m);
                }
                let _ = look(&app);
            }));
            assert!(done.is_ok(), "seed {seed}, after {}:\n  {last}", trail.len());
            songs += (song && app.status.starts_with("Your song has")) as u32;
            let _ = app.update(Message::Released);
            let bad = amiss(&app);
            assert!(bad.is_empty(), "seed {seed}, after {}: {bad:#?}\n  {last}", trail.len());
            // While it records, Undo is for the take.
            if app.kept() != before && !steps_about && !app.recording && !app.taking_square() {
                let (now, n) = (app.kept(), app.history_names().len().saturating_sub(had));
                changed += 1;
                if again && n == 0 {
                    continue;
                }
                for _ in 0..n {
                    let _ = app.update(Message::Undo);
                }
                assert!(n > 0 && app.kept() == before, "seed {seed}: {n} steps don't undo it:\n  {last}");
                for _ in 0..n {
                    let _ = app.update(Message::Redo);
                }
                assert!(app.kept() == now, "seed {seed}: nor redo it:\n  {last}");
            }
            // What's saved can always be opened again, and saved the same (waves drawn by hand are packed
            // small, so it's what's written that's to match).
            let a = app.set.to_json();
            let b = Set::from_json(&a).map(|s| s.to_json()).unwrap_or_else(|e| e);
            if a != b {
                let d: Vec<String> = a
                    .lines()
                    .zip(b.lines())
                    .filter(|(x, y)| x != y)
                    .take(6)
                    .map(|(x, y)| format!("{x} | {y}"))
                    .collect();
                panic!("seed {seed}: not the same once saved: {d:#?}\n  {last}");
            }
        }
        // Saved and opened again, Undo and Redo go where they did.
        let file = own.join("wandered.prismo");
        for _ in 0..3 {
            let _ = app.update(Message::Undo);
        }
        std::fs::create_dir_all(&own).unwrap();
        let _ = app.update(Message::Saved(Some(file.clone())));
        assert!(app.status.starts_with("Saved"), "seed {seed}: {}", app.status);
        let mut again = App::new(Set::default(), None, false);
        let _ = again.update(Message::OpenPath(file));
        let same = |a: &App, b: &App, at: &str| {
            let (a, b) = (a.kept(), b.kept());
            assert!(a == b || a.to_json() == b.to_json(), "seed {seed}: not the same, {at}");
        };
        same(&app, &again, "opened");
        for way in [Message::Redo, Message::Undo] {
            for i in 0..40 {
                let more = if matches!(way, Message::Undo) { app.can_undo() } else { app.can_redo() };
                if !more || app.path.is_none() {
                    break;
                }
                for a in [&mut app, &mut again] {
                    let _ = a.update(way.clone());
                }
                if app.path.is_none() {
                    break;
                }
                same(&app, &again, &format!("{i} {way:?}"));
                gone_back += 1;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&own);
    println!(
        "{changed} changes to the song, {songs} loops made into songs, {gone_back} steps gone back to from a file"
    );
    assert!(songs as u64 >= seeds * steps as u64 / 2000, "{songs}");
    assert!(changed as u64 > seeds * steps as u64 / 20, "{changed}");
}
