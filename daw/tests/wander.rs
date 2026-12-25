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
use prismo_daw::model::Set;
use prismo_daw::ui::say::{self, Ask, Node, Role};
use prismo_daw::ui::{App, Message};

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

/// Someone clicking about at random: nothing breaks, and undoing it all leads back to the start.
#[test]
fn a_wanderer_breaks_nothing() {
    let own = std::env::temp_dir().join(format!("prismo-wander-{}", std::process::id()));
    // (nothing else runs in this process)
    unsafe { std::env::set_var("XDG_DATA_HOME", &own) };
    let steps: usize = std::env::var("STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(150);
    let seeds: u64 = std::env::var("SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let first: u64 = std::env::var("FIRST").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut changed = 0;
    for seed in first..first + seeds {
        let _ = std::fs::remove_dir_all(&own);
        let mut r = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut dice = |n: usize| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            (r % n.max(1) as u64) as usize
        };
        let mut app = App::new(Set::demo(), None, false);
        let keys =
            ["Space", "Escape", "Delete", "Up", "Down", "Left", "Right", "Cmd+D", "Cmd+C", "Cmd+V", "Cmd+Z", "M"];
        let mut trail: Vec<String> = vec![];
        for _ in 0..steps {
            let what = if dice(2) == 0 {
                // the mouse, anywhere at all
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
                // (they'd open windows of the computer's own, or make hundreds of files)
                if n.name.ends_with('…')
                    || ["Save", "Look for plugins", "Look again"].contains(&n.name.as_str())
                    || n.name.starts_with("Make ")
                {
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
            let last = trail[trail.len().saturating_sub(12)..].join("\n  ");
            // (stepping about in what's been done isn't something done, and a song begun afresh has no before)
            let steps_about = what.iter().any(|m| {
                let s = format!("{m:?}");
                ["Undo", "Redo", "Key(", "Template", "ScriptRun", "New", "Lesson", "Palette"]
                    .iter()
                    .any(|w| s.starts_with(w))
            });
            let _ = app.update(Message::Released);
            let (before, had) = (app.set.clone(), app.history_names().len());
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for m in what.into_iter().filter(|m| !elsewhere(m)) {
                    let _ = app.update(m);
                }
                let _ = look(&app);
            }));
            assert!(done.is_ok(), "seed {seed}, after {}:\n  {last}", trail.len());
            let _ = app.update(Message::Released);
            if app.set != before && !steps_about {
                let (now, n) = (app.set.clone(), app.history_names().len().saturating_sub(had));
                changed += 1;
                for _ in 0..n {
                    let _ = app.update(Message::Undo);
                }
                assert!(n > 0 && app.set == before, "seed {seed}: {n} steps don't undo it:\n  {last}");
                for _ in 0..n {
                    let _ = app.update(Message::Redo);
                }
                assert!(app.set == now, "seed {seed}: nor redo it:\n  {last}");
            }
            // what's saved can always be opened again, and saved the same (waves drawn by hand are packed
            // small, so it's what's written that's to match)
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
    }
    let _ = std::fs::remove_dir_all(&own);
    println!("{changed} changes to the song");
    assert!(changed as u64 > seeds * steps as u64 / 20, "{changed}");
}
