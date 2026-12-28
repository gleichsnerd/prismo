// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The computer's keyboard as a piano: the middle row is the white keys and the row above it
//! the black ones, drawn along the bottom with the letters on. It plays the chosen track, by
//! hand or by mouse, and records.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::keyboard::{self, key::Code, key::Physical};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{canvas as surface, container, row, text};
use iced::{Alignment, Element, Fill, Point, Rectangle, Size, mouse};

use super::arrange::{color, small};
use super::style::*;
use super::{App, Message};
use crate::audio::Command;
use crate::model::{Instrument, Kind};

/// Whether letters are notes. (Beside the app's own flag, for where the app can't be asked.)
static ON: AtomicBool = AtomicBool::new(false);

pub const STRIP_H: f32 = 92.0;
/// White keys drawn, from C.
const WHITE: usize = 10;

/// What a key on the keyboard is for: a note, in semitones up from C, or an octave's change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Note(u8, bool),
    /// A note that was only tapped has been heard now.
    Heard(u8, Instant),
    Octave(i32),
}

pub const LETTERS: [(Code, &str); 17] = [
    (Code::KeyA, "A"),
    (Code::KeyW, "W"),
    (Code::KeyS, "S"),
    (Code::KeyE, "E"),
    (Code::KeyD, "D"),
    (Code::KeyF, "F"),
    (Code::KeyT, "T"),
    (Code::KeyG, "G"),
    (Code::KeyY, "Y"),
    (Code::KeyH, "H"),
    (Code::KeyU, "U"),
    (Code::KeyJ, "J"),
    (Code::KeyK, "K"),
    (Code::KeyO, "O"),
    (Code::KeyL, "L"),
    (Code::KeyP, "P"),
    (Code::Semicolon, ";"),
];

/// What a key event plays, while letters are notes. By where the key is, whatever's printed on
/// it, so it's a piano on every keyboard.
pub fn press(event: &keyboard::Event) -> Option<Press> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    let (code, on) = match event {
        keyboard::Event::KeyPressed { physical_key: Physical::Code(c), modifiers, repeat, .. } => {
            if modifiers.command() || modifiers.control() || modifiers.alt() {
                return None;
            }
            if *repeat {
                // Held: it's sounding already, and it isn't a shortcut either.
                return LETTERS.iter().position(|l| l.0 == *c).map(|n| Press::Note(n as u8, true));
            }
            (*c, true)
        }
        keyboard::Event::KeyReleased { physical_key: Physical::Code(c), .. } => (*c, false),
        _ => return None,
    };
    match code {
        Code::KeyZ if on => Some(Press::Octave(-1)),
        Code::KeyX if on => Some(Press::Octave(1)),
        _ => LETTERS.iter().position(|l| l.0 == code).map(|n| Press::Note(n as u8, on)),
    }
}

/// A note being held: which key of the seventeen, and what it's sounding where.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    n: u8,
    key: u8,
    track: u64,
    /// Played as a MIDI keyboard's would be (so it's recorded).
    live: bool,
    since: Instant,
    /// Let go of already, but too soon to have been heard: it's ended when it has been.
    up: bool,
}

/// The least a note lasts. (A tap on a trackpad is over as it begins, and would be no more than a tick, or, of a
/// soft sound, nothing.)
const LEAST: Duration = Duration::from_millis(100);

impl App {
    pub fn piano_on(&self) -> bool {
        self.piano
    }

    /// The notes being held on it.
    pub fn notes_held(&self) -> Vec<u8> {
        self.held.iter().map(|h| h.key).collect()
    }

    pub(super) fn set_piano(&mut self, on: bool) {
        self.let_go();
        self.piano = on;
        ON.store(on, Ordering::Relaxed);
        if on && self.playable().is_none() {
            // The first track that can be played, rather than none.
            self.track = self.set.tracks.iter().find(|t| t.kind == Kind::Instrument).map(|t| t.id).or(self.track);
        }
        if on && self.playable().is_none() {
            self.status = "Add a synth or drum track to play".into();
        }
    }

    /// The track that's played by hand: the chosen one, if notes make it sound; or while it records,
    /// one that's recorded, whatever else is looked at meanwhile.
    pub(super) fn playable(&self) -> Option<&crate::model::Track> {
        if let Some(t) = self.launcher.taking.and_then(|t| self.set.track(t.track))
            && t.kind == Kind::Instrument
        {
            return Some(t);
        }
        let lit = |t: &&crate::model::Track| t.arm && t.kind == Kind::Instrument;
        if self.recording
            && !self.track.and_then(|t| self.set.track(t)).is_some_and(|t| lit(&t))
            && let Some(t) = self.set.tracks.iter().find(lit)
        {
            return Some(t);
        }
        self.track.and_then(|t| self.set.track(t)).filter(|t| t.kind == Kind::Instrument)
    }

    /// Why what's played on a keyboard wouldn't be heard: it goes to the tracks with Rec lit, or
    /// to the chosen one if there are none.
    pub(super) fn keys_unheard(&self) -> Option<String> {
        let lit = || self.set.tracks.iter().filter(|t| t.arm && t.kind == Kind::Instrument);
        if lit().next().is_none() {
            let Some(t) = self.playable() else {
                return Some("What you play has nowhere to go: choose a synth or drum track".into());
            };
            return self.unheard(t).map(|why| format!("{why}, so what you play is silent"));
        }
        // One that's heard is enough.
        let why = lit().map(|t| self.unheard(t)).collect::<Option<Vec<_>>>()?.into_iter().next()?;
        Some(format!("{why}, so what you play is silent"))
    }

    /// Why this track wouldn't be heard if it was played.
    pub(super) fn unheard(&self, t: &crate::model::Track) -> Option<String> {
        let down = |v: f32| v <= -59.5;
        match () {
            _ if self.set.master.mute || down(self.set.master.volume) => Some("Master is silenced".into()),
            _ if self.set.muted(t.id) => {
                let by = self.set.up_from(t.id).find(|t| t.mute).or(self.set.source(t.id))?;
                Some(format!("{} is muted", by.name))
            }
            _ if self.set.turned_down(t.id) => {
                let by = self.set.up_from(t.id).find(|t| down(t.volume))?;
                Some(format!("{} is turned all the way down", by.name))
            }
            // Its group's, or its own.
            _ if !t.solo && self.set.tracks.iter().any(|x| x.solo) && t.output.is_none() => self.hushed(),
            _ => None,
        }
    }

    /// The note the A key plays: a bass is played low, and a kit's first drum is its first key.
    fn lowest(&self) -> i32 {
        let at = match self.playable().map(|t| &t.instrument) {
            // Sixteen drums, sixteen keys: there's nowhere else to go.
            Some(Instrument::Kit { .. }) => return 36,
            Some(i) if i.is_drums() => 36,
            Some(i) if i.label().starts_with("Bass") => 36,
            _ => 60,
        };
        at + self.octave * 12
    }

    pub(super) fn piano_press(&mut self, p: Press) -> iced::Task<Message> {
        let none = iced::Task::none;
        match p {
            Press::Octave(_) if self.drums() => {}
            Press::Octave(by) => {
                let to = self.octave + by;
                let base = self.lowest() - self.octave * 12;
                if (0..=108).contains(&(base + to * 12)) {
                    self.let_go();
                    self.octave = to;
                    let name = super::roll::key_name(self.lowest() as u8);
                    self.status = format!("The A key plays {name} now");
                } else {
                    self.status = format!("That's as {} as it goes", if by < 0 { "low" } else { "high" });
                }
            }
            Press::Note(n, true) => {
                // Held down, a key goes on being pressed.
                if self.held.iter().any(|h| h.n == n && !h.up) {
                    return none();
                }
                // Tapped again before the last had its time.
                if let Some(i) = self.held.iter().position(|h| h.n == n) {
                    let h = self.held.remove(i);
                    self.stop_note(h);
                }
                let Some(t) = self.playable() else {
                    self.status = "Choose a synth or drum track to play".into();
                    return none();
                };
                // With none armed, it's the chosen one that hears.
                let (track, live) =
                    (t.id, t.arm || !self.set.tracks.iter().any(|t| t.arm && t.kind == Kind::Instrument));
                if let Some(why) = self.unheard(t) {
                    self.status = format!("{why}, so what you play is silent");
                }
                let Ok(key) = u8::try_from(self.lowest() + n as i32) else { return none() };
                let key = key.min(127);
                self.held.push(Held { n, key, track, live, since: Instant::now(), up: false });
                self.touched = Some(std::time::Instant::now());
                self.send(match live {
                    true => Command::Live { key, velocity: 0.8, on: true },
                    false => Command::NoteOn { track, key, velocity: 0.8 },
                });
            }
            Press::Note(n, false) => {
                if let Some(i) = self.held.iter().position(|h| h.n == n && !h.up) {
                    let since = self.held[i].since;
                    let left = LEAST.saturating_sub(since.elapsed());
                    if !left.is_zero() {
                        self.held[i].up = true;
                        let then = async move { tokio::time::sleep(left).await };
                        return iced::Task::perform(then, move |_| Message::Piano(Press::Heard(n, since)));
                    }
                    let h = self.held.remove(i);
                    self.stop_note(h);
                }
            }
            Press::Heard(n, since) => {
                if let Some(i) = self.held.iter().position(|h| h.n == n && h.up && h.since == since) {
                    let h = self.held.remove(i);
                    self.stop_note(h);
                }
            }
        }
        none()
    }

    /// What's marked on the keys: the notes that go with the song.
    fn fits(&self, hue: iced::Color) -> Option<((u8, [bool; 12]), iced::Color)> {
        self.key_now().map(|(root, i)| ((root, super::roll::SCALES[i].1), hue))
    }

    fn drums(&self) -> bool {
        self.playable().is_some_and(|t| matches!(t.instrument, Instrument::Kit { .. }))
    }

    fn stop_note(&mut self, h: Held) {
        self.send(match h.live {
            true => Command::Live { key: h.key, velocity: 0.0, on: false },
            false => Command::NoteOff { track: h.track, key: h.key },
        });
    }

    /// Lets go of everything held (the window left, another track chosen).
    pub(super) fn let_go(&mut self) {
        for h in std::mem::take(&mut self.held) {
            self.stop_note(h);
        }
    }

    /// Recording notes with no keyboard plugged in, the letters are what there is to play.
    pub(super) fn letters_to_play(&mut self) {
        let other = self.set.tracks.iter().any(|t| t.arm && Some(t.id) != self.track);
        let moves = self.auto_mode != super::AutoMode::Read;
        if self.piano || other || moves || self.view == super::View::Clips || self.playable().is_none() {
            return;
        }
        if self.wires.open().next().is_none() {
            self.set_piano(true);
        }
    }

    /// Recording by keyboard is onto the track it plays, not one left armed before.
    pub(super) fn arm_for_piano(&mut self) {
        if !self.piano {
            return;
        }
        let Some(id) = self.playable().filter(|t| !t.arm).map(|t| t.id) else { return };
        self.let_go();
        self.quietly(|s| {
            for t in &mut s.tracks {
                if t.kind == Kind::Instrument {
                    t.arm = t.id == id;
                }
            }
        });
        self.lit = Some(id);
    }

    /// The keys in the Studio: outlines, lit in the page's colour as they're played.
    pub(super) fn neon_keys(&self, hue: iced::Color) -> Option<Element<'_, Message>> {
        use super::neon::{GREY, word};
        if !self.piano {
            return None;
        }
        let drums = self.drums();
        let octave =
            |label: &'static str, by| (!drums).then(|| word(label, false, GREY, Message::Piano(Press::Octave(by))));
        let side = iced::widget::column![].push(octave("Higher (X)", 1)).push(octave("Lower (Z)", -1)).width(84);
        let keys = Keys {
            lowest: self.lowest(),
            held: self.held.iter().map(|h| h.n).collect(),
            drums,
            neon: Some(hue),
            fits: self.fits(hue),
        };
        let keys = container(surface(keys).width(Fill).height(Fill)).max_width(760).width(Fill);
        Some(row![keys].push((!drums).then_some(side)).spacing(16).width(Fill).align_y(Alignment::Center).into())
    }

    /// The keys along the bottom.
    pub fn piano_view(&self) -> Option<Element<'_, Message>> {
        if !self.piano || self.view == super::View::Studio {
            return None;
        }
        let who = match self.playable() {
            Some(t) => self.unheard(t).unwrap_or_else(|| format!("Playing {}", t.name)),
            None => "Choose a synth or drum track to play".into(),
        };
        let drums = self.drums();
        let octave = |label: &'static str, by| {
            (!drums).then(|| small(label, false, VIOLET(), Message::Piano(Press::Octave(by))))
        };
        let hue = self.playable().map_or(MINT(), |t| track_color(t.color));
        let fits = self.fits(hue);
        let names = match (drums, fits) {
            (true, _) => "Each key is a drum.",
            (_, Some(_)) => "Press the letters. The marked ones suit your song.",
            _ => "Press the letters, or click the keys.",
        };
        let side = iced::widget::column![
            text(who).size(13).font(SANS).color(TEXT()),
            dim(format!("{names} R records.")),
            row![small("Close", false, ROSE(), Message::TogglePiano)]
                .push(octave("Lower (Z)", -1))
                .push(octave("Higher (X)", 1))
                .spacing(6),
        ]
        .spacing(6)
        // Wide enough for the longest of those: the keys stay where they are as the words change.
        .width(340);
        let keys = surface(Keys {
            lowest: self.lowest(),
            held: self.held.iter().map(|h| h.n).collect(),
            drums,
            neon: None,
            fits,
        })
        .width(WHITE as f32 * 54.0)
        .height(Fill);
        Some(
            container(row![side, keys].spacing(16).align_y(Alignment::Center))
                .padding([8, 14])
                .width(Fill)
                .height(STRIP_H)
                .style(fill(PANEL()))
                .into(),
        )
    }
}

/// Which of the semitones up from C are black keys, and the white key each is after.
fn place(n: u8) -> (bool, usize) {
    let white = |n: u8| (0..n).filter(|k| !matches!(k % 12, 1 | 3 | 6 | 8 | 10)).count();
    (matches!(n % 12, 1 | 3 | 6 | 8 | 10), white(n))
}

/// A piano's own black and white, whatever the theme.
fn plain(hex: u32) -> iced::Color {
    iced::Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

struct Keys {
    lowest: i32,
    held: Vec<u8>,
    drums: bool,
    /// Drawn as lines, in this colour.
    neon: Option<iced::Color>,
    /// The key whose notes are marked, and in what colour.
    fits: Option<((u8, [bool; 12]), iced::Color)>,
}

impl Keys {
    /// A bar along the end of a key that goes with the song.
    fn mark(&self, f: &mut Frame, n: u8, r: Rectangle) {
        let Some(((root, mask), hue)) = self.fits else { return };
        if !self.drums && mask[(self.lowest + n as i32 - root as i32).rem_euclid(12) as usize] {
            let at = Point::new(r.x + 5.0, r.y + r.height - 4.0);
            f.fill_rectangle(at, Size::new(r.width - 10.0, 2.5), hue);
        }
    }
    fn rect(&self, n: u8, bounds: Rectangle) -> Rectangle {
        let w = bounds.width / WHITE as f32;
        let (black, white) = place(n);
        match black {
            true => {
                Rectangle::new(Point::new(white as f32 * w - w * 0.3, 0.0), Size::new(w * 0.6, bounds.height * 0.58))
            }
            false => Rectangle::new(Point::new(white as f32 * w, 0.0), Size::new(w - 2.0, bounds.height)),
        }
    }
    fn draw_neon(&self, f: &mut Frame, n: u8, r: Rectangle, hue: iced::Color) {
        use super::neon::{GREY, NIGHT, WHITE, hair, say, trace};
        let (black, _) = place(n);
        let held = self.held.contains(&n);
        let key = self.lowest + n as i32;
        let (at, size) = (r.position() + iced::Vector::new(0.5, 0.5), Size::new(r.width + 1.0, r.height - 1.0));
        let shape = Path::rectangle(at, if black { Size::new(r.width, r.height) } else { size });
        if black {
            f.fill(&shape, NIGHT);
        }
        if held {
            f.fill(&shape, alpha(hue, 0.22));
        }
        f.stroke(&shape, Stroke::default().with_width(1.0).with_color(if held { hue } else { hair(0.2) }));
        let mid = r.x + r.width / 2.0;
        let ink = if held { WHITE } else { GREY };
        say(f, LETTERS[n as usize].1, Point::new(mid, r.height - if black { 13.0 } else { 26.0 }), ink, 13.0, 0);
        if !held {
            self.mark(f, n, r);
        } else {
            let y = r.height - 5.0;
            let bar = Path::line(Point::new(r.x + 7.0, y), Point::new(r.x + r.width - 7.0, y));
            trace(f, &bar, hue, 2.0, 1.0);
        }
        // Under the letter, what it plays: a drum's name, or each C's.
        if self.drums {
            let pads = crate::instrument::kit_pads();
            let name = pads.iter().find(|p| p.0 as i32 == key).map(|p| p.1.clone()).unwrap_or_default();
            if black {
                // A word a line: they're narrow.
                for (i, w) in name.split(' ').enumerate() {
                    say(f, w, Point::new(mid, 9.0 + i as f32 * 9.5), ink, 8.5, 0);
                }
            } else {
                say(f, name, Point::new(mid, r.height - 11.0), ink, 10.0, 0);
            }
        } else if key % 12 == 0 {
            say(f, super::roll::key_name(key.clamp(0, 127) as u8), Point::new(mid, r.height - 11.0), ink, 10.0, 0);
        }
    }
    fn hit(&self, p: Point, bounds: Rectangle) -> Option<u8> {
        let at = |black: bool| (0..17).find(|n| place(*n).0 == black && self.rect(*n, bounds).contains(p));
        at(true).or_else(|| at(false))
    }
}

impl canvas::Program<Message> for Keys {
    /// The key the mouse is on.
    type State = Option<u8>;

    fn update(
        &self,
        down: &mut Option<u8>,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let n = self.hit(cursor.position_in(bounds)?, bounds)?;
                *down = Some(n);
                Some(Action::publish(Message::Piano(Press::Note(n, true))).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let n = down.take()?;
                Some(Action::publish(Message::Piano(Press::Note(n, false))))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _: &Option<u8>,
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let order = (0..17u8).filter(|n| !place(*n).0).chain((0..17u8).filter(|n| place(*n).0));
        for n in order {
            let (black, _) = place(n);
            let r = self.rect(n, bounds);
            let held = self.held.contains(&n);
            if let Some(hue) = self.neon {
                self.draw_neon(&mut f, n, r, hue);
                continue;
            }
            let shape = Path::rounded_rectangle(r.position(), r.size(), 4.0.into());
            f.fill(
                &shape,
                match (held, black) {
                    (true, _) => AMBER(),
                    (_, true) => plain(0x14161d),
                    _ => plain(0xd9dbe4),
                },
            );
            f.stroke(&shape, Stroke::default().with_color(color(0x3a3f4e)).with_width(1.0));
            self.mark(&mut f, n, r);
            let ink = if black && !held { plain(0xd9dbe4) } else { plain(0x14161d) };
            let write = |f: &mut Frame, content: String, y: f32, size: f32, color| {
                f.fill_text(Text {
                    content,
                    position: Point::new(r.x + r.width / 2.0, y),
                    color,
                    size: size.into(),
                    font: SANS,
                    align_x: iced::alignment::Horizontal::Center.into(),
                    align_y: iced::alignment::Vertical::Center,
                    ..Text::default()
                });
            };
            write(&mut f, LETTERS[n as usize].1.into(), r.height - if black { 11.0 } else { 23.0 }, 13.0, ink);
            // Under the letter, what it plays: a drum's name, or each C's.
            let key = self.lowest + n as i32;
            if self.drums {
                let pads = crate::instrument::kit_pads();
                let name = pads.iter().find(|p| p.0 as i32 == key).map(|p| p.1.clone()).unwrap_or_default();
                if black {
                    // A word a line: they're narrow.
                    for (i, w) in name.split(' ').enumerate() {
                        write(&mut f, w.into(), 8.0 + i as f32 * 8.5, 7.5, alpha(ink, 0.75));
                    }
                } else {
                    write(&mut f, name, r.height - 9.0, 8.5, alpha(ink, 0.75));
                }
            } else if key % 12 == 0 {
                write(&mut f, super::roll::key_name(key.clamp(0, 127) as u8), r.height - 9.0, 8.5, alpha(ink, 0.75));
            }
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, _: &Option<u8>, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        match cursor.position_in(bounds) {
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn keys_are_where_a_pianos_are() {
        // C, C#, D ... E, F: no black key between those two.
        assert_eq!((place(0), place(1), place(2)), ((false, 0), (true, 1), (false, 1)));
        assert_eq!((place(4), place(5)), ((false, 2), (false, 3)));
        assert_eq!((place(12), place(16)), ((false, 7), (false, 9)));
    }
}
