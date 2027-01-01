// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Letting agents use the song that's open in the window: the switch in Setup, who's connected, and seeing to what
//! they ask. What they can ask is [`crate::ask`]; the way in is [`crate::link`].

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use iced::widget::{column, row, text};
use iced::{Alignment, Element, Task};
use serde_json::json;

use super::arrange::small;
use super::asked::ToHear;
use super::panel::line;
use super::style::*;
use super::*;
use crate::ask::{Answer, Ask, Wrong};
use crate::headless::{read, said};
use crate::link::{self, Door};
use crate::mcp::Asked;

/// How long somebody may hold the mouse's button down before an agent's change goes ahead all the same: it may have
/// come up where nobody saw.
const HELD: Duration = Duration::from_secs(20);

/// Agents, and the window they're let into.
#[derive(Default)]
pub(super) struct Letting {
    pub door: Option<Door>,
    /// Why it couldn't be opened.
    trouble: Option<String>,
    /// What's been asked and not answered.
    asked: VecDeque<Asked>,
    /// Since when the mouse's button has been down.
    held: Option<Instant>,
}

fn kept_at() -> PathBuf {
    data_dir().join("agents")
}

/// What to give Claude Code to have it know about Prismo, without the plugin.
pub(super) fn to_paste(exe: &Path) -> String {
    let exe = exe.display().to_string();
    let plain = |c: char| c.is_alphanumeric() || "/._-:\\".contains(c);
    let exe = if exe.chars().all(plain) { exe } else { format!("\"{exe}\"") };
    format!("claude mcp add prismo -- {exe} --mcp")
}

/// The plugin that's in `claude/`, which finds this program by what `note_where` leaves.
const PLUGIN: &str = "claude plugin marketplace add gleichsnerd/prismo --sparse .claude-plugin claude && \
                      claude plugin install prismo@prismo";

fn ours() -> String {
    // (What finds Prismo for the plugin is a shell script.)
    if cfg!(windows) { to_paste(&std::env::current_exe().unwrap_or("prismo".into())) } else { PLUGIN.into() }
}

/// Write down where this program is, for the plugin: an app can be anywhere.
pub(super) fn note_where(folder: &Path) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::create_dir_all(folder);
        let _ = std::fs::write(folder.join("program"), exe.as_os_str().as_encoded_bytes());
    }
}

impl App {
    pub(super) fn letting_message(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::LetAgents(on) => {
                // (Without a window it's a test, which leaves things as they are here.)
                let real = self.main.is_some();
                if real {
                    let _ = std::fs::create_dir_all(data_dir());
                    let _ = std::fs::write(kept_at(), if on { "on" } else { "off" });
                }
                let apart =
                    || std::env::temp_dir().join(format!("prismo-agents-{}", std::process::id())).join("socket");
                self.let_agents(on.then(|| if real { link::place() } else { apart() }));
            }
            Message::SendAgentsAway => {
                if let Some(d) = &self.letting.door {
                    d.send_away();
                    self.status = "Disconnected. It can't come back until it's started again".into();
                }
                // What they'd have asked goes with them, and so do their loops.
                self.letting.asked.clear();
                self.agent_stops();
            }
            Message::CopyAgentLine => {
                self.status = "Copied. Paste it in a terminal".into();
                return iced::clipboard::write(ours());
            }
            _ => {}
        }
        Task::none()
    }

    /// As it was left last time.
    pub(super) fn let_agents_as_before(&mut self) {
        note_where(&data_dir());
        if std::fs::read_to_string(kept_at()).is_ok_and(|s| s.trim() == "on") {
            self.let_agents(Some(link::place()));
        }
    }

    /// Let agents in by `at`, or not at all.
    pub(super) fn let_agents(&mut self, at: Option<PathBuf>) {
        // (The old one's to be shut before there's another in its place.)
        self.letting.door = None;
        self.letting.trouble = None;
        match at.map(|at| Door::open(&at)) {
            Some(Ok(d)) => self.letting.door = Some(d),
            Some(Err(e)) => self.letting.trouble = Some(format!("It can't be switched on: {e}")),
            None => {
                self.letting.asked.clear();
                self.agent_stops();
            }
        }
    }

    pub(super) fn button_is_down(&mut self, down: bool) {
        self.letting.held = down.then(Instant::now);
    }

    /// Do what's been asked since the last time, in turn.
    pub(super) fn see_to_agents(&mut self) {
        let Some(door) = &self.letting.door else { return };
        self.letting.asked.extend(std::iter::from_fn(|| door.next()));
        // Not under somebody's hand: what's being dragged would be moved from where it isn't any more.
        while self.letting.held.is_none_or(|h| h.elapsed() > HELD) {
            let Some(a) = self.letting.asked.pop_front() else { return };
            // Whoever asked has gone.
            if !a.answer.is_closed() {
                self.see_to(a);
            }
        }
    }

    fn see_to(&mut self, a: Asked) {
        let mut id = None;
        let what = read(&a.line, &mut id).and_then(|v| match v["do"].as_str() {
            Some("save") => {
                let saved = self.save_for_agent(v["to"].as_str().filter(|t| !t.is_empty()));
                self.console(match &saved {
                    Ok(to) => format!("An agent saved the song to {}", to.display()),
                    Err(w) => format!("An agent asked to save the song. It wasn't done: {}", w.what),
                });
                saved.map(|to| (None, json!({"file": to})))
            }
            _ => serde_json::from_value::<Ask>(v)
                .map(|ask| (Some(ask), json!(null)))
                .map_err(|e| Wrong::new(format!("That can't be asked: {e}"), None)),
        });
        let what = match what {
            Ok((Some(what), _)) => what,
            other => {
                let answer = match other {
                    Ok((_, saved)) => Answer { ok: true, answer: Some(saved), ..Answer::default() },
                    Err(w) => Answer::wrong(w),
                };
                let now = self.as_it_is(answer, vec![]);
                let _ = a.answer.send(said(now, id).to_string());
                return;
            }
        };
        let doing = in_words(&what);
        if matches!(what, Ask::Report { .. }) {
            self.console(doing);
            match self.ready_to_hear(&what) {
                Ok(hear) => self.hear_elsewhere(hear, a, id),
                Err(w) => {
                    let now = self.as_it_is(Answer::wrong(w), vec![]);
                    let _ = a.answer.send(said(now, id).to_string());
                }
            }
            return;
        }
        let answer = self.request(what);
        self.console(match &answer.wrong {
            Some(w) => format!("{doing}. It wasn't done: {}", w.what),
            None => doing,
        });
        let _ = a.answer.send(said(answer, id).to_string());
    }

    /// Listening takes as long as it takes, so it's done where it holds nobody up.
    fn hear_elsewhere(&mut self, hear: ToHear, a: Asked, id: Option<serde_json::Value>) {
        let now = self.as_it_is(Answer::default(), vec![]);
        let go = move || {
            let answer = match crate::cores::gently(|| hear.hear()) {
                Ok(v) => Answer { ok: true, answer: Some(v), ..now },
                Err(w) => Answer { wrong: Some(w), ..now },
            };
            let _ = a.answer.send(said(answer, id).to_string());
        };
        // (If there's no thread to be had, letting go of `a` says so.)
        let _ = std::thread::Builder::new().name("listening".into()).spawn(go);
    }

    fn console(&mut self, words: String) {
        self.hear_script(vec![Said::Words(words)]);
    }

    /// Who's here, for the bar along the bottom.
    pub(super) fn agents_here(&self) -> usize {
        self.letting.door.as_ref().map_or(0, Door::agents)
    }

    /// The part of Setup that's about them.
    pub(super) fn agents_view(&self) -> Element<'_, Message> {
        let on = self.letting.door.is_some();
        let switch = row![
            small("Off", !on, VIOLET(), Message::LetAgents(false)),
            small("On", on, MINT(), Message::LetAgents(true)),
        ];
        let says = "Claude and others can change this song, play it and save it. Undo takes back their changes";
        let mut all = column![line("Let agents use Prismo", switch.spacing(6).into(), says)].spacing(6);
        if let Some(t) = &self.letting.trouble {
            all = all.push(text(t.clone()).size(11).font(SANS).color(AMBER()));
        }
        if on {
            let paste = row![
                text(ours()).size(11).font(MONO).color(TEXT()),
                small("Copy", false, VIOLET(), Message::CopyAgentLine),
            ];
            let here = match self.agents_here() {
                0 => "Nobody's connected. Paste this in a terminal, once, for Claude Code to have Prismo:".to_string(),
                1 => "An agent's connected.".into(),
                n => format!("{n} agents are connected."),
            };
            all = all.push(text(here).size(11).font(SANS).color(if self.agents_here() > 0 { MINT() } else { DIM() }));
            all = all.push(paste.spacing(10).align_y(Alignment::Center).wrap());
        }
        all.push(dim(
            "What an agent reads of your song, such as its notes and how it sounds, goes to the company that runs it",
        ))
        .into()
    }
}

/// What an agent's asked for, for the console.
fn in_words(what: &Ask) -> String {
    let code = |w: &str| {
        let mut lines = w.lines().map(str::trim).filter(|l| !l.is_empty());
        let first: String = lines.next().unwrap_or_default().chars().take(80).collect();
        match lines.count() {
            0 => first,
            n => format!("{first} … and {n} more"),
        }
    };
    let what = match what {
        Ask::Song { .. } | Ask::Code { .. } => "read the song".into(),
        Ask::Check { wish } => format!("tried out: {}", code(wish)),
        Ask::Wish { wish } => format!("ran: {}", code(wish)),
        Ask::Command { name, .. } => format!("asked for: {name}"),
        Ask::Commands { .. } => "looked at what it can do".into(),
        Ask::Sounds { .. } => "looked at the sounds".into(),
        Ask::Effects { .. } => "looked at the effects".into(),
        Ask::Play => "pressed play".into(),
        Ask::Stop => "pressed stop".into(),
        Ask::GoTo { bar } => format!("went to bar {bar}"),
        Ask::Script => "read the Wish tab".into(),
        Ask::WriteScript { run, .. } => format!("wrote in the Wish tab{}", if *run { ", and ran it" } else { "" }),
        Ask::RunScript => "ran what's in the Wish tab".into(),
        Ask::Versions { .. } => "looked at the saved versions".into(),
        Ask::GoBack { version } => format!("went back to version {version}"),
        Ask::Undo => "pressed undo".into(),
        Ask::Redo => "pressed redo".into(),
        Ask::Report { .. } => "listened to the song".into(),
        Ask::StopLoops => "stopped its loops".into(),
    };
    format!("An agent {what}")
}
