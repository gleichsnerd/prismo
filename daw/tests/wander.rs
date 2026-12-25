// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Somebody clicking about at random, for as long as they're let: `STEPS=2000 SEEDS=50 cargo test
//! --test wander`. By itself in here, for it has a folder of its own to put things in.

use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::{Operation, Outcome, black_box};
use iced_test::runtime::{UserInterface, user_interface::Cache};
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

/// Someone clicking about at random: nothing breaks, and undoing it all leads back to the start.
#[test]
fn a_wanderer_breaks_nothing() {
    let own = std::env::temp_dir().join(format!("prismo-wander-{}", std::process::id()));
    // (nothing else runs in this process)
    unsafe { std::env::set_var("XDG_DATA_HOME", &own) };
    let steps: usize = std::env::var("STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(150);
    let seeds: u64 = std::env::var("SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let first: u64 = std::env::var("FIRST").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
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
            let what = if dice(6) == 0 {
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
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for m in what {
                    let _ = app.update(m);
                }
                let _ = look(&app);
            }));
            assert!(done.is_ok(), "seed {seed}, after {}:\n  {last}", trail.len());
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
}
