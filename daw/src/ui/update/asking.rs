// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Menus, Find, the tour and the first steps, and what a keyboard or a screen reader asks for.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn asking_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Noop => {}
            Message::OpenMenu(m) => self.open_menu(m),
            Message::MenuPage(of) => self.turn_menu_page(of),
            Message::HitMenu(at) => self.open_hit_menu(at),
            Message::NoteMenu(at) => self.open_note_menu(at),
            Message::NotesMenu => self.menu = Some(menus::Menu { at: pointer(), of: menus::MenuOf::Notes(None) }),
            Message::KnobStill => {
                self.status = "To turn a knob, hold it and drag up or down. Double-click puts it back".into()
            }
            Message::KnobMenu(track, target, name, def) => {
                self.menu = Some(menus::Menu { at: pointer(), of: menus::MenuOf::Knob(track, target, name, def) })
            }
            Message::TrackMenu(id) => self.open_track_menu(id),
            Message::MenuDo(what) => return self.run_from_menu(what),
            Message::CloseMenu => self.menu = None,
            Message::Dismiss => return self.dismiss(),
            Message::SplashSkip => {
                if let Some(s) = &mut self.splash {
                    s.skip();
                }
            }
            Message::FirstSteps(on) => self.start_first_steps(on),
            Message::ShowMe => return self.show_me(),
            Message::NextStep(n) => return self.next_step(n),
            Message::Help(p) => self.open_help(p),
            Message::Lesson(i) => return self.open_lesson(i),
            Message::DrumMenu(key) => self.open_drum_menu(key),
            Message::OpenPalette => return self.open_palette(),
            Message::KeyAsked(k) => return self.press_unless_typing(k),
            Message::Key(k) => return self.key(&k),
            Message::Seen(nodes) => self.seen(nodes),
            Message::Look => return self.look(),
            Message::RoundTo(by) => return self.round_to(by),
            Message::Answered(name, a, v) => return self.answered(name, a, v),
            Message::Reader(h) => return self.heard_from_reader(h),
            Message::Front(is) => crate::reader::front(is),
            Message::ReaderReady => return self.show_window_when_ready(),
            Message::PaletteQuery(q) => self.palette = Some((q, 0)),
            Message::PaletteRun(i) => return self.run_from_palette(i),
            Message::ClosePalette => self.palette = None,
            Message::PaletteWhere => return self.show_picked(),
            Message::GoTo(p) => return self.go_to(p),
            Message::GoBack => return self.go_back(),
            Message::Spotted(found) => return self.spotted(found),
            Message::SpotLook => return self.follow_spot(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn open_menu(&mut self, mut m: menus::Menu) {
        // Out of the lanes' coordinates, into the window's.
        if !matches!(m.of, menus::MenuOf::Time(_)) {
            m.at.y -= self.lanes_y;
        }
        match m.of {
            menus::MenuOf::ClipInto(..) => {}
            menus::MenuOf::Clip(c, _) => {
                if !self.selected.contains(&c) {
                    self.selected = vec![c];
                }
                self.track = self.set.clip(c).map(|(t, _)| t.id).or(self.track);
            }
            menus::MenuOf::Square(t, r) => {
                m.at = pointer();
                self.grid_choose(t, r);
            }
            menus::MenuOf::Scene(_) => m.at = pointer(),
            menus::MenuOf::Time(_) | menus::MenuOf::Notes(_) | menus::MenuOf::Hit(..) | menus::MenuOf::Drum(..) => {}
            menus::MenuOf::Track(t) if self.view == View::Clips => {
                m.at = pointer();
                self.track = Some(t);
            }
            menus::MenuOf::Track(t) | menus::MenuOf::Lane(t, _) | menus::MenuOf::Knob(t, ..) => self.track = Some(t),
        }
        // The clip's commands are for clips, not for notes picked in the editor.
        self.notes.clear();
        self.menu = Some(m);
    }

    fn turn_menu_page(&mut self, of: menus::MenuOf) {
        if let Some(m) = &mut self.menu {
            m.of = of;
        }
    }

    fn open_hit_menu(&mut self, at: Option<(u8, f64)>) {
        self.notes.clear();
        let of = at.map_or(menus::MenuOf::Notes(None), |(key, start)| menus::MenuOf::Hit(key, start));
        self.menu = Some(menus::Menu { at: pointer(), of });
    }

    fn open_note_menu(&mut self, at: Option<usize>) {
        match at {
            Some(i) if !self.notes.contains(&i) => self.notes = vec![i],
            None => self.notes.clear(),
            _ => {}
        }
        self.on_notes = true;
        self.menu = Some(menus::Menu { at: pointer(), of: menus::MenuOf::Notes(None) });
    }

    fn open_track_menu(&mut self, id: u64) {
        self.track = Some(id);
        if self.view != View::Arrange {
            self.menu = Some(menus::Menu { at: pointer(), of: menus::MenuOf::Track(id) });
            return;
        }
        let top = 46.0 + timeline::RULER + if self.steps.is_some() { guide::STRIP_H } else { 0.0 };
        let y = self.rows().iter().find(|r| r.track == id && r.lane.is_none()).map(|r| r.y).unwrap_or(0.0);
        self.menu = Some(menus::Menu {
            at: iced::Point::new(arrange::HEADER - 8.0, top + y - self.lanes_y + 34.0),
            of: menus::MenuOf::Track(id),
        });
    }

    fn run_from_menu(&mut self, what: Vec<Message>) -> Task<Message> {
        let was = self.menu.take();
        // One chord after another's tried, so they stay to pick from.
        let stays = matches!(what[..], [Message::SwapChord(..)] | [Message::DrumFrom(..)]);
        let tasks = what.into_iter().map(|m| self.update(m)).collect::<Vec<_>>();
        if stays {
            self.menu = was;
        }
        Task::batch(tasks)
    }

    fn dismiss(&mut self) -> Task<Message> {
        if self.renaming.is_some() {
            return self.update(Message::Rename(None));
        }
        if self.keeping.take().is_some()
            || self.keeping_fx.take().is_some()
            || self.menu.take().is_some()
            || self.palette.take().is_some()
            || self.export.take().is_some()
            || self.bringing.take().is_some()
            || self.closing.take().is_some()
        {
            self.leaving = None;
        } else if self.help.take().is_some() {
        } else if self.home {
            self.home = false;
        } else if self.heard_so_far().is_some() {
            return self.update(Message::Hear(None));
        } else if !self.notes.is_empty() {
            self.notes.clear();
        } else {
            self.selected.clear();
        }

        Task::none()
    }

    fn start_first_steps(&mut self, on: bool) {
        self.steps = on.then(|| guide::Steps::new(&self.set));
        if on {
            self.help = None;
            self.home = false;
            let _ = self.update(Message::SetView(View::Arrange));
        }
    }

    fn open_help(&mut self, p: Option<usize>) {
        self.help = p;
        if let Some(v) = p.and_then(|i| help::TOUR.get(i)).and_then(|t| t.2) {
            let _ = self.update(Message::SetView(v));
        }
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("toured"), "");
    }

    fn open_lesson(&mut self, i: usize) -> Task<Message> {
        if let Some((_, _, code)) = help::LESSONS.get(i) {
            let src = format!("{}\n{}", self.set.script.trim_end(), code);
            self.help = None;
            let _ = self.update(Message::UseScript(src));
            self.panel = true;
            return self.update(Message::ScriptRun);
        }

        Task::none()
    }

    fn open_drum_menu(&mut self, key: u8) {
        let kit = |t: &&crate::model::Track| matches!(t.instrument, Instrument::Kit { .. }) && t.hears.is_none();
        let open = self.open_clip().map(|(t, _)| t).filter(kit);
        let here = open.or_else(|| self.track.and_then(|t| self.set.track(t)).filter(kit));
        let Some(t) = here.or_else(|| self.set.tracks.iter().find(|t| kit(t) && t.kind == Kind::Instrument)) else {
            self.status = "There's no drum kit in this song yet. Add Drums first".into();
            return;
        };
        self.menu = Some(menus::Menu { at: pointer(), of: menus::MenuOf::Drum(t.id, key) });
    }

    fn open_palette(&mut self) -> Task<Message> {
        self.offer = None;
        // From the start page, with no song under way: what's asked for is for a new one, and not for the
        // demo that's there to be seen behind the tour.
        if self.home && !self.under_way() {
            self.swap_song(Set::default(), None);
            self.history = History::default();
            (self.dirty, self.track, self.open) = (false, None, None);
            self.after_history();
        }
        self.palette = Some((String::new(), 0));
        self.menu = None;
        self.help = None;
        // Without this, what's typed next would be taken for shortcuts.
        iced::widget::operation::focus("palette")
    }

    fn press_unless_typing(&mut self, k: String) -> Task<Message> {
        // The command finder's own box is always being typed in, and wants its arrows.
        if self.palette.is_some() || self.round_key(&k) {
            return self.update(Message::Key(k));
        }
        // With Cmd it's never typing; without, a box may be waiting for just that key.
        if k.contains("Cmd+") || k == "Escape" {
            return self.update(Message::Key(k));
        }
        use iced::advanced::widget::{operate, operation::focusable::count};
        operate(count()).map(move |c| match c.focused {
            Some(_) => Message::Noop,
            None => Message::Key(k.clone()),
        })
    }

    fn show_window_when_ready(&mut self) -> Task<Message> {
        // A window that waited to be seen until this was done.
        if cfg!(windows)
            && let Some(id) = self.main
        {
            return iced::window::set_mode(id, iced::window::Mode::Windowed);
        }

        Task::none()
    }

    /// Where the line that's come to in Find is, and not what it does.
    pub(in crate::ui) fn show_picked(&mut self) -> Task<Message> {
        let Some((q, i)) = self.palette.clone() else { return Task::none() };
        // What's offered to choose from is nowhere else.
        if self.offer.is_some() {
            return Task::none();
        }
        let Some((name, _, m)) = palette::matches(self, &q).into_iter().nth(i) else { return Task::none() };
        self.palette = None;
        self.home = false;
        self.show_where(name, m)
    }

    fn run_from_palette(&mut self, i: usize) -> Task<Message> {
        let q = self.palette.take().map(|p| p.0).unwrap_or_default();
        let list = palette::matches(self, &q);
        match list.into_iter().nth(i) {
            Some((_, _, m)) => {
                // What's about how things look can be done where you are. What's for notes finds some, where it's
                // plain whose: nobody would guess to open them first.
                let for_notes = matches!(
                    m,
                    Message::Quantize
                        | Message::Humanize
                        | Message::Legato
                        | Message::FitScale
                        | Message::Transpose(_)
                        | Message::HowHard
                        | Message::StepInput
                );
                if for_notes && !self.has_notes() && !self.home {
                    self.open_some_notes();
                }
                self.home &= matches!(m, Message::Size(_) | Message::Paper(_) | Message::FullScreen);
                return self.update(m);
            }
            // Nothing to do: what was typed stays, to be changed.
            None => self.palette = Some((q, 0)),
        }

        Task::none()
    }
}
