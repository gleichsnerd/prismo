// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The menus a right-click opens: what's in each, and how they look.

use iced::widget::{Space, column, container, mouse_area, pin, row, text};
use iced::{Alignment, Element, Fill, Point, Theme};

use super::alike::{AlikeDo, Of};
use super::arrange::small;
use super::early::Early;
use super::say::{button, pick_list};
use super::style::*;
use super::tips::keys;
use super::{App, Message, Tab, View};
use crate::edit::{self, Idea};
use crate::hear::What;
use crate::model::{Clip, Kind, Target, Track};
use crate::time;

const MENU_W: f32 = 236.0;
const ITEM_H: f32 = 27.0;

/// A kind of thing to do to notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Timing,
    Feel,
    Rhythm,
    Pitch,
    Chords,
    /// Another chord in place of the one in hand.
    Swap,
    Ideas,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Tool::Timing => "Timing",
            Tool::Feel => "Feel",
            Tool::Rhythm => "Rhythm",
            Tool::Pitch => "Pitch",
            Tool::Chords => "Make chords",
            Tool::Swap => "Change this chord",
            Tool::Ideas => "Give me an idea",
        }
    }
}

/// What a right-click menu is for.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuOf {
    /// A clip, and the beat of the song that was pointed at in it.
    Clip(u64, Option<f64>),
    /// What a clip can be made into.
    ClipInto(u64, Option<f64>),
    Track(u64),
    /// What can be done to the open clip's notes, and a kind of it.
    Notes(Option<Tool>),
    /// A hit in the drum squares: which drum, and when.
    Hit(u8, f64),
    /// A drum of a kit: its track and key.
    Drum(u64, u8),
    /// A square of the clip grid: its track and row.
    Square(u64, usize),
    /// A row of it.
    Scene(usize),
    /// A place in the song, on the ruler.
    Time(f64),
    /// An empty place on a track, and its beat.
    Lane(u64, f64),
    /// A knob: its track, what it turns, its name, and where it starts.
    Knob(u64, crate::model::Target, String, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub at: Point,
    pub of: MenuOf,
}

/// A menu's rows, from the top.
#[derive(Default)]
struct Rows<'a>(Vec<Element<'a, Message>>);

impl<'a> Rows<'a> {
    fn item(&mut self, label: &str, does: impl Into<Vec<Message>>) {
        self.keyed(label, "", does);
    }

    /// One with a shortcut, which is shown beside it.
    fn keyed(&mut self, label: &str, key: &str, does: impl Into<Vec<Message>>) {
        self.row(label, key, TEXT(), does.into());
    }

    /// One that takes something away.
    fn danger(&mut self, label: &str, key: &str, does: impl Into<Vec<Message>>) {
        self.row(label, key, ROSE(), does.into());
    }

    /// One of several to choose from, with a tick if it's the one that's on.
    fn choice(&mut self, label: &str, on: bool, does: Message) {
        self.item(&if on { format!("{label}  \u{2713}") } else { label.to_string() }, [does]);
    }

    fn row(&mut self, label: &str, key: &str, color: iced::Color, does: Vec<Message>) {
        let words = row![
            text(label.to_string()).size(12).font(SANS).color(color).width(Fill),
            text(keys(key)).size(11).font(MONO).color(DIM()),
        ];
        let lit = |st| {
            matches!(st, button::Status::Hovered | button::Status::Pressed)
                .then(|| iced::Background::Color(ink(iced::color!(0x242938))))
        };
        self.0.push(
            button(words.align_y(Alignment::Center))
                .padding([5, 10])
                .width(Fill)
                .style(move |_, st| button::Style {
                    background: lit(st),
                    border: iced::Border { radius: 4.0.into(), ..Default::default() },
                    ..Default::default()
                })
                .on_press(Message::MenuDo(does))
                .into(),
        );
    }

    /// Opens more of the menu, in its place.
    fn page(&mut self, label: &str, of: MenuOf) {
        self.0.push(
            button(text(label.to_string()).size(12).font(SANS).width(Fill))
                .padding([5, 10])
                .width(Fill)
                .style(quiet(false, VIOLET()))
                .on_press(Message::MenuPage(of))
                .into(),
        );
    }

    /// Words that aren't to be pressed: what the rest is about, or what it does.
    fn note(&mut self, words: impl Into<String>) {
        self.0.push(container(dim(words.into())).padding([4, 10]).into());
    }

    /// A thin line between kinds of thing.
    fn rule(&mut self) {
        let line = container(Space::new()).height(1).width(Fill).style(fill(LINE()));
        self.0.push(container(line).padding([4, 10]).into());
    }

    /// The colours to choose from. `now`: the one it has.
    fn colors(&mut self, now: Option<u8>, choose: impl Fn(u8) -> Message) {
        // By name: under "Turn it into", they'd seem to be what it's turned into.
        let name = dim("Colour");
        let swatch = |i: usize, color: iced::Color| {
            let on = now == Some(i as u8);
            button(Space::new().width(28).height(22))
                .named(TRACK_NAMES[i])
                .on(on)
                .padding(0)
                .style(move |_, _| button::Style {
                    background: Some(iced::Background::Color(color)),
                    // The one it has is ringed.
                    border: iced::Border {
                        color: if on { TEXT() } else { iced::Color::TRANSPARENT },
                        width: 2.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(Message::MenuDo(vec![choose(i as u8)]))
                .into()
        };
        let all = row(TRACK().iter().enumerate().map(|(i, color)| swatch(i, *color))).spacing(6);
        self.0.push(container(column![name, all].spacing(4)).padding([4, 10]).into());
    }

    /// A list that opens, for when there's too much to show.
    fn list(&mut self, name: &'a str, all: Vec<String>, now: Option<String>, choose: impl Fn(String) -> Message + 'a) {
        let shown = now.is_some();
        let list = pick_list(all, now, move |n| Message::MenuDo(vec![choose(n)]))
            .named(name)
            .placeholder(format!("{name}…"))
            .text_size(11)
            .padding([4, 8])
            .width(Fill)
            .style(picker);
        let name = shown.then(|| dim(name));
        self.0.push(container(column![name, list].spacing(3)).padding([4, 7]).into());
    }

    /// A few short buttons in a row, after what they're for.
    fn buttons(&mut self, name: &'a str, all: impl IntoIterator<Item = (&'static str, bool, Message)>) {
        let mut line = row![text(name).size(12).font(SANS).width(Fill)].spacing(5).align_y(Alignment::Center);
        for (word, on, does) in all {
            line = line.push(small(word, on, VIOLET(), Message::MenuDo(vec![does])));
        }
        self.0.push(container(line).padding([4, 10]).into());
    }
}

impl App {
    /// The menu that's open, over everything; a press anywhere else closes it.
    pub fn menu_view<'a>(&'a self, menu: &'a Menu) -> Element<'a, Message> {
        let mut rows = Rows::default();
        if self.fill_menu(&mut rows, &menu.of).is_none() {
            return Space::new().into();
        }
        // With some to spare, for what's named over the colours.
        let tall = rows.0.len() as f32 * ITEM_H + 30.0;
        let card = container(column(rows.0).width(Fill)).padding(6).width(MENU_W).style(|_: &Theme| {
            // No shadow: the software renderer repaints it over the menu's own words.
            container::Style {
                background: Some(iced::Background::Color(ink(iced::color!(0x141822)))),
                border: iced::Border { color: ink(iced::color!(0x343a4c)), width: 1.0, radius: 8.0.into() },
                ..Default::default()
            }
        });
        // Kept inside the window, whatever its size.
        let (w, h) = self.size;
        let x = menu.at.x.min(w - MENU_W - 6.0).max(4.0);
        let y = menu.at.y.min(h - tall - 6.0).max(4.0);
        // It has the pointer everywhere, or what's under it would go on saying what it's for, over the menu.
        let behind = mouse_area(container(Space::new()).width(Fill).height(Fill))
            .interaction(iced::mouse::Interaction::Idle)
            .on_press(Message::CloseMenu)
            .on_right_press(Message::CloseMenu);
        iced::widget::stack![behind, pin(iced::widget::opaque(card)).x(x).y(y)].into()
    }

    /// `None` if what it's about is gone.
    fn fill_menu<'a>(&'a self, rows: &mut Rows<'a>, of: &'a MenuOf) -> Option<()> {
        match of {
            MenuOf::Clip(id, at) => self.clip_menu(rows, *id, *at)?,
            MenuOf::ClipInto(id, at) => self.clip_into_menu(rows, *id, *at)?,
            MenuOf::Hit(key, start) => self.hit_menu(rows, *key, *start)?,
            MenuOf::Notes(None) => self.notes_menu(rows),
            MenuOf::Notes(Some(tool)) => self.tool_menu(rows, *tool),
            MenuOf::Drum(track, key) => self.drum_menu(rows, *track, *key),
            MenuOf::Square(track, row) => self.square_menu(rows, *track, *row),
            MenuOf::Scene(row) => self.scene_menu(rows, *row),
            MenuOf::Lane(id, beat) => self.lane_menu(rows, self.set.track(*id)?, *beat),
            MenuOf::Time(beat) => match self.set.markers.iter().position(|m| (m.beat - *beat).abs() < 1e-6) {
                Some(part) => self.part_menu(rows, part),
                None => self.bar_menu(rows, *beat),
            },
            MenuOf::Knob(id, target, name, default) => self.knob_menu(rows, *id, target, name, *default),
            MenuOf::Track(id) => self.track_menu(rows, self.set.track(*id)?),
        }
        Some(())
    }

    /// `at`: the beat that was pointed at.
    fn clip_menu(&self, rows: &mut Rows, id: u64, at: Option<f64>) -> Option<()> {
        let (_, clip) = self.set.clip(id)?;
        rows.keyed("Open", "Double-click", [Message::OpenClip(id)]);
        if self.can_loop(id) {
            let words = if self.clip_loops().is_some() { "Stop looping" } else { "Loop while I work" };
            rows.keyed(words, "Shift+Space", [Message::OpenClip(id), Message::LoopClip]);
        }
        rows.rule();
        rows.keyed("Duplicate", "Cmd+D", [Message::Duplicate]);
        let words = if clip.looped.is_some() { "Stop repeating it" } else { "Repeat it" };
        rows.keyed(words, "Shift+L", [Message::ClipLoop]);
        if let Some((_, part)) = edit::to_fill(&self.set, id) {
            let part: String = part.chars().take(14).collect();
            rows.item(&format!("Repeat to the end of {part}"), [Message::FillPart(id)]);
        }
        self.cuts(rows, clip, at);
        rows.keyed(if clip.mute { "Unmute" } else { "Mute" }, "Shift+M", [Message::ClipMute]);
        rows.keyed("Copy", "Cmd+C", [Message::Copy]);
        rows.keyed("Cut", "Cmd+X", [Message::Cut]);
        rows.rule();
        if clip.audio.is_some() {
            rows.item("Find sounds like it", [Message::Alike(AlikeDo::To(Of::Clip(id)))]);
        }
        rows.page("Turn it into\u{2026}", MenuOf::ClipInto(id, at));
        rows.colors(clip.color, Message::ClipColor);
        rows.danger("Delete", "Delete", [Message::DeleteSelected]);
        Some(())
    }

    /// The places a clip can be split.
    fn cuts(&self, rows: &mut Rows, clip: &Clip, at: Option<f64>) {
        let (start, end) = (clip.start, clip.start + clip.length);
        let inside = |b: f64| b > start + 1e-6 && b < end - 1e-6;
        if let Some(beat) = at.map(|b| self.set.near(b)).filter(|b| inside(*b)) {
            rows.item("Split here", [Message::SplitAt(beat)]);
        }
        // It's of use only where the playhead's over it, unless there's no other way.
        if at.is_none() || inside(self.playhead) {
            rows.keyed("Split at the playhead", "Cmd+E", [Message::Split]);
        }
        if let Some(beat) = at {
            let (bar, from, long) = time::bar_of(&self.set, beat);
            if start < from - 1e-6 || end > from + long + 1e-6 {
                rows.item(&format!("Leave bar {} empty", bar + 1), [Message::EmptyBar(beat)]);
            }
        }
    }

    fn clip_into_menu(&self, rows: &mut Rows, id: u64, at: Option<f64>) -> Option<()> {
        let (_, clip) = self.set.clip(id)?;
        rows.page("\u{2190} Turn it into", MenuOf::Clip(id, at));
        rows.rule();
        if clip.audio.is_some() {
            rows.item("Drums, from its beat", [Message::HearNotes(id, What::Beat)]);
            rows.item("Notes, from its tune", [Message::HearNotes(id, What::Tune)]);
            rows.item("Notes, from its chords", [Message::HearNotes(id, What::Chords)]);
            if self.early.has(Early::Parts) {
                rows.item("Its parts: drums, bass, voice, rest", [Message::SplitParts(id)]);
            }
            rows.item("A sound to play on the keys", [Message::KeysFromClip(id)]);
            rows.item("A feel, for other clips to play with", [Message::TakeFeel(Some(id))]);
            rows.item("One plain recording, edits and all", [Message::ToAudio(id)]);
        } else {
            rows.item("Audio", [Message::ToAudio(id)]);
        }
        rows.item("A square in the clip grid", [Message::ClipToGrid(id)]);
        Some(())
    }

    fn hit_menu(&self, rows: &mut Rows, key: u8, start: f64) -> Option<()> {
        let (_, clip) = self.open_clip()?;
        let hit = clip.notes.iter().find(|n| n.key == key && (n.start - start).abs() < 1e-6)?;
        rows.note("This hit");
        rows.choice("Louder", hit.velocity > 0.95, Message::GridAccent(key, start));
        rows.choice("A quick double", hit.flam, Message::GridFlam(key, start));
        rows.rule();
        let now = (hit.chance * 4.0).round() as u8;
        for (quarters, name) in [(4, "Plays every time"), (3, "3 times in 4"), (2, "Half the time"), (1, "1 time in 4")]
        {
            rows.choice(name, now == quarters, Message::HitPlays(key, start, quarters));
        }
        rows.rule();
        let gone = Message::GridPaint { key, from: start, to: start, step: self.grid, on: false };
        rows.danger("Take it out", "", [gone]);
        Some(())
    }

    fn notes_menu(&self, rows: &mut Rows) {
        let squares = self.on_drum_grid();
        rows.note(match self.edited().len() {
            _ if !self.notes.is_empty() => "The notes you've chosen".to_string(),
            0 | 1 => "All the notes".to_string(),
            clips => format!("All the notes, in {clips} clips"),
        });
        if !self.notes.is_empty() && !squares {
            rows.keyed("Duplicate", "Cmd+D", [Message::Duplicate]);
            rows.danger("Delete", "Delete", [Message::DeleteSelected]);
            if self.chord_in_hand().is_some() {
                rows.page("Change this chord\u{2026}", MenuOf::Notes(Some(Tool::Swap)));
            }
            rows.rule();
        }
        for tool in [Tool::Timing, Tool::Feel, Tool::Rhythm, Tool::Pitch, Tool::Chords, Tool::Ideas] {
            if !(squares && matches!(tool, Tool::Pitch | Tool::Chords)) {
                rows.page(&format!("{}\u{2026}", tool.name()), MenuOf::Notes(Some(tool)));
            }
        }
        rows.rule();
        if !squares {
            rows.item("Step them in from a keyboard", [Message::StepInput]);
        }
        rows.item("Write them as code (Wish)", [Message::ClipWish]);
    }

    fn tool_menu(&self, rows: &mut Rows, tool: Tool) {
        rows.page(&format!("\u{2190} {}", tool.name()), MenuOf::Notes(None));
        rows.rule();
        match tool {
            Tool::Timing => {
                rows.item("Onto the grid", [Message::Quantize]);
                rows.item("A little looser", [Message::Humanize]);
                rows.item("Join them up", [Message::Legato]);
            }
            Tool::Feel => self.feels(rows),
            Tool::Rhythm => {
                rows.item("Strum the chords", [Message::Strum]);
                rows.item("Play chords note by note", [Message::Arpeggio]);
                rows.item("Repeat them as eighths", [Message::Chop(0.5)]);
                rows.item("Repeat them as sixteenths", [Message::Chop(0.25)]);
                rows.item("Lead into each with a quick one", [Message::Ornament]);
            }
            Tool::Pitch => {
                rows.item("Up an octave", [Message::Transpose(12)]);
                rows.item("Down an octave", [Message::Transpose(-12)]);
                rows.item("Up a semitone", [Message::Transpose(1)]);
                rows.item("Down a semitone", [Message::Transpose(-1)]);
                rows.item("Into the scale", [Message::FitScale]);
            }
            Tool::Chords => {
                for (name, _) in super::roll::CHORDS {
                    rows.item(name, [Message::Chord(name.to_string())]);
                }
            }
            Tool::Swap => self.other_chords(rows),
            Tool::Ideas => {
                if self.on_drum_grid() {
                    rows.item("A beat", [Message::Idea(Idea::Beat)]);
                } else {
                    rows.item("A tune", [Message::Idea(Idea::Tune)]);
                    rows.item("A bass line", [Message::Idea(Idea::Bass)]);
                    rows.item("Some chords", [Message::Idea(Idea::Chords)]);
                }
                rows.note("It takes the place of what's in the clip. Ask again for another.");
            }
        }
    }

    fn feels(&self, rows: &mut Rows) {
        let now = self.open_clip().and_then(|(_, c)| c.groove.as_ref());
        rows.choice("As the song has it", now.is_none(), Message::Feel(None));
        for g in crate::groove::built_in().iter().chain(&self.set.grooves) {
            rows.choice(&g.name, now == Some(&g.name), Message::Feel(Some(g.name.clone())));
        }
        rows.rule();
        rows.item("Keep this clip's own, for others", [Message::TakeFeel(None)]);
    }

    /// The chords that suit the key, to put in place of the one in hand.
    fn other_chords(&self, rows: &mut Rows) {
        let Some((_, now)) = self.chord_in_hand() else {
            rows.note("Click a note of a chord first.");
            return;
        };
        let (root, scale) = self.chord_key();
        for (r, minor) in crate::chords::that_fit(root, scale) {
            let name = super::chord_name(r, minor);
            rows.choice(&name, now.as_ref() == Some(&name), Message::SwapChord(r, minor));
        }
        let (key, scale) = (super::roll::NAMES[root as usize], super::roll::SCALES[scale].0.to_lowercase());
        rows.note(format!("These go with {key} {scale}. Try a few: you hear each."));
    }

    /// Which kit one drum of a kit comes from.
    fn drum_menu(&self, rows: &mut Rows, track: u64, key: u8) {
        rows.note(format!("{} from", crate::drums::name(key).unwrap_or("Drum")));
        let now = self.drum_from(track, key);
        for kit in crate::drums::kits() {
            let choose = Message::DrumFrom(track, key, kit.map(Into::into));
            rows.choice(kit.unwrap_or("The plain kit"), now == Some(kit), choose);
        }
        rows.rule();
        let has_other = self.drum_layer(track, key).is_some() && now.is_none();
        let words = if has_other { "Show the sound it has" } else { "Any other sound\u{2026}" };
        rows.item(words, [Message::SelectTrack(track), Message::PadSound(key)]);
        rows.item("Find sounds like it", [Message::Alike(AlikeDo::To(Of::Drum(track, key)))]);
    }

    fn square_menu(&self, rows: &mut Rows, track: u64, row: usize) {
        let (t, scene) = (self.set.track(track), self.set.scenes.get(row));
        let slot = t.zip(scene).and_then(|(t, s)| t.slots.iter().find(|x| x.scene == s.id));
        let choose = Message::GridChoose(track, row);
        if let Some(clip) = slot.map(|s| &s.clip) {
            rows.item("Start it", [Message::GridPress(clip.id), Message::GridRelease]);
            rows.item("Put it on the timeline", [Message::GridToSong(clip.id)]);
            rows.keyed("Duplicate", "Cmd+D", [choose.clone(), Message::Duplicate]);
            rows.keyed("Copy", "Cmd+C", [choose.clone(), Message::Copy]);
            rows.keyed("Cut", "Cmd+X", [choose.clone(), Message::Cut]);
            let words = if clip.looped.is_some() { "Play it once" } else { "Repeat" };
            rows.keyed(words, "Shift+L", [choose.clone(), Message::ClipLoop]);
            rows.colors(clip.color, Message::ClipColor);
            rows.danger("Delete", "Delete", [choose, Message::DeleteSelected]);
            return;
        }
        if t.is_none_or(|t| t.kind != Kind::Audio) {
            rows.keyed("Add a clip", "Click", [Message::GridAdd(track, row)]);
        }
        rows.item("Record here", [Message::GridTake(track, row)]);
        if self.has_copied() {
            rows.keyed("Paste", "Cmd+V", [choose, Message::Paste]);
        }
    }

    fn scene_menu(&self, rows: &mut Rows, row: usize) {
        rows.item("Start them all", [Message::GridScene(row)]);
        rows.keyed("Rename", "Double-click", [Message::SceneRename(self.set.scenes.get(row).map(|s| s.id))]);
        rows.danger("Delete the row", "", [Message::SceneDelete(row)]);
    }

    /// An empty stretch of a track.
    fn lane_menu(&self, rows: &mut Rows, track: &Track, beat: f64) {
        let id = track.id;
        self.wishs(rows, track);
        if track.kind == Kind::Instrument {
            let (_, start, _) = time::bar_of(&self.set, beat);
            rows.keyed("Add a clip here", "Double-click", [Message::CreateClip { track: id, start }]);
        }
        let go = Message::Seek(beat.floor());
        if self.has_copied() {
            rows.keyed("Paste here", "Cmd+V", [go.clone(), Message::SelectTrack(id), Message::Paste]);
        }
        rows.keyed("Bring in a sound file\u{2026}", "Cmd+I", [go, Message::ImportAudio]);
        rows.item("Name a part from here", [Message::AddMarker(time::nearest_bar(&self.set, beat))]);
        rows.item("Track options\u{2026}", [Message::TrackMenu(id)]);
    }

    /// What there is to do about a script's loops on a track.
    fn wishs(&self, rows: &mut Rows, track: &Track) {
        if track.by_hand {
            rows.item("Give it back to Wish", [Message::GiveBack(track.id)]);
        } else if self.is_wishs(track) {
            rows.keyed("Open what Wish plays", "Double-click", [Message::OpenLoops(track.id)]);
        }
    }

    /// A part's flag on the ruler: what's done to the part, not to the bar it begins with.
    fn part_menu(&self, rows: &mut Rows, part: usize) {
        let marker = &self.set.markers[part];
        let name = &marker.name;
        let (_, start, _) = time::bar_of(&self.set, marker.beat);
        let whole = edit::part_bars(&self.set, part).is_some();
        rows.keyed(&format!("Rename {name}"), "Double-click", [Message::AddMarker(marker.beat)]);
        if whole {
            rows.item(&format!("Play {name} twice"), [Message::PartTwice(part)]);
        }
        if part > 0 && edit::can_go_later(&self.set, part - 1) {
            rows.item(&format!("Move {name} earlier"), [Message::PartLater(part - 1, part)]);
        }
        if edit::can_go_later(&self.set, part) {
            rows.item(&format!("Move {name} later"), [Message::PartLater(part, part)]);
        }
        room_and_speed(rows, start);
        if whole {
            rows.danger(&format!("Take out {name}"), "", [Message::PartOut(part)]);
        }
        rows.danger("Only take off its name", "", [Message::RemoveMarker(part)]);
    }

    /// Anywhere else on the ruler.
    fn bar_menu(&self, rows: &mut Rows, beat: f64) {
        let (bar, start, _) = time::bar_of(&self.set, beat);
        let bar = bar + 1;
        let marked = self.marked_bars(beat);
        if self.a_loop() {
            rows.item("Make it a song", [Message::MakeSong]);
        }
        if let Some((first, last)) = marked {
            let twice = Message::RepeatBars(time::bar_start(&self.set, first), last - first + 1);
            rows.item(&format!("Play bars {} to {} twice", first + 1, last + 1), [twice]);
        }
        rows.item(&format!("Play bar {bar} twice"), [Message::RepeatBars(start, 1)]);
        room_and_speed(rows, start);
        let nearest = time::nearest_bar(&self.set, beat);
        rows.keyed("Name a part from here", "Double-click", [Message::AddMarker(nearest)]);
        rows.danger(&format!("Take out bar {bar}"), "", [Message::RemoveBars(start, 1)]);
        if let Some((first, last)) = marked {
            let out = Message::RemoveBars(time::bar_start(&self.set, first), last - first + 1);
            rows.danger(&format!("Take out bars {} to {}", first + 1, last + 1), "", [out]);
        }
    }

    /// The first and last of the bars marked on the ruler, if there are several and this is in one.
    fn marked_bars(&self, beat: f64) -> Option<(u32, u32)> {
        let (from, to) = (self.set.loop_start, self.set.loop_end);
        let first = time::bar_of(&self.set, from).0;
        let last = time::bar_of(&self.set, (to - 1e-6).max(from)).0;
        (self.set.looping && beat >= from && beat < to && last > first).then_some((first, last))
    }

    fn knob_menu(&self, rows: &mut Rows, id: u64, target: &Target, name: &str, default: f32) {
        rows.note(name);
        rows.item("Draw its changes over the song", [Message::Automate(id, target.clone())]);
        if !matches!(target, Target::Knob { .. }) {
            rows.item("Make it move by itself", [Message::ModRoute(id, target.clone())]);
            let knobs = self.set.track(id).into_iter().flat_map(|t| &t.mods).filter(|m| m.turned().is_some());
            for knob in knobs.take(4).filter(|m| m.routes.iter().all(|r| r.target != *target)) {
                let turn = Message::KnobRoute(id, Some(knob.id), target.clone());
                rows.item(&format!("Turn it with {}", knob.name), [turn]);
            }
            rows.item("Turn it and others with one knob", [Message::KnobRoute(id, None, target.clone())]);
        }
        let reset = match target {
            Target::Instrument { id: param } => Message::InstParam(id, param.clone(), default),
            Target::Device { device, param } => Message::DeviceParam(*device, *param, default),
            Target::Knob { knob } => Message::ModSet(id, *knob, 7, default),
            _ => return,
        };
        rows.keyed("Reset", "Double-click", [reset, Message::Released]);
    }

    fn track_menu<'a>(&'a self, rows: &mut Rows<'a>, track: &'a Track) {
        let id = track.id;
        let plays_notes = track.kind == Kind::Instrument;
        self.wishs(rows, track);
        rows.item("Sound & effects", [Message::SelectTrack(id), Message::SetTab(Tab::Devices)]);
        if plays_notes {
            let (_, start, _) = time::bar_of(&self.set, self.playhead.max(0.0));
            rows.item("Add a clip", [Message::CreateClip { track: id, start }]);
        }
        let lanes = super::arrange::lane_targets(&self.set, track).into_iter().map(|(name, _)| name).collect();
        rows.list("Draw changes to", lanes, None, move |lane| Message::ShowLane(id, lane));
        if plays_notes {
            self.keyboards(rows, track);
        }
        if track.kind == Kind::Group {
            let words = if track.together { "Edit its tracks one by one" } else { "Edit its tracks as one" };
            rows.item(words, [Message::Together(id)]);
        }
        if track.kind == Kind::Master {
            return;
        }
        rows.keyed("Rename", "F2", [Message::Rename(Some(id))]);
        if let Some((bar, _)) = self.next_entrance(id) {
            rows.item(&format!("Keep it silent until bar {bar}"), [Message::ComeInLater(id)]);
        }
        if let Some((bar, _)) = self.next_exit(id) {
            rows.item(&format!("Silence it from bar {bar}"), [Message::EndEarlier(id)]);
        }
        rows.keyed("Duplicate the track", "Shift+Cmd+D", [Message::DuplicateTrack(id)]);
        if plays_notes {
            rows.item("Freeze to audio (spares the CPU)", [Message::Freeze(id)]);
        }
        // The way they're laid out here.
        let (before, after) = if self.view == View::Arrange { ("Up", "Down") } else { ("Left", "Right") };
        let steps = [(before, false, Message::MoveTrack(id, -1)), (after, false, Message::MoveTrack(id, 1))];
        rows.buttons("Move it", steps);
        // It's for playing live: where it's to be seen, or where it's been used.
        if self.view != View::Arrange || track.side != 0 {
            let side = |name, to: i8| (name, track.side == to, Message::Side(id, to));
            rows.buttons("Crossfader", [side("Left", -1), side("Off", 0), side("Right", 1)]);
        }
        rows.colors(Some(track.color % 6), move |c| Message::TrackColor(id, c));
        rows.danger("Delete the track", "", [Message::RemoveTrack(id)]);
    }

    /// Which keyboard plays a track, if there's any choice.
    fn keyboards<'a>(&'a self, rows: &mut Rows<'a>, track: &Track) {
        const ANY: &str = "Any keyboard, when it's chosen";
        let id = track.id;
        let mut boards: Vec<String> = self.wires.ports.iter().filter(|p| !p.contains("Through")).cloned().collect();
        if self.air_is_on() {
            boards.push(crate::bluetooth::AIR.into());
        }
        if boards.len() < 2 && track.keyboard.is_none() {
            return;
        }
        let now = track.keyboard.clone().unwrap_or(ANY.into());
        boards.insert(0, ANY.into());
        if !boards.contains(&now) {
            boards.push(now.clone());
        }
        rows.list("Played by", boards, Some(now), move |n| Message::Keyboard(id, (n != ANY).then_some(n)));
    }
}

/// What can be done at any bar, whether a part begins there or not.
fn room_and_speed(rows: &mut Rows, start: f64) {
    rows.item("Put an empty bar before it", [Message::InsertBars(start, 1)]);
    rows.item("Put four before it", [Message::InsertBars(start, 4)]);
    rows.item("Change the speed here", [Message::Seek(start), Message::AddTempo, Message::SetTab(Tab::Song)]);
}
