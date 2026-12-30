// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A room of one's own for Convolution: choosing the recording of it, and what its card shows of it.

use iced::Alignment;
use iced::widget::{column, row, text};

use super::arrange::small;
use super::style::*;
use super::*;
use crate::model::Device;
use crate::params::ParamSpec;
use crate::rooms;

/// What's done with the room a Convolution plays through.
#[derive(Clone, Debug)]
pub enum RoomDo {
    /// Choose a file.
    Pick,
    File(PathBuf),
    /// A file that's been read.
    Read(PathBuf, Result<Arc<Audio>, String>),
    Leave,
}

/// Whether a knob does nothing till there's a room: without one the effect is a plain reverb.
pub(super) fn needs_room(d: &Device, p: &ParamSpec) -> bool {
    d.kind == "convolve" && d.room.is_none() && matches!(p.label.as_str(), "Length" | "Low cut" | "High cut")
}

impl App {
    pub(super) fn room(&mut self, id: u64, what: RoomDo) -> Task<Message> {
        match what {
            RoomDo::Pick => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a"])
                        .pick_file(),
                    move |f| f.map_or(Message::Noop, |f| Message::Room(id, RoomDo::File(f.path().to_path_buf()))),
                );
            }
            RoomDo::File(p) => {
                let (rate, path) = (self.rate, p.clone());
                self.heard = None;
                self.send(Command::Preview(None));
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || rooms::read(&path.to_string_lossy(), rate))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |a| Message::Room(id, RoomDo::Read(p.clone(), a)),
                );
            }
            RoomDo::Read(p, a) => {
                let path = p.to_string_lossy().into_owned();
                let name = rooms::called(&path);
                if let Err(e) = a {
                    self.status = format!("Couldn't read {name}: {e}");
                    return Task::none();
                }
                self.edit(|s| {
                    if let Some(d) = s.device_mut(id) {
                        d.set_room(Some(path));
                    }
                });
                self.status = format!("Convolution sounds like {name} now. Turn Mix for more of it, or less");
            }
            RoomDo::Leave => {
                self.edit(|s| {
                    if let Some(d) = s.device_mut(id) {
                        d.set_room(None);
                    }
                });
                self.status = "Took the room out. Undo brings it back".into();
            }
        }
        Task::none()
    }

    /// The chosen track's Convolution, if it has one: the first, of several.
    pub(super) fn convolution(&self) -> Option<u64> {
        let t = self.track.and_then(|t| self.set.track(t))?;
        t.devices.iter().find(|d| d.kind == "convolve").map(|d| d.id)
    }

    /// Have those whose room is another now made again, and read the rooms there are.
    pub(super) fn rooms_changed(&mut self) {
        let mut now = HashMap::new();
        for d in self.set.all_tracks().flat_map(|t| &t.devices).filter(|d| d.kind == "convolve") {
            if self.rooms.get(&d.id) != Some(&d.room) {
                self.sent_devices.remove(&d.id);
                // (If it can't be, its card says so.)
                let _ = d.room.as_ref().map(|p| rooms::read(p, self.rate));
            }
            now.insert(d.id, d.room.clone());
        }
        self.rooms = now;
    }

    /// The room on a Convolution's card: its shape, how long it rings, and another in its place.
    pub(super) fn room_face<'a>(&self, d: &Device, color: iced::Color) -> Element<'a, Message> {
        let id = d.id;
        let pick = |words: String, lit: bool| small(words, lit, MINT(), Message::Room(id, RoomDo::Pick));
        let Some(path) = &d.room else {
            return column![
                pick("Choose a room…".into(), true),
                dim("Clap in a room and record it, or use an impulse response. Till then this is a plain reverb"),
            ]
            .spacing(5)
            .into();
        };
        let audio = rooms::seen(path, self.rate);
        let long = audio.as_ref().map(|a| dim(format!("rings for {:.1} s", a.frames as f64 / self.rate)));
        let head = row![
            pick(widgets::short(&rooms::called(path)), false),
            long,
            iced::widget::Space::new().width(Fill),
            small("x", false, ROSE(), Message::Room(id, RoomDo::Leave)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let shape: Element<'_, Message> = match audio {
            Some(audio) => {
                iced::widget::canvas(widgets::Wave { audio, at: Some(1.0), color }).width(Fill).height(34).into()
            }
            None => text("Its recording can't be found, so this is a plain reverb for now")
                .size(11)
                .font(SANS)
                .color(AMBER())
                .into(),
        };
        column![head, shape].spacing(5).into()
    }
}
