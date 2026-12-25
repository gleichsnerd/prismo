// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The film beside the timeline, or in a window of its own: always where the song is.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iced::widget::{Space, column, container, image, row, stack, text};
use iced::{Alignment, Element, Fill, Task};

use super::arrange::small;
use super::style::*;
use super::{App, Message, has_ext, resolve, sanitize};
use crate::film::{Film, Show};

/// A film that's been opened, to hand over.
#[derive(Clone)]
pub struct Opened(Arc<Show>);
impl Opened {
    pub fn new(f: Film) -> Opened {
        Opened(Arc::new(Show::new(f)))
    }
}
impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a film of {} s", self.0.about.seconds)
    }
}

#[derive(Default)]
pub struct Screen {
    /// the file that's shown, or being opened
    of: Option<PathBuf>,
    show: Option<Arc<Show>>,
    now: Option<image::Handle>,
    wrong: Option<String>,
    pub big: bool,
    pub window: Option<iced::window::Id>,
    /// it's being written out with the song
    pub writing: bool,
}

impl Screen {
    pub fn has_picture(&self) -> bool {
        self.now.is_some()
    }
}

/// A moment as films are counted: hours, minutes, seconds and pictures.
fn stamp(secs: f64, rate: f64) -> String {
    let (s, per) = (secs.max(0.0), rate.round().max(1.0));
    let whole = s as u64;
    let pictures = ((s - whole as f64) * per + 1e-6) as u64;
    format!("{:02}:{:02}:{:02}:{pictures:02}", whole / 3600, whole / 60 % 60, whole % 60)
}

impl App {
    fn film_file(&self) -> Option<PathBuf> {
        let base = self.path.as_ref().and_then(|p| p.parent()).unwrap_or(Path::new(""));
        Some(resolve(base, &self.set.film.as_ref()?.path))
    }

    /// How far into the film the song is, in seconds: before it begins, less than nothing.
    fn film_at(&self) -> f64 {
        let start = self.set.film.as_ref().map_or(0.0, |f| f.start);
        self.set.seconds(self.playhead) - self.set.seconds(start)
    }

    pub(super) fn film_pick(&self) -> Task<Message> {
        Task::perform(
            async {
                let f = rfd::AsyncFileDialog::new().add_filter("Film", crate::film::KINDS).pick_file().await?;
                Some(f.path().to_path_buf())
            },
            |p| p.map_or(Message::Noop, Message::FilmFile),
        )
    }

    /// A film for the song, from where the playhead is.
    pub(super) fn film_put(&mut self, p: PathBuf) {
        let base = self.path.as_ref().and_then(|p| p.parent());
        let path = base.and_then(|b| p.strip_prefix(b).ok()).unwrap_or(&p).to_string_lossy().into_owned();
        let start =
            if self.set.film.is_some() { self.set.film.as_ref().map_or(0.0, |f| f.start) } else { self.playhead };
        self.edit(|s| s.film = Some(crate::model::Film { path, start }));
        self.home = false;
        // (chosen again after it went wrong: looked at again)
        self.screen.of = None;
    }

    /// Have the picture that's on now, opening the film first if it isn't yet.
    pub(super) fn film_look(&mut self) -> Task<Message> {
        let file = self.film_file();
        if file != self.screen.of {
            let (big, window) = (self.screen.big, self.screen.window);
            self.screen = Screen { of: file.clone(), big, window, ..Default::default() };
            let Some(p) = file else { return Task::none() };
            return Task::perform(
                async move {
                    let of = p.clone();
                    let open = move || Film::open(&p).map(Opened::new);
                    let r = tokio::task::spawn_blocking(open).await.unwrap_or_else(|e| Err(e.to_string()));
                    (of, r)
                },
                |(of, r)| Message::FilmOpened(of, r),
            );
        }
        if let Some(s) = &self.screen.show {
            s.ask(self.film_at());
            if let Some(p) = s.take() {
                self.screen.now = Some(image::Handle::from_rgba(p.width, p.height, p.dots));
            }
        }
        Task::none()
    }

    pub(super) fn film_opened(&mut self, of: PathBuf, r: Result<Opened, String>) {
        if self.screen.of.as_ref() != Some(&of) {
            return;
        }
        match r {
            Ok(o) => self.screen.show = Some(o.0),
            Err(e) if !of.exists() => {
                let _ = e;
                self.screen.wrong = Some(format!("The film isn't where it was: {}", of.display()));
            }
            Err(e) => self.screen.wrong = Some(e),
        }
    }

    /// The film's own sound, on a track, where the film begins.
    pub(super) fn film_sound(&mut self) -> Task<Message> {
        let (Some(p), Some(f)) = (self.film_file(), &self.set.film) else { return Task::none() };
        let (start, rate) = (f.start, self.rate);
        self.status = "Bringing in its sound…".into();
        Task::perform(
            async move {
                let of = p.clone();
                let a = tokio::task::spawn_blocking(move || crate::pool::load(&p, rate).map(Arc::new)).await;
                (of, a.unwrap_or_else(|e| Err(e.to_string())))
            },
            move |(p, a)| Message::FilmSound(start, p, a),
        )
    }

    /// The film with the song for its sound, where the user says.
    pub(super) fn film_save(&mut self) -> Task<Message> {
        let (Some(film), Some(s)) = (self.film_file(), &self.screen.show) else { return Task::none() };
        let seconds = s.about.seconds;
        let from = self.set.seconds(self.set.film.as_ref().map_or(0.0, |f| f.start));
        let (set, pool, rate) = (self.set.clone(), self.pool.clone(), self.rate as u32);
        let kind = if has_ext(&film, "mp4") || has_ext(&film, "m4v") { "mp4" } else { "mov" };
        let name = format!("{} with music.{kind}", sanitize(&self.set.name));
        self.screen.writing = true;
        Task::perform(
            async move {
                let f = rfd::AsyncFileDialog::new().set_file_name(name).add_filter("Film", &[kind]).save_file().await?;
                let to = f.path().to_path_buf();
                let done = tokio::task::spawn_blocking(move || {
                    let tail = (from + seconds - set.seconds(set.length())).clamp(0.0, 10.0);
                    let o = crate::export::Options { rate, tail, ..Default::default() };
                    let (sound, _) = crate::export::render(&set, &pool, &o);
                    let wav = std::env::temp_dir().join(format!("prismo-film-{}.wav", std::process::id()));
                    let r = crate::pool::write_wav24(&wav, &sound, rate)
                        .and_then(|_| crate::film::with_sound(&film, &wav, from, seconds, &to));
                    let _ = std::fs::remove_file(&wav);
                    r.map(|_| to)
                });
                Some(done.await.unwrap_or_else(|e| Err(e.to_string())))
            },
            Message::FilmSaved,
        )
    }

    pub(super) fn film_window(&mut self) -> Task<Message> {
        if let Some(w) = self.screen.window.take() {
            return iced::window::close(w);
        }
        let (id, open) =
            iced::window::open(iced::window::Settings { size: iced::Size::new(960.0, 540.0), ..Default::default() });
        self.screen.window = Some(id);
        open.discard()
    }

    /// Only the picture, as big as there's room for.
    pub(super) fn film_picture(&self) -> Element<'_, Message> {
        let at = self.film_at();
        let over = self.screen.show.as_ref().map(|s| s.about.seconds);
        let words = match (&self.screen.wrong, over) {
            (Some(w), _) => Some(w.clone()),
            (_, None) => Some("Opening the film…".into()),
            _ if at < 0.0 => Some(format!("Begins in {:.0} seconds", (-at).ceil())),
            (_, Some(end)) if at > end => Some("The film is over".into()),
            _ => None,
        };
        let picture: Element<_> = match (&self.screen.now, &words) {
            (Some(h), None) => image(h.clone()).width(Fill).height(Fill).content_fit(iced::ContentFit::Contain).into(),
            _ => Space::new().into(),
        };
        let words = words.map(|w| container(text(w).size(13).font(SANS).color(DIM())).padding(12).center(Fill));
        container(stack![picture].push(words))
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(iced::Background::Color(iced::Color::BLACK)),
                ..Default::default()
            })
            .into()
    }

    /// The film's place beside the timeline, if there's a film.
    pub(super) fn film_view(&self) -> Option<Element<'_, Message>> {
        self.set.film.as_ref()?;
        let about = self.screen.show.as_ref().map(|s| &s.about);
        let wide = if self.screen.big { 520.0 } else { 300.0 };
        let shape = about.map_or(16.0 / 9.0, |a| a.width as f32 / a.height.max(1) as f32);
        let apart = self.screen.window.is_some();
        let here = (!apart).then(|| {
            container(self.film_picture()).width(wide - 20.0).height(((wide - 20.0) / shape).clamp(80.0, 420.0))
        });
        let file = self.film_file().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
        let head = row![
            text(file.unwrap_or_default()).size(12).font(SANS).width(Fill),
            text(stamp(self.film_at(), about.map_or(25.0, |a| a.rate))).size(12).font(MONO).color(DIM()),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let mut does = row![].spacing(4);
        if self.screen.wrong.is_some() {
            does = does.push(small("Choose a film…", true, MINT(), Message::FilmPick));
        } else {
            does = does
                .push((!apart).then(|| {
                    small(if self.screen.big { "Smaller" } else { "Bigger" }, false, VIOLET(), Message::FilmBig)
                }))
                .push(small(
                    if apart { "Back in here" } else { "In its own window" },
                    apart,
                    VIOLET(),
                    Message::FilmWindow,
                ))
                .push(small("Start it at the playhead", false, VIOLET(), Message::FilmHere))
                .push(small("Bring in its sound", false, MINT(), Message::FilmBring))
                .push(crate::film::has_ffmpeg().then(|| {
                    let word = if self.screen.writing { "Saving…" } else { "Save it with this music…" };
                    small(word, self.screen.writing, MINT(), Message::FilmSave)
                }));
        }
        does = does.push(small("Take it away", false, ROSE(), Message::FilmGone));
        let all = column![head].spacing(8).push(here).push(does.wrap());
        Some(super::say::group("Film", container(all).padding(10).width(wide).height(Fill).style(panel)))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn moments_are_counted_as_films_are() {
        assert_eq!(super::stamp(0.0, 25.0), "00:00:00:00");
        assert_eq!(super::stamp(3723.48, 25.0), "01:02:03:12");
        assert_eq!(super::stamp(-4.0, 24.0), "00:00:00:00");
    }
}
