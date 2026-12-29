// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The grid of clips to play from.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn squares_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Launch(i) => self.launch_marker(i),
            // MIDI input
            Message::GridPress(c) => self.grid_press(c),
            Message::GridRelease => self.grid_release(),
            Message::GridScene(r) => self.grid_scene(r),
            Message::GridStop(t) => self.grid_stop(t),
            Message::GridSong => {
                self.send(Command::Grid(audio::Grid::Song));
                self.status = "Every track plays the song again".into();
            }
            Message::GridChoose(t, r) => self.grid_choose(t, r),
            Message::GridAdd(t, r) => self.grid_add(t, r),
            Message::GridTake(t, r) => self.take_into(t, r, false),
            Message::GridMove { clip, track, row, copy } => self.grid_move(clip, track, row, copy),
            Message::GridWait(w) => self.edit(|s| s.wait = w),
            Message::Launching(c, l) => self.set_launch_timing(c, l),
            Message::GridFromSong => self.grid_from_song(),
            Message::ClipToGrid(c) => self.clip_to_grid(c),
            Message::GridToSong(c) => self.grid_to_song(c),
            Message::AddScene => self.edit(|s| {
                s.add_scene();
            }),
            Message::SceneRename(s) => return self.grid_rename(s),
            Message::SceneName(id, n) => self.name_scene(id, n),
            Message::SceneDelete(r) => self.delete_scene(r),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn launch_marker(&mut self, i: usize) {
        if let Some(m) = self.set.markers.get(i).cloned() {
            let b = m.beat;
            let going = self.playing;
            if !going {
                self.playing = true;
                self.playhead = b;
            }
            self.send(Command::Launch(b));
            self.status = if going {
                format!("Going to “{}” when this bar's done", m.name)
            } else {
                format!("Playing from {}", m.name)
            };
        }
    }

    fn set_launch_timing(&mut self, c: u64, l: crate::model::Launching) {
        self.edit(|s| {
            if let Some(x) = s.slot_mut(c) {
                x.launch = l;
            }
        });
    }

    fn name_scene(&mut self, id: u64, n: String) {
        self.gesture(|s| {
            if let Some(x) = s.scenes.iter_mut().find(|x| x.id == id) {
                x.name = n;
            }
        });
    }

    fn delete_scene(&mut self, r: usize) {
        self.edit(|s| {
            if r < s.scenes.len() {
                let id = s.scenes.remove(r).id;
                for t in &mut s.tracks {
                    t.slots.retain(|x| x.scene != id);
                }
            }
        });
        self.after_history();
    }
}
