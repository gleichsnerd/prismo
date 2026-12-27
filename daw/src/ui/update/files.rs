// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Songs on disk: opening, saving, exporting, and undoing.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn files_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ExportFor(i) => {
                if let Some(o) = crate::export::FOR.get(i).map(|f| f.options()) {
                    self.export = Some(crate::export::Options { range: self.export.unwrap_or_default().range, ..o });
                }
            }
            Message::ExportMore => self.export_more = !self.export_more,
            Message::UndoTo(n) => {
                for _ in 0..n {
                    let _ = self.update(Message::Undo);
                }
            }
            Message::RedoTo(n) => {
                for _ in 0..n {
                    let _ = self.update(Message::Redo);
                }
            }
            Message::OpenPath(p) if has_ext(&p, "wish") => return self.update(Message::WishFile(p)),
            // a sound, a film or some notes: they go in the song that's open, or in one of their own
            Message::OpenPath(p) if for_a_song(&p) => {
                if self.home {
                    let _ = self.act(Message::New);
                    self.status.clear();
                }
                return self.update(Message::FileDropped(p));
            }
            Message::OpenPath(p) if foreign(&p) => {
                self.status = "Opening…".into();
                return Task::perform(async move { Some(bring_in(&p)) }, Message::ImportedProject);
            }
            Message::OpenPath(p) => {
                self.home = false;
                let text = match std::fs::read_to_string(&p) {
                    Ok(t) => t,
                    Err(e) => {
                        self.status = format!("Couldn't open {}: {e}", file_name(&p));
                        return Task::none();
                    }
                };
                // a saved version opens as the set it belongs to
                if let Some(of) = version_owner(&p) {
                    return self.update(Message::Opened(Some((of, text))));
                }
                // a damaged song opens as it was at the last save that can be read
                if Set::from_json(&text).is_err_and(|e| !e.contains("newer than")) {
                    let good = versions(&p).into_iter().find_map(|(v, at)| {
                        std::fs::read_to_string(v).ok().filter(|t| Set::from_json(t).is_ok()).map(|t| (t, at))
                    });
                    if let Some((t, at)) = good {
                        let task = self.update(Message::Opened(Some((p, t))));
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
                        let ago = panel::ago(now.map(|d| d.as_secs()).unwrap_or(at).saturating_sub(at));
                        self.status =
                            format!("The file was damaged, so this is the last good save ({ago}). Save to keep it");
                        self.dirty = true;
                        return task;
                    }
                }
                return self.update(Message::Opened(Some((p, text))));
            }
            Message::Template(name) => {
                self.home = false;
                self.steps = None;
                let s = template(&name);
                let unsaved = self.dirty;
                self.swap_song(s, None);
                // undo leads back to unsaved work, but not to a demo nobody touched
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
                    // the code's what it was chosen for: in sight, and ready to be heard
                    (self.tab, self.panel) = (Tab::Script, true);
                    let task = self.update(Message::ScriptRun);
                    self.status =
                        "Press Play to hear this code. Change it, and press Run to hear what you changed".into();
                    return task;
                }
            }
            Message::RestoreAutosave => {
                self.home = false;
                let Some((p, _, _)) = self.lost() else { return Task::none() };
                if let Ok(t) = std::fs::read_to_string(&p)
                    && let Ok(s) = Set::from_json(&t)
                {
                    self.swap_song(s, None);
                    // it's this one that's backed up now, and any other that's the one before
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
                    return self.load_sounds();
                }
                self.home = true;
                self.status = "Couldn't open it: the backup is damaged".into();
            }
            Message::ExportOpen => {
                // what most people want first is a file to send to someone
                self.export = Some(self.export.unwrap_or(crate::export::FOR[0].options()));
                self.export_more = false;
            }
            Message::ExportClose => self.export = None,
            Message::ExportFormat(n) => {
                if let Some(o) = &mut self.export
                    && let Some(f) = crate::export::Format::ALL.into_iter().find(|f| f.name() == n)
                {
                    o.format = f;
                }
            }
            Message::ExportRange(looped) => {
                if let Some(o) = &mut self.export {
                    o.range = if looped { crate::export::Range::Loop } else { crate::export::Range::Song };
                }
            }
            Message::ExportLufs(n) => {
                if let Some(o) = &mut self.export {
                    o.lufs = n.split_whitespace().next().and_then(|x| x.parse().ok());
                }
            }
            Message::ExportRate(r) => {
                if let Some(o) = &mut self.export {
                    o.rate = r;
                }
            }
            Message::ExportDither => {
                if let Some(o) = &mut self.export {
                    o.dither = !o.dither;
                }
            }
            Message::ExportGo => {
                let Some(o) = &self.export else { return Task::none() };
                let (kind, ext) = (o.format.name(), o.format.extension());
                let name = format!("{}.{ext}", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new().set_file_name(name).add_filter(kind, &[ext]).save_file();
                        f.await.map(|f| f.path().to_path_buf())
                    },
                    Message::ExportTo,
                );
            }
            // (no file was chosen: it's all still there to choose again)
            Message::ExportTo(None) => {}
            Message::ExportTo(Some(p)) => {
                let Some(o) = self.export.take() else { return Task::none() };
                let path = of_kind(p, o.format.extension());
                self.capture_states();
                let set = self.set.clone();
                let pool = self.pool.clone();
                self.status = "Exporting…".into();
                return Task::perform(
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
                );
            }
            Message::ShowSong => match self.path.clone() {
                None => self.status = "This song hasn't been saved yet. Save asks you where to put it".into(),
                Some(p) => {
                    self.status = match show_file(&p) {
                        Ok(()) => format!("It's {}", p.display()),
                        Err(e) => format!("Couldn't open its folder: {e}"),
                    }
                }
            },
            Message::Undo => {
                self.step_done();
                let what = with(self.history.names().next(), self.history.done_to().next());
                self.status = match what.as_deref() {
                    None => "Nothing to undo".into(),
                    Some("") => format!("Undone. Redo ({}) does it again", tips::keys("Shift+Cmd+Z")),
                    Some(w) => format!("Undone: {w}. Redo ({}) does it again", tips::keys("Shift+Cmd+Z")),
                };
                if let Some(s) = self.history.undo(&self.to_keep(self.set.clone())) {
                    let seen = self.notes_seen();
                    self.set = s;
                    self.dirty = true;
                    self.after_history();
                    self.follow_notes(seen);
                    if self.history.undid_to(&mut self.path) {
                        return self.back_in_song();
                    }
                }
            }
            Message::Redo => {
                self.step_done();
                let what = with(self.history.redo_names().next(), self.history.redo_to().next());
                self.status = match what.as_deref() {
                    None => "Nothing to redo".into(),
                    Some("") => "Done again".into(),
                    Some(w) => format!("Done again: {w}"),
                };
                if let Some(s) = self.history.redo(&self.to_keep(self.set.clone())) {
                    let seen = self.notes_seen();
                    self.set = s;
                    self.dirty = true;
                    self.after_history();
                    self.follow_notes(seen);
                    if self.history.redid_to(&mut self.path) {
                        return self.back_in_song();
                    }
                }
            }
            Message::New => {
                // (there's nothing to bring back if the last had nothing in it)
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
            Message::Open => {
                return Task::perform(
                    async {
                        let all = ["prismo", "json", "wish", "als", "dawproject"];
                        let f =
                            rfd::AsyncFileDialog::new().add_filter("Projects and scripts", &all).pick_file().await?;
                        Some(f.path().to_path_buf())
                    },
                    |p| p.map_or(Message::Opened(None), Message::OpenPath),
                );
            }
            Message::Opened(Some((path, text))) => match Set::from_json(&text) {
                Ok(s) => {
                    remember(&path);
                    let had = self.dirty;
                    let when = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
                    let backup = backup_of(&path);
                    self.newer = (when(&backup) > when(&path)).then_some(backup);
                    self.home = false;
                    self.swap_song(s, Some(path));
                    self.dirty = false;
                    self.shown.clear();
                    self.pool.sounds.clear();
                    self.pool.variants.clear();
                    self.after_history();
                    self.show_start();
                    self.status = if had {
                        format!("Opened. Undo ({}) brings back what you had", tips::keys("Cmd+Z"))
                    } else {
                        "Opened".into()
                    };
                    return self.load_sounds();
                }
                Err(e) => self.status = format!("Couldn't open it: {e}"),
            },
            Message::Opened(None) => {}
            Message::Save => match self.path.clone() {
                Some(p) => self.write(p),
                None => return self.update(Message::SaveAs),
            },
            Message::SaveAs => {
                let name = format!("{}.prismo", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("Prismo project", &["prismo"])
                            .save_file()
                            .await
                            .map(|f| f.path().to_path_buf())
                    },
                    Message::Saved,
                );
            }
            Message::Saved(Some(p)) => {
                self.write(project_path(p));
                return self.close_if_saved();
            }
            // (no file was chosen: whatever it was for is off)
            Message::Saved(None) => (self.closing, self.leaving) = (None, None),
            Message::Bounce => {
                return self.update(Message::ExportOpen);
            }
            Message::BounceWav => {
                self.capture_states();
                let set = self.set.clone();
                let pool = self.pool.clone();
                let name = format!("{}.wav", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("WAV", &["wav"])
                            .save_file()
                            .await;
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
                );
            }
            Message::Bounced(Ok((p, loud))) => {
                self.made_file("Exported", p);
                if loud && let Some(m) = &mut self.made {
                    m.0 += ". It's too loud, and may crackle: turn Master down, and export it again";
                    self.status = m.0.clone();
                }
            }
            Message::ShowMade => {
                if let Some((_, p)) = &self.made
                    && let Err(e) = show_file(p)
                {
                    self.status = format!("Couldn't open its folder: {e}");
                }
            }
            Message::Bounced(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't export it: {e}");
                }
            }
            Message::ExportStems => {
                let plays = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
                if self.set.tracks.iter().filter(plays).all(|t| t.mute) {
                    self.status = "There's nothing to export: every track is muted".into();
                    return Task::none();
                }
                return Task::perform(
                    async move { rfd::AsyncFileDialog::new().pick_folder().await.map(|d| d.path().to_path_buf()) },
                    Message::StemsTo,
                );
            }
            Message::StemsTo(None) => {}
            Message::StemsTo(Some(dir)) => {
                self.export = None;
                self.capture_states();
                let set = self.set.clone();
                let pool = self.pool.clone();
                self.status = "Exporting each track…".into();
                return Task::perform(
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
                );
            }
            Message::StemsDone(Ok((dir, n, down))) => {
                let what = if n == 1 { "Exported a track".into() } else { format!("Exported {n} tracks") };
                self.made_file(&what, dir);
                let mut more = String::new();
                if let Some(by) = down {
                    more += &format!(". One was too loud, so they're all {by:.1} dB quieter, and still fit together");
                }
                if self.set.master.devices.iter().any(|d| d.on) {
                    more += ". They're without the effects on Master";
                }
                if self.set.tracks.iter().any(|t| t.mute && !t.clips.is_empty()) {
                    more += ". Muted tracks were left out";
                }
                if let Some(m) = &mut self.made {
                    m.0 += &more;
                    self.status = m.0.clone();
                }
            }
            Message::StemsDone(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't export the tracks: {e}");
                }
            }
            Message::ExportProject => {
                self.capture_states();
                let set = self.set.clone();
                let base = self.path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
                let name = format!("{}.dawproject", file_safe(&self.set.name));
                return Task::perform(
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
                );
            }
            Message::ExportedProject(Ok(p)) => self.made_file("Saved a copy", p),
            Message::ExportedProject(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't save it: {e}");
                }
            }
            Message::ImportProject => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new()
                            .add_filter("Ableton Live set or DAWproject", &["als", "dawproject"])
                            .pick_file()
                            .await?;
                        Some(bring_in(f.path()))
                    },
                    Message::ImportedProject,
                );
            }
            Message::CameRead => self.came = None,
            Message::ImportedProject(Some(Ok((mut s, left)))) => {
                edit::tidy(&mut s);
                self.home = false;
                self.came = crate::als::left_words(&left);
                self.swap_song(s, None);
                self.dirty = true;
                self.shown.clear();
                self.pool.sounds.clear();
                self.pool.variants.clear();
                self.after_history();
                self.show_start();
                self.status = "Opened. Save keeps it as a Prismo project; the original stays as it was".into();
                return self.load_sounds();
            }
            Message::ImportedProject(Some(Err(e))) => self.status = format!("Couldn't open it: {e}"),
            Message::ImportedProject(None) => {}
            Message::ExportMidi => {
                let bytes = crate::midi::export(&self.set);
                let name = format!("{}.mid", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("MIDI", &["mid"])
                            .save_file()
                            .await;
                        match f {
                            Some(f) => std::fs::write(f.path(), bytes)
                                .map(|_| (f.path().to_path_buf(), false))
                                .map_err(|e| e.to_string()),
                            None => Err(String::new()),
                        }
                    },
                    Message::Bounced,
                );
            }
            Message::ImportMidi => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new().add_filter("MIDI", &["mid", "midi"]).pick_file().await?;
                        std::fs::read(f.path()).ok()
                    },
                    Message::MidiFile,
                );
            }
            Message::MidiFile(Some(bytes)) => match crate::midi::import(&bytes) {
                Ok(imp) => {
                    let at = self.playhead;
                    let mut made = vec![];
                    let bare = self.set.tracks.iter().all(|t| t.clips.is_empty());
                    self.edit(|s| {
                        made = crate::midi::add_to(s, &imp, at);
                        // (all there is goes round, and not some silence after it, or only its start)
                        let bar = time::bar_of(s, 0.0).2;
                        let end =
                            s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start + c.length).fold(0.0, f64::max);
                        if bare && s.looping && end > 0.0 {
                            (s.loop_start, s.loop_end) = (0.0, (end / bar - 1e-6).ceil() * bar);
                        }
                    });
                    self.after_history();
                    self.track = made.first().copied().or(self.track);
                    self.status = match made.len() {
                        0 => "There are no notes in that file".into(),
                        1 => "Its notes are on a track of their own. Press Play to hear them, or pick another sound for it".into(),
                        n => format!("Its notes are on {n} tracks. Press Play to hear them, or pick other sounds for them"),
                    };
                }
                Err(e) => self.status = format!("Couldn't read it: {e}"),
            },
            Message::MidiFile(None) => {}
            Message::SoundsLoaded(list) => {
                for (id, a) in list {
                    if let Ok(a) = a {
                        self.pool.sounds.insert(id, a);
                    }
                }
                self.send_pool();
                return Task::batch([self.make_variants(), self.see_whats_lost()]);
            }
            Message::FindLost => {
                let want = self.lost.clone();
                return Task::perform(
                    async move {
                        let dir = rfd::AsyncFileDialog::new().pick_folder().await?.path().to_path_buf();
                        tokio::task::spawn_blocking(move || crate::lost::look(&dir, &want).into_iter().collect())
                            .await
                            .ok()
                    },
                    |found| found.map_or(Message::CloseMenu, |f| Message::LostFound(f, true)),
                );
            }
            Message::LostFound(found, asked) => return self.found_lost(found, asked),
            Message::LostLater => self.lost_shown = false,
            Message::Collect => {
                let Some(path) = self.path.clone() else {
                    self.status = "Save the project first, then collect".into();
                    return Task::none();
                };
                let dir = path.parent().map(|p| p.join("Samples")).unwrap_or_else(|| PathBuf::from("Samples"));
                let _ = std::fs::create_dir_all(&dir);
                let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
                let (mut moved, mut left) = (0, 0);
                let sounds = self.set.sounds.clone();
                let mut new_paths = vec![];
                for s in &sounds {
                    let src = resolve(&base, &s.path);
                    // (one that can't be read stays where it's said to be: it may turn up)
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
                    if let Instrument::Sampler { sample: Some(r), .. } = &t.instrument {
                        for (i, src) in r.files().into_iter().map(PathBuf::from).enumerate() {
                            if src.parent() == Some(dir.as_path()) {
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
                }
                self.edit(|x| {
                    for (id, i, p) in keys {
                        if let Some(Instrument::Sampler { sample: Some(r), .. }) =
                            x.track_mut(id).map(|t| &mut t.instrument)
                        {
                            if let Some(f) = r.files_mut().into_iter().nth(i) {
                                *f = p;
                            }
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
            Message::BackUp if self.last_save.elapsed() > Duration::from_secs(60) => {
                self.last_save = Instant::now();
                return self.act(Message::Autosave);
            }
            Message::BackUp => self.back_up(),
            Message::Autosave => {
                // (never over the one that's about to be brought back)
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
            other => elsewhere(&other),
        }
        Task::none()
    }
}
