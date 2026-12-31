// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Letting agents in, from Setup, and what's seen while one's there.

use std::time::Duration;

use super::*;

#[test]
fn agents_are_let_in_from_setup() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    let sees = |app: &App, words: &str| Simulator::with_size(settings(), SIZE, app.view()).find(words).is_ok();
    assert!(sees(&app, "Let agents use Prismo") && !sees(&app, "Copy"));
    let _ = app.update(Message::LetAgents(true));
    assert!(sees(&app, "Copy") && !sees(&app, "Agent connected ×"));
    shot(&app, "agents-on");

    // (Where it is for a window that's a test's.)
    let at = std::env::temp_dir().join(format!("prismo-agents-{}", std::process::id())).join("socket");
    let mut way = prismo_daw::link::Way::to(at).unwrap();
    let agent = std::thread::spawn(move || {
        let said = way.ask(r#"{"do": "wish", "wish": "host.track('Bass').mute = true"}"#);
        (way, said)
    });
    while !agent.is_finished() {
        let _ = app.update(Message::Tick);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (_way, said) = agent.join().unwrap();
    assert!(said.contains("\"ok\":true"), "{said}");
    assert!(sees(&app, "Agent connected ×") && sees(&app, "An agent's connected."));
    shot(&app, "agents-here");
    let _ = app.update(Message::SetTab(Tab::Script));
    shot(&app, "agents-console");

    let _ = app.update(Message::SendAgentsAway);
    std::thread::sleep(Duration::from_millis(100));
    assert!(!sees(&app, "Agent connected ×"));
    let _ = app.update(Message::SetTab(Tab::Setup));
    let _ = app.update(Message::LetAgents(false));
    assert!(!sees(&app, "Copy"));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}
