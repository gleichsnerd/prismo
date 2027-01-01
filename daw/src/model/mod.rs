// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The set: what a project is. Tracks, each with an instrument and a mixer strip, holding
//! clips of notes on a timeline measured in beats. Plain data: it saves as JSON
//! (docs/set-format.md), every edit is a new copy (so undo is a list of sets), and the audio
//! thread plays a shared, frozen copy.

mod clip;
mod device;
mod history;
mod instrument;
mod launch;
mod moving;
mod notes;
mod past;
mod patch;
#[cfg(test)]
mod tests;
mod track;

pub use clip::*;
pub use device::*;
pub use history::*;
pub use instrument::*;
pub use launch::*;
pub use moving::*;
pub use notes::*;
pub use past::*;
pub use track::*;

use serde::{Deserialize, Serialize};

pub const FORMAT_VERSION: u32 = 3;

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

fn one_f32() -> f32 {
    1.0
}

fn nothing(x: &f32) -> bool {
    *x == 0.0
}

fn is_one(x: &f32) -> bool {
    *x >= 1.0
}

/// A tempo from a beat on (the set's tempo before the first).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TempoChange {
    pub beat: f64,
    pub bpm: f64,
    /// The tempo gets there little by little from the change before (or the start).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
}

/// A time signature from a bar on (counted from 0).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeterChange {
    pub bar: u32,
    pub num: u32,
    pub den: u32,
}

/// A film to make music to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Film {
    /// Its file, from the project's folder or whole.
    pub path: String,
    /// The beat it begins on.
    pub start: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub beat: f64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    pub id: u64,
    pub name: String,
    /// Where it lives (relative to the set's folder when it's under it).
    pub path: String,
}

impl Sound {
    /// Whether it was recorded here, by the name its file was given (its track, and when): what's been
    /// brought in is for playing with. (Asked while playing, so nothing's made to find out.)
    pub fn recorded_here(&self) -> bool {
        let file = self.path.rsplit(['/', '\\']).next().unwrap_or_default();
        let stem = file.rsplit_once('.').map_or(file, |f| f.0);
        self.name.ends_with(" take") && stem.split('-').any(|p| p.len() >= 10 && p.bytes().all(|b| b.is_ascii_digit()))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub version: u32,
    pub name: String,
    pub tempo: f64,
    /// Beats per bar before any meter change (the beat is a quarter note).
    pub beats_per_bar: u32,
    #[serde(default)]
    pub tempo_changes: Vec<TempoChange>,
    #[serde(default)]
    pub meters: Vec<MeterChange>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// How far the off-beat sixteenths of MIDI clips are pushed late: 0 straight, 1 a triplet feel.
    #[serde(default)]
    pub swing: f32,
    /// The loop, in beats, and whether it's on.
    pub loop_start: f64,
    pub loop_end: f64,
    pub looping: bool,
    pub metronome: bool,
    /// Bars counted in before recording starts.
    #[serde(default)]
    pub count_in: u32,
    /// Record only between the punch points (the loop's).
    #[serde(default)]
    pub punch: bool,
    pub tracks: Vec<Track>,
    /// The clip grid's rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<Scene>,
    /// When what's launched there starts.
    #[serde(default)]
    pub wait: Wait,
    /// The crossfader: -1 only the tracks on its left are heard, 1 only those on its right.
    #[serde(default, skip_serializing_if = "at_rest")]
    pub crossfade: f32,
    #[serde(default = "Set::default_master")]
    pub master: Track,
    #[serde(default)]
    pub sounds: Vec<Sound>,
    /// The next id for anything with one.
    pub next_id: u64,
    /// The grid edits snap to, in beats (0: off).
    #[serde(default = "one")]
    pub snap: f64,
    /// The set's Wish script.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub script: String,
    /// Mixes kept to go back to, or launch on the bar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snapshots: Vec<Snapshot>,
    /// Feels taken from clips and recordings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grooves: Vec<crate::groove::Groove>,
    /// What its keys are tuned to (none: twelve equal steps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning: Option<crate::tuning::Tuning>,
    /// A film the song's for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub film: Option<Film>,
    /// Sounds others share that its tracks record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network: Vec<Shared>,
    /// Controller knobs and faders, learned onto controls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mappings: Vec<Mapping>,
}

/// A controller's CC moving a control.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    /// 1 .. 16
    pub channel: u8,
    pub cc: u8,
    pub track: u64,
    pub target: Target,
}

/// A mix, kept: every track's fader, pan, mute, sends and devices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub name: String,
    pub tracks: Vec<SnapTrack>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapTrack {
    pub id: u64,
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    /// Each send's return and level.
    pub sends: Vec<(u64, f32)>,
    /// Each device: on, and its values.
    pub devices: Vec<(u64, bool, Vec<f32>)>,
}

fn at_rest(v: &f32) -> bool {
    *v == 0.0
}

impl Default for Set {
    fn default() -> Self {
        Set {
            version: FORMAT_VERSION,
            name: "Untitled".into(),
            tempo: 120.0,
            beats_per_bar: 4,
            tempo_changes: Vec::new(),
            meters: Vec::new(),
            markers: Vec::new(),
            swing: 0.0,
            loop_start: 0.0,
            loop_end: 16.0,
            looping: true,
            metronome: false,
            count_in: 0,
            punch: false,
            tracks: Vec::new(),
            scenes: Vec::new(),
            wait: Wait::Bar,
            crossfade: 0.0,
            master: Set::default_master(),
            sounds: Vec::new(),
            next_id: 1,
            snap: 1.0,
            script: String::new(),
            snapshots: Vec::new(),
            grooves: Vec::new(),
            tuning: None,
            film: None,
            network: vec![],
            mappings: Vec::new(),
        }
    }
}

/// The master's id: no other track has it (ids start at 1).
pub const MASTER: u64 = 0;

impl Set {
    fn default_master() -> Track {
        let mut m = Track::new(MASTER, "Master", Kind::Master, Instrument::kit(), 0);
        m.clips.clear();
        m
    }

    /// Every track, the master last.
    pub fn all_tracks(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter().chain(std::iter::once(&self.master))
    }

    pub fn all_tracks_mut(&mut self) -> impl Iterator<Item = &mut Track> {
        self.tracks.iter_mut().chain(std::iter::once(&mut self.master))
    }

    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn track(&self, id: u64) -> Option<&Track> {
        if id == MASTER {
            return Some(&self.master);
        }
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_mut(&mut self, id: u64) -> Option<&mut Track> {
        if id == MASTER {
            return Some(&mut self.master);
        }
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// A device anywhere in the set, and its track.
    pub fn device(&self, id: u64) -> Option<(&Track, &Device)> {
        self.all_tracks().find_map(|t| t.devices.iter().find(|d| d.id == id).map(|d| (t, d)))
    }

    pub fn device_mut(&mut self, id: u64) -> Option<&mut Device> {
        self.tracks
            .iter_mut()
            .chain(std::iter::once(&mut self.master))
            .find_map(|t| t.devices.iter_mut().find(|d| d.id == id))
    }

    pub fn sound(&self, id: u64) -> Option<&Sound> {
        self.sounds.iter().find(|s| s.id == id)
    }

    /// The tracks inside a group (directly).
    pub fn children(&self, group: u64) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| t.output == Some(group))
    }

    /// A track, the group it's in, the one that's in, and so on.
    pub fn up_from(&self, id: u64) -> impl Iterator<Item = &Track> {
        std::iter::successors(self.track(id), |t| t.output.and_then(|g| self.track(g))).take(64)
    }

    /// Whether a track is muted: itself, a group it's in, or the track it's a layer of.
    pub fn muted(&self, id: u64) -> bool {
        // A layer's silent with what it plays along with.
        let of = self.source(id).filter(|_| !self.track(id).is_some_and(|t| t.hears.is_some_and(|h| h.made)));
        self.up_from(id).any(|t| t.mute) || of.is_some_and(|s| s.mute)
    }

    /// Whether it's turned all the way down, the same way.
    pub fn turned_down(&self, id: u64) -> bool {
        self.up_from(id).any(|t| t.volume <= -59.5)
    }

    /// How deep in groups a track sits (0: plays into the master).
    pub fn depth(&self, id: u64) -> usize {
        if self.track(id).is_some_and(|t| t.kind == Kind::Return) {
            return 0;
        }
        let mut d = self.source(id).is_some() as usize;
        let mut at = self.track(id).and_then(|t| t.output);
        while let Some(g) = at {
            d += 1;
            if d > 64 {
                break;
            }
            at = self.track(g).and_then(|t| t.output);
        }
        d
    }

    /// The track a layer plays along with.
    pub fn source(&self, id: u64) -> Option<&Track> {
        let from = self.track(self.track(id)?.hears?.track)?;
        // One step only: a layer of a layer would be a riddle.
        (from.id != id && from.hears.is_none() && from.kind == Kind::Instrument).then_some(from)
    }

    /// The layers of a track.
    pub fn layers(&self, id: u64) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| self.source(t.id).is_some_and(|s| s.id == id))
    }

    /// Add a layer to a track, right under it: a track that plays along.
    pub fn add_layer(&mut self, of: u64, name: &str, instrument: Instrument, hears: Hears) -> Option<u64> {
        let i = self.tracks.iter().position(|t| t.id == of)?;
        let at = i + 1 + self.layers(of).count();
        let id = self.add_track(name, instrument);
        // It isn't the last, if there are shared effects.
        let new = self.tracks.iter().position(|t| t.id == id)?;
        let mut t = self.tracks.remove(new);
        t.hears = Some(hears);
        t.output = self.tracks[i].output;
        t.volume = self.tracks[i].volume;
        self.tracks.insert(at.min(self.tracks.len()), t);
        Some(id)
    }

    /// Add a track for one of the other outputs of a track's plugin, under it and those it has.
    pub fn add_out(&mut self, of: u64, k: u8, name: &str) -> Option<u64> {
        let of_it = |t: &Track| matches!(t.from, From::Out(x, _) if x == of);
        if self.tracks.iter().any(|t| t.from == From::Out(of, k)) {
            return None;
        }
        let i = self.tracks.iter().position(|t| t.id == of)?;
        let at = self.tracks.iter().rposition(of_it).unwrap_or(i).max(i) + 1;
        let id = self.add_track_of(name, Kind::Audio, Instrument::kit());
        let was = self.tracks.iter().position(|t| t.id == id)?;
        let mut t = self.tracks.remove(was);
        t.from = From::Out(of, k);
        (t.output, t.color) = (self.tracks[i].output, self.tracks[i].color);
        self.tracks.insert(at.min(self.tracks.len()), t);
        Some(id)
    }

    /// The track another's sound or notes come out of, within the same block: the one whose
    /// plugin it's an output of, or whose plugins make its notes.
    pub fn behind(&self, t: &Track) -> Option<u64> {
        match (t.kind, t.from, t.hears) {
            (Kind::Audio, From::Out(of, _), _) => {
                self.track(of).filter(|x| x.kind == Kind::Instrument && x.id != t.id).map(|x| x.id)
            }
            (Kind::Instrument, _, Some(h)) if h.made => self.source(t.id).map(|s| s.id),
            _ => None,
        }
    }

    /// Whether a group is folded shut above this track (it's hidden in the arrangement).
    pub fn hidden(&self, id: u64) -> bool {
        // A shared effect has its own place, under the rest, whatever it goes to.
        if self.track(id).is_some_and(|t| t.kind == Kind::Return) {
            return false;
        }
        let mut at = self.track(id).and_then(|t| t.output);
        let mut n = 0;
        while let Some(g) = at {
            let Some(t) = self.track(g) else { return false };
            if t.folded {
                return true;
            }
            at = t.output;
            n += 1;
            if n > 64 {
                break;
            }
        }
        false
    }

    /// The clip with this id, and the track it's on.
    pub fn clip(&self, id: u64) -> Option<(&Track, &Clip)> {
        self.tracks
            .iter()
            .find_map(|t| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).find(|c| c.id == id).map(|c| (t, c)))
    }

    pub fn clip_mut(&mut self, id: u64) -> Option<&mut Clip> {
        self.tracks
            .iter_mut()
            .find_map(|t| t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)).find(|c| c.id == id))
    }

    /// The grid's slot with this clip, and its track.
    pub fn slot(&self, clip: u64) -> Option<(&Track, &Slot)> {
        self.tracks.iter().find_map(|t| t.slots.iter().find(|s| s.clip.id == clip).map(|s| (t, s)))
    }

    pub fn slot_mut(&mut self, clip: u64) -> Option<&mut Slot> {
        self.tracks.iter_mut().find_map(|t| t.slots.iter_mut().find(|s| s.clip.id == clip))
    }

    /// Where in the grid's rows a scene is.
    pub fn scene_at(&self, scene: u64) -> Option<usize> {
        self.scenes.iter().position(|s| s.id == scene)
    }

    /// Another row for the grid.
    pub fn add_scene(&mut self) -> u64 {
        let id = self.new_id();
        let n = self.scenes.len() + 1;
        self.scenes.push(Scene { id, name: format!("Scene {n}") });
        id
    }

    /// Put a clip in the grid, in place of what's there.
    pub fn put_in_slot(&mut self, track: u64, scene: u64, clip: Clip) {
        if let Some(t) = self.track_mut(track) {
            t.slots.retain(|s| s.scene != scene);
            t.slots.push(Slot { scene, clip, launch: Launching::default() });
        }
    }

    /// The line of the timeline's grid nearest a beat (the beat itself, if it's off).
    pub fn near(&self, beat: f64) -> f64 {
        if self.snap <= 0.0 { beat } else { (beat / self.snap).round() * self.snap }
    }

    /// How late a track's heard in all, in milliseconds: by its own, and those of the groups it's in.
    pub fn shift_of(&self, id: u64) -> f32 {
        let mut all = 0.0;
        let mut at = self.track(id);
        for _ in 0..64 {
            let Some(t) = at else { break };
            all += if t.can_shift() { t.shift } else { 0.0 };
            at = t.output.and_then(|g| self.track(g));
        }
        all.clamp(-2.0 * MOST_SHIFT, 2.0 * MOST_SHIFT)
    }

    /// The mix as it is now.
    pub fn snapshot(&self, name: &str) -> Snapshot {
        Snapshot {
            name: name.into(),
            tracks: self
                .all_tracks()
                .map(|t| SnapTrack {
                    id: t.id,
                    volume: t.volume,
                    pan: t.pan,
                    mute: t.mute,
                    sends: t.sends.iter().map(|s| (s.to, s.level)).collect(),
                    devices: t.devices.iter().map(|d| (d.id, d.on, d.params.clone())).collect(),
                })
                .collect(),
        }
    }

    /// Back to a kept mix (tracks and devices made since are left as they are).
    pub fn recall(&mut self, snap: &Snapshot) {
        for st in &snap.tracks {
            let t = if st.id == MASTER { Some(&mut self.master) } else { self.track_mut(st.id) };
            let Some(t) = t else { continue };
            t.volume = st.volume;
            t.pan = st.pan;
            t.mute = st.mute;
            for (to, level) in &st.sends {
                if let Some(s) = t.sends.iter_mut().find(|s| s.to == *to) {
                    s.level = *level;
                }
            }
            for (id, on, params) in &st.devices {
                if let Some(d) = t.devices.iter_mut().find(|d| d.id == *id) {
                    d.on = *on;
                    if d.params.len() == params.len() {
                        d.params.clone_from(params);
                    }
                }
            }
        }
    }

    pub fn add_track(&mut self, name: &str, instrument: Instrument) -> u64 {
        self.add_track_of(name, Kind::Instrument, instrument)
    }

    pub fn add_track_of(&mut self, name: &str, kind: Kind, instrument: Instrument) -> u64 {
        let id = self.new_id();
        let color = (self.tracks.len() % 6) as u8;
        let t = Track::new(id, name, kind, instrument, color);
        // Returns stay at the bottom, the rest above them.
        let at = if kind == Kind::Return {
            self.tracks.len()
        } else {
            self.tracks.iter().position(|t| t.kind == Kind::Return).unwrap_or(self.tracks.len())
        };
        self.tracks.insert(at, t);
        id
    }

    pub fn add_device(&mut self, track: u64, kind: &str) -> Option<u64> {
        let spec = crate::devices::spec(kind)?;
        let id = self.new_id();
        let t = self.track_mut(track)?;
        let mut params = spec.defaults();
        // Where it's shared, each track says how much of it it wants: there's more there to have.
        if t.kind == Kind::Return
            && spec.family == "Space"
            && let Some(mix) = spec.params.iter().position(|p| p.label == "Mix")
        {
            params[mix] = params[mix].max(0.3);
        }
        t.devices.push(Device {
            id,
            kind: kind.into(),
            params,
            on: true,
            sidechain: None,
            state: None,
            room: None,
            part: None,
            other: None,
        });
        Some(id)
    }

    /// A new track for an instrument, that leaves room for others.
    pub fn add_player(&mut self, name: &str, inst: Instrument) -> u64 {
        let id = self.add_track_of(name, Kind::Instrument, inst);
        if let Some(t) = self.track_mut(id) {
            t.volume = ROOM;
        }
        id
    }

    /// An effect at the end of one part of a split.
    pub fn add_device_to(&mut self, split: u64, part: u8, kind: &str) -> Option<u64> {
        let spec = crate::devices::spec(kind).filter(|_| kind != "split")?;
        let id = self.new_id();
        let t = self.tracks.iter_mut().chain(std::iter::once(&mut self.master));
        let devs = &mut t.into_iter().find(|t| t.devices.iter().any(|d| d.id == split))?.devices;
        let from = devs.iter().position(|d| d.id == split)? + 1;
        let to = from + devs[from..].iter().take_while(|d| d.part.is_some()).count();
        let at = devs[from..to].iter().rposition(|d| d.part == Some(part)).map_or(to, |i| from + i + 1);
        devs.insert(
            at,
            Device {
                id,
                kind: kind.into(),
                params: spec.defaults(),
                on: true,
                sidechain: None,
                state: None,
                room: None,
                part: Some(part),
                other: None,
            },
        );
        Some(id)
    }

    /// The song without what's only being looked at: to play, save or export.
    pub fn real(&self) -> Set {
        let mut s = self.clone();
        for t in &mut s.tracks {
            t.clips.retain(|c| !c.live);
        }
        s
    }

    pub fn add_clip(&mut self, track: u64, start: f64, length: f64) -> Option<u64> {
        let id = self.new_id();
        let n = self.track(track)?.clips.len() + 1;
        let t = self.track_mut(track)?;
        t.clips.push(Clip {
            id,
            name: format!("{} {n}", t.name),
            start,
            length,
            notes: Vec::new(),
            looped: None,
            moved: Vec::new(),
            carries: Vec::new(),
            groove: None,
            audio: None,
            color: None,
            mute: false,
            takes: Vec::new(),
            script: None,
            from_wish: false,
            live: false,
        });
        Some(id)
    }

    /// The end of the last clip, in beats (at least one bar).
    pub fn length(&self) -> f64 {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.start + c.length))
            .fold(self.beats_per_bar as f64, f64::max)
    }

    /// Seconds from the start to `beats`, through the tempo changes.
    pub fn seconds(&self, beats: f64) -> f64 {
        crate::time::seconds(self, beats)
    }

    /// What's written is sure to open again: JSON has no way to write a number that isn't one.
    pub fn to_json(&self) -> String {
        let mut sure = self.clone();
        crate::mend::mend(&mut sure);
        serde_json::to_string_pretty(&sure).expect("a set always serializes")
    }

    /// Backwards clips from older songs, brought up to date, given how long sounds are in seconds.
    pub fn settle(&mut self, long: impl Fn(u64) -> Option<f64>) {
        fn all(s: &mut Set) -> impl Iterator<Item = &mut Clip> {
            s.tracks.iter_mut().flat_map(|t| t.clips.iter_mut().chain(t.slots.iter_mut().map(|s| &mut s.clip)))
        }
        let old = |c: &Clip| c.audio.as_ref().is_some_and(|p| p.from_end);
        if !all(self).any(|c| old(c)) {
            return;
        }
        let was = self.clone();
        for c in all(self).filter(|c| old(c)) {
            let now = c.clone();
            let Some(p) = c.audio.as_mut() else { continue };
            let Some(total) = long(p.sound) else { continue };
            (p.from_end, p.reverse, p.offset) = (false, true, total - p.offset);
            // Its takes were kept the way they were sung.
            let used = p.offset - crate::stretch::sound_at(&was, &now, p, now.extent());
            for t in c.takes.iter_mut().filter_map(|t| t.audio.as_mut()).filter(|t| !t.reverse) {
                (t.reverse, t.offset) = (true, t.offset + used);
            }
        }
    }

    /// A set from JSON: newer sets than this build reads are refused, not misread; older ones
    /// come up to date.
    pub fn from_json(text: &str) -> Result<Set, String> {
        Set::from_value(&past::only_song(text)?)
    }

    /// One from JSON that's been read.
    pub fn from_value(v: &serde_json::Value) -> Result<Set, String> {
        let version = v.get("version").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        if version > FORMAT_VERSION {
            return Err(format!("this set is format {version}, newer than this Prismo reads ({FORMAT_VERSION})"));
        }
        let mut set = Set::deserialize(v).map_err(|e| e.to_string())?;
        if version < 3 {
            // The built-in sounds were made as loud as each other: a song from before keeps its own.
            set.tracks.iter_mut().for_each(|t| crate::sounds::as_loud_as_before(&mut t.instrument));
        }
        set.version = FORMAT_VERSION;
        set.master.id = MASTER;
        set.master.kind = Kind::Master;
        crate::mend::mend(&mut set);
        crate::edit::tidy(&mut set);
        Ok(set)
    }

    /// The demo set a new Prismo opens with: four bars of a pad, a bass line, a beat and keys.
    pub fn demo() -> Set {
        let mut s = Set { name: "First light".into(), tempo: 112.0, loop_end: 16.0, ..Set::default() };
        let pad = s.add_track("Pad", Instrument::prism(Some("Glass pad")));
        let bass = s.add_track("Bass", Instrument::prism(Some("Reese")));
        let drums = s.add_track("Drums", Instrument::kit());
        let keys = s.add_track("Keys", Instrument::sampler("Keys"));
        for (t, db) in s.tracks.iter_mut().zip([-7.0, -13.0, -5.0, -6.0]) {
            t.volume = db;
        }
        let chords: [[u8; 3]; 4] = [[57, 60, 64], [53, 57, 60], [55, 59, 62], [52, 55, 59]];
        let c = s.add_clip(pad, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Chords".into();
        for (bar, chord) in chords.iter().enumerate() {
            for &k in chord {
                clip.notes.push(Note {
                    key: k,
                    start: bar as f64 * 4.0,
                    length: 3.75,
                    velocity: 0.7,
                    ..Default::default()
                });
            }
        }
        let c = s.add_clip(bass, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Line".into();
        for (bar, root) in [45u8, 41, 43, 40].iter().enumerate() {
            for (k, off) in [(0u8, 0.0), (0, 1.5), (12, 2.5), (0, 3.0)] {
                clip.notes.push(Note {
                    key: root + k,
                    start: bar as f64 * 4.0 + off,
                    length: 0.45,
                    velocity: 0.8,
                    ..Default::default()
                });
            }
        }
        let c = s.add_clip(drums, 0.0, 16.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Beat".into();
        for bar in 0..4 {
            let b = bar as f64 * 4.0;
            for k in [0.0, 2.5] {
                clip.notes.push(Note { key: 36, start: b + k, length: 0.25, velocity: 1.0, ..Default::default() });
            }
            for k in [1.0, 3.0] {
                clip.notes.push(Note { key: 38, start: b + k, length: 0.25, velocity: 0.9, ..Default::default() });
            }
            for i in 0..8 {
                clip.notes.push(Note {
                    key: 40,
                    start: b + i as f64 * 0.5,
                    length: 0.2,
                    velocity: if i % 2 == 0 { 0.6 } else { 0.4 },
                    ..Default::default()
                });
            }
        }
        let c = s.add_clip(keys, 8.0, 8.0).unwrap();
        let clip = s.clip_mut(c).unwrap();
        clip.name = "Melody".into();
        for (i, k) in [69u8, 72, 76, 74, 72, 71, 69, 67].iter().enumerate() {
            clip.notes.push(Note { key: *k, start: i as f64, length: 0.9, velocity: 0.75, ..Default::default() });
        }
        s
    }
}
