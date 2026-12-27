// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A film to make music to.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn films_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::FilmPick => return self.film_pick(),
            Message::FilmFile(p) => {
                self.film_put(p);
                return self.film_look();
            }
            Message::FilmOpened(of, r) => self.film_opened(of, r),
            Message::FilmLook => return self.film_look(),
            Message::FilmBig => self.screen.big = !self.screen.big,
            Message::FilmWindow => return self.film_window(),
            Message::FilmHere => self.put_film_here(),
            Message::FilmBring => return self.film_sound(),
            Message::FilmSound(start, p, a) => return self.add_film_sound(start, p, a),
            Message::FilmSave if self.screen.writing => {}
            Message::FilmSave => return self.film_save(),
            Message::FilmSaved(done) => self.film_was_saved(done),
            Message::FilmGone => return self.film_window_closed(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn put_film_here(&mut self) {
        let at = self.playhead;
        self.edit(|s| {
            if let Some(f) = &mut s.film {
                f.start = at;
            }
        });
    }

    fn add_film_sound(&mut self, start: f64, p: PathBuf, a: Result<Arc<Audio>, String>) -> Task<Message> {
        // As it is, at the film's own pace.
        let was = std::mem::replace(&mut self.playhead, start);
        self.own_sound = true;
        self.add_audio_files(vec![(p, a)]);
        self.own_sound = false;
        self.playhead = was;
        self.make_variants()
    }

    fn film_was_saved(&mut self, done: Option<Result<PathBuf, String>>) {
        self.screen.writing = false;
        match done {
            Some(Ok(p)) => self.made_file("Saved the film", p),
            Some(Err(e)) => self.status = format!("Couldn't save the film: {e}"),
            None => {}
        }
    }

    fn film_window_closed(&mut self) -> Task<Message> {
        self.edit(|s| s.film = None);
        if let Some(w) = self.screen.window.take() {
            return Task::batch([iced::window::close(w), self.film_look()]);
        }
        self.film_look()
    }
}
