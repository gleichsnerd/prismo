// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Setup page: sound cards, keyboards, boxes of knobs, and playing with others.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn setup_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AudioLook => return self.look_for_audio(),
            Message::AudioCue(d) => return self.set_cue_output(d),
            Message::AudioInput(d) => {
                self.audio_setup.input = (d != "Automatic").then_some(d);
                return self.reopen_audio();
            }
            Message::AudioDevice(d) => {
                self.audio_setup.device = (d != "Automatic").then_some(d);
                return self.reopen_audio();
            }
            Message::AudioRate(r) => {
                self.audio_setup.rate = r.split_whitespace().next().and_then(|x| x.parse().ok());
                return self.reopen_audio();
            }
            Message::AudioBuffer(b) => {
                self.audio_setup.buffer = b.split_whitespace().next().and_then(|x| x.parse().ok());
                return self.reopen_audio();
            }
            Message::AudioCores(c) => {
                self.audio_setup.cores = c.split_whitespace().next().and_then(|x| x.parse().ok());
                return self.reopen_audio();
            }
            Message::Mpe(on) => {
                self.mpe = on;
                self.send(Command::Mpe(on));
            }
            Message::MidiIn(m) => {
                self.midi_in(m);
                self.sync();
            }
            Message::Gear(track, what) => self.gear(track, what),
            Message::KeepTime(w) => self.keep_time(w),
            Message::ShareSound(s) => {
                self.net.shares = s;
                self.net_tick(true);
            }
            Message::BeatTo(port, on) => self.beat_to(port, on),
            Message::MidiRefresh => self.look_for_wires(),
            Message::MidiLook => self.look_for_midi(),
            Message::MidiPort(name) => return self.pick_wire(name),
            Message::UseDeck(port, on) => self.use_deck(port, on),
            Message::FaderBox(port) => self.fader_box(port),
            Message::BluetoothLook(on) => self.look_for_bluetooth(on),
            Message::BluetoothJoin(device) => self.join_bluetooth(device, false),
            Message::BluetoothLeave => self.bluetooth_leave(),
            Message::BluetoothWake => self.bluetooth_wake(),
            Message::Early(what, on) => self.switch_early(what, on),
            m @ (Message::LetAgents(_) | Message::SendAgentsAway | Message::CopyAgentLine) => {
                return self.letting_message(m);
            }
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn switch_early(&mut self, what: early::Early, on: bool) {
        self.early.set(what, on);
        match what {
            early::Early::Network => self.net_tick(true),
            early::Early::Modular => self.look_for_gear(),
            early::Early::Film | early::Early::Parts => {}
        }
    }

    fn look_for_audio(&mut self) -> Task<Message> {
        self.outputs = audio::outputs();
        self.out_channels = audio::channels(self.audio_setup.device.as_deref());
        self.inputs = audio::inputs();
        if self.output.is_none() && !self.outputs.is_empty() {
            // Something's been plugged in: that's what it was for.
            return self.reopen_audio();
        }
        self.status = match self.outputs.len() {
            0 => "Couldn't find anything to play through. Plug in headphones or speakers, and look again".into(),
            1 => "Found one thing to play through".into(),
            n => format!("Found {n} things to play through. Choose one beside Play through"),
        };

        Task::none()
    }

    fn set_cue_output(&mut self, d: String) -> Task<Message> {
        self.audio_setup.cue = (d != panel::SAME).then_some(d);
        let task = self.reopen_audio();
        if self.audio_setup.cue.is_some() && !self.can_cue() {
            self.status = "Couldn't use that one. Is it plugged in, and not the song's own?".into();
        }
        task
    }

    fn look_for_midi(&mut self) {
        self.look_for_wires();
        let there: Vec<&String> = self.wires.ports.iter().filter(|p| !p.contains("Through")).collect();
        self.status = match there[..] {
            [] => "Couldn't find a keyboard. Is it plugged in, and switched on?".into(),
            [one] => format!("Found {one}"),
            _ => format!("Found {} keyboards and controllers", there.len()),
        };
    }

    fn bluetooth_leave(&mut self) {
        let _ = std::fs::remove_file(bluetooth::remembered_in());
        if let Some(r) = &self.air.radio {
            r.ask(crate::bluetooth::Ask::Leave);
        }
    }

    fn bluetooth_wake(&mut self) {
        if let Some(d) = bluetooth::remembered() {
            self.join_bluetooth(d, true);
        }
    }
}
