// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The keyboard: every shortcut in one table. Pressing a key, the sheet of keys (?), the
//! tooltips, the right-click menus and the command finder all read it, so what's shown is
//! always what works.

use std::collections::HashMap;
use std::sync::OnceLock;

use iced::keyboard::{self, Key, key::Code, key::Named, key::Physical};
use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Fill};

use super::style::*;
use super::{App, Message, Tab, View};
use crate::model::{Instrument, Kind};
use crate::time;

/// What a shortcut does: always the same thing, or what fits (nothing, if nothing does).
#[derive(Clone, Copy)]
pub enum Act {
    Do(fn() -> Message),
    Fit(fn(&App) -> Option<Message>),
}

pub struct Short {
    /// The first is the one shown; the rest do the same.
    pub keys: &'static [&'static str],
    pub what: &'static str,
    pub act: Act,
    /// Held down, it goes on doing it.
    pub repeats: bool,
}

const fn once(keys: &'static [&'static str], what: &'static str, m: fn() -> Message) -> Short {
    Short { keys, what, act: Act::Do(m), repeats: false }
}
const fn held(keys: &'static [&'static str], what: &'static str, m: fn() -> Message) -> Short {
    Short { keys, what, act: Act::Do(m), repeats: true }
}
const fn fit(keys: &'static [&'static str], what: &'static str, m: fn(&App) -> Option<Message>) -> Short {
    Short { keys, what, act: Act::Fit(m), repeats: false }
}
const fn fit_held(keys: &'static [&'static str], what: &'static str, m: fn(&App) -> Option<Message>) -> Short {
    Short { keys, what, act: Act::Fit(m), repeats: true }
}

/// Every shortcut, by what it's about.
pub const ALL: &[(&str, &[Short])] = &[
    (
        "Playing",
        &[
            once(&["Space"], "Play or pause", || Message::TogglePlay),
            once(&["R"], "Record", || Message::Record),
            once(&["Shift+K"], "Keep what I just played", || Message::KeepPlayed),
            once(&["L"], "Loop on or off", || Message::ToggleLoop),
            once(&["Shift+Space"], "Loop the clip you're working on", || Message::LoopClip),
            once(&["C"], "Click (metronome) on or off", || Message::ToggleMetronome),
            once(&["T"], "Tap the tempo", || Message::Tap),
            once(&["Shift+Cmd+K"], "Play notes with the letters", || Message::TogglePiano),
            once(&["Home", "Cmd+Left"], "To the start", || Message::ToStart),
            fit(&["End", "Cmd+Right"], "To the end", |a| Some(Message::Seek(a.set.length()))),
            fit_held(&["Left"], "Back a step, or move notes", |a| a.step_keys(-1.0, false)),
            fit_held(&["Right"], "On a step, or move notes", |a| a.step_keys(1.0, false)),
            fit_held(&["Shift+Left"], "Back a bar", |a| a.step_keys(-1.0, true)),
            fit_held(&["Shift+Right"], "On a bar", |a| a.step_keys(1.0, true)),
        ],
    ),
    (
        "Tracks",
        &[
            fit_held(&["Up"], "The track, sound or note above", |a| a.row_keys(-1)),
            fit_held(&["Down"], "The track, sound or note below", |a| a.row_keys(1)),
            fit(&["M"], "Mute the track", |a| a.track.map(Message::Mute)),
            fit(&["S"], "Solo the track", |a| a.track.map(Message::Solo)),
            fit(&["Shift+R"], "Get the track ready to record", |a| a.track.map(Message::Arm)),
            fit(&["F2"], "Rename the track", |a| a.track.map(|t| Message::Rename(Some(t)))),
            fit(&["Shift+Cmd+D"], "Duplicate the track", |a| a.track.map(Message::DuplicateTrack)),
            once(&["Cmd+T"], "New synth track", || {
                Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Pluck")))
            }),
            once(&["Shift+Cmd+T"], "New audio track", || Message::AddTrack(Kind::Audio, Instrument::kit())),
        ],
    ),
    (
        "Clips and notes",
        &[
            held(&["Cmd+Z"], "Undo", || Message::Undo),
            held(&["Shift+Cmd+Z", "Cmd+Y"], "Redo", || Message::Redo),
            once(&["Cmd+C"], "Copy", || Message::Copy),
            once(&["Cmd+X"], "Cut", || Message::Cut),
            once(&["Cmd+V"], "Paste at the playhead", || Message::Paste),
            held(&["Cmd+D"], "Duplicate", || Message::Duplicate),
            once(&["Cmd+A"], "Select all the notes, or all the clips", || Message::SelectAll),
            once(&["Delete", "Backspace"], "Delete", || Message::DeleteSelected),
            once(&["Cmd+E"], "Split clips at the playhead", || Message::Split),
            once(&["Cmd+J"], "Join clips", || Message::Join),
            once(&["Shift+M"], "Mute clips", || Message::ClipMute),
            once(&["Shift+L"], "Repeat clips", || Message::ClipLoop),
            once(&["Q"], "Tidy the notes' timing", || Message::Quantize),
            held(&["Shift+Up"], "Notes up an octave", || Message::Transpose(12)),
            held(&["Shift+Down"], "Notes down an octave", || Message::Transpose(-12)),
            held(&["Alt+Up"], "Notes up a semitone", || Message::Transpose(1)),
            held(&["Alt+Down"], "Notes down a semitone", || Message::Transpose(-1)),
        ],
    ),
    (
        "Getting around",
        &[
            once(&["Cmd+1"], "Arrange", || Message::SetView(View::Arrange)),
            // In the order they have along the top.
            once(&["Cmd+2"], "Clips", || Message::SetView(View::Clips)),
            once(&["Cmd+3"], "Studio", || Message::SetView(View::Studio)),
            once(&["Cmd+4"], "Mixer", || Message::SetView(View::Mixer)),
            once(&["Cmd+5"], "Stage", || Message::SetView(View::Stage)),
            once(&["Cmd+6"], "Code", || Message::SetView(View::Score)),
            once(&["1"], "Browse", || Message::SetTab(Tab::Browse)),
            once(&["2"], "Sound & effects", || Message::SetTab(Tab::Devices)),
            once(&["3"], "Clip", || Message::SetTab(Tab::Editor)),
            once(&["4"], "Song", || Message::SetTab(Tab::Song)),
            once(&["5"], "Wish", || Message::SetTab(Tab::Script)),
            once(&["6"], "History", || Message::SetTab(Tab::History)),
            once(&["7", "Cmd+,"], "Setup", || Message::SetTab(Tab::Setup)),
            once(&["Tab"], "Show or hide the panel", || Message::TogglePanel),
            once(&["F6"], "Go round everything with Tab and Enter", || Message::Noop),
            fit_held(&["Shift+Tab"], "Back, while going round", |_| None),
            fit(&["Enter"], "Open the clip, or press what you've gone round to", |a| a.enter_keys()),
            once(&["Cmd+B"], "Back to where you were before Find", || Message::GoBack),
            once(&["Cmd+F"], "Find a sound", || Message::FindSound),
            fit_held(&["Cmd++"], "Zoom in", |a| Some(a.zoom_keys(1.25))),
            fit_held(&["Cmd+-"], "Zoom out", |a| Some(a.zoom_keys(0.8))),
            once(&["Z"], "See the whole song", || Message::ZoomAll),
            once(&["Escape"], "Close what's open, or choose nothing", || Message::Dismiss),
        ],
    ),
    (
        "Project",
        &[
            once(&["Cmd+N"], "New project", || Message::New),
            once(&["Cmd+O"], "Open a project", || Message::Open),
            once(&["Cmd+S"], "Save", || Message::Save),
            once(&["Shift+Cmd+S"], "Save as", || Message::SaveAs),
            once(&["Cmd+I"], "Bring in a sound file", || Message::ImportAudio),
            once(&["Shift+Cmd+E"], "Export", || Message::ExportOpen),
            once(&["Cmd+Enter"], "Run the Wish script", || Message::ScriptRun),
            once(&["Cmd+Q"], "Close Prismo", || Message::Close(super::Close::Ask)),
        ],
    ),
    (
        "Help",
        &[
            once(&["F11"], "Full screen, or back to a window", || Message::FullScreen),
            once(&["Cmd+K"], "Find any command, track, clip or knob", || Message::OpenPalette),
            once(&["?"], "These shortcuts", || Message::Help(Some(super::help::SHEET))),
            once(&["F1"], "The tour and Wish lessons", || Message::Help(Some(0))),
        ],
    ),
];

/// The shortcut some keys are for.
pub fn find(keys: &str) -> Option<&'static Short> {
    static BY: OnceLock<HashMap<&'static str, &'static Short>> = OnceLock::new();
    BY.get_or_init(|| ALL.iter().flat_map(|g| g.1).flat_map(|s| s.keys.iter().map(move |k| (*k, s))).collect())
        .get(keys)
        .copied()
}

/// The keys that do what a message does, if there are any.
pub fn of(m: &Message) -> Option<&'static str> {
    static BY: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let by = BY.get_or_init(|| {
        let mut by = HashMap::new();
        for s in ALL.iter().flat_map(|g| g.1) {
            if let Act::Do(m) = s.act {
                by.entry(format!("{:?}", m())).or_insert(s.keys[0]);
            }
        }
        by
    });
    by.get(&format!("{m:?}")).copied()
}

/// A press in the table's words, "Shift+Cmd+Z", and whether the key's being held.
/// Cmd is Ctrl off a Mac (and Ctrl works on one).
pub fn pressed(event: keyboard::Event) -> Option<(String, bool)> {
    let keyboard::Event::KeyPressed { key, modified_key, physical_key, modifiers, repeat, .. } = event else {
        return None;
    };
    let mut shift = modifiers.shift();
    // Signs go by what's typed, wherever a keyboard has them.
    let sign = match modified_key.as_ref() {
        Key::Character(c @ ("?" | "+" | "-" | ",")) => Some(c.to_string()),
        Key::Character("=") if !shift => Some("+".into()),
        _ => None,
    };
    let name = if let Some(s) = sign {
        shift = false;
        s
    } else {
        match key.as_ref() {
            Key::Named(n) => match n {
                Named::ArrowUp => "Up".into(),
                Named::ArrowDown => "Down".into(),
                Named::ArrowLeft => "Left".into(),
                Named::ArrowRight => "Right".into(),
                n => format!("{n:?}"),
            },
            Key::Character(_) => match physical_key {
                // Digits by where they are: some keyboards want Shift for them.
                Physical::Code(Code::Digit1) => "1".into(),
                Physical::Code(Code::Digit2) => "2".into(),
                Physical::Code(Code::Digit3) => "3".into(),
                Physical::Code(Code::Digit4) => "4".into(),
                Physical::Code(Code::Digit5) => "5".into(),
                Physical::Code(Code::Digit6) => "6".into(),
                Physical::Code(Code::Digit7) => "7".into(),
                // Letters by what they say, or by where they are when they aren't Latin.
                _ => key.to_latin(physical_key)?.to_uppercase().to_string(),
            },
            Key::Unidentified => return None,
        }
    };
    let mut keys = String::new();
    for (on, word) in
        [(modifiers.alt(), "Alt+"), (shift, "Shift+"), (modifiers.command() || modifiers.control(), "Cmd+")]
    {
        if on {
            keys.push_str(word);
        }
    }
    Some((keys + &name, repeat))
}

impl App {
    /// Whether keys are for notes: some are picked in the editor, and they were touched last.
    pub fn on_notes(&self) -> bool {
        self.in_notes() && !self.notes.is_empty()
    }

    /// Left and right: the notes picked, or the playhead.
    fn step_keys(&self, by: f64, bar: bool) -> Option<Message> {
        if self.on_notes() && !bar {
            return Some(Message::MoveNotes { keys: 0, beats: by * self.grid, copy: false });
        }
        let at = self.playhead.max(0.0);
        let (_, start, len) = time::bar_of(&self.set, at);
        let to = if bar {
            match by < 0.0 {
                // Back to this bar's start first, if it's past it.
                true if at > start + 1e-6 => start,
                true => time::bar_of(&self.set, (start - 1e-3).max(0.0)).1,
                false => start + len,
            }
        } else {
            let step = if self.set.snap > 0.0 { self.set.snap } else { 0.25 };
            let n = at / step;
            // Onto the grid, from wherever it is.
            (if by < 0.0 { (n - 1e-6).ceil() - 1.0 } else { (n + 1e-6).floor() + 1.0 }) * step
        };
        Some(Message::Seek(to.max(0.0)))
    }

    /// Enter: the clip that's chosen, to change what's in it.
    fn enter_keys(&self) -> Option<Message> {
        match self.selected[..] {
            [c] if self.view == View::Arrange && !self.on_notes() => Some(Message::OpenClip(c)),
            _ => None,
        }
    }

    /// Up and down: the notes picked, or which track.
    fn row_keys(&self, by: i32) -> Option<Message> {
        if self.on_notes() {
            return Some(Message::MoveNotes { keys: -by, beats: 0.0, copy: false });
        }
        // Down Browse's list, hearing each, once one has been heard.
        if self.tab == Tab::Browse
            && self.panel
            && let Some(h) = &self.heard
        {
            let all = self.can_hear();
            let i = all.iter().position(|x| *x == h.what)? as i32 + by;
            return all.get(usize::try_from(i).ok()?).map(|x| Message::Hear(Some(x.clone())));
        }
        let order = self.order();
        let i = match self.track.and_then(|t| order.iter().position(|x| *x == t)) {
            Some(i) => i as i32 + by,
            None => 0,
        };
        order.get(usize::try_from(i).ok()?).map(|t| Message::SelectTrack(*t))
    }

    /// Zooming goes in on the playhead if it's in view, and the middle if not.
    fn zoom_keys(&self, factor: f32) -> Message {
        let wide = ((self.size.0 - super::arrange::HEADER) / self.zoom) as f64;
        let seen = self.playhead >= self.scroll && self.playhead <= self.scroll + wide;
        Message::Zoom { factor, anchor: if seen { self.playhead } else { self.scroll + wide / 2.0 } }
    }

    /// The sheet of every shortcut.
    pub fn sheet(&self) -> Element<'_, Message> {
        let group = |(name, list): &'static (&'static str, &'static [Short])| -> Element<'_, Message> {
            let mut c = column![text(*name).size(13).font(SANS).color(VIOLET())].spacing(4);
            for s in *list {
                c = c.push(
                    row![
                        container(caps(s.keys[0])).width(136),
                        text(s.what).size(12).font(SANS).color(TEXT()).width(Fill),
                    ]
                    .align_y(Alignment::Center),
                );
            }
            c.into()
        };
        // Three columns, as even as the groups allow.
        let col = |of: &[usize]| {
            let mut c = column![].spacing(16).width(Fill);
            for i in of {
                c = c.push(group(&ALL[*i]));
            }
            c
        };
        column![
            row![col(&[0, 1]), col(&[2, 4]), col(&[3, 5])].spacing(22),
            dim(
                "Letters work when you aren't typing in a box. With notes picked in the Clip tab, the arrows move them. In Browse, once you've heard a sound, Up and Down play the next. While you write Wish, Ctrl+Space shows what could come next, and Alt+Up and Alt+Down turn the number by the caret."
            ),
        ]
        .spacing(14)
        .into()
    }
}

/// Keys drawn as keys.
fn caps<'a>(keys: &str) -> Element<'a, Message> {
    let shown = super::tips::keys(keys);
    // "Cmd++" ends in the plus key itself.
    let (rest, last) = match shown.strip_suffix("++") {
        Some(rest) => (Some(rest.to_string()), "+".to_string()),
        None => match shown.rsplit_once('+') {
            Some((rest, last)) if !last.is_empty() => (Some(rest.to_string()), last.to_string()),
            _ => (None, shown.clone()),
        },
    };
    let mut r = row![].spacing(3);
    for k in rest.iter().flat_map(|r| r.split('+')).map(str::to_string).chain([last]) {
        r = r.push(container(text(k).size(11).font(MONO).color(AMBER())).padding([4, 7]).style(|_| {
            iced::widget::container::Style {
                background: Some(iced::Background::Color(LANE_BG())),
                border: iced::Border { color: LINE(), width: 1.0, radius: 4.0.into() },
                ..Default::default()
            }
        }));
    }
    r.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::{Location, Modifiers};

    fn press(key: Key, typed: &str, code: Code, modifiers: Modifiers) -> Option<String> {
        let modified_key = if typed.is_empty() { key.clone() } else { Key::Character(typed.into()) };
        pressed(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key: Physical::Code(code),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
        .map(|p| p.0)
    }

    #[test]
    fn no_keys_do_two_things() {
        let mut seen = std::collections::HashSet::new();
        for k in ALL.iter().flat_map(|g| g.1).flat_map(|s| s.keys) {
            assert!(seen.insert(k), "{k} is there twice");
        }
    }

    #[test]
    fn presses_read_as_the_table_has_them() {
        let c = |s: &str| Key::Character(s.into());
        let (none, shift, cmd) = (Modifiers::empty(), Modifiers::SHIFT, Modifiers::COMMAND);
        assert_eq!(press(c("z"), "Z", Code::KeyZ, cmd | shift).unwrap(), "Shift+Cmd+Z");
        assert_eq!(press(Key::Named(Named::ArrowUp), "", Code::ArrowUp, Modifiers::ALT).unwrap(), "Alt+Up");
        assert_eq!(press(Key::Named(Named::Space), " ", Code::Space, none).unwrap(), "Space");
        // Signs, wherever they're typed.
        assert_eq!(press(c("/"), "?", Code::Slash, shift).unwrap(), "?");
        assert_eq!(press(c("ß"), "?", Code::Minus, shift).unwrap(), "?");
        assert_eq!(press(c("="), "=", Code::Equal, cmd).unwrap(), "Cmd++");
        assert_eq!(press(c("="), "+", Code::Equal, cmd | shift).unwrap(), "Cmd++");
        // A French keyboard's digits, and a Russian one's letters.
        assert_eq!(press(c("&"), "&", Code::Digit1, none).unwrap(), "1");
        assert_eq!(press(c("я"), "я", Code::KeyZ, cmd).unwrap(), "Cmd+Z");
        // Each of those does something.
        for k in ["Shift+Cmd+Z", "Alt+Up", "Space", "?", "Cmd++", "1", "Cmd+Z"] {
            assert!(find(k).is_some(), "{k}");
        }
    }
}
