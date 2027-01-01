// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Opening an Ableton Live set (Live 8 to 12): its tracks and groups, clips on the timeline and
//! in the grid, notes, warped sounds, tempo, meters, markers, faders, sends, and Drum Racks and
//! Simplers by the samples they play. Live's own synths and effects aren't here to be had, so
//! what's left behind is said.
//!
//! A set is XML, squeezed with gzip. This reads what the files say of themselves.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::dawproject::{El, color_index, lin_to_db, parse_but};
use crate::model::MOST_SHIFT;
use crate::model::{
    AudioPart, Clip, Instrument, Kind, Looped, Marker, MeterChange, Note, Pin, Point, Recorded, Send, Set, Sound,
    Stretch, Target, TempoChange, Zone,
};

/// Parts of a set that say nothing here and can be most of it.
const SKIP: &[&str] = &[
    "ViewData",
    "SourceContext",
    "LastPresetRef",
    "MidiControllerRange",
    "ModulationTarget",
    "MidiCCOnOffThresholds",
    "PerNoteEventStore",
    "Onsets",
    "Data",
    "Buffer",
    "ProcessorState",
    "ControllerState",
    "GroovePool",
    "FreezeSequencer",
    "PreHearTrack",
    "TakeLanes",
    "ContentLanes",
    "ExpressionLanes",
    "ScrollerTimePreserver",
    "MacroControls",
];

/// The first two rows of Live's colours; the three under them are the same hues, paler or darker.
const COLORS: [&str; 28] = [
    "FF94A6", "FFA529", "CC9927", "F7F47C", "BFFB00", "1AFF2F", "25FFA8", "5CFFE8", "8BC5FF", "5480E4", "92A7FF",
    "D86CE4", "E553A0", "FFFFFF", "FF3636", "F66C03", "99724B", "FFF034", "87FF67", "3DC300", "00BFAF", "19E9FF",
    "10A4EE", "007DC0", "886CE4", "B677C6", "FF39D4", "D0D0D0",
];

/// Where an element is, by the way to it.
fn at<'a>(el: &'a El, way: &str) -> Option<&'a El> {
    way.split('/').try_fold(el, |e, n| e.kid(n))
}
/// The `Value` at the end of a way, as words or a number or yes or no.
fn word<'a>(el: &'a El, way: &str) -> Option<&'a str> {
    at(el, way)?.attr("Value")
}
fn num(el: &El, way: &str) -> Option<f64> {
    word(el, way)?.trim().parse().ok().filter(|v: &f64| v.is_finite())
}
fn yes(el: &El, way: &str) -> Option<bool> {
    word(el, way).map(|v| v == "true")
}
/// Every element of a name in here, however deep, but not inside one another.
fn deep<'a>(el: &'a El, name: &str, out: &mut Vec<&'a El>) {
    for k in &el.kids {
        if k.name == name {
            out.push(k);
        } else {
            deep(k, name, out);
        }
    }
}
fn all<'a>(el: &'a El, name: &str) -> Vec<&'a El> {
    let mut v = vec![];
    deep(el, name, &mut v);
    v
}

/// A meter as Live numbers it: 99 for each doubling of the lower number, and the upper's less one.
fn meter(code: f64) -> (u32, u32) {
    let code = code.max(0.0) as u32;
    (code % 99 + 1, 1 << (code / 99).min(5))
}

/// Open a set. What couldn't come along is listed: what it is, and the track it's on.
pub fn open(path: &Path) -> Result<(Set, Vec<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut xml = String::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut raw = vec![];
        flate2::read::MultiGzDecoder::new(&bytes[..]).read_to_end(&mut raw).map_err(|e| e.to_string())?;
        xml.push_str(&String::from_utf8_lossy(&raw));
    } else {
        xml.push_str(&String::from_utf8_lossy(&bytes));
    }
    let root = parse_but(&xml, SKIP)?;
    drop(xml);
    let live = root.kid("LiveSet").filter(|_| root.name == "Ableton").ok_or("that isn't a Live set")?;
    let mut o = Opening {
        set: Set { tracks: vec![], looping: false, ..Set::default() },
        home: path.parent().unwrap_or(Path::new("")).to_path_buf(),
        sounds: HashMap::new(),
        left: vec![],
    };
    o.set.name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or("From Live".into());
    o.all(live);
    Ok((o.set, o.left))
}

struct Opening {
    set: Set,
    /// The folder the set's in.
    home: PathBuf,
    /// The sounds so far, by path.
    sounds: HashMap<String, u64>,
    left: Vec<String>,
}

impl Opening {
    fn all(&mut self, live: &El) {
        let master = live.kid("MainTrack").or(live.kid("MasterTrack"));
        if let Some(m) = master {
            self.time(m);
        }
        for l in at(live, "Locators/Locators").map_or(&[][..], |l| &l.kids) {
            let beat = num(l, "Time").unwrap_or(0.0).max(0.0);
            self.set.markers.push(Marker { beat, name: word(l, "Name").unwrap_or("").into() });
        }
        self.set.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));

        // The grid's rows (what they're called was kept elsewhere once).
        let rows = live.kid("Scenes").or(live.kid("SceneNames"));
        let names: Vec<String> = rows
            .map_or(&[][..], |r| &r.kids)
            .iter()
            .map(|s| word(s, "Name").or(s.attr("Value")).unwrap_or("").trim().to_string())
            .collect();

        // The tracks first, so they can send to one another.
        let tracks = live.kid("Tracks").map_or(&[][..], |t| &t.kids);
        let mut ids: HashMap<&str, u64> = HashMap::new();
        let mut made: Vec<(&El, u64)> = vec![];
        let mut returns: Vec<u64> = vec![];
        for t in tracks {
            let kind = match t.name.as_str() {
                "MidiTrack" => Kind::Instrument,
                "AudioTrack" => Kind::Audio,
                "GroupTrack" => Kind::Group,
                "ReturnTrack" => Kind::Return,
                _ => continue,
            };
            // One that hasn't been named goes by what's on it.
            let name =
                ["Name/UserName", "Name/EffectiveName"].iter().filter_map(|w| word(t, w)).find(|n| !n.is_empty());
            let name = name.or(t.kid("Name").and_then(|n| n.attr("Value"))).unwrap_or("Track").to_string();
            let inst = if kind == Kind::Instrument { self.instrument(t, &name) } else { Instrument::kit() };
            let id = self.set.add_track_of(&name, kind, inst);
            if let Some(x) = t.attr("Id") {
                ids.insert(x, id);
            }
            if kind == Kind::Return {
                returns.push(id);
            }
            made.push((t, id));
        }
        for (el, id) in &made {
            let group = word(el, "TrackGroupId").and_then(|g| ids.get(g)).copied();
            self.mixer(el, *id, group, &returns);
        }
        if let Some(m) = master {
            self.mixer(m, crate::model::MASTER, None, &[]);
        }

        // Then what's on them.
        for (el, id) in &made {
            let Some(seq) = at(el, "DeviceChain/MainSequencer") else { continue };
            for w in ["ClipTimeable/ArrangerAutomation/Events", "Sample/ArrangerAutomation/Events"] {
                for c in at(seq, w).map_or(&[][..], |e| &e.kids) {
                    let start = num(c, "CurrentStart").or(c.f("Time")).unwrap_or(0.0);
                    let end = num(c, "CurrentEnd").unwrap_or(start);
                    if end - start < 1e-6 || end <= 0.0 {
                        continue;
                    }
                    let Some(made) = self.clip(c, Some(end - start)) else { continue };
                    if let Some(new) = self.set.add_clip(*id, start.max(0.0), end - start.max(0.0))
                        && let Some(k) = self.set.clip_mut(new)
                    {
                        *k = Clip { id: k.id, start: k.start, length: k.length, ..made };
                    }
                }
            }
            for (row, s) in seq.kid("ClipSlotList").map_or(&[][..], |l| &l.kids).iter().enumerate() {
                let Some(c) = at(s, "ClipSlot/Value").and_then(|v| v.kids.first()) else { continue };
                let Some(clip) = self.clip(c, None) else { continue };
                while self.set.scenes.len() <= row {
                    let id = self.set.add_scene();
                    if let Some(n) = names.get(self.set.scenes.len() - 1).filter(|n| !n.is_empty())
                        && let Some(s) = self.set.scenes.iter_mut().find(|s| s.id == id)
                    {
                        s.name = n.clone();
                    }
                }
                let scene = self.set.scenes[row].id;
                self.set.put_in_slot(*id, scene, clip);
            }
        }
        let end = self.set.length();
        self.set.loop_end = ((end / 4.0).ceil() * 4.0).max(self.set.loop_start + 4.0);
        self.left.dedup();
    }

    /// The tempo and the meters.
    fn time(&mut self, master: &El) {
        let Some(mixer) = at(master, "DeviceChain/Mixer") else { return };
        if let Some(t) = mixer.kid("Tempo") {
            self.set.tempo = num(t, "Manual").unwrap_or(120.0).clamp(20.0, 999.0);
            let points = self.moves(master, t);
            for (i, (beat, bpm)) in points.iter().enumerate() {
                let bpm = bpm.clamp(20.0, 999.0);
                if *beat <= 0.0 {
                    self.set.tempo = bpm;
                    continue;
                }
                // Two at one beat are a jump; else it's a slope from the last.
                let jump = points.get(i + 1).is_some_and(|n| n.0 <= beat + 1e-6);
                let after = i > 0 && points[i - 1].0 >= beat - 1e-6;
                let was = i.checked_sub(1).map(|k| points[k].1);
                if jump && was.is_some_and(|w| (w - bpm).abs() < 1e-6) {
                    continue;
                }
                let smooth = !after && was.is_some_and(|w| (w - bpm).abs() > 1e-6);
                self.set.tempo_changes.retain(|c| !(after && c.beat >= *beat - 1e-6 && !c.smooth));
                self.set.tempo_changes.push(TempoChange { beat: *beat, bpm, smooth });
            }
        }
        if let Some(t) = mixer.kid("TimeSignature") {
            let mut said: Vec<(f64, f64)> = self.moves(master, t);
            if said.is_empty() {
                said.push((0.0, num(t, "Manual").unwrap_or(201.0)));
            }
            for (beat, code) in said {
                let (num, den) = meter(code);
                let bar = if beat <= 0.0 { 0 } else { crate::time::bar_of(&self.set, beat).0 };
                if bar == 0 && den == 4 {
                    self.set.beats_per_bar = num;
                } else {
                    self.set.meters.retain(|m| m.bar != bar);
                    self.set.meters.push(MeterChange { bar, num, den });
                }
            }
        }
    }

    /// How a control moves over the song: beats and values. (Kept with the control once, and by
    /// its number among the track's since.)
    fn moves(&self, track: &El, control: &El) -> Vec<(f64, f64)> {
        let old = at(control, "ArrangerAutomation/Events");
        let id = control.kid("AutomationTarget").and_then(|t| t.attr("Id"));
        let new = at(track, "AutomationEnvelopes/Envelopes").and_then(|e| {
            let mine =
                e.all("AutomationEnvelope").find(|x| id.is_some() && word(x, "EnvelopeTarget/PointeeId") == id)?;
            at(mine, "Automation/Events")
        });
        let Some(events) = new.or(old) else { return vec![] };
        let mut v: Vec<(f64, f64)> =
            events.kids.iter().filter_map(|e| Some((e.f("Time")?.max(0.0), e.f("Value")?))).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    /// Its fader and the rest of its strip.
    fn mixer(&mut self, el: &El, id: u64, group: Option<u64>, returns: &[u64]) {
        let color = num(el, "Color").or(num(el, "ColorIndex")).unwrap_or(0.0).max(0.0) as usize;
        let empty = El::default();
        let m = at(el, "DeviceChain/Mixer").unwrap_or(&empty);
        let mut lanes: Vec<(Target, Vec<Point>)> = vec![];
        let level = |v: f64| lin_to_db(v as f32).clamp(-60.0, 6.0);
        let mut lane = |me: &Self, control: Option<&El>, target: Target, to: &dyn Fn(f64) -> f32| {
            let Some(c) = control else { return };
            let points = me.moves(el, c);
            // One point says only where it is.
            if points.len() > 1 {
                lanes.push((
                    target,
                    points.iter().map(|(beat, v)| Point { beat: *beat, value: to(*v), bend: 0.0 }).collect(),
                ));
            }
        };
        lane(self, m.kid("Volume"), Target::Volume, &level);
        lane(self, m.kid("Pan"), Target::Pan, &|v| v.clamp(-1.0, 1.0) as f32);
        let mut sends = vec![];
        for (k, s) in m.kid("Sends").map_or(&[][..], |s| &s.kids).iter().enumerate() {
            let (Some(to), Some(v)) = (returns.get(k).copied().filter(|r| *r != id), num(s, "Send/Manual")) else {
                continue;
            };
            // Live has a send to every return, most of them shut.
            if v > 0.0004 {
                sends.push(Send { to, level: level(v), pre: false });
            }
            lane(self, s.kid("Send"), Target::Send { to }, &level);
        }
        let master = id == crate::model::MASTER;
        let t = if master { Some(&mut self.set.master) } else { self.set.track_mut(id) };
        let Some(t) = t else { return };
        if !master {
            t.color = color_index(Some(COLORS[if color < 28 { color } else { color % 14 }]));
            t.output = group;
        }
        t.volume = num(m, "Volume/Manual").map_or(0.0, level);
        t.pan = num(m, "Pan/Manual").unwrap_or(0.0).clamp(-1.0, 1.0) as f32;
        t.mute = yes(m, "Speaker/Manual") == Some(false);
        // In milliseconds, or in samples, of which a second has as many as Live was set to: it doesn't say.
        let late = num(el, "TrackDelay/Value").unwrap_or(0.0);
        let late = if yes(el, "TrackDelay/IsValueSampleBased") == Some(true) { late / 44.1 } else { late };
        let far = late.abs() > MOST_SHIFT as f64 && t.can_shift();
        t.shift = if t.can_shift() { late.clamp(-MOST_SHIFT as f64, MOST_SHIFT as f64) as f32 } else { 0.0 };
        t.solo = yes(m, "SoloSink") == Some(true);
        t.sends = sends;
        for (target, points) in lanes {
            t.lane_mut(&target).points = points;
        }
        let name = t.name.clone();
        if far {
            self.left.push(format!("some of the track delay on {name}, which was {late:.0} ms"));
        }
        let mut lost = false;
        for d in at(el, "DeviceChain/DeviceChain/Devices").map_or(&[][..], |d| &d.kids).iter().flat_map(straight) {
            // What makes the sound is seen to with the instrument.
            if el.name == "MidiTrack" && !effect(d) {
                continue;
            }
            if !self.device(d, id) {
                lost |= yes(d, "On/Manual") != Some(false);
                self.left_behind(d, &name);
            }
        }
        // A return without its effect would only make everything sent to it louder.
        if lost
            && el.name == "ReturnTrack"
            && let Some(t) = self.set.track_mut(id)
            && t.devices.is_empty()
        {
            t.mute = true;
        }
    }

    /// One of Live's effects, by the nearest Prismo has, set as it was.
    fn device(&mut self, d: &El, track: u64) -> bool {
        let get = |w: &str| num(d, &format!("{w}/Manual")).map(|v| v as f32);
        let is = |w: &str| yes(d, &format!("{w}/Manual")) == Some(true);
        let db = |w: &str| get(w).map(lin_to_db);
        // Each control by its label, and what it's to mean.
        let mut set: Vec<(&str, Option<f32>)> = vec![];
        let kind = match d.name.as_str() {
            "Reverb" => {
                set.push(("Mix", get("MixDirect")));
                set.push(("Decay", get("DecayTime").map(|v| v / 1000.0)));
                set.push(("Pre-delay", get("PreDelay")));
                "reverb"
            }
            "Delay" => {
                // Its note is a count of sixteenths, from a list.
                let side = |s: &str| {
                    let n = get(&format!("DelayLine_SyncedSixteenth{s}")).unwrap_or(2.0) as usize;
                    let beats = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0][n.min(7)];
                    let sync = is(&format!("DelayLine_Sync{s}"));
                    let ms = if sync {
                        beats * 60000.0 / self.set.tempo as f32
                    } else {
                        get(&format!("DelayLine_Time{s}")).unwrap_or(0.375) * 1000.0
                    };
                    (sync, beats, ms)
                };
                let l = side("L");
                let r = if is("DelayLine_Link") { l } else { side("R") };
                // Both sides to one note stay in time with the song.
                let note = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0].iter().position(|b| *b == l.1);
                let note = note.filter(|_| l.0 && r.0 && l.1 == r.1);
                set.push(("In time", Some(note.map_or(0, |n| [3, 6, 8, 9, 11, 12, 13][n]) as f32)));
                // Then the times are how far each strays from it.
                if note.is_none() {
                    set.push(("Time L", Some(l.2)));
                    set.push(("Time R", Some(r.2)));
                }
                set.push(("Feedback", get("Feedback")));
                set.push(("Mode", Some(if is("DelayLine_PingPong") { 1.0 } else { 0.0 })));
                set.push(("Mix", get("DryWet")));
                "delay"
            }
            "Compressor2" => {
                set.push(("Threshold", db("Threshold")));
                for w in ["Ratio", "Attack", "Release", "Knee"] {
                    set.push((w, get(w)));
                }
                set.push(("Mix", get("DryWet")));
                "compressor"
            }
            "Limiter" => {
                for w in ["Gain", "Ceiling", "Release"] {
                    set.push((w, get(w)));
                }
                "limiter"
            }
            "StereoGain" => {
                set.push(("Gain", if is("Mute") { Some(-24.0) } else { db("Gain") }));
                set.push(("Width", if is("Mono") { Some(0.0) } else { get("StereoWidth") }));
                set.push(("Pan", get("Balance")));
                if is("BassMono") {
                    set.push(("Mono below", get("BassMonoFrequency")));
                }
                "utility"
            }
            "Eq8" => return self.eq(d, track),
            _ => return false,
        };
        let Some(spec) = crate::devices::spec(kind) else { return false };
        let Some(dev) = self.add_device(track, kind, d) else { return false };
        for (label, v) in set {
            let Some((i, p)) = spec.params.iter().enumerate().find(|(_, p)| p.label == label) else { continue };
            let Some(v) = v.filter(|v| v.is_finite()) else { continue };
            dev.params[i] = match p.real {
                _ if !p.choices.is_empty() => p.choice_value(v as usize),
                Some(r) => r.of(v),
                None => v.clamp(p.min, p.max),
            };
        }
        true
    }

    /// One of Prismo's effects at the end of a track, on if Live's was.
    fn add_device(&mut self, track: u64, kind: &str, d: &El) -> Option<&mut crate::model::Device> {
        let id = self.set.add_device(track, kind)?;
        let master = track == crate::model::MASTER;
        let t = if master { &mut self.set.master } else { self.set.track_mut(track)? };
        let dev = t.devices.iter_mut().find(|x| x.id == id)?;
        dev.on = yes(d, "On/Manual") != Some(false);
        Some(dev)
    }

    /// EQ Eight: its cuts, and its bands four at a time.
    fn eq(&mut self, d: &El, track: u64) -> bool {
        let (mut low, mut high, mut bands) = (20.0f32, 20000.0f32, vec![]);
        let scale = num(d, "Scale/Manual").unwrap_or(1.0) as f32;
        for b in 0..8 {
            let Some(b) = at(d, &format!("Bands.{b}/ParameterA")) else { continue };
            let get = |w: &str| num(b, &format!("{w}/Manual")).map(|v| v as f32);
            let Some(hz) = get("Freq").filter(|_| yes(b, "IsOn/Manual") == Some(true)) else { continue };
            let (gain, q) = (get("Gain").unwrap_or(0.0) * scale, get("Q").unwrap_or(0.71));
            match get("Mode").unwrap_or(3.0) as u32 {
                0 | 1 => low = low.max(hz),
                6 | 7 => high = high.min(hz),
                2 => bands.push([1.0, hz, gain, q]),
                5 => bands.push([2.0, hz, gain, q]),
                4 => bands.push([0.0, hz, -24.0, q]),
                _ => bands.push([0.0, hz, gain, q]),
            }
        }
        // A flat band isn't worth one of the four.
        bands.retain(|b| b[2].abs() > 0.01);
        let spec = crate::devices::spec("eq4").map_or(&[][..], |s| &s.params);
        for n in 0..bands.len().div_ceil(4).max(1) {
            let Some(dev) = self.add_device(track, "eq4", d) else { return false };
            let mut put = |i: usize, v: f32| dev.params[i] = v.clamp(spec[i].min, spec[i].max);
            for (k, band) in bands.iter().skip(n * 4).take(4).enumerate() {
                for (j, v) in band.iter().enumerate() {
                    put(1 + k * 4 + j, *v);
                }
            }
            if n == 0 {
                put(0, low);
                put(17, high);
                put(18, num(d, "GlobalGain/Manual").unwrap_or(0.0) as f32);
            }
        }
        true
    }

    /// Say what isn't coming.
    fn left_behind(&mut self, device: &El, track: &str) {
        // What wasn't on isn't missed.
        if yes(device, "On/Manual") == Some(false) {
            return;
        }
        self.left.push(format!("{} on {track}", called(device)));
    }

    /// What a track plays: its samples if that's what its instrument is, or else what sounds the
    /// nearest by its name.
    fn instrument(&mut self, track: &El, name: &str) -> Instrument {
        let devices = at(track, "DeviceChain/DeviceChain/Devices").map_or(&[][..], |d| &d.kids);
        let mut found: Option<Instrument> = None;
        let mut names = name.to_string();
        for d in devices {
            // What's in a rack counts as if it weren't.
            let inside = if d.name == "InstrumentGroupDevice" { inner(d) } else { vec![d] };
            names = format!("{names} {}", word(d, "UserName").unwrap_or(""));
            let along = straight(d);
            for d in inside {
                // Those are seen to with the strip.
                if effect(d) && along.iter().any(|x| std::ptr::eq(*x, d)) {
                    continue;
                }
                let made = match d.name.as_str() {
                    _ if found.is_some() => None,
                    "DrumGroupDevice" => Some(self.drums(d, name)),
                    "OriginalSimpler" | "MultiSampler" => self.sampler(d, name),
                    "InstrumentImpulse" => {
                        self.left_behind(d, name);
                        Some(kit())
                    }
                    _ => None,
                };
                if made.is_some() {
                    found = made;
                } else {
                    names = format!("{names} {}", called(d));
                    self.left_behind(d, name);
                }
            }
        }
        found.unwrap_or_else(|| guess(&names))
    }

    /// A Drum Rack: each pad's first sample, on its key.
    fn drums(&mut self, d: &El, track: &str) -> Instrument {
        let mut zones = vec![];
        for b in d.kid("Branches").map_or(&[][..], |b| &b.kids) {
            let Some(note) = num(b, "BranchInfo/ReceivingNote").map(|n| 128.0 - n).filter(|n| (0.0..128.0).contains(n))
            else {
                continue;
            };
            let parts = all(b, "MultiSamplePart");
            let Some(p) = parts.first() else {
                self.left.push(format!("{} on {track}", word(b, "Name/EffectiveName").unwrap_or("a pad")));
                continue;
            };
            let Some(file) = at(p, "SampleRef/FileRef").and_then(|f| self.file(f)) else { continue };
            // A pad plays its sample as it is, but for where its root's been put.
            let root = num(p, "RootKey").unwrap_or(60.0) as f32;
            zones.push(Zone {
                path: file.to_string_lossy().into_owned(),
                name: word(b, "Name/EffectiveName").unwrap_or("").into(),
                note: note as f32 + root - 60.0,
                lo: note as u8,
                hi: note as u8,
                soft: 0,
                hard: 127,
                loud: 0.0,
            });
        }
        // With none of them on this computer, a kit's better than nothing.
        if zones.iter().any(|z| Path::new(&z.path).is_file()) {
            return recorded(track, zones);
        }
        self.left.push(format!("the samples of {} on {track}", called(d)));
        kit()
    }

    fn sampler(&mut self, d: &El, track: &str) -> Option<Instrument> {
        let mut zones = vec![];
        for p in all(d, "MultiSamplePart") {
            let Some(file) = at(p, "SampleRef/FileRef").and_then(|f| self.file(f)) else { continue };
            let key = |w: &str, or: f64| num(p, w).unwrap_or(or).clamp(0.0, 127.0) as u8;
            zones.push(Zone {
                path: file.to_string_lossy().into_owned(),
                name: word(p, "Name").unwrap_or("").into(),
                note: num(p, "RootKey").unwrap_or(60.0) as f32 - num(p, "Detune").unwrap_or(0.0) as f32 / 100.0,
                lo: key("KeyRange/Min", 0.0),
                hi: key("KeyRange/Max", 127.0),
                soft: key("VelocityRange/Min", 0.0),
                hard: key("VelocityRange/Max", 127.0),
                loud: 0.0,
            });
        }
        zones.iter().any(|z| Path::new(&z.path).is_file()).then(|| recorded(track, zones))
    }

    /// Where a file is: where it's said to be, beside the set, or else where it was.
    fn file(&self, f: &El) -> Option<PathBuf> {
        let dirs = |el: Option<&El>| -> PathBuf {
            el.map_or(&[][..], |e| &e.kids).iter().filter_map(|k| k.attr("Dir")).collect()
        };
        let mut tried: Vec<PathBuf> = vec![];
        if let Some(p) = word(f, "Path").filter(|p| !p.is_empty()) {
            tried.push(p.into());
        }
        let name = word(f, "Name").unwrap_or("");
        let near = match f.kid("RelativePath") {
            Some(r) if r.attr("Value").is_some() => PathBuf::from(r.attr("Value").unwrap_or("")),
            r => dirs(r).join(name),
        };
        let hint = at(f, "SearchHint/PathHint").filter(|h| !h.kids.is_empty()).map(|h| {
            let p = dirs(Some(h)).join(name);
            if cfg!(windows) { p } else { Path::new("/").join(p) }
        });
        if near.as_os_str().is_empty() && hint.is_none() && tried.is_empty() {
            return None;
        }
        // Beside the set: a project that's been moved goes on working.
        if !near.as_os_str().is_empty() {
            tried.push(self.home.join(&near));
            // A set in its Backup folder is one further in.
            tried.extend(self.home.parent().map(|p| p.join(&near)));
        }
        tried.extend(hint);
        tried.iter().find(|p| p.is_file()).or(tried.iter().find(|p| p.is_absolute())).or(tried.first()).cloned()
    }

    /// What's in a clip, for one that lasts this long on the timeline (or one in the grid).
    fn clip(&mut self, c: &El, lasts: Option<f64>) -> Option<Clip> {
        let l = c.kid("Loop")?;
        let (from, to) = (num(l, "LoopStart")?, num(l, "LoopEnd")?);
        let (mut begin, mut until) = (from + num(l, "StartRelative").unwrap_or(0.0), to);
        let audio = c.name == "AudioClip";
        let warped = !audio || yes(c, "IsWarped") != Some(false);
        let round = warped && yes(l, "LoopOn") == Some(true) && to - from > 1e-3;
        if !round {
            begin = from;
            until = num(l, "OutMarker").unwrap_or(to).max(to);
        }
        // A sound that isn't warped is measured in seconds.
        let beats = |v: f64| if warped { v } else { v * self.set.tempo / 60.0 };
        let long = lasts.unwrap_or(if round { to - from } else { beats(to - from) });
        // Beats in the clip are counted from the first that's played.
        let first = if round { begin.min(from) } else { begin };
        let looped = (round && (long > to - begin + 1e-6 || lasts.is_none())).then_some(Looped {
            start: from - first,
            end: to - first,
            from: begin - first,
        });
        let mut out = Clip {
            id: self.set.new_id(),
            name: c.kid("Name").and_then(|n| n.attr("Value")).unwrap_or("").into(),
            start: 0.0,
            length: long,
            looped,
            mute: yes(c, "Disabled") == Some(true),
            ..blank()
        };
        // One that goes round from part way in, but isn't long enough to: it's just a stretch.
        let first = if looped.is_none() { begin } else { first };
        if audio {
            out.audio = Some(self.sound(c, first, warped)?);
            return Some(out);
        }
        let until = if looped.is_some() { to } else { until.max(first + long) };
        for k in at(c, "Notes/KeyTracks").map_or(&[][..], |k| &k.kids) {
            let Some(key) = num(k, "MidiKey").filter(|k| (0.0..128.0).contains(k)) else { continue };
            for n in k.kid("Notes").map_or(&[][..], |n| &n.kids) {
                let (Some(t), Some(d)) = (n.f("Time"), n.f("Duration")) else { continue };
                if n.attr("IsEnabled") == Some("false") || t >= until - 1e-9 || t < first - 1e-9 {
                    continue;
                }
                out.notes.push(Note {
                    key: key as u8,
                    start: (t - first).max(0.0),
                    length: d.max(0.01),
                    velocity: (n.f("Velocity").unwrap_or(100.0) / 127.0).clamp(0.01, 1.0) as f32,
                    chance: n.f("Probability").unwrap_or(1.0).clamp(0.0, 1.0) as f32,
                    ..Note::default()
                });
            }
        }
        out.notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
        Some(out)
    }

    /// The sound an audio clip plays, from there in it.
    fn sound(&mut self, c: &El, first: f64, warped: bool) -> Option<AudioPart> {
        let f = at(c, "SampleRef/FileRef")?;
        let path = self.file(f)?;
        // Beside the set, it's said from there: they can be moved together.
        let path = path.to_string_lossy().into_owned();
        let id = match self.sounds.get(&path) {
            Some(id) => *id,
            None => {
                let id = self.set.new_id();
                let name = Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.set.sounds.push(Sound { id, name, path: path.clone() });
                self.sounds.insert(path, id);
                id
            }
        };
        let mut part = AudioPart {
            sound: id,
            gain: lin_to_db(num(c, "SampleVolume").unwrap_or(1.0) as f32).clamp(-60.0, 24.0),
            transpose: (num(c, "PitchCoarse").unwrap_or(0.0) + num(c, "PitchFine").unwrap_or(0.0) / 100.0) as f32,
            fade_in: num(c, "Fades/FadeInLength").unwrap_or(0.0).max(0.0),
            fade_out: num(c, "Fades/FadeOutLength").unwrap_or(0.0).max(0.0),
            ..AudioPart::default()
        };
        if !warped {
            part.offset = first.max(0.0);
            return Some(part);
        }
        let mut pins: Vec<Pin> = c
            .kid("WarpMarkers")
            .map_or(&[][..], |w| &w.kids)
            .iter()
            .filter_map(|m| Some(Pin { at: m.f("SecTime")?, beat: m.f("BeatTime")? }))
            .collect();
        pins.sort_by(|a, b| a.at.total_cmp(&b.at));
        pins.dedup_by(|b, a| b.at - a.at < 1e-6 || b.beat - a.beat < 1e-6);
        let (Some(a), Some(b)) = (pins.first().copied(), pins.last().copied()) else {
            part.warp = Some(self.set.tempo);
            part.offset = (first * 60.0 / self.set.tempo).max(0.0);
            return Some(part);
        };
        let pace = if b.at > a.at { (b.beat - a.beat) / (b.at - a.at) * 60.0 } else { self.set.tempo };
        part.warp = Some(pace.clamp(5.0, 999.0));
        part.stretch = match num(c, "WarpMode").unwrap_or(0.0) as u32 {
            0 => Stretch::Beats,
            1 => Stretch::Voice,
            3 => Stretch::Tape,
            _ => Stretch::Any,
        };
        // Two say how fast it is; more, where that changes.
        if pins.len() > 2 {
            part.pins = pins;
            part.offset = crate::stretch::secs_of(&part, first).max(0.0);
        } else {
            part.offset = (a.at + (first - a.beat) * 60.0 / pace).max(0.0);
        }
        Some(part)
    }
}

fn blank() -> Clip {
    Clip {
        id: 0,
        name: String::new(),
        start: 0.0,
        length: 4.0,
        notes: vec![],
        looped: None,
        moved: vec![],
        carries: vec![],
        groove: None,
        audio: None,
        color: None,
        mute: false,
        takes: vec![],
        script: None,
        from_wish: false,
        live: false,
    }
}

fn recorded(name: &str, zones: Vec<Zone>) -> Instrument {
    Instrument::Sampler {
        instrument: name.into(),
        values: vec![("filter".into(), 2.0)],
        sample: Some(Recorded {
            path: zones.first().map(|z| z.path.clone()).unwrap_or_default(),
            note: zones.first().map_or(60.0, |z| z.note),
            hold: false,
            chops: vec![],
            zones,
            turns: false,
        }),
    }
}

/// Whether it changes a sound, and doesn't make one or change notes. (A plugin on a track of
/// notes is taken for what makes its sound.)
fn effect(d: &El) -> bool {
    let n = d.name.as_str();
    let not = ["Instrument", "Midi", "MxDeviceInstrument", "MxDeviceMidi", "Proxy"];
    let makes = [
        "DrumGroupDevice",
        "OriginalSimpler",
        "MultiSampler",
        "UltraAnalog",
        "StringStudio",
        "LoungeLizard",
        "Operator",
        "Collision",
        "Drift",
        "PluginDevice",
        "AuPluginDevice",
    ];
    !not.iter().any(|w| n.starts_with(w)) && !makes.contains(&n)
}

/// What a device amounts to: a rack with only one chain is what's in it.
fn straight(d: &El) -> Vec<&El> {
    let one = matches!(d.name.as_str(), "AudioEffectGroupDevice" | "InstrumentGroupDevice")
        && d.kid("Branches").is_some_and(|b| b.kids.len() == 1)
        && yes(d, "On/Manual") != Some(false);
    if !one {
        return vec![d];
    }
    all(d, "Devices").first().map_or(vec![], |c| c.kids.iter().flat_map(straight).collect())
}

/// The devices in a rack, and in those in it.
fn inner(rack: &El) -> Vec<&El> {
    let mut v = vec![];
    for d in all(rack, "Devices").iter().flat_map(|d| &d.kids) {
        if d.name.ends_with("GroupDevice") && d.name != "DrumGroupDevice" {
            v.extend(inner(d));
        } else {
            v.push(d);
        }
    }
    v
}

/// What a device is called, to a person.
fn called(d: &El) -> String {
    let plugin = ["VstPluginInfo", "Vst3PluginInfo", "AuPluginInfo"].iter().find_map(|i| {
        let info = at(d, &format!("PluginDesc/{i}"))?;
        word(info, "PlugName").or(word(info, "Name")).filter(|n| !n.is_empty())
    });
    if let Some(p) = plugin {
        return p.into();
    }
    let plain = match d.name.as_str() {
        "OriginalSimpler" => "Simpler",
        "MultiSampler" => "Sampler",
        "InstrumentImpulse" => "Impulse",
        "InstrumentVector" => "Wavetable",
        "InstrumentMeld" => "Meld",
        "UltraAnalog" => "Analog",
        "StringStudio" => "Tension",
        "LoungeLizard" => "Electric",
        "DrumGroupDevice" => "the Drum Rack",
        "InstrumentGroupDevice" => "an Instrument Rack",
        "AudioEffectGroupDevice" => "an effect rack",
        "MidiEffectGroupDevice" => "a MIDI effect rack",
        "Compressor2" => "Compressor",
        "GlueCompressor" => "Glue Compressor",
        "MultibandDynamics" => "Multiband Dynamics",
        "StereoGain" => "Utility",
        "MidiArpeggiator" => "Arpeggiator",
        "Eq8" => "EQ Eight",
        "FilterEQ3" => "EQ Three",
        "PluginDevice" | "AuPluginDevice" => "a plugin",
        n if n.starts_with("Mx") => "a Max device",
        n => return words(n),
    };
    plain.into()
}

/// "AutoFilter" as two words.
fn words(n: &str) -> String {
    let mut out = String::new();
    let mut last = ' ';
    for c in n.chars() {
        if c.is_uppercase() && last.is_lowercase() {
            out.push(' ');
        }
        out.push(c);
        last = c;
    }
    out
}

/// Prismo's drums in place of a track's own, turned down to leave room for the rest.
fn kit() -> Instrument {
    let mut k = Instrument::kit();
    k.set_value("volume", -6.0);
    k
}

/// A sound for a track whose own can't be had, by the words there are about it.
fn guess(about: &str) -> Instrument {
    let a = about.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| a.contains(w));
    if has(&["drum", "kit", "beat", "perc", "808", "909"]) && !has(&["bass"]) {
        return kit();
    }
    for (words, real) in [
        (&["upright"][..], "Upright piano"),
        (&["harpsichord", "clav"], "Harpsichord"),
        (&["organ"], "Pipe organ"),
        (&["harmonica"], "Harmonica"),
        (&["harp"], "Harp"),
        (&["sax"], "Saxophone"),
        (&["recorder", "flute"], "Recorder"),
        (&["vibraphone", "vibes"], "Vibraphone"),
        (&["marimba"], "Marimba"),
        (&["xylophone"], "Xylophone"),
        (&["glock", "celesta", "music box"], "Glockenspiel"),
        (&["kalimba", "mbira"], "Thumb piano"),
        (&["tubular", "chime"], "Tubular bells"),
        (&["grand", "acoustic piano"], "Grand piano"),
    ] {
        if has(words) {
            return Instrument::sampler(real);
        }
    }
    if has(&["piano", "keys", "electric", "rhodes"]) {
        return Instrument::sampler("Keys");
    }
    let group = match () {
        _ if has(&["bass", "sub"]) => "Bass",
        _ if has(&["pad", "string", "choir", "ambient"]) => "Pad",
        _ if has(&["lead", "solo"]) => "Lead",
        _ => "Pluck",
    };
    Instrument::prism(crate::sounds::SYNTH.iter().find(|s| s.0 == group).map(|s| s.1))
}

/// The most of what's left behind that's worth reading, in one line.
pub fn left_words(left: &[String]) -> Option<String> {
    let mut v: Vec<&String> = left.iter().collect();
    v.dedup();
    let more = v.len().saturating_sub(5);
    let list = v.iter().take(5).map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
    match (v.len(), more) {
        (0, _) => None,
        (_, 0) => Some(format!("Couldn't bring over: {list}")),
        _ => Some(format!("Couldn't bring over: {list} and {more} more")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(tracks: &str, master: &str, rest: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Ableton Creator=\"Ableton Live 12.0\"><LiveSet><Tracks>{tracks}</Tracks><MainTrack>{master}</MainTrack>{rest}</LiveSet></Ableton>"
        )
    }
    fn v(name: &str, value: impl std::fmt::Display) -> String {
        format!("<{name} Value=\"{value}\"/>")
    }
    fn looped(start: f64, end: f64, from: f64, on: bool) -> String {
        let all =
            [v("LoopStart", start), v("LoopEnd", end), v("StartRelative", from), v("LoopOn", on), v("OutMarker", end)];
        format!("<Loop>{}</Loop>", all.concat())
    }
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("prismo-als-{name}-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Samples")).unwrap();
        d
    }
    fn put(d: &Path, xml: &str) -> PathBuf {
        use std::io::Write;
        let p = d.join("My tune.als");
        let mut z = flate2::write::GzEncoder::new(std::fs::File::create(&p).unwrap(), flate2::Compression::fast());
        z.write_all(xml.as_bytes()).unwrap();
        z.finish().unwrap();
        p
    }

    #[test]
    fn a_live_set_opens() {
        let d = dir("all");
        for f in ["kick", "loop"] {
            crate::pool::write_wav(&d.join(format!("Samples/{f}.wav")), &vec![0.2; 2 * 48000 * 4], 48000).unwrap();
        }
        let strip = |vol: f64, more: &str| {
            format!(
                "<Mixer><Volume>{}<AutomationTarget Id=\"77\"/></Volume><Pan>{}</Pan><Speaker>{}</Speaker>{more}</Mixer>",
                v("Manual", vol),
                v("Manual", -0.5),
                v("Manual", "true")
            )
        };
        let note =
            |t: f64| format!("<MidiNoteEvent Time=\"{t}\" Duration=\"0.5\" Velocity=\"127\" IsEnabled=\"true\"/>");
        let keys = format!(
            "<Notes><KeyTracks><KeyTrack><Notes>{}</Notes>{}</KeyTrack></KeyTracks></Notes>",
            [note(1.0), note(4.0), note(5.0), note(9.0)].concat(),
            v("MidiKey", 36)
        );
        // On the timeline from 8 to 20: it goes round 4 to 8, from 5 on; and one in the third row.
        let on_time = format!(
            "<MidiClip Time=\"8\">{}{}{}{}{keys}</MidiClip>",
            v("CurrentStart", 8),
            v("CurrentEnd", 20),
            looped(4.0, 8.0, 1.0, true),
            v("Name", "Beat &amp; all")
        );
        let in_grid = format!("<MidiClip>{}{}{keys}</MidiClip>", looped(0.0, 4.0, 0.0, true), v("Name", "Grid"));
        let slot = |c: &str| format!("<ClipSlot><ClipSlot><Value>{c}</Value></ClipSlot></ClipSlot>");
        let band = |n: u32, mode: u32, hz: u32, gain: u32| {
            let p = |w: &str, x: &str| format!("<{w}>{}</{w}>", v("Manual", x));
            let nums = [("Mode", mode), ("Freq", hz), ("Gain", gain), ("Q", 2)].map(|(w, x)| p(w, &x.to_string()));
            format!("<Bands.{n}><ParameterA>{}{}</ParameterA></Bands.{n}>", p("IsOn", "true"), nums.concat())
        };
        let eq = format!("<Eq8>{}{}</Eq8>", band(0, 3, 440, 6), band(7, 6, 9000, 0));
        let rack = format!(
            "<DrumGroupDevice><Branches><DrumBranch><Name>{}</Name><BranchInfo>{}</BranchInfo><X><MultiSamplePart>{}<SampleRef><FileRef>{}{}</FileRef></SampleRef></MultiSamplePart></X></DrumBranch></Branches></DrumGroupDevice><Reverb><DecayTime><Manual Value=\"2500\"/></DecayTime><MixDirect><Manual Value=\"0.25\"/></MixDirect></Reverb>{eq}<VinylDistortion/>",
            v("EffectiveName", "Kick"),
            v("ReceivingNote", 92),
            v("RootKey", 60),
            v("RelativePath", "Samples/kick.wav"),
            v("Path", "/nowhere/kick.wav")
        );
        let moves = "<AutomationEnvelopes><Envelopes><AutomationEnvelope><EnvelopeTarget><PointeeId Value=\"77\"/></EnvelopeTarget><Automation><Events><FloatEvent Time=\"-63072000\" Value=\"1\"/><FloatEvent Time=\"16\" Value=\"0.5\"/></Events></Automation></AutomationEnvelope></Envelopes></AutomationEnvelopes>";
        let send = format!("<Sends><TrackSendHolder><Send>{}</Send></TrackSendHolder></Sends>", v("Manual", 0.5));
        let midi = format!(
            "<MidiTrack Id=\"5\"><Name>{}</Name>{}{}{moves}<DeviceChain>{}<MainSequencer><ClipSlotList>{}{}{}</ClipSlotList><ClipTimeable><ArrangerAutomation><Events>{on_time}</Events></ArrangerAutomation></ClipTimeable></MainSequencer><DeviceChain><Devices>{rack}</Devices></DeviceChain></DeviceChain></MidiTrack>",
            v("UserName", "Drums"),
            v("Color", 14),
            v("TrackGroupId", 4),
            strip(1.0, &send),
            slot(""),
            slot(""),
            slot(&in_grid)
        );
        // A sound at 120, played from its second beat; and one that isn't warped, from a second in.
        let sound = |start: u32, loops: String, more: &str| {
            format!(
                "<AudioClip>{}{}{loops}{}{}<SampleRef><FileRef>{}</FileRef></SampleRef>{more}</AudioClip>",
                v("CurrentStart", start),
                v("CurrentEnd", start + 4),
                v("PitchCoarse", 3),
                v("SampleVolume", 0.5),
                v("RelativePath", "Samples/loop.wav")
            )
        };
        let warp = "<IsWarped Value=\"true\"/><WarpMode Value=\"0\"/><WarpMarkers><WarpMarker SecTime=\"0\" BeatTime=\"0\"/><WarpMarker SecTime=\"1\" BeatTime=\"2\"/></WarpMarkers>";
        let events = sound(0, looped(2.0, 6.0, 0.0, false), warp)
            + &sound(4, looped(1.0, 3.0, 0.0, false), "<IsWarped Value=\"false\"/>");
        let audio = format!(
            "<AudioTrack Id=\"6\"><TrackDelay><Value Value=\"-12\"/><IsValueSampleBased Value=\"false\"/></TrackDelay><Name>{}</Name>{}<DeviceChain>{}<MainSequencer><Sample><ArrangerAutomation><Events>{events}</Events></ArrangerAutomation></Sample></MainSequencer></DeviceChain></AudioTrack>",
            v("EffectiveName", "Loop"),
            v("TrackGroupId", -1),
            strip(0.0, "")
        );
        let group = format!(
            "<GroupTrack Id=\"4\"><TrackDelay><Value Value=\"441\"/><IsValueSampleBased Value=\"true\"/></TrackDelay><Name>{}</Name></GroupTrack>",
            v("UserName", "All drums")
        );
        let ret = format!(
            "<ReturnTrack Id=\"7\"><Name>{}</Name><DeviceChain><DeviceChain><Devices><Vocoder/></Devices></DeviceChain></DeviceChain></ReturnTrack>",
            v("UserName", "Echo")
        );
        let master = "<AutomationEnvelopes><Envelopes><AutomationEnvelope><EnvelopeTarget><PointeeId Value=\"8\"/></EnvelopeTarget><Automation><Events><FloatEvent Time=\"-63072000\" Value=\"100\"/><FloatEvent Time=\"8\" Value=\"100\"/><FloatEvent Time=\"8\" Value=\"140\"/></Events></Automation></AutomationEnvelope></Envelopes></AutomationEnvelopes><DeviceChain><Mixer><Tempo><Manual Value=\"100\"/><AutomationTarget Id=\"8\"/></Tempo><TimeSignature><Manual Value=\"200\"/></TimeSignature></Mixer></DeviceChain>";
        let rest = "<Locators><Locators><Locator><Time Value=\"8\"/><Name Value=\"Drop\"/></Locator></Locators></Locators><Scenes><Scene><Name Value=\"Intro\"/></Scene><Scene><Name Value=\"\"/></Scene><Scene><Name Value=\"Big\"/></Scene></Scenes>";
        let p = put(&d, &wrap(&[group, midi, audio, ret].concat(), master, rest));
        let (s, left) = open(&p).unwrap();
        assert_eq!((s.name.as_str(), s.tempo, s.beats_per_bar), ("My tune", 100.0, 3));
        assert_eq!(s.tempo_changes, [TempoChange { beat: 8.0, bpm: 140.0, smooth: false }]);
        assert_eq!((s.markers.len(), s.scenes.len()), (1, 3));
        // Track delays, in milliseconds or in samples.
        let shift = |n: &str| s.tracks.iter().find(|t| t.name == n).unwrap().shift;
        assert_eq!(["Drums", "Loop", "All drums"].map(shift), [0.0, -12.0, 10.0]);
        assert_eq!((s.scenes[0].name.as_str(), s.scenes[2].name.as_str()), ("Intro", "Big"));
        let names: Vec<_> = s.tracks.iter().map(|t| (t.name.as_str(), t.kind)).collect();
        assert_eq!(
            names,
            [("All drums", Kind::Group), ("Drums", Kind::Instrument), ("Loop", Kind::Audio), ("Echo", Kind::Return)]
        );
        let t = &s.tracks[1];
        assert_eq!((t.output, t.volume, t.pan), (Some(s.tracks[0].id), 0.0, -0.5));
        assert_eq!((t.sends[0].to, t.sends[0].level.round()), (s.tracks[3].id, -6.0));
        assert_eq!(t.automation[0].points.len(), 2);
        // Its kick, on its key, from beside the set.
        let Instrument::Sampler { sample: Some(r), .. } = &t.instrument else { panic!("{:?}", t.instrument) };
        assert_eq!((r.zones[0].lo, r.zones[0].note), (36, 36.0));
        assert_eq!(r.zones[0].path, d.join("Samples/kick.wav").to_string_lossy());
        assert_eq!(left, ["Vinyl Distortion on Drums", "Vocoder on Echo"]);
        // Its reverb is Prismo's, set the same; a return whose effect isn't here is hushed.
        let r = &t.devices[0];
        let said = |l: &str| {
            let s = crate::devices::spec("reverb").unwrap();
            let i = s.params.iter().position(|p| p.label == l).unwrap();
            s.params[i].show(r.params[i])
        };
        assert_eq!((r.kind.as_str(), said("Decay"), said("Mix")), ("reverb", "2.5 s".into(), "25%".into()));
        assert_eq!(t.devices[1].params[..5], [20.0, 0.0, 440.0, 6.0, 2.0]);
        assert_eq!((t.devices.len(), t.devices[1].params[17]), (2, 9000.0));
        assert!(s.tracks[3].mute);
        // From 5, and round 4 to 8: what was at 5 is first, and what was at 4 is three beats on.
        let c = t.clips[0].written_out();
        assert_eq!((c.name.as_str(), c.start, c.length), ("Beat & all", 8.0, 12.0));
        let at: Vec<f64> = c.notes.iter().map(|n| n.start).collect();
        assert_eq!(at, [0.0, 3.0, 4.0, 7.0, 8.0, 11.0]);
        assert_eq!((t.slots.len(), t.slots[0].scene, t.slots[0].clip.length), (1, s.scenes[2].id, 4.0));
        // The sounds
        let (a, b) = (s.tracks[2].clips[0].audio.as_ref().unwrap(), s.tracks[2].clips[1].audio.as_ref().unwrap());
        assert_eq!((a.warp, a.offset, a.transpose, a.gain.round()), (Some(120.0), 1.0, 3.0, -6.0));
        assert_eq!((b.warp, b.offset, a.sound), (None, 1.0, b.sound));
        assert_eq!(s.tracks[2].volume, -60.0);
        assert_eq!(Set::from_json(&s.to_json()).unwrap(), s);
        let _ = std::fs::remove_dir_all(&d);
        assert!(open(Path::new("/nowhere.als")).is_err());
    }

    #[test]
    fn anything_else_is_refused() {
        let d = dir("bad");
        for x in ["", "not xml", "<Ableton></Ableton>", "<Project><LiveSet/></Project>", "<Ableton><LiveSet>"] {
            assert!(open(&put(&d, x)).is_err(), "{x}");
        }
        // One with nothing in it opens with nothing in it.
        assert!(open(&put(&d, "<Ableton><LiveSet/></Ableton>")).unwrap().0.tracks.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Real ones, where there are any: ALS=folder cargo test --lib real_live_sets -- --ignored --nocapture.
    #[test]
    #[ignore]
    fn real_live_sets() {
        let mut dirs = vec![PathBuf::from(std::env::var("ALS").expect("ALS says where"))];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|e| e == "als") {
                    match open(&p) {
                        Err(e) => println!("{}: {e}", p.display()),
                        Ok((s, left)) => {
                            println!("{} · {} bpm · {}/4", p.display(), s.tempo, s.beats_per_bar);
                            for t in &s.tracks {
                                let clips: Vec<_> = (t.clips.iter())
                                    .map(|c| {
                                        format!(
                                            "{:.1}+{:.1} {} notes {}",
                                            c.start,
                                            c.length,
                                            c.notes.len(),
                                            c.audio.is_some()
                                        )
                                    })
                                    .collect();
                                println!(
                                    "   {:?} {} · {} · {:.1} dB · {clips:?} · {} in the grid",
                                    t.kind,
                                    t.name,
                                    if t.kind == Kind::Instrument { t.sound() } else { "".into() },
                                    t.volume,
                                    t.slots.len()
                                );
                                for d in &t.devices {
                                    let s = crate::devices::spec(&d.kind).unwrap();
                                    let said = s.params.iter().zip(&d.params).filter(|(p, _)| !p.hidden);
                                    let v: Vec<_> = said.map(|(p, v)| format!("{} {}", p.label, p.show(*v))).collect();
                                    println!("      {} {}: {}", s.name, d.on, v.join(", "));
                                }
                            }
                            println!("   {:?} · {} sounds", left_words(&left), s.sounds.len());
                            assert_eq!(Set::from_json(&s.to_json()).unwrap().tracks.len(), s.tracks.len());
                        }
                    }
                }
            }
        }
    }
}
