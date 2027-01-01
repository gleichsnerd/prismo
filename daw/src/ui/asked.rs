// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What agents ask for ([`crate::ask`]), done: with no window too. And what any script asks of the app, in the order
//! it was asked.

use std::collections::VecDeque;
use std::time::Duration;

use iced::Task;
use iced::futures::StreamExt;
use serde_json::{Value, json};
use wish::Call;

use super::*;
use crate::ask::{Answer, Ask, Then, Wrong};
use crate::changes::{self, num};
use crate::report::against::Changes;
use crate::report::{Bars, Listening};
use crate::script::{self, FromScript, Made, ToScript, Whose};

/// How long a script may take to answer. (It's stopped well before this.)
const ANSWERS: Duration = Duration::from_secs(20);
/// How long what a command sets going may take.
const DONE: Duration = Duration::from_secs(600);
/// How many of a song's saves are listed, but for those with names.
const LATEST: usize = 40;
/// How many beats of a script's loops are tried out when it's checked.
const TRIED: f64 = 16.0;
/// How much its loops may say between two answers.
const MOST_SAID: usize = 50;

/// What's to be remembered of an agent between requests.
#[derive(Default)]
pub(super) struct Agent {
    /// The thread its scripts are on, once it's run one.
    pub(super) script: Option<script::Script>,
    /// What came from that thread while an answer was waited for.
    waiting: VecDeque<FromScript>,
    made: Made,
    loops: Vec<String>,
    /// What its loops have said since the last answer.
    said: Vec<String>,
    /// The song when it first asked for something.
    began: Option<Set>,
}

/// What's to be listened to, ready to be taken to another thread.
pub(super) struct ToHear {
    song: crate::load::Song,
    bars: Option<Bars>,
    /// A picture as well: of a track, or of them all.
    picture: Option<Option<String>>,
    against: Option<Set>,
}

impl ToHear {
    pub fn hear(self) -> Result<Value, Wrong> {
        let was = self.against.map(|set| crate::load::Song { set, pool: self.song.pool.clone(), lost: vec![] });
        let listen = |song| Listening::to(song, self.bars).map_err(|e| Wrong::new(e, None));
        let heard = listen(self.song)?;
        let report = heard.report();
        let mut told = match was {
            Some(was) => {
                let changes = Changes::between(&report, &listen(was)?.report());
                json!({"words": changes.to_string(), "changes": changes})
            }
            None => json!({"words": report.to_string(), "report": report}),
        };
        if let Some(track) = self.picture {
            use base64::Engine;
            let png = heard.picture(track.as_deref()).map_err(|e| Wrong::new(e, None))?;
            told["picture"] = base64::engine::general_purpose::STANDARD.encode(png).into();
        }
        Ok(told)
    }
}

impl Agent {
    fn hear(&mut self, said: impl IntoIterator<Item = String>) {
        self.said.extend(said);
        let over = self.said.len().saturating_sub(MOST_SAID);
        self.said.drain(..over);
    }
}

fn is_action(c: &Call) -> bool {
    matches!(c, Call::Play | Call::Stop | Call::Command(_))
}

impl App {
    /// Do what's asked, all of it or none, and say how it went.
    pub fn request(&mut self, what: Ask) -> Answer {
        let said = std::mem::take(&mut self.agent.said);
        self.starts();
        let a = match self.answer(what) {
            Ok(a) => Answer { ok: true, ..a },
            Err(w) => Answer::wrong(w),
        };
        self.as_it_is(a, said)
    }

    /// An answer, with how things are now and what's been said since the last one.
    pub(crate) fn as_it_is(&self, mut a: Answer, said: Vec<String>) -> Answer {
        a.said.splice(0..0, said);
        a.loops.clone_from(&self.agent.loops);
        a.playing = self.playing;
        a.beat = (self.playhead * 1000.0).round() / 1000.0;
        a.bar = crate::time::bar_of(&self.set, self.playhead).0 + 1;
        a
    }

    /// The same for a report, up to the listening.
    pub(super) fn ready_to_hear(&mut self, what: &Ask) -> Result<ToHear, Wrong> {
        self.starts();
        if self.home { Err(no_song()) } else { self.what_to_hear(what) }
    }

    /// An agent's first request: how the song is now is how it was when it started.
    fn starts(&mut self) {
        if self.agent.began.is_none() {
            self.capture_states();
            self.agent.began = Some(self.kept());
        }
    }

    fn answer(&mut self, what: Ask) -> Result<Answer, Wrong> {
        let told = |v: Value| Ok(Answer { answer: Some(v), ..Answer::default() });
        if self.home {
            return Err(no_song());
        }
        match &what {
            Ask::Song { tracks, bars } => {
                return self.some(tracks.as_deref(), bars.as_deref()).map(|s| self.song_told(&s)).and_then(told);
            }
            Ask::Code { tracks, bars } => {
                let parts = script::describe(&self.some(tracks.as_deref(), bars.as_deref())?);
                return told(parts.into_iter().map(|p| p.1).collect::<Vec<_>>().join("\n").into());
            }
            Ask::Check { wish } => return self.try_out(wish),
            Ask::Commands { find } => {
                let all = palette::every(self).into_iter();
                let names: Vec<String> = match find {
                    Some(words) => palette::matches(self, words).into_iter().map(|f| (f.0, f.2)).collect(),
                    None => all.collect::<Vec<_>>(),
                }
                .into_iter()
                .filter(|(_, m)| limits::may(m) == Some(Ok(())))
                .map(|c| c.0)
                .collect();
                return told(names.into());
            }
            Ask::Sounds { find } => return told(sounds(find.as_deref())),
            Ask::Effects { kind } => return effects(kind.as_deref()).and_then(told),
            Ask::Script => return told(self.script_told()),
            Ask::Versions { version: None } => return told(self.versions_told()),
            Ask::Versions { version: Some(n) } => {
                let then = self.saved_as(*n)?;
                let would = changes::between(&self.kept(), &then);
                return told(json!({"version": self.version_told(*n - 1), "going_back_would_change": would}));
            }
            Ask::Report { .. } => return self.what_to_hear(&what).and_then(ToHear::hear).and_then(told),
            _ => {}
        }
        // A take's a performance: nothing's to change under it.
        if self.recording {
            return Err(Wrong::new("Something's being recorded", Some("Ask again once it's done")));
        }
        self.step_done();
        match what {
            Ask::Wish { wish } => self.run_asked(&wish, Whose::Agent, false),
            Ask::WriteScript { script, replace, with, run } => {
                let code = self.rewritten(script, replace, with)?;
                // It's to be seen where it's written.
                let show = |app: &mut App| (app.panel, app.tab, app.suggest) = (true, Tab::Script, None);
                if run {
                    let done = self.run_asked(&code, Whose::Own, true)?;
                    show(self);
                    return Ok(done);
                }
                let changed = self.as_one("An agent wrote in the Wish tab", |app| {
                    app.edit(|s| s.script = code);
                    Ok(())
                })?;
                self.after_history();
                self.script_trouble = None;
                show(self);
                // (It knows what it wrote.)
                let mut told = self.script_told();
                told.as_object_mut().map(|t| t.remove("script"));
                Ok(Answer { changed, answer: Some(told), ..Answer::default() })
            }
            Ask::RunScript => {
                if self.only_example() {
                    return Err(Wrong::new(
                        "There's only the example in the Wish tab",
                        Some("Write a script there first"),
                    ));
                }
                self.run_asked(&self.editor.text(), Whose::Own, true)
            }
            Ask::Command { name, track } => self.command_asked(&name, track.as_deref()),
            Ask::Play => {
                if !self.playing {
                    let task = self.update(Message::TogglePlay);
                    self.finish(task);
                }
                match self.playing {
                    true => Ok(Answer::default()),
                    false => Err(Wrong::new(self.status.clone(), None)),
                }
            }
            Ask::Stop => {
                if self.playing {
                    let _ = self.update(Message::Stop);
                }
                Ok(Answer::default())
            }
            Ask::GoTo { bar } => {
                let last = crate::time::bar_of(&self.set, self.set.length()).0 + 1;
                if !(1..=last).contains(&bar) {
                    return Err(Wrong::new(format!("There's no bar {bar}: the song has {last}"), None));
                }
                let _ = self.update(Message::Seek(crate::time::bar_start(&self.set, bar - 1)));
                Ok(Answer::default())
            }
            Ask::Undo | Ask::Redo => {
                let undo = what == Ask::Undo;
                let (can, another) = match undo {
                    true => (self.history.can_undo(), self.history.undo_changes_song()),
                    false => (self.history.can_redo(), self.history.redo_changes_song()),
                };
                if !can {
                    return Err(Wrong::new(format!("There's nothing to {}", if undo { "undo" } else { "redo" }), None));
                }
                if another {
                    let left = "Opening and closing songs is left to whoever's song it is";
                    return Err(Wrong::new("That would bring back another song", Some(left)));
                }
                let before = self.kept();
                let task = self.update(if undo { Message::Undo } else { Message::Redo });
                self.finish(task);
                Ok(Answer { changed: changes::between(&before, &self.kept()), ..Answer::default() })
            }
            Ask::GoBack { version } => {
                self.saved_as(version)?;
                let went = self.version_told(version - 1);
                let before = self.kept();
                let task = self.update(Message::BackToVersion(version - 1));
                self.finish(task);
                let changed = changes::between(&before, &self.kept());
                Ok(Answer { changed, answer: Some(json!({"version": went})), ..Answer::default() })
            }
            Ask::StopLoops => {
                if let Some(s) = self.agents_script() {
                    let _ = s.tx.send(ToScript::Ask("seq.stop() midi.clear()".into()));
                    self.wait_for_answer(Whose::Agent)?;
                }
                Ok(Answer::default())
            }
            _ => unreachable!("it's been answered"),
        }
    }

    /// Nobody's written in the Wish tab: what's there is something to try.
    fn only_example(&self) -> bool {
        self.set.script.is_empty() && self.editor.text().trim() == EXAMPLE.trim()
    }

    /// What's in the Wish tab, looked over as it is now.
    fn script_told(&mut self) -> Value {
        self.look_over_here(false);
        let wrong = self.wrong(false).into_iter();
        let wrong: Vec<Value> =
            wrong.map(|(t, line, _)| json!({"line": line + 1, "what": t.what, "try": t.hint})).collect();
        let mut told = json!({"script": self.editor.text().trim_end(), "mistakes": wrong, "playing_loops": self.loops});
        if self.only_example() {
            told["only_an_example"] = true.into();
        }
        if !self.loops.is_empty() && self.script_differs() {
            told["changed_since_it_ran"] = true.into();
        }
        told
    }

    /// The script in the Wish tab as an agent would have it: all of it, or with one piece changed.
    fn rewritten(
        &self,
        script: Option<String>,
        replace: Option<String>,
        with: Option<String>,
    ) -> Result<String, Wrong> {
        let there = self.editor.text();
        match (script, replace) {
            (Some(all), None) if with.is_none() => Ok(all),
            (None, Some(piece)) => match there.matches(piece.as_str()).count() {
                _ if piece.is_empty() => Err(Wrong::new("There's nothing to replace", None)),
                1 => Ok(there.replacen(&piece, &with.unwrap_or_default(), 1)),
                0 => Err(Wrong::new(
                    "What's to be replaced isn't in the Wish tab",
                    Some("Read it again: it may have changed"),
                )),
                n => Err(Wrong::new(
                    format!("What's to be replaced is there {n} times"),
                    Some("Give more of what's round it"),
                )),
            },
            _ => Err(Wrong::new("Give the whole script, or what to replace and what with", None)),
        }
    }

    /// The song as it was at a save. They're counted from 1, the oldest.
    fn saved_as(&self, n: usize) -> Result<Set, Wrong> {
        let all = self.versions.list().len();
        if !(1..=all).contains(&n) {
            let what = match all {
                0 => "The song has no saved versions yet".into(),
                _ => format!("There's no version {n}: they go from 1 to {all}"),
            };
            return Err(Wrong::new(what, None));
        }
        self.versions.song(n - 1).ok_or_else(|| Wrong::new("That version can't be read", Some("Try another")))
    }

    fn version_told(&self, i: usize) -> Value {
        let all = self.versions.list();
        let v = &all[i];
        let mut told = json!({"version": i + 1, "saved": panel::ago(now_secs().saturating_sub(v.when))});
        if !v.name.is_empty() {
            told["name"] = v.name.as_str().into();
        }
        if v.agent {
            told["by_an_agent"] = true.into();
        }
        if i + 1 == all.len() {
            told["last_save"] = true.into();
        }
        told
    }

    /// The song's saves, the latest first. Of the older ones, only those with names.
    fn versions_told(&self) -> Value {
        let all = self.versions.list();
        let shown = |i: &usize| all.len() - i <= LATEST || !all[*i].name.is_empty();
        let told: Vec<Value> = (0..all.len()).rev().filter(shown).map(|i| self.version_told(i)).collect();
        let more = all.len() - told.len();
        let mut told = json!({"versions": told, "unsaved_changes": self.dirty});
        if more > 0 {
            told["older_without_names"] = more.into();
        }
        told
    }

    fn agents_script(&self) -> Option<&script::Script> {
        self.agent.script.as_ref()
    }

    /// Have every script know something.
    pub(super) fn tell_scripts(&self, what: impl Fn() -> ToScript) {
        for s in self.script.iter().chain(&self.agent.script) {
            let _ = s.tx.send(what());
        }
    }

    /// The player's gone, and the thread that fed it goes too.
    pub(super) fn agent_stops(&mut self) {
        self.agent.script = None;
        self.agent.waiting.clear();
        self.agent.loops.clear();
        self.loops_are(Whose::Agent, &[]);
    }

    fn script_of(&self, whose: Whose) -> Option<&script::Script> {
        match whose {
            Whose::Own => self.script.as_ref(),
            Whose::Agent => self.agents_script(),
        }
    }

    pub(super) fn loops_of(&mut self, whose: Whose) -> &mut Vec<String> {
        match whose {
            Whose::Own => &mut self.loops,
            Whose::Agent => &mut self.agent.loops,
        }
    }

    /// Run some Wish for an agent, as its own or as the song's. If any of it can't be done, none of it is. `keep`: it's
    /// what the song's script is from now on.
    fn run_asked(&mut self, src: &str, whose: Whose, keep: bool) -> Result<Answer, Wrong> {
        if self.script_of(whose).is_none() {
            let shared = self.player.as_ref().map(|p| p.shared.clone());
            match whose {
                Whose::Own => self.script = Some(script::spawn(shared, None, self.rate)),
                Whose::Agent => self.agent.script = Some(script::spawn_beside(self.script.as_ref(), shared)),
            }
        }
        let song = Arc::new(self.set.clone());
        if let Some(s) = self.script_of(whose) {
            let _ = s.tx.send(ToScript::Set(song));
            let _ = s.tx.send(ToScript::Ask(src.into()));
        }
        let loops = std::mem::take(self.loops_of(whose));
        let a = self.wait_for_answer(whose)?;
        // From here on, by whatever its loops ask for too, it's an agent's.
        let was_agents = self.wish_by_agent;
        self.wish_by_agent |= whose == Whose::Own;
        let mut words = vec![];
        let mut wrong = a.ran.err().map(Wrong::from);
        for s in a.said {
            match s {
                // Something it was to do and didn't.
                Said::Trouble(t) => {
                    wrong.get_or_insert_with(|| t.into());
                }
                Said::Words(w) => words.push(w),
            }
        }
        let done = match wrong {
            Some(w) => Err(w),
            None => self.as_one("Run an agent's code", |app| {
                if keep {
                    app.edit(|s| s.script = src.into());
                }
                let mut tasks = vec![];
                let problem = app.do_calls(&a.calls, whose, true, &mut tasks).into_iter().next();
                problem.map_or(Ok(()), |p| Err(Wrong::new(p, None)))
            }),
        };
        let to_script = match &done {
            Ok(_) => ToScript::Made(script::newly_made(&a.calls, self.made_by(whose))),
            Err(_) => {
                *self.loops_of(whose) = loops;
                self.wish_by_agent = was_agents;
                ToScript::PutBack
            }
        };
        if let Some(s) = self.script_of(whose) {
            let _ = s.tx.send(to_script);
        }
        if keep && done.is_ok() {
            self.after_history();
            self.script_is(self.editor.text());
            self.script_trouble = None;
            self.hear_script(words.iter().cloned().map(Said::Words).collect());
        }
        if done.is_ok() {
            self.look_ahead(whose, src);
        }
        match done {
            Ok(changed) => {
                let answer = keep.then(|| json!({"playing_loops": self.loops}));
                Ok(Answer { said: words, changed, answer, ..Answer::default() })
            }
            // What it printed may be what tells why.
            Err(w) => Err(Wrong { hint: w.hint.or(printed(&words)), ..w }),
        }
    }

    fn wait_for_answer(&mut self, whose: Whose) -> Result<script::Answer, Wrong> {
        let until = Instant::now() + ANSWERS;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.script_of(whose).map(|s| s.rx.recv_timeout(left)) {
                Some(Ok(FromScript::Answer(a))) => {
                    self.loops_of(whose).clone_from(&a.loops);
                    return Ok(a);
                }
                Some(Ok(other)) => self.agent.waiting.push_back(other),
                _ => return Err(Wrong::new("The script didn't finish", Some("Try it in smaller pieces"))),
            }
        }
    }

    /// Something in Find.
    fn command_asked(&mut self, name: &str, track: Option<&str>) -> Result<Answer, Wrong> {
        let chosen = self.track;
        if let Some(t) = track {
            let found = self.set.all_tracks().find(|x| x.name == t).map(|x| x.id);
            let Some(id) = found else { return Err(Wrong::new(format!("There's no track called {t}"), None)) };
            self.track = Some(id);
        }
        let mut said = String::new();
        let done = self.as_one("", |app| {
            app.do_command(name, Whose::Agent, &mut vec![]).map_err(|w| Wrong::new(w.0, w.1.as_deref()))?;
            said.clone_from(&app.status);
            Ok(())
        });
        if done.as_ref().is_ok_and(|c| !c.is_empty()) {
            self.history.name_last(format!("{name} (an agent)"));
        }
        // What was chosen still is, unless that's what it was for.
        if track.is_some() && chosen.is_some_and(|c| self.set.track(c).is_some()) {
            self.track = chosen;
        }
        let said = Some(said).filter(|s| !s.is_empty()).into_iter().collect();
        Ok(Answer { changed: done?, said, ..Answer::default() })
    }

    /// Do something that's one step to undo, or if it goes wrong, no step at all: what's different after it.
    /// Without a name, the step has that of the last thing done.
    fn as_one(&mut self, name: &str, f: impl FnOnce(&mut App) -> Result<(), Wrong>) -> Result<Vec<String>, Wrong> {
        self.step_done();
        let (before, dirty, played) = (self.set.clone(), self.dirty, self.playing);
        let kept = self.to_keep(before.clone());
        // Kept out of the way, so that it's as it was if this comes to nothing.
        let history = std::mem::take(&mut self.history);
        let done = f(self);
        self.step_done();
        let last = self.history.names().next().map(str::to_string);
        self.history = history;
        if let Err(w) = done {
            if self.set != before {
                self.set = before;
                self.dirty = dirty;
                self.after_history();
            }
            if self.playing != played {
                let _ = self.update(if played { Message::TogglePlay } else { Message::Stop });
            }
            return Err(w);
        }
        let now = self.kept();
        if now != kept {
            let name = if name.is_empty() { last.unwrap_or_default() } else { name.into() };
            self.history.push_named(kept.clone(), name, crate::model::changed(&kept, &now));
            self.dirty = true;
        }
        Ok(changes::between(&kept, &now))
    }

    /// What a script's asked of the app, in the order it was asked. What couldn't be done is said; if it's to be all
    /// of it or nothing (`whole`), it's left at that.
    fn do_calls(&mut self, calls: &[Call], whose: Whose, whole: bool, tasks: &mut Vec<Task<Message>>) -> Vec<String> {
        let mut problems = vec![];
        for part in calls.chunk_by(|a, b| is_action(a) == is_action(b)) {
            if whole && !problems.is_empty() {
                break;
            }
            if !is_action(&part[0]) {
                let mut made = std::mem::take(self.made_by(whose));
                let drawn = self.drawn_lanes();
                self.edit(|s| problems.extend(script::apply(s, part, &mut made)));
                *self.made_by(whose) = made;
                self.show_drawn(&drawn);
                self.after_history();
                continue;
            }
            for c in part {
                match c {
                    Call::Play if !self.playing => tasks.push(self.update(Message::TogglePlay)),
                    Call::Stop if self.playing => tasks.push(self.update(Message::Stop)),
                    Call::Command(name) => {
                        if let Err((what, hint)) = self.do_command(name, whose, tasks) {
                            problems.push(hint.map_or(what.clone(), |h| format!("{what}. {h}")));
                        }
                    }
                    _ => {}
                }
                if whole && !problems.is_empty() {
                    break;
                }
            }
        }
        problems
    }

    fn made_by(&mut self, whose: Whose) -> &mut Made {
        match whose {
            Whose::Own => &mut self.wish_made,
            Whose::Agent => &mut self.agent.made,
        }
    }

    /// Something in Find, by its name. What it sets going is for later if it's the song's own script that asks, and
    /// seen through if it's an agent. What's wrong, and what to try, if it can't be.
    fn do_command(
        &mut self,
        name: &str,
        whose: Whose,
        tasks: &mut Vec<Task<Message>>,
    ) -> Result<(), (String, Option<String>)> {
        let agents = whose == Whose::Agent || self.wish_by_agent;
        let found = match agents {
            false => palette::matches(self, name).into_iter().find(|f| f.0.eq_ignore_ascii_case(name)).map(|f| f.2),
            true => palette::every(self).into_iter().find(|f| f.0.eq_ignore_ascii_case(name)).map(|f| f.1),
        };
        let Some(m) = found else {
            let near = palette::matches(self, name).into_iter().next();
            return Err((
                format!("Find has nothing called {name}"),
                near.map(|(n, ..)| format!("Did you mean \"{n}\"?")),
            ));
        };
        if agents {
            let why = match limits::may(&m) {
                Some(Ok(())) => None,
                Some(Err(why)) => Some(why),
                None => Some("It hasn't been said whether an agent may"),
            };
            if let Some(why) = why {
                return Err((format!("“{name}” isn't for agents"), Some(why.into())));
            }
            let task = self.update(m);
            self.finish(task);
        } else {
            tasks.push(self.update(m));
        }
        Ok(())
    }

    /// What the song's own script asked of it, as one edit.
    pub(super) fn apply_calls(&mut self, calls: Vec<Call>) {
        if calls.is_empty() {
            return;
        }
        let turned = self.turned_since();
        self.step_done();
        let since = turned.unwrap_or(self.history.mark());
        // What a command sets going has never been waited for here.
        let problems = self.do_calls(&calls, Whose::Own, false, &mut vec![]);
        self.history.as_one(since);
        if let Some(s) = &self.script {
            let new = script::newly_made(&calls, &self.wish_made);
            if !new.is_empty() {
                let _ = s.tx.send(ToScript::Made(new));
            }
        }
        self.script_log.extend(problems.into_iter().map(Said::Words));
        self.after_history();
    }

    /// What an agent's loops asked of it, some time after the script was run. The same limits hold.
    fn apply_agents_calls(&mut self, calls: &[Call]) {
        if self.recording {
            self.agent.hear(["Something's being recorded, so what the loops asked for was left".to_string()]);
            return;
        }
        self.step_done();
        let since = self.history.mark();
        let problems = self.do_calls(calls, Whose::Agent, false, &mut vec![]);
        self.history.as_one(since);
        if self.history.mark() > since {
            self.history.name_last("Run an agent's loop".into());
        }
        let new = script::newly_made(calls, &self.agent.made);
        if let Some(s) = self.agents_script() {
            let _ = s.tx.send(ToScript::Made(new));
        }
        self.agent.hear(problems);
    }

    /// What the script thread says.
    pub(super) fn hear_scripts(&mut self) {
        let mut all: Vec<FromScript> = self.agent.waiting.drain(..).collect();
        for s in self.script.iter().chain(&self.agent.script) {
            all.extend(s.rx.try_iter());
        }
        let (mut calls, mut asked, mut said) = (vec![], vec![], vec![]);
        for m in all {
            match m {
                FromScript::Calls(Whose::Own, c) => calls.extend(c),
                FromScript::Calls(Whose::Agent, c) => asked.extend(c),
                FromScript::Log(Whose::Own, l) => said.extend(l),
                FromScript::Log(Whose::Agent, l) => self.agent.hear(l.iter().map(Said::to_string)),
                FromScript::Loops(whose, l) => {
                    self.loops_are(whose, &l);
                    match whose {
                        Whose::Own => self.loops = l,
                        Whose::Agent => self.agent.loops = l,
                    }
                }
                FromScript::Lit(l) => self.script_lights(l),
                FromScript::Sounds(whose, l) => self.loops_sound(whose, l),
                // One that was given up on.
                FromScript::Answer(_) => {}
            }
        }
        self.hear_script(said);
        self.apply_calls(calls);
        if !asked.is_empty() {
            self.apply_agents_calls(&asked);
        }
    }

    /// Another song's been put in this one's place: what an agent remembers was of the last.
    pub(super) fn agent_forgets(&mut self) {
        self.agent.made.clear();
        self.agent.began = None;
        self.loops_are(Whose::Own, &[]);
        self.loops_are(Whose::Agent, &[]);
    }

    /// See through what something's set going, for where there's no window to: reading a file, say. Whatever's asked
    /// of a window comes to nothing.
    pub fn finish(&mut self, task: Task<Message>) {
        let Some(mut all) = iced_runtime::task::into_stream(task) else { return };
        let Ok(at) = tokio::runtime::Builder::new_current_thread().enable_time().build() else { return };
        while let Ok(Some(next)) = at.block_on(async { tokio::time::timeout(DONE, all.next()).await }) {
            if let iced_runtime::Action::Output(m) = next {
                let then = self.update(m);
                self.finish(then);
            }
        }
    }

    /// Run some Wish on a copy of the song: what it says and what it'd change.
    fn try_out(&self, src: &str) -> Result<Answer, Wrong> {
        let mut song = self.kept();
        let before = song.clone();
        let mut w = script::runtime();
        script::show(&mut w, Arc::new(song.clone()));
        w.run(src, "request").map_err(Wrong::from)?;
        let (calls, mut made) = (w.take_calls(), Made::new());
        let mut problems = vec![];
        for c in &calls {
            // One that isn't found may be there once the rest's been done.
            if let Call::Command(name) = c
                && let Some((_, m)) = palette::every(self).into_iter().find(|f| f.0.eq_ignore_ascii_case(name))
                && let Some(Err(why)) = limits::may(&m)
            {
                return Err(Wrong::new(format!("“{name}” isn't for agents"), Some(why)));
            }
        }
        problems.extend(script::apply(&mut song, &calls, &mut made));
        w.made(&script::newly_made(&calls, &made));
        script::show(&mut w, Arc::new(song.clone()));
        let plays = w.tick(0.0, TRIED).len();
        let mut said = vec![];
        for s in w.take_log() {
            match s {
                Said::Trouble(t) => return Err(t.into()),
                Said::Words(w) => said.push(w),
            }
        }
        if let Some(p) = problems.into_iter().next() {
            return Err(Wrong::new(p, None));
        }
        if !w.loops().is_empty() {
            said.push(format!("Its loops ({}) play {plays} notes and moves in {TRIED} beats", w.loops().join(", ")));
        }
        Ok(Answer { said, changed: changes::between(&before, &song), ..Answer::default() })
    }

    /// What a report's asked for, ready to be listened to.
    pub(super) fn what_to_hear(&mut self, what: &Ask) -> Result<ToHear, Wrong> {
        let Ask::Report { bars, picture, track, against } = what else { unreachable!("it's a report") };
        let bars = some_bars(bars.as_deref())?;
        if let Some(t) = track.as_ref().filter(|t| !self.set.all_tracks().any(|x| x.name == **t)) {
            return Err(Wrong::new(format!("There's no track called {t}"), None));
        }
        let against = match against {
            Some(Then::Start) => self.agent.began.clone(),
            Some(Then::LastChange) => match self.history.before_last() {
                Some(s) => Some(s),
                None => return Err(Wrong::new("Nothing's been changed yet", None)),
            },
            None => None,
        };
        self.capture_states();
        let song = crate::load::Song { set: self.kept(), pool: self.pool.clone(), lost: self.lost.clone() };
        // Naming a track's asking for its picture: the words always have them all.
        let picture = (*picture || track.is_some()).then(|| track.clone());
        Ok(ToHear { song, bars, picture, against })
    }

    /// The song with only some of its tracks, and only the clips that some bars have something of.
    fn some(&self, tracks: Option<&[String]>, bars: Option<&str>) -> Result<Set, Wrong> {
        let mut set = self.kept();
        if let Some(names) = tracks {
            if let Some(n) = names.iter().find(|n| !set.all_tracks().any(|t| t.name == **n)) {
                return Err(Wrong::new(format!("There's no track called {n}"), None));
            }
            set.tracks.retain(|t| names.contains(&t.name));
        }
        if let Some(b) = some_bars(bars)? {
            let (from, to) = (crate::time::bar_start(&set, b.from - 1), crate::time::bar_start(&set, b.to));
            for t in &mut set.tracks {
                t.clips.retain(|c| c.start < to - 1e-6 && c.start + c.length > from + 1e-6);
            }
        }
        Ok(set)
    }

    fn song_told(&self, set: &Set) -> Value {
        // (Some of its tracks may have been left out of `set`, and it's as long as ever.)
        let all = &self.set;
        let bar = |beat: f64| crate::time::bar_of(set, beat + 1e-9).0 + 1;
        let track = |t: &crate::model::Track| {
            let effects: Vec<Value> = t
                .devices
                .iter()
                .map(|d| {
                    let name = crate::devices::spec(&d.kind).map_or(d.kind.as_str(), |s| s.name);
                    json!({"name": name, "kind": d.kind, "on": d.on})
                })
                .collect();
            let clips: Vec<Value> = t
                .clips
                .iter()
                .map(|c| {
                    let mut v = json!({"name": c.name, "bar": bar(c.start), "start": c.start, "length": c.length});
                    match c.audio {
                        Some(_) => v["recording"] = true.into(),
                        None => v["notes"] = c.notes.len().into(),
                    }
                    if c.mute {
                        v["mute"] = true.into();
                    }
                    v
                })
                .collect();
            let mut told = json!({
                "name": t.name, "kind": format!("{:?}", t.kind).to_lowercase(),
                "sound": (t.kind == Kind::Instrument).then(|| t.instrument.label()),
                "volume": rounded(t.volume), "pan": rounded(t.pan), "mute": t.mute, "solo": t.solo,
                "effects": effects, "clips": clips,
            });
            for (what, is) in script::routing::told(all, t) {
                told[what] = is;
            }
            told
        };
        let parts: Vec<Value> =
            set.markers.iter().map(|m| json!({"name": m.name, "bar": bar(m.beat), "start": m.beat})).collect();
        let mut told = json!({
            "name": set.name,
            "file": self.path.as_ref().map(|p| p.display().to_string()),
            "unsaved_changes": self.dirty,
            "tempo": set.tempo, "key": self.song_key_name(),
            "bars": if all.length() > 0.0 { bar(all.length() - 1e-6) } else { 0 }, "beats": all.length(),
            "repeats": set.looping.then(|| json!({"from": set.loop_start, "to": set.loop_end})),
            "parts": parts,
            "tracks": set.all_tracks().map(track).collect::<Vec<_>>(),
            "script": (!set.script.is_empty()).then_some(&set.script),
            "missing": self.lost,
            "last_done": self.history.names().next(),
        });
        for (what, is) in script::song::told(set) {
            told[what] = is;
        }
        told
    }

    /// Save the song that's open in the window for an agent, as Save and Save as do: to its own file, or to a new one
    /// that's its own from then on. Never over another song, and it's kept as a version. Where it went.
    pub(super) fn save_for_agent(&mut self, to: Option<&str>) -> Result<PathBuf, Wrong> {
        if self.recording {
            return Err(Wrong::new("Something's being recorded", Some("Save once it's finished")));
        }
        let own = self.path.clone();
        let beside = own.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let to = match to {
            None => own.clone().ok_or_else(|| {
                Wrong::new(
                    "It's a new song, with no file yet",
                    Some("Say where to, as a whole path. Ask them if you don't know"),
                )
            })?,
            Some(to) => {
                let home = to.strip_prefix("~/").and_then(|p| Some(PathBuf::from(std::env::var_os("HOME")?).join(p)));
                let to = project_path(home.unwrap_or_else(|| to.into()));
                match &beside {
                    _ if to.is_absolute() => to,
                    Some(dir) => dir.join(to),
                    None => {
                        let hint = "Start from / or ~/. The song has no folder yet for it to go in";
                        return Err(Wrong::new("That isn't a whole path", Some(hint)));
                    }
                }
            }
        };
        if own.as_ref() == Some(&to) {
            let there = std::fs::read_to_string(&to).ok();
            if there.as_deref().and_then(|t| Set::from_json(t).ok()).is_some_and(|was| self.is_another(&was)) {
                let hint = "Save it to a new file, with a name for the new song. If the old one isn't wanted, they can press \
                            Save themselves";
                return Err(Wrong::new(
                    "This would write over another song: nothing that's in the file is left",
                    Some(hint),
                ));
            }
        } else if to.exists() {
            let hint = "Give it another name. Only the song's own file can be written over";
            return Err(Wrong::new(format!("There's a file at {} already", to.display()), Some(hint)));
        } else if let Some(from) = beside.filter(|d| Some(d.as_path()) != to.parent()) {
            // A recording beside the song is written without its folder, and this is another.
            self.quietly(|s| {
                for s in &mut s.sounds {
                    s.path = resolve(&from, &s.path).to_string_lossy().into_owned();
                }
            });
        }
        self.dirty = true;
        self.write_by(to.clone(), true);
        // (If it couldn't be, that's what it says.)
        if self.dirty { Err(Wrong::new(self.status.clone(), None)) } else { Ok(to) }
    }

    /// Whether nothing of a song is left in this one.
    fn is_another(&self, was: &Set) -> bool {
        let shares = |s: &Set| s.tracks.iter().any(|t| self.set.track(t.id).is_some());
        // (It may have gone back to an earlier save, that the last has nothing of.)
        !was.tracks.is_empty()
            && !shares(was)
            && !(0..self.versions.list().len()).rev().any(|i| self.versions.song(i).is_some_and(|s| shares(&s)))
    }

    /// Write the song to a new file, and never over one that's there. Where it goes.
    pub fn save_new(&mut self, to: &Path) -> Result<PathBuf, Wrong> {
        use std::io::Write;
        let to = project_path(to.to_path_buf());
        let whole = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        self.capture_states();
        let song = self.song_for(&to);
        let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let hint = "Saving over a song is left to whoever's it is. Give another name";
                return Err(Wrong::new(format!("There's a file at {} already", to.display()), Some(hint)));
            }
            Err(e) => return Err(Wrong::new(format!("Couldn't save {}: {e}", to.display()), None)),
        };
        if let Err(e) = file.write_all(song.to_json().as_bytes()).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&to);
            return Err(Wrong::new(format!("Couldn't save {}: {e}", to.display()), None));
        }
        self.dirty = false;
        Ok(whole(&to))
    }
}

/// The sounds that have all of some words in their names, or how many there are of each kind and what they're like.
fn sounds(find: Option<&str>) -> Value {
    let all = choices();
    let Some(find) = find.filter(|f| !f.trim().is_empty()) else {
        let mut kinds: Vec<(&str, Vec<&str>)> = vec![];
        for s in &all {
            let kind = s.split(" · ").next().unwrap_or(s);
            match kinds.iter_mut().find(|k| k.0 == kind) {
                Some(k) => k.1.push(s),
                None => kinds.push((kind, vec![s])),
            }
        }
        let told =
            |(kind, s): &(&str, Vec<&str>)| json!({"kind": kind, "sounds": s.len(), "such_as": s[..s.len().min(3)]});
        return kinds.iter().map(told).collect();
    };
    let words: Vec<String> = find.to_lowercase().split_whitespace().map(Into::into).collect();
    let has = |s: &&String| words.iter().all(|w| s.to_lowercase().contains(w));
    all.iter().filter(has).cloned().collect()
}

fn effects(kind: Option<&str>) -> Result<Value, Wrong> {
    let Some(kind) = kind else {
        return Ok(crate::devices::all().iter().map(|d| json!({"kind": d.kind, "name": d.name})).collect());
    };
    let spec = crate::devices::spec(kind)
        .ok_or_else(|| Wrong::new(format!("There's no effect called {kind}"), Some("Ask for effects with no kind")))?;
    let knob = |k: wish::Knob| match k.choices.is_empty() {
        true => json!({"knob": k.name, "from": k.min, "to": k.max, "unit": k.unit, "starts_at": k.value}),
        false => json!({"knob": k.name, "choices": k.choices, "starts_at": k.choices.get(k.value as usize)}),
    };
    let knobs: Vec<Value> = script::knobs(spec, &spec.defaults()).into_iter().map(knob).collect();
    Ok(json!({"kind": kind, "name": spec.name, "knobs": knobs}))
}

fn no_song() -> Wrong {
    Wrong::new("There's no song open", Some("Opening one is left to whoever's at the window"))
}

fn some_bars(said: Option<&str>) -> Result<Option<Bars>, Wrong> {
    let read = |b| Bars::read(b).ok_or_else(|| Wrong::new(format!("{b} isn't some bars"), Some("Say 9-16, or 9")));
    said.map(read).transpose()
}

fn rounded(x: f32) -> Value {
    num(x as f64).parse::<f64>().unwrap_or(0.0).into()
}

fn printed(words: &[String]) -> Option<String> {
    (!words.is_empty()).then(|| format!("It had printed: {}", words.join(" / ")))
}

#[cfg(test)]
impl App {
    pub(super) fn agent_says(&mut self, m: FromScript) {
        self.agent.waiting.push_back(m);
    }
}
