// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Browse: sounds, tunes, files, scripts and projects, to hear and to use.

use super::super::alike::{AlikeDo, Of};
use super::super::drone::DroneDo;
use super::super::fonts::SHELF as FONTS;
use super::super::room::RoomDo;
use super::sound::{kind_of, plugin_key};
use iced::widget::column;

use super::*;

/// What starting looks like: a beat to click in, or a song that's already there.
pub(super) struct Sketch {
    pub(super) beat: bool,
}

impl canvas::Program<Message> for Sketch {
    type State = ();
    fn draw(
        &self,
        _: &(),
        r: &iced::Renderer,
        _: &iced::Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(r, bounds.size());
        let s = bounds.size();
        let mut lit = |x: f32, y: f32, w: f32, h: f32, c: iced::Color| {
            if !paper() {
                for (by, a) in [(7.0, 0.06), (3.5, 0.14)] {
                    let (at, size) = (Point::new(x - by, y - by), Size::new(w + by * 2.0, h + by * 2.0));
                    f.fill(&Path::rounded_rectangle(at, size, by.into()), alpha(c, a));
                }
            }
            f.fill_rectangle(Point::new(x, y), Size::new(w, h), c);
        };
        if self.beat {
            // Kick, snare and hats.
            let rows: [u16; 4] =
                [0b1010_1010_1010_1010, 0b0001_0000_0001_0000, 0b0000_1000_0000_1000, 0b1000_0010_1000_0001];
            let (w, h) = (s.width / 16.0, 28.0);
            for (j, row) in rows.iter().enumerate() {
                for i in 0..16 {
                    let (x, y) = (i as f32 * w, 6.0 + j as f32 * h);
                    if row >> (15 - i) & 1 == 1 {
                        lit(x, y, w - 6.0, h - 12.0, BLUE());
                    }
                }
            }
            for j in 0..4 {
                for i in 0..16 {
                    let at = Point::new(i as f32 * w + 0.5, 6.5 + j as f32 * h);
                    let line = canvas::Stroke::default().with_width(1.0).with_color(alpha(TEXT(), 0.16));
                    f.stroke(&Path::rectangle(at, Size::new(w - 7.0, h - 13.0)), line);
                }
            }
        } else {
            // Four parts, each with its own tune.
            let tunes: [&[(f32, f32, f32)]; 4] = [
                &[(0.0, 0.24, 8.0), (0.25, 0.24, 3.0), (0.5, 0.24, 11.0), (0.75, 0.24, 5.0)],
                &[
                    (0.0, 0.05, 6.0),
                    (0.12, 0.05, 6.0),
                    (0.25, 0.09, 12.0),
                    (0.5, 0.05, 2.0),
                    (0.62, 0.05, 2.0),
                    (0.75, 0.09, 9.0),
                ],
                &[
                    (0.0, 0.02, 4.0),
                    (0.125, 0.02, 11.0),
                    (0.25, 0.02, 4.0),
                    (0.375, 0.02, 11.0),
                    (0.5, 0.02, 4.0),
                    (0.625, 0.02, 11.0),
                    (0.75, 0.02, 4.0),
                    (0.875, 0.02, 11.0),
                ],
                &[(0.5, 0.07, 12.0), (0.58, 0.07, 9.0), (0.66, 0.1, 4.0), (0.78, 0.07, 7.0), (0.87, 0.12, 2.0)],
            ];
            for (j, tune) in tunes.iter().enumerate() {
                for (x, w, y) in *tune {
                    lit(x * s.width + 2.0, 4.0 + j as f32 * 30.0 + y, w * s.width - 4.0, 4.0, track_color(j as u8));
                }
            }
        }
        vec![f.into_geometry()]
    }
}

impl App {
    /// The instruments the search finds, by a producer's name for one too.
    pub(super) fn browse_sounds(&self) -> impl Iterator<Item = &String> {
        let q = self.browse_query.to_lowercase();
        let words = crate::shelf::asked(&q);
        let hit = move |s: &str| crate::shelf::like(s, "", &q);
        let group = if self.browse_shelf == "Instruments" { self.browse_group.as_str() } else { "All" };
        self.choices
            .iter()
            .filter(move |c| group == "All" || kind_of(c).0.eq_ignore_ascii_case(group))
            .filter(move |c| {
                hit(c)
                    || crate::model::SOUNDS.iter().any(|(n, plain)| c.ends_with(plain) && hit(n))
                    || self.shelf.tagged(&Hear::Sound(c.to_string()).key(), &words)
            })
            .filter(|c| self.on_shelf(&Hear::Sound(c.to_string()).key()))
    }

    /// The beats and tunes it finds.
    pub(super) fn browse_patterns(&self) -> impl Iterator<Item = (usize, &'static crate::patterns::Pattern)> {
        let q = self.browse_query.to_lowercase();
        let hit = move |p: &crate::patterns::Pattern| {
            crate::shelf::like(&format!("{} {}", p.name, p.part.name()), "beat tune pattern loop", &q)
        };
        let words = crate::shelf::asked(&self.browse_query);
        let bar = self.bar_here();
        let mut all: Vec<_> = crate::patterns::ALL.iter().enumerate().filter(|x| x.1.suits(bar)).collect();
        all.sort_by_key(|(_, p)| (self.tunes_first.iter().position(|x| *x == p.part), !p.waltz()));
        let all = all.into_iter();
        all.filter(move |(i, p)| hit(p) || self.shelf.tagged(&Hear::Pattern(*i).key(), &words))
            .filter(|(i, _)| self.on_shelf(&Hear::Pattern(*i).key()))
    }

    /// And the sound files.
    pub(super) fn browse_files(&self) -> impl Iterator<Item = &std::path::PathBuf> {
        self.picked.iter().filter_map(|i| self.samples.get(*i)).map(|f| &f.path)
    }

    /// Whether something's to be listed: on the shelf of what's starred, only that is.
    pub(in crate::ui) fn on_shelf(&self, key: &str) -> bool {
        self.browse_shelf != "Starred" || self.shows_star(key)
    }

    /// What can be heard of what's listed, from the top.
    pub fn can_hear(&self) -> Vec<Hear> {
        let on = |s: &str| ["All", "Starred"].contains(&self.browse_shelf.as_str()) || self.browse_shelf == s;
        let sounds = self.browse_sounds().filter(|_| on("Instruments")).map(|c| Hear::Sound(c.clone()));
        let files = self.browse_files().filter(|_| on("Samples")).map(|p| Hear::File(p.clone()));
        let tunes = self.browse_patterns().filter(|_| on("Beats & tunes")).map(|(i, _)| Hear::Pattern(i));
        let fonts = self.browse_fonts().map(|(_, s)| Hear::Sound(s.label.clone()));
        sounds.chain(fonts).chain(tunes).chain(files).collect()
    }

    /// Everything to bring in: instruments and patches, plugins, sounds, scripts, sets.
    pub(super) fn browse_tab(&self) -> Element<'_, Message> {
        let mut found = Found::default();
        if self.shelf_shows("Instruments") {
            self.list_instruments(&mut found);
        }
        if self.shelf_shows(FONTS) {
            self.list_fonts(&mut |line, sound| if sound { found.add(line) } else { found.say(line) });
        }
        if self.shelf_shows("Beats & tunes") {
            self.list_patterns(&mut found);
        }
        if self.shelf_shows("Plugins") {
            self.list_plugins(&mut found);
        }
        if self.shelf_shows("Samples") {
            self.list_samples(&mut found);
        }
        if self.shelf_shows("Scripts") {
            for (name, src) in SCRIPTS.iter().filter(|(name, _)| self.asked_for(name)) {
                let open = small("Open in Wish", false, VIOLET(), Message::UseScript(src.to_string()));
                found.add(self.browse_line(name.to_string(), "Wish", None, row![open]));
            }
        }
        if self.shelf_shows("Projects") {
            for path in recent().into_iter().filter(|p| self.asked_for(&p.to_string_lossy())) {
                let name = stem(&path);
                let some = small("Take tracks…", false, MINT(), Message::BringFrom(path.clone()));
                let open = small("Open", false, VIOLET(), Message::OpenPath(path));
                found.add(self.browse_line(name, "Project", None, row![some, open].spacing(5)));
            }
        }
        let instead = (found.count == 0 && !self.browse_query.is_empty()).then(|| self.nothing_found());
        let list = scrollable(iced::widget::column(found.list).push(instead).spacing(3).width(Fill))
            .id("browse-list")
            .height(Fill);
        container(column![self.browse_head(), list].spacing(10)).padding(12).into()
    }

    /// Whether a shelf's things are listed. Scripts and projects can't be starred.
    fn shelf_shows(&self, shelf: &str) -> bool {
        match self.browse_shelf.as_str() {
            "All" => true,
            "Starred" => !["Scripts", "Projects"].contains(&shelf),
            chosen => chosen == shelf,
        }
    }

    fn asked_for(&self, name: &str) -> bool {
        name.to_lowercase().contains(&self.browse_query.to_lowercase())
    }

    // ---- over the list: the search, the shelves, and what each has to narrow it down

    fn browse_head(&self) -> Element<'_, Message> {
        let shelf = self.browse_shelf.as_str();
        let choose = |name: &'static str, color| small(name, shelf == name, color, Message::BrowseShelf(name.into()));
        // There once something is.
        let starred = (shelf == "Starred" || !self.shelf.stars.is_empty()).then(|| choose("Starred", AMBER()));
        let mut shelves = row![starred].spacing(4);
        for name in ["All", "Instruments", FONTS, "Beats & tunes", "Plugins", "Samples", "Scripts", "Projects"] {
            shelves = shelves.push(choose(name, VIOLET()));
        }
        let search = text_input("Search", &self.browse_query)
            .id("browse")
            .on_input(Message::BrowseQuery)
            .size(12)
            .padding([4, 8])
            .width(240)
            .style(field);
        let head = column![row![search, shelves].spacing(10).align_y(Alignment::Center)].spacing(6);
        match shelf {
            "Instruments" => head.push(self.instrument_kinds()),
            "Beats & tunes" => head.push(dim(if crate::patterns::Harmony::of(&self.set, 0.0).is_some() {
                "Bass lines, chords and melodies follow the chords your song has. Any of them goes with any beat."
            } else {
                "The bass lines, chords and melodies all fit together, over any beat."
            })),
            FONTS => head.push(self.font_files()),
            "Starred" => head.push(self.star_tags()),
            "Samples" => head
                .push(self.alike_line())
                .push(self.sample_folders())
                .push(self.library_line())
                .push((!self.samples.is_empty()).then(|| self.sample_kinds())),
            _ => head,
        }
        .into()
    }

    fn instrument_kinds(&self) -> Element<'_, Message> {
        let gear = (!self.wires.gear.is_empty()).then_some("My gear");
        let kinds = ["All", "Mine", "Real"].into_iter().chain(crate::sounds::GROUPS).chain(gear);
        let choose = |kind: &'static str| {
            small(kind, self.browse_group == kind, AMBER(), Message::BrowseGroup(kind.to_string()))
        };
        row(kinds.map(choose)).spacing(4).wrap().into()
    }

    /// The words things have been starred with.
    fn star_tags(&self) -> Option<Element<'_, Message>> {
        let tags = self.shelf.all_tags();
        if tags.is_empty() {
            return None;
        }
        let mut line = row![small("All", self.star_tag.is_none(), AMBER(), Message::StarTag(None))].spacing(4);
        for tag in tags {
            let on = self.star_tag.as_ref() == Some(&tag);
            line = line.push(small(tag.clone(), on, AMBER(), Message::StarTag(Some(tag))));
        }
        Some(line.wrap().into())
    }

    fn sample_folders(&self) -> Element<'_, Message> {
        let name = |d: &std::path::Path| d.file_name().unwrap_or(d.as_os_str()).to_string_lossy().into_owned();
        let chosen = self.sample_folder.as_ref();
        let mut line = row![].spacing(4).align_y(Alignment::Center);
        if !self.shelf.folders.is_empty() {
            line = line.push(small("All folders", chosen.is_none(), MINT(), Message::SampleFolder(None)));
        }
        for d in &self.shelf.folders {
            line = line.push(small(name(d), chosen == Some(d), MINT(), Message::SampleFolder(Some(d.clone()))));
        }
        line = line.push(small("Add a folder…", false, MINT(), Message::AddFolder));
        if let Some(d) = chosen {
            line = line.push(small(format!("Take {} off", name(d)), false, ROSE(), Message::DropFolder(d.clone())));
        }
        line.wrap().into()
    }

    /// Prismo's own library: being made, or there to be made.
    fn library_line(&self) -> Option<Element<'_, Message>> {
        use std::sync::atomic::Ordering::Relaxed;
        let line = if let Some(making) = &self.library {
            let (done, of) = (making.done.load(Relaxed), making.of.load(Relaxed).max(1));
            row![
                text(format!("Making sounds: {done} of {of}")).size(12).font(SANS).color(MINT()).width(190),
                iced::widget::progress_bar(0.0..=of as f32, done as f32).length(220).girth(4),
                small("Stop", false, ROSE(), Message::StopLibrary),
                dim("You can go on working."),
            ]
        } else if self.library_wants > 0 {
            row![
                small(format!("Make {} sounds", self.library_wants), true, MINT(), Message::MakeLibrary),
                dim("Drums, basses, chords and loops of Prismo's own, free to use in anything. It takes a few \
                     minutes, once."),
            ]
        } else {
            return None;
        };
        Some(line.spacing(8).align_y(Alignment::Center).into())
    }

    fn sample_kinds(&self) -> Element<'_, Message> {
        let every = small("Every kind", self.sample_kind.is_none(), AMBER(), Message::SampleKind(None));
        let mut line = row![every].spacing(4);
        for (i, (name, _)) in crate::shelf::KINDS.iter().enumerate() {
            let kind = Some(i as u8);
            line = line.push(small(*name, self.sample_kind == kind, AMBER(), Message::SampleKind(kind)));
        }
        line.into()
    }

    // ---- the list

    fn list_instruments<'a>(&'a self, found: &mut Found<'a>) {
        let only = |group| self.browse_shelf == "Instruments" && self.browse_group == group;
        if only("Mine") && self.browse_sounds().next().is_none() {
            found.say(dim(
                "The sounds you make go here. Turn a sound's knobs under Sound & effects and press Save this sound, \
                 or right-click a recording and choose Play it on the keys.",
            ));
        }
        // The track it'd go on, by name.
        let here = self.track.and_then(|id| self.set.track(id)).filter(|t| t.kind == Kind::Instrument);
        for sound in self.browse_sounds() {
            let (kind, name) = kind_of(sound);
            let use_here = here.map(|t| {
                small(format!("Use on {}", t.name), false, VIOLET(), Message::UseInstrument(sound.clone(), false))
            });
            let forget =
                (kind == "Mine").then(|| small("Delete", false, ROSE(), Message::ForgetSound(name.to_string())));
            let actions =
                row![small("New track", false, MINT(), Message::UseInstrument(sound.clone(), true)), use_here, forget,];
            found.add(self.browse_line(name.to_string(), kind, Some(Hear::Sound(sound.clone())), actions));
        }
    }

    fn list_patterns<'a>(&'a self, found: &mut Found<'a>) {
        use crate::patterns::Part;
        for (i, pattern) in self.browse_patterns() {
            let (kind, new) = match pattern.part {
                Part::Drums => ("Beat", "Add a drum track"),
                Part::Bass => ("Bass line", "Add a bass track"),
                Part::Chords => ("Chords", "Add a chord track"),
                Part::Melody => ("Melody", "Add a melody track"),
            };
            let home = self.pattern_home(pattern.part).and_then(|t| self.set.track(t));
            let words = home.map_or(new.to_string(), |t| format!("Add to {}", t.name));
            let add = small(words, false, MINT(), Message::UsePattern(i));
            found.add(self.browse_line(pattern.name.to_string(), kind, Some(Hear::Pattern(i)), row![add]));
        }
    }

    fn list_plugins<'a>(&'a self, found: &mut Found<'a>) {
        let asked = crate::shelf::asked(&self.browse_query.to_lowercase());
        let here = self.track.and_then(|id| self.set.track(id));
        for (i, p) in self.found.iter().enumerate() {
            let key = plugin_key(p);
            let wanted = self.asked_for(&p.name) || self.asked_for(&p.vendor) || self.shelf.tagged(&key, &asked);
            if !wanted || !self.on_shelf(&key) {
                continue;
            }
            let new = p.instrument.then(|| small("New track", false, MINT(), Message::AddPlugin(i, true)));
            let to = here.filter(|t| !p.instrument || t.kind == Kind::Instrument).map(|t| {
                let words = if p.instrument { format!("Use on {}", t.name) } else { format!("Add to {}", t.name) };
                small(words, false, VIOLET(), Message::AddPlugin(i, false))
            });
            let hold = Hear::Plugin { at: i, name: p.name.clone(), plays: p.instrument };
            let name = format!("{} · {}", p.name, p.vendor);
            found.add(self.browse_line(name, "Plugin", Some(hold), row![new, to, self.star(key)]));
        }
        if self.found.is_empty() && self.browse_shelf == "Plugins" {
            let (words, look) = if self.looked {
                (
                    "None were found. Prismo looks where CLAP, VST3 and Audio Unit plugins are usually installed.",
                    "Look again",
                )
            } else {
                (
                    "Use the CLAP, VST3 and Audio Unit instruments and effects you've installed. Finding them can take \
                     a moment.",
                    "Look for plugins",
                )
            };
            found.say(dim(words));
            found.say(small(look, false, VIOLET(), Message::ScanPlugins));
        }
    }

    fn list_samples<'a>(&'a self, found: &mut Found<'a>) {
        // Into the drone that's chosen, if it is one.
        let drone = self.track.and_then(|t| self.set.track(t)).filter(|t| t.instrument.given().1 > 0).map(|t| t.id);
        // Or for the synth that is to make a wave of.
        let synth = self.track.and_then(|t| self.set.track(t)).map(|t| &t.instrument);
        let synth = synth.is_some_and(|i| matches!(i, Instrument::Prism { .. }));
        // Or for its Convolution to sound like, if it has one.
        let rooms = self.convolution();
        for (i, path) in self.browse_files().enumerate() {
            let alike = Message::Alike(AlikeDo::To(Of::File(path.clone())));
            let actions = row(self.instead(path))
                .push(small("Add", false, MINT(), Message::AddSample(path.clone())))
                .push(small("Play on the keys", false, VIOLET(), Message::KeysFromFile(path.clone())))
                .push(small("More like it", false, VIOLET(), alike))
                .push(drone.map(|id| {
                    small("Into the drone", false, AMBER(), Message::Drone(id, DroneDo::File(None, path.clone())))
                }))
                .push(synth.then(|| {
                    let wave = Message::StudioWave(super::super::waves::WaveDo::Sample(path.clone()));
                    small("Into the synth", false, AMBER(), wave)
                }))
                .push(
                    rooms.map(|id| small("As the room", false, AMBER(), Message::Room(id, RoomDo::File(path.clone())))),
                );
            found.add(self.browse_line(
                stem(path),
                self.likeness(i).unwrap_or("Sound"),
                Some(Hear::File(path.clone())),
                actions,
            ));
        }
        // Never cut short without a word.
        let (shown, of) = (self.picked.len(), self.picked_of);
        if self.looks_alike() {
            found.say(dim(self.how_many_alike()));
        } else if of > shown {
            found.say(dim(format!("The first {shown} of {of} sounds. Search to see fewer: kick 909, say")));
        }
        if self.browse_shelf == "Samples" {
            let line = row![
                small("Choose a file…", false, MINT(), Message::ImportAudio),
                small("Look again", false, VIOLET(), Message::BrowseScan),
                dim(
                    "Shown here: your own folders, Music, Samples, and beside the project. Or drop a file or a folder \
                     on the window."
                ),
            ];
            found.say(line.spacing(6).align_y(Alignment::Center));
        }
    }

    /// It may be something to do that was looked for, not a sound.
    fn nothing_found(&self) -> Element<'_, Message> {
        let could = palette::instead(self, &self.browse_query.to_lowercase());
        let clear = |color| small("Clear the search", false, color, Message::BrowseQuery(String::new()));
        if could.is_empty() {
            let everywhere = (self.browse_shelf != "All")
                .then(|| small("Look everywhere", false, VIOLET(), Message::BrowseShelf("All".into())));
            return column![
                dim("Nothing's called that. Try a plainer word: bass, soft, guitar or drums, say."),
                row![clear(MINT()), everywhere].spacing(6),
            ]
            .spacing(3)
            .into();
        }
        let mut list = column![dim("That's not a sound, but Prismo can do this:")].spacing(3);
        for (name, does) in could {
            list = list.push(small(name, false, MINT(), does));
        }
        list.push(clear(DIM())).into()
    }

    /// One thing in the list. `hold`: what's heard, or dragged onto the song.
    pub(in crate::ui) fn browse_line<'a>(
        &'a self,
        name: String,
        kind: &'static str,
        hold: Option<Hear>,
        actions: iced::widget::Row<'a, Message>,
    ) -> Element<'a, Message> {
        // Gear and plugins can only be heard by playing them.
        let hear = hold.clone().filter(|h| match h {
            Hear::Plugin { .. } => false,
            Hear::Sound(s) => !s.starts_with(crate::model::GEAR),
            _ => true,
        });
        // The one last heard stands out, with its shape beside it.
        let last = self.heard.as_ref().filter(|h| Some(&h.what) == hear.as_ref());
        let star = hear.as_ref().map(|h| self.star(h.key()));
        let play = hear.map(|h| {
            let on = self.hearing(&h);
            small(if on { "Stop" } else { "Hear" }, on, AMBER(), Message::Hear(Some(h)))
        });
        let color = if last.is_some() { AMBER() } else { TEXT() };
        let name = text(name).size(12).font(SANS).color(color).width(230);
        // It can be dragged onto the song, or clicked to hear it.
        let name: Element<'_, Message> = match hold {
            Some(h) => iced::widget::mouse_area(name)
                .on_press(Message::PickUp(h.clone()))
                .on_release(Message::PutDown(h))
                .interaction(iced::mouse::Interaction::Grab)
                .into(),
            None => name.into(),
        };
        let shape = last.and_then(|h| h.audio.clone()).map(|audio| {
            iced::widget::canvas(widgets::Wave { audio, at: self.heard_so_far(), color: AMBER() }).width(220).height(20)
        });
        let play = container(play.unwrap_or_else(|| Space::new().into())).width(44);
        row![dim(kind).width(80), play, name, actions.push(star).spacing(4), shape]
            .spacing(8)
            .height(22)
            .align_y(Alignment::Center)
            .into()
    }

    /// A star, and on their own shelf the words to find it by.
    fn star(&self, key: String) -> Element<'static, Message> {
        let on = self.shelf.starred(&key);
        let star = small(if on { "Starred" } else { "Star" }, on, AMBER(), Message::Star(key.clone()));
        if self.browse_shelf != "Starred" {
            return star;
        }
        let tags = self.shelf.stars.get(&key).cloned().unwrap_or_default();
        let words = text_input("Tags: dark, for drops", &tags)
            .on_input(move |t| Message::StarTags(key.clone(), t))
            .size(11)
            .padding([4, 6])
            .width(160)
            .style(field);
        row![star, words].spacing(4).align_y(Alignment::Center).into()
    }
}

/// The list as it's put together, and how many things are in it.
#[derive(Default)]
struct Found<'a> {
    list: Vec<Element<'a, Message>>,
    count: usize,
}

impl<'a> Found<'a> {
    fn add(&mut self, line: Element<'a, Message>) {
        self.say(line);
        self.count += 1;
    }

    /// Something that isn't one of them.
    fn say(&mut self, words: impl Into<Element<'a, Message>>) {
        self.list.push(words.into());
    }
}

/// A file's name, without its ending.
fn stem(path: &std::path::Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
