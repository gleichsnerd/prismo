// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Browse page: finding sounds, hearing them, and bringing them in.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn browsing_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::FileDropped(p) => return self.take_dropped_file(p),
            Message::BrowseQuery(q) => return self.search_browse(q),
            Message::Star(key) => self.toggle_star(key),
            Message::StarTags(key, tags) => {
                self.shelf.tag(&key, &tags);
                self.keep_shelf();
            }
            Message::StarTag(tag) => {
                self.star_tag = tag;
                self.pick_samples();
            }
            Message::AddFolder => return self.add_folder(),
            Message::FolderAdded(None) => {}
            Message::FolderAdded(Some(dir)) => return self.scan_new_folder(dir),
            Message::MakeLibrary => return self.make_library(),
            Message::LibraryLook => self.settle_alike(),
            Message::Alike(what) => return self.alike(what),
            Message::StopLibrary => self.stop_making_library(),
            Message::LibraryMade(how) => return self.finish_library(how),
            Message::DropFolder(dir) => return self.forget_folder(dir),
            Message::SampleFolder(dir) => {
                self.sample_folder = dir;
                self.pick_samples();
            }
            Message::SampleKind(k) => {
                self.sample_kind = k;
                self.pick_samples();
            }
            Message::BrowseShelf(s) => return self.open_shelf(s),
            Message::BrowseScan => return self.scan_folders(),
            Message::BrowseFound(list) => return self.show_scanned(list),
            Message::Hear(None) => {
                self.heard = None;
                self.send(Command::Preview(None));
            }
            Message::Hear(Some(what)) => return self.preview(what),
            Message::HearLoaded(what, a) => self.play_preview(what, a),
            Message::DroppedAll => return self.load_dropped_files(),
            Message::AddSample(p) => return self.add_sample(p),
            Message::UseInstrument(label, new) => return self.use_instrument(label, new),
            Message::ImportAudio => return self.import_audio(),
            Message::AudioLoaded(files) => {
                self.add_audio_files(files);
                return self.make_variants();
            }
            Message::MoreSounds(id) => self.browse_sounds_for(id),
            Message::BrowseGroup(g) => return self.filter_by_group(g),
            Message::FindSound => return self.focus_browse_search(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn preview(&mut self, what: Hear) -> Task<Message> {
        // Pressed again while it sounds: enough.
        if self.hearing(&what) {
            self.send(Command::Preview(None));
            if let Some(h) = &mut self.heard {
                h.audio = None;
                h.loading = false;
            }
            return Task::none();
        }
        if self.output.is_none() {
            self.status = "No sound to hear it with. Choose where to play in Setup".into();
        }
        self.send(Command::Preview(None));
        self.heard = Some(Heard { what: what.clone(), audio: None, loading: true, began: std::time::Instant::now() });
        let (rate, tempo, bar) = (self.rate, self.set.tempo, self.bar_here());
        let make = what.clone();
        // A tune is heard on what it'd go on, over the chords it'd go with.
        let with = Harmony::of(&self.set, time::bar_of(&self.set, self.playhead.max(0.0)).1);
        let on = match what {
            Hear::Pattern(i) => {
                let part = crate::patterns::ALL[i.min(crate::patterns::ALL.len() - 1)].part;
                let home = self.pattern_home(part).and_then(|t| self.set.track(t)).map(|t| t.instrument.clone());
                home.filter(|i| !matches!(i, Instrument::Plugin { .. })).or_else(|| instrument_from(part.sound()))
            }
            _ => None,
        }
        .unwrap_or(Instrument::kit());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || match make {
                    Hear::File(p) => pool::load(&p, rate).map_err(|e| e.to_string()).map(Arc::new),
                    Hear::Pattern(i) => crate::patterns::ALL
                        .get(i)
                        .map(|p| Arc::new(crate::preview::pattern(p, on, with, bar, tempo, rate)))
                        .ok_or_else(|| "it isn't there".into()),
                    Hear::Plugin { .. } => Err("put it on a track to hear it".into()),
                    Hear::Sound(label) => instrument_from(&label)
                        .map(|i| Arc::new(crate::preview::sound(i, tempo, rate)))
                        .ok_or_else(|| "it isn't a sound".into()),
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |a| Message::HearLoaded(what.clone(), a),
        )
    }

    fn scan_new_folder(&mut self, dir: PathBuf) -> Task<Message> {
        if !self.shelf.folders.contains(&dir) {
            self.shelf.folders.push(dir.clone());
            self.keep_shelf();
        }
        (self.panel, self.tab, self.home) = (true, Tab::Browse, false);
        self.browse_shelf = "Samples".into();
        self.browse_query.clear();
        (self.sample_folder, self.sample_kind) = (Some(dir), None);
        self.update(Message::BrowseScan)
    }

    fn take_dropped_file(&mut self, p: PathBuf) -> Task<Message> {
        if p.is_dir() {
            return self.update(Message::FolderAdded(Some(p)));
        }
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        self.home = false;
        if crate::fonts::is_font(&p) {
            return self.update(Message::Font(super::super::fonts::FontDo::Add(p)));
        }
        match ext.as_str() {
            "wav" | "aif" | "aiff" | "flac" | "mp3" | "ogg" | "m4a" if self.on_keys_page() => {
                return self.update(Message::ZonesFromFiles(vec![p], false));
            }
            "wav" | "aif" | "aiff" | "flac" | "mp3" | "ogg" | "m4a" => {
                // Several let go of together come one after another: they're to be taken together.
                self.dropped.push(p);
                if self.dropped.len() > 1 {
                    return Task::none();
                }
                let soon = async { tokio::time::sleep(Duration::from_millis(80)).await };
                return Task::perform(soon, |_| Message::DroppedAll);
            }
            "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi"
                if self.set.film.is_none() && !self.early.has(early::Early::Film) =>
            {
                self.status =
                    "Films are an early feature. Switch them on in Setup, More settings, and drop it again".into();
            }
            "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" => return self.update(Message::FilmFile(p)),
            "mid" | "midi" => return self.update(Message::MidiFile(std::fs::read(&p).ok())),
            "prismo" | "json" | "als" | "dawproject" | "wish" => return self.update(Message::OpenPath(p)),
            _ => self.status =
                "Prismo can take sound files, folders of them, SoundFonts and SFZ, MIDI files, Live sets, DAWprojects and its own"
                    .into(),
        }

        Task::none()
    }

    fn search_browse(&mut self, q: String) -> Task<Message> {
        self.browse_query = q;
        self.pick_samples();
        // A search is of everything, so what there is has to be known.
        if self.browse_shelf == "All" && !self.scanned {
            return self.update(Message::BrowseScan);
        }

        Task::none()
    }

    fn toggle_star(&mut self, key: String) {
        self.shelf.star(&key);
        self.keep_shelf();
        if self.shelf.stars.is_empty() && self.browse_shelf == "Starred" {
            self.browse_shelf = "All".into();
        }
        self.pick_samples();
    }

    fn add_folder(&mut self) -> Task<Message> {
        Task::perform(
            async { rfd::AsyncFileDialog::new().pick_folder().await.map(|f| f.path().to_path_buf()) },
            Message::FolderAdded,
        )
    }

    fn make_library(&mut self) -> Task<Message> {
        if self.library.is_some() {
            return Task::none();
        }
        let going = Arc::new(crate::library::Going::default());
        self.library = Some(going.clone());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::library::make(&library_dir(), &going))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            },
            Message::LibraryMade,
        )
    }

    fn stop_making_library(&mut self) {
        if let Some(g) = &self.library {
            g.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn finish_library(&mut self, how: Result<usize, String>) -> Task<Message> {
        self.library = None;
        self.library_wants = crate::library::wanting(&library_dir());
        let words = match how {
            Ok(_) if self.library_wants > 0 => "Stopped. What was made is here, and the rest can be made later".into(),
            Ok(n) => format!("{n} sounds made. Press Hear to try one"),
            Err(e) => format!("Couldn't make the sounds: {e}"),
        };
        let dir = library_dir();
        if !dir.is_dir() {
            self.status = words;
            return Task::none();
        }
        // It's shown, unless something else is being done by now.
        if !self.shelf.folders.contains(&dir) {
            self.shelf.folders.insert(0, dir.clone());
            self.keep_shelf();
        }
        if self.panel && self.tab == Tab::Browse && self.browse_shelf == "Samples" {
            (self.sample_folder, self.sample_kind) = (Some(dir), None);
        }
        let task = self.update(Message::BrowseScan);
        self.status = words;
        task
    }

    fn forget_folder(&mut self, dir: PathBuf) -> Task<Message> {
        self.shelf.folders.retain(|d| *d != dir);
        self.keep_shelf();
        self.sample_folder = None;
        self.update(Message::BrowseScan)
    }

    fn open_shelf(&mut self, s: String) -> Task<Message> {
        self.leave_alike();
        let scan = ["Samples", "Starred", super::super::fonts::SHELF].contains(&s.as_str()) && !self.scanned;
        self.browse_shelf = s;
        self.sort_tunes(false);
        self.pick_samples();
        if scan {
            return self.update(Message::BrowseScan);
        }

        Task::none()
    }

    fn scan_folders(&mut self) -> Task<Message> {
        self.scanned = true;
        self.status = "Looking for sounds…".into();
        // What's usually there isn't gone all through; a folder that was asked for is.
        let mut dirs = vec![(data_dir().join("samples"), 3)];
        if let Some(p) = self.path.as_ref().and_then(|p| p.parent()) {
            dirs.push((p.to_path_buf(), 3));
        }
        dirs.extend(self.shelf.folders.iter().map(|d| (d.clone(), 24)));
        if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push((h.join("Music"), 3));
            dirs.push((h.join("Samples"), 3));
        }
        let kept = self.shelf.fonts.clone();
        let look = move || {
            let (sounds, fonts) = crate::shelf::find_all(&dirs);
            (sounds, App::read_fonts(kept, fonts))
        };
        let look = async move { tokio::task::spawn_blocking(look).await.unwrap_or_default() };
        Task::perform(look, |found| found).then(|(sounds, fonts)| {
            Task::done(Message::Font(super::super::fonts::FontDo::Found(fonts)))
                .chain(Task::done(Message::BrowseFound(sounds)))
        })
    }

    fn show_scanned(&mut self, mut list: Vec<crate::shelf::Found>) -> Task<Message> {
        // What's starred is there whatever folder it's in.
        for p in self.shelf.stars.keys().filter_map(|k| k.strip_prefix("file:")).map(PathBuf::from) {
            if p.is_file() && list.binary_search_by(|f| f.path.cmp(&p)).is_err() {
                list.push(crate::shelf::Found::new(p));
            }
        }
        list.sort_by(|a, b| a.path.cmp(&b.path));
        self.status = match list.len() {
            0 => "No sound files of yours found yet. Add a folder, or make Prismo's own".into(),
            1 => "Found one sound".into(),
            n => format!("Found {n} sounds"),
        };
        self.samples = list;
        self.pick_samples();
        self.listen_to_all()
    }

    fn play_preview(&mut self, what: Hear, a: Result<Arc<Audio>, String>) {
        // Something else may have been picked since, or this one stopped.
        let Some(h) = self.heard.as_mut().filter(|h| h.what == what && h.loading) else { return };
        h.loading = false;
        match a {
            Ok(a) => {
                h.audio = Some(a.clone());
                h.began = std::time::Instant::now();
                self.send(Command::Preview(Some(a)));
            }
            Err(e) => self.status = format!("Couldn't play it: {e}"),
        }
    }

    fn load_dropped_files(&mut self) -> Task<Message> {
        let (files, rate) = (std::mem::take(&mut self.dropped), self.rate);
        if files.len() > 1 {
            self.status = format!("Bringing in {} sounds…", files.len());
        }
        let read = move || files.into_iter().map(|p| (p.clone(), pool::load(&p, rate).map(Arc::new))).collect();
        Task::perform(async move { tokio::task::spawn_blocking(read).await.unwrap_or_default() }, Message::AudioLoaded)
    }

    fn add_sample(&mut self, p: PathBuf) -> Task<Message> {
        let rate = self.rate;
        Task::perform(
            async move {
                let a = tokio::task::spawn_blocking({
                    let p = p.clone();
                    move || pool::load(&p, rate).map(Arc::new)
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                vec![(p, a)]
            },
            Message::AudioLoaded,
        )
    }

    fn use_instrument(&mut self, label: String, new: bool) -> Task<Message> {
        self.drop = None;
        self.heard = None;
        self.send(Command::Preview(None));
        if new || self.track.and_then(|t| self.set.track(t)).is_none_or(|t| t.kind != Kind::Instrument) {
            if let Some(i) = instrument_from(&label) {
                let task = self.update(Message::AddTrack(Kind::Instrument, i));
                let called = self.track.and_then(|t| self.set.track(t)).map(|t| t.name.clone());
                self.status =
                    format!("{} is on a new track. To play it, press “Keys” at the top", called.unwrap_or_default());
                if let Some(n) = label.strip_prefix(crate::mine::MINE)
                    && let Some(t) = self.track.and_then(|t| self.set.track_mut(t))
                {
                    (t.name, t.mine) = (n.into(), Some(n.into()));
                    let id = t.id;
                    put_knobs(&mut self.set, id, n);
                    self.sync();
                }
                return task;
            }
        } else if let Some(t) = self.track {
            return self.update(Message::SetInstrument(t, label));
        }

        Task::none()
    }

    fn import_audio(&mut self) -> Task<Message> {
        let rate = self.rate;
        Task::perform(
            async move {
                let files = rfd::AsyncFileDialog::new()
                    .add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"])
                    .pick_files()
                    .await
                    .unwrap_or_default();
                let paths: Vec<PathBuf> = files.iter().map(|f| f.path().to_path_buf()).collect();
                tokio::task::spawn_blocking(move || {
                    paths
                        .into_iter()
                        .map(|p| {
                            let a = pool::load(&p, rate).map(Arc::new);
                            (p, a)
                        })
                        .collect()
                })
                .await
                .unwrap_or_default()
            },
            Message::AudioLoaded,
        )
    }

    fn browse_sounds_for(&mut self, id: u64) {
        self.leave_alike();
        self.track = Some(id);
        self.tab = Tab::Browse;
        self.panel = true;
        self.browse_shelf = "Instruments".into();
        self.browse_group = "All".into();
        self.browse_query.clear();
        // The rest of a SoundFont's are with it.
        if let Some(Instrument::Font { path, .. }) = self.set.track(id).map(|t| &t.instrument) {
            self.browse_shelf = super::super::fonts::SHELF.into();
            self.font = Some(path.into());
        }
        self.status = "Press Hear to listen, then Use to put it on the track".into();
    }

    fn filter_by_group(&mut self, g: String) -> Task<Message> {
        self.browse_group = g;
        iced::widget::operation::scroll_to("browse-list", iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    fn focus_browse_search(&mut self) -> Task<Message> {
        self.tab = Tab::Browse;
        self.panel = true;
        iced::widget::operation::focus("browse")
    }
}
