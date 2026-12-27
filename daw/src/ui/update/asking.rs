// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Menus, Find, the tour and the first steps, and what a keyboard or a screen reader asks for.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn asking_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Noop => {}
            Message::OpenMenu(mut m) => {
                // out of the lanes' coordinates, into the window's
                if !matches!(m.of, guide::MenuOf::Time(_)) {
                    m.at.y -= self.lanes_y;
                }
                match m.of {
                    guide::MenuOf::ClipInto(..) => {}
                    guide::MenuOf::Clip(c, _) => {
                        if !self.selected.contains(&c) {
                            self.selected = vec![c];
                        }
                        self.track = self.set.clip(c).map(|(t, _)| t.id).or(self.track);
                    }
                    guide::MenuOf::Square(t, r) => {
                        m.at = pointer();
                        self.grid_choose(t, r);
                    }
                    guide::MenuOf::Scene(_) => m.at = pointer(),
                    guide::MenuOf::Time(_)
                    | guide::MenuOf::Notes(_)
                    | guide::MenuOf::Hit(..)
                    | guide::MenuOf::Drum(..) => {}
                    guide::MenuOf::Track(t) if self.view == View::Clips => {
                        m.at = pointer();
                        self.track = Some(t);
                    }
                    guide::MenuOf::Track(t) | guide::MenuOf::Lane(t, _) | guide::MenuOf::Knob(t, ..) => {
                        self.track = Some(t)
                    }
                }
                // the clip's commands are for clips, not for notes picked in the editor
                self.notes.clear();
                self.menu = Some(m);
            }
            Message::MenuPage(of) => {
                if let Some(m) = &mut self.menu {
                    m.of = of;
                }
            }
            Message::HitMenu(at) => {
                self.notes.clear();
                let of = at.map_or(guide::MenuOf::Notes(None), |(key, start)| guide::MenuOf::Hit(key, start));
                self.menu = Some(guide::Menu { at: pointer(), of });
            }
            Message::NoteMenu(at) => {
                match at {
                    Some(i) if !self.notes.contains(&i) => self.notes = vec![i],
                    None => self.notes.clear(),
                    _ => {}
                }
                self.on_notes = true;
                self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Notes(None) });
            }
            Message::NotesMenu => {
                self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Notes(None) });
            }
            Message::KnobStill => {
                self.status = "To turn a knob, hold it and drag up or down. Double-click puts it back".into();
            }
            Message::KnobMenu(track, target, name, def) => {
                self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Knob(track, target, name, def) });
            }
            Message::TrackMenu(id) => {
                self.track = Some(id);
                if self.view != View::Arrange {
                    self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Track(id) });
                    return Task::none();
                }
                let top = 46.0 + timeline::RULER + if self.steps.is_some() { guide::STRIP_H } else { 0.0 };
                let y = self.rows().iter().find(|r| r.track == id && r.lane.is_none()).map(|r| r.y).unwrap_or(0.0);
                self.menu = Some(guide::Menu {
                    at: iced::Point::new(arrange::HEADER - 8.0, top + y - self.lanes_y + 34.0),
                    of: guide::MenuOf::Track(id),
                });
            }
            Message::MenuDo(what) => {
                let was = self.menu.take();
                // (one chord after another's tried, so they stay to pick from)
                let stays = matches!(what[..], [Message::SwapChord(..)] | [Message::DrumFrom(..)]);
                let tasks = what.into_iter().map(|m| self.update(m)).collect::<Vec<_>>();
                if stays {
                    self.menu = was;
                }
                return Task::batch(tasks);
            }
            Message::CloseMenu => self.menu = None,
            Message::Dismiss => {
                if self.renaming.is_some() {
                    return self.update(Message::Rename(None));
                }
                if self.keeping.take().is_some()
                    || self.keeping_fx.take().is_some()
                    || self.menu.take().is_some()
                    || self.palette.take().is_some()
                    || self.export.take().is_some()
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
            }
            Message::FirstSteps(on) => {
                self.steps = on.then(|| guide::Steps::new(&self.set));
                if on {
                    self.help = None;
                    self.home = false;
                    let _ = self.update(Message::SetView(View::Arrange));
                }
            }
            Message::ShowMe => return self.show_me(),
            Message::NextStep(n) => return self.next_step(n),
            Message::Help(p) => {
                self.help = p;
                if let Some(v) = p.and_then(|i| help::TOUR.get(i)).and_then(|t| t.2) {
                    let _ = self.update(Message::SetView(v));
                }
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(data_dir().join("toured"), "");
            }
            Message::Lesson(i) => {
                if let Some((_, _, code)) = help::LESSONS.get(i) {
                    let src = format!("{}\n{}", self.set.script.trim_end(), code);
                    self.help = None;
                    let _ = self.update(Message::UseScript(src));
                    self.panel = true;
                    return self.update(Message::ScriptRun);
                }
            }
            Message::DrumMenu(key) => {
                let kit =
                    |t: &&crate::model::Track| matches!(t.instrument, Instrument::Kit { .. }) && t.hears.is_none();
                let open = self.open_clip().map(|(t, _)| t).filter(kit);
                let here = open.or_else(|| self.track.and_then(|t| self.set.track(t)).filter(kit));
                let Some(t) = here.or_else(|| self.set.tracks.iter().find(|t| kit(t) && t.kind == Kind::Instrument))
                else {
                    self.status = "There's no drum kit in this song yet. Add Drums first".into();
                    return Task::none();
                };
                self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Drum(t.id, key) });
            }
            Message::OpenPalette => {
                self.offer = None;
                // (from the start page, with no song under way: what's asked for is for a new one, and not for the
                // demo that's there to be seen behind the tour)
                if self.home && !self.under_way() {
                    self.swap_song(Set::default(), None);
                    self.history = History::default();
                    (self.dirty, self.track, self.open) = (false, None, None);
                    self.after_history();
                }
                self.palette = Some((String::new(), 0));
                self.menu = None;
                self.help = None;
                // without this, what's typed next would be taken for shortcuts
                return iced::widget::operation::focus("palette");
            }
            Message::KeyAsked(k) => {
                // the command finder's own box is always being typed in, and wants its arrows
                if self.palette.is_some() || self.round_key(&k) {
                    return self.update(Message::Key(k));
                }
                // with Cmd it's never typing; without, a box may be waiting for just that key
                if k.contains("Cmd+") || k == "Escape" {
                    return self.update(Message::Key(k));
                }
                use iced::advanced::widget::{operate, operation::focusable::count};
                return operate(count()).map(move |c| match c.focused {
                    Some(_) => Message::Noop,
                    None => Message::Key(k.clone()),
                });
            }
            Message::Key(k) => return self.key(&k),
            Message::Seen(nodes) => self.seen(nodes),
            Message::Look => return self.look(),
            Message::RoundTo(by) => return self.round_to(by),
            Message::Answered(name, a, v) => return self.answered(name, a, v),
            Message::Reader(h) => return self.heard_from_reader(h),
            Message::Front(is) => crate::reader::front(is),
            Message::ReaderReady => {
                // (a window that waited to be seen until this was done)
                if cfg!(windows)
                    && let Some(id) = self.main
                {
                    return iced::window::set_mode(id, iced::window::Mode::Windowed);
                }
            }
            Message::PaletteQuery(q) => self.palette = Some((q, 0)),
            Message::PaletteRun(i) => {
                let q = self.palette.take().map(|p| p.0).unwrap_or_default();
                let list = palette::matches(self, &q);
                match list.into_iter().nth(i) {
                    Some((_, _, m)) => {
                        // (what's about how things look can be done where you are)
                        // (what's for notes finds some, where it's plain whose: nobody'd guess to open them first)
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
                    // nothing to do: what was typed stays, to be changed
                    None => self.palette = Some((q, 0)),
                }
            }
            Message::ClosePalette => self.palette = None,
            other => elsewhere(&other),
        }
        Task::none()
    }
}
