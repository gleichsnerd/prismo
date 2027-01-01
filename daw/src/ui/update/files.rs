// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Songs on disk: opening, saving, exporting, and undoing.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn files_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ExportFor(i) => self.export_for_place(i),
            Message::ExportMore => self.export_more = !self.export_more,
            Message::UndoTo(n) => self.undo_to(n),
            Message::RedoTo(n) => self.redo_to(n),
            Message::OpenPath(p) if has_ext(&p, "wish") => return self.update(Message::WishFile(p)),
            // A sound, a film or some notes: they go in the song that's open, or in one of their own.
            Message::OpenPath(p) if for_a_song(&p) => return self.open_into_song(p),
            Message::OpenPath(p) if foreign(&p) => {
                self.status = "Opening…".into();
                return Task::perform(async move { Some(bring_in(&p)) }, Message::ImportedProject);
            }
            Message::OpenPath(p) => return self.open_song(p),
            Message::Template(name) => return self.start_from_template(name),
            Message::RestoreAutosave => return self.restore_autosave(),
            Message::ExportOpen => self.open_export(),
            Message::ExportClose => self.export = None,
            Message::ExportFormat(n) => self.set_export_format(n),
            Message::ExportRange(looped) => self.set_export_range(looped),
            Message::ExportLufs(n) => self.set_export_loudness(n),
            Message::ExportRate(r) => self.set_export_rate(r),
            Message::ExportDither => self.set_export_dither(),
            Message::ExportGo => return self.start_export(),
            // No file was chosen: it's all still there to choose again.
            Message::ExportTo(None) => {}
            Message::ExportTo(Some(p)) => return self.export_to(p),
            Message::ShowSong => self.show_song_file(),
            Message::BackToVersion(i) => return self.back_to_version(i),
            Message::NameVersion(i, name) => {
                // It's in the file once that's saved.
                if self.versions.name(i, &name) {
                    self.dirty = true;
                    self.status = "Named. Save to keep the name".into();
                }
            }
            Message::Earlier => self.earlier += 1,
            Message::AskCompress(ask) => {
                self.compressing = ask;
                if ask {
                    (self.tab, self.panel) = (Tab::History, true);
                }
            }
            Message::Compress(keep) => self.compress_history(keep),
            Message::SaveBare => return self.save_bare(),
            Message::SavedBare(None) => {}
            Message::SavedBare(Some(p)) => self.write_bare(project_path(p)),
            Message::Undo => return self.undo_step(),
            Message::Redo => return self.redo_step(),
            Message::New => self.new_song(),
            Message::Open => return self.open_dialog(),
            Message::Opened(Some((path, text))) => return self.use_opened(path, &text),
            Message::Opened(None) => {}
            Message::Save => match self.path.clone() {
                Some(p) => self.write(p),
                None => return self.update(Message::SaveAs),
            },
            Message::SaveAs => return self.save_as(),
            Message::Saved(Some(p)) => {
                self.write(project_path(p));
                return self.close_if_saved();
            }
            // No file was chosen: whatever it was for is off.
            Message::Saved(None) => (self.closing, self.leaving) = (None, None),
            Message::Bounce => {
                return self.update(Message::ExportOpen);
            }
            Message::BounceWav => return self.bounce_wav(),
            Message::Bounced(Ok((path, too_loud))) => self.say_exported(path, too_loud),
            Message::ShowMade => self.show_made_file(),
            Message::Bounced(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't export it: {e}");
                }
            }
            Message::ExportStems => return self.export_stems(),
            Message::StemsTo(None) => {}
            Message::StemsTo(Some(dir)) => return self.export_stems_to(dir),
            Message::StemsDone(Ok((dir, count, lowered))) => self.say_stems_exported(dir, count, lowered),
            Message::StemsDone(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't export the tracks: {e}");
                }
            }
            Message::ExportProject => return self.export_project(),
            Message::ExportedProject(Ok(p)) => self.made_file("Saved a copy", p),
            Message::ExportedProject(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't save it: {e}");
                }
            }
            Message::ImportProject => return self.import_project(),
            Message::CameRead => self.came = None,
            Message::BringFind => return self.find_other_song(),
            Message::BringFrom(p) => return self.read_other_song(p),
            Message::BringRead(None) => {}
            Message::BringRead(Some(read)) => self.show_other_song(*read),
            Message::BringPick(id) => {
                if let Some(other) = &mut self.bringing {
                    other.pick(id);
                }
            }
            Message::BringAll(all) => {
                if let Some(other) = &mut self.bringing {
                    other.picked = if all { other.tracks().map(|t| t.id).collect() } else { vec![] };
                }
            }
            Message::BringBare(bare) => {
                if let Some(other) = &mut self.bringing {
                    other.bare = bare;
                }
            }
            Message::BringOff => self.bringing = None,
            Message::BringIn => return self.bring_in_tracks(),
            Message::ImportedProject(Some(Ok((song, left)))) => return self.use_imported(song, &left),
            Message::ImportedProject(Some(Err(e))) => self.status = format!("Couldn't open it: {e}"),
            Message::ImportedProject(None) => {}
            Message::ExportMidi => return self.export_midi(),
            Message::ImportMidi => return self.import_midi(),
            Message::MidiFile(Some(bytes)) => self.add_midi_file(&bytes),
            Message::MidiFile(None) => {}
            Message::SoundsLoaded(list) => return self.keep_loaded_sounds(list),
            Message::FindLost => return self.look_for_lost(),
            Message::LostFound(found, asked) => return self.found_lost(found, asked),
            Message::LostLater => self.lost_shown = false,
            Message::Collect => self.collect_and_save(),
            Message::BackUp if self.last_save.elapsed() > Duration::from_secs(60) => {
                self.last_save = Instant::now();
                return self.act(Message::Autosave);
            }
            Message::BackUp => self.back_up(),
            Message::Autosave => self.write_autosave(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn add_midi_file(&mut self, bytes: &[u8]) {
        match crate::midi::import(bytes) {
            Ok(imp) => {
                let at = self.playhead;
                let mut made = vec![];
                let bare = self.set.tracks.iter().all(|t| t.clips.is_empty());
                self.edit(|s| {
                    made = crate::midi::add_to(s, &imp, at);
                    // All there is goes round, and not some silence after it, or only its start.
                    let bar = time::bar_of(s, 0.0).2;
                    let end = s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start + c.length).fold(0.0, f64::max);
                    if bare && s.looping && end > 0.0 {
                        (s.loop_start, s.loop_end) = (0.0, (end / bar - 1e-6).ceil() * bar);
                    }
                });
                self.after_history();
                self.track = made.first().copied().or(self.track);
                self.status = match made.len() {
                    0 => "There are no notes in that file".into(),
                    1 => "Its notes are on a track of their own. Press Play to hear them, or pick another sound for it"
                        .into(),
                    n => format!("Its notes are on {n} tracks. Press Play to hear them, or pick other sounds for them"),
                };
            }
            Err(e) => self.status = format!("Couldn't read it: {e}"),
        }
    }

    fn export_stems_to(&mut self, dir: PathBuf) -> Task<Message> {
        self.export = None;
        self.capture_states();
        let set = self.set.real();
        let pool = self.pool.clone();
        self.status = "Exporting each track…".into();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut stems = audio::stems(&set, &pool, 48000.0, crate::export::RINGS);
                    let mut all: Vec<_> = stems.iter_mut().map(|s| &mut s.1).collect();
                    crate::export::end(&mut all, 48000.0, crate::export::RINGS);
                    let down = audio::fit(&mut stems);
                    let ids: Vec<u64> = stems.iter().map(|s| s.0).collect();
                    for ((_, a), name) in stems.iter().zip(stem_names(&set, &ids)) {
                        pool::write_wav24(&dir.join(name), a, 48000)?;
                    }
                    Ok((dir, stems.len(), down))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            Message::StemsDone,
        )
    }

    fn use_opened(&mut self, path: PathBuf, text: &str) -> Task<Message> {
        match song_and_past(&path, text) {
            Ok((s, past)) => {
                remember(&path);
                let (had, more) = (self.dirty, !past.undo.is_empty());
                let when = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
                let backup = backup_of(&path);
                self.newer = (when(&backup) > when(&path)).then_some(backup);
                self.home = false;
                self.swap_song_and_past(s, Some(path), past);
                self.dirty = false;
                self.shown.clear();
                self.pool.sounds.clear();
                self.pool.variants.clear();
                self.after_history();
                self.show_start();
                self.status = if had && more {
                    "Opened. What you had before is in History, under what was done to this one".into()
                } else if had {
                    format!("Opened. Undo ({}) brings back what you had", tips::keys("Cmd+Z"))
                } else {
                    "Opened".into()
                };
                // With a later backup to go to, they're for that.
                if self.newer.is_none() {
                    self.bring_back_takes();
                }
                return self.load_sounds();
            }
            Err(e) => self.status = format!("Couldn't open it: {e}"),
        }
        Task::none()
    }

    fn export_to(&mut self, p: PathBuf) -> Task<Message> {
        let Some(o) = self.export.take() else { return Task::none() };
        let path = of_kind(p, o.format.extension());
        self.capture_states();
        let set = self.set.real();
        let pool = self.pool.clone();
        self.status = "Exporting…".into();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let (a, _) = crate::export::render(&set, &pool, &o);
                    let bytes = crate::export::encode(&a, &o)?;
                    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                    Ok((path, crate::export::too_loud(&a, &o)))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            Message::Bounced,
        )
    }

    fn open_into_song(&mut self, p: PathBuf) -> Task<Message> {
        if self.home {
            let _ = self.act(Message::New);
            self.status.clear();
        }
        self.update(Message::FileDropped(p))
    }

    fn open_song(&mut self, p: PathBuf) -> Task<Message> {
        self.home = false;
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) => {
                self.status = format!("Couldn't open {}: {e}", file_name(&p));
                return Task::none();
            }
        };
        // A version from beside a song opens as the song it belongs to, gone back to then.
        if let Some(of) = version_owner(&p) {
            let song = std::fs::read_to_string(&of).ok().filter(|t| Set::from_json(t).is_ok());
            if let (Some(song), Ok(then)) = (song, Set::from_json(&text)) {
                let task = self.update(Message::Opened(Some((of, song))));
                let was = self.set.sounds.clone();
                self.edit(|s| *s = then);
                self.after_history();
                return Task::batch([task, self.sounds_since(&was)]);
            }
            return self.update(Message::Opened(Some((of, text))));
        }
        // A damaged song opens as it was at the last save that can be read.
        if Set::from_json(&text).is_err_and(|e| !e.contains("newer than")) {
            let good = crate::model::salvage(&text).map(|(s, at)| (s.to_json(), at)).or_else(|| {
                versions(&p).into_iter().find_map(|(v, at)| {
                    std::fs::read_to_string(v).ok().filter(|t| Set::from_json(t).is_ok()).map(|t| (t, at))
                })
            });
            if let Some((t, at)) = good {
                let task = self.update(Message::Opened(Some((p, t))));
                let ago = panel::ago(now_secs().saturating_sub(at));
                self.status = format!("The file was damaged, so this is the last good save ({ago}). Save to keep it");
                self.dirty = true;
                return task;
            }
        }
        self.update(Message::Opened(Some((p, text))))
    }

    fn export_for_place(&mut self, i: usize) {
        if let Some(o) = crate::export::FOR.get(i).map(|f| f.options()) {
            self.export = Some(crate::export::Options { range: self.export.unwrap_or_default().range, ..o });
        }
    }

    fn undo_to(&mut self, n: usize) {
        for _ in 0..n {
            let _ = self.update(Message::Undo);
        }
    }

    fn redo_to(&mut self, n: usize) {
        for _ in 0..n {
            let _ = self.update(Message::Redo);
        }
    }

    fn start_from_template(&mut self, name: String) -> Task<Message> {
        self.home = false;
        self.steps = None;
        let s = template(&name);
        let unsaved = self.dirty;
        self.swap_song(s, None);
        // Undo leads back to unsaved work, but not to a demo nobody touched.
        if !unsaved {
            self.history = History::default();
        }
        self.dirty = false;
        self.shown.clear();
        self.pool.sounds.clear();
        self.after_history();
        let _ = self.update(Message::SetView(View::Arrange));
        self.open = None;
        self.playhead = 0.0;
        self.track = self.set.tracks.first().map(|t| t.id);
        if name == "first" {
            self.steps = Some(guide::Steps::new(&self.set));
            if let Some(c) = self.set.tracks[0].clips.first().map(|c| c.id) {
                return self.update(Message::OpenClip(c));
            }
        }
        if name == "beat"
            && let Some(c) = self.set.tracks[0].clips.first().map(|c| c.id)
        {
            self.ready = Some((c, None));
            let task = self.update(Message::OpenClip(c));
            self.status = "Press Play to hear it, or Another one for a different beat".into();
            return task;
        }
        if name == "demo" {
            let _ = self.update(Message::ZoomAll);
            self.status = "Press Play. The parts of the song are named along the top".into();
        }
        if name == "live" {
            // The code's what it was chosen for: in sight, and ready to be heard.
            (self.tab, self.panel) = (Tab::Script, true);
            let task = self.update(Message::ScriptRun);
            self.status = "Press Play to hear this code. Change it, and press Run to hear what you changed".into();
            return task;
        }

        Task::none()
    }

    fn restore_autosave(&mut self) -> Task<Message> {
        self.home = false;
        let Some((p, _, _)) = self.lost() else { return Task::none() };
        if let Ok(t) = std::fs::read_to_string(&p)
            && let Ok(s) = Set::from_json(&t)
        {
            self.swap_song(s, None);
            // It's this one that's backed up now, and any other that's the one before.
            if p == backup_before() {
                let aside = p.with_extension("aside");
                let _ = std::fs::rename(&p, &aside);
                let _ = std::fs::rename(backup_of_new(), &p);
                let _ = std::fs::rename(&aside, backup_of_new());
            }
            self.kept = true;
            self.dirty = true;
            self.after_history();
            self.status = "Here it is, as it was. Press Save to keep it".into();
            self.bring_back_takes();
            return self.load_sounds();
        }
        self.home = true;
        self.status = "Couldn't open it: the backup is damaged".into();

        Task::none()
    }

    fn open_export(&mut self) {
        // What most people want first is a file to send to someone.
        self.export = Some(self.export.unwrap_or(crate::export::FOR[0].options()));
        self.export_more = false;
    }

    fn set_export_format(&mut self, n: String) {
        if let Some(o) = &mut self.export
            && let Some(f) = crate::export::Format::ALL.into_iter().find(|f| f.name() == n)
        {
            o.format = f;
        }
    }

    fn set_export_range(&mut self, looped: bool) {
        if let Some(o) = &mut self.export {
            o.range = if looped { crate::export::Range::Loop } else { crate::export::Range::Song };
        }
    }

    fn set_export_loudness(&mut self, n: String) {
        if let Some(o) = &mut self.export {
            o.lufs = n.split_whitespace().next().and_then(|x| x.parse().ok());
        }
    }

    fn set_export_rate(&mut self, r: u32) {
        if let Some(o) = &mut self.export {
            o.rate = r;
        }
    }

    fn set_export_dither(&mut self) {
        if let Some(o) = &mut self.export {
            o.dither = !o.dither;
        }
    }

    fn start_export(&mut self) -> Task<Message> {
        let Some(o) = &self.export else { return Task::none() };
        let (kind, ext) = (o.format.name(), o.format.extension());
        let name = format!("{}.{ext}", file_safe(&self.set.name));
        Task::perform(
            async move {
                let f = rfd::AsyncFileDialog::new().set_file_name(name).add_filter(kind, &[ext]).save_file();
                f.await.map(|f| f.path().to_path_buf())
            },
            Message::ExportTo,
        )
    }

    fn show_song_file(&mut self) {
        match self.path.clone() {
            None => self.status = "This song hasn't been saved yet. Save asks you where to put it".into(),
            Some(p) => {
                self.status = match show_file(&p) {
                    Ok(()) => format!("It's {}", p.display()),
                    Err(e) => format!("Couldn't open its folder: {e}"),
                }
            }
        }
    }

    /// The song as it was at one of its saves, which is a step like any other.
    fn back_to_version(&mut self, i: usize) -> Task<Message> {
        let Some(mut s) = self.versions.song(i) else {
            self.status = "That version can't be read".into();
            return Task::none();
        };
        // Nothing that's made from here on has a number that's been used.
        s.next_id = s.next_id.max(self.set.next_id);
        self.end_loop();
        self.capture_states();
        let was = self.set.sounds.clone();
        self.edit(|x| *x = s);
        self.after_history();
        self.status = format!(
            "This is how it was then. Undo ({}) brings back what you had, and Save keeps this",
            tips::keys("Cmd+Z")
        );
        self.sounds_since(&was)
    }

    fn compress_history(&mut self, keep: usize) {
        self.step_done();
        self.compressing = false;
        if self.versions.list().len() > 1 && self.versions.compress().is_none() {
            self.status = "Its versions can't all be read, so its history was left as it is".into();
            return;
        }
        self.history.compress(keep);
        (self.dirty, self.earlier, self.said_big) = (true, 1, 0);
        self.status = "The history's compressed. Save to make the file smaller".into();
    }

    fn save_bare(&mut self) -> Task<Message> {
        let name = format!("{} copy.prismo", file_safe(&self.set.name));
        Task::perform(
            async move {
                let f = rfd::AsyncFileDialog::new().set_file_name(name).add_filter("Prismo project", &["prismo"]);
                f.save_file().await.map(|f| f.path().to_path_buf())
            },
            Message::SavedBare,
        )
    }

    /// A copy to send to somebody, with nothing of what came before. This one's still the one that's open.
    fn write_bare(&mut self, p: PathBuf) {
        let whole = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        if self.path.as_ref().is_some_and(|own| whole(own) == whole(&p)) {
            self.status =
                "That's this song's own file, and it would lose its history. Give the copy another name".into();
            return;
        }
        self.capture_states();
        match write_whole(&p, &self.song_for(&p).to_json()) {
            Ok(()) => self.made_file("Saved a copy without its history", p),
            Err(e) => self.status = format!("Couldn't save it: {e}"),
        }
    }

    fn undo_step(&mut self) -> Task<Message> {
        self.step_done();
        let what = with(self.history.names().next(), self.history.done_to().next());
        self.status = match what.as_deref() {
            None => "Nothing to undo".into(),
            Some("") => format!("Undone. Redo ({}) does it again", tips::keys("Shift+Cmd+Z")),
            Some(w) => format!("Undone: {w}. Redo ({}) does it again", tips::keys("Shift+Cmd+Z")),
        };
        self.capture_all_compared();
        if let Some(s) = self.history.undo(&self.to_keep(self.set.clone())) {
            let seen = self.notes_seen();
            let code = self.clip_script();
            let was = std::mem::replace(&mut self.set, s).sounds;
            self.loop_was();
            self.dirty = true;
            self.after_history();
            self.clip_code_follows(code);
            self.follow_notes(seen);
            if self.history.undid_to(&mut self.path, &mut self.versions) {
                return self.back_in_song();
            }
            return self.sounds_since(&was);
        }
        if what.is_some() {
            self.status = "What came before that can't be read from the file, so it stops here".into();
        }

        Task::none()
    }

    fn redo_step(&mut self) -> Task<Message> {
        self.step_done();
        let what = with(self.history.redo_names().next(), self.history.redo_to().next());
        self.status = match what.as_deref() {
            None => "Nothing to redo".into(),
            Some("") => "Done again".into(),
            Some(w) => format!("Done again: {w}"),
        };
        self.capture_all_compared();
        if let Some(s) = self.history.redo(&self.to_keep(self.set.clone())) {
            let seen = self.notes_seen();
            let code = self.clip_script();
            let was = std::mem::replace(&mut self.set, s).sounds;
            self.loop_was();
            self.dirty = true;
            self.after_history();
            self.clip_code_follows(code);
            self.follow_notes(seen);
            if self.history.redid_to(&mut self.path, &mut self.versions) {
                return self.back_in_song();
            }
            return self.sounds_since(&was);
        }
        if what.is_some() {
            self.status = "What came before that can't be read from the file, so it stops here".into();
        }

        Task::none()
    }

    fn new_song(&mut self) {
        // There's nothing to bring back if the last had nothing in it.
        let had = self.set != Set::default();
        self.swap_song(Set::default(), None);
        self.home = false;
        self.status = if had {
            format!("A new song. Undo ({}) brings the last one back", tips::keys("Cmd+Z"))
        } else {
            "A new song. Choose what to start with".into()
        };
        self.dirty = false;
        self.shown.clear();
        self.after_history();
    }

    fn open_dialog(&mut self) -> Task<Message> {
        Task::perform(
            async {
                let all = ["prismo", "json", "wish", "als", "dawproject"];
                let f = rfd::AsyncFileDialog::new().add_filter("Projects and scripts", &all).pick_file().await?;
                Some(f.path().to_path_buf())
            },
            |p| p.map_or(Message::Opened(None), Message::OpenPath),
        )
    }

    fn save_as(&mut self) -> Task<Message> {
        let name = format!("{}.prismo", file_safe(&self.set.name));
        Task::perform(
            async move {
                rfd::AsyncFileDialog::new()
                    .set_file_name(name)
                    .add_filter("Prismo project", &["prismo"])
                    .save_file()
                    .await
                    .map(|f| f.path().to_path_buf())
            },
            Message::Saved,
        )
    }

    fn bounce_wav(&mut self) -> Task<Message> {
        self.capture_states();
        let set = self.set.real();
        let pool = self.pool.clone();
        let name = format!("{}.wav", file_safe(&self.set.name));
        Task::perform(
            async move {
                let f = rfd::AsyncFileDialog::new().set_file_name(name).add_filter("WAV", &["wav"]).save_file().await;
                let Some(f) = f else { return Err(String::new()) };
                let path = f.path().to_path_buf();
                tokio::task::spawn_blocking(move || {
                    let mut a = audio::bounce(&set, &pool, 48000.0, crate::export::RINGS);
                    crate::export::end(&mut [&mut a], 48000.0, crate::export::RINGS);
                    pool::write_wav(&path, &a, 48000)?;
                    Ok((path, false))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            Message::Bounced,
        )
    }

    fn say_exported(&mut self, path: PathBuf, too_loud: bool) {
        self.made_file("Exported", path);
        if too_loud && let Some(made) = &mut self.made {
            made.0 += ". It's too loud, and may crackle: turn Master down, and export it again";
            self.status = made.0.clone();
        }
    }

    /// `lowered`: by how many dB they all were, if one would have been too loud.
    fn say_stems_exported(&mut self, dir: PathBuf, count: usize, lowered: Option<f32>) {
        let what = if count == 1 { "Exported a track".into() } else { format!("Exported {count} tracks") };
        self.made_file(&what, dir);
        let mut notes = String::new();
        if let Some(by) = lowered {
            notes += &format!(". One was too loud, so they're all {by:.1} dB quieter, and still fit together");
        }
        if self.set.master.devices.iter().any(|d| d.on) {
            notes += ". They're without the effects on Master";
        }
        if self.set.tracks.iter().any(|t| t.mute && !t.clips.is_empty()) {
            notes += ". Muted tracks were left out";
        }
        if let Some(made) = &mut self.made {
            made.0 += &notes;
            self.status = made.0.clone();
        }
    }

    fn show_made_file(&mut self) {
        if let Some((_, p)) = &self.made
            && let Err(e) = show_file(p)
        {
            self.status = format!("Couldn't open its folder: {e}");
        }
    }

    fn export_stems(&mut self) -> Task<Message> {
        let plays = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        if self.set.tracks.iter().filter(plays).all(|t| t.mute) {
            self.status = "There's nothing to export: every track is muted".into();
            return Task::none();
        }
        Task::perform(
            async move { rfd::AsyncFileDialog::new().pick_folder().await.map(|d| d.path().to_path_buf()) },
            Message::StemsTo,
        )
    }

    fn export_project(&mut self) -> Task<Message> {
        self.capture_states();
        let set = self.set.real();
        let base = self.path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
        let name = format!("{}.dawproject", file_safe(&self.set.name));
        Task::perform(
            async move {
                let f = rfd::AsyncFileDialog::new()
                    .set_file_name(name)
                    .add_filter("DAWproject", &["dawproject"])
                    .save_file()
                    .await
                    .ok_or_else(String::new)?;
                let bytes = crate::dawproject::export(&set, base.as_deref())?;
                std::fs::write(f.path(), bytes).map_err(|e| e.to_string())?;
                Ok(f.path().to_path_buf())
            },
            Message::ExportedProject,
        )
    }

    fn import_project(&mut self) -> Task<Message> {
        Task::perform(
            async {
                let f = rfd::AsyncFileDialog::new()
                    .add_filter("Ableton Live set or DAWproject", &["als", "dawproject"])
                    .pick_file()
                    .await?;
                Some(bring_in(f.path()))
            },
            Message::ImportedProject,
        )
    }

    /// `left`: what of the other DAW's project couldn't be brought over.
    fn use_imported(&mut self, mut song: Set, left: &[String]) -> Task<Message> {
        crate::mend::mend(&mut song);
        edit::tidy(&mut song);
        self.home = false;
        self.came = crate::als::left_words(left);
        self.swap_song(song, None);
        self.dirty = true;
        self.shown.clear();
        self.pool.sounds.clear();
        self.pool.variants.clear();
        self.after_history();
        self.show_start();
        self.status = "Opened. Save keeps it as a Prismo project; the original stays as it was".into();
        self.load_sounds()
    }

    fn find_other_song(&mut self) -> Task<Message> {
        // Where the songs are, if this is one of them.
        let dir = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        Task::perform(
            async move {
                let all = ["prismo", "json", "als", "dawproject"];
                let mut f = rfd::AsyncFileDialog::new().add_filter("Songs", &all);
                if let Some(d) = dir {
                    f = f.set_directory(d);
                }
                Some(f.pick_file().await?.path().to_path_buf())
            },
            |p| p.map_or(Message::BringRead(None), Message::BringFrom),
        )
    }

    fn read_other_song(&mut self, p: PathBuf) -> Task<Message> {
        self.status = format!("Reading {}…", file_name(&p));
        Task::perform(
            async move {
                let read = move || {
                    let (song, left) = if foreign(&p) {
                        bring_in(&p)?
                    } else {
                        (Set::from_json(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?)?, vec![])
                    };
                    Ok(crate::bring::Other::new(song, &p, &left))
                };
                Some(Box::new(tokio::task::spawn_blocking(read).await.unwrap_or_else(|e| Err(e.to_string()))))
            },
            Message::BringRead,
        )
    }

    fn show_other_song(&mut self, read: Result<crate::bring::Other, String>) {
        self.status = match read {
            Err(e) => format!("Couldn't read it: {e}"),
            Ok(other) if other.tracks().next().is_none() => format!("There are no tracks in {}", other.name),
            Ok(other) => {
                self.home = false;
                let say = format!("Choose what to bring in from {}", other.name);
                self.bringing = Some(Box::new(other));
                say
            }
        };
    }

    fn bring_in_tracks(&mut self) -> Task<Message> {
        let Some(other) = self.bringing.take_if(|o| !o.picked.is_empty()) else { return Task::none() };
        let home = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let mut got = crate::bring::Brought::default();
        self.edit(|s| {
            got = crate::bring::bring(s, &other, home.as_deref());
            // In a song with nothing else in it, all there is goes round.
            if got.speed && s.looping {
                let bar = time::bar_of(s, 0.0).2;
                let end = s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start + c.length).fold(0.0, f64::max);
                if end > 0.0 {
                    (s.loop_start, s.loop_end) = (0.0, (end / bar - 1e-6).ceil() * bar);
                }
            }
        });
        // A number that was used before Undo isn't that sound any more.
        got.sounds.iter().for_each(|id| drop(self.pool.sounds.remove(id)));
        self.after_history();
        self.track = got.tracks.first().copied().or(self.track);
        let name = |id: &u64| self.set.track(*id).map(|t| t.name.clone());
        let shared = |id: &&u64| self.set.track(**id).is_some_and(|t| t.kind == Kind::Return);
        let (with, tracks): (Vec<&u64>, Vec<&u64>) = got.tracks.iter().partition(shared);
        let names: Vec<String> = tracks.into_iter().filter_map(name).collect();
        let what = match &names[..] {
            [one] => format!("{one} is in, from {}", other.name),
            [a, b] => format!("{a} and {b} are in, from {}", other.name),
            all => format!("{} tracks are in, from {}", all.len(), other.name),
        };
        let with: Vec<String> = with.into_iter().filter_map(name).collect();
        let with = if with.is_empty() { String::new() } else { format!(", with {}", with.join(" and ")) };
        self.status = format!("{what}{with}. Undo ({}) takes out what came", tips::keys("Cmd+Z"));
        self.load_sounds()
    }

    fn export_midi(&mut self) -> Task<Message> {
        let bytes = crate::midi::export(&self.set);
        let name = format!("{}.mid", file_safe(&self.set.name));
        Task::perform(
            async move {
                let f = rfd::AsyncFileDialog::new().set_file_name(name).add_filter("MIDI", &["mid"]).save_file().await;
                match f {
                    Some(f) => std::fs::write(f.path(), bytes)
                        .map(|_| (f.path().to_path_buf(), false))
                        .map_err(|e| e.to_string()),
                    None => Err(String::new()),
                }
            },
            Message::Bounced,
        )
    }

    fn import_midi(&mut self) -> Task<Message> {
        Task::perform(
            async {
                let f = rfd::AsyncFileDialog::new().add_filter("MIDI", &["mid", "midi"]).pick_file().await?;
                std::fs::read(f.path()).ok()
            },
            Message::MidiFile,
        )
    }

    fn keep_loaded_sounds(&mut self, list: Vec<(u64, Result<Arc<Audio>, String>)>) -> Task<Message> {
        for (id, a) in list {
            if let Ok(a) = a {
                self.pool.sounds.insert(id, a);
            }
        }
        self.send_pool();
        Task::batch([self.make_variants(), self.see_whats_lost()])
    }

    fn look_for_lost(&mut self) -> Task<Message> {
        let want = self.lost.clone();
        Task::perform(
            async move {
                let dir = rfd::AsyncFileDialog::new().pick_folder().await?.path().to_path_buf();
                tokio::task::spawn_blocking(move || crate::lost::look(&dir, &want).into_iter().collect()).await.ok()
            },
            |found| found.map_or(Message::CloseMenu, |f| Message::LostFound(f, true)),
        )
    }

    fn collect_and_save(&mut self) {
        let Some(path) = self.path.clone() else {
            self.status = "Save the project first, then collect".into();
            return;
        };
        let dir = path.parent().map(|p| p.join("Samples")).unwrap_or_else(|| PathBuf::from("Samples"));
        let _ = std::fs::create_dir_all(&dir);
        let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let (mut moved, mut left) = (0, 0);
        let sounds = self.set.sounds.clone();
        let mut new_paths = vec![];
        for s in &sounds {
            let src = resolve(&base, &s.path);
            // One that can't be read stays where it's said to be: it may turn up.
            match crate::lost::bring(&src, &dir) {
                Ok((to, copied)) => {
                    moved += copied as usize;
                    let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    new_paths.push((s.id, format!("Samples/{name}")));
                }
                Err(_) => left += 1,
            }
        }
        let mut keys = vec![];
        for t in &self.set.tracks {
            for (i, src) in t.instrument.files().into_iter().map(PathBuf::from).enumerate() {
                if src.parent() == Some(dir.as_path()) || src.starts_with(&dir) && crate::fonts::is_font(&src) {
                    continue;
                }
                if crate::fonts::is_font(&src) {
                    match crate::fonts::bring(&src, &dir) {
                        Ok((to, copied)) => {
                            moved += copied;
                            keys.push((t.id, i, to.to_string_lossy().into_owned()));
                        }
                        Err(_) => left += 1,
                    }
                    continue;
                }
                let stem = src.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let dst = crate::mine::free_path(&dir, &stem);
                if std::fs::copy(&src, &dst).is_ok() {
                    moved += 1;
                    keys.push((t.id, i, dst.to_string_lossy().into_owned()));
                }
            }
        }
        let mut rooms = vec![];
        for d in self.set.all_tracks().flat_map(|t| &t.devices) {
            for (i, src) in d.rooms().enumerate() {
                match crate::lost::bring(Path::new(src), &dir) {
                    Ok((to, copied)) => {
                        moved += copied as usize;
                        rooms.push((d.id, i, to.to_string_lossy().into_owned()));
                    }
                    Err(_) => left += 1,
                }
            }
        }
        self.edit(|x| {
            for (id, i, p) in rooms {
                if let Some(r) = x.device_mut(id).and_then(|d| d.rooms_mut().nth(i)) {
                    *r = p;
                }
            }
            for (id, i, p) in keys {
                if let Some(f) = x.track_mut(id).and_then(|t| t.instrument.files_mut().into_iter().nth(i)) {
                    *f = p;
                }
            }
            for (id, p) in new_paths {
                if let Some(s) = x.sounds.iter_mut().find(|s| s.id == id) {
                    s.path = p;
                }
            }
        });
        self.write(path);
        self.status = match left {
            0 => format!("Saved, with {moved} sounds copied into Samples beside it"),
            n => format!("Saved, but {n} of its sounds couldn't be found to copy"),
        };
    }

    fn write_autosave(&mut self) {
        // Never over the one that's about to be brought back.
        if self.dirty && !matches!(self.leaving.as_deref(), Some(Message::RestoreAutosave)) {
            self.capture_states();
            let p = self.backup();
            let _busy = BACKING_UP.lock().unwrap_or_else(|e| e.into_inner());
            if write_whole(&p, &self.to_keep(self.set.clone()).to_json()).is_ok() {
                self.last_save = Instant::now();
                self.backed = Some(self.set.clone());
            }
        }
    }
}
