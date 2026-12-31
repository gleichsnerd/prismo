// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Help: a short tour of Prismo, the keys, and Wish in five lessons you can run.

use iced::widget::{column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill};

use super::arrange::small;
use super::say::button;
use super::style::*;
use super::{App, Message, View};

/// The tour: a page each, with the view it shows. (What's in “these” is what's written on the screen: a
/// test holds it to that.)
pub const TOUR: &[(&str, &str, Option<View>)] = &[
    (
        "Your song, seen six ways",
        "The names at the top are six ways of looking at the same song: “Arrange”, “Clips”, “Studio”, “Mixer”, \
         “Stage” and “Code”. Change something in one, and it's changed in all of them.\n\n\
         The panel along the bottom shows whatever you're working on: a track's “Sound & effects”, the “Clip” \
         that's open, or things to add from “Browse”. Press Tab to hide it, and again to have it back.\n\n\
         Looking for something? Press “Find” and type what you want to do, or the name of a track, a clip or a knob: \
         it takes you there.",
        Some(View::Arrange),
    ),
    (
        "Arrange: your song from start to end",
        "Each track is a row, and time runs from left to right. The coloured blocks are clips: they hold the notes, \
         or a recording.\n\n\
         Double-click a row to add a clip. Drag a clip to move it, or its edge to make it longer or shorter. \
         Double-click a clip to change what's in it. For more, right-click anything, or press its \u{2026}\n\n\
         Drag a track by its name to put it higher or lower, or into a group.\n\n\
         Drag along the ruler at the top to choose a part to go round and round.",
        Some(View::Arrange),
    ),
    (
        "Notes: a tune of your own",
        "Double-click a clip to see its notes: higher is a higher note, and further right is later. Click to add \
         one, drag it about, and double-click it to take it out. Drag a box round several to move them together.\n\n\
         To hear it as you go, press “Loop while I work”: the clip plays round and round while you change it (or only the bars of the notes you've picked), and “Alone” leaves \
         out the rest. Press the red button, and what you play is added each time round; Undo takes off the last layer. \
         “Stop looping” when you're done.\n\n\
         Not sure which will sound right? The coloured rows go with the rest of your song. The keys marked on the \
         piano do too: press “Keys” at the top, and play with the letters.\n\n\
         Or start from something ready-made. “Beats & tunes” in “Browse” has some that follow your own chords.",
        Some(View::Arrange),
    ),
    (
        "From a few bars to a song",
        "Most songs start as a few bars going round. When you've two parts or more that go well together, open \
         “Song” at the bottom and press “Make it a song”.\n\n\
         It brings your parts in and out over a few minutes, with a start, a main part, a break and an end. It's \
         only somewhere to begin: move things, take them out, or press Cmd+Z to have your loop back.\n\n\
         When you change a clip that's there several times, Prismo offers to change the others to match.",
        Some(View::Arrange),
    ),
    (
        "The parts of your song",
        "The green flags along the top are the parts of your song. Double-click up there to name one, such as Verse, \
         and drag its flag if it should begin somewhere else.\n\n\
         Right-click a flag for more: play that part twice, move it earlier or later, or take it out. The music \
         goes with it.\n\n\
         A song needn't stop dead, either. Press “Find”, type fade out, and the end dies away.",
        Some(View::Arrange),
    ),
    (
        "Clips: try things out",
        "A grid of clips, each going round and round for as long as you like. Press the arrow on one to start it. \
         Press the arrow at the left of a row to start the whole row together.\n\n\
         It's for finding out what goes with what, before you've decided how the song goes. “Fill it from the \
         timeline” copies in your song, a row for each part.\n\n\
         To play one in, click an empty square, press the red button, and play. Press it again, and what you played \
         goes round with the rest.\n\n\
         Like how it sounds together? With no empty clip open, the red button keeps which clips you start and stop, \
         and lays it out as a song in “Arrange”.",
        Some(View::Clips),
    ),
    (
        "Studio: make a sound of your own",
        "Each page on the left is one side of the sound, with four dials and a picture. Drag the picture, and \
         listen to what changes.\n\n\
         Play it with your computer's keyboard. Or choose “A tune” by the keys, and it plays by itself while you \
         turn things. “Surprise me” finds you another like it.\n\n\
         When you like it, press “Save this sound”, and you can use it in any song.",
        Some(View::Studio),
    ),
    (
        "Mixer: how loud everything is",
        "Each track has a fader. If you can't hear the singing, turn the others down. “Balance it”, under Master, \
         sets them all for you to start from.\n\n\
         Mute silences a track. Solo silences all the others. “Pan” moves a sound to the left or right.\n\n\
         Effects change the sound on its way out: “Reverb” puts it in a room, and “Delay” makes echoes. Add them \
         here, or under “Sound & effects”.\n\n\
         When it's all too loud together it crackles. Prismo says so at the bottom, with a button that puts it right.",
        Some(View::Mixer),
    ),
    (
        "Stage and Code: for later",
        "“Stage” is for playing to people: big buttons to jump about in your song, and a box to drag in that \
         changes the sound as you go.\n\n\
         “Code” is your whole song written as code, for those who like that. You never need it.",
        Some(View::Stage),
    ),
    (
        "Recording",
        "Click the track you want, and press the red button. Press it again to stop.\n\n\
         An audio track records your voice, or anything you plug in. The others record what you play, on a music \
         keyboard or with the letters on this one. With nothing else to play along to, there are a few clicks \
         first, and they go on while you play. Along with a song, four clicks come first, then the song.\n\n\
         Too high to sing? Open “Song” at the bottom, and “Lower” moves the whole song down to suit you. It's best \
         done before you sing.\n\n\
         A little out of time? Press “Tidy what I played” at the bottom when you've finished.\n\n\
         One cough or wrong word? Double-click the recording, drag across it in the wave, and press Delete.\n\n\
         Another go? You're back where you began, so press the red button again. Sing it again and the new one \
         plays, with the last one kept: double-click it to choose. Play it again and it's added to what's there, \
         until you press “Only the new”.",
        Some(View::Arrange),
    ),
    (
        "Saving and sharing",
        "“Save” keeps your song so you can go on with it. Prismo also keeps a backup as you go, and “History” \
         has your earlier saves.\n\n\
         “Export” makes a file that anybody can play. Choose what it's for, and Prismo sees to the rest.",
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

/// The page that's the sheet of shortcuts.
pub const SHEET: usize = TOUR.len() + 1;
/// And the one that's everything there is to write in Wish.
pub const REFERENCE: usize = SHEET + 1;

/// Everything there is to write: how it's written and what it does, and beside that an example.
fn reference<'a>() -> Element<'a, Message> {
    let mut all = column![text("Everything you can write in Wish").size(22).font(SANS).color(VIOLET())].spacing(26);
    for s in wish::reference::SECTIONS {
        let about = text(s.about).size(13).font(SANS).color(DIM());
        let mut c = column![text(s.title).size(17).font(SANS).color(AMBER()), about].spacing(10);
        for e in s.entries {
            let options = e.options.iter().map(|(name, what)| {
                row![
                    text(*name).size(12).font(MONO).color(MINT()).width(56),
                    text(*what).size(12).font(SANS).color(DIM()).width(Fill)
                ]
                .into()
            });
            let says = column![
                super::writing::coloured(e.how, 13.0),
                text(e.what).size(13).font(SANS),
                iced::widget::Column::with_children(options).spacing(2),
            ];
            let example =
                container(super::writing::coloured(e.example, 12.0)).padding([7, 10]).width(Fill).style(|_| {
                    iced::widget::container::Style {
                        background: Some(iced::Background::Color(LANE_BG())),
                        border: iced::Border { color: LINE(), width: 1.0, radius: 6.0.into() },
                        ..Default::default()
                    }
                });
            c = c.push(row![says.spacing(4).width(Fill), example].spacing(18));
        }
        all = all.push(c);
    }
    // (Room on the right for the scroller.)
    scrollable(container(all).padding(iced::Padding::ZERO.right(16))).height(560).into()
}

impl App {
    pub fn help_view(&self, page: usize) -> Element<'_, Message> {
        let n = TOUR.len();
        let body: Element<'_, Message> = if page < n {
            let (title, words, _) = TOUR[page];
            column![
                // Up here, where they stay put: the pages are longer and shorter.
                row![
                    dim(format!("Tour · {} of {n}. The arrow keys turn the page", page + 1)).width(Fill),
                    (page > 0).then(|| small("Back", false, VIOLET(), Message::Help(Some(page.saturating_sub(1))))),
                    if page + 1 < n {
                        small("Next", true, MINT(), Message::Help(Some(page + 1)))
                    } else {
                        small("Done", true, MINT(), Message::Help(None))
                    },
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text(title).size(22).font(SANS).color(VIOLET()),
                text(super::tips::keys(words)).size(14).font(SANS),
            ]
            .spacing(12)
            .into()
        } else if page == n {
            let mut c = column![
                dim("Wish in five lessons"),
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
            c = c.push(small("Shortcuts", false, VIOLET(), Message::Help(Some(SHEET))));
            scrollable(c).height(520).into()
        } else if page == REFERENCE {
            reference()
        } else {
            self.sheet()
        };
        let tabs = row![
            small("Tour", page < n, VIOLET(), Message::Help(Some(0))),
            small("Wish lessons", page == n, VIOLET(), Message::Help(Some(n))),
            small("Wish reference", page == REFERENCE, VIOLET(), Message::Help(Some(REFERENCE))),
            small("Shortcuts", page == SHEET, VIOLET(), Message::Help(Some(SHEET))),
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
            .width(if page > n { 1080 } else { 720 })
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(PANEL())),
                border: iced::Border { color: VIOLET(), width: 1.0, radius: 12.0.into() },
                ..Default::default()
            })
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the tour calls things is what's written on them.
    #[test]
    fn the_tour_says_what_is_there() {
        let mut all = String::new();
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui")];
        while let Some(folder) = folders.pop() {
            for f in std::fs::read_dir(folder).unwrap().flatten() {
                if f.path().is_dir() {
                    folders.push(f.path());
                } else if f.file_name() != "help.rs" {
                    all += &std::fs::read_to_string(f.path()).unwrap();
                }
            }
        }
        all += &crate::devices::all().iter().map(|d| format!("\"{}\"", d.name)).collect::<String>();
        let mut names = 0;
        for (title, words, _) in TOUR {
            for name in words.split('“').skip(1).map(|w| w.split('”').next().unwrap()) {
                assert!(all.contains(&format!("\"{name}\"")), "{title}: nothing's called {name}");
                names += 1;
            }
            for w in ["lane", "comp ", "stems", "LFO", "automat", "X/Y", "snapshot", "transport", "devices"] {
                assert!(!words.contains(w), "{title}: {w}");
            }
        }
        assert!(names > 20);
        // Each page at the top has its say.
        for v in ["Arrange", "Clips", "Studio", "Mixer", "Stage", "Code"] {
            assert!(TOUR.iter().any(|t| t.0.contains(v)), "{v}");
        }
    }
}
