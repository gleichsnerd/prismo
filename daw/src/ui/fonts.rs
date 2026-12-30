// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! SoundFonts and .sfz instruments in the window: the files there are, their sounds in Browse, and
//! reading one for a track while the window goes on.

use iced::Alignment;
use iced::widget::{column, row};

use super::arrange::small;
use super::style::*;
use super::*;
use crate::fonts::{self, Choice, Loaded};

/// The shelf they're on.
pub const SHELF: &str = "SoundFonts";
/// The most of their sounds that are listed at once.
const MOST: usize = 400;

/// What's done with the files.
#[derive(Clone, Debug)]
pub enum FontDo {
    /// Choose one from the disk.
    Pick,
    Add(PathBuf),
    /// One that's been added, and what's in it.
    Read(PathBuf, Result<Vec<Choice>, String>),
    /// Those in the user's folders, once they've been looked through.
    Found(Vec<FontFile>),
    /// Only this one's sounds, or every one's.
    Show(Option<PathBuf>),
    Forget(PathBuf),
}

/// A sound in one of the files, and how it's asked for.
#[derive(Clone, Debug)]
pub struct FontSound {
    pub name: String,
    /// As `instrument_from` takes it.
    pub label: String,
}

/// A file with sounds in it.
#[derive(Clone, Debug)]
pub struct FontFile {
    pub path: PathBuf,
    pub name: String,
    pub sounds: Vec<FontSound>,
}

impl FontFile {
    pub fn new(path: &Path, sounds: Vec<Choice>) -> FontFile {
        let sound = |c: Choice| {
            let inst = Instrument::Font {
                path: path.to_string_lossy().into_owned(),
                preset: c.id,
                name: c.name.clone(),
                values: vec![],
            };
            FontSound { name: c.name, label: written(&inst) }
        };
        FontFile { path: path.to_path_buf(), name: fonts::stem(path), sounds: sounds.into_iter().map(sound).collect() }
    }

    fn read(path: &Path) -> Option<FontFile> {
        fonts::contents(path).ok().map(|c| FontFile::new(path, c))
    }

    fn kind(&self) -> &'static str {
        kind(&self.path)
    }
}

fn kind(path: &Path) -> &'static str {
    Instrument::font_kind(&path.to_string_lossy()).trim_end_matches(" · ")
}

/// What was read: the sound, and what else is in its file if that wasn't known.
type Read = (Result<Arc<Loaded>, String>, Option<FontFile>);

/// A sound that's being read for a track to play.
pub(super) struct Coming {
    path: String,
    preset: String,
    name: String,
    got: Arc<std::sync::OnceLock<Read>>,
}

impl App {
    pub(super) fn font(&mut self, what: FontDo) -> Task<Message> {
        match what {
            FontDo::Pick => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new().add_filter("SoundFont or SFZ", &fonts::KINDS);
                        f.pick_file().await.map(|f| f.path().to_path_buf())
                    },
                    |p| p.map_or(Message::Noop, |p| Message::Font(FontDo::Add(p))),
                );
            }
            FontDo::Add(p) => {
                self.status = format!("Reading {}…", file_name(&p));
                let read = {
                    let p = p.clone();
                    move || fonts::contents(&p)
                };
                return Task::perform(
                    async move { tokio::task::spawn_blocking(read).await.unwrap_or_else(|e| Err(e.to_string())) },
                    move |c| Message::Font(FontDo::Read(p.clone(), c)),
                );
            }
            FontDo::Read(p, Err(e)) => self.status = format!("Couldn't read {}: {e}", file_name(&p)),
            FontDo::Read(p, Ok(sounds)) => {
                let file = FontFile::new(&p, sounds);
                self.status = match file.sounds.len() {
                    1 => format!("{} is here. Press Hear to try it, or New track to play it", file.name),
                    n => format!("{} has {n} sounds. Press Hear to try one", file.name),
                };
                self.know_fonts(vec![file]);
                // It may have been put right since it was last tried.
                self.fonts_lost.retain(|l| Path::new(&l.0) != p);
                if !self.shelf.fonts.contains(&p) {
                    self.shelf.fonts.push(p.clone());
                    self.keep_shelf();
                }
                (self.panel, self.tab, self.home) = (true, Tab::Browse, false);
                self.leave_alike();
                self.browse_shelf = SHELF.into();
                self.browse_query.clear();
                self.font = Some(p);
            }
            FontDo::Found(files) => self.know_fonts(files),
            FontDo::Show(p) => self.font = p,
            FontDo::Forget(p) => {
                self.shelf.fonts.retain(|f| *f != p);
                self.keep_shelf();
                self.fonts.retain(|f| f.path != p);
                self.font = None;
                self.status =
                    format!("{} is off the list. The file's still there, and songs that use it keep it", file_name(&p));
            }
        }
        Task::none()
    }

    /// Have these among the files, each once and as it is now, in order.
    fn know_fonts(&mut self, files: Vec<FontFile>) {
        for f in files {
            self.fonts.retain(|x| x.path != f.path);
            self.fonts.push(f);
        }
        self.fonts.sort_by_cached_key(|f| (f.name.to_lowercase(), f.path.clone()));
    }

    /// Look at what's in those that were added and those that were found.
    pub(super) fn read_fonts(kept: Vec<PathBuf>, found: Vec<PathBuf>) -> Vec<FontFile> {
        let mut all: Vec<PathBuf> = kept.into_iter().chain(found).collect();
        all.sort();
        all.dedup();
        all.iter().filter_map(|p| FontFile::read(p)).collect()
    }

    // ---- for a track to play

    /// Read these in a thread of their own: a big one takes seconds.
    pub(super) fn fetch_fonts(&mut self, wanted: Vec<(String, String, String)>) {
        for (path, preset, name) in wanted {
            if self.fonts_coming.iter().any(|c| (&c.path, &c.preset) == (&path, &preset)) {
                continue;
            }
            self.status = format!("Reading {name}…");
            let got = Arc::new(std::sync::OnceLock::new());
            let known = self.fonts.iter().any(|f| f.path == Path::new(&path));
            let (to, p, which) = (got.clone(), path.clone(), preset.clone());
            std::thread::spawn(move || {
                // (Whatever happens there's an answer, or it'd be waited for for good.)
                let read = std::panic::catch_unwind(|| fonts::load(&p, &which));
                let read = read.unwrap_or_else(|_| Err("the file is damaged".into()));
                let file = if known { None } else { FontFile::read(Path::new(&p)) };
                let _ = to.set((read, file));
            });
            self.fonts_coming.push(Coming { path, preset, name, got });
        }
    }

    /// Those that have been read since are played from now on.
    pub(super) fn fonts_arrived(&mut self) {
        if !self.fonts_coming.iter().any(|c| c.got.get().is_some()) {
            return;
        }
        let (came, rest) = std::mem::take(&mut self.fonts_coming).into_iter().partition(|c| c.got.get().is_some());
        self.fonts_coming = rest;
        let came: Vec<Coming> = came;
        for c in &came {
            let Some((read, file)) = c.got.get() else { continue };
            self.know_fonts(file.iter().cloned().collect());
            match read {
                Ok(l) if l.missing > 0 => {
                    self.status = format!("{} plays, but {} of its recordings couldn't be read", c.name, l.missing);
                }
                Ok(_) => self.status = format!("{} is ready", c.name),
                Err(e) => {
                    self.status = format!("Couldn't read {}: {e}", c.name);
                    self.fonts_lost.push((c.path.clone(), c.preset.clone()));
                }
            }
        }
        // (What they were read into is let go of after this, once the tracks have it.)
        self.sync();
        let chosen = self.picked_sound.as_ref().filter(|p| p.2 == self.edits).map(|p| p.0);
        let its = |i: &Instrument| match i {
            Instrument::Font { path, preset, .. } => came.iter().any(|c| (&c.path, &c.preset) == (path, preset)),
            _ => false,
        };
        if let Some(id) = chosen.filter(|id| self.set.track(*id).is_some_and(|t| its(&t.instrument))) {
            self.try_sound(id);
        }
    }

    /// What to make of a sound chosen from a track's own list, where it's only said by name: that's one of
    /// the file the track plays now.
    pub(super) fn font_label(&self, track: u64, label: &str) -> Option<String> {
        let Some(Instrument::Font { path, .. }) = self.set.track(track).map(|t| &t.instrument) else { return None };
        let name = label.strip_prefix(Instrument::font_kind(path))?;
        let file = self.fonts.iter().find(|f| f.path == Path::new(path))?;
        file.sounds.iter().find(|s| s.name == name).map(|s| s.label.clone())
    }

    /// The sounds beside the one a track plays: all of its file's.
    pub(super) fn font_menu(&self, inst: &Instrument) -> Vec<String> {
        let Instrument::Font { path, .. } = inst else { return vec![] };
        let kind = Instrument::font_kind(path);
        let file = self.fonts.iter().find(|f| f.path == Path::new(path));
        let mut all: Vec<String> =
            file.into_iter().flat_map(|f| &f.sounds).map(|s| format!("{kind}{}", s.name)).collect();
        if !all.contains(&inst.label()) {
            all.insert(0, inst.label());
        }
        all
    }

    // ---- in Browse

    /// Those that are listed, and the file each is in.
    pub(super) fn browse_fonts(&self) -> impl Iterator<Item = (&FontFile, &FontSound)> {
        let q = self.browse_query.to_lowercase();
        let words = crate::shelf::asked(&q);
        let own = self.browse_shelf == SHELF;
        // Among everything else, they're there once they're looked for.
        let on = own || self.browse_shelf == "Starred" || self.browse_shelf == "All" && !q.trim().is_empty();
        let only = self.font.as_ref().filter(|_| own);
        let files = self.fonts.iter().filter(move |f| on && only.is_none_or(|p| *p == f.path));
        files.flat_map(|f| f.sounds.iter().map(move |s| (f, s))).filter(move |(f, s)| {
            let key = || Hear::Sound(s.label.clone()).key();
            (crate::shelf::like(&s.name, &f.name.to_lowercase(), &q) || self.shelf.tagged(&key(), &words))
                && self.on_shelf(&key())
        })
    }

    pub(super) fn list_fonts<'a>(&'a self, add: &mut dyn FnMut(Element<'a, Message>, bool)) {
        let here = self.track.and_then(|id| self.set.track(id)).filter(|t| t.kind == Kind::Instrument);
        for (f, s) in self.browse_fonts().take(MOST) {
            let use_here = here.map(|t| {
                small(format!("Use on {}", t.name), false, VIOLET(), Message::UseInstrument(s.label.clone(), false))
            });
            let new = small("New track", false, MINT(), Message::UseInstrument(s.label.clone(), true));
            let line =
                self.browse_line(s.name.clone(), f.kind(), Some(Hear::Sound(s.label.clone())), row![new, use_here]);
            add(line, true);
        }
        let of = self.browse_fonts().count();
        if of > MOST {
            add(dim(format!("The first {MOST} of {of} sounds. Search, or choose a file, to see fewer")).into(), false);
        }
        if self.browse_shelf == SHELF && self.fonts.is_empty() {
            let words = "Instruments made of recordings, from anywhere: a SoundFont (.sf2, .sf3) has many in one file, and \
                         an .sfz is one, beside its recordings. Choose a file, or drop it on the window.";
            add(dim(words).into(), false);
        }
    }

    /// Over the list: the files, and one more.
    pub(super) fn font_files(&self) -> Element<'_, Message> {
        let chosen = self.font.as_ref();
        let show = |p: Option<PathBuf>| Message::Font(FontDo::Show(p));
        let mut line = row![].spacing(4).align_y(Alignment::Center);
        if self.fonts.len() > 1 {
            line = line.push(small("All files", chosen.is_none(), MINT(), show(None)));
        }
        // A folder of a thousand is for searching.
        let shown = |f: &&FontFile| self.fonts.len() <= 40 || f.sounds.len() > 1 || chosen == Some(&f.path);
        for f in self.fonts.iter().filter(shown).take(60) {
            line =
                line.push(small(widgets::short(&f.name), chosen == Some(&f.path), MINT(), show(Some(f.path.clone()))));
        }
        line = line.push(small("Choose a file…", false, MINT(), Message::Font(FontDo::Pick)));
        if let Some(p) = chosen.filter(|p| self.shelf.fonts.contains(p)) {
            let words = format!("Take {} off", widgets::short(&fonts::stem(p)));
            line = line.push(small(words, false, ROSE(), Message::Font(FontDo::Forget(p.clone()))));
        }
        column![line.wrap()].into()
    }
}
