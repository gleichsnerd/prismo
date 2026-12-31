// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The windows: what's in each, how big it is, and what they listen for.

use iced::widget::column;

use super::*;

/// The theme last chosen (paper or dark), read at start.
pub fn load_look() {
    if let Ok(s) = std::fs::read_to_string(data_dir().join("look")) {
        style::set_paper(s.trim() == "paper");
    }
}

/// Whether the tour has been seen.
pub fn toured() -> bool {
    data_dir().join("toured").exists()
}

/// What a new set's script starts as.
/// A card over the page, which dims behind it; a press outside the card closes it.
pub(super) fn over<'a>(
    page: Element<'a, Message>,
    name: &str,
    card: Element<'a, Message>,
    top: f32,
) -> Element<'a, Message> {
    let shade = container(iced::widget::Space::new()).width(Fill).height(Fill).style(|_: &Theme| container::Style {
        background: Some(iced::Background::Color(iced::Color { a: 0.55, ..iced::Color::BLACK })),
        ..Default::default()
    });
    stack![
        page,
        opaque(iced::widget::mouse_area(shade).on_press(Message::Dismiss)),
        container(say::dialog(name, opaque(card))).width(Fill).height(Fill).padding([top, 0.0]).center_x(Fill),
    ]
    .into()
}

pub(super) fn shortcut(event: keyboard::Event) -> Option<Message> {
    if let Some(p) = piano::press(&event) {
        return Some(Message::Piano(p));
    }
    let (keys, held) = keys::pressed(event)?;
    keys::find(&keys).filter(|s| s.repeats || !held)?;
    Some(Message::KeyAsked(keys))
}

impl App {
    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned());
        // Looked at after every change.
        crate::opened::UNSAVED.store(self.dirty, std::sync::atomic::Ordering::Relaxed);
        format!("{}{} · Prismo", if self.dirty { "• " } else { "" }, name.unwrap_or_else(|| self.set.name.clone()))
    }

    /// A plugin's window: its own if it floats, else one of ours it lives in.
    pub(super) fn open_plugin_window(&mut self, owner: u64) -> Task<Message> {
        let Some(p) = self.plugins.get(&owner) else {
            self.status = "That plugin isn't loaded".into();
            return Task::none();
        };
        if let Some(id) = self.windows.iter().find(|(_, o)| **o == owner).map(|(id, _)| *id) {
            return iced::window::gain_focus(id);
        }
        match p.gui() {
            None => {
                self.status = format!("{} has no window of its own: its controls are here", p.info.name);
                Task::none()
            }
            Some((_, true)) => {
                if let Err(e) = p.open_gui(None) {
                    self.status = format!("{}: {e}", p.info.name);
                }
                Task::none()
            }
            Some((_, false)) => {
                let (_, open) = iced::window::open(iced::window::Settings {
                    size: iced::Size::new(640.0, 480.0),
                    resizable: false,
                    ..Default::default()
                });
                open.map(move |id| Message::PluginWindowOpened(owner, id))
            }
        }
    }

    /// The question, when there's something to lose.
    pub(super) fn close_view(&self) -> Element<'_, Message> {
        use iced::widget::{row, text};
        use style::{DIM, MINT, ROSE, SANS, TEXT, VIOLET};
        let b = |w: &'static str, on, c, m| arrange::small(w, on, c, Message::Close(m));
        let (ask, lose, save) = match self.leaving {
            Some(_) => (format!("Save {} first?", self.set.name), "Go on without saving", "Save and go on"),
            None => (format!("Save {} before closing?", self.set.name), "Close without saving", "Save and close"),
        };
        container(
            column![
                text(ask).size(18).font(SANS).color(TEXT()),
                text("What you've changed since the last save would be lost.").size(12).font(SANS).color(DIM()),
                row![
                    b(lose, false, ROSE(), Close::Lose),
                    iced::widget::Space::new().width(Fill),
                    b("Cancel", false, VIOLET(), Close::Stay),
                    b(save, true, MINT(), Close::Save),
                ]
                .spacing(8),
            ]
            .spacing(14),
        )
        .padding(20)
        .width(460)
        .style(panel::before)
        .into()
    }

    /// A backup that's later than the project: Prismo or the computer stopped before it was saved.
    pub(super) fn newer_view(&self) -> Option<Element<'_, Message>> {
        use iced::widget::{row, text};
        use style::{AMBER, DIM, MINT, SANS, VIOLET};
        self.newer.as_ref()?;
        let line = row![
            text("There's a later version of this song").size(13).font(SANS).color(AMBER()),
            text("Prismo closed last time before it was saved").size(12).font(SANS).color(DIM()),
            iced::widget::Space::new().width(Fill),
            arrange::small("Open the later one", true, MINT(), Message::Newer(true)),
            arrange::small("Keep this one", false, VIOLET(), Message::Newer(false)),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        Some(container(line).padding([6, 12]).width(Fill).style(style::panel).into())
    }

    /// Whether this is for the clips that are chosen on the timeline, and they can't be seen from here:
    /// whoever presses Delete in the mixer has something else in mind.
    pub(super) fn out_of_sight(&self, m: &Message) -> bool {
        use Message::*;
        let for_clips =
            matches!(m, DeleteSelected | Cut | Duplicate | ClipMute | ClipLoop | Split | Join | MoveClips { .. });
        // One that's open is there to be seen below.
        let below = self.panel && self.tab == Tab::Editor && self.open.is_some_and(|o| self.selected.contains(&o));
        for_clips && self.view != View::Arrange && !self.selected.is_empty() && !below && !self.on_notes()
    }

    /// Does what some keys are for, if that makes sense with what's on screen.
    pub(super) fn key(&mut self, keys: &str) -> Task<Message> {
        if let Some(t) = self.go_round(keys) {
            return t;
        }
        let Some(s) = keys::find(keys) else { return Task::none() };
        if self.palette.is_some() && keys == "Tab" {
            return self.show_picked();
        }
        if let Some((q, i)) = self.palette.clone() {
            let last = palette::matches(self, &q).len().min(palette::SHOWN).saturating_sub(1);
            self.palette = match keys {
                "Up" => Some((q, i.saturating_sub(1))),
                "Down" => Some((q, (i + 1).min(last))),
                "Escape" | "Cmd+K" => None,
                _ => Some((q, i)),
            };
            return Task::none();
        }
        // The tour's pages
        if let Some(p) = self.help.filter(|p| *p < help::TOUR.len() && self.closing.is_none()) {
            let to = match keys {
                "Left" => p.saturating_sub(1),
                "Right" => (p + 1).min(help::TOUR.len() - 1),
                _ => p,
            };
            if to != p {
                return self.update(Message::Help(Some(to)));
            }
        }
        // Something's in front: only what closes it, or replaces it, gets through.
        let front = self.in_front() || self.home;
        let through = ["Escape", "?", "F1", "F11", "Cmd+K", "Cmd+N", "Cmd+O", "Cmd+Q"];
        if self.closing.is_some() && keys != "Escape" {
            return Task::none();
        }
        if front && !through.contains(&keys) {
            return Task::none();
        }
        // The same key puts the sheet away.
        if keys == "?" && self.help == Some(help::SHEET) {
            self.help = None;
            return Task::none();
        }
        if keys != "Escape" {
            self.menu = None;
        }
        // The Studio's own pages come first there.
        if self.view == View::Studio
            && let Ok(n) = keys.parse::<usize>()
        {
            self.studio_nth(n.saturating_sub(1));
            return Task::none();
        }
        let m = match s.act {
            keys::Act::Do(m) => m(),
            keys::Act::Fit(m) => match m(self) {
                Some(m) => m,
                None => {
                    // Enter and Shift+Tab aren't about tracks.
                    if self.track.is_none() && !matches!(keys, "Enter" | "Shift+Tab") {
                        self.status = if self.set.tracks.is_empty() {
                            "There are no tracks yet. Add one first".into()
                        } else {
                            "No track is chosen. Click one, or press Down".into()
                        };
                    }
                    return Task::none();
                }
            },
        };
        let (seeks, picks) = (matches!(m, Message::Seek(_)), matches!(m, Message::SelectTrack(_)));
        let hears = matches!(m, Message::Hear(Some(_)));
        let m = match m {
            Message::Seek(b) => Message::Seek(self.looped_from(b)),
            m => m,
        };
        let task = self.update(m);
        if seeks {
            // Keep the playhead in sight.
            let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
            if self.playhead < self.scroll || self.playhead > self.scroll + wide * 0.95 {
                self.scroll = (self.playhead - wide * 0.25).max(0.0);
            }
        }
        if hears {
            return Task::batch([task, self.show_heard()]);
        }
        if picks && self.view == View::Arrange {
            return Task::batch([task, self.show_track()]);
        }
        task
    }

    /// The word about missing sounds, till they're found or it's put away.
    /// How far a recording's been taken apart.
    pub(super) fn apart_view(&self) -> Option<Element<'_, Message>> {
        let done = self.apart.as_ref()?.load(std::sync::atomic::Ordering::Relaxed).min(1000);
        let line = iced::widget::row![
            iced::widget::text(format!("Taking it apart: {}%", done / 10)).size(13).font(style::SANS).width(170),
            iced::widget::progress_bar(0.0..=1000.0, done as f32).length(260).girth(4),
            arrange::small("Stop", false, style::ROSE(), Message::PartsStop),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        Some(container(line).padding([6, 12]).width(Fill).style(style::panel).into())
    }

    /// What didn't come over from another DAW, until it's been read.
    pub(super) fn came_view(&self) -> Option<Element<'_, Message>> {
        use iced::widget::text;
        let line = iced::widget::row![
            text(self.came.as_deref()?).size(13).font(style::SANS).color(style::AMBER()),
            iced::widget::Space::new().width(Fill),
            arrange::small("Got it", false, style::VIOLET(), Message::CameRead),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        Some(container(line).padding([6, 12]).width(Fill).style(style::panel).into())
    }

    /// How big things in a window are drawn: as asked, but never so big that the page doesn't fit.
    pub fn scale_window(&self, id: Option<iced::window::Id>) -> f32 {
        if id != self.main {
            return 1.0;
        }
        self.big.min(self.window.0 / 1100.0).min(self.window.1 / 700.0).max(1.0)
    }

    pub(super) fn fit_size(&mut self) {
        let by = self.scale_window(self.main);
        self.size = (self.window.0 / by, self.window.1 / by);
    }

    /// How big everything was last asked to be.
    pub fn load_size(&mut self) {
        let said = std::fs::read_to_string(data_dir().join("size")).ok().and_then(|s| s.trim().parse::<f32>().ok());
        self.big = said.filter(|x| (1.0..=2.0).contains(x)).unwrap_or(1.0);
        self.fit_size();
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let keys = match &self.splash {
            Some(s) if !s.is_leaving() => keyboard::listen()
                .filter_map(|e| matches!(e, keyboard::Event::KeyPressed { .. }).then_some(Message::SplashSkip)),
            _ => keyboard::listen().filter_map(shortcut),
        };
        let keys = match self.splash {
            Some(_) => Subscription::batch([keys, iced::window::frames().map(Message::SplashNext)]),
            None => keys,
        };
        let closes = Subscription::batch([
            iced::window::close_events().map(Message::WindowClosed),
            iced::event::listen_with(|e, _, _| match e {
                iced::Event::Window(iced::window::Event::FileDropped(p)) => Some(Message::FileDropped(p)),
                // Always, and it's looked at here whether it lets go of anything: a click that's over at once
                // has the button up before what it picked up is known about.
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                    Some(Message::ButtonUp)
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                    Some(Message::ButtonDown)
                }
                // A key let go of somewhere else is never heard about.
                iced::Event::Window(iced::window::Event::Unfocused) => Some(Message::PianoOff),
                iced::Event::Window(iced::window::Event::Focused) => Some(Message::Front(true)),
                iced::Event::Window(iced::window::Event::Rescaled(s)) => Some(Message::Scale(s)),
                // Only remembered: it's no reason to draw everything again.
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: p }) => {
                    let bits = (p.x.to_bits() as u64) << 32 | p.y.to_bits() as u64;
                    POINTER.store(bits, std::sync::atomic::Ordering::Relaxed);
                    None
                }
                _ => None,
            }),
            Subscription::run(crate::opened::asked).map(|a| match a {
                crate::opened::Asked::Open(p) => Message::OpenPath(p),
                crate::opened::Asked::Quit => Message::Close(Close::Ask),
            }),
            iced::window::close_requests()
                .with(self.main)
                .filter_map(|(main, id)| (Some(id) == main).then_some(Message::Close(Close::Ask))),
            Subscription::run(crate::reader::heard).map(Message::Reader),
            iced::window::resize_events()
                .map(|(id, s)| (id, s))
                .with(self.main)
                .filter_map(|(main, (id, _))| (Some(id) == main).then_some(Message::Resizing(id))),
        ]);
        let making = if self.library.is_some() || self.apart.is_some() || self.listening.is_some() {
            iced::time::every(Duration::from_millis(250)).map(|_| Message::LibraryLook)
        } else {
            Subscription::none()
        };
        // What's in the window is looked over only while there's someone it's for.
        let looking = if self.going_round() {
            iced::time::every(Duration::from_millis(150)).map(|_| Message::Look)
        } else {
            Subscription::none()
        };
        // Often enough for a film while it plays, and now and then to find the playhead moved.
        let film = if self.set.film.is_some() {
            let often = if self.playing { 16 } else { 80 };
            iced::time::every(Duration::from_millis(often)).map(|_| Message::FilmLook)
        } else {
            Subscription::none()
        };
        // Whether there's sound or not.
        let backup = iced::time::every(Duration::from_secs(4)).map(|_| Message::BackUp);
        // What Find lit up stays lit where it is, though the page moves.
        let lit = if self.ways.is_looking() {
            iced::time::every(Duration::from_millis(60)).map(|_| Message::SpotLook)
        } else {
            Subscription::none()
        };
        let closes = Subscription::batch([closes, making, looking, film, backup, lit]);
        if self.player.is_some()
            || !self.plugins.is_empty()
            || !self.fonts_coming.is_empty()
            || self.air.radio.is_some()
            || self.letting.door.is_some()
        {
            Subscription::batch([keys, closes, iced::time::every(Duration::from_millis(30)).map(|_| Message::Tick)])
        } else {
            Subscription::batch([keys, closes])
        }
    }

    /// What a window shows: the set in the main one; a plugin's own window draws the rest.
    pub fn view_window(&self, id: iced::window::Id) -> Element<'_, Message> {
        if Some(id) == self.main || self.main.is_none() {
            return self.under_splash(self.view());
        }
        if Some(id) == self.screen.window {
            return self.film_picture();
        }
        container(iced::widget::Space::new()).width(Fill).height(Fill).into()
    }

    pub fn title_window(&self, id: iced::window::Id) -> String {
        if Some(id) == self.screen.window {
            return format!("{}: the film", self.set.name);
        }
        match self.windows.get(&id).and_then(|o| self.plugins.get(o)) {
            Some(p) => format!("{} · Prismo", p.info.name),
            None => self.title(),
        }
    }

    pub fn theme(&self) -> Theme {
        style::theme()
    }

    /// Whether what's said has been there for long enough to be read, and may not be so any more.
    pub(super) fn is_old_news(&self, shown: Duration) -> bool {
        let long = match () {
            // What's going on is so till it's done.
            _ if self.status.is_empty() || self.status.ends_with('…') || self.recording || self.record_soon => {
                return false;
            }
            // Going round without a mouse, how to is said for as long as it takes.
            _ if self.going_round() => return false,
            _ if self.just_made() => 60,
            _ if footer::bad_news(&self.status) => 20,
            _ => 8,
        };
        shown > Duration::from_secs(long)
    }

    /// Whether there's a song to go back to from the start page.
    pub(crate) fn under_way(&self) -> bool {
        self.dirty || self.path.is_some() || self.history.can_undo()
    }

    pub fn view(&self) -> Element<'_, Message> {
        say::whole(self.pages())
    }

    pub(super) fn pages(&self) -> Element<'_, Message> {
        self.ringed(self.whole_page())
    }

    pub(super) fn whole_page(&self) -> Element<'_, Message> {
        if self.closing.is_some() {
            return over(self.page_behind(), "Save before closing?", self.close_view(), 140.0);
        }
        self.page_behind()
    }

    pub(super) fn page_behind(&self) -> Element<'_, Message> {
        if self.home && self.help.is_none() {
            return match &self.palette {
                Some(_) => over(self.home_view(), "Find a command", self.palette_view(), 90.0),
                None => self.home_view(),
            };
        }
        let main = match self.view {
            View::Arrange => self.arrange_view(),
            // None of these has anything to show till there's a track.
            View::Mixer | View::Stage | View::Clips if self.set.tracks.is_empty() => {
                container(self.first_track()).center(Fill).into()
            }
            View::Clips => self.clips_view(),
            View::Studio => self.studio_view(),
            View::Mixer => self.mixer_view(),
            View::Stage => self.stage_view(),
            View::Score => self.score_view(),
        };
        let mut page = column![self.top_bar()];
        if let Some(s) = self.steps_view() {
            page = page.push(s);
        }
        page = page
            .push(self.apart_view())
            .push(self.came_view())
            .push(self.lost_view())
            .push(self.newer_view())
            .push(main)
            .push(self.piano_view());
        if self.panel {
            page = page.push(self.panel_view());
        }
        let page: Element<_> = page.push(self.footer()).into();
        if let Some(p) = self.help {
            return over(page, "Help", self.help_view(p), 70.0);
        }
        if let Some(m) = &self.menu {
            return stack![page, say::dialog("Menu", self.menu_view(m))].into();
        }
        if self.export.is_some() {
            return over(page, "Export", self.export_view(), 90.0);
        }
        if let Some(other) = &self.bringing {
            return over(page, "Tracks from another song", self.bring_view(other), 70.0);
        }
        match &self.palette {
            Some(_) => {
                let name = self.offer.as_ref().map_or("Find a command", |o| &o.0);
                over(page, name, self.palette_view(), 90.0)
            }
            None => page,
        }
    }
}
