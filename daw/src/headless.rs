// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A song kept open with no window (`prismo --headless`), for an agent or a script to work on. Each line that comes
//! in is a request, as JSON, and each is answered with a line. What can be asked is in `docs/agents.md`.
//!
//! It's the same `App` as in a window, so Undo, Find and the loops are all there. This is what iced would do for it:
//! tell it that time's going by, and see to what it sets going. Its songs aren't backed up, as the backup may be
//! somebody's who has the same song open in a window.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::ask::{Answer, Ask, Wrong};
use crate::ui::{App, Message};

/// How often the song's looked at while it plays.
const TICK: Duration = Duration::from_millis(16);
/// The longest line there can be: a script's a few thousand letters.
const LONGEST: u64 = 16 << 20;

/// Answer what's asked, until it's told to quit or whoever's asking has gone.
pub fn run(mut app: App, from: impl BufRead + Send + 'static, mut to: impl Write) -> std::io::Result<()> {
    // Reading waits, and the song doesn't.
    let (lines, came) = channel();
    std::thread::spawn(move || {
        let mut from = from;
        loop {
            let mut line = vec![];
            let read = std::io::Read::take(&mut from, LONGEST).read_until(b'\n', &mut line);
            if !matches!(read, Ok(n) if n > 0) || lines.send(line).is_err() {
                return;
            }
        }
    });
    let mut next = Instant::now();
    loop {
        match came.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(line) => {
                let line = String::from_utf8_lossy(&line);
                if line.trim().is_empty() {
                    continue;
                }
                let (answer, quit) = answer(&mut app, line.trim());
                writeln!(to, "{answer}")?;
                to.flush()?;
                if quit {
                    return Ok(());
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let task = app.update(Message::Tick);
                app.finish(task);
                next = Instant::now() + TICK;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

/// The answer to a line, and whether it was the last.
fn answer(app: &mut App, line: &str) -> (Value, bool) {
    // Where the playhead is, and what the loops have asked for, as of now.
    let task = app.update(Message::Tick);
    app.finish(task);
    let mut id = None;
    let mut quit = false;
    let answer = read(line, &mut id).and_then(|mut what| match what.get("do").and_then(Value::as_str) {
        Some("quit") => {
            quit = true;
            Ok(app.as_it_is(Answer { ok: true, ..Answer::default() }, vec![]))
        }
        Some("save") => {
            let to = what.get("to").and_then(Value::as_str).filter(|t| !t.is_empty()).map(PathBuf::from);
            let to = to.ok_or_else(|| Wrong::new("It has to go somewhere", Some("Say to: \"new-name.prismo\"")))?;
            let to = app.save_new(&to)?;
            let done = Answer { ok: true, answer: Some(json!({"file": to})), ..Answer::default() };
            Ok(app.as_it_is(done, vec![]))
        }
        _ => {
            let what: Ask = serde_json::from_value(what.take())
                .map_err(|e| Wrong::new(format!("That can't be asked: {e}"), Some("docs/agents.md has what can")))?;
            Ok(app.request(what))
        }
    });
    // What isn't for the song itself is answered from here, and says how the song is all the same.
    let answer = answer.unwrap_or_else(|w| app.as_it_is(Answer::wrong(w), vec![]));
    let mut said = serde_json::to_value(answer).unwrap_or_default();
    if let Some(id) = id {
        said["id"] = id;
    }
    (said, quit)
}

/// A request, and apart from it what it's known by to whoever asked.
fn read(line: &str, id: &mut Option<Value>) -> Result<Value, Wrong> {
    let example = Some(r#"For example: {"id": 1, "do": "song"}"#);
    let mut what: Value =
        serde_json::from_str(line).map_err(|e| Wrong::new(format!("That isn't a line of JSON: {e}"), example))?;
    let fields = what.as_object_mut().ok_or_else(|| Wrong::new("A request goes in braces", example))?;
    *id = fields.remove("id");
    Ok(what)
}
