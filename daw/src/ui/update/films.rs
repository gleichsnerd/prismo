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
            Message::FilmHere => {
                let at = self.playhead;
                self.edit(|s| {
                    if let Some(f) = &mut s.film {
                        f.start = at;
                    }
                });
            }
            Message::FilmBring => return self.film_sound(),
            Message::FilmSound(start, p, a) => {
                // (as it is, at the film's own pace)
                let was = std::mem::replace(&mut self.playhead, start);
                self.own_sound = true;
                self.add_audio_files(vec![(p, a)]);
                self.own_sound = false;
                self.playhead = was;
                return self.make_variants();
            }
            Message::FilmSave if self.screen.writing => {}
            Message::FilmSave => return self.film_save(),
            Message::FilmSaved(done) => {
                self.screen.writing = false;
                match done {
                    Some(Ok(p)) => self.made_file("Saved the film", p),
                    Some(Err(e)) => self.status = format!("Couldn't save the film: {e}"),
                    None => {}
                }
            }
            Message::FilmGone => {
                self.edit(|s| s.film = None);
                if let Some(w) = self.screen.window.take() {
                    return Task::batch([iced::window::close(w), self.film_look()]);
                }
                return self.film_look();
            }
            other => elsewhere(&other),
        }
        Task::none()
    }
}
