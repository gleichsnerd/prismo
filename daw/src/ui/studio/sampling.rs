// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Hold to sample, and a recording chopped across the keys.

use std::time::Instant;

use iced::widget::{column, container, row, text};
use iced::{Color, Element, Fill};

use super::Taking;
use crate::audio::Command;
use crate::model::Instrument;
use crate::studio::{self, Page};
use crate::tape::Layer;
use crate::ui::neon::*;
use crate::ui::say::button;
use crate::ui::style::SANS;
use crate::ui::{App, Message};

impl App {
    /// Chop a recording into a piece a key (None: as many as it seems to have), or put it
    /// back together. `turning`: part of a dial's turn, so one step to undo with the rest.
    pub(super) fn chop(&mut self, n: Option<usize>, turning: bool) {
        let Some(t) = self.bench() else { return };
        let (id, rate) = (t.id, self.rate);
        let Instrument::Sampler { sample: Some(r), .. } = &t.instrument else { return };
        let cuts = match crate::mine::recording(&r.path, rate as f32) {
            Ok(a) => crate::mine::chop(&a.data, rate, n),
            Err(e) => {
                self.status = format!("Couldn't read the recording: {e}");
                return;
            }
        };
        self.set_chops(id, cuts, turning);
    }

    fn set_chops(&mut self, id: u64, cuts: Vec<f32>, turning: bool) {
        let put = |s: &mut crate::model::Set| {
            if let Some(Instrument::Sampler { sample: Some(r), values, .. }) =
                s.track_mut(id).map(|t| &mut t.instrument)
            {
                r.chops = cuts;
                // Each piece has a start of its own.
                values.retain(|v| v.0 != "start");
            }
        };
        if turning {
            self.gesture(put)
        } else {
            self.edit(put)
        }
        // A tune that suits what it is now.
        if let Some(l) = self.studio.tune {
            self.set_tune(Some(l.tune));
        }
        self.hear_turning();
    }

    pub(in crate::ui) fn studio_chop(&mut self, on: bool) {
        if on {
            self.chop(None, false);
            let n = self.bench().map_or(0, |t| studio::chops(&t.instrument).len());
            self.status = format!("{n} pieces, a piece a key. Click one to hear it");
        } else if let Some(id) = self.bench().map(|t| t.id) {
            self.set_chops(id, vec![], false);
        }
    }

    /// Hear one of the pieces.
    pub(in crate::ui) fn studio_piece(&mut self, i: usize) {
        if let Some(id) = self.bench().map(|t| t.id) {
            self.sound_note(id, crate::mine::FIRST + i.min(crate::mine::PIECES - 1) as u8);
        }
    }

    /// Whether the microphone's open. If not, it's asked for (and the first time, so are you).
    pub(super) fn microphone(&mut self) -> bool {
        use crate::audio::InputState;
        let Some(o) = &mut self.output else {
            self.status = "No sound. Open Setup below to choose where to play".into();
            return false;
        };
        o.listen();
        match o.input() {
            InputState::Open(_) => true,
            InputState::Failed(e) => {
                self.status = format!("Can't use the microphone: {e}");
                false
            }
            _ => {
                self.status = "Getting the microphone. Allow it if you're asked".into();
                false
            }
        }
    }

    /// The sample button pressed, or let go of.
    pub(in crate::ui) fn sample(&mut self, down: bool) {
        match (&mut self.studio.taking, down) {
            // Tapped again: that's the end of it.
            (Some(_), true) => self.finish_taking(),
            (None, true) => {
                // It would hear what's playing.
                self.set_tune(None);
                self.studio.machine.going = false;
                self.send(Command::Tape(None));
                if self.playing {
                    let _ = self.update(Message::Stop);
                }
                let open = self.microphone();
                if !open && self.output.is_none() {
                    return;
                }
                self.studio.taking = Some(Taking { onto: None, began: Instant::now(), tapped: false, down: true });
                if open {
                    self.begin_taking();
                }
            }
            (Some(t), false) => {
                t.down = false;
                if t.began.elapsed().as_millis() < 350 {
                    t.tapped = true;
                } else if t.onto.is_some() {
                    self.finish_taking();
                } else {
                    self.studio.taking = None;
                    self.status = "The microphone wasn't ready. Try again now".into();
                }
            }
            (None, false) => {}
        }
    }

    fn begin_taking(&mut self) {
        let l = Layer::new((crate::mine::LONGEST * self.rate) as usize);
        self.send(Command::Take(Some(l.clone())));
        self.status = "Listening".into();
        if let Some(t) = &mut self.studio.taking {
            t.onto = Some(l);
        }
    }

    pub(super) fn stop_taking(&mut self) {
        if self.studio.taking.take().is_some() {
            self.send(Command::Take(None));
        }
    }

    /// What was heard becomes an instrument, ready to play.
    fn finish_taking(&mut self) {
        let Some(l) = self.studio.taking.as_mut().and_then(|t| t.onto.take()) else {
            self.studio.taking = None;
            return;
        };
        self.stop_taking();
        let n = self.set.tracks.iter().filter(|t| t.name.starts_with("Sample")).count() + 1;
        if self.on_keys_page() {
            // One more for the instrument that's here.
            let a = std::sync::Arc::new(crate::pool::Audio::new(l.sound()));
            return self.add_zones(vec![("Recorded".into(), Ok(a))], false);
        }
        self.make_keys(&format!("Sample {n}"), &l.sound());
        self.studio_page(Page::Recording);
    }

    pub(super) fn taking_tick(&mut self) {
        use crate::audio::InputState;
        let Some(t) = &self.studio.taking else { return };
        match &t.onto {
            Some(l) if l.filled() >= l.frames() => self.finish_taking(),
            Some(_) => {}
            None => match self.output.as_ref().map(|o| o.input()) {
                Some(InputState::Open(_)) => self.begin_taking(),
                Some(InputState::Failed(e)) => {
                    self.studio.taking = None;
                    self.status = format!("Can't use the microphone: {e}");
                }
                _ => {}
            },
        }
    }

    /// The button that's held to take a sample.
    pub(super) fn sampler_button(&self) -> Element<'_, Message> {
        let (on, tapped) = self.studio.taking.as_ref().map_or((false, false), |t| (true, t.tapped));
        crate::ui::tips::tip(
            iced::widget::canvas(HoldButton { on, tapped }).width(138).height(60),
            "Hold it down and make a noise. Let go, and play it on the keys. Or tap to start, and tap to stop",
            "",
            iced::widget::tooltip::Position::Top,
        )
    }

    /// The sixteen drums, to choose one.
    pub(super) fn pads(&self, c: Color) -> Element<'_, Message> {
        let showing = self.showing();
        let mut grid = column![].spacing(8);
        for r in (0..4).rev() {
            let mut line = row![].spacing(8);
            for col in 0..4 {
                let i = r * 4 + col;
                let Some((key, name)) = crate::instrument::kit_pads().get(i) else { continue };
                let lit = showing.iter().any(|n| n.0 == *key && n.1 < 0.12);
                line = line.push(
                    button(text(name.clone()).size(13).font(SANS).center().width(Fill).height(Fill))
                        .padding(2)
                        .width(Fill)
                        .height(Fill)
                        .style(pad(i == self.studio.pad, lit, c))
                        .on_press(Message::StudioPad(i)),
                );
            }
            grid = grid.push(line);
        }
        container(grid).width(if self.size.0 < 1250.0 { 320 } else { 420 }).height(Fill).padding([10, 0]).into()
    }
}
