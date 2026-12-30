// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Finding sounds like one that's to hand (a file in Browse, a recording in the song, a drum of a kit), and
//! putting one of them in its place. How alike two are is worked out in `crate::alike`.

use iced::Alignment;
use iced::widget::{row, text};
use std::marker::Send;

use super::arrange::small;
use super::style::*;
use super::*;
use crate::alike::{self, Print};
use crate::library::Going;
use crate::model::Hears;

/// How many are listed.
const NEAREST: usize = 100;
/// How often the list is put in order again while there's more to listen to: not so often that nothing in
/// it can be clicked.
const SETTLE: Duration = Duration::from_secs(2);

/// A sound to find others like.
#[derive(Clone, Debug, PartialEq)]
pub enum Of {
    File(PathBuf),
    /// What a clip plays of its recording.
    Clip(u64),
    /// A drum of a kit: its track and key.
    Drum(u64, u8),
}

#[derive(Clone, Debug)]
pub enum AlikeDo {
    To(Of),
    /// It's been listened to.
    Known(Of, Result<Known, String>),
    /// So have all the others, or as many as there was time for.
    Listened,
    Stop,
    /// The sound they're like, to compare.
    Hear,
    Back,
    /// Put this one where the sound was: there only, or (true) wherever the song plays it.
    Use(PathBuf, bool),
    Ready(Of, PathBuf, bool, Result<Ready, String>),
}

/// A sound that's been listened to.
#[derive(Clone, Debug)]
pub struct Known {
    audio: Arc<Audio>,
    print: Print,
}

/// One that's to go in another's place.
#[derive(Clone, Debug)]
pub enum Ready {
    Recording {
        audio: Arc<Audio>,
        loud: f32,
        /// Its tempo, if it's a loop.
        tempo: Option<f64>,
    },
    Drum(Instrument),
}

/// What's being looked for.
pub struct Looking {
    of: Of,
    name: String,
    /// Its own file, which isn't listed.
    file: Option<PathBuf>,
    known: Option<Known>,
    /// The clip or drum that one of them could take the place of.
    place: Option<Of>,
    /// How far each of those picked is from it, in the same order.
    apart: Vec<f32>,
    settled: std::time::Instant,
}

/// Work that takes a while, away from the window.
fn aside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    then: impl Fn(Result<T, String>) -> AlikeDo + Send + 'static,
) -> Task<Message> {
    let work = async move { tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| Err(e.to_string())) };
    Task::perform(work, move |r| Message::Alike(then(r)))
}

/// A drum by itself, as its instrument plays it.
fn hit(inst: Instrument, key: u8, rate: f64) -> Vec<f32> {
    let mut s = Set { looping: false, ..Set::default() };
    let t = s.add_track("Drum", inst);
    // (A beat in: a kit's volume takes a moment to settle at the very start.)
    if let Some(c) = s.add_clip(t, 0.0, 2.0).and_then(|c| s.clip_mut(c)) {
        c.notes = vec![Note { key, start: 1.0, length: 0.5, velocity: 0.8, ..Default::default() }];
    }
    audio::bounce_on(1, &s, &Default::default(), rate, 2.0)
}

impl App {
    pub(super) fn alike(&mut self, what: AlikeDo) -> Task<Message> {
        match what {
            AlikeDo::To(of) => return self.look_for_alike(of),
            AlikeDo::Known(of, known) => return self.know_alike(of, known),
            AlikeDo::Listened => {
                self.listening = None;
                self.pick_samples();
                if std::mem::take(&mut self.listen_again) {
                    return self.listen_to_all();
                }
            }
            AlikeDo::Stop => {
                if let Some(g) = &self.listening {
                    g.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            AlikeDo::Hear => {
                if let Some(a) = self.alike.as_ref().and_then(|l| l.known.as_ref()).map(|k| k.audio.clone()) {
                    self.heard = None;
                    self.send(Command::Preview(Some(a)));
                }
            }
            AlikeDo::Back => self.leave_alike(),
            AlikeDo::Use(path, all) => return self.fetch_alike(path, all),
            AlikeDo::Ready(_, path, _, Err(e)) => {
                self.status = format!("Couldn't use {}: {e}", file_name(&path));
            }
            AlikeDo::Ready(Of::Clip(id), path, all, Ok(Ready::Recording { audio, loud, tempo })) => {
                return self.swap_recording(id, path, all, audio, loud, tempo);
            }
            AlikeDo::Ready(Of::Drum(track, key), path, _, Ok(Ready::Drum(inst))) => {
                self.swap_drum(track, key, &path, inst);
            }
            AlikeDo::Ready(..) => {}
        }
        Task::none()
    }

    /// No more of that: the sounds are listed as they were.
    pub(super) fn leave_alike(&mut self) {
        if self.alike.take().is_some() {
            let _ = self.alike(AlikeDo::Stop);
            self.pick_samples();
        }
    }

    fn look_for_alike(&mut self, of: Of) -> Task<Message> {
        let rate = self.rate;
        let known = move |x: Vec<f32>| {
            let print = Print::of(&x, 2, rate).ok_or("there's nothing to hear in it")?;
            Ok(Known { audio: Arc::new(Audio::new(x)), print })
        };
        // From one that was found to others like that: it's still for the same place.
        let kept = self.alike.as_ref().and_then(|l| l.place.clone());
        let (name, file, place, work): (_, _, _, Box<dyn FnOnce() -> Result<Known, String> + Send>) = match &of {
            Of::File(p) => {
                let from = p.clone();
                let read = move || {
                    let a = pool::load(&from, rate)?;
                    let print = Print::of(&a.data, 2, rate).ok_or("there's nothing to hear in it")?;
                    Ok(Known { audio: Arc::new(a), print })
                };
                (Hear::File(p.clone()).name(), Some(p.clone()), kept, Box::new(read))
            }
            Of::Clip(id) => {
                let Some((name, x)) = self.played_by(*id) else {
                    self.status = "That recording isn't loaded".into();
                    return Task::none();
                };
                let file = self.set.clip(*id).and_then(|(_, c)| self.sound_file(c.audio.as_ref()?.sound));
                (name, file, Some(of.clone()), Box::new(move || known(x)))
            }
            Of::Drum(track, key) => {
                let layer = self.drum_layer(*track, *key).and_then(|l| self.set.track(l));
                let Some(t) = layer.or_else(|| self.set.track(*track)) else { return Task::none() };
                let key = (*key as i32 + t.hears.map_or(0, |h| h.transpose as i32)).clamp(0, 127) as u8;
                let (inst, file) = (t.instrument.clone(), t.instrument.files().first().map(PathBuf::from));
                if matches!(inst, Instrument::Plugin { .. } | Instrument::Gear { .. }) {
                    self.status =
                        "Prismo can't listen to that drum by itself: a plugin or your own gear plays it".into();
                    return Task::none();
                }
                let name = self.drum_called(&of);
                (name, file, Some(of.clone()), Box::new(move || known(hit(inst, key, rate))))
            }
        };
        self.status = format!("Listening to {name}…");
        self.alike =
            Some(Looking { of: of.clone(), name, file, known: None, place, apart: vec![], settled: Instant::now() });
        (self.panel, self.tab, self.home) = (true, Tab::Browse, false);
        // Of all there are: they can be narrowed down from there.
        self.browse_shelf = "Samples".into();
        self.browse_query.clear();
        (self.sample_folder, self.sample_kind) = (None, None);
        self.pick_samples();
        let top = iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 };
        Task::batch([
            aside(work, move |k| AlikeDo::Known(of.clone(), k)),
            iced::widget::operation::scroll_to("browse-list", top),
        ])
    }

    fn know_alike(&mut self, of: Of, known: Result<Known, String>) -> Task<Message> {
        // Something else may have been asked for since.
        let Some(l) = self.alike.as_mut().filter(|l| l.of == of) else { return Task::none() };
        match known {
            Ok(k) => {
                l.known = Some(k);
                self.status = format!("Sounds like {}, the nearest first. Press Hear to try one", l.name);
            }
            Err(e) => {
                self.status = format!("Couldn't listen to {}: {e}", l.name);
                self.leave_alike();
                return Task::none();
            }
        }
        self.pick_samples();
        // (Once they've been found they're listened to: see `listen_to_all`.)
        if self.scanned { self.listen_to_all() } else { self.update(Message::BrowseScan) }
    }

    /// Listen to every sound there is that hasn't been, if there's one to find others like. It goes on
    /// while the window does.
    pub(super) fn listen_to_all(&mut self) -> Task<Message> {
        let Some(l) = self.alike.as_ref().filter(|l| l.known.is_some()) else { return Task::none() };
        if let Some(going) = &self.listening {
            // There are others now, or others that are likelier: it begins again, with what's left.
            going.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            self.listen_again = true;
            return Task::none();
        }
        if self.samples.is_empty() {
            return Task::none();
        }
        // Those called the same sort of thing first: they're the likeliest.
        let name = l.file.clone().unwrap_or_else(|| PathBuf::from(&l.name));
        let kind = crate::shelf::Found::new(name).kind;
        let (first, rest): (Vec<_>, Vec<_>) = self.samples.iter().partition(|f| kind.is_some() && f.kind == kind);
        let files = first.into_iter().chain(rest).map(|f| f.path.clone()).collect();
        let (going, ears) = (Arc::new(Going::default()), self.ears.clone());
        self.listening = Some(going.clone());
        let work = move || {
            ears.listen(files, &going);
            Ok(())
        };
        aside(work, |_| AlikeDo::Listened)
    }

    /// Those listened to since are put among the rest, now and then.
    pub(super) fn settle_alike(&mut self) {
        if self.listening.is_some() && self.alike.as_ref().is_some_and(|l| l.settled.elapsed() > SETTLE) {
            self.pick_samples();
        }
    }

    /// Of these sounds (by number), the nearest to the one that's looked for, and how many there are.
    pub(super) fn nearest(&mut self, all: Vec<usize>) -> (Vec<usize>, usize) {
        let Some(l) = &mut self.alike else { return (vec![], 0) };
        l.settled = Instant::now();
        l.apart.clear();
        let Some(known) = &l.known else { return (vec![], 0) };
        let paths = all.iter().map(|i| self.samples[*i].path.as_path());
        let apart = self.ears.apart(&known.print, paths);
        let mut near: Vec<(f32, usize)> = (apart.into_iter().zip(all))
            .filter(|(_, i)| l.file.as_ref() != Some(&self.samples[*i].path))
            .filter_map(|(a, i)| Some((a?, i)))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let of = near.len();
        near.truncate(NEAREST);
        l.apart = near.iter().map(|n| n.0).collect();
        (near.into_iter().map(|n| n.1).collect(), of)
    }

    // ---- putting one in its place

    /// What a drum's called, in a kit's own words.
    fn drum_called(&self, of: &Of) -> String {
        let Of::Drum(track, key) = of else { return String::new() };
        let layer = self.drum_layer(*track, *key).and_then(|l| self.set.track(l)).map(|l| l.name.clone());
        layer.or_else(|| crate::drums::name(*key).map(Into::into)).unwrap_or_else(|| "Drum".into())
    }

    fn sound_file(&self, sound: u64) -> Option<PathBuf> {
        Some(files::resolve(&self.folder(), &self.set.sound(sound)?.path))
    }

    /// The clips that play what this one does: the same recording, from the same place in it.
    fn plays_the_same(&self, clip: u64) -> Vec<u64> {
        let Some(part) = self.set.clip(clip).and_then(|(_, c)| c.audio.as_ref()) else { return vec![] };
        // (By its file: it's a sound of its own each time it's brought in.)
        let file = |sound| self.set.sound(sound).map(|s| s.path.as_str());
        let its = file(part.sound);
        let same = |c: &&Clip| {
            c.audio.as_ref().is_some_and(|a| {
                (a.sound == part.sound || its.is_some() && file(a.sound) == its)
                    && (a.offset - part.offset).abs() < 1e-3
            })
        };
        let clips = self.set.tracks.iter().flat_map(|t| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)));
        clips.filter(same).map(|c| c.id).collect()
    }

    fn fetch_alike(&mut self, path: PathBuf, all: bool) -> Task<Message> {
        let Some(place) = self.alike.as_ref().and_then(|l| l.place.clone()) else { return Task::none() };
        let (rate, from, to) = (self.rate, path.clone(), place.clone());
        self.heard = None;
        self.send(Command::Preview(None));
        let work: Box<dyn FnOnce() -> Result<Ready, String> + Send> = match place {
            Of::File(_) => return Task::none(),
            Of::Clip(_) => Box::new(move || {
                let a = pool::load(&from, rate)?;
                let name = Hear::File(from).name();
                let tempo = crate::tempo::of_loop(&name, &a.data, rate).map(|t| t.0);
                Ok(Ready::Recording { loud: alike::loud(&a.data, 2, rate), audio: Arc::new(a), tempo })
            }),
            Of::Drum(track, key) => {
                let layer = self.drum_layer(track, key).and_then(|l| self.set.track(l));
                let Some(t) = layer.or_else(|| self.set.track(track)) else { return Task::none() };
                let (was, on) = (t.instrument.clone(), key as i32 + t.hears.map_or(0, |h| h.transpose as i32));
                Box::new(move || {
                    // (Read here first, so what's wrong with it is known.)
                    let _kept = crate::mine::recording(&from.to_string_lossy(), rate as f32)?;
                    let mut inst = crate::mine::from_recording(&Hear::File(from.clone()).name(), &from, None);
                    // In one piece, played to its end however short the note: a drum isn't held.
                    if let Instrument::Sampler { sample: Some(r), .. } = &mut inst {
                        r.chops = vec![0.0];
                    }
                    // As loud as the drum it's instead of.
                    let old = alike::loud(&hit(was, on.clamp(0, 127) as u8, rate), 2, rate);
                    let new = alike::loud(&hit(inst.clone(), crate::mine::FIRST, rate), 2, rate);
                    if old > -60.0 && new > -60.0 {
                        inst.set_value("volume", (old - new).clamp(-24.0, 12.0));
                    }
                    Ok(Ready::Drum(inst))
                })
            }
        };
        aside(work, move |r| AlikeDo::Ready(to.clone(), path.clone(), all, r))
    }

    fn swap_recording(
        &mut self,
        id: u64,
        path: PathBuf,
        all: bool,
        audio: Arc<Audio>,
        loud: f32,
        tempo: Option<f64>,
    ) -> Task<Message> {
        let clips = if all { self.plays_the_same(id) } else { vec![id] };
        let Some(old) = self.set.clip(id).and_then(|(_, c)| c.audio.as_ref()).map(|a| a.sound) else {
            self.status = "The clip it was for isn't there any more".into();
            return Task::none();
        };
        let louder = self.played_by(id).map_or(0.0, |(_, x)| alike::loud(&x, 2, self.rate) - loud);
        let old_name = self.set.sound(old).map(|s| s.name.clone());
        let old_secs = self.pool.sounds.get(&old).map_or(0.0, |a| a.frames as f64 / self.rate);
        let (name, secs) = (Hear::File(path.clone()).name(), audio.frames as f64 / self.rate);
        let base = self.folder();
        let there = self.set.sounds.iter().find(|s| files::resolve(&base, &s.path) == path).map(|s| s.id);
        let mut sound = 0;
        self.edit(|s| {
            sound = there.unwrap_or_else(|| {
                let id = s.new_id();
                let stored = path.strip_prefix(&base).ok().filter(|_| !base.as_os_str().is_empty()).unwrap_or(&path);
                s.sounds.push(Sound { id, name: name.clone(), path: stored.to_string_lossy().into_owned() });
                id
            });
            for id in &clips {
                let Some((t, c)) = s.clip(*id) else { continue };
                let Some(part) = &c.audio else { continue };
                let end = crate::stretch::sound_at(s, c, part, c.length);
                // One that was let ring to its end still is, as far as what's next on its track.
                let rang = part.warp.is_none()
                    && c.looped.is_none()
                    && if part.reverse { end <= 0.01 } else { end >= old_secs - 0.01 };
                let long = if rang {
                    let secs = secs / 2f64.powf(part.transpose as f64 / 12.0);
                    let to = time::beat_at(s, time::seconds(s, c.start) + secs);
                    let next = t.clips.iter().map(|x| x.start).filter(|x| *x > c.start + 1e-6);
                    let in_song = t.clips.iter().any(|x| x.id == *id);
                    (next.filter(|_| in_song).fold(to, f64::min) - c.start).max(1.0 / 64.0)
                } else {
                    c.length
                };
                let Some(c) = s.clip_mut(*id) else { continue };
                c.length = long;
                if old_name.as_ref() == Some(&c.name) {
                    c.name = name.clone();
                }
                if let Some(a) = &mut c.audio {
                    a.sound = sound;
                    a.offset = if a.reverse { secs } else { 0.0 };
                    a.gain = (a.gain + louder).clamp(-36.0, 12.0);
                    a.pins.clear();
                    // In time with the song if the last one was, so long as it has a beat of its own.
                    a.warp = a.warp.and(tempo);
                }
            }
        });
        // (A number that was used before Undo isn't that sound any more.)
        if there.is_none() || !self.pool.sounds.contains_key(&sound) {
            self.pool.sounds.insert(sound, audio);
            self.pool.variants.retain(|v, _| v.sound != sound);
        }
        self.send_pool();
        self.status = match clips.len() {
            1 => format!("{name} plays there now. Try another, or go back with Undo"),
            n => format!("{name} plays in all {n} places now. Try another, or go back with Undo"),
        };
        self.make_variants()
    }

    fn swap_drum(&mut self, track: u64, key: u8, path: &Path, inst: Instrument) {
        if self.set.track(track).is_none() {
            self.status = "The drums it was for aren't there any more".into();
            return;
        }
        let name = Hear::File(path.to_path_buf()).name();
        let layer = self.drum_layer(track, key);
        let transpose = crate::mine::FIRST as i8 - key as i8;
        let hears = Hears { low: key, high: key, transpose, instead: true, ..Hears::all_of(track) };
        self.edit(|s| {
            let id = layer.or_else(|| s.add_layer(track, &name, inst.clone(), hears));
            if let Some(l) = id.and_then(|l| s.track_mut(l)) {
                (l.instrument, l.hears, l.mine, l.name) = (inst, Some(hears), None, name.clone());
            }
        });
        self.after_history();
        self.sound_note(track, key);
        let drum = crate::drums::name(key).unwrap_or("drum").to_lowercase();
        self.status = format!("{name} is the {drum} now. Try another, or go back with Undo");
    }

    // ---- in Browse

    /// Whether what's listed is what sounds like something.
    pub(super) fn looks_alike(&self) -> bool {
        self.browse_shelf == "Samples" && self.alike.is_some()
    }

    /// Under the list: how many there were to choose from.
    pub(super) fn how_many_alike(&self) -> String {
        match (self.picked.len(), self.picked_of) {
            _ if self.alike.as_ref().is_some_and(|l| l.known.is_none()) => "Listening to it first…".into(),
            (0, _) if self.listening.is_some() => "They're listed here as they're listened to.".into(),
            (0, _) => "There's nothing here to choose from yet. Add a folder of sounds, or make Prismo's own.".into(),
            (n, of) if of > n => format!("The nearest {n}, of {of} sounds."),
            (_, of) => format!("All {of} of the sounds here, the nearest first."),
        }
    }

    /// How like the one that's looked for each of those listed is, in words.
    pub(super) fn likeness(&self, i: usize) -> Option<&'static str> {
        self.alike.as_ref().filter(|_| self.looks_alike())?.apart.get(i).map(|a| alike::words(*a))
    }

    /// Where one of those listed could go instead of the sound it's like.
    pub(super) fn instead<'a>(&'a self, path: &Path) -> Vec<Element<'a, Message>> {
        let put =
            |words: String, color, all| small(words, false, color, Message::Alike(AlikeDo::Use(path.into(), all)));
        match self.alike.as_ref().filter(|_| self.looks_alike()).and_then(|l| l.place.as_ref()) {
            Some(Of::Clip(id)) if self.set.clip(*id).is_some() => {
                let all = self.plays_the_same(*id).len();
                let everywhere = (all > 1).then(|| put(format!("In all {all}"), AMBER(), true));
                std::iter::once(put("Use instead".into(), AMBER(), false)).chain(everywhere).collect()
            }
            Some(Of::Drum(track, key)) if self.set.track(*track).is_some() => {
                let drum = crate::drums::name(*key).unwrap_or("drum").to_lowercase();
                vec![put(format!("Use as the {drum}"), AMBER(), false)]
            }
            _ => vec![],
        }
    }

    /// Over the list: what they're like, and how far the listening has got.
    pub(super) fn alike_line(&self) -> Option<Element<'_, Message>> {
        use std::sync::atomic::Ordering::Relaxed;
        let l = self.alike.as_ref()?;
        let does = |d: AlikeDo| Message::Alike(d);
        let mut line = row![
            text(format!("Sounds like {}", l.name)).size(12).font(SANS).color(AMBER()),
            l.known.is_some().then(|| small("Hear it", false, AMBER(), does(AlikeDo::Hear))),
            small("Back to every sound", false, VIOLET(), does(AlikeDo::Back)),
        ];
        if let Some(going) = &self.listening {
            let (done, of) = (going.done.load(Relaxed), going.of.load(Relaxed));
            if of > 0 {
                line = line
                    .push(text(format!("Listening: {done} of {of}")).size(12).font(SANS).color(MINT()))
                    .push(iced::widget::progress_bar(0.0..=of as f32, done as f32).length(160).girth(4))
                    .push(small("Stop", false, ROSE(), does(AlikeDo::Stop)))
                    .push(dim("Only this once. You can go on working."));
            }
        }
        Some(line.spacing(8).align_y(Alignment::Center).into())
    }
}
