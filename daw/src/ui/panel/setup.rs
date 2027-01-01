// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Setup: sound cards, keyboards, boxes of knobs, and playing with others.

use iced::widget::column;

use super::*;
use crate::ui::early::Early;

/// Headphones on the song's own output: nothing's heard apart.
pub const SAME: &str = "With the song";

impl App {
    /// Who the song keeps time with.
    pub(super) fn time_with(&self) -> Element<'_, Message> {
        use crate::together::Lead;
        use crate::ui::With;
        let mut all = vec![With::Alone, With::Link];
        all.extend(self.wires.ports.iter().map(|p| With::Beat(p.clone())));
        if !all.contains(&self.with) {
            all.push(self.with.clone());
        }
        let says = match &self.lead {
            None => "Link joins Prismo to Live, and to apps and boxes that have it, on the same network".to_string(),
            Some(Lead::Link(l)) => match l.others() {
                0 => "Nobody else yet. Switch Link on in the other one, on the same network".into(),
                1 => "One other. When you press play, it comes in on their bar".into(),
                n => format!("{n} others. When you press play, it comes in on their bar"),
            },
            Some(Lead::Clock(c)) => {
                let c = c.lock().unwrap();
                match (c.fresh(), c.going()) {
                    (false, _) => "Nothing heard from it. Is it set to send its clock?".into(),
                    (true, false) => "It's ready. Press play on it, and the song starts".into(),
                    (true, true) => "Following it".into(),
                }
            }
        };
        column![
            line(
                "Keep time with",
                pick_list(all, Some(self.with.clone()), Message::KeepTime)
                    .named("Keep time with")
                    .text_size(12)
                    .padding([4, 8])
                    .width(260)
                    .style(picker)
                    .into(),
                "",
            ),
            text(says).size(11).font(SANS).color(if self.lead.is_some() { MINT() } else { DIM() }),
            self.net_view(),
        ]
        .spacing(6)
        .into()
    }

    /// What's plugged in that can be played, and whether it keeps time.
    pub(super) fn gear_list(&self) -> Element<'_, Message> {
        if self.wires.gear.is_empty() {
            return dim("Plug in a synth or a drum machine, by USB or MIDI, and it'll be listed here to play").into();
        }
        let mut c = column![].spacing(6);
        for p in &self.wires.gear {
            let on = self.wires.beats.contains(p);
            c = c.push(
                row![
                    text(p.clone()).size(12).font(SANS).width(260),
                    small(
                        "Play it from a track",
                        false,
                        MINT(),
                        Message::AddTrack(Kind::Instrument, crate::model::Instrument::gear(p))
                    ),
                ]
                .push(
                    crate::volts::pair(p)
                        .is_none()
                        .then(|| small("Keeps the song's time", on, AMBER(), Message::BeatTo(p.clone(), !on))),
                )
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        c.into()
    }

    /// The controllers that are known, and what each does.
    pub(super) fn decks_list(&self) -> Element<'_, Message> {
        let mut v = column![].spacing(6);
        for port in self.wires.ports.iter().filter(|p| self.decks.is(p).is_some()) {
            let Some(kind) = self.decks.is(port) else { continue };
            let on = self.decks.on(port);
            let does = if on { kind.does() } else { "Left alone" };
            let b = small(if on { "On" } else { "Off" }, on, MINT(), Message::UseDeck(port.clone(), !on));
            v = v.push(line(kind.name(), b, does));
        }
        // Only where there's something it could be.
        let others: Vec<String> =
            self.wires.ports.iter().filter(|p| self.decks.is(p).is_none() && !p.contains("Through")).cloned().collect();
        if self.more_setup && !others.is_empty() {
            v = v.push(line(
                "Faders",
                pick_list(others, None::<String>, Message::FaderBox)
                    .placeholder("I have a fader box…")
                    .text_size(12)
                    .padding([4, 8])
                    .style(picker)
                    .into(),
                "For any that speaks Mackie Control",
            ));
        }
        v.into()
    }

    /// What's still being tried, each to switch on.
    fn early_list(&self) -> Element<'_, Message> {
        let switch = |e: Early| {
            let on = self.early.has(e);
            line(e.name(), small(if on { "On" } else { "Off" }, on, MINT(), Message::Early(e, !on)), e.does())
        };
        column![dim("These work, but haven't been tried enough yet")].extend(Early::ALL.map(switch)).spacing(6).into()
    }

    pub(super) fn setup_tab(&self) -> Element<'_, Message> {
        use crate::ui::keyboards::{ALL, NONE};
        let mut ports: Vec<String> = vec![ALL.into(), NONE.into()];
        ports.extend(self.wires.ports.iter().cloned());
        let cur = Some(self.wires.only.clone().unwrap_or(ALL.into()));
        let playing: Vec<&str> = self.wires.open().collect();
        let wires = match &playing[..] {
            [] => "Plug in a keyboard, a pad controller or a synth, and it shows up here".to_string(),
            some => format!("Connected: {}. It plays the track you've chosen", some.join(", ")),
        };
        let files = row![
            small("New", false, VIOLET(), Message::New),
            small("Open…", false, VIOLET(), Message::Open),
            small("Save as…", false, VIOLET(), Message::SaveAs),
            small("Save a copy without history…", false, VIOLET(), Message::SaveBare),
            small("Save with all its sounds", false, VIOLET(), Message::Collect),
        ]
        .spacing(6)
        .wrap();
        let other = row![
            small("Bring in a sound…", false, MINT(), Message::ImportAudio),
            small("Bring in MIDI…", false, MINT(), Message::ImportMidi),
            small("Open from another DAW…", false, MINT(), Message::ImportProject),
            small("Send to another DAW…", false, AMBER(), Message::ExportProject),
            small("Notes as MIDI…", false, AMBER(), Message::ExportMidi),
            small("Tracks as WAVs…", false, AMBER(), Message::ExportStems),
        ]
        .spacing(6)
        .wrap();
        let sound = column![
            heading("Sound"),
            self.audio_choices(),
            heading("Look"),
            line(
                "Colours",
                row![
                    small("Dark", !style::paper(), VIOLET(), Message::Paper(false)),
                    small("Light", style::paper(), VIOLET(), Message::Paper(true)),
                ]
                .spacing(6)
                .into(),
                "",
            ),
            line(
                "Size",
                row![
                    small("Normal", self.big < 1.1, VIOLET(), Message::Size(1.0)),
                    small("Large", (1.1..1.3).contains(&self.big), VIOLET(), Message::Size(1.2)),
                    small("Larger", self.big >= 1.3, VIOLET(), Message::Size(1.45)),
                ]
                .spacing(6)
                .into(),
                "Words, buttons and all the rest",
            ),
            heading("Files"),
            line("Project", files.into(), ""),
            line("In and out", other.into(), ""),
            dim(match &self.path {
                Some(p) => format!("Saved in {}. A backup is kept beside it, a few seconds behind you.", p.display()),
                None =>
                    "Not saved yet. A backup is kept, a few seconds behind you; the start screen can open it.".into(),
            }),
        ]
        .spacing(9);
        let more = self.more_setup;
        let gear = column![
            heading("Keyboards and controllers"),
            row![line(
                "Play from",
                row![
                    pick_list(ports, cur, Message::MidiPort)
                        .named("Play from")
                        .text_size(12)
                        .padding([4, 8])
                        .width(260)
                        .style(picker),
                    small("Look again", false, VIOLET(), Message::MidiLook),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
                "",
            ),],
            dim(wires),
            self.bluetooth_line(),
            self.decks_list(),
            (more || self.learn_armed || self.mpe || !self.set.mappings.is_empty()).then(|| line(
                "Knobs",
                self.mappings_view(),
                ""
            )),
            (!self.wires.gear.is_empty()).then(|| heading("Your gear")),
            (!self.wires.gear.is_empty()).then(|| self.gear_list()),
            (more || self.lead.is_some()).then(|| heading("In time with others")),
            (more || self.lead.is_some()).then(|| self.time_with()),
            heading("Agents"),
            self.agents_view(),
            heading("Plugins"),
            more.then(|| line(
                "If one crashes",
                row![
                    small("It takes Prismo with it", !crate::sandbox::enabled(), VIOLET(), Message::Sandbox(false)),
                    small("Prismo restarts it", crate::sandbox::enabled(), MINT(), Message::Sandbox(true)),
                ]
                .spacing(6)
                .into(),
                "Restarting is safer and takes a little more of the computer",
            )),
            self.plugin_list(),
            more.then(|| heading("Early features")),
            more.then(|| self.early_list()),
            small(if more { "Show less" } else { "More settings" }, more, VIOLET(), Message::MoreSetup(!more)),
        ]
        .spacing(9);
        // Side by side where there's room: what it's heard through, and what's plugged in.
        let body: Element<'_, Message> = if self.size.0 > 1250.0 {
            row![sound.width(Fill), gear.width(Fill)].spacing(30).into()
        } else {
            column![sound, gear].spacing(9).width(Fill).into()
        };
        let body = container(body).padding(14);
        scrollable(body).height(Fill).into()
    }

    /// The output, rate, buffer and cores.
    pub(super) fn audio_choices(&self) -> Element<'_, Message> {
        const AUTO: &str = "Automatic";
        let mut outs = vec![AUTO.to_string()];
        outs.extend(self.outputs.iter().cloned());
        let cur_out = Some(self.audio_setup.device.clone().unwrap_or(AUTO.into()));
        let mut cues = vec![SAME.to_string()];
        if self.out_channels >= 4 {
            cues.push(crate::audio::NEXT.into());
        }
        let own = self.output.as_ref().map(|o| o.output_name.clone());
        cues.extend(self.outputs.iter().filter(|o| Some(*o) != own.as_ref()).cloned());
        let cur_cue = Some(self.audio_setup.cue.clone().unwrap_or(SAME.into()));
        let mut ins = vec![AUTO.to_string()];
        ins.extend(self.inputs.iter().map(|i| i.0.clone()));
        let cur_in = Some(self.audio_setup.input.clone().unwrap_or(AUTO.into()));
        let rates: Vec<String> =
            [AUTO, "44100 Hz", "48000 Hz", "88200 Hz", "96000 Hz"].iter().map(|s| s.to_string()).collect();
        let cur_rate = Some(self.audio_setup.rate.map(|r| format!("{r} Hz")).unwrap_or(AUTO.into()));
        // A buffer is known by what it does.
        let word = |b: u32| match b {
            0..=64 => format!("{b} · quickest"),
            65..=128 => format!("{b} · quick"),
            129..=512 => format!("{b} · balanced"),
            513..=1024 => format!("{b} · steady"),
            _ => format!("{b} · steadiest"),
        };
        let mut bufs = vec![AUTO.to_string()];
        bufs.extend([64, 128, 256, 512, 1024, 2048].map(word));
        let cur_buf = Some(self.audio_setup.buffer.map(word).unwrap_or(AUTO.into()));
        let all = crate::cores::available();
        let named = |n: usize| if n == 1 { "1 core".to_string() } else { format!("{n} cores") };
        let mut cores = vec!["All cores".to_string()];
        cores.extend((1..all).map(named));
        // A number from a bigger machine means all of this one's.
        let cur_cores = Some(self.audio_setup.cores.filter(|n| *n < all).map(named).unwrap_or("All cores".into()));
        let now = match &self.output {
            Some(_) => text(format!("Working: {}", self.audio_name())).size(12).font(SANS).color(MINT()),
            None => text("There's no sound yet. Plug in headphones or speakers, press Look again, or pick one here.")
                .size(12)
                .font(SANS)
                .color(AMBER()),
        };
        // What few need waits under More; but one that's been changed is always in sight.
        let (more, a) = (self.more_setup, &self.audio_setup);
        column![
            now,
            line(
                "Play through",
                row![
                    pick_list(outs, cur_out, Message::AudioDevice)
                        .named("Play through")
                        .text_size(12)
                        .padding([4, 8])
                        .width(260)
                        .style(picker),
                    small("Look again", false, VIOLET(), Message::AudioLook),
                    self.output.as_ref().map(|_| small("Play a test sound", true, MINT(), Message::TestSound)),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
                "",
            ),
            line(
                "Record from",
                pick_list(ins, cur_in, Message::AudioInput)
                    .named("Record from")
                    .text_size(12)
                    .padding([4, 8])
                    .width(260)
                    .style(picker)
                    .into(),
                "Each audio track picks which of its inputs it records",
            ),
            (more || a.cue.is_some() || self.out_channels >= 4).then(|| line(
                "Headphones",
                pick_list(cues, cur_cue, Message::AudioCue)
                    .named("Headphones")
                    .text_size(12)
                    .padding([4, 8])
                    .width(260)
                    .style(picker)
                    .into(),
                "Hear the click, sounds you try and picked tracks apart from the song",
            )),
            (more || a.buffer.is_some()).then(|| line(
                "Buffer",
                pick_list(bufs, cur_buf, Message::AudioBuffer)
                    .named("Buffer")
                    .text_size(12)
                    .padding([4, 8])
                    .width(170)
                    .style(picker)
                    .into(),
                "If it crackles, go steadier. If keys feel late, go quicker",
            )),
            (more || a.rate.is_some()).then(|| line(
                "Sample rate",
                pick_list(rates, cur_rate, Message::AudioRate)
                    .named("Sample rate")
                    .text_size(12)
                    .padding([4, 8])
                    .width(170)
                    .style(picker)
                    .into(),
                "Automatic is right unless you know otherwise",
            )),
            (more || a.cores.is_some()).then(|| line(
                "Computer",
                pick_list(cores, cur_cores, Message::AudioCores)
                    .named("Computer cores")
                    .text_size(12)
                    .padding([4, 8])
                    .width(170)
                    .style(picker)
                    .into(),
                "How much of it Prismo may use",
            )),
            more.then(|| line(
                "Busy",
                container(text(format!("{:.0}%", self.load * 100.0)).size(12).font(MONO).color(TEXT())).width(170).into(),
                "How hard the sound is working the computer. Near 100% it crackles: freeze a track, or raise the buffer",
            )),
        ]
        .spacing(9)
        .into()
    }

    /// MIDI learn, MPE, and the controller knobs mapped onto controls.
    pub(super) fn mappings_view(&self) -> Element<'_, Message> {
        let mut r = row![
            small(
                if self.learn_armed { "Move a knob on each…" } else { "Tie a knob to a control" },
                self.learn_armed,
                AMBER(),
                Message::Learn
            ),
            small(
                if self.mpe { "Per-finger expression (MPE): on" } else { "Per-finger expression (MPE): off" },
                self.mpe,
                MINT(),
                Message::Mpe(!self.mpe)
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        for (i, m) in self.set.mappings.iter().enumerate() {
            r = r.push(
                row![
                    text(format!(
                        "Knob {} (channel {}) turns {} · {}",
                        m.cc,
                        m.channel,
                        self.set.track(m.track).map(|t| t.name.as_str()).unwrap_or("?"),
                        timeline::target_name(&self.set, m.track, &m.target)
                    ))
                    .size(11)
                    .font(SANS),
                    small("x", false, ROSE(), Message::RemoveMapping(i)),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }
        r.wrap().into()
    }
}
