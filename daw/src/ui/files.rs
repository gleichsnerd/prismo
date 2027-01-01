// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Songs on disk: where they're kept, their versions and backups, and what kinds of file there are.

use super::*;

/// Sets opened or saved lately, the latest first.
pub fn recent() -> Vec<PathBuf> {
    std::fs::read_to_string(data_dir().join("recent.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<PathBuf>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.exists())
        .collect()
}

pub(super) fn remember(p: &Path) {
    let p = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let mut list = recent();
    list.retain(|x| *x != p);
    list.insert(0, p);
    list.truncate(12);
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(data_dir().join("recent.json"), serde_json::to_string(&list).unwrap_or_default());
}

/// Each save also kept as a version beside the set (the last 20), in "<set>.versions/".
pub(super) fn keep_version(p: &Path, json: &str) {
    let Some(dir) = versions_dir(p) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = std::fs::write(dir.join(format!("{stamp}.prismo")), json);
    let mut all = versions(p);
    while all.len() > 20 {
        if let Some((old, _)) = all.pop() {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Keep what's in a set's file as a version, if none has been: it was never saved here.
pub(super) fn keep_first_version(p: &Path, json: &str) {
    let Some(dir) = versions_dir(p).filter(|_| versions(p).is_empty()) else { return };
    let when = std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let when = when.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_secs());
    // (A version goes by its second, and the one that's coming has this one.)
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(format!("{}.prismo", when.min(now.saturating_sub(1)))), json);
}

pub(super) fn versions_dir(p: &Path) -> Option<PathBuf> {
    let name = p.file_name()?.to_string_lossy().into_owned();
    Some(p.with_file_name(format!("{name}.versions")))
}

/// A set's saved versions, the latest first, with when (seconds since 1970).
pub fn versions(p: &Path) -> Vec<(PathBuf, u64)> {
    let Some(dir) = versions_dir(p) else { return vec![] };
    let mut v: Vec<(PathBuf, u64)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    let t = p.file_stem()?.to_str()?.parse().ok()?;
                    Some((p, t))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|(_, when)| std::cmp::Reverse(*when));
    v
}

/// What a file's called, without where it is.
pub(super) fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// The set a saved version belongs to.
pub(super) fn version_owner(p: &Path) -> Option<PathBuf> {
    let dir = p.parent()?;
    let name = dir.file_name()?.to_str()?.strip_suffix(".versions")?;
    Some(dir.with_file_name(name))
}

/// Where a saved project is backed up as it's worked on.
pub(super) fn backup_of(p: &Path) -> PathBuf {
    p.with_extension("autosave.prismo")
}

/// Where a song that hasn't been saved is backed up, and where the one before it goes: one that was lost
/// isn't written over by the next.
pub(super) fn backup_of_new() -> PathBuf {
    data_dir().join("autosave.json")
}

pub(super) fn backup_before() -> PathBuf {
    data_dir().join("autosave-before.json")
}

/// Do away with a backup, and with any that's still being written.
pub(super) fn drop_backup(p: &Path) {
    let mut n = BACKING_UP.lock().unwrap_or_else(|e| e.into_inner());
    *n += 1;
    let _ = std::fs::remove_file(p);
}

/// How long ago that was written.
pub(super) fn age(p: &Path) -> Option<Duration> {
    std::fs::metadata(p).ok()?.modified().ok()?.elapsed().ok()
}

pub(crate) fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("prismo")
}

/// A sound's path, relative to the set's folder unless it's absolute.
pub(super) fn resolve(base: &Path, p: &str) -> PathBuf {
    let p = PathBuf::from(p);
    if p.is_absolute() { p } else { base.join(p) }
}

/// Have a clip that was copied play the sounds it did, in whichever song it's put: `files` are those, by where
/// they are, and `base` the folder of this one. The numbers of any that are new to it.
pub(super) fn own_sounds(set: &mut Set, clip: &mut Clip, files: &[Sound], base: &Path) -> Vec<u64> {
    let mut new = vec![];
    for a in clip.audio.iter_mut().chain(clip.takes.iter_mut().filter_map(|t| t.audio.as_mut())) {
        let Some(was) = files.iter().find(|s| s.id == a.sound) else { continue };
        let same = |s: &&Sound| resolve(base, &s.path) == Path::new(&was.path);
        if set.sound(a.sound).filter(same).is_some() {
            continue;
        }
        a.sound = match set.sounds.iter().find(same) {
            Some(s) => s.id,
            None => {
                let id = set.new_id();
                set.sounds.push(Sound { id, ..was.clone() });
                new.push(id);
                id
            }
        };
    }
    new
}

/// A name for a file somebody will see: as it is, but for what no file can have in its name.
pub(crate) fn file_safe(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '-' } else { c }).collect();
    match s.trim().trim_matches('.').trim() {
        "" => "Song".into(),
        s => s.into(),
    }
}

/// The file with the ending of its kind, if it was left off.
pub(super) fn of_kind(p: PathBuf, ext: &str) -> PathBuf {
    if has_ext(&p, ext) {
        return p;
    }
    let name = format!("{}.{ext}", file_name(&p));
    p.with_file_name(name)
}

/// A file for each track, no two the same though the tracks may be.
pub(super) fn stem_names(set: &Set, ids: &[u64]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in ids {
        let name = set.track(*id).map(|t| t.name.clone()).unwrap_or_default();
        let name = format!("{} - {}", file_safe(&set.name), file_safe(&name));
        let mut file = format!("{name}.wav");
        // To most disks, big letters and small are the same.
        for n in 2.. {
            if !out.iter().any(|o| o.to_lowercase() == file.to_lowercase()) {
                break;
            }
            file = format!("{name} {n}.wav");
        }
        out.push(file);
    }
    out
}

/// The computer's own window of files, with this one picked out if it can.
pub(super) fn show_file(p: &Path) -> std::io::Result<()> {
    use std::process::Command;
    let folder = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        if p.is_dir() {
            c.arg(p)
        } else {
            c.arg("-R").arg(p)
        };
        c
    } else if cfg!(windows) {
        let mut c = Command::new("explorer");
        c.arg(folder);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(folder);
        c
    };
    c.spawn().map(|_| ())
}

pub(crate) fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect()
}

/// Whether it's something to put in a song, and not a song.
pub fn for_a_song(p: &Path) -> bool {
    const ALL: [&str; 15] =
        ["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a", "mp4", "mov", "m4v", "mkv", "webm", "avi", "mid", "midi"];
    ALL.iter().any(|e| has_ext(p, e)) || crate::fonts::is_font(p)
}

/// Whether it's another DAW's project.
pub(super) fn foreign(p: &Path) -> bool {
    has_ext(p, "als") || has_ext(p, "dawproject")
}

pub(super) fn has_ext(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Where a project's saved: a name without its ending is given one.
pub(super) fn project_path(p: PathBuf) -> PathBuf {
    if has_ext(&p, "prismo") || has_ext(&p, "json") {
        return p;
    }
    let mut name = p.file_name().unwrap_or_default().to_os_string();
    name.push(".prismo");
    p.with_file_name(name)
}

/// Write a file whole or not at all: stopped half way, the one there was is still there.
pub(super) fn write_whole(p: &Path, text: &str) -> std::io::Result<()> {
    // Through a link, to what it leads to.
    let p = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let mut name = std::ffi::OsString::from(".");
    name.push(p.file_name().unwrap_or_default());
    name.push(".saving");
    let part = p.with_file_name(name);
    let done = std::fs::File::create(&part)
        .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(&part, &p));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Another DAW's project as a set, and what of it couldn't come.
pub(super) fn bring_in(p: &Path) -> Result<(Set, Vec<String>), String> {
    if has_ext(p, "als") {
        return crate::als::open(p);
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let into = p.with_file_name(format!("{stem} audio"));
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    Ok((crate::dawproject::import(&bytes, &into)?, vec![]))
}

/// Where Prismo's own sounds are kept.
pub(crate) fn library_dir() -> PathBuf {
    data_dir().join(crate::library::NAME)
}

impl App {
    /// Put another song in this one's place. Undo leads back to this one, and to its file.
    pub(super) fn swap_song(&mut self, song: Set, file: Option<PathBuf>) {
        self.end_loop();
        self.ways.forget();
        self.agent_forgets();
        let was = self.set.clone();
        // What's backed up is the last one's.
        (self.kept, self.backed) = (false, None);
        self.edit(|s| *s = song);
        let from = std::mem::replace(&mut self.path, file);
        if self.set != was {
            self.history.was_in(from);
        }
    }

    /// Undo or redo led to another song: its sounds are to be loaded again, and what was said
    /// about the other's no longer so.
    pub(super) fn back_in_song(&mut self) -> Task<Message> {
        self.newer = None;
        self.came = None;
        self.agent_forgets();
        self.shown.clear();
        self.pool.sounds.clear();
        self.pool.variants.clear();
        self.load_sounds()
    }

    /// Every plugin's state into the set (as saved, not as an edit).
    pub(super) fn capture_states(&mut self) {
        use base64::Engine as _;
        let b64 = |v: Vec<u8>| base64::engine::general_purpose::STANDARD.encode(v);
        for (owner, p) in &self.plugins {
            let Some(state) = p.save().map(b64) else { continue };
            if let Some(t) = self.set.track_mut(*owner)
                && let Instrument::Plugin { state: s, .. } = &mut t.instrument
            {
                *s = Some(state.clone());
                // The engine has it already: don't make a new one for it.
                if let Some(sent) = self.sent.get_mut(owner)
                    && let Instrument::Plugin { state: s, .. } = sent
                {
                    *s = Some(state);
                }
                continue;
            }
            if let Some(d) = self.set.device_mut(*owner) {
                d.state = Some(state);
            }
        }
    }

    pub(super) fn close_now(&mut self) -> Task<Message> {
        // It was to make way for another song, not to go.
        if let Some(m) = self.leaving.take() {
            self.closing = None;
            self.let_go = true;
            let task = self.update(*m);
            self.let_go = false;
            return task;
        }
        self.main.map_or_else(iced::exit, iced::window::close)
    }

    /// Closing waits for it to be saved. If it couldn't be, it stays, and the status says why.
    pub(super) fn close_if_saved(&mut self) -> Task<Message> {
        if self.closing == Some(true) && !self.dirty {
            return self.close_now();
        }
        // With no file yet, there's one being chosen.
        if self.path.is_some() {
            (self.closing, self.leaving) = (None, None);
        }
        Task::none()
    }

    /// Where this song's backed up. A lost one that's there is set aside first.
    pub(super) fn backup(&mut self) -> PathBuf {
        let p = match &self.path {
            Some(p) => return backup_of(p),
            None => backup_of_new(),
        };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if !self.kept && p.exists() {
            let _ = std::fs::rename(&p, backup_before());
        }
        self.kept = true;
        p
    }

    /// Back up what's changed in the last few seconds, out of the way. (What plugins are set to is asked of
    /// them only once a minute, by `Autosave`: that can take a while.)
    pub(super) fn back_up(&mut self) {
        if !self.dirty || self.gesture.is_some() || self.leaving.is_some() || self.backed.as_ref() == Some(&self.set) {
            return;
        }
        let (p, set) = (self.backup(), self.set.clone());
        self.backed = Some(set.clone());
        let song = self.to_keep(set);
        let n = *BACKING_UP.lock().unwrap_or_else(|e| e.into_inner());
        std::thread::spawn(move || {
            let song = song.to_json();
            let now = BACKING_UP.lock().unwrap_or_else(|e| e.into_inner());
            if *now == n {
                let _ = write_whole(&p, &song);
            }
        });
    }

    /// A song that never was saved: its backup, how long ago that was, and whether it was lost (Prismo
    /// stopped without a word) and not left.
    pub(crate) fn lost(&self) -> Option<(PathBuf, Duration, bool)> {
        let p = backup_of_new();
        if !self.kept
            && let Some(age) = age(&p)
        {
            return Some((p, age, true));
        }
        let p = backup_before();
        Some((p.clone(), age(&p)?, false))
    }

    pub(super) fn write(&mut self, p: PathBuf) {
        self.capture_states();
        let song = self.to_keep(self.set.clone()).to_json();
        match write_whole(&p, &song) {
            Ok(()) => {
                remember(&p);
                keep_version(&p, &song);
                self.status = format!("Saved {}", file_name(&p));
                // Once it's saved, a backup would only confuse. One of another song, that was lost, is let be.
                match self.path {
                    Some(_) => drop_backup(&backup_of(&p)),
                    None if self.kept => drop_backup(&backup_of_new()),
                    None => {}
                }
                self.kept = false;
                self.newer = None;
                self.path = Some(p);
                self.dirty = false;
            }
            Err(e) => self.status = format!("Couldn't save: {e}"),
        }
    }

    /// Which sounds aren't where the song says. If any are, they may have moved along with it:
    /// that's looked at first, without a word.
    pub(super) fn see_whats_lost(&mut self) -> Task<Message> {
        let mut lost: Vec<String> =
            self.set.sounds.iter().filter(|s| !self.pool.sounds.contains_key(&s.id)).map(|s| s.path.clone()).collect();
        for t in self.set.all_tracks() {
            lost.extend(t.files().into_iter().filter(|p| !Path::new(p).exists()).map(String::from));
        }
        lost.sort();
        lost.dedup();
        let new = lost != self.lost;
        self.lost = lost;
        self.lost_shown |= new;
        let Some(dir) = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf) else { return Task::none() };
        if self.lost.is_empty() || !new {
            return Task::none();
        }
        let want = self.lost.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::lost::look(&dir, &want).into_iter().collect())
                    .await
                    .unwrap_or_default()
            },
            |f| Message::LostFound(f, false),
        )
    }

    pub(super) fn found_lost(&mut self, found: Vec<(String, PathBuf)>, asked: bool) -> Task<Message> {
        if found.is_empty() {
            if asked {
                self.status = "None of them are in there. Try the folder your samples are in".into();
            }
            return Task::none();
        }
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        for (was, now) in &found {
            // Beside the song, it's said from there: they can move together.
            let near = base.as_ref().and_then(|b| now.strip_prefix(b).ok()).unwrap_or(now);
            for s in self.set.sounds.iter_mut().filter(|s| s.path == *was) {
                s.path = near.to_string_lossy().into_owned();
            }
            for t in self.set.all_tracks_mut() {
                for f in t.files_mut().into_iter().filter(|f| *f == was) {
                    *f = now.to_string_lossy().into_owned();
                }
            }
        }
        self.dirty = true;
        let (n, left) = (found.len(), self.lost.len().saturating_sub(found.len()));
        let s = |n: usize| if n == 1 { "" } else { "s" };
        self.status = match left {
            0 => format!("Found {n} sound{} that had moved. Save to keep them", s(n)),
            _ => format!("Found {n} sound{}. {left} still missing", s(n)),
        };
        self.load_sounds()
    }

    pub(super) fn lost_view(&self) -> Option<Element<'_, Message>> {
        use arrange::small;
        use iced::widget::text;
        use style::{AMBER, DIM, MINT, SANS, VIOLET};
        if self.lost.is_empty() || !self.lost_shown {
            return None;
        }
        // Only what this song still has a use for: it may be another by now.
        let plays = |t: &crate::model::Track, p: &str| t.files().iter().any(|f| *f == p);
        let used =
            |p: &&String| self.set.sounds.iter().any(|s| s.path == **p) || self.set.all_tracks().any(|t| plays(t, p));
        let names: Vec<&str> = self.lost.iter().filter(used).map(|p| crate::lost::name(p)).collect();
        let what = match &names[..] {
            [one] => format!("{one} is missing"),
            [a, b] => format!("{a} and {b} are missing"),
            [a, b, rest @ ..] => format!("{a}, {b} and {} more sounds are missing", rest.len()),
            [] => return None,
        };
        let line = iced::widget::row![
            text(what).size(13).font(SANS).color(AMBER()),
            text("Moved? Choose a folder, and Prismo looks all through it").size(12).font(SANS).color(DIM()),
            iced::widget::Space::new().width(Fill),
            small("Look in a folder…", true, MINT(), Message::FindLost),
            small("Not now", false, VIOLET(), Message::LostLater),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        Some(container(line).padding([6, 12]).width(Fill).style(style::panel).into())
    }

    /// The folder this song's in, which its sounds' paths are from.
    pub(super) fn folder(&self) -> PathBuf {
        self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default()
    }

    /// Where the sounds of what's just been copied are.
    pub(super) fn note_sounds(&mut self) {
        let base = self.folder();
        let parts =
            |c: &Clip| c.audio.iter().chain(c.takes.iter().filter_map(|t| t.audio.as_ref())).map(|a| a.sound).collect();
        let used: Vec<u64> = self.clipboard.iter().flat_map(|(_, c)| -> Vec<u64> { parts(c) }).collect();
        let whole = |s: &Sound| Sound { path: resolve(&base, &s.path).to_string_lossy().into_owned(), ..s.clone() };
        self.copied_sounds = self.set.sounds.iter().filter(|s| used.contains(&s.id)).map(whole).collect();
    }

    /// Read the sounds that came with what was pasted.
    pub(super) fn read_pasted(&mut self, new: &[u64]) -> Task<Message> {
        if new.is_empty() {
            return Task::none();
        }
        // A number that was used before Undo isn't that sound any more.
        self.pool.sounds.retain(|id, _| !new.contains(id));
        self.pool.variants.retain(|v, _| !new.contains(&v.sound));
        self.load_sounds()
    }

    /// Read the set's sounds into the pool (on a worker).
    pub(super) fn load_sounds(&mut self) -> Task<Message> {
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default();
        crate::mine::locate(&mut self.set, &base);
        self.sync();
        let want: Vec<(u64, PathBuf)> = self
            .set
            .sounds
            .iter()
            .filter(|s| !self.pool.sounds.contains_key(&s.id))
            .map(|s| (s.id, resolve(&base, &s.path)))
            .collect();
        if want.is_empty() {
            return self.see_whats_lost();
        }
        let rate = self.rate;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    want.into_iter().map(|(id, p)| (id, pool::load(&p, rate).map(Arc::new))).collect()
                })
                .await
                .unwrap_or_default()
            },
            Message::SoundsLoaded,
        )
    }

    /// A box for something small that's only taken once it's all written: with Enter, or a click elsewhere.
    pub(super) fn written<'a>(
        &self,
        which: String,
        name: &str,
        now: &str,
        done: impl Fn(String) -> Message,
    ) -> say::TextField<'a> {
        let draft = self.draft.as_ref().filter(|d| d.0 == which).map(|d| d.1.clone());
        let field = say::text_input("", draft.as_deref().unwrap_or(now)).named(name);
        let field = field.on_input(move |t| Message::Draft(which.clone(), t));
        match draft {
            Some(t) => {
                let m = Message::Drafted(Box::new(done(t)));
                field.on_submit(m.clone()).on_leave(m, Message::DraftDrop)
            }
            None => field,
        }
    }

    pub(super) fn made_file(&mut self, what: &str, p: PathBuf) {
        self.status = match p.parent().and_then(|d| d.file_name()) {
            Some(d) => format!("{what}: {}, in {}", file_name(&p), d.to_string_lossy()),
            None => format!("{what}: {}", file_name(&p)),
        };
        self.made = Some((self.status.clone(), p));
    }

    /// Whether there's a file just made to show.
    pub fn just_made(&self) -> bool {
        self.made.as_ref().is_some_and(|m| m.0 == self.status)
    }
}
