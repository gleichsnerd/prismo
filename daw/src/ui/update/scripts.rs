// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Wish: the project's script, a clip as code, and what's typed on the Stage.

use super::super::*;
use super::elsewhere;
use crate::ui::writing::{self, Pick, Suggest};

/// The two places code is written, by the names they're found by.
pub(in crate::ui) const SCRIPT: &str = "script";
pub(in crate::ui) const CLIP_CODE: &str = "clip code";

/// What becomes of the list of what could come next, once something's been done to the code.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    /// A letter more: it's looked for.
    Look,
    /// A letter fewer: only if it was there already.
    LookAgain,
    Leave,
    Close,
}

impl Next {
    fn after(a: &iced::widget::text_editor::Action) -> Next {
        use iced::widget::text_editor::{Action, Edit};
        match a {
            Action::Edit(Edit::Insert(_)) => Next::Look,
            Action::Edit(Edit::Backspace) => Next::LookAgain,
            Action::Scroll { .. } => Next::Leave,
            _ => Next::Close,
        }
    }
}

/// Put a number in another's place in a line. False if there isn't one there any more.
pub(in crate::ui) fn replaced(code: &mut marks::Code, line: usize, at: std::ops::Range<usize>, to: &str) -> bool {
    use iced::widget::text_editor::{Action, Cursor, Edit, Position};
    let there = code.line(line).is_some_and(|l| l.text.get(at.clone()).is_some_and(|n| n.parse::<f64>().is_ok()));
    if there {
        let place = |column| Position { line, column };
        code.move_to(Cursor { position: place(at.end), selection: Some(place(at.start)) });
        code.perform(Action::Edit(Edit::Paste(Arc::new(to.to_string()))));
    }
    there
}

impl App {
    pub(super) fn scripts_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ClipWish => {
                self.write_clip_as_wish();
                // (Which finds where its notes are in it, too.)
                if self.clip_wish {
                    return self.look_now(true);
                }
            }
            Message::ClipCode(a) => {
                let how = Next::after(&a);
                let edit = a.is_edit();
                self.clip_code.perform(a);
                self.suggest_next(true, how);
                if edit {
                    return self.code_changed(true);
                }
            }
            Message::ClipRun(again) => {
                self.suggest = None;
                self.turning_forgotten();
                self.run_clip_script(again);
                return self.look_now(true);
            }
            Message::SaveWish(src) => return self.save_script(src),
            Message::UseScript(src) => self.use_script(src),
            Message::WishOpen => return self.open_script_dialog(),
            Message::WishFile(p) => self.open_script(p),
            Message::ScriptEdit(action) => {
                let how = Next::after(&action);
                let edit = action.is_edit();
                self.edit_script(action);
                self.suggest_next(false, how);
                if edit {
                    return self.code_changed(false);
                }
            }
            Message::Suggest(pick) => return self.pick_suggestion(pick),
            Message::ScriptRun => {
                self.suggest = None;
                self.run_script();
                return self.look_now(false);
            }
            Message::LookOver(clip, changes) => return self.look_over(clip, changes),
            Message::LookedOver(clip, looked) => return self.looked_over(clip, looked),
            Message::TurnNumber(turn) => return self.turn_number(turn),
            Message::ScriptStop => self.stop_script(),
            Message::ScriptBake => self.bake_script(),
            Message::OpenLoops(track) => return self.open_loops(track),
            Message::GiveBack(track) => self.give_back(track),
            Message::CodeLine(clip, line) => return self.go_to_line(clip, line),
            Message::ReplInput(s) => self.repl = s,
            Message::ReplRun => self.run_typed_line(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn suggest_next(&mut self, clip: bool, how: Next) {
        match how {
            Next::Leave => {}
            Next::Look => self.look_for_next(clip, false),
            Next::LookAgain if self.suggest.is_some() => self.look_for_next(clip, false),
            Next::LookAgain | Next::Close => self.suggest = None,
        }
    }

    /// See what could be written where the caret is.
    fn look_for_next(&mut self, clip: bool, asked: bool) {
        let code = if clip { &self.clip_code } else { &self.editor };
        let now = code.cursor();
        let (line, column) = (now.position.line, now.position.column);
        let song = writing::Song { app: self, clip };
        // (A selection's about to be written over, so there's no telling.)
        let found = now.selection.is_none().then(|| code.text());
        let found = found.and_then(|text| wish::suggest::suggest(&text, line, column, &song, asked));
        self.suggest = found.map(|found| {
            let text = code.line(line).map(|l| l.text.into_owned()).unwrap_or_default();
            let back = text.get(found.from..column).map_or(0, |t| t.chars().count());
            Suggest { clip, line, column, found, at: 0, top: 0, back, heard: false }
        });
    }

    fn pick_suggestion(&mut self, pick: Pick) -> Task<Message> {
        if let Pick::Open(clip) = pick {
            self.look_for_next(clip, true);
            return Task::none();
        }
        let Some(s) = &mut self.suggest else { return Task::none() };
        match pick {
            Pick::Open(_) => {}
            Pick::Look(i) => s.go(i),
            Pick::Scroll(by) => s.scroll(by),
            Pick::Step(by) => {
                // One at a time it goes round. A pageful stops at the end.
                let last = s.found.all.len() as i32 - 1;
                let to = s.at as i32 + by;
                s.go(match by {
                    1 if to > last => 0,
                    -1 if to < 0 => last,
                    _ => to.clamp(0, last),
                } as usize);
                return self.hear_suggestion();
            }
            Pick::Hear => return self.hear_suggestion(),
            Pick::Take(i) => return self.take_suggestion(i),
            Pick::Close => {
                let heard = s.heard;
                self.suggest = None;
                if heard {
                    return self.update(Message::Hear(None));
                }
            }
        }
        Task::none()
    }

    /// The one that's picked out, if it's something to hear: a sound, or a note on its track.
    fn hear_suggestion(&mut self) -> Task<Message> {
        let Some(s) = &mut self.suggest else { return Task::none() };
        let one = &s.found.all[s.at];
        if let Some(what) = writing::sound_of(one) {
            s.heard = true;
            return self.update(Message::Hear(Some(what)));
        }
        if one.sort == wish::suggest::Sort::Note {
            let on = match &s.found.track {
                Some(name) => self.set.tracks.iter().find(|t| t.name == *name).map(|t| t.id),
                None => self.track,
            };
            if let (Some(track), Some(key)) = (on, crate::script::note_key(&one.name)) {
                self.sound_note(track, key);
            }
        }
        // What was being heard isn't what's picked out now.
        if std::mem::take(&mut self.suggest.as_mut().unwrap().heard) {
            return self.update(Message::Hear(None));
        }
        Task::none()
    }

    /// Write one of them, in place of what there was of it.
    fn take_suggestion(&mut self, i: usize) -> Task<Message> {
        use iced::widget::text_editor::{Action, Cursor, Edit, Position};
        let Some(s) = self.suggest.take() else { return Task::none() };
        let Some(one) = s.found.all.get(i) else { return Task::none() };
        let code = if s.clip { &mut self.clip_code } else { &mut self.editor };
        // Other code may have been brought in since.
        if code.cursor().position != (Position { line: s.line, column: s.column }) {
            return Task::none();
        }
        // Lines after the first go in as far as this one does.
        let text = code.line(s.line).map(|l| l.text.into_owned()).unwrap_or_default();
        let margin = &text[..text.len() - text.trim_start().len()];
        let written = one.text.replace('\n', &format!("\n{margin}"));
        let before = one.text[..one.caret].replace('\n', &format!("\n{margin}"));
        let at = |column| Position { line: s.line, column };
        let selection = (s.found.from != s.found.to).then(|| at(s.found.from));
        code.move_to(Cursor { position: at(s.found.to), selection });
        code.perform(Action::Edit(Edit::Paste(Arc::new(written))));
        let position = match before.rsplit_once('\n') {
            Some((lines, last)) => Position { line: s.line + lines.matches('\n').count() + 1, column: last.len() },
            None => at(s.found.from + before.len()),
        };
        code.move_to(Cursor { position, selection: None });
        if !s.clip {
            self.set.script = self.editor.text();
            self.dirty = true;
        }
        let look = self.code_changed(s.clip);
        // What goes in its brackets is next.
        self.look_for_next(s.clip, false);
        if s.heard { Task::batch([look, self.update(Message::Hear(None))]) } else { look }
    }

    fn write_clip_as_wish(&mut self) {
        self.clip_wish = !self.clip_wish;
        self.clip_trouble = None;
        let drums = self.open_clip().is_some_and(|(t, _)| matches!(t.instrument, Instrument::Kit { .. }));
        let code = self.open_clip().and_then(|(_, c)| c.script.clone()).unwrap_or_else(|| {
            if drums {
                "-- `here` is this clip's track; t its cursor\nt:euclid(here, \"c1\", 5, 16)\nt:steps(here, \"~ d1 ~ d1\")\nt:steps(here, \"e1 e1 e1 e1 e1 e1 e1 e1\", {vel = 0.4})".into()
            } else {
                "-- `here` is this clip's track; t its cursor\nt:steps(here, \"c3 ~ e3 g3 ~ c4 ~ g3\")\nif t:chance(0.5) then t:at(3):play(here, \"b3\", {len = 0.5}) end".into()
            }
        });
        self.clip_code = marks::Code::with_text(&code);
        self.code_replaced(true);
    }

    fn run_clip_script(&mut self, again: bool) {
        let Some((t, c)) = self.open_clip().map(|(t, c)| (t.id, c.clone())) else { return };
        self.clip_round = if again { self.clip_round + 1 } else { 0 };
        let code = self.clip_code.text();
        match crate::script::write_clip(&self.set, t, &code, c.extent(), self.clip_round) {
            Ok(crate::script::Written { notes, amiss, .. }) => {
                let n = notes.len();
                self.edit(|s| {
                    if let Some(cl) = s.clip_mut(c.id) {
                        cl.notes = notes;
                        cl.script = Some(code);
                    }
                });
                self.notes.clear();
                self.clip_trouble = amiss.into_iter().next();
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
        self.editor = marks::Code::with_text(&src);
        self.code_replaced(false);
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
        self.turning_forgotten();
        self.wish_by_agent = false;
        self.send_script(self.set.script.clone());
    }

    /// Have it run, by the thread its loops play from.
    pub(in crate::ui) fn send_script(&mut self, src: String) {
        self.script_is(src.clone());
        match &self.script {
            Some(s) => {
                let _ = s.tx.send(crate::script::ToScript::Set(Arc::new(self.set.real())));
                let _ = s.tx.send(crate::script::ToScript::Run(src));
            }
            None => {
                // No audio: run it here for what it does to the set.
                let mut w = crate::script::runtime();
                crate::script::show(&mut w, Arc::new(self.set.real()));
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
        let mut said = said;
        if self.by_turning().is_some() {
            // It's run many times over.
            said.retain(|s| !matches!(s, Said::Words(w) if w.starts_with("Ran it")));
        }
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
        self.tell_scripts(|| crate::script::ToScript::Stop);
        self.status = if self.loops.is_empty() { "No loops are playing" } else { "The loops have stopped" }.into();
        self.loops.clear();
        self.script_is(String::new());
    }

    /// What the loops play becomes clips, all of it at once, and the script leaves those tracks alone.
    fn bake_script(&mut self) {
        self.stop_looking();
        let sounds: Vec<_> = self.loops_sounds().cloned().collect();
        let (mut log, mut made) = (vec![], vec![]);
        let mut failed = None;
        if sounds.is_empty() {
            // It isn't playing, so there's all it does to the song to do as well.
            let (src, end) = (self.editor.text(), crate::script::reach(&self.set));
            let drawn = self.drawn_lanes();
            self.edit(|s| {
                let clips = |s: &Set| s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect::<Vec<_>>();
                let before = clips(s);
                match crate::script::bake(s, &src, 0.0, end) {
                    Ok(l) => log = l,
                    Err(e) => failed = Some(e),
                }
                // (Clips it wrote itself are the song's already.)
                let new =
                    s.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.name == "Wish" && !before.contains(&c.id));
                made = new.map(|c| c.id).collect();
                crate::script::taken(s, &made);
            });
            self.show_drawn(&drawn);
        } else {
            // What's seen is what's kept, and not what it'd come to another time.
            let tracks: Vec<u64> = self.looped().iter().map(|l| l.track).collect();
            self.edit(|s| {
                made = tracks.iter().filter_map(|t| crate::script::clip_of(s, *t, &sounds)).collect();
                crate::script::taken(s, &made);
            });
        }
        self.script_trouble = None;
        if let Some(e) = failed {
            log.push(Said::Trouble(e));
        } else if made.is_empty() {
            let why = "There's nothing to turn into clips: no loop plays a note on a track that's there";
            self.status = why.into();
            log.push(Said::Words(why.into()));
        } else {
            let what = if made.len() == 1 { "1 clip".into() } else { format!("{} clips", made.len()) };
            self.status = format!("It's {what} of yours now, and the script leaves them alone");
            self.selected = made;
        }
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
                crate::script::show(&mut w, Arc::new(self.set.real()));
                self.hear_script(crate::script::typed(&mut w, &line));
                let calls = w.take_calls();
                self.apply_calls(calls);
            }
        }
    }
}
