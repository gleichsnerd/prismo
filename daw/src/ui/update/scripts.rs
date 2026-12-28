// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish: the project's script, a clip as code, and what's typed on the Stage.

use super::super::*;
use super::elsewhere;

/// The two places code is written, by the names they're found by.
pub(in crate::ui) const SCRIPT: &str = "script";
pub(in crate::ui) const CLIP_CODE: &str = "clip code";

impl App {
    pub(super) fn scripts_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ClipWish => self.write_clip_as_wish(),
            Message::ClipCode(a) => self.clip_code.perform(a),
            Message::ClipRun(again) => self.run_clip_script(again),
            Message::SaveWish(src) => return self.save_script(src),
            Message::UseScript(src) => self.use_script(src),
            Message::WishOpen => return self.open_script_dialog(),
            Message::WishFile(p) => self.open_script(p),
            Message::ScriptEdit(action) => self.edit_script(action),
            Message::ScriptRun => self.run_script(),
            Message::ScriptStop => self.stop_script(),
            Message::ScriptBake => self.bake_script(),
            Message::CodeLine(clip, line) => return self.go_to_line(clip, line),
            Message::ReplInput(s) => self.repl = s,
            Message::ReplRun => self.run_typed_line(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn write_clip_as_wish(&mut self) {
        self.clip_wish = !self.clip_wish;
        self.clip_trouble = None;
        let drums = self.open_clip().is_some_and(|(t, _)| matches!(t.instrument, Instrument::Kit { .. }));
        let code = self.open_clip().and_then(|(_, c)| c.script.clone()).unwrap_or_else(|| {
            if drums {
                "-- `here` is this clip's track; t its cursor\nt:euclid(here, \"c1\", 5, 16)\nt:steps(here, \"~ d1 ~ d1\")\nt:steps(here, \"f#1 f#1 f#1 f#1 f#1 f#1 f#1 f#1\", {vel = 0.4})".into()
            } else {
                "-- `here` is this clip's track; t its cursor\nt:steps(here, \"c3 ~ e3 g3 ~ c4 ~ g3\")\nif t:chance(0.5) then t:at(3):play(here, \"b3\", {len = 0.5}) end".into()
            }
        });
        self.clip_code = iced::widget::text_editor::Content::with_text(&code);
    }

    fn run_clip_script(&mut self, again: bool) {
        let Some((t, c)) = self.open_clip().map(|(t, c)| (t.id, c.clone())) else { return };
        self.clip_round = if again { self.clip_round + 1 } else { 0 };
        let code = self.clip_code.text();
        match crate::script::clip_notes(&self.set, t, &code, c.extent(), self.clip_round) {
            Ok((notes, amiss)) => {
                let n = notes.len();
                self.edit(|s| {
                    if let Some(cl) = s.clip_mut(c.id) {
                        cl.notes = notes;
                        cl.script = Some(code);
                    }
                });
                self.notes.clear();
                self.clip_trouble = amiss;
                self.status = if n == 1 { "Wish wrote 1 note".into() } else { format!("Wish wrote {n} notes") };
            }
            Err(e) => {
                self.clip_trouble = Some(e);
                self.status = "The notes are as they were: the code needs putting right".into();
            }
        }
    }

    fn save_script(&mut self, src: String) -> Task<Message> {
        let name = format!("{}.wish", file_safe(&self.set.name));
        Task::perform(
            async move {
                let f = rfd::AsyncFileDialog::new().set_file_name(name).add_filter("Wish", &["wish"]).save_file().await;
                let Some(f) = f else { return Err(String::new()) };
                std::fs::write(f.path(), src).map(|_| f.path().to_path_buf()).map_err(|e| e.to_string())
            },
            Message::ExportedProject,
        )
    }

    fn use_script(&mut self, src: String) {
        self.edit(|s| s.script = src.clone());
        self.editor = iced::widget::text_editor::Content::with_text(&src);
        self.script_trouble = None;
        self.tab = Tab::Script;
    }

    fn open_script_dialog(&mut self) -> Task<Message> {
        Task::perform(
            async {
                let f = rfd::AsyncFileDialog::new().add_filter("Wish", &["wish"]).pick_file().await?;
                Some(f.path().to_path_buf())
            },
            |p| p.map_or(Message::Opened(None), Message::WishFile),
        )
    }

    fn open_script(&mut self, p: PathBuf) {
        match std::fs::read_to_string(&p) {
            Ok(src) => {
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                // From the start screen, it's a project of its own.
                if self.home {
                    self.home = false;
                    let name = name.clone();
                    self.swap_song(Set { name, script: src.clone(), ..Set::default() }, None);
                    self.shown.clear();
                    self.after_history();
                }
                let _ = self.update(Message::UseScript(src));
                self.panel = true;
                self.dirty = true;
                self.status = format!("{name} is in the Wish tab: Run plays it");
            }
            Err(e) => self.status = format!("Couldn't open it: {e}"),
        }
    }

    fn edit_script(&mut self, action: iced::widget::text_editor::Action) {
        let edit = action.is_edit();
        self.editor.perform(action);
        if edit {
            self.set.script = self.editor.text();
            self.dirty = true;
        }
    }

    fn run_script(&mut self) {
        self.set.script = self.editor.text();
        self.script_trouble = None;
        // The one there is to try has tracks to play on, or it'd be silent.
        let has = |s: &Set, n: &str| s.tracks.iter().any(|t| t.name == n);
        let bare = !(has(&self.set, "Drums") && has(&self.set, "Bass"));
        if self.set.script.trim() == EXAMPLE.trim() && bare {
            self.edit(|s| {
                if !has(s, "Drums") {
                    s.add_player("Drums", Instrument::kit());
                }
                if !has(s, "Bass") {
                    s.add_player("Bass", Instrument::prism(Some("Reese")));
                }
            });
            self.status = "It plays Drums and Bass, so they've been added. Press Play".into();
        }
        let src = self.set.script.clone();
        match &self.script {
            Some(s) => {
                let _ = s.tx.send(crate::script::ToScript::Set(Arc::new(self.set.clone())));
                let _ = s.tx.send(crate::script::ToScript::Run(src));
            }
            None => {
                // No audio: run it here for what it does to the set.
                let mut w = crate::script::runtime();
                w.set_tracks(crate::script::tracks(&self.set));
                let how = crate::script::ran(&mut w, &src);
                let mut said = w.take_log();
                said.push(how);
                self.hear_script(said);
                let calls = w.take_calls();
                self.apply_calls(calls);
                self.loops = w.loops();
            }
        }
    }

    /// What a script's said, in the console. The first thing that's wrong is put by the code, too.
    pub(in crate::ui) fn hear_script(&mut self, said: Vec<Said>) {
        for s in &said {
            if let Said::Trouble(t) = s
                && t.line.is_some()
                && self.script_trouble.is_none()
            {
                self.script_trouble = Some(t.clone());
                if !(self.panel && self.tab == Tab::Script) {
                    self.status = format!("Something's wrong in the Wish tab, on line {}", t.line.unwrap_or(1));
                }
            }
        }
        self.script_log.extend(said);
        let over = self.script_log.len().saturating_sub(400);
        self.script_log.drain(..over);
    }

    /// Pick out a line of the code, to put it right.
    fn go_to_line(&mut self, clip: bool, line: usize) -> Task<Message> {
        use iced::widget::text_editor::{Action, Cursor, Motion, Position};
        let (code, id) = if clip { (&mut self.clip_code, CLIP_CODE) } else { (&mut self.editor, SCRIPT) };
        let line = line.clamp(1, code.line_count().max(1)) - 1;
        code.move_to(Cursor { position: Position { line, column: 0 }, selection: None });
        // (This brings it into sight as well.)
        code.perform(Action::Select(Motion::End));
        iced::widget::operation::focus(id)
    }

    fn stop_script(&mut self) {
        if let Some(s) = &self.script {
            let _ = s.tx.send(crate::script::ToScript::Stop);
        }
        self.status = if self.loops.is_empty() { "No loops are playing" } else { "The loops have stopped" }.into();
        self.loops.clear();
    }

    fn bake_script(&mut self) {
        let src = self.editor.text();
        let (from, to) = if self.set.looping {
            (self.set.loop_start, self.set.loop_end)
        } else {
            (self.playhead, self.playhead + 16.0)
        };
        let mut log = vec![];
        let mut failed = None;
        self.edit(|s| match crate::script::bake(s, &src, from, to) {
            Ok(l) => log = l,
            Err(e) => failed = Some(e),
        });
        self.script_trouble = None;
        log.push(match failed {
            Some(e) => Said::Trouble(e),
            None => Said::Words(format!("What it played is in clips now, from beat {from} to {to}")),
        });
        self.hear_script(log);
    }

    fn run_typed_line(&mut self) {
        let line = std::mem::take(&mut self.repl);
        if line.trim().is_empty() {
            return;
        }
        match &self.script {
            Some(s) => {
                let _ = s.tx.send(crate::script::ToScript::Eval(line));
            }
            None => {
                let mut w = crate::script::runtime();
                w.set_tracks(crate::script::tracks(&self.set));
                self.hear_script(crate::script::typed(&mut w, &line));
                let calls = w.take_calls();
                self.apply_calls(calls);
            }
        }
    }
}
