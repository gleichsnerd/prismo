// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sounds by name: every one there is to choose, and what choosing it makes.

use super::*;

/// The instrument choices a track's picker lists.
pub fn choices() -> Vec<String> {
    use crate::sounds;
    let mut v: Vec<String> = crate::mine::names().into_iter().map(|n| format!("{}{n}", crate::mine::MINE)).collect();
    v.extend(crate::real::INSTRUMENTS.iter().map(|n| Instrument::sampler(n).label()));
    for g in sounds::GROUPS {
        let own = PRISM_PATCHES.iter().map(|(n, _)| *n).filter(|n| sounds::group(Some(n)) == g);
        let more = sounds::SYNTH.iter().filter(|s| s.0 == g).map(|s| s.1);
        v.extend(own.chain(more).map(|n| Instrument::prism(Some(n)).label()));
        for s in crate::model::Synth::ALL.into_iter().flat_map(|s| s.sounds()).filter(|s| s.0 == g) {
            v.push(format!("{g} · {}", s.1));
        }
        for m in crate::models::all().iter().filter(|m| m.group == g) {
            v.push(Instrument::model(m.id, None).label());
            v.extend(crate::models::sounds_of(m.id).map(|s| Instrument::model(m.id, Some(s)).label()));
        }
        if g == "Drums" {
            v.push(Instrument::kit().label());
            v.extend(sounds::KITS.iter().map(|k| Instrument::drums(k.0).label()));
        }
    }
    v.extend(SAMPLER_INSTRUMENTS.iter().map(|n| Instrument::sampler(n).label()));
    v.push(Instrument::prism(None).label());
    v.extend(crate::gear::ports().iter().map(|p| Instrument::gear(p).label()));
    v.extend(crate::model::Synth::ALL.map(|s| format!("Synth · {}", s.plain())));
    v
}

/// How the song written as code names an instrument: as it's listed, but one made from a
/// recording by all there is to it.
pub fn written(i: &Instrument) -> String {
    match i {
        // Its knobs are written as any instrument's are.
        Instrument::Gear { port, channel, program, hear, ms, .. } => {
            let i = Instrument::Gear {
                port: port.clone(),
                channel: *channel,
                program: *program,
                hear: *hear,
                ms: *ms,
                values: vec![],
            };
            format!("{OUTSIDE}{}", serde_json::to_string(&i).unwrap_or_default())
        }
        Instrument::Font { path, name, .. } => {
            let mut i = i.clone();
            i.values_mut().clear();
            format!("{}{} · {name}", Instrument::font_kind(path), serde_json::to_string(&i).unwrap_or_default())
        }
        Instrument::Model { .. } | Instrument::Prism { .. } if whole(i) => {
            let mut i = i.clone();
            i.values_mut().clear();
            format!("{GIVEN}{}", serde_json::to_string(&i).unwrap_or_default())
        }
        Instrument::Sampler { sample: Some(r), instrument, .. } if !r.zones.is_empty() => {
            format!("{SEVERAL}{instrument} · {}", serde_json::to_string(r).unwrap_or_default())
        }
        Instrument::Sampler { sample: Some(r), .. } => {
            let how = match (&r.chops[..], r.hold) {
                ([], true) => "held".to_string(),
                ([], false) => "once".into(),
                (c, _) => c.iter().map(|t| format!("{t}")).collect::<Vec<_>>().join(","),
            };
            format!("{RECORDED}{} · {how} · {}", r.note, r.path)
        }
        Instrument::Prism { .. } if (0..3).any(|o| i.table(o).is_some()) => {
            // One for each oscillator that has one, A's first.
            let all = [0, 1, 2].map(|o| i.table(o).map(|t| t.to_text()).unwrap_or_default()).join(",");
            format!("{DRAWN}{} · {}", all.trim_end_matches(','), i.label())
        }
        _ => i.label(),
    }
}

/// Whether there's more to it than a name can say: recordings, or something drawn.
fn whole(i: &Instrument) -> bool {
    !i.given().0.is_empty() || !i.samples().is_empty() || !i.shapes().is_empty() || !i.morphs().is_empty()
}

pub fn instrument_from(label: &str) -> Option<Instrument> {
    if let Some(name) = label.strip_prefix(crate::mine::MINE) {
        return crate::mine::get(name);
    }
    if let Some(port) = label.strip_prefix(crate::model::GEAR) {
        return Some(Instrument::gear(port));
    }
    if let Some(i) = label.strip_prefix(OUTSIDE).or(label.strip_prefix(GIVEN)) {
        return serde_json::from_str(i).ok();
    }
    if let Some(r) = label.strip_prefix(crate::model::FONT).or(label.strip_prefix(crate::model::SFZ)) {
        // (What it's called comes after, for whoever reads it.)
        let mut i: Instrument = serde_json::Deserializer::from_str(r).into_iter().next()?.ok()?;
        if let Instrument::Font { path, preset, values, .. } = &mut i {
            *values = crate::fonts::settings(Path::new(path), preset);
        }
        return Some(i);
    }
    if let Some(r) = label.strip_prefix(SEVERAL) {
        let (name, r) = r.split_once(" · ")?;
        let sample = Some(serde_json::from_str(r).ok()?);
        return Some(Instrument::Sampler { instrument: name.into(), values: vec![], sample });
    }
    if let Some(r) = label.strip_prefix(RECORDED) {
        let mut p = r.splitn(3, " · ");
        let (note, how, path) = (p.next()?.parse().ok()?, p.next()?, p.next()?);
        let hold = how == "held";
        let chops = how.split(',').filter_map(|t| t.parse().ok()).collect();
        let name = Path::new(path).file_stem()?.to_string_lossy().into_owned();
        let sample = Some(crate::model::Recorded { path: path.into(), note, hold, chops, zones: vec![], turns: false });
        return Some(Instrument::Sampler { instrument: name, values: vec![], sample });
    }
    if let Some((waves, base)) = label.strip_prefix(DRAWN).and_then(|r| r.split_once(" · ")) {
        let mut i = instrument_from(base)?;
        waves.split(',').take(3).enumerate().for_each(|(o, w)| i.set_table(o, crate::waveform::Table::from_text(w)));
        return Some(i);
    }
    // The names before the comma are as scripts and older versions have them.
    if matches!(label, "Kit" | "Drum kit") {
        return Some(Instrument::kit());
    }
    if let Some(name) = label.strip_prefix("Sampler · ").or(label.strip_prefix("Real · ")) {
        return Some(Instrument::sampler(name));
    }
    if let Some(name) = label.strip_prefix("Drum kit · ") {
        return Some(Instrument::drums(name));
    }
    let (group, name) = label.split_once(" · ")?;
    if group != "Prism" && !crate::sounds::GROUPS.contains(&group) {
        return None;
    }
    if let Some(i) = Instrument::own(name).or_else(|| Instrument::model_named(group, name)) {
        return Some(i);
    }
    let name = crate::model::SOUNDS.iter().find(|(_, plain)| *plain == name).map_or(name, |(n, _)| *n);
    Some(Instrument::prism((name != "Init").then_some(name)))
}

/// What else a synth's control sets as it's set to this: the knobs of an effect, where they're of use
/// to begin with; and how much one thing moves another, some rather than none.
pub(super) fn goes_with(inst: &Instrument, id: &str, v: f32) -> Vec<(String, f32)> {
    let Instrument::Prism { .. } = inst else { return vec![] };
    let was = inst.at(id, 0.0);
    if let Some(n) = id.strip_prefix("fx").and_then(|r| r.strip_suffix("_type")) {
        let kind = v.round() as i32;
        let new =
            crate::devices::all().iter().find(|d| kind > 0 && kind != was.round() as i32 && d.engine == Some(kind));
        let knobs = new.into_iter().flat_map(|d| d.params[1..9].iter().enumerate()).filter(|(_, p)| !p.hidden);
        return knobs.map(|(k, p)| (format!("fx{n}_{}", (b'a' + k as u8) as char), p.def)).collect();
    }
    if let Some(n) = id.strip_prefix("mod").and_then(|r| r.strip_suffix("_source"))
        && v == 0.0
        && was != 0.0
    {
        return vec![(format!("mod{n}_dest"), 0.0), (format!("mod{n}_amount"), 0.0)];
    }
    if let Some(n) = id.strip_prefix("mod").and_then(|r| r.strip_suffix("_dest"))
        && v != 0.0
        && inst.at(&format!("mod{n}_amount"), 0.0) == 0.0
    {
        return vec![(format!("mod{n}_amount"), 0.3)];
    }
    vec![]
}

/// Every plugin, each file looked at in a process of its own: one that crashes or hangs is put
/// on a list and left alone from then on, and Prismo carries on.
pub fn scan_safely() -> Vec<crate::clap_host::Info> {
    let blocked_file = data_dir().join("blocked-plugins.json");
    let mut blocked: Vec<PathBuf> =
        std::fs::read_to_string(&blocked_file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let Ok(exe) = std::env::current_exe() else { return crate::clap_host::scan() };
    let mut out = Vec::new();
    for f in crate::clap_host::files() {
        if blocked.contains(&f) {
            continue;
        }
        let child = std::process::Command::new(&exe)
            .arg("--plugins")
            .arg(&f)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn();
        let Ok(mut child) = child else { continue };
        let started = Instant::now();
        let ok = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st.success(),
                Ok(None) if started.elapsed() > Duration::from_secs(20) => {
                    let _ = child.kill();
                    break false;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break false,
            }
        };
        if !ok {
            blocked.push(f);
            continue;
        }
        let mut text = String::new();
        if let Some(mut so) = child.stdout.take() {
            use std::io::Read;
            let _ = so.read_to_string(&mut text);
        }
        out.extend(crate::clap_host::parse_listing(&text));
    }
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(&blocked_file, serde_json::to_string(&blocked).unwrap_or_default());
    out
}

/// Plugins in their own processes, if that was chosen last time.
pub fn load_sandbox() {
    crate::sandbox::tidy();
    if std::fs::read_to_string(data_dir().join("sandbox")).is_ok_and(|s| s.trim() == "on") {
        crate::sandbox::set_enabled(true);
    }
}

/// Where a plugin's presets are kept.
pub(super) fn presets_dir(id: &str) -> PathBuf {
    data_dir().join("presets").join(sanitize(id))
}

/// The knobs of one's own that a kept sound comes with, in place of the last sound's.
pub(super) fn put_knobs(s: &mut Set, track: u64, name: &str) {
    let mut new = crate::mine::knobs(name);
    for k in &mut new {
        k.id = s.new_id();
    }
    let Some(t) = s.track_mut(track) else { return };
    let sounds =
        |m: &Modulator| m.turned().is_some() && m.routes.iter().all(|r| matches!(r.target, Target::Instrument { .. }));
    if !new.is_empty() {
        t.mods.retain(|m| !sounds(m));
    }
    t.mods.extend(new);
    t.mods.truncate(crate::audio::MAX_MODS);
}

/// A plugin's presets, by name.
pub fn presets(id: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(presets_dir(id))
        .map(|r| {
            r.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension()? == "state").then(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()))?
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

impl App {
    /// The clip begun with something ready-made, if it's still just that and it's the one in hand; and
    /// what's next to try in its place.
    pub(super) fn another(&self) -> Option<(u64, &'static crate::patterns::Pattern)> {
        use crate::patterns::Part;
        let (id, with) = self.ready?;
        let (t, c) = self.set.clip(id)?;
        if self.recording || self.open != Some(id) && !self.selected.contains(&id) {
            return None;
        }
        let first = panel::part_for(t);
        // After all the chords, the tunes, and the other way about.
        let then = match first {
            Part::Chords => Some(Part::Melody),
            Part::Melody => Some(Part::Chords),
            _ => None,
        };
        let bar = time::bar_of(&self.set, c.start + 1e-6).2;
        let of = |part| crate::patterns::of(part, bar);
        let all: Vec<_> = of(first).into_iter().chain(then.into_iter().flat_map(of)).collect();
        let at = all.iter().position(|p| p.name == c.name && p.notes_in(with, bar) == c.notes)?;
        let next = all[(at + 1) % all.len()];
        // One that's longer mustn't go over what comes after.
        let end = c.start + c.length.max(next.length_in(bar));
        let room = !t.clips.iter().any(|x| x.id != id && x.start < end - 1e-6 && x.start + x.length > c.start + 1e-6);
        room.then_some((id, next))
    }

    /// The sound to try after one that's just been picked, if that's still the last thing done: its
    /// track, what it's called, and what the one there now is.
    pub(super) fn next_sound(&self) -> Option<(u64, String, String)> {
        let (id, label, edits) = self.picked_sound.as_ref()?;
        let still = *edits == self.edits && self.track == Some(*id) && !self.recording;
        still.then(|| self.after_sound(*id, label))?
    }

    pub(super) fn after_sound(&self, id: u64, label: &str) -> Option<(u64, String, String)> {
        let all: Vec<String> = self.sound_menu(self.set.track(id)?).into_iter().filter(|s| s != panel::MORE).collect();
        let at = all.iter().position(|s| s == label)?;
        let name = label.split_once(" · ").map_or(label, |x| x.1);
        (all.len() > 1).then(|| (id, all[(at + 1) % all.len()].clone(), name.to_string()))
    }

    /// The drums there are rows for: the ones most beats are made of, and whatever else this track uses.
    pub(super) fn drums_shown(&self, t: &crate::model::Track) -> Vec<(u8, String)> {
        let clips = t.clips.iter().chain(t.slots.iter().map(|s| &s.clip));
        let used: HashSet<u8> = clips.flat_map(|c| c.notes.iter().map(|n| n.key)).collect();
        let own = |key: u8| {
            self.set.layers(t.id).any(|l| l.hears.is_some_and(|h| h.instead && (h.low..=h.high).contains(&key)))
        };
        let touched = |key: &u8| self.drums_hit.0 == self.open && self.drums_hit.1.contains(key);
        let shows = |(key, name): &&(u8, String)| {
            self.all_drums || grid::MAIN.contains(&name.as_str()) || used.contains(key) || own(*key) || touched(key)
        };
        crate::instrument::kit_pads().iter().filter(shows).cloned().collect()
    }

    pub(super) fn send_note(&mut self, key: u8, on: bool) {
        let Some(track) = self.open_clip().map(|(t, _)| t.id).or(self.track) else { return };
        self.send(if on { Command::NoteOn { track, key, velocity: 0.8 } } else { Command::NoteOff { track, key } });
    }

    /// Play a track a note, to hear what its sound is now, unless the song's already playing it.
    pub(super) fn try_sound(&mut self, id: u64) {
        if let Some(t) = self.set.track(id) {
            let low = t.name.to_lowercase().contains("bass") || t.instrument.label().starts_with("Bass");
            let key = if low || t.instrument.is_drums() { 36 } else { 60 };
            self.sound_note(id, key);
        }
    }

    /// The layer that plays instead of one of a kit's drums, if there is one.
    pub(super) fn drum_layer(&self, track: u64, key: u8) -> Option<u64> {
        let its = |l: &&crate::model::Track| l.hears.is_some_and(|h| h.instead && h.low == key && h.high == key);
        self.set.layers(track).find(its).map(|l| l.id)
    }

    /// Which kit one of a kit's drums is from, if it's as one of them has it.
    pub fn drum_from(&self, track: u64, key: u8) -> Option<Option<&'static str>> {
        match self.drum_layer(track, key).and_then(|l| self.set.track(l)) {
            Some(l) => {
                let as_is = l.hears.is_some_and(|h| h.transpose == 0) && matches!(l.instrument, Instrument::Kit { .. });
                crate::drums::whose(&l.instrument, key).filter(|_| as_is)
            }
            None => crate::drums::whose(&self.set.track(track)?.instrument, key),
        }
    }

    /// Play a track this note, unless the song's playing.
    pub(super) fn sound_note(&mut self, id: u64, key: u8) {
        self.sound_at(id, key, 0.8);
    }

    pub(super) fn sound_at(&mut self, id: u64, key: u8, velocity: f32) {
        if self.playing {
            return;
        }
        for (track, key, _) in std::mem::take(&mut self.taste) {
            self.send(Command::NoteOff { track, key });
        }
        self.send(Command::NoteOn { track: id, key, velocity });
        self.taste = vec![(id, key, std::time::Instant::now() + Duration::from_millis(600))];
    }

    /// Play a track this chord, unless the song's playing.
    pub(super) fn sound_chord(&mut self, id: u64, keys: &[u8]) {
        if self.playing {
            return;
        }
        for (track, key, _) in std::mem::take(&mut self.taste) {
            self.send(Command::NoteOff { track, key });
        }
        let end = std::time::Instant::now() + Duration::from_millis(1200);
        for key in keys {
            self.send(Command::NoteOn { track: id, key: *key, velocity: 0.7 });
            self.taste.push((id, *key, end));
        }
    }

    /// A track that plays a recording on the keys, ready to be played.
    pub(super) fn make_keys(&mut self, name: &str, audio: &[f32]) {
        let long = audio.len() as f64 / 2.0 / self.rate > crate::mine::LONGEST;
        let Some((audio, note)) = crate::mine::prepare(audio, self.rate) else {
            self.status = "There's nothing to hear in it".into();
            return;
        };
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, &format!("{name} on the keys"));
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| pool::write_wav(&path, &audio, self.rate as u32))
        {
            self.status = format!("Couldn't write its recording: {e}");
            return;
        }
        let inst = crate::mine::from_recording(name, &path, note);
        let title = format!("{name} keys");
        let mut made = 0;
        self.edit(|s| made = s.add_player(&title, inst));
        self.track = Some(made);
        if self.view != View::Studio {
            self.tab = Tab::Devices;
            self.panel = true;
        }
        self.set_piano(true);
        let cut = if long { format!(" (its first {:.0} seconds)", crate::mine::LONGEST) } else { String::new() };
        self.status = match note {
            Some(n) => {
                format!(
                    "Play {name}{cut} with your computer's keys. It sounds like {}",
                    roll::key_name(n.round() as u8)
                )
            }
            None => format!("Play {name}{cut} with your computer's keys. Out of tune? Set Its note"),
        };
        self.try_sound(made);
    }

    /// Audio files into the set: a sound each, a clip each at the playhead, on the selected
    /// audio track (or new ones).
    /// Audio made from the song itself: it's in time already.
    /// An effect's settings, or a whole chain, by name.
    pub(super) fn use_fx(&mut self, of: FxOf, name: &str) -> Task<Message> {
        match of {
            FxOf::One(id) => {
                let Some(kind) = self.set.device(id).map(|(_, d)| d.kind.clone()) else { return Task::none() };
                let Some(from) = crate::presets::get(Some(&kind), name).and_then(|v| v.into_iter().next()) else {
                    self.status = format!("Couldn't find {name}");
                    return Task::none();
                };
                self.edit(|s| {
                    if let Some(d) = s.device_mut(id) {
                        d.params = from.params;
                        d.room = from.room.or(d.room.take());
                    }
                });
                self.status = name.into();
                Task::none()
            }
            FxOf::All(track) => {
                let none = (name == "None").then(Vec::new);
                let Some(new) = none.or_else(|| crate::presets::get(None, name)) else {
                    self.status = format!("Couldn't find {name}");
                    return Task::none();
                };
                // Trying one after another: each takes the last one's place.
                let old = self.chain_put.take().filter(|p| p.0 == track).map(|p| p.1).unwrap_or_default();
                let mut ids = vec![];
                self.edit(|s| {
                    let new: Vec<_> = new.into_iter().map(|d| crate::model::Device { id: s.new_id(), ..d }).collect();
                    ids = new.iter().map(|d| d.id).collect();
                    let Some(t) = s.track_mut(track) else { return };
                    let at = t.devices.iter().position(|d| old.contains(&d.id)).unwrap_or(t.devices.len());
                    t.devices.retain(|d| !old.contains(&d.id));
                    let at = at.min(t.devices.len());
                    t.devices.splice(at..at, new);
                    t.automation
                        .retain(|l| !matches!(l.target, Target::Device { device, .. } if old.contains(&device)));
                });
                self.chain_put = Some((track, ids));
                self.chain_name = name.into();
                if name == "None" {
                    let whole = track == self.set.master.id;
                    let was = if whole { "The song sounds as it was" } else { "It sounds as it was recorded" };
                    self.status = format!("Those effects are gone. {was}");
                    return Task::none();
                }
                let on = self.set.track(track).map(|t| t.name.clone()).unwrap_or_default();
                let shown = self.set.track(track).is_some_and(|t| self.ready_shown(t));
                self.status = if shown {
                    format!("{name} is on {on}. Press Play to hear it, and “None” to take it off")
                } else {
                    format!("{name} is on {on}. Undo ({}) takes it off", tips::keys("Cmd+Z"))
                };
                // The others stay in sight, to be tried.
                if shown {
                    return Task::none();
                }
                self.show_newest(track)
            }
        }
    }
}
