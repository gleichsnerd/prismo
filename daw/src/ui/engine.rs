// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Talking to the player: sending it the song, and hearing back from it and from what's plugged in.

use super::*;

/// Three notes going up, one after another, in both ears. Loud enough to be sure of, and no louder.
pub(super) fn test_sound(rate: f32) -> Vec<f32> {
    let each = 0.35;
    let mut out = Vec::new();
    for (i, hz) in [440.0f32, 554.37, 659.26].into_iter().enumerate() {
        let long = if i == 2 { 1.0 } else { each };
        for n in 0..(long * rate) as usize {
            let t = n as f32 / rate;
            let edge = (t / 0.01).min((long - t) / 0.05).clamp(0.0, 1.0);
            let x = (t * hz * std::f32::consts::TAU).sin() * (-t * 3.0).exp() * edge * 0.3;
            out.extend([x, x]);
        }
    }
    out
}

/// YIN pitch detection: the fundamental of a mono window, if it has one.
pub fn yin(x: &[f32], rate: f32) -> Option<f32> {
    let n = x.len() / 2;
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    if rms < 0.005 {
        return None;
    }
    let mut d = vec![0f32; n];
    for tau in 1..n {
        let mut s = 0.0;
        for i in 0..n {
            let v = x[i] - x[i + tau];
            s += v * v;
        }
        d[tau] = s;
    }
    let mut cum = 0.0;
    let mut dn = vec![1f32; n];
    for tau in 1..n {
        cum += d[tau];
        dn[tau] = d[tau] * tau as f32 / cum.max(1e-12);
    }
    let min_tau = (rate / 2000.0) as usize;
    let mut tau = (min_tau.max(2)..n - 1).find(|&t| dn[t] < 0.15 && dn[t] <= dn[t + 1])?;
    while tau + 1 < n && dn[tau + 1] < dn[tau] {
        tau += 1;
    }
    // Parabolic interpolation
    let (a, b, c) = (dn[tau - 1], dn[tau], dn[tau + 1]);
    let shift = 0.5 * (a - c) / (a - 2.0 * b + c).max(1e-9);
    Some(rate / (tau as f32 + shift.clamp(-1.0, 1.0)))
}

impl App {
    /// Wish's thread, feeding the player what its loops play.
    pub(super) fn start_script(&mut self) {
        let (shared, ring) = match &mut self.player {
            Some(p) => {
                let (tx, rx) = rtrb::RingBuffer::new(8192);
                p.send(Command::Script(rx));
                (Some(p.shared.clone()), Some(tx))
            }
            None => (None, None),
        };
        if shared.is_some() {
            self.script = Some(crate::script::spawn(shared, ring, self.rate));
        }
    }

    /// Open the audio again, as `audio_setup` says: everything is made afresh at its rate.
    pub(super) fn reopen_audio(&mut self) -> Task<Message> {
        let _ = std::fs::create_dir_all(data_dir());
        let _ =
            std::fs::write(data_dir().join("audio.json"), serde_json::to_string(&self.audio_setup).unwrap_or_default());
        self.capture_states();
        self.script = None;
        self.player = None;
        self.output = None;
        self.out_channels = audio::channels(self.audio_setup.device.as_deref());
        match audio::open_with(&self.audio_setup) {
            Ok((o, h)) => {
                self.rate = h.rate;
                self.output = Some(o);
                self.player = Some(h);
                self.status = format!("Playing through {}", self.audio_name());
            }
            Err(e) => self.status = format!("No audio: {e}"),
        }
        self.sent.clear();
        self.pool.sounds.clear();
        self.pool.variants.clear();
        self.pool.rate = self.rate;
        self.start_script();
        if let Some(p) = &mut self.player
            && self.mpe
        {
            p.send(Command::Mpe(true));
        }
        self.sync();
        if self.player.is_some() {
            // The new player hasn't been told any of this.
            (self.watching, self.focus) = (u64::MAX, u64::MAX);
            self.bluetooth_again();
            let said = std::mem::take(&mut self.status);
            self.wires_again();
            self.beats_again();
            self.lead_again();
            self.net.over_again();
            self.status = said;
        }
        self.load_sounds()
    }

    pub fn audio_name(&self) -> String {
        match &self.output {
            Some(o) => format!(
                "{} · {} Hz{}",
                o.output_name,
                self.rate as u32,
                match o.input() {
                    audio::InputState::Open(i) => format!(" · input {i}"),
                    audio::InputState::Opening => " · input opening".into(),
                    audio::InputState::Failed(e) => format!(" · no input: {e}"),
                    audio::InputState::Closed => String::new(),
                }
            ),
            None => "No audio device".into(),
        }
    }

    /// Send the set to the player, with new engines for tracks whose instrument changed and
    /// devices it hasn't got.
    pub(super) fn sync(&mut self) {
        self.stale = true;
        self.plan = plan::plan(&self.set);
        self.load_compared();
        // An audio track armed: now there's a use for the input.
        let comes_back = |t: &crate::model::Track| {
            matches!(t.instrument, Instrument::Gear { hear: Some(_), .. })
                || t.devices.iter().any(|d| d.kind == "outside")
        };
        if self.set.all_tracks().any(|t| t.arm && t.kind == Kind::Audio && t.from.of_card() || comes_back(t))
            && let Some(o) = &mut self.output
        {
            o.listen();
        }
        self.rooms_changed();
        if self.player.is_none() {
            // No sound card: plugins still load, for their controls and windows.
            let mut want: Vec<(u64, Option<Instrument>, Option<crate::model::Device>)> = Vec::new();
            for t in self.set.all_tracks() {
                if matches!(t.instrument, Instrument::Plugin { .. })
                    && t.kind == Kind::Instrument
                    && !self.plugins.contains_key(&t.id)
                {
                    want.push((t.id, Some(t.instrument.clone()), None));
                }
                for d in &t.devices {
                    if d.kind.starts_with("clap:") && !self.plugins.contains_key(&d.id) {
                        want.push((d.id, None, Some(d.clone())));
                    }
                }
            }
            for (owner, inst, dev) in want {
                let ui = match (inst, dev) {
                    (Some(i), _) => Running::new_plugin(&i, self.rate as f32).map(|(_, ui)| ui),
                    (_, Some(d)) => crate::devices::Running::for_device(&d, self.rate as f32).and_then(|(_, ui)| ui),
                    _ => None,
                };
                if let Some(ui) = ui {
                    self.plugins.insert(owner, ui);
                }
            }
            // And a SoundFont's still looked into, for what else is in it and whether it's there at all.
            let mut wanted = vec![];
            for t in self.set.all_tracks() {
                if let Instrument::Font { path, preset, name, .. } = &t.instrument
                    && !self.fonts.iter().any(|f| f.path == Path::new(path))
                    && !self.fonts_lost.iter().any(|l| (&l.0, &l.1) == (path, preset))
                {
                    wanted.push((path.clone(), preset.clone(), name.clone()));
                }
            }
            self.fetch_fonts(wanted);
            return;
        }
        let Some(player) = &mut self.player else { return };
        player.collect();
        let mut instruments = Vec::new();
        let mut values = Vec::new();
        let mut wanted = Vec::new();
        let mut replaced = Vec::new();
        for t in self.set.all_tracks() {
            if t.kind != Kind::Instrument {
                continue;
            }
            match self.sent.get(&t.id) {
                Some(old) if old == &t.instrument => {}
                Some(old) if old.same_base(&t.instrument) => {
                    // Only values changed: set the ones that differ.
                    for (id, v) in t.instrument.values() {
                        if old.value(id) != Some(*v)
                            && let Some(i) = crate::params::index_of(&t.instrument, id)
                        {
                            values.push((t.id, i, *v));
                        }
                    }
                    // Values gone back to their defaults.
                    for (id, _) in old.values() {
                        if t.instrument.value(id).is_none()
                            && let Some(i) = crate::params::index_of(&t.instrument, id)
                        {
                            values.push((
                                t.id,
                                i,
                                t.instrument.at(id, crate::params::instrument(&t.instrument)[i].def),
                            ));
                        }
                    }
                    self.sent.insert(t.id, t.instrument.clone());
                }
                _ => {
                    // Read first, and it's played once it has been.
                    if let Instrument::Font { path, preset, name, .. } = &t.instrument
                        && crate::fonts::ready(path, preset).is_none()
                    {
                        if !self.fonts_lost.iter().any(|l| (&l.0, &l.1) == (path, preset)) {
                            wanted.push((path.clone(), preset.clone(), name.clone()));
                        }
                        continue;
                    }
                    let made = if matches!(t.instrument, Instrument::Plugin { .. }) {
                        Running::new_plugin(&t.instrument, player.rate as f32).map(|(r, ui)| (r, Some(ui)))
                    } else {
                        Running::new(&t.instrument, player.rate as f32).map(|r| (r, None))
                    };
                    match made {
                        Some((r, ui)) => {
                            instruments.push((t.id, r));
                            self.sent.insert(t.id, t.instrument.clone());
                            match ui {
                                Some(ui) => self.plugins.insert(t.id, ui),
                                None => self.plugins.remove(&t.id),
                            }
                            .inspect(|old| {
                                old.close_gui();
                                replaced.push(t.id);
                            });
                        }
                        None => self.status = format!("Couldn't load {}", t.instrument.label()),
                    }
                }
            }
        }
        let mut devices = Vec::new();
        let mut live = HashSet::new();
        for t in self.set.all_tracks() {
            for d in &t.devices {
                live.insert(d.id);
                // A box outside that's plugged in elsewhere, or takes another time, is another.
                if d.kind == "outside" {
                    let now = [d.params[0].to_bits(), d.params[4].to_bits()];
                    if self.boxes.insert(d.id, now).is_some_and(|was| was != now) {
                        self.sent_devices.remove(&d.id);
                    }
                }
                if !self.sent_devices.contains(&d.id) {
                    match crate::devices::Running::for_device(d, player.rate as f32) {
                        Some((r, ui)) => {
                            devices.push((d.id, r));
                            if let Some(ui) = ui {
                                self.plugins.insert(d.id, ui);
                            }
                        }
                        None => self.status = format!("Couldn't load {}", d.kind),
                    }
                    self.sent_devices.insert(d.id);
                }
            }
        }
        self.sent_devices.retain(|d| live.contains(d));
        // A plugin whose track or device has gone (its window with it).
        let gone: Vec<u64> = self
            .plugins
            .keys()
            .copied()
            .filter(|k| {
                !live.contains(k)
                    && !self.set.track(*k).is_some_and(|t| matches!(t.instrument, Instrument::Plugin { .. }))
            })
            .collect();
        self.sent.retain(|id, _| self.set.track(*id).is_some_and(|t| t.kind == Kind::Instrument));
        if let Some(s) = &self.script {
            let _ = s.tx.send(crate::script::ToScript::Set(Arc::new(self.set.clone())));
        }
        let mut set = self.set.clone();
        if self.lead.is_some() {
            // Whoever's followed says how fast: the song's own changes wait till it's alone.
            set.tempo_changes.clear();
        }
        let song =
            Command::Song { set: Arc::new(set), plan: Arc::new(self.plan.clone()), instruments, devices, values };
        if !player.send(song) {
            self.status = "The audio thread is behind".into();
        }
        for k in gone {
            self.plugin_gone(k);
        }
        for owner in replaced {
            self.leave_window(owner);
        }
        self.fetch_fonts(wanted);
    }

    /// Plugins whose other settings (A or B) are to be heard now are given them, whether it was a
    /// button that said so or Undo.
    fn load_compared(&mut self) {
        use base64::Engine as _;
        for d in self.set.all_tracks().flat_map(|t| &t.devices) {
            // (One that's yet to be loaded will be with what's to be heard.)
            let was = self.sent_b.insert(d.id, d.is_b());
            if was.is_some_and(|b| b != d.is_b())
                && let Some(p) = self.plugins.get(&d.id)
                && let Some(state) = &d.state
                && let Ok(state) = base64::engine::general_purpose::STANDARD.decode(state)
            {
                p.load_state(&state);
            }
        }
    }

    /// Whether an effect's two settings are the same, as far as can be told: a plugin may have more
    /// than it shows.
    pub(super) fn is_same(&self, d: &crate::model::Device) -> bool {
        !self.plugins.contains_key(&d.id) && d.other.as_ref().is_some_and(|o| o.params == d.params && o.room == d.room)
    }

    /// Put a track's instrument controls a modulator moved back where they rest (after it stops
    /// moving them).
    pub(super) fn settle(&mut self, track: u64, ids: Vec<String>) {
        let Some(t) = self.set.track(track) else { return };
        let mut out = Vec::new();
        for id in ids {
            if let Some(i) = crate::params::index_of(&t.instrument, &id) {
                let def = crate::params::instrument(&t.instrument)[i].def;
                out.push(Command::Value { track, index: i, value: t.instrument.at(&id, def) });
            }
        }
        for c in out {
            self.send(c);
        }
    }

    /// The instrument controls a modulator moves.
    pub(super) fn mod_inst_ids(&self, track: u64, m: u64, only: Option<usize>) -> Vec<String> {
        let Some(x) = self.set.track(track).and_then(|t| t.mods.iter().find(|x| x.id == m)) else { return vec![] };
        x.routes
            .iter()
            .enumerate()
            .filter(|(i, _)| only.is_none_or(|o| o == *i))
            .filter_map(|(_, r)| if let Target::Instrument { id } = &r.target { Some(id.clone()) } else { None })
            .collect()
    }

    pub(super) fn send(&mut self, c: Command) {
        if let Some(p) = &mut self.player {
            p.send(c);
        }
    }

    pub(super) fn send_pool(&mut self) {
        // How long a sound is was needed to bring what's backwards in an older song up to date.
        let (pool, rate) = (&self.pool, self.rate);
        let long = |id| pool.sounds.get(&id).map(|a| a.frames as f64 / rate);
        let old = |c: &crate::model::Clip| c.audio.as_ref().is_some_and(|p| p.from_end && long(p.sound).is_some());
        if self.set.tracks.iter().any(|t| t.clips.iter().any(old) || t.slots.iter().any(|s| old(&s.clip))) {
            self.set.settle(long);
            self.sync();
        }
        let p = Arc::new(self.pool.clone());
        self.send(Command::Pool(p));
    }

    pub(super) fn audio_part(&mut self, f: impl FnOnce(&mut AudioPart), gesture: bool) {
        let Some(id) = self.open else { return };
        let g = |s: &mut Set| {
            if let Some(p) = s.clip_mut(id).and_then(|c| c.audio.as_mut()) {
                f(p);
            }
        };
        if gesture { self.gesture(g) } else { self.edit(g) }
    }

    /// What the Stage's pad moves before anyone says: how bright the chosen track is and how much
    /// it rings, or where it sits and how loud it is.
    pub(super) fn pad_to_start(&self) -> (Option<Axis>, Option<Axis>) {
        let track = self.track.and_then(|id| self.set.track(id)).or(self.set.tracks.first());
        let Some(t) = track else { return (None, None) };
        let find = |label: &str| {
            let on = t.kind == Kind::Instrument;
            let p = crate::params::main(&t.instrument).iter().find(|p| on && p.label == label)?;
            Some((t.id, Target::Instrument { id: p.id.clone() }))
        };
        match (find("Brightness"), find("Resonance")) {
            (Some(x), Some(y)) => (Some(x), Some(y)),
            _ => (Some((t.id, Target::Pan)), Some((t.id, Target::Volume))),
        }
    }

    /// How far through what's playing from Browse is (0 to 1), while it is.
    pub fn heard_so_far(&self) -> Option<f32> {
        let h = self.heard.as_ref()?;
        let secs = h.audio.as_ref()?.frames as f32 / self.rate as f32;
        Some(h.began.elapsed().as_secs_f32() / secs.max(1e-3)).filter(|x| *x < 1.0)
    }

    /// Whether this is on its way, or playing.
    pub fn hearing(&self, what: &Hear) -> bool {
        self.heard.as_ref().is_some_and(|h| h.what == *what && (h.loading || self.heard_so_far().is_some()))
    }

    /// Whether there's somewhere to listen privately.
    pub(crate) fn can_cue(&self) -> bool {
        self.output.as_ref().is_some_and(|o| o.cue)
    }

    /// A controller message: learning, mappings, and the script's handlers.
    pub(super) fn midi_in(&mut self, m: [u8; 3]) {
        // A clock ticking isn't somebody playing.
        if m[0] < 0xf0 {
            self.touched = Some(std::time::Instant::now());
        }
        if let Some(s) = &self.script {
            let _ = s.tx.send(crate::script::ToScript::Midi(m));
        }
        if m[0] & 0xf0 == 0x90
            && m[2] > 0
            && let Some(why) = self.keys_unheard()
        {
            self.status = why;
        }
        if m[0] & 0xf0 != 0xb0 {
            return;
        }
        let (ch, cc, v) = ((m[0] & 0x0f) + 1, m[1], m[2] as f32 / 127.0);
        if let Some((track, target)) = self.learn.take() {
            let name = timeline::target_name(&self.set, track, &target);
            self.edit(|s| {
                s.mappings.retain(|x| !(x.channel == ch && x.cc == cc));
                s.mappings.push(crate::model::Mapping { channel: ch, cc, track, target });
            });
            self.learn_armed = false;
            self.status = format!("That knob turns {name} from now on. Setup lists it, to undo");
            return;
        }
        let maps: Vec<(u64, Target)> = self
            .set
            .mappings
            .iter()
            .filter(|x| x.channel == ch && x.cc == cc)
            .map(|x| (x.track, x.target.clone()))
            .collect();
        for (track, target) in maps {
            let Some((_, range, _)) = self.set.track(track).and_then(|t| plan::range_of(t, &target)) else { continue };
            let value = range.moved(range.min, v);
            self.set_control(track, &target, value);
            self.write_auto(track, target, value);
            self.dirty = true;
        }
    }

    /// Set a control where it rests (as a knob would).
    pub(super) fn set_control(&mut self, track: u64, target: &Target, value: f32) {
        let Some(t) = self.set.track_mut(track) else { return };
        match target {
            Target::Volume => t.volume = value,
            Target::Pan => t.pan = value,
            Target::Send { to } => {
                if let Some(s) = t.sends.iter_mut().find(|s| s.to == *to) {
                    s.level = value;
                }
            }
            Target::Device { device, param } => {
                if let Some(p) = t.devices.iter_mut().find(|d| d.id == *device).and_then(|d| d.params.get_mut(*param)) {
                    *p = value;
                }
            }
            Target::Instrument { id } => t.instrument.set_value(id, value),
            Target::Knob { knob } => {
                if let Some(m) = t.mods.iter_mut().find(|m| m.id == *knob) {
                    m.source = Source::Knob { value };
                }
            }
        }
    }

    pub(super) fn tick(&mut self) -> Task<Message> {
        let led = self.lead_tick();
        self.net_tick(false);
        self.keep_writing();
        let mut incoming = Vec::new();
        self.hear_wires(&mut incoming);
        self.decks_tick();
        self.trips();
        self.hear_bluetooth(&mut incoming);
        self.grid_tick();
        if !incoming.is_empty() {
            for m in incoming {
                self.midi_in(m);
            }
            self.sync();
        }
        if let Some((i, at, last)) = self.snap_at {
            // Reached the bar, or went round the loop (which ends on one).
            if self.playhead >= at - 1e-3 || self.playhead < last - 1e-3 {
                self.snap_at = None;
                return self.update(Message::SnapshotRecall(i));
            }
            self.snap_at = Some((i, at, self.playhead));
        }
        // Plugins' main-thread chores, and what their windows ask.
        let mut tasks = Vec::new();
        let mut restarted = vec![];
        let mut moved = vec![];
        for (owner, p) in &self.plugins {
            p.idle();
            if p.take_restarts() > 0 {
                restarted.push(p.info.name.clone());
            }
            if p.take_dirty() {
                self.dirty = true;
            }
            let m = p.take_moves();
            if !m.is_empty() {
                moved.push((*owner, m));
            }
            let (resize, closed) = p.gui_requests();
            if let Some(id) = self.windows.iter().find(|(_, o)| *o == owner).map(|(id, _)| *id) {
                if let Some((w, h)) = resize {
                    tasks.push(iced::window::resize(id, iced::Size::new(w as f32, h as f32)));
                }
                if closed {
                    tasks.push(iced::window::close(id));
                }
            }
        }
        for (owner, moves) in moved {
            self.moved_in_window(owner, &moves);
        }
        for id in std::mem::take(&mut self.left_open) {
            tasks.push(iced::window::close(id));
        }
        if !restarted.is_empty() {
            self.status = format!("{} crashed and was started again", restarted.join(", "));
        }
        self.tick_audio();
        self.lay_played(false);
        self.heed_silence();
        tasks.push(led);
        Task::batch(tasks)
    }

    /// Controls moved in a plugin's own window: they're in the song from then on, as if they'd been
    /// turned here.
    pub(super) fn moved_in_window(&mut self, owner: u64, moves: &[(u32, f32)]) {
        let Some(p) = self.plugins.get(&owner) else { return };
        let moves: Vec<(usize, u32, f32)> =
            moves.iter().filter_map(|(id, v)| Some((p.params.iter().position(|x| x.id == *id)?, *id, *v))).collect();
        let mut set = self.set.clone();
        if let Some(t) = set.track_mut(owner) {
            if !matches!(t.instrument, Instrument::Plugin { .. }) {
                return;
            }
            for (i, id, v) in moves {
                let id = id.to_string();
                if t.instrument.at(&id, p.params[i].spec.def) != v {
                    t.instrument.set_value(&id, v);
                }
            }
        } else if let Some(d) = set.device_mut(owner) {
            for (i, _, v) in moves {
                if let Some(x) = d.params.get_mut(i) {
                    *x = v;
                }
            }
        }
        if set != self.set {
            self.doing = super::said::step_name(&Message::DeviceParam(owner, 0, 0.0));
            self.edit(|s| *s = set);
        }
    }

    /// The plugin that was here has gone, and what was its window goes too.
    pub(super) fn plugin_gone(&mut self, owner: u64) {
        if let Some(p) = self.plugins.remove(&owner) {
            p.close_gui();
        }
        self.leave_window(owner);
    }

    fn leave_window(&mut self, owner: u64) {
        self.left_open.extend(self.windows.iter().filter(|(_, o)| **o == owner).map(|(id, _)| *id));
        self.windows.retain(|_, o| *o != owner);
    }

    pub(super) fn tick_audio(&mut self) {
        let watch = self.watched();
        let focus = self.playable().map_or(u64::MAX, |t| t.id);
        let Some(p) = &mut self.player else { return };
        p.collect();
        let was = std::mem::replace(&mut self.playhead, p.shared.beat());
        // Back at the start of the loop. (Going back for the bar before a recording isn't that.)
        if self.recording && self.playhead < was - 0.01 && p.shared.recording() {
            self.rec_rounds += 1;
        }
        if !self.recording {
            // Just asked to play, it may not have begun: that's not to be taken for having stopped.
            let now = p.shared.playing();
            let begun = now || self.asked.is_none_or(|t| t.elapsed() > Duration::from_millis(400));
            if begun {
                self.asked = None;
                self.playing = now;
            }
        }
        let mut loudest = 0.0f32;
        for i in 0..self.plan.slots.len().min(self.meters.len()) {
            let (l, r) = p.shared.take_meter(i);
            if i + 1 == self.plan.slots.len() {
                loudest = l.max(r);
            }
            let m = &mut self.meters[i];
            *m = (l.max(m.0 * 0.85), r.max(m.1 * 0.85));
        }
        self.lufs = p.shared.lufs();
        self.load = self.load * 0.9 + p.shared.load() * 0.1;
        while let Ok(n) = p.notes.pop() {
            self.rec_notes.push(n);
        }
        if self.recording {
            self.rec_audio_from = p.shared.rec_from();
        }
        let came: Vec<f32> = std::iter::from_fn(|| p.audio.pop().ok()).collect();
        self.take_in(&came);
        if self.playing {
            self.peaked(loudest);
        }
        // The count's over
        if self.recording
            && self.rec_from.is_some_and(|f| self.playhead >= f)
            && (self.status.ends_with(THEN_PLAY) || self.status.ends_with(THEN_SING))
        {
            self.status = self.recording_line();
        }
        // What the script thread says.
        let mut calls = vec![];
        let mut said = vec![];
        if let Some(s) = &self.script {
            while let Ok(m) = s.rx.try_recv() {
                match m {
                    crate::script::FromScript::Calls(c) => calls.extend(c),
                    crate::script::FromScript::Log(l) => said.extend(l),
                    crate::script::FromScript::Loops(l) => self.loops = l,
                }
            }
        }
        self.hear_script(said);
        if !calls.is_empty() {
            self.apply_calls(calls);
        }
        let Some(p) = &mut self.player else { return };
        // Follow the playhead
        let visible = 1100.0 / self.zoom as f64;
        if self.playing && (self.playhead < self.scroll || self.playhead > self.scroll + visible) {
            self.scroll = (self.playhead - visible * 0.1).max(0.0);
        }
        // What the watched device hears.
        if focus != self.focus {
            self.focus = focus;
            p.send(Command::Focus(focus));
        }
        if watch != self.watching {
            self.watching = watch;
            p.send(Command::Watch(watch));
            self.tap.clear();
            self.tap_loudness.reset();
        }
        let mut fresh = Vec::new();
        while let Ok(x) = p.tap.pop() {
            fresh.push(x);
        }
        if !fresh.is_empty() {
            let st: Vec<f32> = fresh.iter().flat_map(|x| [*x, *x]).collect();
            self.tap_loudness.feed(&st);
            self.tap_lufs = self.tap_loudness.short;
            self.tap.extend(fresh);
            let keep = 4096;
            if self.tap.len() > keep {
                self.tap.drain(..self.tap.len() - keep);
            }
            self.analyze();
        }
    }

    pub(super) fn analyze(&mut self) {
        let n = 2048;
        if self.tap.len() < n {
            return;
        }
        let x = &self.tap[self.tap.len() - n..];
        // Spectrum: a Hann window and an FFT, in dB, on a log scale of 96 bands.
        let mut planner = rustfft::FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n);
        let mut buf: Vec<rustfft::num_complex::Complex<f32>> = x
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos();
                rustfft::num_complex::Complex::new(v * w, 0.0)
            })
            .collect();
        fft.process(&mut buf);
        let rate = self.rate as f32;
        let bands = 96;
        let mut spec = vec![-90f32; bands];
        for (b, s) in spec.iter_mut().enumerate() {
            let lo = 20.0 * (1000f32).powf(b as f32 / bands as f32);
            let hi = 20.0 * (1000f32).powf((b + 1) as f32 / bands as f32);
            let (i0, i1) = (
                (lo / rate * n as f32) as usize,
                ((hi / rate * n as f32) as usize).max((lo / rate * n as f32) as usize + 1),
            );
            let i1 = i1.min(n / 2);
            let m = buf[i0.min(i1)..i1].iter().fold(0f32, |m, x| m.max(x.norm()));
            *s = 20.0 * (m * 4.0 / n as f32).max(1e-6).log10();
        }
        for (old, new) in self.spectrum.iter_mut().zip(spec.iter()) {
            *old = new.max(*old - 3.0);
        }
        if self.spectrum.len() != bands {
            self.spectrum = spec;
        }
        // The tuner: YIN on the latest window.
        self.tuner = yin(x, rate).map(|hz| {
            let a4 = self
                .track
                .and_then(|t| self.set.track(t))
                .and_then(|t| t.devices.iter().find(|d| d.kind == "tuner"))
                .and_then(|d| d.params.first().copied())
                .unwrap_or(440.0);
            let midi = 69.0 + 12.0 * (hz / a4).log2();
            let near = midi.round();
            (hz, roll::key_name(near.clamp(0.0, 127.0) as u8), (midi - near) * 100.0)
        });
    }
}
