// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Bringing sound in: files as clips, clips as sound, and a loop as a song.

use super::*;

impl App {
    /// Turn a clip into audio where it is. A recording keeps its place, with its fades, pitch and
    /// stretching made part of it. Notes, played by the track with its effects, go on a track of
    /// their own beneath, and the clip they came from is muted.
    /// A recording's parts, on tracks of their own in a group under it, which is quiet from now on.
    pub(super) fn lay_parts(&mut self, id: u64, files: Vec<(PathBuf, Arc<Audio>)>) {
        let Some((track, clip)) = self.set.clip(id).map(|(t, c)| (t.clone(), c.clone())) else { return };
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let mut sounds = vec![];
        let mut first = None;
        self.edit(|s| {
            let group = s.add_track_of(&format!("{} parts", clip.name), Kind::Group, Instrument::kit());
            let mut made = vec![group];
            for ((path, _), name) in files.iter().zip(crate::parts::NAMES) {
                let stored = base.as_ref().and_then(|b| path.strip_prefix(b).ok()).unwrap_or(path);
                let sound = s.new_id();
                s.sounds.push(Sound { id: sound, name: name.into(), path: stored.to_string_lossy().into_owned() });
                sounds.push(sound);
                let t = s.add_track_of(name, Kind::Audio, Instrument::kit());
                made.push(t);
                let new = s.add_clip(t, clip.start, clip.length);
                if let Some(c) = new.and_then(|n| s.clip_mut(n)) {
                    let audio = clip.audio.clone().map(|a| AudioPart { sound, ..a });
                    *c = crate::model::Clip { id: c.id, name: name.into(), audio, takes: vec![], ..clip.clone() };
                }
                if let Some(t) = s.track_mut(t) {
                    t.output = Some(group);
                }
            }
            // They go on through what the track had, at its level.
            if let Some(g) = s.track_mut(group) {
                (g.volume, g.pan, g.shift, g.output) = (track.volume, track.pan, track.shift, track.output);
            }
            if let Some(c) = s.clip_mut(id) {
                c.mute = true;
            }
            // Beside where it was.
            let mut moved: Vec<_> = s.tracks.iter().filter(|t| made.contains(&t.id)).cloned().collect();
            s.tracks.retain(|t| !made.contains(&t.id));
            moved.sort_by_key(|t| made.iter().position(|m| *m == t.id));
            let at = s.tracks.iter().position(|t| t.id == track.id).map_or(s.tracks.len(), |i| i + 1);
            s.tracks.splice(at..at, moved);
            first = made.get(1).copied();
        });
        for (sound, (_, a)) in sounds.into_iter().zip(files) {
            self.pool.sounds.insert(sound, a);
        }
        self.track = first;
        self.send_pool();
        self.status = "In four parts, on tracks of their own. The whole recording is muted".into();
    }

    pub(super) fn turn_to_audio(&mut self, id: u64) {
        let Some((t, c)) = self.set.clip(id) else { return };
        let (track, clip) = (t.clone(), c.clone());
        let notes = clip.audio.is_none();
        let mut alone = self.set.clone();
        alone.tracks.retain(|x| x.id == track.id);
        alone.master.devices.clear();
        alone.master.mods.clear();
        alone.master.automation.clear();
        (alone.master.volume, alone.master.pan, alone.master.mute) = (0.0, 0.0, false);
        let Some(x) = alone.tracks.first_mut() else { return };
        x.clips.retain(|c| c.id == id);
        x.clips.iter_mut().for_each(|c| c.mute = false);
        x.slots.clear();
        x.sends.clear();
        (x.volume, x.pan, x.mute, x.solo, x.output) = (0.0, 0.0, false, false, None);
        // So does how early or late it is.
        x.shift = 0.0;
        // Its fader and pan go on being the track's.
        let fader = |g: &Target| matches!(g, Target::Volume | Target::Pan | Target::Send { .. });
        x.automation.retain(|l| !fader(&l.target));
        x.mods.iter_mut().for_each(|m| m.routes.retain(|r| !fader(&r.target)));
        if !notes {
            x.devices.clear();
            x.automation.clear();
            x.mods.clear();
        }
        let mut pool = self.pool.clone();
        audio::fill_variants(&alone, &mut pool);
        let all = audio::bounce(&alone, &pool, self.rate, if notes { 6.0 } else { 0.0 });
        let at = |b: f64| ((time::seconds(&self.set, b) * self.rate).round() as usize * 2).min(all.len());
        let (from, to) = (at(clip.start), at(clip.start + clip.length));
        // What rings on after its end, till it can't be heard.
        let rings = all[to..].iter().rposition(|v| v.abs() > 5e-4).map_or(to, |i| to + i / 2 * 2 + 2);
        let mut sound = all[from..if notes { rings.max(to) } else { to }].to_vec();
        if sound.is_empty() {
            self.status = "There's nothing to hear in it".into();
            return;
        }
        let long = sound.len() / 2;
        let end = (0.005 * self.rate) as usize;
        for (i, f) in sound.chunks_exact_mut(2).enumerate().skip(long.saturating_sub(end)) {
            let g = (long - i) as f32 / end as f32;
            f[0] *= g;
            f[1] *= g;
        }
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, &format!("{} audio", clip.name));
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| pool::write_wav(&path, &sound, self.rate as u32))
        {
            self.status = format!("Couldn't write it: {e}");
            return;
        }
        let base = self.path.as_ref().and_then(|p| p.parent());
        let stored = base.and_then(|b| path.strip_prefix(b).ok()).unwrap_or(&path).to_string_lossy().into_owned();
        let steady = time::steady(&self.set, clip.start, clip.start + clip.length);
        let tempo = steady.then(|| time::tempo_at(&self.set, clip.start));
        let last = time::beat_at(&self.set, time::seconds(&self.set, clip.start) + long as f64 / self.rate);
        let (mut new, mut made) = (0, id);
        self.edit(|s| {
            new = s.new_id();
            s.sounds.push(Sound { id: new, name: clip.name.clone(), path: stored });
            let part = AudioPart { sound: new, warp: tempo, ..Default::default() };
            if !notes {
                if let Some(c) = s.clip_mut(id) {
                    c.audio = Some(part);
                    c.looped = None;
                    c.takes.clear();
                }
                return;
            }
            let (tid, cid) = (s.new_id(), s.new_id());
            let mut t = crate::model::Track {
                id: tid,
                name: format!("{} audio", track.name),
                kind: Kind::Audio,
                instrument: Instrument::kit(),
                arm: false,
                ..track.clone()
            };
            t.slots.clear();
            t.devices.clear();
            t.mods.clear();
            t.note_fx.clear();
            t.hears = None;
            t.mine = None;
            t.automation.retain(|l| fader(&l.target));
            // A fader the clip moved is in the sound already.
            for x in clip.carries.iter().filter(|x| !x.points.is_empty()) {
                match x.target {
                    Target::Volume => t.volume = 0.0,
                    Target::Pan => t.pan = 0.0,
                    _ => continue,
                }
                t.automation.retain(|l| l.target != x.target);
            }
            t.clips = vec![Clip {
                id: cid,
                length: (last - clip.start).max(0.25),
                notes: vec![],
                moved: vec![],
                carries: vec![],
                takes: vec![],
                looped: None,
                script: None,
                audio: Some(part),
                ..clip.clone()
            }];
            let i = s.tracks.iter().position(|x| x.id == track.id).map_or(s.tracks.len(), |i| i + 1);
            s.tracks.insert(i, t);
            if let Some(c) = s.clip_mut(id) {
                c.mute = true;
            }
            made = cid;
        });
        self.pool.sounds.insert(new, Arc::new(Audio::new(sound)));
        self.send_pool();
        self.selected = vec![made];
        self.status = if notes {
            "It's audio now, on a track beneath. The notes are still there, muted".into()
        } else {
            "It's one piece of audio now".into()
        };
    }

    /// The open recording's tempo, for its field.
    pub(super) fn warp_said(&mut self) {
        let part = self.open_clip().and_then(|(_, c)| c.audio.as_ref()).map(|p| (p.sound, p.warp));
        let Some((sound, warp)) = part else { return };
        self.warp_text = warp.map(|b| format!("{b:.1}")).unwrap_or_default();
        if self.hits.0 != sound
            && let Some(a) = self.pool.sounds.get(&sound)
        {
            self.hits = (sound, crate::stretch::starts(&a.data, self.rate));
        }
    }

    /// Stretch what warped clips need (on a worker).
    pub(super) fn make_variants(&mut self) -> Task<Message> {
        let mut want = audio::wanted_variants(&self.set, &self.pool);
        want.retain(|j| !self.making.contains(&j.key));
        if want.is_empty() {
            return Task::none();
        }
        for j in &want {
            self.making.insert(j.key);
        }
        let jobs: Vec<(pool::Job, Arc<Audio>)> =
            want.into_iter().filter_map(|j| self.pool.sounds.get(&j.key.sound).cloned().map(|a| (j, a))).collect();
        let rate = self.rate;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    jobs.into_iter().map(|(v, a)| (v.key, Arc::new(pool::make_variant(&a, &v, rate)))).collect()
                })
                .await
                .unwrap_or_default()
            },
            Message::VariantsMade,
        )
    }

    /// What a looper's playing, as a clip on a track of its own, where it was played.
    pub(super) fn loop_to_song(&mut self, device: u64) {
        let Some((sound, beats, from)) = crate::effects::looper(device).and_then(|f| f.take()) else {
            self.status = "There's no loop yet. Press Record first".into();
            return;
        };
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, "Loop");
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| pool::write_wav(&path, &sound, self.rate as u32))
        {
            self.status = format!("Couldn't write it: {e}");
            return;
        }
        let (here, playhead) = (self.track, self.playhead);
        let bpm = beats as f64 * 60.0 * self.rate / (sound.len() / 2) as f64;
        self.track = None;
        self.playhead = from.max(0.0);
        let _ = self.own_audio(vec![(path, Ok(Arc::new(Audio::new(sound))))]);
        self.playhead = playhead;
        let new = self.track;
        self.track = here;
        if let Some(c) = new.and_then(|t| self.set.track(t)).and_then(|t| t.clips.first()).map(|c| c.id) {
            let beats = (beats as f64 * 1000.0).round() / 1000.0;
            // As one step with adding it.
            self.gesture(|s| {
                if let Some(c) = s.clip_mut(c) {
                    c.length = beats;
                    c.looped = Some(crate::model::Looped { start: 0.0, end: beats, from: 0.0 });
                    if let Some(a) = &mut c.audio {
                        a.warp = Some(bpm);
                    }
                }
            });
            let _ = self.act(Message::Released);
        }
        if let Some(f) = crate::effects::looper(device) {
            f.ask(crate::effects::Ask::Clear);
        }
        let bar = time::position(&self.set, from.max(0.0)).0;
        self.status =
            format!("It's in your song on a track of its own, from bar {bar}. Drag its end to play it longer");
    }

    pub(super) fn own_audio(&mut self, files: Vec<(PathBuf, Result<Arc<Audio>, String>)>) -> Task<Message> {
        self.own_sound = true;
        let task = self.update(Message::AudioLoaded(files));
        self.own_sound = false;
        task
    }

    pub(super) fn add_audio_files(&mut self, files: Vec<(PathBuf, Result<Arc<Audio>, String>)>) {
        let (on, at) = self.drop.take().unwrap_or((self.track, self.playhead));
        let mut target = on.filter(|t| self.set.track(*t).is_some_and(|x| x.kind == Kind::Audio));
        let mut failed = vec![];
        let mut added = Vec::new();
        for (path, a) in files {
            match a {
                Ok(a) => added.push((path, a)),
                Err(e) => failed.push(format!("Couldn't bring in {}: {}", file_name(&path), why::why(&e))),
            }
        }
        if added.is_empty() {
            if !failed.is_empty() {
                self.status = few(&failed);
            }
            self.launcher.into = None;
            return;
        }
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let rate = self.rate;
        let mut new_sounds = vec![];
        // A loop comes in keeping time with the song, or sets the pace of an empty one.
        let loops: Vec<Option<(f64, f64)>> = added
            .iter()
            .map(|(p, a)| {
                let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                (!self.own_sound).then(|| crate::tempo::of_loop(&name, &a.data, rate)).flatten()
            })
            .collect();
        let empty = self.set.all_tracks().all(|t| t.clips.is_empty()) && self.set.tempo_changes.is_empty();
        let mut said = None;
        let mut made = vec![];
        let mut own = 0;
        let in_grid = self.view == View::Clips;
        self.edit(|s| {
            if empty && let Some((bpm, _)) = loops.iter().flatten().next() {
                s.tempo = (bpm * 10.0).round() / 10.0;
            }
            for ((path, a), found) in added.iter().zip(&loops) {
                let id = s.new_id();
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Sound".into());
                let stored = match &base {
                    Some(b) => path
                        .strip_prefix(b)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|_| path.to_string_lossy().into_owned()),
                    None => path.to_string_lossy().into_owned(),
                };
                s.sounds.push(Sound { id, name: name.clone(), path: stored });
                let secs = a.frames as f64 / rate;
                let end = match found {
                    Some((_, beats)) => at + beats,
                    None => time::beat_at(s, time::seconds(s, at) + secs),
                };
                // On the chosen track if there's room there, and if not on one of its own: two at once
                // on a track hide each other.
                let room = |t: &u64| {
                    let over = |c: &Clip| c.start < end - 1e-6 && at < c.start + c.length - 1e-6;
                    s.track(*t).is_some_and(|t| !t.clips.iter().any(over))
                };
                let track = match target.filter(room) {
                    Some(t) => t,
                    None => {
                        let t = s.add_track_of(&name, Kind::Audio, Instrument::kit());
                        own += 1;
                        t
                    }
                };
                target = Some(track);
                if let Some((bpm, _)) = found {
                    said = Some(match (empty, (bpm - s.tempo).abs() < 0.06) {
                        (true, _) => format!("{name} is a loop at {bpm:.0} BPM, so your song is now too"),
                        (_, true) => format!("{name} is a loop at {bpm:.0} BPM, the same as your song"),
                        _ => format!("{name} is a loop at {bpm:.0} BPM, stretched to your {:.0}", s.tempo),
                    });
                }
                if let Some(c) = s.add_clip(track, at, (end - at).max(0.25)) {
                    made.push(c);
                    let clip = s.clip_mut(c).unwrap();
                    clip.name = name;
                    clip.audio = Some(AudioPart {
                        sound: id,
                        offset: 0.0,
                        gain: 0.0,
                        fade_in: 0.0,
                        fade_out: 0.0,
                        reverse: false,
                        warp: found.map(|f| f.0),
                        transpose: 0.0,
                        ..Default::default()
                    });
                    // A loop that a song begins with goes on as long as that goes round.
                    if empty && found.is_some() && !in_grid {
                        edit::fill_loop(s, c);
                    }
                }
                new_sounds.push((id, a.clone()));
            }
        });
        for (id, a) in new_sounds {
            self.pool.sounds.insert(id, a);
        }
        self.track = target;
        for c in made {
            self.put_in_square(c);
        }
        self.send_pool();
        self.tempo = format!("{:.1}", self.set.tempo);
        self.status = match (failed.is_empty(), said, added.len()) {
            (false, ..) => few(&failed),
            (_, _, n) if n > 1 && own + 1 >= n => format!("Added {n} sounds, each on a track of its own"),
            (_, Some(s), _) => s,
            (_, _, 1) => "Added the sound. It isn't a loop, so it plays at its own speed".into(),
            (_, _, n) => format!("Added {n} sounds"),
        };
    }
}
