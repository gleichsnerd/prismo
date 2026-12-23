// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Help: a short tour of Prismo, the keys, and Wish in five lessons you can run.

use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill};

use super::arrange::small;
use super::style::*;
use super::{App, Message, View};

/// The tour: a page each, with the view it shows.
pub const TOUR: &[(&str, &str, Option<View>)] = &[
    (
        "A project, and four ways to look at it",
        "Everything you make lives in one project: its tracks, clips, devices, mixes and script. Arrange, Mixer, Stage \
         and Score are ways of looking at the same song, so a change in one shows in all of them. The panel \
         underneath (Tab shows and hides it) holds the selected track's sound and effects, the open clip, the song's time, \
         Wish, setup, history and the browser.",
        Some(View::Arrange),
    ),
    (
        "Arrange",
        "Tracks run down, time runs across. Double-click a lane for a clip, drag clips to move them, drag their \
         edges to trim, Cmd+E splits at the playhead. Drag across the ruler to set the loop. Open a clip to edit \
         its notes in the piano roll, a drum clip as a grid of squares, or an audio clip's gain, fades, warp and slices.",
        Some(View::Arrange),
    ),
    (
        "Mixer and effects",
        "Each track has a strip: its output, effects, sends, pan and fader. Add effects from Sound & effects: Prismo's \
         effects, an EQ, dynamics, meters, or your CLAP, VST3 and Audio Unit plugins. Any control can be automated (right-click it, Draw its changes) \
         or moved by an LFO, envelope, follower, steps or a Wish shape (right-click it, Make it move).",
        Some(View::Mixer),
    ),
    (
        "Stage and Code",
        "Stage is for playing live: markers become scenes that launch on the next bar, mix snapshots launch the \
         same way, and the X/Y pad moves two controls at once. Code shows the whole song as a Wish script that \
         builds it again.",
        Some(View::Stage),
    ),
    (
        "Recording",
        "Arm a track (R), press Record. Instrument tracks record what your MIDI keyboard plays; audio tracks \
         record the input. Going round the loop keeps every time round as a take: choose one, or comp the best \
         parts from several. Count-in and punch are in the Song tab.",
        Some(View::Arrange),
    ),
    (
        "Getting it out",
        "Export writes the song or the loop as WAV, FLAC, MP3 or Ogg, at a loudness you choose. Stems, MIDI and \
         DAWproject files (for Bitwig, Studio One, Cubase) are in Setup. Every save is also kept as a version in \
         History, and the project is backed up every minute.",
        None,
    ),
];

/// Wish in five lessons: what it shows, and code to run.
pub const LESSONS: &[(&str, &str, &str)] = &[
    (
        "1 · A loop",
        "A loop runs every so many beats while the song plays. Steps are written as notes; ~ is a rest.",
        "seq.loop(\"hats\", {every = 1}, function(t)\n  t:steps(\"Drums\", \"f#1 f#1 f#1 f#1\", {vel = 0.5})\nend)\n",
    ),
    (
        "2 · Change it while it plays",
        "Run a loop again and it takes over on its next turn. t:every(n) is true every nth time round.",
        "seq.loop(\"bass\", {every = 4}, function(t)\n  local root = t:every(2) and \"a1\" or \"f1\"\n  t:steps(\"Bass\", root .. \" ~ \" .. root .. \" ~\")\nend)\n",
    ),
    (
        "3 · Chance and choice",
        "t:chance(p) and t:pick{...} make each time round a little different.",
        "seq.loop(\"keys\", {every = 2}, function(t)\n  if t:chance(0.7) then\n    t:play(\"Keys\", t:pick({\"e4\", \"g4\", \"a4\", \"c5\"}), {len = 0.5})\n  end\nend)\n",
    ),
    (
        "4 · Sounds in code",
        "patch.load starts from a factory patch; change it and give it to a track.",
        "local p = patch.load(\"Reese\")\np.f1_cutoff = 420\nhost.track(\"Bass\").patch = p\n",
    ),
    (
        "5 · The DAW itself",
        "host reaches the project: tracks, volumes, devices, markers, commands, the transport.",
        "host.track(\"Pad\").volume = -14\nhost.track(\"Master\"):device(\"limiter\")\nhost.marker(\"Drop\", 16)\n",
    ),
];

pub const KEYS: &[(&str, &str)] = &[
    ("Space", "play and pause"),
    ("R", "record"),
    ("L", "loop on and off"),
    ("Home", "to the start"),
    ("Tab", "show or hide the panel"),
    ("Cmd+K", "every command"),
    ("Cmd+Z / Shift+Cmd+Z", "undo / redo"),
    ("Cmd+S / Shift+Cmd+S", "save / save as"),
    ("Cmd+E / Cmd+J", "split / join clips"),
    ("Cmd+D", "duplicate"),
    ("Cmd+C, X, V", "copy, cut, paste"),
    ("Cmd+I", "import audio"),
    ("Cmd+1 … Cmd+4", "Arrange, Mixer, Stage, Code"),
    ("Q", "quantize the open clip"),
    ("M", "mute the selected clips"),
    ("Alt+Up/Down, Shift+Up/Down", "transpose by a semitone, an octave"),
    ("Cmd+Enter", "run the Wish script"),
    ("F1", "this help"),
];

impl App {
    pub fn help_view(&self, page: usize) -> Element<'_, Message> {
        let n = TOUR.len();
        let body: Element<'_, Message> = if page < n {
            let (title, words, _) = TOUR[page];
            column![
                text(format!("TOUR · {} of {n}", page + 1)).size(9).font(SANS).color(DIM()),
                text(title).size(22).font(SANS).color(VIOLET()),
                text(words).size(14).font(SANS),
                row![
                    small("Back", false, VIOLET(), Message::Help(Some(page.saturating_sub(1)))),
                    small(
                        if page + 1 < n { "Next" } else { "Wish lessons" },
                        true,
                        MINT(),
                        Message::Help(Some(page + 1))
                    ),
                ]
                .spacing(6),
            ]
            .spacing(12)
            .into()
        } else if page == n {
            let mut c = column![
                text("WISH IN FIVE LESSONS").size(9).font(SANS).color(DIM()),
                text("Each opens in the Wish tab and runs. Press Play to hear it.").size(13).font(SANS),
            ]
            .spacing(10);
            for (i, (title, words, code)) in LESSONS.iter().enumerate() {
                c = c.push(
                    container(
                        column![
                            row![
                                text(*title).size(14).font(SANS).width(Fill),
                                small("Try it", false, MINT(), Message::Lesson(i)),
                            ]
                            .align_y(Alignment::Center),
                            text(*words).size(12).font(SANS).color(DIM()),
                            text(code.trim_end()).size(12).font(MONO),
                        ]
                        .spacing(6),
                    )
                    .padding(10)
                    .width(Fill)
                    .style(|_| iced::widget::container::Style {
                        background: Some(iced::Background::Color(LANE_BG())),
                        border: iced::Border { color: LINE(), width: 1.0, radius: 6.0.into() },
                        ..Default::default()
                    }),
                );
            }
            c = c.push(small("Keys", false, VIOLET(), Message::Help(Some(n + 1))));
            scrollable(c).height(520).into()
        } else {
            let mut c = column![text("KEYS").size(9).font(SANS).color(DIM())].spacing(5);
            for (k, what) in KEYS {
                c = c.push(row![
                    text(super::tips::keys(k)).size(12).font(MONO).width(220),
                    text(*what).size(12).font(SANS)
                ]);
            }
            c = c.push(small("Back to the tour", false, VIOLET(), Message::Help(Some(0))));
            c.into()
        };
        let tabs = row![
            small("Tour", page < n, VIOLET(), Message::Help(Some(0))),
            small("Wish lessons", page == n, VIOLET(), Message::Help(Some(n))),
            small("Keys", page > n, VIOLET(), Message::Help(Some(n + 1))),
            small("First steps", false, AMBER(), Message::FirstSteps(true)),
            iced::widget::Space::new().width(Fill),
            button(text("Close").size(12).font(SANS))
                .padding([4, 10])
                .style(chip(false, DIM()))
                .on_press(Message::Help(None)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        container(column![tabs, body].spacing(16))
            .padding(22)
            .width(720)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(PANEL())),
                border: iced::Border { color: VIOLET(), width: 1.0, radius: 12.0.into() },
                ..Default::default()
            })
            .into()
    }
}
