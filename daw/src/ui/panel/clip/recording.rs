// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A recording: its wave against the beat, and what can be done to its sound.

use iced::widget::column;

use super::*;
use crate::model::{AudioPart, Stretch};

impl App {
    pub(super) fn recording_page<'a>(
        &'a self,
        track: &'a Track,
        clip: &'a Clip,
        part: &'a AudioPart,
    ) -> Element<'a, Message> {
        let color = color_of(track, clip);
        let tools = row![
            dot(color),
            self.clip_name(clip),
            self.loop_buttons(clip),
            self.length_buttons(clip),
            self.copies_button(),
            Space::new().width(Fill),
            small("Close", false, VIOLET(), Message::CloseEditor),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let controls = column![
            loudness_row(part, color),
            fades_row(part, color),
            self.speed_row(part),
            pitch_row(part, color),
            self.where_its_from(part),
        ]
        .spacing(10);
        // Which take it is comes before anything done to it; and in a low window the rest scrolls.
        let above = self.takes_row(clip).or_else(|| self.cut_row(clip));
        let controls = scrollable(controls.width(Fill)).height(Fill);
        container(column![tools, above, self.wave(clip, part, color), controls].spacing(10)).padding(12).into()
    }

    fn wave<'a>(&'a self, clip: &'a Clip, part: &'a AudioPart, color: iced::Color) -> Element<'a, Message> {
        let wave = iced::widget::canvas(warp::Warp {
            set: &self.set,
            clip,
            part,
            sound: self.pool.sounds.get(&part.sound).map(|a| a.as_ref()),
            hits: if self.hits.0 == part.sound { &self.hits.1 } else { &[] },
            rate: self.rate,
            color,
            marked: if clip.takes.is_empty() { self.marked_in(clip) } else { Some(self.part_of(clip)) },
            takes: !clip.takes.is_empty(),
        });
        let hint = if part.pins.is_empty() {
            "Off the beat somewhere? Double-click the wave there, and drag the pin to where it belongs"
        } else {
            "Drag a pin to the beat it belongs on. Double-click one to take it out"
        };
        column![wave.width(Fill).height(104), dim(hint)].spacing(4).into()
    }

    /// Whether it keeps to the song's speed, and how.
    fn speed_row(&self, part: &AudioPart) -> Element<'_, Message> {
        let follows = part.warp.is_some();
        let mut line = row![label("Speed"), small("Follow the song", follows, MINT(), Message::ClipWarp)];
        if follows {
            let kinds = pick_list(Stretch::ALL, Some(part.stretch), Message::ClipStretch)
                .named("Stretched as")
                .text_size(11)
                .padding([4, 7])
                .style(picker);
            let about = "What's in it, so it's stretched to suit. As a tape, its pitch moves with its speed";
            line = line.push(dim("Stretch it as")).push(tip(kinds, about, "", Position::Top));
            if part.pins.is_empty() {
                let tempo = self
                    .written("warp".into(), "Its tempo", &self.warp_text, Message::WarpBpm)
                    .size(12)
                    .width(64)
                    .padding([4, 7])
                    .style(field);
                line = line.push(dim("Its tempo")).push(tempo);
            }
        } else {
            line = line.push(dim("At its own speed now"));
        }
        line = line.push(small("Find its beats", false, AMBER(), Message::FindBeats));
        if part.pins.len() > 1 {
            line = line.push(small("Make the song follow it", false, AMBER(), Message::FollowClip));
        }
        line.spacing(8).align_y(Alignment::Center).into()
    }

    fn where_its_from(&self, part: &AudioPart) -> Element<'_, Message> {
        let name = self.set.sound(part.sound).map_or("", |s| s.name.as_str());
        let frames = self.pool.sounds.get(&part.sound).map_or(0, |a| a.frames);
        let mut words = format!("From {name}, {:.1} seconds long", frames as f64 / self.rate);
        if part.offset >= 0.01 {
            words += &format!(", starting {:.1} in", part.offset);
        }
        dim(words).into()
    }

    /// What can be done with a stretch of a recording: a cough, or a line gone wrong.
    pub(super) fn cut_row<'a>(&'a self, c: &'a Clip) -> Option<Element<'a, Message>> {
        if c.audio.is_none() || c.looped.is_some() {
            return None;
        }
        let word = |w: String| dim(w);
        let Some((a, b)) = self.marked_in(c) else {
            // As high as the buttons, so that the wave stays put as it's marked.
            let how = word("To take out a mistake, drag across it in the wave".into());
            return Some(container(how).center_y(Length::Fixed(24.0)).into());
        };
        let secs = self.set.seconds(b) - self.set.seconds(a);
        Some(
            row![
                word(format!("{secs:.1} seconds marked")),
                small("Take it out", true, MINT(), Message::CutMarked(false)),
                small("Take it out and close the gap", false, MINT(), Message::CutMarked(true)),
            ]
            .spacing(8)
            .height(24)
            .align_y(Alignment::Center)
            .into(),
        )
    }
}

fn loudness_row<'a>(part: &AudioPart, color: iced::Color) -> Element<'a, Message> {
    let loudness = slider(-36.0..=12.0, part.gain, Message::ClipGain)
        .rests(0.0)
        .named("Loudness")
        .shows(say::db)
        .step(0.1_f32)
        .on_release(Message::Released)
        .style(fader(color))
        .width(200);
    row![
        label("Loudness"),
        loudness,
        said(if part.gain.abs() < 0.05 { "As it was".into() } else { format!("{:+.1} dB", part.gain) }),
        small("As loud as it goes", false, MINT(), Message::Normalize),
        Space::new().width(16),
        dim("Cut it up"),
        small("At each hit", false, AMBER(), Message::SliceTransients),
        small("On every beat", false, AMBER(), Message::SliceEvery(1.0)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn fades_row<'a>(part: &AudioPart, color: iced::Color) -> Element<'a, Message> {
    let fade = |name, beats: f64, set: fn(f64) -> Message| {
        slider(0.0..=8.0, beats as f32, move |v| set(v as f64))
            .rests(0.0)
            .named(name)
            .shows(|v| format!("{v:.2} beats"))
            .step(0.0625)
            .on_release(Message::Released)
            .style(fader(color))
            .width(200)
    };
    let length = |beats: f64| match beats {
        b if b < 0.01 => "None".to_string(),
        b if (b - 1.0).abs() < 0.01 => "1 beat".into(),
        b => format!("{} beats", (b * 100.0).round() / 100.0),
    };
    row![
        label("Fade in"),
        fade("Fade in", part.fade_in, Message::ClipFadeIn),
        said(length(part.fade_in)),
        dim("Fade out"),
        fade("Fade out", part.fade_out, Message::ClipFadeOut),
        said(length(part.fade_out)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn pitch_row<'a>(part: &AudioPart, color: iced::Color) -> Element<'a, Message> {
    let mut line = row![label("Pitch")].spacing(8).align_y(Alignment::Center);
    if part.warp.is_some() && part.stretch == Stretch::Tape {
        line = line.push(dim("Moves with the speed"));
    } else {
        let pitch = slider(-24.0..=24.0, part.transpose, Message::ClipTranspose)
            .named("Pitch")
            .shows(|v| format!("{v:+.0} semitones"))
            .step(1.0_f32)
            .on_release(Message::Released)
            .style(either_way(color, (part.transpose + 24.0) / 48.0))
            .width(200);
        let now = match part.transpose.round() as i32 {
            0 => "As it was".into(),
            n @ (1 | -1) => format!("{n:+} semitone"),
            n => format!("{n:+} semitones"),
        };
        line = line.push(pitch).push(said(now));
    }
    line.push(small("Backwards", part.reverse, AMBER(), Message::ClipReverse)).into()
}

/// What a line of controls is for.
fn label<'a>(name: &'static str) -> Element<'a, Message> {
    dim(name).width(70).into()
}

/// What a slider's set to.
fn said<'a>(words: String) -> Element<'a, Message> {
    text(words).size(11).font(SANS).width(80).into()
}
