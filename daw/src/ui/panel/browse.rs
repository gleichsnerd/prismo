// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Browse: sounds, tunes, files, scripts and projects, to hear and to use.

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
    pub(super) fn on_shelf(&self, key: &str) -> bool {
        self.browse_shelf != "Starred" || self.shows_star(key)
    }

    /// What can be heard of what's listed, from the top.
    pub fn can_hear(&self) -> Vec<Hear> {
        let on = |s: &str| ["All", "Starred"].contains(&self.browse_shelf.as_str()) || self.browse_shelf == s;
        let sounds = self.browse_sounds().filter(|_| on("Instruments")).map(|c| Hear::Sound(c.clone()));
        let files = self.browse_files().filter(|_| on("Samples")).map(|p| Hear::File(p.clone()));
        let tunes = self.browse_patterns().filter(|_| on("Beats & tunes")).map(|(i, _)| Hear::Pattern(i));
        sounds.chain(tunes).chain(files).collect()
    }

    /// Everything to bring in: instruments and patches, plugins, sounds, scripts, sets.
    pub(super) fn browse_tab(&self) -> Element<'_, Message> {
        let q = self.browse_query.to_lowercase();
        let hit = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let shelf = self.browse_shelf.as_str();
        let starred = shelf == "Starred";
        let on = |s: &str| shelf == "All" || shelf == s || starred && !["Scripts", "Projects"].contains(&s);
        let mut shelves = row![].spacing(4);
        // There once something is.
        if starred || !self.shelf.stars.is_empty() {
            shelves = shelves.push(small("Starred", starred, AMBER(), Message::BrowseShelf("Starred".into())));
        }
        for s in ["All", "Instruments", "Beats & tunes", "Plugins", "Samples", "Scripts", "Projects"] {
            shelves = shelves.push(small(s, shelf == s, VIOLET(), Message::BrowseShelf(s.into())));
        }
        let head = row![
            text_input("Search", &self.browse_query)
                .id("browse")
                .on_input(Message::BrowseQuery)
                .size(12)
                .padding([4, 8])
                .width(240)
                .style(field),
            shelves,
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let mut head = column![head].spacing(6);
        if shelf == "Instruments" {
            let mut kinds = row![].spacing(4);
            for g in ["All", "Mine", "Real"].iter().chain(crate::sounds::GROUPS.iter()) {
                kinds = kinds.push(small(*g, self.browse_group == *g, AMBER(), Message::BrowseGroup(g.to_string())));
            }
            if !self.wires.gear.is_empty() {
                let on = self.browse_group == "My gear";
                kinds = kinds.push(small("My gear", on, AMBER(), Message::BrowseGroup("My gear".into())));
            }
            head = head.push(kinds);
        }
        if shelf == "Beats & tunes" {
            head = head.push(note(if crate::patterns::Harmony::of(&self.set, 0.0).is_some() {
                "Bass lines, chords and melodies follow the chords your song has. Any of them goes with any beat."
            } else {
                "The bass lines, chords and melodies all fit together, over any beat."
            }));
        }
        if starred {
            let tags = self.shelf.all_tags();
            if !tags.is_empty() {
                let mut r = row![small("All", self.star_tag.is_none(), AMBER(), Message::StarTag(None))].spacing(4);
                for t in tags {
                    r = r.push(small(
                        t.clone(),
                        self.star_tag.as_ref() == Some(&t),
                        AMBER(),
                        Message::StarTag(Some(t)),
                    ));
                }
                head = head.push(r.wrap());
            }
        }
        if shelf == "Samples" {
            let folder = |d: &std::path::Path| d.file_name().unwrap_or(d.as_os_str()).to_string_lossy().into_owned();
            let mut r = row![].spacing(4).align_y(Alignment::Center);
            if !self.shelf.folders.is_empty() {
                r = r.push(small("All folders", self.sample_folder.is_none(), MINT(), Message::SampleFolder(None)));
            }
            for d in &self.shelf.folders {
                let on = self.sample_folder.as_ref() == Some(d);
                r = r.push(small(folder(d), on, MINT(), Message::SampleFolder(Some(d.clone()))));
            }
            r = r.push(small("Add a folder…", false, MINT(), Message::AddFolder));
            if let Some(d) = &self.sample_folder {
                r = r.push(small(format!("Take {} off", folder(d)), false, ROSE(), Message::DropFolder(d.clone())));
            }
            head = head.push(r.wrap());
            if let Some(g) = &self.library {
                use std::sync::atomic::Ordering::Relaxed;
                let (done, of) = (g.done.load(Relaxed), g.of.load(Relaxed).max(1));
                head = head.push(
                    row![
                        text(format!("Making sounds: {done} of {of}")).size(12).font(SANS).color(MINT()).width(190),
                        iced::widget::progress_bar(0.0..=of as f32, done as f32).length(220).girth(4),
                        small("Stop", false, ROSE(), Message::StopLibrary),
                        text("You can go on working.").size(11).font(SANS).color(DIM()),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            } else if self.library_wants > 0 {
                head = head.push(
                    row![
                        small(format!("Make {} sounds", self.library_wants), true, MINT(), Message::MakeLibrary),
                        text("Drums, basses, chords and loops of Prismo's own, free to use in anything. It takes a few minutes, once.")
                            .size(11)
                            .font(SANS)
                            .color(DIM()),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
            if !self.samples.is_empty() {
                let mut r = row![small("Every kind", self.sample_kind.is_none(), AMBER(), Message::SampleKind(None))];
                for (k, (name, _)) in crate::shelf::KINDS.iter().enumerate() {
                    let k = Some(k as u8);
                    r = r.push(small(*name, self.sample_kind == k, AMBER(), Message::SampleKind(k)));
                }
                head = head.push(r.spacing(4));
            }
        }
        // A star, and on their own shelf the words to find it by.
        let star = |key: String| -> Element<'static, Message> {
            let on = self.shelf.starred(&key);
            let b = small(if on { "Starred" } else { "Star" }, on, AMBER(), Message::Star(key.clone()));
            if !starred {
                return b;
            }
            let tags = self.shelf.stars.get(&key).cloned().unwrap_or_default();
            let words = text_input("Tags: dark, for drops", &tags)
                .on_input(move |t| Message::StarTags(key.clone(), t))
                .size(11)
                .padding([4, 6])
                .width(160)
                .style(field);
            row![b, words].spacing(4).align_y(Alignment::Center).into()
        };
        let item =
            |name: String, kind: &'static str, hold: Option<Hear>, actions: iced::widget::Row<'static, Message>| {
                // Gear and plugins can only be heard by playing them.
                let hear = hold.clone().filter(|h| match h {
                    Hear::Plugin { .. } => false,
                    Hear::Sound(s) => !s.starts_with(crate::model::GEAR),
                    _ => true,
                });
                let actions = actions.push(hear.as_ref().map(|h| star(h.key())));
                // The one last heard stands out, with its shape beside it.
                let last = self.heard.as_ref().filter(|h| Some(&h.what) == hear.as_ref());
                let play: Element<'_, Message> = match hear {
                    Some(h) => {
                        let on = self.hearing(&h);
                        small(if on { "Stop" } else { "Hear" }, on, AMBER(), Message::Hear(Some(h)))
                    }
                    None => Space::new().into(),
                };
                let color = if last.is_some() { AMBER() } else { TEXT() };
                let said = text(name).size(12).font(SANS).color(color).width(230);
                // It can be dragged onto the song, or clicked to hear it.
                let said: Element<'_, Message> = match hold {
                    Some(h) => iced::widget::mouse_area(said)
                        .on_press(Message::PickUp(h.clone()))
                        .on_release(Message::PutDown(h))
                        .interaction(iced::mouse::Interaction::Grab)
                        .into(),
                    None => said.into(),
                };
                row![
                    text(kind).size(11).font(SANS).color(DIM()).width(80),
                    container(play).width(44),
                    said,
                    actions.spacing(4),
                ]
                .push(last.and_then(|h| h.audio.clone()).map(|audio| {
                    iced::widget::canvas(widgets::Wave { audio, at: self.heard_so_far(), color: AMBER() })
                        .width(220)
                        .height(20)
                }))
                .spacing(8)
                .height(22)
                .align_y(Alignment::Center)
            };
        // The track it'd go on, by name.
        let here = self.track.and_then(|id| self.set.track(id));
        let here_plays = here.filter(|t| t.kind == Kind::Instrument).map(|t| t.name.clone());
        let here = here.map(|t| t.name.clone());
        let mut list = column![].spacing(3);
        let mut n = 0;
        if on("Instruments") {
            if shelf == "Instruments" && self.browse_group == "Mine" && self.browse_sounds().next().is_none() {
                list = list.push(note(
                    "The sounds you make go here. Turn a sound's knobs under Sound & effects and press Save this sound, \
                     or right-click a recording and choose Play it on the keys.",
                ));
            }
            // By a producer's name for it too.
            for c in self.browse_sounds() {
                let (kind, name) = kind_of(c);
                list = list.push(item(
                    name.to_string(),
                    kind,
                    Some(Hear::Sound(c.clone())),
                    row![small("New track", false, MINT(), Message::UseInstrument(c.clone(), true))]
                        .push(here_plays.as_ref().map(|t| {
                            small(format!("Use on {t}"), false, VIOLET(), Message::UseInstrument(c.clone(), false))
                        }))
                        .push(
                            (kind == "Mine")
                                .then(|| small("Delete", false, ROSE(), Message::ForgetSound(name.to_string()))),
                        ),
                ));
                n += 1;
            }
        }
        if on("Beats & tunes") {
            for (i, p) in self.browse_patterns() {
                let to = self.pattern_home(p.part).and_then(|t| self.set.track(t)).map(|t| t.name.clone());
                let to = match to {
                    Some(t) => format!("Add to {t}"),
                    None => match p.part {
                        crate::patterns::Part::Drums => "Add a drum track".into(),
                        crate::patterns::Part::Bass => "Add a bass track".into(),
                        crate::patterns::Part::Chords => "Add a chord track".into(),
                        crate::patterns::Part::Melody => "Add a melody track".into(),
                    },
                };
                list = list.push(item(
                    p.name.to_string(),
                    match p.part {
                        crate::patterns::Part::Drums => "Beat",
                        crate::patterns::Part::Bass => "Bass line",
                        crate::patterns::Part::Chords => "Chords",
                        crate::patterns::Part::Melody => "Melody",
                    },
                    Some(Hear::Pattern(i)),
                    row![small(to, false, MINT(), Message::UsePattern(i))],
                ));
                n += 1;
            }
        }
        if on("Plugins") {
            for (i, p) in self.found.iter().enumerate().filter(|(_, p)| {
                let key = plugin_key(p);
                (hit(&p.name) || hit(&p.vendor) || self.shelf.tagged(&key, &crate::shelf::asked(&q)))
                    && self.on_shelf(&key)
            }) {
                let mut r = row![];
                if p.instrument {
                    r = r.push(small("New track", false, MINT(), Message::AddPlugin(i, true)));
                }
                if let Some(t) = if p.instrument { &here_plays } else { &here } {
                    let to = if p.instrument { format!("Use on {t}") } else { format!("Add to {t}") };
                    r = r.push(small(to, false, VIOLET(), Message::AddPlugin(i, false)));
                }
                r = r.push(star(plugin_key(p)));
                list = list.push(item(
                    format!("{} · {}", p.name, p.vendor),
                    "Plugin",
                    Some(Hear::Plugin { at: i, name: p.name.clone(), plays: p.instrument }),
                    r,
                ));
                n += 1;
            }
            if self.found.is_empty() && shelf == "Plugins" {
                list = list
                    .push(note(if self.looked {
                        "None were found. Prismo looks where CLAP, VST3 and Audio Unit plugins are usually installed."
                    } else {
                        "Use the CLAP, VST3 and Audio Unit instruments and effects you've installed. Finding them can take a moment."
                    }))
                    .push(small(
                        if self.looked { "Look again" } else { "Look for plugins" },
                        false,
                        VIOLET(),
                        Message::ScanPlugins,
                    ));
            }
        }
        if on("Samples") {
            for p in self.browse_files() {
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                list = list.push(item(
                    name,
                    "Sound",
                    Some(Hear::File(p.clone())),
                    row![
                        small("Add", false, MINT(), Message::AddSample(p.clone())),
                        small("Play on the keys", false, VIOLET(), Message::KeysFromFile(p.clone())),
                    ],
                ));
                n += 1;
            }
            // Never cut short without a word.
            if self.picked_of > self.picked.len() {
                list = list.push(
                    text(format!(
                        "The first {} of {} sounds. Search to see fewer: kick 909, say",
                        self.picked.len(),
                        self.picked_of
                    ))
                    .size(11)
                    .font(SANS)
                    .color(DIM()),
                );
            }
            if shelf == "Samples" {
                list = list.push(
                    row![
                        small("Choose a file…", false, MINT(), Message::ImportAudio),
                        small("Look again", false, VIOLET(), Message::BrowseScan),
                        text("Shown here: your own folders, Music, Samples, and beside the project. Or drop a file or a folder on the window.")
                            .size(11)
                            .font(SANS)
                            .color(DIM()),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }
        }
        if on("Scripts") {
            for (name, src) in SCRIPTS.iter().filter(|(n, _)| hit(n)) {
                list = list.push(item(
                    name.to_string(),
                    "Wish",
                    None,
                    row![small("Open in Wish", false, VIOLET(), Message::UseScript(src.to_string()))],
                ));
                n += 1;
            }
        }
        if on("Projects") {
            for p in recent().into_iter().filter(|p| hit(&p.to_string_lossy())) {
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                list =
                    list.push(item(name, "Project", None, row![small("Open", false, VIOLET(), Message::OpenPath(p))]));
                n += 1;
            }
        }
        // It may be something to do that was looked for, not a sound.
        let could = if n == 0 && !q.is_empty() { palette::instead(self, &q) } else { vec![] };
        if !could.is_empty() {
            list = list.push(note("That's not a sound, but Prismo can do this:"));
            for (name, m) in could {
                list = list.push(small(name, false, MINT(), m));
            }
            list = list.push(small("Clear the search", false, DIM(), Message::BrowseQuery(String::new())));
        } else if n == 0 && !q.is_empty() {
            list =
                list.push(note("Nothing's called that. Try a plainer word: bass, soft, guitar or drums, say.")).push(
                    row![
                        small("Clear the search", false, MINT(), Message::BrowseQuery(String::new())),
                        (shelf != "All").then(|| small(
                            "Look everywhere",
                            false,
                            VIOLET(),
                            Message::BrowseShelf("All".into())
                        )),
                    ]
                    .spacing(6),
                );
        }
        container(column![head, scrollable(list.width(Fill)).id("browse-list").height(Fill)].spacing(10))
            .padding(12)
            .into()
    }
}
