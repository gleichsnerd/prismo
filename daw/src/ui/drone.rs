// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Recordings of one's own in a drone: any of its layers can play any of the four it takes.

use iced::Alignment;
use iced::widget::tooltip::Position;
use iced::widget::{row, text};

use super::arrange::small;
use super::say::pick_list;
use super::style::*;
use super::tips::tip;
use super::*;
use crate::model::{Given, Track};
use crate::models::{LAYERS, RECORDING, layer_plays};

/// What's done with a drone's recordings, each by its number (from 1).
#[derive(Clone, Debug)]
pub enum DroneDo {
    /// Choose a file for one, or for one more.
    Pick(Option<u8>),
    File(Option<u8>, PathBuf),
    /// A file that's been read, and its name.
    Read(Option<u8>, String, Result<Arc<Audio>, String>),
    /// The note one sounds.
    Note(u8, u8),
    Take(u8),
}

/// What a recording's called: its file, without the ending.
pub(super) fn called(path: &str) -> String {
    let name = crate::lost::name(path);
    name.rsplit_once('.').map_or(name, |n| n.0).to_string()
}

/// The layer to play a new recording: one that's waiting for it, or the first that's silent.
fn layer_for(inst: &Instrument, n: u8) -> Option<usize> {
    let at = |id: String| {
        let p = crate::params::instrument(inst).iter().find(|p| p.id == id);
        p.map_or(0.0, |p| inst.at(&id, p.def))
    };
    let waiting = (1..=LAYERS).find(|l| layer_plays(inst, *l) == Some(n));
    waiting
        .or_else(|| (1..=LAYERS).find(|l| at(format!("s{l}_type")).round() == 0.0 || at(format!("s{l}_level")) < 0.001))
}

impl App {
    pub(super) fn drone(&mut self, id: u64, what: DroneDo) -> Task<Message> {
        match what {
            DroneDo::Pick(n) => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"])
                        .pick_file(),
                    move |f| f.map_or(Message::Noop, |f| Message::Drone(id, DroneDo::File(n, f.path().to_path_buf()))),
                );
            }
            DroneDo::File(n, p) => {
                let (rate, name) = (self.rate, called(&p.to_string_lossy()));
                self.heard = None;
                self.send(Command::Preview(None));
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || pool::load(&p, rate).map(Arc::new))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |a| Message::Drone(id, DroneDo::Read(n, name.clone(), a)),
                );
            }
            DroneDo::Read(n, name, Ok(a)) => self.give_drone(id, n, &name, &a.data),
            DroneDo::Read(_, name, Err(e)) => self.status = format!("Couldn't read {name}: {e}"),
            DroneDo::Note(n, key) => {
                self.edit(|s| {
                    let given = s.track_mut(id).and_then(|t| t.instrument.given_mut());
                    if let Some(g) = given.into_iter().flatten().find(|g| g.n == n) {
                        // How far it is from a note is still so.
                        g.note = key as f32 + (g.note - g.note.round());
                    }
                });
                self.try_sound(id);
            }
            DroneDo::Take(n) => self.edit(|s| {
                let Some(t) = s.track_mut(id) else { return };
                for l in (1..=LAYERS).filter(|l| layer_plays(&t.instrument, *l) == Some(n)).collect::<Vec<_>>() {
                    t.instrument.set_value(&format!("s{l}_type"), 0.0);
                }
                if let Some(given) = t.instrument.given_mut() {
                    given.retain(|g| g.n != n);
                }
            }),
        }
        Task::none()
    }

    /// A recording into a drone, in place of its nth or as one more, and a layer to play it.
    fn give_drone(&mut self, id: u64, n: Option<u8>, name: &str, audio: &[f32]) {
        let Some(t) = self.set.track(id) else { return };
        let (given, takes) = t.instrument.given();
        // One a layer's waiting for, or else the first there's none of.
        let free = |n: &u8| !given.iter().any(|g| g.n == *n);
        let waits = || (1..=LAYERS).filter_map(|l| layer_plays(&t.instrument, l)).find(free);
        let Some(n) = n.or_else(waits).or_else(|| (1..=takes as u8).find(free)) else {
            self.status = format!("It has {takes} recordings, which is all it takes. Take one out first");
            return;
        };
        let long = audio.len() as f64 / 2.0 / self.rate > crate::mine::LONGEST_DRONE;
        let Some((audio, heard)) = crate::mine::prepare_up_to(crate::mine::LONGEST_DRONE, audio, self.rate) else {
            self.status = "There's nothing to hear in it".into();
            return;
        };
        let layer = layer_for(&t.instrument, n);
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, name);
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| pool::write_wav(&path, &audio, self.rate as u32))
        {
            self.status = format!("Couldn't write its recording: {e}");
            return;
        }
        let note = crate::mine::which_note(name, heard);
        let new = Given { n, path: path.to_string_lossy().into_owned(), note };
        self.track = Some(id);
        self.edit(|s| {
            let Some(inst) = s.track_mut(id).map(|t| &mut t.instrument) else { return };
            if let Some(given) = inst.given_mut() {
                given.retain(|g| g.n != n);
                given.push(new);
                given.sort_by_key(|g| g.n);
            }
            if let Some(l) = layer {
                inst.set_value(&format!("s{l}_type"), RECORDING + n as f32 - 1.0);
                if inst.at(&format!("s{l}_level"), 0.5) < 0.001 {
                    inst.set_value(&format!("s{l}_level"), 0.5);
                }
            }
        });
        let cut = if long { format!(" (its first {:.0} seconds)", crate::mine::LONGEST_DRONE) } else { String::new() };
        self.status = match layer {
            Some(l) => format!("Layer {l} plays {name}{cut} now, for as long as a key's held"),
            None => format!("{name}{cut} is recording {n}. Every layer's in use: set one to Recording {n} to hear it"),
        };
        self.try_sound(id);
    }

    /// The recordings a drone has, and one more.
    pub(super) fn drone_line<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let id = t.id;
        let (given, takes) = t.instrument.given();
        let say = move |d| Message::Drone(id, d);
        let mut r = row![dim("Your recordings")].spacing(6).align_y(Alignment::Center);
        for g in given {
            let n = g.n;
            let notes: Vec<String> = (0..=127).map(roll::key_name).collect();
            let now = roll::key_name(g.note.round().clamp(0.0, 127.0) as u8);
            let name = widgets::short(&called(&g.path));
            r = r.push(
                row![
                    text(n.to_string()).size(11).font(MONO).color(AMBER()),
                    small(name, false, VIOLET(), say(DroneDo::Pick(Some(n)))),
                    tip(
                        pick_list(notes, Some(now), move |k| {
                            let k = (0..=127).find(|x| roll::key_name(*x) == k).unwrap_or(60);
                            say(DroneDo::Note(n, k))
                        })
                        .named("Its note")
                        .text_size(11)
                        .padding([4, 5])
                        .menu_height(260)
                        .style(picker),
                        "The note the recording sounds. If it plays out of tune with the song, change this",
                        "",
                        Position::Top,
                    ),
                    small("x", false, ROSE(), say(DroneDo::Take(n))),
                ]
                .spacing(3)
                .align_y(Alignment::Center),
            );
        }
        if given.len() < takes {
            let words = if given.is_empty() { "Add a recording…" } else { "Add…" };
            r = r.push(small(words, false, MINT(), say(DroneDo::Pick(None))));
        }
        // A layer may be set to one there isn't.
        let waits = (1..=LAYERS).find_map(|l| {
            let n = layer_plays(&t.instrument, l)?;
            (!given.iter().any(|g| g.n == n)).then(|| format!("Layer {l} is silent till there's a recording {n}"))
        });
        r.push(waits.map(|w| text(w).size(11).font(SANS).color(AMBER()))).into()
    }
}
