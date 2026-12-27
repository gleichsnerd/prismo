// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish: the project's script, a clip as code, and what's typed on the Stage.

use super::super::*;
use super::elsewhere;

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
            Message::ReplInput(s) => self.repl = s,
            Message::ReplRun => self.run_typed_line(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn write_clip_as_wish(&mut self) {
        self.clip_wish = !self.clip_wish;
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
            Ok(notes) => {
                let n = notes.len();
                self.edit(|s| {
                    if let Some(cl) = s.clip_mut(c.id) {
                        cl.notes = notes;
                        cl.script = Some(code);
                    }
                });
                self.notes.clear();
                self.status = format!("Wish wrote {n} notes");
            }
            Err(e) => self.status = format!("Wish: {e}"),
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
                match w.run(&src, "script") {
                    Ok(()) => {
                        let calls = w.take_calls();
                        self.apply_calls(calls);
                        self.script_log.extend(w.take_log());
                        self.loops = w.loops();
                    }
                    Err(e) => self.script_log.push(e),
                }
            }
        }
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
        match failed {
            Some(e) => self.script_log.push(e),
            None => {
                self.script_log.extend(log);
                self.script_log.push(format!("What it played is in clips now, from beat {from} to {to}"));
            }
        }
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
                let r = w.eval(&line).unwrap_or_else(|e| e);
                self.script_log.push(format!("> {line}"));
                self.script_log.push(r);
                let calls = w.take_calls();
                self.apply_calls(calls);
            }
        }
    }
}
