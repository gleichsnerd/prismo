// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The bottom panel. Devices: the selected track's instrument (every parameter, by section, as
//! knobs) and its chain of effects. Editor: the open clip (the piano roll, or the audio clip's
//! gain, fades, warp and pitch). Song: the tempo map, time signatures, markers, swing and the
//! count-in. Setup: the audio device and the MIDI input.

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{Space, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length, Point, Rectangle, Renderer, Size, Theme, mouse};

/// A length, as it's said.
fn bars(n: f64) -> String {
    if n.round() == 1.0 { "1 bar".into() } else { format!("{n:.0} bars") }
}

/// What the strip under the notes can show: one of the clip's, or a control it could move.
#[derive(Clone, PartialEq)]
struct Shown {
    of: Result<roll::Under, crate::model::Target>,
    name: String,
}

impl std::fmt::Display for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

impl App {
    fn strip_name(&self, t: &crate::model::Track, c: &crate::model::Clip, u: roll::Under) -> String {
        match u {
            roll::Under::Carried(i) => {
                c.carries.get(i).map(|x| super::timeline::target_name(&self.set, t.id, &x.target)).unwrap_or_default()
            }
            u => u.to_string(),
        }
    }

    /// Those to pick from, and the one that's shown.
    fn strips_for(&self, t: &crate::model::Track, c: &crate::model::Clip) -> (Vec<Shown>, Shown) {
        let shown = |u| Shown { of: Ok(u), name: self.strip_name(t, c, u) };
        let mut v: Vec<Shown> = roll::Under::all(c, self.mpe).into_iter().map(shown).collect();
        let main = |g: &crate::model::Target| match g {
            crate::model::Target::Instrument { id } => crate::params::main(&t.instrument).iter().any(|p| p.id == *id),
            _ => true,
        };
        let more = super::arrange::lane_targets(&self.set, t);
        let more = more.into_iter().filter(|(_, g)| main(g) && !c.carries.iter().any(|x| x.target == *g));
        v.extend(more.map(|(name, g)| Shown { of: Err(g), name }));
        (v, shown(self.under_now(c)))
    }
}

/// Headphones on the song's own output: nothing's heard apart.
pub const SAME: &str = "With the song";

use super::arrange::{color, small};
use super::grid::Hit;
use super::roll;
use super::say::{button, pick_list, slider, text_input};
use super::style::*;
use super::tips::tip;
use super::widgets::{KNOB_H, Knob};
use super::{App, Message, Tab};
use crate::model::{Device, Kind, Source, Target, Track, Wave};
use crate::params::ParamSpec;
use crate::preview::Hear;
use iced::widget::tooltip::Position;

pub const PANEL_H: f32 = 330.0;

impl App {
    /// How tall it is: less beside the faders in a small window, which need the room more.
    pub fn panel_h(&self) -> f32 {
        if self.view == super::View::Mixer && self.size.1 < 800.0 { 220.0 } else { PANEL_H }
    }

    pub fn panel_view(&self) -> Element<'_, Message> {
        let body = match self.tab {
            Tab::Devices => self.devices_tab(),
            Tab::Editor => self.editor_tab(),
            Tab::Song => self.song_tab(),
            Tab::Script => self.script_tab(),
            Tab::Setup => self.setup_tab(),
            Tab::History => self.history_tab(),
            Tab::Browse => self.browse_tab(),
        };
        let name = match self.tab {
            Tab::Devices => "Sound and effects",
            Tab::Editor => "Clip",
            Tab::Song => "Song",
            Tab::Script => "Wish",
            Tab::Setup => "Setup",
            Tab::History => "History",
            Tab::Browse => "Browse",
        };
        super::say::group(name, container(body).height(self.panel_h()).width(Fill).style(panel))
    }

    fn devices_tab(&self) -> Element<'_, Message> {
        let Some(t) = self.track.and_then(|id| self.set.track(id)) else {
            return container(if self.set.tracks.is_empty() {
                super::tips::empty("Nothing here yet", "Once there's a track, its sound and its effects show here.")
            } else {
                super::tips::empty("No track selected", "Click a track on the left. Its sound and effects show here.")
            })
            .padding(20)
            .into();
        };
        let mut chain = row![].spacing(8);
        if t.kind == Kind::Instrument {
            if let (Some(h), Some(from)) = (t.hears, self.set.source(t.id)) {
                chain = chain.push(card(layer_card(t, h, &from.name, self.makes_notes(from)), LAYER_W));
            }
            for f in &t.note_fx {
                chain = chain.push(card(note_fx_card(t, f), NOTE_FX_W));
            }
            chain = chain.push(self.instrument_card(t));
        }
        if let Some(c) = self.ready_card(t) {
            chain = chain.push(c);
        }
        for d in self.effects_shown(t) {
            chain = chain.push(if d.kind == "split" { self.split_card(t, d) } else { self.device_card(t, d) });
        }

        chain = chain.push(self.effects_card(t));
        // (a knob's own menu starts one: this is for those there are)
        if self.all_fx || !t.mods.is_empty() {
            chain = chain.push(self.mod_card(t));
        }
        super::say::sideways(
            scrollable(container(chain).padding(10))
                .id("devices")
                .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new()))
                .width(Fill)
                .height(Fill),
        )
    }

    /// Scrolls the row to its end, where what moves the knobs is.
    pub(crate) fn show_motion(&self) -> iced::Task<Message> {
        iced::widget::operation::snap_to("devices", scrollable::RelativeOffset { x: 1.0, y: 0.0 })
    }

    /// Scrolls the row of effects so the newest is in view, with the effects to add beside it.
    pub(crate) fn show_newest(&self, track: u64) -> iced::Task<Message> {
        let Some(t) = self.set.track(track) else { return iced::Task::none() };
        let x = (20.0 + self.before_effects(t) + self.effects_w(t) - self.size.0).max(0.0);
        iced::widget::operation::scroll_to("devices", scrollable::AbsoluteOffset { x, y: 0.0 })
    }

    /// Those of a track's effects there are cards for: of a split's, one part's at a time.
    fn effects_shown<'a>(&self, t: &'a Track) -> Vec<&'a Device> {
        let mut of = None;
        t.devices
            .iter()
            .filter(|d| {
                if d.part.is_none() {
                    of = (d.kind == "split").then(|| self.part_shown(d));
                }
                d.part.is_none() || d.part == of
            })
            .collect()
    }

    /// The part of a split whose effects are shown.
    fn part_shown(&self, split: &Device) -> u8 {
        let n = crate::effects::parts(&split.params).len() as u8;
        self.shown_part.get(&split.id).copied().unwrap_or(0).min(n - 1)
    }

    /// An effect's name, and its buttons.
    fn effect_head<'a>(&self, t: &Track, d: &Device, name: String) -> iced::widget::Row<'a, Message> {
        let id = d.id;
        let mut head = row![
            text(name).size(13).font(SANS).color(if d.on { TEXT() } else { DIM() }).width(Fill),
            small(if d.on { "On" } else { "Off" }, d.on, MINT(), Message::DeviceOn(id)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if crate::edit::can_move_effect(&t.devices, id, -1) {
            head = head.push(small("<", false, VIOLET(), Message::MoveDevice(id, -1)));
        }
        if crate::edit::can_move_effect(&t.devices, id, 1) {
            head = head.push(small(">", false, VIOLET(), Message::MoveDevice(id, 1)));
        }
        head.push(small("Remove", false, ROSE(), Message::RemoveDevice(id)))
    }

    /// A split: its parts, how loud each is, and which one's effects are shown after it.
    fn split_card<'a>(&'a self, t: &'a Track, d: &'a Device) -> Element<'a, Message> {
        let Some(spec) = crate::devices::spec(&d.kind) else { return Space::new().into() };
        let (tid, id) = (t.id, d.id);
        let col = if d.on { track_color(t.color) } else { DIM() };
        let into = &spec.params[0];
        let choice = |id: u64| {
            pick_list(into.choices.as_slice(), into.choices.get(into.choice(d.params[0])).cloned(), move |c| {
                let to = into.choices.iter().position(|x| *x == c).unwrap_or(0) as f32;
                Message::Once(Box::new(Message::DeviceParam(id, 0, to)))
            })
            .named("Split into")
            .text_size(11)
            .padding([4, 7])
            .style(picker)
        };
        let mut body = column![
            self.effect_head(t, d, spec.name.into()),
            row![text("Split into").size(11).font(SANS).color(DIM()), choice(id)].spacing(6).align_y(Alignment::Center),
        ]
        .spacing(8);
        let shown = self.part_shown(d);
        let names = crate::effects::parts(&d.params);
        let from = t.devices.iter().position(|x| x.id == id).unwrap_or(0) + 1;
        let inside: Vec<&Device> = t.devices[from..].iter().take_while(|x| x.part.is_some()).collect();
        for (k, name) in names.iter().enumerate() {
            let here: Vec<&str> = inside
                .iter()
                .filter(|x| x.part == Some(k as u8))
                .filter_map(|x| crate::devices::spec(&x.kind).map(|s| s.name))
                .collect();
            let says = if here.is_empty() { "As it is".to_string() } else { here.join(", ") };
            let level = d.params.get(k + 1).copied().unwrap_or(0.0);
            let target = Target::Device { device: id, param: k + 1 };
            let fade = iced::widget::mouse_area(tip(
                slider(-60.0..=12.0, level, move |v| Message::DeviceParam(id, k + 1, v))
                    .named(format!("{name} level"))
                    .shows(super::say::db)
                    .step(0.1_f32)
                    .on_release(Message::Released)
                    .style(fader(col))
                    .width(86),
                "How loud this part is",
                "",
                Position::Top,
            ))
            .on_right_press(Message::KnobMenu(tid, target, format!("{name} level"), 0.0));
            body = body.push(
                row![
                    small(*name, k as u8 == shown, col, Message::ShowPart(id, k as u8)),
                    text(says).size(11).font(SANS).color(DIM()).width(Fill),
                    fade,
                    text(if level <= -59.9 { "Silent".into() } else { format!("{level:+.1}") })
                        .size(11)
                        .font(MONO)
                        .color(DIM())
                        .width(38),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let mut lists: Vec<String> = vec![];
        for (_, kinds) in super::tips::EFFECTS {
            lists.extend(
                kinds
                    .iter()
                    .filter(|k| k.0 != "split")
                    .filter_map(|k| Some(crate::devices::spec(k.0)?.name.to_string())),
            );
        }
        let part = names[shown as usize];
        body = body.push(
            pick_list(lists, None::<String>, move |n| {
                let kind = crate::devices::all().iter().find(|s| s.name == n).map_or("", |s| s.kind);
                Message::AddTo(id, shown, kind.into())
            })
            .named("Add an effect")
            .placeholder(format!("Add an effect to {part}…"))
            .text_size(11)
            .padding([4, 8])
            .menu_height(300)
            .width(Fill)
            .style(picker),
        );
        // where one part ends and the next begins
        let by_pitch = names[0] == "Lows";
        if by_pitch {
            let mut r = row![].spacing(2);
            for i in 5..4 + names.len() {
                let p = &spec.params[i];
                let menu = Message::KnobMenu(
                    tid,
                    Target::Device { device: id, param: i },
                    super::tips::plain(&p.label).into(),
                    p.def,
                );
                let on = move |x| Message::DeviceParam(id, i, x);
                r = r.push(self.knob_with(p, d.params[i], col, false, None, Some(menu), on));
            }
            body = body.push(r);
        } else {
            body = body.push(text("Press a part to see its effects, on the right").size(11).font(SANS).color(DIM()));
        }
        self.effect_card(body.into(), &d.kind)
    }

    /// An effect's card. Where the panel's low, it scrolls: nothing on it is out of reach.
    fn effect_card<'a>(&self, body: Element<'a, Message>, kind: &str) -> Element<'a, Message> {
        if self.panel_h() < PANEL_H {
            let room = iced::Padding::ZERO.right(10);
            return card(scrollable(container(body).padding(room)), device_width(kind) + 10.0);
        }
        card(body, device_width(kind))
    }

    /// How wide the list of effects to add is: a little less in a small window, so that beside what
    /// comes before it's all there.
    fn effects_w(&self, t: &Track) -> f32 {
        let room = self.size.0 - 20.0 - self.before_effects(t);
        // (where that's not enough it scrolls, and has what it likes)
        if self.all_fx || room < EFFECTS_W - 60.0 { EFFECTS_W } else { room.min(EFFECTS_W) }
    }

    /// How much there is before it: the instrument, and the effects there are.
    fn before_effects(&self, t: &Track) -> f32 {
        let inst = if t.kind == Kind::Instrument { INSTRUMENT_W + 8.0 } else { 0.0 };
        let notes = t.note_fx.len() as f32 * (NOTE_FX_W + 8.0) + if t.hears.is_some() { LAYER_W + 8.0 } else { 0.0 };
        let ready = if self.ready_shown(t) { READY_W + 8.0 } else { 0.0 };
        inst + notes + ready + self.effects_shown(t).iter().map(|d| device_width(&d.kind) + 8.0).sum::<f32>()
    }

    /// The sets of effects that suit what's on a track, where there's room to say what each does.
    pub(super) fn ready_for(t: &Track) -> &'static [&'static str] {
        match t.kind {
            Kind::Audio => &[
                "Clear voice",
                "Voice in a hall",
                "Voice with echo",
                "Old telephone",
                "Electric guitar",
                "Worn cassette",
            ],
            Kind::Master => &["Finished song"],
            _ => &[],
        }
    }

    /// Whether they're on show: till it has effects of its own, and while one's being tried.
    pub(super) fn ready_shown(&self, t: &Track) -> bool {
        let trying = |d: &Device| self.chain_put.as_ref().is_some_and(|p| p.0 == t.id && p.1.contains(&d.id));
        !Self::ready_for(t).is_empty() && !self.all_fx && t.devices.iter().all(trying)
    }

    /// Whole sets of effects to try, one after another.
    fn ready_card<'a>(&'a self, t: &'a Track) -> Option<Element<'a, Message>> {
        if !self.ready_shown(t) {
            return None;
        }
        let of = super::FxOf::All(t.id);
        let now = if t.devices.is_empty() { "" } else { self.chain_name.as_str() };
        let mut list = column![container(note("Ready-made: press one, and listen")).padding([4, 0])].spacing(6);
        let none = (!t.devices.is_empty()).then_some(("None", "As it was, with no effects"));
        let sets = crate::presets::CHAINS.iter().filter(|c| Self::ready_for(t).contains(&c.0)).map(|c| (c.0, c.1));
        for (name, words) in sets.chain(none) {
            let b = button(text(name).size(12).font(SANS).width(Fill).align_x(Alignment::Center))
                .padding([4, 7])
                .width(124)
                .style(chip(now == name, track_color(t.color)))
                .on_press(Message::UseFx(of, name.into()));
            list = list.push(row![b.on(now == name), note(words)].spacing(10).align_y(Alignment::Center));
        }
        Some(card(scrollable(container(list).padding(iced::Padding::ZERO.right(14))), READY_W))
    }

    /// Effects to add, by what they're for.
    fn effects_card<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let id = t.id;
        let of = super::FxOf::All(id);
        let mut head = row![
            // (short, where there's a list beside it)
            text(if t.devices.is_empty() && !self.ready_shown(t) { "Effects" } else { "Add an effect" })
                .size(11)
                .font(SANS)
                .color(DIM())
                .width(Fill),
            (self.all_fx || t.devices.is_empty() && !self.ready_shown(t)).then(|| self.fx_picker(
                of,
                None,
                "Ready-made sets…"
            )),
            small(if self.all_fx { "Fewer" } else { "All effects" }, false, VIOLET(), Message::AllFx(!self.all_fx)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if !t.devices.is_empty() {
            head = head.push(small("Save this set", false, MINT(), Message::KeepFx(Some(of))));
        }
        let mut list = column![head].spacing(9);
        if self.keeping_fx.as_ref().is_some_and(|k| k.0 == of) {
            list = list.push(self.fx_name(None));
        }
        if !self.all_fx {
            // the ones most songs use, each with what it does
            let mut few: Vec<(&str, &str, Message)> = vec![];
            if t.kind == Kind::Instrument {
                few.extend(
                    crate::notefx::Does::all()
                        .into_iter()
                        .take(1)
                        .map(|d| (d.name(), d.words(), Message::AddNoteFx(id, d))),
                );
            }
            for kind in ["reverb", "delay", "chorus", "eq4", "filter", "distortion", "compressor"] {
                let words = super::tips::EFFECTS.iter().flat_map(|e| e.1).find(|e| e.0 == kind).map_or("", |e| e.1);
                if let Some(d) = crate::devices::spec(kind) {
                    few.push((d.name, words, Message::AddDevice(id, kind.into())));
                }
            }
            for (name, words, m) in few {
                let lit = name == "Delay" && self.pointing_at(4);
                let b = button(text(name).size(12).font(SANS).width(Fill).align_x(Alignment::Center))
                    .padding([4, 7])
                    .width(104)
                    .style(if lit { chip(true, AMBER()) } else { chip(false, track_color(t.color)) });
                list = list.push(row![b.on_press(m), note(words)].spacing(10).align_y(Alignment::Center));
            }
            return card(
                scrollable(container(list.spacing(6)).padding(iced::Padding::ZERO.right(14))),
                self.effects_w(t),
            );
        }
        if t.kind == Kind::Instrument {
            let mut r = row![].spacing(4);
            for does in crate::notefx::Does::all() {
                let words = does.words();
                let b = button(text(does.name()).size(11).font(SANS))
                    .padding([4, 7])
                    .style(chip(false, MINT()))
                    .on_press(Message::AddNoteFx(id, does));
                r = r.push(tip(b, words, "", Position::Top));
            }
            list = list.push(
                row![
                    text("Notes").size(11).font(SANS).color(DIM()).width(66),
                    container(r.wrap().vertical_spacing(4)).width(Fill)
                ]
                .spacing(4),
            );
        }
        let mut known: Vec<&str> = Vec::new();
        for (heading, kinds) in super::tips::EFFECTS {
            let mut r = row![].spacing(4);
            for (kind, words) in *kinds {
                let Some(d) = crate::devices::spec(kind) else { continue };
                known.push(kind);
                let b = button(text(d.name).size(11).font(SANS))
                    .padding([4, 7])
                    // (the one the first steps suggest is lit, or it'd have to be found)
                    .style(if *kind == "delay" && self.pointing_at(4) {
                        chip(true, AMBER())
                    } else {
                        chip(false, track_color(t.color))
                    })
                    .on_press(Message::AddDevice(id, d.kind.to_string()));
                r = r.push(tip(b, *words, "", Position::Top));
            }
            list = list.push(
                row![
                    text(*heading).size(11).font(SANS).color(DIM()).width(66),
                    container(r.wrap().vertical_spacing(4)).width(Fill)
                ]
                .spacing(4),
            );
        }
        debug_assert!(crate::devices::all().iter().all(|d| known.contains(&d.kind)), "an effect isn't listed");
        list = list.push(
            text("Plugins are in Browse. Sound goes through effects from left to right.")
                .size(11)
                .font(SANS)
                .color(DIM()),
        );
        card(scrollable(container(list).padding(iced::Padding::ZERO.right(14))), EFFECTS_W)
    }

    fn knob<'a>(
        &'a self,
        spec: &'a ParamSpec,
        value: f32,
        col: iced::Color,
        automated: bool,
        on: impl Fn(f32) -> Message + 'a,
    ) -> Element<'a, Message> {
        self.knob_with(spec, value, col, automated, None, None, on)
    }

    /// A knob with a menu, there to be seen or to be right-clicked, and that may show something
    /// else in place of its value.
    #[allow(clippy::too_many_arguments)]
    fn knob_with<'a>(
        &'a self,
        spec: &'a ParamSpec,
        value: f32,
        col: iced::Color,
        automated: bool,
        says: Option<String>,
        menu: Option<Message>,
        on: impl Fn(f32) -> Message + 'a,
    ) -> Element<'a, Message> {
        let knob = self.knob_bare(spec, value, col, automated, says, menu.clone(), on);
        match menu {
            Some(m) => iced::widget::mouse_area(knob).on_right_press(m).into(),
            None => knob,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn knob_bare<'a>(
        &'a self,
        spec: &'a ParamSpec,
        value: f32,
        col: iced::Color,
        automated: bool,
        says: Option<String>,
        menu: Option<Message>,
        on: impl Fn(f32) -> Message + 'a,
    ) -> Element<'a, Message> {
        // a choice is a menu, and a switch a switch: only what turns is a knob
        if spec.stepped() {
            let now = spec.choice(value);
            let on = move |v| Message::Once(Box::new(on(v)));
            let choice: Element<'a, Message> = if spec.is_switch() {
                button(text(super::tips::plain_choice(&spec.label, &spec.choices[now.min(1)])).size(11).font(SANS))
                    .padding([4, 10])
                    .style(chip(now == 1, col))
                    .on_press(on(spec.choice_value(1 - now)))
                    .into()
            } else {
                let all = &spec.choices;
                let said: Vec<_> = all.iter().map(|c| super::tips::Said(spec.label.clone(), c.clone())).collect();
                pick_list(said, all.get(now).map(|c| super::tips::Said(spec.label.clone(), c.clone())), move |c| {
                    on(spec.choice_value(all.iter().position(|x| *x == c.1).unwrap_or(0)))
                })
                .named(super::tips::plain(&spec.label))
                .text_size(if super::tips::small_words(spec) { 10 } else { 11 })
                .padding(iced::Padding { top: 5.0, bottom: 4.5, left: 4.0, right: 3.0 })
                .width(super::widgets::KNOB_W - 2.0)
                .handle(iced::widget::pick_list::Handle::Arrow { size: Some(7.0.into()) })
                .menu_height(260)
                .style(picker)
                .into()
            };
            let name = text(super::widgets::short(super::tips::plain(&spec.label)))
                .size(11)
                .font(SANS)
                .color(if automated { AMBER() } else { DIM() });
            return tip(
                container(
                    column![container(choice).height(48).center_y(48), name].align_x(Alignment::Center).spacing(3),
                )
                .width(super::widgets::KNOB_W)
                .height(KNOB_H)
                .center_x(super::widgets::KNOB_W),
                match super::tips::explains(spec) {
                    Some(w) => format!("{}: {w}", super::tips::plain(&spec.label)),
                    None => super::tips::plain(&spec.label).into(),
                },
                "",
                Position::Top,
            );
        }
        tip(
            Knob::new(spec, value, col, on)
                .on_release(Message::Released)
                .still(Message::KnobStill)
                .menu(menu)
                .automated(automated)
                .says(says)
                .view(),
            match super::tips::explains(spec) {
                Some(w) => format!("{}: {w}. Drag up or down", super::tips::plain(&spec.label)),
                None => format!("{}. Drag up or down (Shift for fine)", super::tips::plain(&spec.label)),
            },
            "",
            Position::Top,
        )
    }

    fn instrument_card<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let specs = crate::params::instrument(&t.instrument);
        let col = track_color(t.color);
        let main = crate::params::main(&t.instrument);
        // (a few are all main ones: once is enough)
        let specs = if std::ptr::eq(specs, main) { &[] } else { specs };
        let mut groups: Vec<String> = Vec::new();
        if !main.is_empty() {
            groups.push(crate::params::MAIN.into());
        }
        for p in specs {
            if !groups.contains(&p.group) {
                groups.push(p.group.clone());
            }
        }
        let group = if groups.contains(&self.inst_group) {
            self.inst_group.clone()
        } else {
            groups.first().cloned().unwrap_or_default()
        };
        let filter = self.filter.to_lowercase();
        let id = t.id;
        // looking for something looks everywhere
        let shown: Vec<&ParamSpec> = main
            .iter()
            .chain(specs)
            .filter(|p| {
                // (what an effect that's off would do is nobody's business)
                let fx = p.group.strip_prefix("Effect ").and_then(|n| n.parse().ok());
                let off = fx.is_some_and(|n| crate::devices::inside(&t.instrument, n).is_none());
                if off && !p.id.ends_with("_type") || !super::tips::does_something(&t.instrument, &p.id) {
                    return false;
                }
                let Some(real) = crate::devices::really(&t.instrument, p) else { return false };
                if filter.is_empty() {
                    p.group == group
                } else {
                    real.label.to_lowercase().contains(&filter)
                        || super::tips::plain(&real.label).to_lowercase().contains(&filter)
                        || p.id.contains(&filter)
                        || p.group.to_lowercase().contains(&filter)
                }
            })
            .take(60)
            .collect();
        let automated: Vec<String> = t
            .automation
            .iter()
            .filter(|l| !l.points.is_empty())
            .map(|l| &l.target)
            .chain(moved(t))
            .filter_map(|g| if let Target::Instrument { id } = g { Some(id.clone()) } else { None })
            .collect();
        let mut grid = column![].spacing(2);
        let moves = group == "Modulation" && filter.is_empty();
        if moves {
            grid = grid.push(self.moves(t));
        }
        for chunk in shown.chunks(if shown.len() > 20 { 9 } else { 10 }).filter(|_| !moves) {
            let mut r = row![].spacing(2);
            for p in chunk {
                let Some(real) = crate::devices::really(&t.instrument, p) else { continue };
                let pid = p.id.clone();
                let v = t.instrument.at(&p.id, p.def);
                let target = Target::Instrument { id: p.id.clone() };
                let menu = Message::KnobMenu(id, target, super::tips::plain(&real.label).into(), p.def);
                let on = move |x| Message::InstParam(id, pid.clone(), x);
                let says = crate::devices::instead_inside(&t.instrument, &p.id);
                r = r.push(self.knob_with(real, v, col, automated.contains(&p.id), says, Some(menu), on));
            }
            grid = grid.push(r);
        }
        // a plugin isn't among the choices, but it's still what's chosen
        let selected = Some(t.sound());
        // (its main controls are all most sounds need: the rest, and looking among them, when asked)
        let few = group == crate::params::MAIN && self.filter.is_empty() && specs.len() > main.len();
        // (and some have no others)
        let all = !main.is_empty() && specs.is_empty();
        let rest = groups.get(1).cloned();
        // (nor is one lot of them a choice, or a handful something to search)
        let choice = !few && !all && groups.len() > 1;
        let many = choice || !few && !all && specs.len() > 16;
        let head = row![
            container(Space::new()).width(10).height(10).style(fill(col)),
            text(&t.name).size(14).font(SANS).color(TEXT()),
            pick_list(self.sound_menu(t), selected, move |c| pick_sound(id, c))
                .named("Sound")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            choice.then(|| tip(
                {
                    use super::tips::{Nth, plain_group};
                    let said = |(i, g): (usize, &String)| Nth(i, plain_group(&t.instrument, g));
                    let all: Vec<Nth> = groups.iter().enumerate().map(said).collect();
                    let now = groups.iter().position(|g| *g == group).map(|i| all[i].clone());
                    pick_list(all, now, move |n| Message::InstGroup(groups[n.0].clone()))
                }
                .named("Which controls")
                .text_size(12)
                .padding([4, 7])
                .menu_height(300)
                .style(picker),
                "Which part of the instrument these controls belong to",
                "",
                Position::Top
            )),
            many.then(|| text_input("Find a control", &self.filter)
                .on_input(Message::ParamFilter)
                .size(12)
                .padding([4, 6])
                .width(120)
                .style(field)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        // a plugin's own things have a line to themselves: they don't fit on the first
        let mut head = column![head].spacing(6);
        if self.plugins.contains_key(&id) {
            head = head.push(
                row![
                    small("Window", false, MINT(), Message::PluginWindow(id)),
                    self.preset_picker(id),
                    self.outputs_picker(id),
                    self.plays_made(t),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        if let crate::model::Instrument::Gear { channel, program, hear, ms, port, .. } = &t.instrument {
            head = head.push(self.gear_line(id, (*channel, *program, *hear, *ms), port));
        }
        let empty = (specs.is_empty() && main.is_empty())
            .then(|| note("It has no controls to show here. Its window has them all"));
        // (the scroll bar has room of its own beside them)
        let room = if shown.len() > 20 { 14.0 } else { 0.0 };
        let grid = container(grid).padding(iced::Padding::ZERO.right(room));
        let mut body = column![head, empty, scrollable(grid).height(Fill)].spacing(8);
        if let Some(k) = self.own_knobs(t) {
            body = body.push(k);
        }
        if !matches!(t.instrument, crate::model::Instrument::Plugin { .. }) {
            body = body.push(self.make_it_yours(t));
        }
        if let crate::model::Instrument::Gear { port, .. } = &t.instrument
            && crate::volts::pair(port).is_some()
        {
            body = body.push(note(
                "Left is the note, a volt an octave. If its octaves are too wide or too narrow, turn Card gives till they're right. The sound card's outputs have to be DC coupled. Never plug these outputs into speakers",
            ));
        }
        if matches!(t.instrument, crate::model::Instrument::Gear { hear: None, .. }) {
            body = body
                .push(note("Effects need its sound: plug it into your sound card, and choose where under Heard from"));
        } else if few {
            let all = rest.map(|g| small("All its controls", false, VIOLET(), Message::InstGroup(g)));
            body = body.push(
                row![
                    note("These shape the sound most. Point at one and press its \u{2026} to have it change by itself"),
                    all
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        card(body, INSTRUMENT_W)
    }

    /// What moves what inside a synth, a line each: this moves that, by so much. There's always a line
    /// to spare.
    fn moves<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        use super::tips::{Nth, plain_move};
        let (id, inst) = (t.id, &t.instrument);
        let specs = crate::params::instrument(inst);
        let find = |id: String| specs.iter().find(|p| p.id == id);
        let word = |s: &'static str| text(s).size(11).font(SANS).color(DIM());
        let mut list = column![].spacing(5);
        let mut spare = false;
        for n in 1.. {
            let ids = ["source", "dest", "amount", "aux"].map(|w| format!("mod{n}_{w}"));
            let [Some(from), Some(to), Some(by), Some(aux)] = ids.map(find) else { break };
            let now = |p: &ParamSpec| p.choice(inst.at(&p.id, p.def));
            let used = now(from) != 0;
            if !used && std::mem::replace(&mut spare, true) {
                continue;
            }
            let pick = |p: &'a ParamSpec, name: &'static str, none: &'static str| {
                let said = |(i, c): (usize, &String)| {
                    let word = if i == 0 { Some(none.to_string()) } else { plain_move(inst, c) };
                    // (what's gone since is still said, where it's chosen)
                    word.or((i == now(p)).then(|| format!("Nothing now ({c})"))).map(|w| Nth(i, w))
                };
                let all: Vec<Nth> = p.choices.iter().enumerate().filter_map(said).collect();
                let here = all.iter().find(|x| x.0 == now(p)).cloned();
                pick_list(all, here, move |x| {
                    Message::Once(Box::new(Message::InstParam(id, p.id.clone(), p.choice_value(x.0))))
                })
                .named(name)
                .text_size(11)
                .padding([4, 7])
                .menu_height(300)
                .width(186)
                .style(picker)
            };
            let mut line =
                row![pick(from, "What moves it", "Choose what moves…")].spacing(8).align_y(Alignment::Center);
            if used {
                let v = inst.at(&by.id, by.def);
                line = line
                    .push(word("moves"))
                    .push(pick(to, "What's moved", "Choose what's moved…"))
                    .push(word("by"))
                    .push(
                        slider(-1.0..=1.0, v, move |x| Message::InstParam(id, by.id.clone(), x))
                            .named("How far")
                            .shows(super::say::percent)
                            .step(0.01_f32)
                            .on_release(Message::Released)
                            .style(fader(AMBER()))
                            .width(90),
                    )
                    .push(text(super::say::percent(v)).size(11).font(MONO).width(38))
                    .push(tip(
                        pick(aux, "Only as much as", "all the time").width(110),
                        "Something else that says how much of it there is: how hard it's played, say, or the mod wheel",
                        "",
                        Position::Top,
                    ))
                    .push(small("x", false, ROSE(), {
                        Message::Once(Box::new(Message::InstParam(id, from.id.clone(), 0.0)))
                    }));
            }
            list = list.push(line);
        }
        list.into()
    }

    /// How gear's played, and where its sound comes back.
    fn gear_line<'a>(
        &'a self,
        id: u64,
        (channel, program, hear, ms): (u8, Option<u8>, Option<crate::model::From>, f32),
        port: &str,
    ) -> Element<'a, Message> {
        use super::GearDo;
        use super::arrange::Choice;
        use crate::model::From;
        let say = |g| Message::Gear(id, g);
        let channels: Vec<String> = (1..=16).map(|n| n.to_string()).collect();
        const ASIS: &str = "As it is";
        let sounds: Vec<String> = std::iter::once(ASIS.into()).chain((1..=128).map(|n: i32| n.to_string())).collect();
        let mut from = vec![Choice(From::Track(0), "Its own speakers".into())];
        from.extend(self.record_choices(id).into_iter().filter(|c| !matches!(c.0, From::Track(_) | From::Net(_))));
        let now = from.iter().find(|c| c.0 == hear.unwrap_or(From::Track(0))).cloned();
        let list = |w: f32| iced::Padding::from([2.0, 6.0]).left(w);
        let modular = crate::volts::pair(port).is_some();
        let mut r = if modular {
            row![]
        } else {
            row![
                note("Channel"),
                tip(
                    pick_list(channels, Some((channel + 1).to_string()), move |n| {
                        Message::Gear(id, GearDo::Channel(n.parse::<u8>().unwrap_or(1) - 1))
                    })
                    .named("Channel")
                    .text_size(11)
                    .padding(list(6.0))
                    .menu_height(260)
                    .style(picker),
                    "The one it listens on. Most gear starts on 1, and drum machines on 10",
                    "",
                    Position::Top
                ),
                note("Sound"),
                tip(
                    pick_list(sounds, Some(program.map_or(ASIS.into(), |p| (p + 1).to_string())), move |n| {
                        Message::Gear(id, GearDo::Program(n.parse::<u8>().ok().map(|p| p - 1)))
                    })
                    .named("Its sound")
                    .text_size(11)
                    .padding(list(6.0))
                    .menu_height(260)
                    .style(picker),
                    "Which of its own sounds to put it on, by number",
                    "",
                    Position::Top
                ),
            ]
        };
        r = r.push(
            row![
                note("Heard from"),
                tip(
                    pick_list(from, now, move |c| {
                        Message::Gear(
                            id,
                            GearDo::Hear(match c.0 {
                                From::Track(_) | From::Net(_) => None,
                                f => Some(f),
                            }),
                        )
                    })
                    .named("Heard from")
                    .text_size(11)
                    .padding(list(6.0))
                    .style(picker),
                    "Plug its sound into your sound card and choose where, to mix it, add effects, and record it",
                    "",
                    Position::Top
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
        let mut r = r.spacing(6).align_y(Alignment::Center);
        if hear.is_some() {
            r = r.push(small("Line it up", ms == 0.0, AMBER(), say(GearDo::LineUp))).push(small(
                "Record it",
                false,
                ROSE(),
                say(GearDo::Record),
            ));
        } else {
            r = r
                .push(note("Wait"))
                .push(tip(
                    slider(0.0..=200.0, ms, move |v| Message::Gear(id, GearDo::Ms(v)))
                        .named("Wait")
                        .shows(|v| format!("{v:.0} milliseconds"))
                        .on_release(Message::Released)
                        .style(fader(AMBER()))
                        .width(70),
                    "If it's ahead of the song, have it wait. It already waits for the speakers",
                    "",
                    Position::Top,
                ))
                .push(text(format!("{ms:.0} ms")).size(11).font(MONO).color(DIM()));
        }
        if !self.wires.gear.iter().any(|p| p == port) {
            let gone = if modular { "This sound card has no such outputs" } else { "Not plugged in" };
            r = row![text(gone).size(11).font(SANS).color(AMBER()), r].spacing(8).align_y(Alignment::Center);
        }
        r.into()
    }

    /// A knob of one's own, to turn.
    fn own_knob<'a>(&'a self, t: &Track, m: &'a crate::model::Modulator, col: iced::Color) -> Element<'a, Message> {
        let (tid, mid) = (t.id, m.id);
        let target = Target::Knob { knob: mid };
        let menu = Message::KnobMenu(tid, target.clone(), m.name.clone(), 0.0);
        let drawn = t.automation.iter().any(|l| l.target == target && !l.points.is_empty());
        let knob = Knob::new(named(&m.name), m.turned().unwrap_or(0.0), col, move |v| Message::ModSet(tid, mid, 7, v))
            .on_release(Message::Released)
            .still(Message::KnobStill)
            .menu(Some(menu.clone()))
            .automated(drawn)
            .view();
        let things = match m.routes.len() {
            0 => "Turns nothing yet: point at another knob and press its \u{2026} to add it".into(),
            1 => "Turns one thing".into(),
            n => format!("Turns {n} things at once"),
        };
        iced::widget::mouse_area(tip(knob, format!("{}: {things}", m.name), "", Position::Top))
            .on_right_press(menu)
            .into()
    }

    /// The track's knobs of one's own, under its sound's controls.
    fn own_knobs<'a>(&'a self, t: &'a Track) -> Option<Element<'a, Message>> {
        let own: Vec<_> = t.mods.iter().filter(|m| m.turned().is_some()).collect();
        if own.is_empty() {
            return None;
        }
        let mut r =
            row![text("Your knobs").size(11).font(SANS).color(DIM()).width(56)].spacing(4).align_y(Alignment::Center);
        for m in own.into_iter().take(8) {
            r = r.push(self.own_knob(t, m, AMBER()));
        }
        Some(r.into())
    }

    /// Under a sound's controls: keep it, or change it by chance; and a recording's own two.
    pub(super) fn make_it_yours<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let id = t.id;
        let mut r = row![].spacing(6).align_y(Alignment::Center);
        if let Some((_, name)) = self.keeping.as_ref().filter(|k| k.0 == id) {
            r = r
                .push(
                    text_input("Name your sound", name)
                        .id("keep-sound")
                        .on_input(Message::KeepName)
                        .on_submit(Message::KeepSoundAs)
                        .on_escape(Message::Dismiss)
                        .size(12)
                        .padding([4, 6])
                        .width(220)
                        .style(field),
                )
                .push(small(
                    if crate::mine::exists(name) { "Replace" } else { "Save" },
                    true,
                    MINT(),
                    Message::KeepSoundAs,
                ))
                .push(small("Cancel", false, VIOLET(), Message::KeepSound(None)));
            if crate::mine::exists(name) {
                r = r.push(note("You have a sound by this name"));
            } else if !t.devices.is_empty() {
                r = r.push(note("The track's effects aren't part of it"));
            }
            return r.into();
        }
        if self.view != super::View::Studio {
            r = r.push(small("Open in Studio", false, VIOLET(), Message::SetView(super::View::Studio)));
            r = r.push(small("+ Layer", false, AMBER(), Message::AddLayer(id)));
        }
        r = r.push(small("Save this sound", false, MINT(), Message::KeepSound(Some(id))));
        if !matches!(t.instrument, crate::model::Instrument::Gear { .. }) {
            r = r.push(small("Surprise me", false, AMBER(), Message::Surprise(id)));
        }
        if let crate::model::Instrument::Sampler { sample: Some(s), .. } = &t.instrument
            && s.chops.is_empty()
        {
            let notes: Vec<String> = (24..=96).map(super::roll::key_name).collect();
            let now = super::roll::key_name(s.note.round().clamp(0.0, 127.0) as u8);
            r = r
                .push(Space::new().width(10))
                .push(tip(
                    row![
                        note("Its note"),
                        pick_list(notes, Some(now), move |n| {
                            let k = (24..=96).find(|k| super::roll::key_name(*k) == n).unwrap_or(60);
                            Message::SampleNote(id, k)
                        })
                        .named("Its note")
                        .text_size(11)
                        .padding([4, 7])
                        .menu_height(260)
                        .style(picker)
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    "The note the recording sounds. If it plays out of tune with the song, change this",
                    "",
                    Position::Top,
                ))
                .push(small("Keep going while held", s.hold, VIOLET(), Message::SampleHold(id)));
        }
        r.into()
    }

    fn device_card<'a>(&'a self, t: &'a Track, d: &'a Device) -> Element<'a, Message> {
        let Some(spec) = crate::devices::spec(&d.kind) else { return Space::new().into() };
        let col = if d.on { track_color(t.color) } else { DIM() };
        let id = d.id;
        let tid = t.id;
        let of = super::FxOf::One(id);
        // (one that's in a split says which part it's for)
        let at = t.devices.iter().position(|x| x.id == id).unwrap_or(0);
        let split = t.devices[..at].iter().rev().find(|x| x.part.is_none());
        let name = match (d.part, split) {
            (Some(k), Some(s)) => {
                let part = crate::effects::parts(&s.params).get(k as usize).copied().unwrap_or("");
                format!("{part} · {}", spec.name)
            }
            _ => spec.name.into(),
        };
        let mut head = self.effect_head(t, d, name);
        if self.plugins.contains_key(&id) {
            head = head.push(small("Window", false, MINT(), Message::PluginWindow(id))).push(self.preset_picker(id));
        }
        let automated: Vec<usize> =
            t.automation
                .iter()
                .filter(|l| !l.points.is_empty())
                .map(|l| &l.target)
                .chain(moved(t))
                .filter_map(|g| {
                    if let Target::Device { device, param } = *g { (device == id).then_some(param) } else { None }
                })
                .collect();
        let visible: Vec<(usize, &ParamSpec)> = spec.params.iter().enumerate().filter(|(_, p)| !p.hidden).collect();
        if !self.plugins.contains_key(&id) && !visible.is_empty() && d.kind != "looper" {
            head = head.push(self.fx_picker(of, Some(&d.kind), "Presets"));
        }
        let mut body = column![head].spacing(6);
        if self.keeping_fx.as_ref().is_some_and(|k| k.0 == of) {
            body = body.push(self.fx_name(Some(&d.kind)));
        }
        // what the device shows: a curve, a spectrum, a pitch, a meter
        match d.kind.as_str() {
            "eq4" => {
                body = body.push(
                    iced::widget::canvas(EqCurve {
                        params: &d.params,
                        rate: self.rate as f32,
                        spectrum: &[],
                        color: col,
                    })
                    .width(Fill)
                    .height(90),
                )
            }
            "spectrum" => {
                body = body.push(
                    iced::widget::canvas(EqCurve {
                        params: &[],
                        rate: self.rate as f32,
                        spectrum: &self.spectrum,
                        color: col,
                    })
                    .width(Fill)
                    .height(150),
                )
            }
            "tuner" => {
                let (note, cents, hz) = match &self.tuner {
                    Some((hz, n, c)) => (n.clone(), *c, *hz),
                    None => ("-".into(), 0.0, 0.0),
                };
                body = body.push(
                    column![
                        text(note).size(40).font(SANS).color(if cents.abs() < 5.0 { MINT() } else { AMBER() }),
                        text(format!("{cents:+.0} cents  ·  {hz:.1} Hz")).size(12).font(MONO).color(DIM()),
                    ]
                    .align_x(Alignment::Center)
                    .width(Fill),
                );
            }
            "looper" => body = body.push(looper_face(id, col)),
            "outside" => {
                let fresh = d.params.get(4).is_some_and(|ms| *ms == 0.0);
                body = body.push(small("Line it up", fresh, AMBER(), Message::LineUpBox(id)));
                if self.output.is_some() && self.out_channels < 4 {
                    body = body.push(
                        text("Your sound card has only two outputs, and this needs two more to send by")
                            .size(11)
                            .font(SANS)
                            .color(AMBER()),
                    );
                }
            }
            "loudness" => {
                body = body.push(
                    column![
                        text(format!("{:.1}", self.tap_lufs)).size(34).font(MONO).color(MINT()),
                        text("LUFS short-term").size(11).font(SANS).color(DIM())
                    ]
                    .align_x(Alignment::Center)
                    .width(Fill),
                );
            }
            _ => {}
        }
        if spec.sidechain {
            let (what, none) =
                if d.kind == "vocoder" { ("Sings with", "Its own robot") } else { ("Listens to", "Itself") };
            let mut srcs: Vec<String> = vec![none.into()];
            srcs.extend(self.set.tracks.iter().filter(|x| x.id != tid).map(|x| x.name.clone()));
            let cur = d.sidechain.and_then(|s| self.set.track(s)).map(|x| x.name.clone()).or(Some(none.into()));
            body = body.push(
                row![
                    text(what).size(11).font(SANS).color(DIM()),
                    pick_list(srcs, cur, move |n| Message::Sidechain(id, n))
                        .named("Listens to")
                        .text_size(11)
                        .padding([4, 6])
                        .style(picker),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        if spec.sidechain || d.kind == "limiter" {
            let watched = self.track == Some(tid);
            let _ = watched;
        }
        let mut grid = column![].spacing(2);
        let per = if visible.len() > 8 { 5 } else { 4 };
        // (an equalizer's bands a row each, under what isn't a band's)
        let mut rows: Vec<Vec<(usize, &ParamSpec)>> = visible.chunks(per).map(|c| c.to_vec()).collect();
        if d.kind == "eq4" {
            let mut groups: Vec<&str> = vec![""];
            for (_, p) in &visible {
                if !groups.contains(&p.group.as_str()) {
                    groups.push(&p.group);
                }
            }
            rows = groups.iter().map(|g| visible.iter().filter(|(_, p)| p.group == *g).copied().collect()).collect();
        }
        for chunk in &rows {
            let mut r = row![].spacing(2);
            if let Some(band) = chunk.first().and_then(|(_, p)| p.group.strip_prefix("Band ")) {
                r = r.push(container(text(band.to_string()).size(12).font(SANS).color(DIM())).padding([18, 2]));
            }
            for (i, p) in chunk {
                let i = *i;
                let menu = Message::KnobMenu(
                    tid,
                    Target::Device { device: id, param: i },
                    super::tips::plain(&p.label).into(),
                    p.def,
                );
                r = r.push(self.knob_with(
                    p,
                    d.params.get(i).copied().unwrap_or(p.def),
                    col,
                    automated.contains(&i),
                    crate::devices::instead(d, i),
                    Some(menu),
                    move |x| Message::DeviceParam(id, i, x),
                ));
            }
            grid = grid.push(r);
        }
        if !visible.is_empty() {
            body = body.push(scrollable(grid).height(Length::Fixed((KNOB_H + 2.0) * rows.len().min(3) as f32)));
        }
        self.effect_card(body.into(), &d.kind)
    }

    /// Settings to choose from: one's own, then the ready-made.
    fn fx_picker<'a>(&self, of: super::FxOf, kind: Option<&str>, words: &'a str) -> Element<'a, Message> {
        const SAVE: &str = "Save these settings…";
        let mut names = crate::presets::mine(kind);
        match kind {
            Some(k) => names.extend(crate::presets::ready(k).map(String::from)),
            None => names.extend(crate::presets::CHAINS.iter().map(|c| c.0.to_string())),
        }
        let mut seen = std::collections::HashSet::new();
        names.retain(|n| seen.insert(n.clone()));
        if kind.is_some() {
            names.push(SAVE.into());
        }
        // (it opens upwards: a list shorter than its room would hang in the air)
        let room = (names.len() as f32 * 16.5 + 2.0).min(260.0);
        let pick =
            pick_list(
                names,
                None::<String>,
                move |n| {
                    if n == SAVE { Message::KeepFx(Some(of)) } else { Message::UseFx(of, n) }
                },
            )
            .named("Saved effects")
            .placeholder(words)
            .text_size(11)
            .padding([4, 6])
            .menu_height(room)
            .width(if kind.is_some() { 84 } else { 128 })
            .style(picker);
        let about = if kind.is_some() {
            "Ready-made settings, and yours"
        } else {
            "Several effects set up to work together: a clear voice, bigger drums, a worn cassette"
        };
        tip(pick, about, "", Position::Bottom)
    }

    /// Where effect settings are given a name.
    fn fx_name(&self, kind: Option<&str>) -> Element<'_, Message> {
        let name = self.keeping_fx.as_ref().map_or("", |k| k.1.as_str());
        let there = crate::presets::exists(kind, name);
        let mut r = row![
            text_input("Name it", name)
                .id("keep-fx")
                .on_input(Message::KeepFxName)
                .on_submit(Message::KeepFxAs)
                .on_escape(Message::Dismiss)
                .size(12)
                .padding([4, 6])
                .width(Fill)
                .style(field),
            small(if there { "Replace" } else { "Save" }, true, MINT(), Message::KeepFxAs),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        if there {
            r = r.push(small("Delete", false, ROSE(), Message::ForgetFx));
        }
        r.push(small("Cancel", false, VIOLET(), Message::KeepFx(None))).into()
    }

    fn editor_tab(&self) -> Element<'_, Message> {
        let Some((t, c)) = self.open_clip() else {
            // what can be done about it, for the track that's chosen
            let t = self.track.and_then(|t| self.set.track(t));
            if let Some(t) = t.filter(|t| {
                t.kind == Kind::Audio && t.clips.is_empty() && t.slots.is_empty() && self.set.behind(t).is_none()
            }) {
                let way = |what, on, m, words| {
                    row![small(what, on, ROSE(), m), note(words)].spacing(10).align_y(Alignment::Center)
                };
                return container(
                    column![
                        text(format!("{} has nothing on it yet", t.name)).size(15).font(SANS).color(TEXT()),
                        way(
                            "Record now",
                            false,
                            Message::Record,
                            if self.set.count_in > 0 {
                                "Starts after a count. Press Stop when you're done"
                            } else {
                                "Starts at once. Press Stop when you're done"
                            },
                        ),
                        way("Sound file\u{2026}", false, Message::ImportAudio, "Bring in a recording you have"),
                    ]
                    .spacing(12),
                )
                .padding(20)
                .into();
            }
            let Some(t) = t.filter(|t| t.kind == Kind::Instrument && t.hears.is_none()) else {
                return container(super::tips::empty(
                    "No clip open",
                    "Double-click a clip to edit what's in it, or an empty stretch of a track to make one.",
                ))
                .padding(20)
                .into();
            };
            if let Some(c) = t.clips.first().or(t.slots.first().map(|s| &s.clip)) {
                return container(
                    column![
                        super::tips::empty("No clip open", "Double-click any clip to see its notes and change them."),
                        small("Open this track's first clip", false, MINT(), Message::OpenClip(c.id)),
                    ]
                    .spacing(12),
                )
                .padding(20)
                .into();
            }
            let start = crate::time::bar_of(&self.set, self.playhead.max(0.0)).1;
            // (on the page of squares, into one of those)
            let add = match self.view {
                super::View::Clips => Message::GridAdd(t.id, 0),
                _ => Message::CreateClip { track: t.id, start },
            };
            let way = |what, m, words| {
                row![small(what, false, MINT(), m), note(words)].spacing(10).align_y(Alignment::Center)
            };
            return container(
                column![
                    text(format!("{} has nothing to play yet", t.name)).size(15).font(SANS).color(TEXT()),
                    way(ready_made(t), Message::ReadyMade(t.id), "Ready-made, to play and change"),
                    way("+ Add a clip", add, "Empty, to click notes into"),
                    way("Play it yourself", Message::TogglePiano, "The letters on your keyboard become its keys"),
                ]
                .spacing(12),
            )
            .padding(20)
            .into();
        };
        let col = c.color.map(track_color).unwrap_or(track_color(t.color));
        // (in a small window the tools are close together)
        let close = self.size.0 < 1240.0;
        let name = text_input("", &c.name)
            .named("Clip name")
            .on_input(Message::RenameClip)
            .on_submit(Message::Released)
            .on_escape(Message::NameBack)
            .size(13)
            .font(SANS)
            .padding([4, 7])
            .width(if close { 104 } else { 130 })
            .style(field);
        let (_, _, bar) = crate::time::bar_of(&self.set, c.start);
        // round and round while it's worked on (in the grid it goes round by itself)
        let on = self.clip_loops();
        let around = self.can_loop(c.id).then(|| {
            row![
                small(
                    match on {
                        Some(_) => "Stop looping",
                        // (what's picked, if something is)
                        None if self.part_to_loop().is_some() => "Loop this part",
                        None => "Loop it",
                    },
                    on.is_some(),
                    MINT(),
                    Message::LoopClip
                ),
                on.map(|(_, alone)| small("Alone", alone, MINT(), Message::LoopAlone)),
            ]
            .spacing(4)
        });
        let length = row![
            (!close).then(|| text("Length").size(11).font(SANS).color(DIM())),
            small("-", false, VIOLET(), Message::ClipBars(-1)),
            text(match c.looped {
                Some(l) => bars((l.end - l.start) / bar),
                None => bars(c.length / bar),
            })
            .size(12)
            .font(MONO),
            small("+", false, VIOLET(), Message::ClipBars(1)),
            small("Repeat", c.looped.is_some(), MINT(), Message::ClipLoop),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        // its copies elsewhere stay as they were, till they're asked to follow
        let behind = match self.behind_it().len() {
            0 => None,
            1 => Some(small("Change the other one to match", true, MINT(), Message::MatchTwins)),
            n => Some(small(format!("Change the other {n} to match"), true, MINT(), Message::MatchTwins)),
        };
        if let Some(p) = &c.audio {
            let warp_on = p.warp.is_some();
            let tools = row![
                container(Space::new()).width(10).height(10).style(fill(col)),
                name,
                around,
                length,
                behind,
                Space::new().width(Fill),
                small("Close", false, VIOLET(), Message::CloseEditor),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            let sound = self.set.sound(p.sound).map(|s| s.name.clone()).unwrap_or_default();
            let frames = self.pool.sounds.get(&p.sound).map(|a| a.frames).unwrap_or(0);
            let label = |s| text(s).size(11).font(SANS).color(DIM()).width(70);
            let said = |s: String| text(s).size(11).font(SANS).width(80);
            let beats = |b: f64| match b {
                b if b < 0.01 => "None".to_string(),
                b if (b - 1.0).abs() < 0.01 => "1 beat".into(),
                b => format!("{} beats", (b * 100.0).round() / 100.0),
            };
            let mut stretch = row![
                label("Speed"),
                small("Follow the song", warp_on, MINT(), Message::ClipWarp),
                (!warp_on).then(|| text("At its own speed now").size(11).font(SANS).color(DIM())),
            ];
            if warp_on {
                let kind = pick_list(crate::model::Stretch::ALL, Some(p.stretch), Message::ClipStretch)
                    .named("Stretched as")
                    .text_size(11)
                    .padding([4, 7])
                    .style(picker);
                stretch = stretch.push(text("Stretch it as").size(11).font(SANS).color(DIM()));
                stretch = stretch.push(tip(
                    kind,
                    "What's in it, so it's stretched to suit. As a tape, its pitch moves with its speed",
                    "",
                    Position::Top,
                ));
                if p.pins.is_empty() {
                    stretch = stretch.push(text("Its tempo").size(11).font(SANS).color(DIM())).push(
                        self.written("warp".into(), "Its tempo", &self.warp_text, Message::WarpBpm)
                            .size(12)
                            .width(64)
                            .padding([4, 7])
                            .style(field),
                    );
                }
            }
            stretch = stretch.push(small("Find its beats", false, AMBER(), Message::FindBeats));
            if p.pins.len() > 1 {
                stretch = stretch.push(small("Make the song follow it", false, AMBER(), Message::FollowClip));
            }
            let stretch = stretch.spacing(8).align_y(Alignment::Center);
            let mut pitch = row![label("Pitch")];
            pitch = if warp_on && p.stretch == crate::model::Stretch::Tape {
                pitch.push(text("Moves with the speed").size(11).font(SANS).color(DIM()))
            } else {
                pitch
                    .push(
                        slider(-24.0..=24.0, p.transpose, Message::ClipTranspose)
                            .named("Pitch")
                            .shows(|v| format!("{v:+.0} semitones"))
                            .step(1.0_f32)
                            .on_release(Message::Released)
                            .style(fader(col))
                            .width(200),
                    )
                    .push(said(match p.transpose.round() as i32 {
                        0 => "As it was".into(),
                        n @ (1 | -1) => format!("{n:+} semitone"),
                        n => format!("{n:+} semitones"),
                    }))
            };
            let pitch = pitch
                .push(small("Backwards", p.reverse, AMBER(), Message::ClipReverse))
                .spacing(8)
                .align_y(Alignment::Center);
            let sounding = self.pool.sounds.get(&p.sound);
            let wave = iced::widget::canvas(super::warp::Warp {
                set: &self.set,
                clip: c,
                part: p,
                sound: sounding.map(|a| a.as_ref()),
                hits: if self.hits.0 == p.sound { &self.hits.1 } else { &[] },
                rate: self.rate,
                color: col,
                marked: if c.takes.is_empty() { self.marked_in(c) } else { Some(self.part_of(c)) },
                takes: !c.takes.is_empty(),
            })
            .width(Fill)
            .height(104);
            let controls = column![
                row![
                    label("Loudness"),
                    slider(-36.0..=12.0, p.gain, Message::ClipGain)
                        .rests(0.0)
                        .named("Loudness")
                        .shows(super::say::db)
                        .step(0.1_f32)
                        .on_release(Message::Released)
                        .style(fader(col))
                        .width(200),
                    said(if p.gain.abs() < 0.05 { "As it was".into() } else { format!("{:+.1} dB", p.gain) }),
                    small("As loud as it goes", false, MINT(), Message::Normalize),
                    Space::new().width(16),
                    text("Cut it up").size(11).font(SANS).color(DIM()),
                    small("At each hit", false, AMBER(), Message::SliceTransients),
                    small("On every beat", false, AMBER(), Message::SliceEvery(1.0)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                row![
                    label("Fade in"),
                    slider(0.0..=8.0, p.fade_in as f32, |v| Message::ClipFadeIn(v as f64))
                        .rests(0.0)
                        .named("Fade in")
                        .shows(|v| format!("{v:.2} beats"))
                        .step(0.0625)
                        .on_release(Message::Released)
                        .style(fader(col))
                        .width(200),
                    said(beats(p.fade_in)),
                    text("Fade out").size(11).font(SANS).color(DIM()),
                    slider(0.0..=8.0, p.fade_out as f32, |v| Message::ClipFadeOut(v as f64))
                        .rests(0.0)
                        .named("Fade out")
                        .shows(|v| format!("{v:.2} beats"))
                        .step(0.0625)
                        .on_release(Message::Released)
                        .style(fader(col))
                        .width(200),
                    said(beats(p.fade_out)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                stretch,
                pitch,
                text(match p.offset {
                    o if o < 0.01 => format!("From {sound}, {:.1} seconds long", frames as f64 / self.rate),
                    o => format!("From {sound}, {:.1} seconds long, starting {o:.1} in", frames as f64 / self.rate),
                })
                .size(11)
                .font(SANS)
                .color(DIM()),
            ]
            .spacing(10);
            let hint = match p.pins.len() {
                0 => "Off the beat somewhere? Double-click the wave there, and drag the pin to where it belongs",
                _ => "Drag a pin to the beat it belongs on. Double-click one to take it out",
            };
            let wave = column![wave, text(hint).size(11).font(SANS).color(DIM())].spacing(4);
            // (which take it is comes before anything done to it; and in a low window the rest scrolls)
            let controls = scrollable(controls.width(Fill)).height(Fill);
            return container(
                column![tools, self.takes_row(c).or_else(|| self.cut_row(c)), wave, controls].spacing(10),
            )
            .padding(12)
            .into();
        }
        let grids: &[(&str, f64)] =
            &[("1/4", 1.0), ("1/8", 0.5), ("1/8T", 1.0 / 3.0), ("1/16", 0.25), ("1/16T", 1.0 / 6.0), ("1/32", 0.125)];
        let gnames: Vec<String> = grids.iter().map(|g| format!("Snap to {}", g.0)).collect();
        let gcur = grids.iter().find(|g| (g.1 - self.grid).abs() < 1e-9).map(|g| format!("Snap to {}", g.0));
        let roots: Vec<String> =
            ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"].iter().map(|s| s.to_string()).collect();
        // (the key matters once there's a scale: they're one choice till then)
        let song =
            self.song_key().map(|(r, i)| format!("In {} {}", roots[r as usize], roll::SCALES[i].0.to_lowercase()));
        let mut kinds: Vec<String> = song.iter().cloned().collect();
        kinds.push("Any notes".into());
        kinds.extend(roll::SCALES.iter().map(|s| s.0.to_string()));
        let root = self.scale.map(|s| roots[s.0 as usize].clone());
        let own = song.filter(|_| !self.any_notes).unwrap_or("Any notes".into());
        let kind = Some(self.scale.map(|s| roll::SCALES[s.1].0.to_string()).unwrap_or(own));
        let drums = self.on_drum_grid();
        // (what can be done to the notes is a menu of its own, by kind)
        let change = small("Change the notes\u{2026}", false, MINT(), Message::NotesMenu);
        // the clips open along with it: a press goes to one, wherever its notes are
        let with = self.edited();
        let with = (with.len() > 1).then(|| {
            let mut r = row![text("Along with").size(11).font(SANS).color(DIM())].spacing(4).align_y(Alignment::Center);
            for (t, x) in with.iter().filter(|x| **x != c.id).filter_map(|x| self.set.clip(*x)).take(4) {
                let col = x.color.map(track_color).unwrap_or(track_color(t.color));
                let name: String = x.name.chars().take(14).collect();
                r = r.push(small(name, true, col, Message::OpenClip(x.id)));
            }
            r
        });
        let (strips, strip) = self.strips_for(t, c);
        let quantize = small("Tidy timing", false, VIOLET(), Message::Quantize);
        let pitch_tools: Element<_> = if drums {
            row![quantize, change].spacing(8).into()
        } else {
            row![
                quantize,
                change,
                self.scale.map(|_| tip(
                    pick_list(roots, root, Message::ScaleRoot)
                        .named("Key")
                        .placeholder("Key")
                        .text_size(11)
                        .padding([4, 7])
                        .style(picker),
                    "The song's key: its notes are lit in the editor",
                    "",
                    Position::Top
                )),
                tip(
                    pick_list(kinds, kind, Message::ScaleKind)
                        .named("Scale")
                        .text_size(11)
                        .padding([4, 7])
                        .style(picker),
                    "Which notes are lit: those that go with the rest of your song, or a scale you pick",
                    "",
                    Position::Top
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        };
        // what comes and goes: in a small window, it's a line of its own, for the rest to stay as they were
        // (the first two are in the menu, and here while they're on, to be seen and turned off)
        let some = self.step.is_some() || self.clip_wish || with.is_some() || behind.is_some();
        let extra = some.then(|| {
            row![
                self.step.map(|_| small("Step by step", true, MINT(), Message::StepInput)),
                self.clip_wish.then(|| small("As code", true, VIOLET(), Message::ClipWish)),
                with,
                behind,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        });
        let (beside, under) = if self.size.0 < 1400.0 { (None, extra) } else { (extra, None) };
        let tools = row![
            container(Space::new()).width(10).height(10).style(fill(col)),
            name,
            around,
            length,
            tip(
                pick_list(gnames, gcur, move |n| Message::Grid(
                    grids.iter().find(|g| n.ends_with(&format!(" {}", g.0))).map(|g| g.1).unwrap_or(0.25)
                )).named("Grid")
                .text_size(11)
                .padding([4, 7])
                .style(picker),
                "How finely the bar is divided",
                "",
                Position::Top
            ),
            pitch_tools,
            tip(
                pick_list(strips, Some(strip), |s| match s.of {
                    Ok(u) => Message::Under(u),
                    Err(t) => Message::Carry(t),
                }).named("Strip under the notes")
                    .menu_height(420)
                    .text_size(11)
                    .padding([4, 7])
                    .style(picker),
                "What the strip under the notes shows and draws: how hard they're played, bends, or any of the track's controls",
                "",
                Position::Top
            ),
            beside,
            Space::new().width(Fill),
            small("Close", false, VIOLET(), Message::CloseEditor),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let pads = matches!(t.instrument, crate::model::Instrument::Kit { .. }).then(crate::instrument::kit_pads);
        let playhead = (self.playhead >= c.start && self.playhead < c.start + c.length)
            .then(|| c.content_at(self.playhead - c.start));
        let roll = iced::widget::canvas(roll::Roll {
            clip: c,
            color: col,
            top: self.top,
            selected: &self.notes,
            pads,
            beats_per_bar: self.set.beats_per_bar,
            playhead,
            recording: self.recording && t.arm,
            round: self.goes_round(c),
            grid: self.grid,
            scale: self.key_now().map(|(r, i)| (r, roll::SCALES[i].1)),
            step: self.step,
            under: self.under_now(c),
            // (till there are as many notes as those: then there's a line, whoever's it is)
            try_these: if self.helping()
                && c.notes.len() < roll::FIRST_BASS.len()
                && !matches!(t.instrument, crate::model::Instrument::Kit { .. })
            {
                roll::FIRST_BASS
            } else {
                &[]
            },
            others: self
                .edited()
                .into_iter()
                .filter(|x| *x != c.id)
                .filter_map(|x| self.set.clip(x))
                .map(|(t, x)| (x, x.color.map(track_color).unwrap_or(track_color(t.color)), x.start - c.start))
                .collect(),
            under_name: self.strip_name(t, c, self.under_now(c)),
        })
        .width(Fill)
        .height(Fill);
        let roll = super::say::many("Notes", roll, move |a| self.note_words(c, a));
        let tools = if pads.is_some() {
            tools.push(small(
                if self.drum_grid { "Piano roll" } else { "Drum squares" },
                false,
                AMBER(),
                Message::DrumView,
            ))
        } else {
            tools
        };
        let mut body = column![container(tools).padding([6, 10])];
        if let Some(u) = under {
            body = body.push(container(u).padding(iced::Padding::ZERO.horizontal(10).bottom(6)));
        }
        if let Some(l) = self.launch_line(c.id) {
            body = body.push(l);
        }
        if let Some(tk) = self.takes_row(c) {
            body = body.push(container(tk).padding([0, 10]));
        }
        if self.clip_wish {
            body = body.push(
                container(
                    row![
                        super::say::page(
                            "This clip's notes as Wish",
                            &self.clip_code,
                            iced::widget::text_editor(&self.clip_code)
                                .on_action(Message::ClipCode)
                                .font(MONO)
                                .size(12)
                                .height(96),
                        ),
                        column![
                            small("Write the notes", true, MINT(), Message::ClipRun(false)),
                            small("Again", false, VIOLET(), Message::ClipRun(true)),
                        ]
                        .spacing(4),
                    ]
                    .spacing(8),
                )
                .padding([0, 10]),
            );
        }
        match pads {
            Some(_) if self.drum_grid => body
                .push(
                    container(
                        iced::widget::canvas(super::grid::Grid {
                            hit: self.hit,
                            clip: c,
                            pads: self.drums_shown(t),
                            step: self.grid,
                            color: col,
                            beats_per_bar: self.set.beats_per_bar,
                            playhead,
                            other: self
                                .set
                                .layers(t.id)
                                .filter_map(|l| l.hears.filter(|h| h.instead).map(|h| (h, l.name.clone())))
                                .flat_map(|(h, n)| (h.low..=h.high.min(127)).map(move |k| (k, n.clone())))
                                .collect(),
                            first: self.helping(),
                            can_round: self.can_loop(c.id),
                            round: self.goes_round(c),
                        })
                        .width(Fill)
                        .height(Fill),
                    )
                    .padding([0, 10]),
                )
                .push(
                    container(
                        row![
                            text("A click makes").size(12).font(SANS).color(DIM()),
                            small("A hit", self.hit == Hit::Plain, col, Message::GridHit(Hit::Plain)),
                            small("A loud one", self.hit == Hit::Loud, col, Message::GridHit(Hit::Loud)),
                            small("A quick double", self.hit == Hit::Double, col, Message::GridHit(Hit::Double)),
                            small(
                                "One that plays sometimes",
                                self.hit == Hit::Sometimes,
                                col,
                                Message::GridHit(Hit::Sometimes)
                            ),
                            Space::new().width(Fill),
                            small(
                                if self.all_drums { "Fewer drums" } else { "All 16 drums" },
                                false,
                                VIOLET(),
                                Message::AllDrums(!self.all_drums)
                            ),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([4, 10]),
                )
                .into(),
            _ => body.push(roll).into(),
        }
    }

    /// What's marked in a recording's wave.
    pub(super) fn marked_in(&self, c: &crate::model::Clip) -> Option<(f64, f64)> {
        self.part.filter(|p| p.0 == c.id).map(|p| p.1)
    }

    /// What can be done with a stretch of a recording: a cough, or a line gone wrong.
    fn cut_row<'a>(&'a self, c: &'a crate::model::Clip) -> Option<Element<'a, Message>> {
        if c.audio.is_none() || c.looped.is_some() {
            return None;
        }
        let word = |w: String| text(w).size(11).font(SANS).color(DIM());
        let Some((a, b)) = self.marked_in(c) else {
            // (as high as the buttons, so that the wave stays put as it's marked)
            let how = word("To take out a mistake, drag across it in the wave".into());
            return Some(container(how).center_y(Length::Fixed(24.0)).into());
        };
        let secs = self.set.seconds(b) - self.set.seconds(a);
        Some(
            row![
                word(format!("{secs:.1} seconds marked")),
                small("Take it out", true, MINT(), Message::CutMarked(false)),
                small("Take it out and close the gap", false, MINT(), Message::CutMarked(true)),
            ]
            .spacing(8)
            .height(24)
            .align_y(Alignment::Center)
            .into(),
        )
    }

    /// The part of a clip another take can be put in, in the song's beats: what's marked in its
    /// wave, or else what the loop's over.
    pub(super) fn part_of(&self, c: &crate::model::Clip) -> (f64, f64) {
        let (a, b) = match self.part {
            Some((id, p)) if id == c.id => p,
            _ => (self.set.loop_start, self.set.loop_end),
        };
        (a.max(c.start), b.min(c.start + c.length))
    }

    /// A clip's takes: which plays, and taking only a stretch from one.
    fn takes_row<'a>(&'a self, c: &'a crate::model::Clip) -> Option<Element<'a, Message>> {
        if c.takes.is_empty() {
            return None;
        }
        let word = |w: String| text(w).size(11).font(SANS).color(DIM());
        let mut r = row![word("Which take plays".into())].spacing(4).align_y(Alignment::Center);
        for (i, t) in c.takes.iter().enumerate() {
            r = r.push(small(&t.name, c.playing() == Some(i), MINT(), Message::UseTake(i)));
        }
        // a stretch of it can come from another: the one marked, if that's not all of it
        let (from, to) = self.part_of(c);
        let all = from <= c.start + 1e-6 && to >= c.start + c.length - 1e-6;
        r = r.push(Space::new().width(16));
        if all || to <= from + 1e-6 {
            return Some(
                r.push(word(
                    match c.audio {
                        Some(_) => "To change only part of it, drag across that part of the wave",
                        None => "To change only part of it, drag the loop bar at the top over that part",
                    }
                    .into(),
                ))
                .into(),
            );
        }
        r = r.push(word(format!("Only in {}, use", stretch(&self.set, from, to))));
        for (i, t) in c.takes.iter().enumerate() {
            r = r.push(small(&t.name, false, AMBER(), Message::CompTake(i)));
        }
        Some(r.into())
    }

    fn song_tab(&self) -> Element<'_, Message> {
        let mut tempos = column![
            row![
                text("Speed").size(11).font(SANS).color(DIM()).width(Fill),
                small("+ Change here", false, AMBER(), Message::AddTempo)
            ]
            .align_y(Alignment::Center),
            note("To speed up or slow down part-way: click there on the ruler, then press + Change here."),
            text(format!("From the start: {:.1} BPM", self.set.tempo)).size(12).font(SANS),
        ]
        .spacing(6);
        for (i, c) in self.set.tempo_changes.iter().enumerate() {
            let bpm = format!("{:.1}", c.bpm);
            let beat = crate::time::said(&self.set, c.beat);
            let (b2, t2) = (beat.clone(), bpm.clone());
            tempos = tempos.push(
                row![
                    text("From bar").size(11).font(SANS).color(DIM()),
                    self.written(format!("tempo bar {i}"), "From bar", &beat, |v| Message::TempoAt(i, v, t2.clone()))
                        .size(12)
                        .width(60)
                        .padding([2, 4])
                        .style(field),
                    self.written(format!("tempo {i}"), "Tempo from there", &bpm, |v| Message::TempoAt(
                        i,
                        b2.clone(),
                        v
                    ))
                    .size(12)
                    .width(60)
                    .padding([2, 4])
                    .style(field),
                    text("BPM").size(11).font(SANS).color(DIM()),
                    small("Gradually", c.smooth, MINT(), Message::TempoSmooth(i)),
                    small("x", false, ROSE(), Message::RemoveTempo(i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let bpb: Vec<String> = (1..=12).map(|n| format!("{n}/4")).collect();
        let mut meters = column![
            row![
                text("Beats in a bar").size(11).font(SANS).color(DIM()).width(Fill),
                small("+ Change here", false, BLUE(), Message::AddMeter)
            ]
            .align_y(Alignment::Center),
            note("The time signature. Most songs are in 4/4, and a waltz is in 3/4."),
            row![
                text("From the start").size(12).font(SANS),
                pick_list(bpb, Some(format!("{}/4", self.set.beats_per_bar)), |s: String| Message::BeatsPerBar(
                    s.split('/').next().and_then(|n| n.parse().ok()).unwrap_or(4)
                ))
                .named("Time signature")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6);
        for (i, m) in self.set.meters.iter().enumerate() {
            let (bar, num, den) = (format!("{}", m.bar + 1), format!("{}", m.num), format!("{}", m.den));
            let (b1, n1, d1) = (bar.clone(), num.clone(), den.clone());
            let (b2, n2, d2) = (bar.clone(), num.clone(), den.clone());
            meters = meters.push(
                row![
                    text("bar").size(11).font(SANS).color(DIM()),
                    self.written(format!("meter bar {i}"), "Bar", &bar, |v| Message::MeterAt(
                        i,
                        v,
                        n1.clone(),
                        d1.clone()
                    ))
                    .size(12)
                    .width(44)
                    .padding([2, 4])
                    .style(field),
                    self.written(format!("meter {i}"), "Beats in a bar", &num, |v| Message::MeterAt(
                        i,
                        b1.clone(),
                        v,
                        d2.clone()
                    ))
                    .size(12)
                    .width(36)
                    .padding([2, 4])
                    .style(field),
                    text("/").size(12),
                    self.written(format!("meter of {i}"), "Kind of beat", &den, |v| Message::MeterAt(
                        i,
                        b2.clone(),
                        n2.clone(),
                        v
                    ))
                    .size(12)
                    .width(36)
                    .padding([2, 4])
                    .style(field),
                    small("x", false, ROSE(), Message::RemoveMeter(i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let mut markers = column![
            row![
                text("Parts of the song").size(11).font(SANS).color(DIM()).width(Fill),
                small("+ Name a part here", false, MINT(), Message::AddMarker(self.playhead))
            ]
            .align_y(Alignment::Center),
            note("Name the verse or the chorus, and jump to it here or on the Stage."),
            self.a_loop().then(|| {
                row![
                    small("Make it a song", false, MINT(), Message::MakeSong),
                    note("Lays your loop out with a start, a main part, a break and an end."),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            }),
        ]
        .spacing(6);
        for (i, m) in self.set.markers.iter().enumerate() {
            let (bar, beat, _) = crate::time::position(&self.set, m.beat);
            markers = markers.push(
                row![
                    small("Play", false, MINT(), Message::Launch(i)),
                    text(if beat == 1 { format!("bar {bar}") } else { format!("bar {bar}.{beat}") })
                        .size(11)
                        .font(MONO)
                        .color(DIM())
                        .width(64),
                    text_input("", &m.name)
                        .named("Part name")
                        .id(super::part_box(i))
                        .on_input(move |v| Message::RenameMarker(i, v))
                        .on_submit(Message::Released)
                        .on_escape(Message::NameBack)
                        .size(12)
                        .width(150)
                        .padding([2, 4])
                        .style(field),
                    small("x", false, ROSE(), Message::RemoveMarker(i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        markers = markers.push(
            row![
                text("Saved mixes").size(11).font(SANS).color(DIM()).width(Fill),
                small("+ Save this mix", false, VIOLET(), Message::SnapshotTake)
            ]
            .align_y(Alignment::Center),
        );
        markers = markers.push(note("Every fader and effect as it is now, to come back to."));
        for (i, m) in self.set.snapshots.iter().enumerate() {
            markers = markers.push(
                row![
                    small("Use", false, VIOLET(), Message::SnapshotLaunch(i)),
                    text_input("", &m.name)
                        .named("Mix name")
                        .on_input(move |v| Message::SnapshotRename(i, v))
                        .on_submit(Message::Released)
                        .on_escape(Message::NameBack)
                        .size(12)
                        .width(Fill)
                        .padding([2, 4])
                        .style(field),
                    small("x", false, ROSE(), Message::SnapshotRemove(i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let counts: Vec<String> = ["Off", "1 bar", "2 bars", "4 bars"].iter().map(|s| s.to_string()).collect();
        let cur = Some(match self.set.count_in {
            0 => "Off".to_string(),
            1 => "1 bar".to_string(),
            n => format!("{n} bars"),
        });
        const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
        let mut tunings = vec![super::USUAL.to_string()];
        tunings.extend(crate::tuning::BUILT_IN.iter().map(|t| t.0.to_string()));
        let tuning = self.set.tuning.as_ref().map_or(super::USUAL.to_string(), |t| t.name.clone());
        if !tunings.contains(&tuning) {
            tunings.push(tuning.clone());
        }
        tunings.push(super::SCALA.into());
        let feel = column![
            text("Feel and recording").size(11).font(SANS).color(DIM()),
            self.song_key_name().map(|key| {
                row![
                    text("Key").size(12).font(SANS).width(80),
                    small("Lower", false, MINT(), Message::ShiftSong(-1)),
                    text(key).size(12).font(SANS).width(56).align_x(Alignment::Center),
                    small("Higher", false, MINT(), Message::ShiftSong(1)),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
            }),
            crate::edit::left_behind_key(&self.set).then(|| {
                row![Space::new().width(80), small("Recordings too", true, MINT(), Message::ShiftSung)].spacing(4)
            }),
            row![
                text("Swing").size(12).font(SANS).width(80),
                slider(0.0..=1.0, self.set.swing, Message::Swing)
                    .rests(0.0)
                    .named("Swing")
                    .shows(super::say::percent)
                    .step(0.01_f32)
                    .on_release(Message::Released)
                    .style(fader(AMBER()))
                    .width(160),
                text(format!("{:.0}%", self.set.swing * 100.0)).size(11).font(MONO),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Count-in").size(12).font(SANS).width(80),
                pick_list(counts, cur, |s: String| Message::CountIn(
                    s.chars().next().and_then(|c| c.to_digit(10)).unwrap_or(0)
                ))
                .named("Count-in")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Tuning").size(12).font(SANS).width(80),
                pick_list(tunings, Some(tuning), Message::Tuning)
                    .named("Tuning")
                    .text_size(12)
                    .padding([4, 7])
                    .width(210)
                    .style(picker),
                self.set.tuning.as_ref().map(|t| {
                    pick_list(NOTES, Some(NOTES[(t.root % 12) as usize]), |n| {
                        Message::TuningRoot(NOTES.iter().position(|x| *x == n).unwrap_or(0) as u8)
                    })
                    .named("Tuned from")
                    .text_size(12)
                    .padding([4, 7])
                    .style(picker)
                }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Knob moves").size(12).font(SANS).width(80),
                pick_list(super::AutoMode::ALL.map(|m| m.words()), Some(self.auto_mode.words()), |w| Message::AutoSet(
                    super::AutoMode::ALL.into_iter().find(|m| m.words() == w).unwrap_or(super::AutoMode::Read)
                ))
                .named("Knob moves")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Record").size(12).font(SANS).width(80),
                pick_list(RECORD, Some(RECORD[self.set.punch as usize]), |w| Message::PunchSet(w == RECORD[1]))
                    .named("Record")
                    .text_size(12)
                    .padding([4, 7])
                    .style(picker),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(8);
        row![section(tempos), section(meters), section(markers), section(feel)].spacing(4).into()
    }

    fn script_tab(&self) -> Element<'_, Message> {
        let tools = row![
            text("Wish").size(11).font(SANS).color(VIOLET()),
            small("Run", false, MINT(), Message::ScriptRun),
            small("Stop loops", false, ROSE(), Message::ScriptStop),
            small("Turn into clips", false, AMBER(), Message::ScriptBake),
            text(if self.loops.is_empty() {
                "Nothing's playing from it".to_string()
            } else {
                format!("Playing: {}", self.loops.join(", "))
            })
            .size(11)
            .font(SANS)
            .color(DIM()),
            // (what gives way where there's little room is this, and not the buttons)
            text(format!("{} runs it, too", super::tips::keys("Cmd+Enter")))
                .size(11)
                .font(SANS)
                .color(DIM())
                .width(Fill)
                .align_x(Alignment::End),
            small("Open…", false, VIOLET(), Message::WishOpen),
            small("Save as .wish…", false, VIOLET(), Message::SaveWish(self.editor.text())),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let editor = iced::widget::text_editor(&self.editor)
            .on_action(Message::ScriptEdit)
            .font(MONO)
            .size(13)
            .height(Fill)
            .padding(10)
            .style(|_, _| iced::widget::text_editor::Style {
                background: iced::Background::Color(color(0x090b10)),
                border: iced::Border { color: LINE(), width: 1.0, radius: 6.0.into() },
                placeholder: DIM(),
                value: TEXT(),
                selection: alpha(VIOLET(), 0.35),
            });
        let editor = super::say::page("The song's Wish script", &self.editor, editor);
        let mut log = column![].spacing(2);
        for l in self.script_log.iter().rev().take(60).collect::<Vec<_>>().into_iter().rev() {
            let c = if l.starts_with('>') {
                VIOLET()
            } else if l.contains("error") || l.contains(':') && l.contains("script") {
                ROSE()
            } else {
                TEXT()
            };
            log = log.push(text(l.clone()).size(12).font(MONO).color(c));
        }
        let console = column![
            text("Console").size(11).font(SANS).color(DIM()),
            container(scrollable(log).anchor_bottom().height(Fill))
                .padding(8)
                .height(Fill)
                .width(Fill)
                .style(fill(color(0x090b10))),
            text_input("Wish: try  host.tracks()  or  seq.stop()", &self.repl)
                .on_input(Message::ReplInput)
                .on_submit(Message::ReplRun)
                .stays()
                .font(MONO)
                .size(13)
                .padding([5, 8])
                .style(field),
        ]
        .spacing(6)
        .width(Length::FillPortion(2));
        container(row![column![tools, editor].spacing(8).width(Length::FillPortion(3)), console].spacing(10))
            .padding(10)
            .into()
    }

    /// Who the song keeps time with.
    fn time_with(&self) -> Element<'_, Message> {
        use super::With;
        use crate::together::Lead;
        let mut all = vec![With::Alone, With::Link];
        all.extend(self.wires.ports.iter().map(|p| With::Beat(p.clone())));
        if !all.contains(&self.with) {
            all.push(self.with.clone());
        }
        let says = match &self.lead {
            None => "Link joins Prismo to Live, and to apps and boxes that have it, on the same network".to_string(),
            Some(Lead::Link(l)) => match l.others() {
                0 => "Nobody else yet. Switch Link on in the other one, on the same network".into(),
                1 => "One other. When you press play, it comes in on their bar".into(),
                n => format!("{n} others. When you press play, it comes in on their bar"),
            },
            Some(Lead::Clock(c)) => {
                let c = c.lock().unwrap();
                match (c.fresh(), c.going()) {
                    (false, _) => "Nothing heard from it. Is it set to send its clock?".into(),
                    (true, false) => "It's ready. Press play on it, and the song starts".into(),
                    (true, true) => "Following it".into(),
                }
            }
        };
        column![
            line(
                "Keep time with",
                pick_list(all, Some(self.with.clone()), Message::KeepTime)
                    .named("Keep time with")
                    .text_size(12)
                    .padding([4, 8])
                    .width(260)
                    .style(picker)
                    .into(),
                "",
            ),
            text(says).size(11).font(SANS).color(if self.lead.is_some() { MINT() } else { DIM() }),
            self.net_view(),
        ]
        .spacing(6)
        .into()
    }

    /// What's plugged in that can be played, and whether it keeps time.
    fn gear_list(&self) -> Element<'_, Message> {
        if self.wires.gear.is_empty() {
            return note("Plug in a synth or a drum machine, by USB or MIDI, and it'll be listed here to play");
        }
        let mut c = column![].spacing(6);
        for p in &self.wires.gear {
            let on = self.wires.beats.contains(p);
            c = c.push(
                row![
                    text(p.clone()).size(12).font(SANS).width(260),
                    small(
                        "Play it from a track",
                        false,
                        MINT(),
                        Message::AddTrack(Kind::Instrument, crate::model::Instrument::gear(p))
                    ),
                ]
                .push(
                    crate::volts::pair(p)
                        .is_none()
                        .then(|| small("Keeps the song's time", on, AMBER(), Message::BeatTo(p.clone(), !on))),
                )
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        c.into()
    }

    /// The controllers that are known, and what each does.
    fn decks_list(&self) -> Element<'_, Message> {
        let mut v = column![].spacing(6);
        for port in self.wires.ports.iter().filter(|p| self.decks.is(p).is_some()) {
            let Some(kind) = self.decks.is(port) else { continue };
            let on = self.decks.on(port);
            let does = if on { kind.does() } else { "Left alone" };
            let b = small(if on { "On" } else { "Off" }, on, MINT(), Message::UseDeck(port.clone(), !on));
            v = v.push(line(kind.name(), b, does));
        }
        // (only where there's something it could be)
        let others: Vec<String> =
            self.wires.ports.iter().filter(|p| self.decks.is(p).is_none() && !p.contains("Through")).cloned().collect();
        if self.more_setup && !others.is_empty() {
            v = v.push(line(
                "Faders",
                pick_list(others, None::<String>, Message::FaderBox)
                    .placeholder("I have a fader box…")
                    .text_size(12)
                    .padding([4, 8])
                    .style(picker)
                    .into(),
                "For any that speaks Mackie Control",
            ));
        }
        v.into()
    }

    fn setup_tab(&self) -> Element<'_, Message> {
        use super::keyboards::{ALL, NONE};
        let mut ports: Vec<String> = vec![ALL.into(), NONE.into()];
        ports.extend(self.wires.ports.iter().cloned());
        let cur = Some(self.wires.only.clone().unwrap_or(ALL.into()));
        let playing: Vec<&str> = self.wires.open().collect();
        let wires = match &playing[..] {
            [] => "Plug in a keyboard, a pad controller or a synth, and it shows up here".to_string(),
            some => format!("Connected: {}. It plays the track you've chosen", some.join(", ")),
        };
        let files = row![
            small("New", false, VIOLET(), Message::New),
            small("Open…", false, VIOLET(), Message::Open),
            small("Save as…", false, VIOLET(), Message::SaveAs),
            small("Save with all its sounds", false, VIOLET(), Message::Collect),
        ]
        .spacing(6);
        let other = row![
            small("Bring in a sound…", false, MINT(), Message::ImportAudio),
            small("Bring in MIDI…", false, MINT(), Message::ImportMidi),
            small("Open from another DAW…", false, MINT(), Message::ImportProject),
            small("Send to another DAW…", false, AMBER(), Message::ExportProject),
            small("Notes as MIDI…", false, AMBER(), Message::ExportMidi),
            small("Tracks as WAVs…", false, AMBER(), Message::ExportStems),
        ]
        .spacing(6)
        .wrap();
        let sound = column![
            heading("Sound"),
            self.audio_choices(),
            heading("Look"),
            line(
                "Colours",
                row![
                    small("Dark", !super::style::paper(), VIOLET(), Message::Paper(false)),
                    small("Light", super::style::paper(), VIOLET(), Message::Paper(true)),
                ]
                .spacing(6)
                .into(),
                "",
            ),
            line(
                "Size",
                row![
                    small("Normal", self.big < 1.1, VIOLET(), Message::Size(1.0)),
                    small("Large", (1.1..1.3).contains(&self.big), VIOLET(), Message::Size(1.2)),
                    small("Larger", self.big >= 1.3, VIOLET(), Message::Size(1.45)),
                ]
                .spacing(6)
                .into(),
                "Words, buttons and all the rest",
            ),
            heading("Files"),
            line("Project", files.into(), ""),
            line("In and out", other.into(), ""),
            text(match &self.path {
                Some(p) => format!("Saved in {}. A backup is kept beside it, a few seconds behind you.", p.display()),
                None =>
                    "Not saved yet. A backup is kept, a few seconds behind you; the start screen can open it.".into(),
            })
            .size(11)
            .font(SANS)
            .color(DIM()),
        ]
        .spacing(9);
        let more = self.more_setup;
        let gear = column![
            heading("Keyboards and controllers"),
            row![line(
                "Play from",
                row![
                    pick_list(ports, cur, Message::MidiPort)
                        .named("Play from")
                        .text_size(12)
                        .padding([4, 8])
                        .width(260)
                        .style(picker),
                    small("Look again", false, VIOLET(), Message::MidiLook),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
                "",
            ),],
            text(wires).size(11).font(SANS).color(DIM()),
            self.bluetooth_line(),
            self.decks_list(),
            (more || self.learn_armed || self.mpe || !self.set.mappings.is_empty()).then(|| line(
                "Knobs",
                self.mappings_view(),
                ""
            )),
            (!self.wires.gear.is_empty()).then(|| heading("Your gear")),
            (!self.wires.gear.is_empty()).then(|| self.gear_list()),
            (more || self.lead.is_some()).then(|| heading("In time with others")),
            (more || self.lead.is_some()).then(|| self.time_with()),
            heading("Plugins"),
            more.then(|| line(
                "If one crashes",
                row![
                    small("It takes Prismo with it", !crate::sandbox::enabled(), VIOLET(), Message::Sandbox(false)),
                    small("Prismo restarts it", crate::sandbox::enabled(), MINT(), Message::Sandbox(true)),
                ]
                .spacing(6)
                .into(),
                "Restarting is safer and takes a little more of the computer",
            )),
            self.plugin_list(),
            small(if more { "Show less" } else { "More settings" }, more, VIOLET(), Message::MoreSetup(!more)),
        ]
        .spacing(9);
        // side by side where there's room: what it's heard through, and what's plugged in
        let body: Element<'_, Message> = if self.size.0 > 1250.0 {
            row![sound.width(Fill), gear.width(Fill)].spacing(30).into()
        } else {
            column![sound, gear].spacing(9).width(Fill).into()
        };
        let body = container(body).padding(14);
        scrollable(body).height(Fill).into()
    }

    /// The sounds a track's own menu has: those of the kind it has now, and the way to the rest.
    pub(super) fn sound_menu(&self, t: &Track) -> Vec<String> {
        let inst = &t.instrument;
        // (one of the user's own is still a bass, say, to look among)
        let label = inst.label();
        let kind = kind_of(&label).0;
        let mut v: Vec<String> = Vec::new();
        if !matches!(inst, crate::model::Instrument::Plugin { .. }) {
            v.extend(self.choices.iter().filter(|c| kind_of(c).0 == kind).cloned());
            if kind != "Mine" {
                v.extend(self.choices.iter().filter(|c| kind_of(c).0 == "Mine").cloned());
            }
        }
        v.push(MORE.into());
        v
    }

    /// The instruments the search finds, by a producer's name for one too.
    fn browse_sounds(&self) -> impl Iterator<Item = &String> {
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
    fn browse_patterns(&self) -> impl Iterator<Item = (usize, &'static crate::patterns::Pattern)> {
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
    fn browse_files(&self) -> impl Iterator<Item = &std::path::PathBuf> {
        self.picked.iter().filter_map(|i| self.samples.get(*i)).map(|f| &f.path)
    }

    /// Whether something's to be listed: on the shelf of what's starred, only that is.
    fn on_shelf(&self, key: &str) -> bool {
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

    /// Scrolls Browse's list so what's being heard is in the middle.
    pub(crate) fn show_heard(&self) -> iced::Task<Message> {
        let Some(h) = &self.heard else { return iced::Task::none() };
        let Some(i) = self.can_hear().iter().position(|x| *x == h.what) else { return iced::Task::none() };
        // (plugins are listed between the instruments and the files)
        let between = match h.what {
            Hear::File(_) if self.browse_shelf == "All" => self.found.len(),
            Hear::File(_) if self.browse_shelf == "Starred" => {
                self.found.iter().filter(|p| self.shows_star(&plugin_key(p))).count()
            }
            _ => 0,
        };
        let y = ((i + between) as f32 * 25.0 - (self.panel_h() - 60.0) / 2.0).max(0.0);
        iced::widget::operation::scroll_to("browse-list", scrollable::AbsoluteOffset { x: 0.0, y })
    }

    /// Everything to bring in: instruments and patches, plugins, sounds, scripts, sets.
    fn browse_tab(&self) -> Element<'_, Message> {
        let q = self.browse_query.to_lowercase();
        let hit = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let shelf = self.browse_shelf.as_str();
        let starred = shelf == "Starred";
        let on = |s: &str| shelf == "All" || shelf == s || starred && !["Scripts", "Projects"].contains(&s);
        let mut shelves = row![].spacing(4);
        // (there once something is)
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
        // a star, and on their own shelf the words to find it by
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
                // (gear and plugins can only be heard by playing them)
                let hear = hold.clone().filter(|h| match h {
                    Hear::Plugin { .. } => false,
                    Hear::Sound(s) => !s.starts_with(crate::model::GEAR),
                    _ => true,
                });
                let actions = actions.push(hear.as_ref().map(|h| star(h.key())));
                // the one last heard stands out, with its shape beside it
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
                // (it can be dragged onto the song, or clicked to hear it)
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
                    iced::widget::canvas(super::widgets::Wave { audio, at: self.heard_so_far(), color: AMBER() })
                        .width(220)
                        .height(20)
                }))
                .spacing(8)
                .height(22)
                .align_y(Alignment::Center)
            };
        // the track it'd go on, by name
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
            // by a producer's name for it too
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
            // (never cut short without a word)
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
            for (name, src) in super::SCRIPTS.iter().filter(|(n, _)| hit(n)) {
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
            for p in super::recent().into_iter().filter(|p| hit(&p.to_string_lossy())) {
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                list =
                    list.push(item(name, "Project", None, row![small("Open", false, VIOLET(), Message::OpenPath(p))]));
                n += 1;
            }
        }
        // (it may be something to do that was looked for, not a sound)
        let could = if n == 0 && !q.is_empty() { super::palette::instead(self, &q) } else { vec![] };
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

    /// Undo steps (go back to any), and saved versions of the set.
    fn history_tab(&self) -> Element<'_, Message> {
        let mut steps = column![text("What you've done").size(11).font(SANS).color(DIM())].spacing(3);
        let redo: Vec<&str> = self.history.redo_names().collect();
        for (i, n) in redo.iter().enumerate().rev() {
            steps = steps.push(
                row![
                    small("Redo to here", false, DIM(), Message::RedoTo(i + 1)),
                    text(if n.is_empty() { "Change" } else { n }.to_string()).size(11).font(SANS).color(DIM()),
                    text(self.history.redo_to().nth(i).unwrap_or_default().to_string())
                        .size(11)
                        .font(SANS)
                        .color(DIM()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        steps = steps.push(text("· now").size(11).font(SANS).color(MINT()));
        if self.history.names().next().is_none() && redo.is_empty() {
            steps = steps.push(note("Each change you make is listed here, to go back to."));
        }
        for (i, n) in self.history.names().enumerate().take(200) {
            steps = steps.push(
                row![
                    small("Back to before", false, VIOLET(), Message::UndoTo(i + 1)),
                    text(if n.is_empty() { "Change".to_string() } else { n.to_string() }).size(11).font(SANS),
                    text(self.history.done_to().nth(i).unwrap_or_default().to_string())
                        .size(11)
                        .font(SANS)
                        .color(BLUE()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let mut vers = column![text("Saved versions").size(11).font(SANS).color(DIM())].spacing(3);
        match &self.path {
            None => {
                vers = vers.push(text("Save the project, and each save is kept here.").size(11).font(SANS).color(DIM()))
            }
            Some(p) => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                for (f, t) in super::versions(p) {
                    vers = vers.push(
                        row![
                            small("Open", false, VIOLET(), Message::OpenPath(f.clone())),
                            text(ago(now.saturating_sub(t))).size(11).font(SANS),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    );
                }
            }
        }
        row![section(steps).width(Fill), section(vers).width(320),].spacing(4).into()
    }

    /// A plugin's presets: load one, or keep how it is now as a new one.
    /// Tracks for a plugin's other outputs, if it has any.
    fn outputs_picker(&self, of: u64) -> Option<Element<'_, Message>> {
        #[derive(Clone, PartialEq)]
        struct Out(Option<u8>, String);
        impl std::fmt::Display for Out {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str(&self.1)
            }
        }
        let outs = &self.plugins.get(&of).filter(|p| !p.offers.outs.is_empty())?.offers.outs;
        let has = |k: usize| self.set.tracks.iter().any(|t| t.from == crate::model::From::Out(of, k as u8));
        let left = || outs.iter().enumerate().filter(|(k, _)| !has(*k));
        let n = left().count();
        if n == 0 {
            return Some(note("Each output has a track"));
        }
        let mut all = if n > 1 { vec![Out(None, format!("All {n}"))] } else { vec![] };
        all.extend(left().map(|(k, name)| Out(Some(k as u8), name.clone())));
        let list = pick_list(all, None::<Out>, move |o| Message::SplitOut(of, o.0))
            .placeholder("Outputs on tracks of their own…")
            .text_size(11)
            .font(SANS)
            .padding([4, 6])
            .style(picker);
        Some(list.into())
    }

    /// Whether any of a track's plugins makes notes.
    fn makes_notes(&self, t: &Track) -> bool {
        let does = |id: &u64| self.plugins.get(id).is_some_and(|p| p.offers.notes);
        does(&t.id) || t.devices.iter().any(|d| does(&d.id))
    }

    /// A button that has another track play the notes a plugin makes, if it makes any.
    fn plays_made(&self, t: &Track) -> Option<Element<'_, Message>> {
        // (a layer can't be a layer's: it would be a riddle)
        (t.hears.is_none() && self.makes_notes(t))
            .then(|| small("Play its notes", false, AMBER(), Message::PlayMade(t.id)))
    }

    fn preset_picker(&self, owner: u64) -> Element<'_, Message> {
        let Some(p) = self.plugins.get(&owner) else { return Space::new().into() };
        let mut names = super::presets(&p.info.id);
        names.insert(0, "+ Keep this as a preset".into());
        pick_list(names, None::<String>, move |n| {
            if n.starts_with("+ ") { Message::PresetSave(owner) } else { Message::PresetLoad(owner, n) }
        })
        .placeholder("Presets")
        .text_size(11)
        .padding([4, 6])
        .style(picker)
        .into()
    }

    /// The output, rate, buffer and cores.
    fn audio_choices(&self) -> Element<'_, Message> {
        const AUTO: &str = "Automatic";
        let mut outs = vec![AUTO.to_string()];
        outs.extend(self.outputs.iter().cloned());
        let cur_out = Some(self.audio_setup.device.clone().unwrap_or(AUTO.into()));
        let mut cues = vec![SAME.to_string()];
        if self.out_channels >= 4 {
            cues.push(crate::audio::NEXT.into());
        }
        let own = self.output.as_ref().map(|o| o.output_name.clone());
        cues.extend(self.outputs.iter().filter(|o| Some(*o) != own.as_ref()).cloned());
        let cur_cue = Some(self.audio_setup.cue.clone().unwrap_or(SAME.into()));
        let mut ins = vec![AUTO.to_string()];
        ins.extend(self.inputs.iter().map(|i| i.0.clone()));
        let cur_in = Some(self.audio_setup.input.clone().unwrap_or(AUTO.into()));
        let rates: Vec<String> =
            [AUTO, "44100 Hz", "48000 Hz", "88200 Hz", "96000 Hz"].iter().map(|s| s.to_string()).collect();
        let cur_rate = Some(self.audio_setup.rate.map(|r| format!("{r} Hz")).unwrap_or(AUTO.into()));
        // a buffer is known by what it does
        let word = |b: u32| match b {
            0..=64 => format!("{b} · quickest"),
            65..=128 => format!("{b} · quick"),
            129..=512 => format!("{b} · balanced"),
            513..=1024 => format!("{b} · steady"),
            _ => format!("{b} · steadiest"),
        };
        let mut bufs = vec![AUTO.to_string()];
        bufs.extend([64, 128, 256, 512, 1024, 2048].map(word));
        let cur_buf = Some(self.audio_setup.buffer.map(word).unwrap_or(AUTO.into()));
        let all = crate::cores::available();
        let named = |n: usize| if n == 1 { "1 core".to_string() } else { format!("{n} cores") };
        let mut cores = vec!["All cores".to_string()];
        cores.extend((1..all).map(named));
        // a number from a bigger machine means all of this one's
        let cur_cores = Some(self.audio_setup.cores.filter(|n| *n < all).map(named).unwrap_or("All cores".into()));
        let now = match &self.output {
            Some(_) => text(format!("Working: {}", self.audio_name())).size(12).font(SANS).color(MINT()),
            None => text("There's no sound yet. Plug in headphones or speakers, press Look again, or pick one here.")
                .size(12)
                .font(SANS)
                .color(AMBER()),
        };
        // (what few need waits under More; but one that's been changed is always in sight)
        let (more, a) = (self.more_setup, &self.audio_setup);
        column![
            now,
            line(
                "Play through",
                row![
                    pick_list(outs, cur_out, Message::AudioDevice)
                        .named("Play through")
                        .text_size(12)
                        .padding([4, 8])
                        .width(260)
                        .style(picker),
                    small("Look again", false, VIOLET(), Message::AudioLook),
                    self.output.as_ref().map(|_| small("Play a test sound", true, MINT(), Message::TestSound)),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
                "",
            ),
            line(
                "Record from",
                pick_list(ins, cur_in, Message::AudioInput)
                    .named("Record from")
                    .text_size(12)
                    .padding([4, 8])
                    .width(260)
                    .style(picker)
                    .into(),
                "Each audio track picks which of its inputs it records",
            ),
            (more || a.cue.is_some() || self.out_channels >= 4).then(|| line(
                "Headphones",
                pick_list(cues, cur_cue, Message::AudioCue)
                    .named("Headphones")
                    .text_size(12)
                    .padding([4, 8])
                    .width(260)
                    .style(picker)
                    .into(),
                "Hear the click, sounds you try and picked tracks apart from the song",
            )),
            (more || a.buffer.is_some()).then(|| line(
                "Buffer",
                pick_list(bufs, cur_buf, Message::AudioBuffer)
                    .named("Buffer")
                    .text_size(12)
                    .padding([4, 8])
                    .width(170)
                    .style(picker)
                    .into(),
                "If it crackles, go steadier. If keys feel late, go quicker",
            )),
            (more || a.rate.is_some()).then(|| line(
                "Sample rate",
                pick_list(rates, cur_rate, Message::AudioRate)
                    .named("Sample rate")
                    .text_size(12)
                    .padding([4, 8])
                    .width(170)
                    .style(picker)
                    .into(),
                "Automatic is right unless you know otherwise",
            )),
            (more || a.cores.is_some()).then(|| line(
                "Computer",
                pick_list(cores, cur_cores, Message::AudioCores)
                    .named("Computer cores")
                    .text_size(12)
                    .padding([4, 8])
                    .width(170)
                    .style(picker)
                    .into(),
                "How much of it Prismo may use",
            )),
            more.then(|| line(
                "Busy",
                container(text(format!("{:.0}%", self.load * 100.0)).size(12).font(MONO).color(TEXT())).width(170).into(),
                "How hard the sound is working the computer. Near 100% it crackles: freeze a track, or raise the buffer",
            )),
        ]
        .spacing(9)
        .into()
    }

    /// MIDI learn, MPE, and the controller knobs mapped onto controls.
    fn mappings_view(&self) -> Element<'_, Message> {
        let mut r = row![
            small(
                if self.learn_armed { "Move a knob on each…" } else { "Tie a knob to a control" },
                self.learn_armed,
                AMBER(),
                Message::Learn
            ),
            small(
                if self.mpe { "Per-finger expression (MPE): on" } else { "Per-finger expression (MPE): off" },
                self.mpe,
                MINT(),
                Message::Mpe(!self.mpe)
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        for (i, m) in self.set.mappings.iter().enumerate() {
            r = r.push(
                row![
                    text(format!(
                        "Knob {} (channel {}) turns {} · {}",
                        m.cc,
                        m.channel,
                        self.set.track(m.track).map(|t| t.name.as_str()).unwrap_or("?"),
                        super::timeline::target_name(&self.set, m.track, &m.target)
                    ))
                    .size(11)
                    .font(SANS),
                    small("x", false, ROSE(), Message::RemoveMapping(i)),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }
        r.wrap().into()
    }

    fn plugin_list(&self) -> Element<'_, Message> {
        let mut list = column![
            row![
                small("Look for plugins", false, VIOLET(), Message::ScanPlugins),
                tip(
                    text("Instruments and effects from other makers, once you've installed them")
                        .size(11)
                        .font(SANS)
                        .color(DIM()),
                    format!(
                        "Prismo looks in {}",
                        crate::clap_host::folders()
                            .iter()
                            .chain(crate::vst3_host::folders().iter())
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    "",
                    Position::Top,
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(4);
        let mut grid = column![].spacing(3);
        for (i, p) in self.found.iter().enumerate().take(40) {
            let mut r = row![
                text(p.name.clone()).size(12).font(SANS).width(200),
                text(p.vendor.clone()).size(11).font(SANS).color(DIM()).width(140),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if p.instrument {
                r = r.push(small("New track", false, MINT(), Message::AddPlugin(i, true)));
            }
            r = r.push(small("On the selected track", false, VIOLET(), Message::AddPlugin(i, false)));
            grid = grid.push(r);
        }
        list = list.push(scrollable(grid).height(Length::Fixed(if self.found.is_empty() { 0.0 } else { 90.0 })));
        list.into()
    }

    /// The start screen: new sets from templates, recent ones, the autosave.
    pub fn home_view(&self) -> Element<'_, Message> {
        let tile = |title: &'static str, what: &'static str, m: Message| {
            button(column![text(title).size(17).font(SANS), text(what).size(13).font(SANS).color(DIM())].spacing(4))
                .padding([16, 18])
                .width(Fill)
                .style(chip(false, BLUE()))
                .on_press(m)
        };
        let big = |title: &'static str, what: &'static str, on: bool, m: Message| {
            button(
                column![
                    iced::widget::canvas(Sketch { beat: on }).width(Fill).height(124),
                    text(title).size(30).font(LIGHT).color(if on { BLUE() } else { TEXT() }),
                    text(what).size(14).font(SANS).color(if on { TEXT() } else { DIM() })
                ]
                .spacing(8),
            )
            .padding([22, 24])
            .width(Fill)
            .height(260)
            .style(chip(on, BLUE()))
            .on_press(m)
        };
        let begin = row![
            big(
                "Make your first beat",
                "New here? Start with this: draw some drums, add a bass line, and learn your way around.",
                true,
                Message::Template("first".into())
            ),
            big(
                "Hear the demo song",
                "Two minutes of music made in Prismo. Press Play, and take it apart.",
                false,
                Message::Template("demo".into())
            ),
        ]
        .spacing(14);
        let starts = row![
            tile("Empty", "Nothing in it yet", Message::Template("empty".into())),
            tile("Beat", "Drums going, ready to build on", Message::Template("beat".into())),
            tile("Record a band", "Four tracks for microphones", Message::Template("band".into())),
            tile("Live coding", "Music from code, in Wish", Message::Template("live".into())),
        ]
        .spacing(14);
        let mut recent = column![text("Recent").size(14).font(SANS).color(DIM())].spacing(4);
        let list = super::recent();
        if list.is_empty() {
            recent = recent.push(text("Projects you save show here.").size(13).font(SANS).color(DIM()));
        }
        for p in list {
            let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            recent = recent.push(
                button(
                    row![
                        text(name).size(15).font(SANS).color(TEXT()).width(260),
                        text(p.parent().map(|d| d.display().to_string()).unwrap_or_default())
                            .size(11)
                            .font(MONO)
                            .color(DIM()),
                    ]
                    .spacing(10),
                )
                .padding([6, 10])
                .style(quiet(false, BLUE()))
                .on_press(Message::OpenPath(p.clone())),
            );
        }
        let mut more = row![
            small("Open…", false, VIOLET(), Message::Open),
            small("Open from another DAW…", false, VIOLET(), Message::ImportProject),
        ]
        .spacing(6);
        let lost = self.lost();
        if let Some((_, age, false)) = &lost {
            more = more.push(small(
                format!("Bring back the song you didn't save ({})", ago(age.as_secs())),
                false,
                AMBER(),
                Message::RestoreAutosave,
            ));
        }
        more = more.push(small("Take the tour", false, VIOLET(), Message::Help(Some(0))));
        // (for whoever can't read the rest of this, here where it'd be needed first)
        let (says, size) = match self.big {
            x if x < 1.1 => ("Bigger words", 1.2),
            x if x < 1.3 => ("Bigger still", 1.45),
            _ => ("Normal size words", 1.0),
        };
        more = more.push(small(says, false, VIOLET(), Message::Size(size)));
        // only once there's something to go back to
        if self.under_way() {
            more = more.push(Space::new().width(Fill)).push(small(
                "Back to the project",
                false,
                DIM(),
                Message::HomeClose,
            ));
        }
        let known = !super::recent().is_empty();
        let new = column![text("New project").size(14).font(SANS).color(DIM()), starts].spacing(8);
        let mut page = column![text("prismo").size(56).font(LIGHT).color(TEXT())].spacing(28).max_width(1080);
        // a song that was lost comes before anything: it's what they came for
        if let Some((_, age, true)) = &lost {
            page = page.push(
                button(
                    column![
                        text("Carry on with your song").size(22).font(SANS).color(AMBER()),
                        text(format!(
                            "Prismo stopped before it was saved. Here it is as it was, {}.",
                            ago(age.as_secs())
                        ))
                        .size(14)
                        .font(SANS)
                        .color(TEXT())
                    ]
                    .spacing(6),
                )
                .padding([18, 24])
                .width(Fill)
                .style(chip(true, AMBER()))
                .on_press(Message::RestoreAutosave),
            );
        }
        // someone who's been here before finds their own work first, and how to open the rest of it
        page = if known {
            page.push(column![recent, more].spacing(12)).push(begin).push(new)
        } else {
            page.push(begin).push(new).push(recent).push(more)
        };
        container(scrollable(container(page).padding([48, 48]).center_x(Fill)))
            .width(Fill)
            .height(Fill)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(BG())),
                ..Default::default()
            })
            .into()
    }

    /// The tracks that are muted, and so won't be in a file, by name.
    fn left_out(&self) -> Option<String> {
        if self.hushed().is_some() {
            return None;
        }
        let of: Vec<&str> =
            self.set.tracks.iter().filter(|t| t.mute && !t.clips.is_empty()).map(|t| t.name.as_str()).collect();
        (!of.is_empty()).then(|| of.join(", "))
    }

    /// Export: the song or the loop, a format, a loudness, then where.
    pub fn export_view(&self) -> Element<'_, Message> {
        use crate::export::{Format, Range};
        let o = self.export.unwrap_or_default();
        let formats: Vec<&'static str> = Format::ALL.iter().map(|f| f.name()).collect();
        let lufs = vec![
            "Off".to_string(),
            "-14 LUFS (streaming)".into(),
            "-16 LUFS (podcasts)".into(),
            "-23 LUFS (broadcast)".into(),
            "-9 LUFS (loud)".into(),
        ];
        let cur_lufs = Some(match o.lufs {
            None => "Off".to_string(),
            Some(v) => {
                lufs.iter().find(|l| l.starts_with(&format!("{v:.0} "))).cloned().unwrap_or(format!("{v:.0} LUFS"))
            }
        });
        let rates = vec![44100u32, 48000, 88200, 96000];
        let label = |t: &str| text(t.to_string()).size(11).font(SANS).color(DIM()).width(90);
        let bar = |b: f64| crate::time::bar_of(&self.set, b).0 + 1;
        let mut purposes = row![].spacing(8);
        for (i, f) in crate::export::FOR.iter().enumerate() {
            purposes = purposes.push(
                button(
                    column![
                        text(f.name).size(14).font(SANS).color(TEXT()),
                        text(f.words).size(11).font(SANS).color(DIM())
                    ]
                    .spacing(4),
                )
                .padding(12)
                .width(Fill)
                .height(74)
                .style(chip(f.is(&o), MINT()))
                .on(f.is(&o))
                .on_press(Message::ExportFor(i)),
            );
        }
        let mut page = column![
            text("Export your song").size(18).font(SANS).color(TEXT()),
            text("What's it for?").size(12).font(SANS).color(DIM()),
            purposes,
            self.set.all_tracks().all(|t| t.clips.is_empty()).then(|| {
                let grid = crate::edit::only_in_grid(&self.set);
                let why = if grid {
                    "Your music's in Clips, and the file is made from the timeline."
                } else {
                    "There's nothing on the timeline yet, so the file would be silent."
                };
                row![
                    text(why).size(12).font(SANS).color(AMBER()),
                    grid.then(|| small("Make it a song", true, MINT(), Message::MakeSong)),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            }),
            // (what was only for listening, and would be found out too late)
            self.hushed().map(|what| {
                row![
                    text(format!("{what}, and it'd be the same in the file.")).size(12).font(SANS).color(AMBER()),
                    small("Hear all", false, AMBER(), Message::HearAll),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            }),
            self.left_out().map(|who| text(format!("Left out, being muted: {who}")).size(12).font(SANS).color(DIM())),
            // (asked only when it makes a difference: the loop may be all there is)
            (self.set.loop_start > 1e-6 || self.set.loop_end < self.set.length() - 1e-6 || o.range == Range::Loop)
                .then(|| {
                    row![
                        label("How much"),
                        small("The whole song", o.range == Range::Song, VIOLET(), Message::ExportRange(false)),
                        small(
                            format!(
                                "Only the loop (bars {} to {})",
                                bar(self.set.loop_start),
                                bar((self.set.loop_end - 1e-6).max(self.set.loop_start))
                            ),
                            o.range == Range::Loop,
                            VIOLET(),
                            Message::ExportRange(true)
                        ),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                }),
        ]
        .spacing(12);
        if self.export_more {
            page = page.push(
                row![
                    label("Format"),
                    pick_list(formats, Some(o.format.name()), |n: &str| Message::ExportFormat(n.into()))
                        .named("Format")
                        .text_size(12)
                        .padding([4, 7])
                        .style(picker),
                    pick_list(rates, Some(o.rate), Message::ExportRate)
                        .named("Sample rate")
                        .text_size(12)
                        .padding([4, 7])
                        .style(picker),
                    small("Dither", o.dither, MINT(), Message::ExportDither),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
            page = page.push(
                row![
                    label("Loudness"),
                    pick_list(lufs, cur_lufs, Message::ExportLufs)
                        .named("Loudness")
                        .text_size(12)
                        .padding([4, 7])
                        .style(picker),
                    text("Turned up or down to this. The loudest moments are held, so it never crackles")
                        .size(11)
                        .font(SANS)
                        .color(DIM()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let outside: Vec<&str> = self
            .set
            .tracks
            .iter()
            .filter(|t| !t.mute && !t.clips.is_empty())
            .filter(|t| matches!(t.instrument, crate::model::Instrument::Gear { .. }) && t.kind == Kind::Instrument)
            .map(|t| t.name.as_str())
            .collect();
        if !outside.is_empty() {
            page = page.push(
                text(format!(
                    "{} plays on your own gear, so it won't be in the file. Record it first: its Record it button is under Sound & effects",
                    outside.join(" and ")
                ))
                .size(12)
                .font(SANS)
                .color(AMBER()),
            );
        }
        page = page.push(
            row![
                small(
                    if self.export_more { "Fewer choices" } else { "More choices" },
                    false,
                    VIOLET(),
                    Message::ExportMore
                ),
                small("Each track separately…", false, VIOLET(), Message::ExportStems),
                Space::new().width(Fill),
                small("Cancel", false, VIOLET(), Message::ExportClose),
                super::tips::tool(None, "Export…", true, MINT(), Some(Message::ExportGo)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
        container(page)
            .padding(18)
            .width(680)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(color(0x10131a))),
                border: iced::Border { color: VIOLET(), width: 1.0, radius: 10.0.into() },
                ..Default::default()
            })
            .into()
    }

    pub fn palette_view(&self) -> Element<'_, Message> {
        let (q, at) = self.palette.clone().unwrap_or_default();
        let (list, how) = super::palette::find(self, &q);
        let mut items = column![].spacing(2);
        let note = match how {
            super::palette::How::Found => None,
            super::palette::How::Near => Some("Nothing is called quite that. Did you mean one of these?"),
            super::palette::How::Lost if self.offer.is_some() => {
                Some("Nothing here is called that. Try fewer letters.")
            }
            super::palette::How::Lost => Some("Nothing is called that. Try another word, or start from one of these:"),
        };
        if let Some(n) = note {
            items = items.push(container(text(n).size(12).font(SANS).color(DIM())).padding([4, 10]));
        }
        for (i, (name, keys, _)) in list.iter().enumerate().take(super::palette::SHOWN) {
            items = items.push(
                button(row![
                    text(name.clone()).size(13).font(SANS).width(Fill),
                    text(keys.clone()).size(11).font(MONO).color(DIM())
                ])
                .padding([6, 10])
                .width(Fill)
                .style(chip(i == at, VIOLET()))
                .item(i == at)
                .on_press(Message::PaletteRun(i)),
            );
        }
        container(
            column![
                text_input(
                    if self.offer.is_some() {
                        "Search"
                    } else {
                        "What do you want to do? Try “reverb”, “louder” or “export”"
                    },
                    &q,
                )
                .id("palette")
                .on_input(Message::PaletteQuery)
                .on_submit(Message::PaletteRun(at))
                .on_escape(Message::ClosePalette)
                .stays()
                .size(15)
                .padding([8, 10])
                .style(field),
                items,
            ]
            .spacing(8),
        )
        .padding(12)
        .width(560)
        .style(|_| iced::widget::container::Style {
            background: Some(iced::Background::Color(color(0x10131a))),
            border: iced::Border { color: VIOLET(), width: 1.0, radius: 10.0.into() },
            ..Default::default()
        })
        .into()
    }
}

/// The knobs a modulator has: rate and phase (an LFO), attack, decay, sustain, release.
/// What a knob of one's own is, by its name. (Kept for good: there are never many.)
fn named(name: &str) -> &'static ParamSpec {
    use std::sync::Mutex;
    static ALL: Mutex<Vec<&'static ParamSpec>> = Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap();
    if let Some(p) = all.iter().find(|p| p.label == name) {
        return p;
    }
    let p: &'static ParamSpec = Box::leak(Box::new(ParamSpec::new("knob", name, "%", 0.0, 1.0, 0.0)));
    all.push(p);
    p
}

/// The controls that something's moving: they're ringed, as those that follow a line are.
fn moved(t: &Track) -> impl Iterator<Item = &Target> {
    t.mods.iter().filter(|m| m.on).flat_map(|m| &m.routes).map(|r| &r.target)
}

/// How long a recording goes on.
const RECORD: [&str; 2] = ["Until you stop", "Only inside the loop"];

/// The rest of what can move a knob: what it's called here, and to `Message::AddModOf`.
const MORE_MOTION: [(&str, &str); 4] =
    [("One knob", "Knob"), ("Follow a sound", "Follower"), ("Steps", "Steps"), ("From code", "Wish")];

fn mod_specs() -> &'static [ParamSpec] {
    static S: std::sync::OnceLock<Vec<ParamSpec>> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        vec![
            ParamSpec::new("rate", "How long", "beats", 0.0625, 64.0, 4.0).log(),
            ParamSpec::new("phase", "Starts at", "%", 0.0, 1.0, 0.0),
            ParamSpec::new("attack", "Fade in", "s", 0.001, 10.0, 0.01).log(),
            ParamSpec::new("decay", "Settle", "s", 0.001, 10.0, 0.3).log(),
            ParamSpec::new("sustain", "Hold", "%", 0.0, 1.0, 0.0),
            ParamSpec::new("release", "Fade out", "s", 0.001, 10.0, 0.2).log(),
            ParamSpec::new("gain", "Strength", "dB", -24.0, 24.0, 0.0),
            ParamSpec::new("knob", "Turn", "%", 0.0, 1.0, 0.0),
            // (one that follows a sound, by how loud it is)
            ParamSpec::new("attack", "Rises in", "s", 0.001, 10.0, 0.01).log(),
            ParamSpec::new("release", "Falls in", "s", 0.001, 10.0, 0.2).log(),
        ]
    })
}

impl App {
    /// The track's LFOs and envelopes: pick one to see its shape, its knobs and what it moves.
    fn mod_card<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let tid = t.id;
        let col = track_color(t.color);
        let mut head = row![text("Motion").size(11).font(SANS).color(DIM()).width(Fill)].spacing(4);
        head = head
            .push(small("+ In time", false, VIOLET(), Message::AddMod(tid, false)))
            .push(small("+ On each note", false, VIOLET(), Message::AddMod(tid, true)))
            .push(
                pick_list(MORE_MOTION.map(|m| m.0).to_vec(), None::<&str>, move |k| {
                    Message::AddModOf(tid, MORE_MOTION.iter().find(|m| m.0 == k).map_or("Knob", |m| m.1).into())
                })
                .named("Add more motion")
                .placeholder("+ more")
                .width(98)
                .text_size(11)
                .padding([4, 6])
                .style(picker),
            );
        let mut body = column![head].spacing(6);
        if t.mods.is_empty() {
            body = body.push(
                text("These turn knobs for you, over and over in time with the song, or each time a note plays. The quickest way: point at a knob, press its \u{2026} and choose Make it move by itself")
                    .size(11)
                    .font(SANS)
                    .color(DIM()),
            );
            return card(body, 300.0);
        }
        let sel = self.mod_sel.and_then(|m| t.mods.iter().find(|x| x.id == m)).unwrap_or(&t.mods[0]);
        let mut chips = row![].spacing(4);
        for m in &t.mods {
            chips = chips.push(small(&m.name, m.id == sel.id, col, Message::ModSelect(m.id)));
        }
        body = body.push(
            scrollable(chips)
                .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(2).scroller_width(2))),
        );
        let mid = sel.id;
        let mut controls = row![
            small(if sel.on { "On" } else { "Off" }, sel.on, MINT(), Message::ModOn(tid, mid)),
            small("x", false, ROSE(), Message::ModRemove(tid, mid)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        let specs = mod_specs();
        let mut knobs = row![].spacing(2);
        match sel.source {
            Source::Lfo { wave, beats, phase } => {
                controls = controls.push(
                    pick_list(Wave::ALL.map(|w| w.plain()).to_vec(), Some(wave.plain()), move |n| {
                        Message::ModWave(tid, mid, Wave::ALL.into_iter().find(|w| w.plain() == n).unwrap_or_default())
                    })
                    .named("Shape")
                    .text_size(11)
                    .padding([4, 6])
                    .style(picker),
                );
                knobs = knobs
                    .push(self.knob(&specs[0], beats, col, false, move |v| Message::ModSet(tid, mid, 0, v)))
                    .push(self.knob(&specs[1], phase, col, false, move |v| Message::ModSet(tid, mid, 1, v)));
            }
            Source::Knob { .. } => {
                controls = controls.push(
                    text_input("Name it", &sel.name)
                        .on_input(move |v| Message::ModName(tid, mid, v))
                        .on_submit(Message::Released)
                        .size(12)
                        .padding([4, 7])
                        .width(Fill)
                        .style(field),
                );
                knobs = knobs.push(self.own_knob(t, sel, col));
            }
            Source::Envelope { attack, decay, sustain, release } => {
                for (k, v) in [(2, attack), (3, decay), (4, sustain), (5, release)] {
                    knobs = knobs.push(self.knob(&specs[k], v, col, false, move |x| Message::ModSet(tid, mid, k, x)));
                }
            }
            Source::Follower { track, attack, release, gain } => {
                let mut srcs: Vec<String> = vec!["Itself".into()];
                srcs.extend(self.set.tracks.iter().filter(|x| x.id != tid).map(|x| x.name.clone()));
                let cur = track.and_then(|s| self.set.track(s)).map(|x| x.name.clone()).or(Some("Itself".into()));
                controls = controls.push(
                    pick_list(srcs, cur, move |n| Message::ModFollow(tid, mid, n))
                        .named("Follows")
                        .text_size(11)
                        .padding([4, 6])
                        .style(picker),
                );
                for (k, says, v) in [(2, 8, attack), (5, 9, release), (6, 6, gain)] {
                    knobs =
                        knobs.push(self.knob(&specs[says], v, col, false, move |x| Message::ModSet(tid, mid, k, x)));
                }
            }
            Source::Steps { beats, ref values } => {
                controls = controls
                    .push(small("-", false, VIOLET(), Message::ModStepCount(tid, mid, -1)))
                    .push(text(format!("{} steps", values.len())).size(11).font(MONO))
                    .push(small("+", false, VIOLET(), Message::ModStepCount(tid, mid, 1)));
                knobs = knobs.push(self.knob(&specs[0], beats, col, false, move |v| Message::ModSet(tid, mid, 0, v)));
                let mut bars = row![].spacing(1);
                for (i, v) in values.iter().enumerate() {
                    bars = bars.push(
                        super::say::vertical_slider(-1.0..=1.0, *v, move |x| Message::ModStep(tid, mid, i, x))
                            .named(format!("Step {}", i + 1))
                            .shows(super::say::percent)
                            .step(0.01_f32)
                            .on_release(Message::Released)
                            .height(KNOB_H)
                            .width(10),
                    );
                }
                knobs = knobs.push(bars);
            }
            Source::Wish { ref text, beats, .. } => {
                controls = controls.push(
                    text_input("an expression of x", text)
                        .on_input(move |v| Message::ModExpr(tid, mid, v))
                        .on_submit(Message::Released)
                        .font(MONO)
                        .size(11)
                        .padding([2, 4])
                        .width(200)
                        .style(field),
                );
                knobs = knobs.push(self.knob(&specs[0], beats, col, false, move |v| Message::ModSet(tid, mid, 0, v)));
            }
        }
        body = body.push(controls);
        body = body.push(
            row![
                knobs,
                if sel.turned().is_some() {
                    let words = if sel.routes.is_empty() {
                        "Turns nothing yet. Point at another knob, press its \u{2026} and choose to turn it with this one"
                    } else {
                        "Turns these. Drag to say how far each goes, and which way"
                    };
                    Element::from(text(words).size(11).font(SANS).color(DIM()).width(Fill))
                } else {
                    iced::widget::canvas(ModShape { m: sel, beat: self.playhead, color: col })
                        .width(Fill)
                        .height(KNOB_H)
                        .into()
                }
            ]
            .align_y(Alignment::Center)
            .spacing(6),
        );
        let mut routes = column![].spacing(3);
        if !sel.routes.is_empty() && sel.turned().is_none() {
            routes = routes.push(text("What it moves, and how far").size(11).font(SANS).color(DIM()));
        }
        for (i, r) in sel.routes.iter().enumerate() {
            routes = routes.push(
                row![
                    text(super::timeline::target_name(&self.set, tid, &r.target))
                        .size(11)
                        .font(SANS)
                        .color(TEXT())
                        .width(Fill),
                    slider(-1.0..=1.0, r.depth, move |v| Message::ModDepth(tid, mid, i, v))
                        .named("How far")
                        .shows(super::say::percent)
                        .step(0.01_f32)
                        .on_release(Message::Released)
                        .width(90),
                    text(format!("{:+.0}%", r.depth * 100.0)).size(11).font(MONO).color(DIM()).width(40),
                    small("x", false, ROSE(), Message::ModUnroute(tid, mid, i)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        body = body.push(scrollable(routes).height(Fill));
        let mut targets = super::arrange::lane_targets(&self.set, t);
        targets.retain(|(_, g)| !matches!(g, Target::Knob { .. }));
        if t.kind == Kind::Instrument {
            for p in crate::params::instrument(&t.instrument) {
                let tg = Target::Instrument { id: p.id.clone() };
                if !p.hidden && !targets.iter().any(|(_, x)| *x == tg) {
                    targets.push((super::timeline::target_name(&self.set, tid, &tg), tg));
                }
            }
        }
        let names: Vec<String> = targets.iter().map(|(n, _)| n.clone()).collect();
        body = body.push(
            pick_list(names, None::<String>, move |n| {
                let tg = targets.iter().find(|(x, _)| *x == n).map(|(_, t)| t.clone()).unwrap_or(Target::Volume);
                Message::ModRoute(tid, tg)
            })
            .placeholder(if sel.routes.is_empty() { "Choose what it moves…" } else { "Move something else, too…" })
            .text_size(11)
            .padding([4, 6])
            .style(picker),
        );
        card(body, 330.0)
    }
}

/// A modulator's shape over a few cycles (an LFO) or its rise and fall (an envelope), with where
/// it is now.
struct ModShape<'a> {
    m: &'a crate::model::Modulator,
    beat: f64,
    color: iced::Color,
}

impl canvas::Program<Message> for ModShape<'_> {
    type State = ();
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), iced::Color { a: 0.25, ..iced::Color::BLACK });
        f.stroke(
            &Path::line(Point::new(0.0, h / 2.0), Point::new(w, h / 2.0)),
            Stroke::default().with_color(LINE()).with_width(1.0),
        );
        let n = 120;
        let path = Path::new(|p| match self.m.source {
            Source::Lfo { beats, .. } | Source::Steps { beats, .. } | Source::Wish { beats, .. } => {
                // two cycles, ending at the playhead
                let per = match &self.m.source {
                    Source::Steps { values, .. } => values.len().max(1) as f64,
                    _ => 1.0,
                };
                let span = 2.0 * beats.max(1e-3) as f64 * per;
                for i in 0..=n {
                    let b = self.beat - span + span * i as f64 / n as f64;
                    let v = self.m.lfo_at(b).unwrap_or(0.0);
                    let pt = Point::new(w * i as f32 / n as f32, h / 2.0 - v * (h / 2.0 - 3.0));
                    if i == 0 { p.move_to(pt) } else { p.line_to(pt) }
                }
            }
            Source::Envelope { attack, decay, sustain, release } => {
                let total = (attack + decay + release) * 1.5 + 0.001;
                let x = |s: f32| w * s / total;
                let y = |v: f32| h - 3.0 - v * (h - 6.0);
                let hold = (attack + decay + release) * 0.5;
                p.move_to(Point::new(0.0, y(0.0)));
                p.line_to(Point::new(x(attack), y(1.0)));
                p.line_to(Point::new(x(attack + decay), y(sustain)));
                p.line_to(Point::new(x(attack + decay + hold), y(sustain)));
                p.line_to(Point::new(x(attack + decay + hold + release), y(0.0)));
                p.line_to(Point::new(w, y(0.0)));
            }
            Source::Knob { .. } => {}
            Source::Follower { .. } => {
                // a rough loudness curve, as a hint
                for i in 0..=n {
                    let x = i as f32 / n as f32;
                    let v = ((x * 9.0).fract() * -4.0).exp();
                    let pt = Point::new(w * x, h - 3.0 - v * (h - 6.0));
                    if i == 0 { p.move_to(pt) } else { p.line_to(pt) }
                }
            }
        });
        let c = if self.m.on { self.color } else { DIM() };
        f.stroke(&path, Stroke::default().with_color(c).with_width(1.5));
        if let Source::Lfo { .. } | Source::Steps { .. } | Source::Wish { .. } = self.m.source {
            let v = self.m.lfo_at(self.beat).unwrap_or(0.0);
            f.fill(&Path::circle(Point::new(w - 3.0, h / 2.0 - v * (h / 2.0 - 3.0)), 3.0), c);
        }
        vec![f.into_geometry()]
    }
}

/// "3 minutes ago", "yesterday"…
pub(super) fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        86400..172800 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86400),
    }
}

fn section(c: iced::widget::Column<'_, Message>) -> iced::widget::Container<'_, Message> {
    container(scrollable(c)).padding(12).width(Fill).height(Fill)
}

/// The last thing in a track's menu of sounds: all the others.
pub(super) const MORE: &str = "More sounds…";

/// What picking something in that menu does.
pub(super) fn pick_sound(track: u64, picked: String) -> Message {
    if picked == MORE { Message::MoreSounds(track) } else { Message::SetInstrument(track, picked) }
}

/// What a card in front of the page looks like.
pub(super) fn before(_: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(iced::Background::Color(color(0x10131a))),
        border: iced::Border { color: VIOLET(), width: 1.0, radius: 10.0.into() },
        ..Default::default()
    }
}

/// A stretch of the song in words: "bar 2", "bars 2 to 3", or to the beat if it isn't whole bars.
pub(super) fn stretch(set: &crate::model::Set, from: f64, to: f64) -> String {
    use crate::time::bar_of;
    let (a, a0, _) = bar_of(set, from + 1e-6);
    let (b, b0, _) = bar_of(set, to + 1e-6);
    if (from - a0).abs() < 1e-3 && (to - b0).abs() < 1e-3 {
        // (it goes up to bar b, not through it)
        return if b == a + 1 { format!("bar {}", a + 1) } else { format!("bars {} to {b}", a + 1) };
    }
    let at = |bar, beat: f64| {
        let n = (beat + 1.0 + 1e-3).floor();
        format!("bar {} beat {n}", bar + 1)
    };
    format!("{} to {}", at(a, from - a0), at(b, to - b0))
}

/// The kind of part a track most likely wants.
pub(super) fn part_for(t: &Track) -> crate::patterns::Part {
    use crate::patterns::Part;
    // (these play a note at a time)
    const ONE: [&str; 5] = ["Lead", "Real · Saxophone", "Real · Recorder", "Real · Ocarina", "Real · Harmonica"];
    let sound = t.instrument.label();
    match &t.instrument {
        crate::model::Instrument::Kit { .. } => Part::Drums,
        _ if sound.starts_with("Bass") => Part::Bass,
        _ if t.name.starts_with(Part::Melody.name()) || ONE.iter().any(|o| sound.starts_with(o)) => Part::Melody,
        _ => Part::Chords,
    }
}

/// What there is ready-made for a track.
pub(super) fn ready_made(t: &Track) -> &'static str {
    use crate::patterns::Part;
    match part_for(t) {
        Part::Drums => "Start with a beat",
        Part::Bass => "Start with a line",
        Part::Chords => "Start with chords",
        Part::Melody => "Start with a tune",
    }
}

/// An instrument's kind as Browse puts it, and its name without that.
fn kind_of(label: &str) -> (&'static str, &str) {
    if label.starts_with("Drum kit") {
        return ("Drums", label.split_once(" · ").map_or("Plain kit", |l| l.1));
    }
    let (group, name) = label.split_once(" · ").unwrap_or(("", label));
    let kind = match group {
        "Mine" => "Mine",
        "Bass" => "Bass",
        "Keys" => "Keys",
        "Pad" => "Pad",
        "Lead" => "Lead",
        "Pluck" => "Pluck",
        "Effect" => "Effect",
        "My gear" => "My gear",
        "Real" => "Real",
        // (the sampler's two)
        "Sampler" if name == "Keys" => "Keys",
        "Sampler" => "Pad",
        _ => "Synth",
    };
    (kind, name)
}

/// A line that says what something's for.
fn note<'a>(s: &'a str) -> Element<'a, Message> {
    text(s).size(11).font(SANS).color(DIM()).into()
}

const INSTRUMENT_W: f32 = 10.0 * (super::widgets::KNOB_W + 2.0) + 20.0;
const EFFECTS_W: f32 = 340.0;
const READY_W: f32 = 400.0;

/// How wide an effect's card is: four knobs, or five for one with many.
/// A looper's buttons, what it's doing, and how far round it is.
fn looper_face<'a>(id: u64, col: iced::Color) -> Element<'a, Message> {
    use crate::effects::{Ask, Doing};
    let face = crate::effects::looper(id);
    let (doing, way) = face.map_or((Doing::Empty, 0.0), |f| (f.doing(), f.way()));
    let (says, c) = match doing {
        Doing::Empty => ("Press Record, then play something", DIM()),
        Doing::Waiting => ("Ready: starts on the next beat", AMBER()),
        Doing::Recording => ("Recording. It'll start playing by itself", ROSE()),
        Doing::Playing => ("Playing round and round", MINT()),
        Doing::Adding => ("Adding what you play", ROSE()),
        Doing::Stopped => ("Stopped", DIM()),
    };
    let mut r = row![].spacing(5);
    match doing {
        Doing::Empty => r = r.push(small("Record", false, ROSE(), Message::Loop(id, Ask::Record))),
        Doing::Waiting | Doing::Recording => {
            r = r.push(small("Cancel", false, VIOLET(), Message::Loop(id, Ask::Clear)))
        }
        _ => {
            r = r.push(match doing {
                Doing::Stopped => small("Play", false, MINT(), Message::Loop(id, Ask::Play)),
                _ => small("Stop", false, VIOLET(), Message::Loop(id, Ask::Stop)),
            });
            r = r
                .push(small(
                    if doing == Doing::Adding { "Done adding" } else { "Add more" },
                    doing == Doing::Adding,
                    ROSE(),
                    Message::Loop(id, if doing == Doing::Adding { Ask::Play } else { Ask::Record }),
                ))
                .push(small("Keep as a clip", false, AMBER(), Message::LoopKeep(id)))
                .push(small("Clear", false, ROSE(), Message::Loop(id, Ask::Clear)));
        }
    }
    column![
        text(says).size(12).font(SANS).color(c),
        iced::widget::progress_bar(0.0..=1.0, way).girth(6).style(move |_| iced::widget::progress_bar::Style {
            background: alpha(TEXT(), 0.08).into(),
            bar: if matches!(doing, Doing::Recording | Doing::Adding) { ROSE() } else { col }.into(),
            border: iced::Border::default(),
        }),
        r
    ]
    .spacing(8)
    .into()
}

fn device_width(kind: &str) -> f32 {
    if kind == "spectrum" {
        return 380.0;
    }
    if kind == "looper" || kind == "split" {
        return 330.0;
    }
    let shown = crate::devices::spec(kind).map(|s| s.params.iter().filter(|p| !p.hidden).count()).unwrap_or(0);
    let knobs = (if shown > 8 { 5.0 } else { 4.0 }) * (super::widgets::KNOB_W + 2.0) + 20.0;
    // (and room for its name beside all its buttons)
    let name = crate::devices::spec(kind).map_or(0, |s| s.name.chars().count());
    knobs.max(name as f32 * 7.8 + 262.0)
}

const NOTE_FX_W: f32 = 176.0;
const LAYER_W: f32 = 214.0;

/// Which of another track's notes a layer plays.
fn layer_card<'a>(t: &'a Track, h: crate::model::Hears, from: &str, makes: bool) -> Element<'a, Message> {
    use crate::model::Hears;
    let set = move |h: Hears| Message::Hears(t.id, Some(h));
    let word = |s: &'static str| text(s).size(11).font(SANS).color(DIM()).width(56);
    let keys = |now: u8, to: &dyn Fn(u8) -> Hears| -> Element<'a, Message> {
        let step = |by: i32| (now as i32 + by).clamp(0, 127) as u8;
        row![
            small("<<", false, VIOLET(), set(to(step(-12)))),
            small("-", false, VIOLET(), set(to(step(-1)))),
            container(text(roll::key_name(now)).size(11).font(MONO)).width(26).center_x(26),
            small("+", false, VIOLET(), set(to(step(1)))),
            small(">>", false, VIOLET(), set(to(step(12)))),
        ]
        .spacing(3)
        .align_y(Alignment::Center)
        .into()
    };
    let by = |by: i32| set(Hears { transpose: (h.transpose as i32 + by).clamp(-60, 60) as i8, ..h });
    column![
        row![
            text("Layer").size(13).font(SANS).color(AMBER()).width(Fill),
            small("x", false, ROSE(), Message::Hears(t.id, None)),
        ]
        .align_y(Alignment::Center),
        text(if h.made {
            format!("Plays what the plugin on {from} makes")
        } else {
            format!("Plays along with {from}")
        })
        .size(11)
        .font(SANS),
        row![word("From"), keys(h.low, &|k| Hears { low: k.min(h.high), ..h })].align_y(Alignment::Center),
        row![word("Up to"), keys(h.high, &|k| Hears { high: k.max(h.low), ..h })].align_y(Alignment::Center),
        row![
            word("Softest"),
            slider(0.0..=1.0, h.soft, move |v| set(Hears { soft: v.min(h.hard), ..h }))
                .named("Softest")
                .shows(super::say::percent)
                .step(0.01_f32)
                .on_release(Message::Released)
                .style(fader(AMBER())),
        ]
        .align_y(Alignment::Center),
        row![
            word("Hardest"),
            slider(0.0..=1.0, h.hard, move |v| set(Hears { hard: v.max(h.soft), ..h }))
                .named("Hardest")
                .shows(super::say::percent)
                .step(0.01_f32)
                .on_release(Message::Released)
                .style(fader(AMBER())),
        ]
        .align_y(Alignment::Center),
        row![
            word("Moved"),
            small("<<", false, VIOLET(), by(-12)),
            small("-", false, VIOLET(), by(-1)),
            container(text(format!("{:+}", h.transpose)).size(11).font(MONO)).width(26).center_x(26),
            small("+", false, VIOLET(), by(1)),
            small(">>", false, VIOLET(), by(12)),
        ]
        .spacing(3)
        .align_y(Alignment::Center),
        (makes || h.made).then(|| row![
            small("Its notes", !h.made, AMBER(), set(Hears { made: false, ..h })),
            small("The plugin's", h.made, AMBER(), set(Hears { made: true, instead: false, ..h })),
        ]
        .spacing(4)),
        (!h.made).then(|| row![
            small("As well", !h.instead, AMBER(), set(Hears { instead: false, ..h })),
            small("Instead", h.instead, AMBER(), set(Hears { instead: true, ..h })),
        ]
        .spacing(4)),
    ]
    .spacing(8)
    .into()
}

/// A note effect, before the instrument.
fn note_fx_card<'a>(t: &'a Track, f: &'a crate::notefx::NoteFx) -> Element<'a, Message> {
    use crate::notefx::{Does, NoteFx, Order};
    let track = t.id;
    let set = move |does: Does| Message::NoteFx(track, NoteFx { id: f.id, on: f.on, does });
    let word = |s: &'static str| text(s).size(11).font(SANS).color(DIM()).width(56);
    let said = |s: String| text(s).size(11).font(MONO);
    fn beats(b: f64) -> String {
        const NAMES: [(f64, &str); 9] = [
            (4.0, "A bar"),
            (2.0, "1/2"),
            (1.0, "1/4"),
            (0.5, "1/8"),
            (1.0 / 3.0, "1/8 triplet"),
            (0.25, "1/16"),
            (1.0 / 6.0, "1/16 triplet"),
            (0.125, "1/32"),
            (0.0625, "1/64"),
        ];
        NAMES.iter().find(|n| (n.0 - b).abs() < 1e-6).map_or_else(|| format!("{b:.2} beats"), |n| n.1.into())
    }
    const TIMES: [f64; 9] = [4.0, 2.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125, 0.0625];
    fn list<'a, T: Clone + PartialEq + std::fmt::Display + 'a>(
        all: Vec<T>,
        now: Option<T>,
        on: impl Fn(T) -> Message + 'a,
    ) -> Element<'a, Message> {
        pick_list(all, now, on).text_size(11).padding([4, 7]).width(Fill).style(picker).into()
    }
    let times = move |now: f64, on: Box<dyn Fn(f64) -> Does + 'a>| -> Element<'a, Message> {
        let all: Vec<String> = TIMES.iter().map(|b| beats(*b)).collect();
        list(all, Some(beats(now)), move |n| set(on(TIMES.into_iter().find(|b| beats(*b) == n).unwrap_or(now))))
    };
    let slide = move |now: f32, lo: f32, on: Box<dyn Fn(f32) -> Does + 'a>| -> Element<'a, Message> {
        slider(lo..=1.0, now, move |v| set(on(v)))
            .step(0.01_f32)
            .on_release(Message::Released)
            .style(fader(MINT()))
            .width(Fill)
            .into()
    };
    let steps = move |now: i32, lo: i32, hi: i32, by: i32, on: Box<dyn Fn(i32) -> Does + 'a>| -> Element<'a, Message> {
        row![
            small("-", false, VIOLET(), set(on((now - by).max(lo)))),
            said(format!("{now:+}").trim_start_matches(if lo >= 0 { '+' } else { ' ' }).to_string()),
            small("+", false, VIOLET(), set(on((now + by).min(hi)))),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    };
    let line = |a: &'static str, b: Element<'a, Message>| -> Element<'a, Message> {
        row![word(a), b].spacing(4).align_y(Alignment::Center).into()
    };
    let mut body = column![
        row![
            text(f.does.name()).size(13).font(SANS).color(if f.on { MINT() } else { DIM() }).width(Fill),
            small(
                if f.on { "On" } else { "Off" },
                f.on,
                MINT(),
                Message::NoteFx(track, NoteFx { on: !f.on, ..f.clone() })
            ),
            small("Remove", false, ROSE(), Message::RemoveNoteFx(track, f.id)),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
    ]
    .spacing(9);
    match &f.does {
        Does::Arp { order, rate, gate, octaves } => {
            let (order, rate, gate, octaves) = (*order, *rate, *gate, *octaves);
            body = body.push(line(
                "Plays",
                list(Order::ALL.to_vec(), Some(order), move |order| set(Does::Arp { order, rate, gate, octaves })),
            ));
            body =
                body.push(line("Every", times(rate, Box::new(move |rate| Does::Arp { order, rate, gate, octaves }))));
            body = body.push(line(
                "Length",
                slide(gate as f32, 0.05, Box::new(move |g| Does::Arp { order, rate, gate: g as f64, octaves })),
            ));
            body = body.push(line(
                "Octaves",
                steps(octaves as i32, 1, 4, 1, Box::new(move |o| Does::Arp { order, rate, gate, octaves: o as u8 })),
            ));
        }
        Does::Chord { notes } => {
            let of = |c: &(&str, &[u8])| c.1.iter().map(|x| *x as i8).collect::<Vec<i8>>();
            let now = roll::CHORDS.iter().find(|c| of(c) == *notes).map(|c| c.0);
            body = body.push(line(
                "Chord",
                list(roll::CHORDS.iter().map(|c| c.0).collect(), now, move |n| {
                    let c = roll::CHORDS.iter().find(|c| c.0 == n).unwrap_or(&roll::CHORDS[0]);
                    set(Does::Chord { notes: c.1.iter().map(|x| *x as i8).collect() })
                }),
            ));
        }
        Does::Scale { root, scale } => {
            let (root, scale) = (*root, *scale);
            const ROOTS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
            body = body.push(line(
                "Key",
                list(ROOTS.to_vec(), ROOTS.get(root as usize).copied(), move |r| {
                    set(Does::Scale { root: ROOTS.iter().position(|x| *x == r).unwrap_or(0) as u8, scale })
                }),
            ));
            body = body.push(line(
                "Scale",
                list(roll::SCALES.iter().map(|s| s.0).collect(), roll::SCALES.get(scale).map(|s| s.0), move |n| {
                    set(Does::Scale { root, scale: roll::SCALES.iter().position(|s| s.0 == n).unwrap_or(0) })
                }),
            ));
        }
        Does::Length { beats } => {
            body = body.push(line("Length", times(*beats, Box::new(|beats| Does::Length { beats }))));
        }
        Does::Velocity { add, random } => {
            let (add, random) = (*add, *random);
            body = body.push(line("Harder", slide(add, -1.0, Box::new(move |add| Does::Velocity { add, random }))));
            body = body
                .push(line("By chance", slide(random, 0.0, Box::new(move |random| Does::Velocity { add, random }))));
        }
        Does::Random { chance, range } => {
            let (chance, range) = (*chance, *range);
            body = body
                .push(line("How often", slide(chance, 0.0, Box::new(move |chance| Does::Random { chance, range }))));
            body = body.push(line(
                "How far",
                steps(range as i32, 1, 24, 1, Box::new(move |r| Does::Random { chance, range: r as u8 })),
            ));
        }
        Does::Pitch { semitones } => {
            let s = *semitones as i32;
            body = body.push(line("Notes", steps(s, -48, 48, 1, Box::new(|s| Does::Pitch { semitones: s as i8 }))));
            body = body.push(line("Octaves", steps(s, -48, 48, 12, Box::new(|s| Does::Pitch { semitones: s as i8 }))));
        }
    }
    body.push(text(f.does.words()).size(11).font(SANS).color(DIM())).into()
}

fn card<'a>(body: impl Into<Element<'a, Message>>, width: f32) -> Element<'a, Message> {
    container(body)
        .padding(10)
        .width(width)
        .height(Fill)
        .style(|_| iced::widget::container::Style {
            background: Some(iced::Background::Color(color(0x0e1118))),
            border: iced::Border { color: LINE(), width: 1.0, radius: 8.0.into() },
            ..Default::default()
        })
        .into()
}

/// The parametric EQ's curve, or a spectrum: 20 Hz to 20 kHz across, ±24 dB (curve) or
/// -90..0 dB (spectrum) up.
struct EqCurve<'a> {
    params: &'a [f32],
    rate: f32,
    spectrum: &'a [f32],
    color: iced::Color,
}

impl canvas::Program<Message> for EqCurve<'_> {
    type State = ();
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), color(0x080a0f));
        for hz in [100.0f32, 1000.0, 10000.0] {
            let x = w * (hz / 20.0).log10() / 3.0;
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.0, h), LINE());
            f.fill_text(Text {
                content: if hz >= 1000.0 { format!("{}k", hz / 1000.0) } else { format!("{hz}") },
                position: Point::new(x + 2.0, h - 12.0),
                color: DIM(),
                size: 9.0.into(),
                font: MONO,
                ..Text::default()
            });
        }
        if !self.spectrum.is_empty() {
            let n = self.spectrum.len();
            let path = Path::new(|b| {
                b.move_to(Point::new(0.0, h));
                for (i, db) in self.spectrum.iter().enumerate() {
                    let x = w * (i as f32 + 0.5) / n as f32;
                    let y = h * (1.0 - ((db + 90.0) / 90.0).clamp(0.0, 1.0));
                    b.line_to(Point::new(x, y));
                }
                b.line_to(Point::new(w, h));
                b.close();
            });
            f.fill(&path, alpha(self.color, 0.35));
            return vec![f.into_geometry()];
        }
        f.fill_rectangle(Point::new(0.0, h / 2.0), Size::new(w, 1.0), alpha(DIM(), 0.5));
        let path = Path::new(|b| {
            for i in 0..=(w as usize) {
                let hz = 20.0 * 1000f32.powf(i as f32 / w);
                let db = crate::devices::eq_curve(self.params, hz, self.rate);
                let y = h / 2.0 - db / 24.0 * (h / 2.0 - 4.0);
                if i == 0 { b.move_to(Point::new(0.0, y)) } else { b.line_to(Point::new(i as f32, y)) }
            }
        });
        f.stroke(&path, Stroke::default().with_width(2.0).with_color(self.color));
        vec![f.into_geometry()]
    }
}

/// A heading in Setup.
fn heading<'a>(t: &'static str) -> Element<'a, Message> {
    container(text(t).size(11).font(SANS).color(VIOLET()))
        .padding(iced::Padding { top: 6.0, ..Default::default() })
        .into()
}

/// A setting: its name, its control, and what to know about it.
pub(super) fn line<'a>(name: &'static str, what: Element<'a, Message>, words: &'static str) -> Element<'a, Message> {
    row![text(name).size(12).font(SANS).color(TEXT()).width(110), what, text(words).size(11).font(SANS).color(DIM()),]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
}

/// What starting looks like: a beat to click in, or a song that's already there.
struct Sketch {
    beat: bool,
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
            // kick, snare and hats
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
            // four parts, each with its own tune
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

/// What a plugin's star is kept by.
fn plugin_key(p: &crate::clap_host::Info) -> String {
    format!("plugin:{}", p.id)
}
