// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sound & effects: the sound the chosen track plays, and its knobs.

use super::effects::{moved, named};
use iced::widget::column;

use super::*;

/// An instrument's kind as Browse puts it, and its name without that.
pub(super) fn kind_of(label: &str) -> (&'static str, &str) {
    if label.starts_with("Drum kit") {
        return ("Drums", label.split_once(" · ").map_or("Plain kit", |l| l.1));
    }
    let (group, name) = label.split_once(" · ").unwrap_or(("", label));
    let kind = match group {
        "Mine" => "Mine",
        "My gear" => "My gear",
        "Real" => "Real",
        "SoundFont" => "SoundFont",
        "SFZ" => "SFZ",
        // The sampler's two
        "Sampler" if name == "Keys" => "Keys",
        "Sampler" => "Pad",
        _ => crate::sounds::GROUPS.into_iter().find(|g| *g == group).unwrap_or("Synth"),
    };
    (kind, name)
}

pub(super) const INSTRUMENT_W: f32 = 10.0 * (widgets::KNOB_W + 2.0) + 20.0;

pub(super) const LAYER_W: f32 = 214.0;

/// Which of another track's notes a layer plays.
pub(super) fn layer_card<'a>(t: &'a Track, h: crate::model::Hears, from: &str, makes: bool) -> Element<'a, Message> {
    use crate::model::Hears;
    let set = move |h: Hears| Message::Hears(t.id, Some(h));
    let word = |s: &'static str| dim(s).width(56);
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
                .shows(say::percent)
                .step(0.01_f32)
                .on_release(Message::Released)
                .style(fader(AMBER())),
        ]
        .align_y(Alignment::Center),
        row![
            word("Hardest"),
            slider(0.0..=1.0, h.hard, move |v| set(Hears { hard: v.max(h.soft), ..h }))
                .named("Hardest")
                .shows(say::percent)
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

/// What a plugin's star is kept by.
pub(super) fn plugin_key(p: &crate::clap_host::Info) -> String {
    format!("plugin:{}", p.id)
}

impl App {
    pub(super) fn knob<'a>(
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
    pub(super) fn knob_with<'a>(
        &'a self,
        spec: &'a ParamSpec,
        value: f32,
        col: iced::Color,
        automated: bool,
        says: Option<String>,
        menu: Option<Message>,
        on: impl Fn(f32) -> Message + 'a,
    ) -> Element<'a, Message> {
        let mut knob = self.knob_bare(spec, value, col, automated, says, menu.clone(), on);
        if let Some(Message::KnobMenu(track, target, ..)) = &menu {
            knob = say::place(Place::Control(*track, target.clone()), knob);
        }
        match menu {
            Some(m) => iced::widget::mouse_area(knob).on_right_press(m).into(),
            None => knob,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn knob_bare<'a>(
        &'a self,
        spec: &'a ParamSpec,
        value: f32,
        col: iced::Color,
        automated: bool,
        says: Option<String>,
        menu: Option<Message>,
        on: impl Fn(f32) -> Message + 'a,
    ) -> Element<'a, Message> {
        // A choice is a menu, and a switch a switch: only what turns is a knob.
        if spec.stepped() {
            let now = spec.choice(value);
            let on = move |v| Message::Once(Box::new(on(v)));
            let choice: Element<'a, Message> = if spec.is_switch() {
                button(text(tips::plain_choice(&spec.label, &spec.choices[now.min(1)])).size(11).font(SANS))
                    .padding([4, 10])
                    .style(chip(now == 1, col))
                    .on_press(on(spec.choice_value(1 - now)))
                    .into()
            } else {
                let all = &spec.choices;
                let said: Vec<_> = all.iter().map(|c| tips::Said(spec.label.clone(), c.clone())).collect();
                pick_list(said, all.get(now).map(|c| tips::Said(spec.label.clone(), c.clone())), move |c| {
                    on(spec.choice_value(all.iter().position(|x| *x == c.1).unwrap_or(0)))
                })
                .named(tips::plain(&spec.label))
                .text_size(if tips::small_words(spec) { 10 } else { 11 })
                .padding(iced::Padding { top: 5.0, bottom: 4.5, left: 4.0, right: 3.0 })
                .width(widgets::KNOB_W - 2.0)
                .handle(iced::widget::pick_list::Handle::Arrow { size: Some(7.0.into()) })
                .menu_height(260)
                .style(picker)
                .into()
            };
            let name = text(widgets::short(tips::plain(&spec.label))).size(11).font(SANS).color(if automated {
                AMBER()
            } else {
                DIM()
            });
            return tip(
                container(
                    column![container(choice).height(48).center_y(48), name].align_x(Alignment::Center).spacing(3),
                )
                .width(widgets::KNOB_W)
                .height(KNOB_H)
                .center_x(widgets::KNOB_W),
                match tips::explains(spec) {
                    Some(w) => format!("{}: {w}", tips::plain(&spec.label)),
                    None => tips::plain(&spec.label).into(),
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
            match tips::explains(spec) {
                Some(w) => format!("{}: {w}. Drag up or down", tips::plain(&spec.label)),
                None => format!("{}. Drag up or down (Shift for fine)", tips::plain(&spec.label)),
            },
            "",
            Position::Top,
        )
    }

    pub(super) fn instrument_card<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let specs = crate::params::instrument(&t.instrument);
        let col = track_color(t.color);
        let main = crate::params::main(&t.instrument);
        // A few are all main ones: once is enough.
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
        // Looking for something looks everywhere.
        let shown: Vec<&ParamSpec> = main
            .iter()
            .chain(specs)
            .filter(|p| {
                // What an effect that's off would do is nobody's business.
                let fx = p.group.strip_prefix("Effect ").and_then(|n| n.parse().ok());
                let off = fx.is_some_and(|n| crate::devices::inside(&t.instrument, n).is_none());
                if off && !p.id.ends_with("_type") || !tips::does_something(&t.instrument, &p.id) {
                    return false;
                }
                let Some(real) = crate::devices::really(&t.instrument, p) else { return false };
                if filter.is_empty() {
                    p.group == group
                } else {
                    real.label.to_lowercase().contains(&filter)
                        || tips::plain(&real.label).to_lowercase().contains(&filter)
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
                let menu = Message::KnobMenu(id, target, tips::plain(&real.label).into(), p.def);
                let on = move |x| Message::InstParam(id, pid.clone(), x);
                let says = crate::devices::instead_inside(&t.instrument, &p.id);
                r = r.push(self.knob_with(real, v, col, automated.contains(&p.id), says, Some(menu), on));
            }
            grid = grid.push(r);
        }
        // A plugin isn't among the choices, but it's still what's chosen.
        let selected = Some(t.sound());
        // Its main controls are all most sounds need: the rest, and looking among them, when asked.
        let few = group == crate::params::MAIN && self.filter.is_empty() && specs.len() > main.len();
        // And some have no others.
        let all = !main.is_empty() && specs.is_empty();
        let rest = groups.get(1).cloned();
        // Nor is one lot of them a choice, or a handful something to search.
        let choice = !few && !all && groups.len() > 1;
        let many = choice || !few && !all && specs.len() > 16;
        // The way to all that can be done with it, beside its name.
        let studio = self.view != View::Studio && !matches!(t.instrument, crate::model::Instrument::Plugin { .. });
        let head = row![
            container(Space::new()).width(10).height(10).style(fill(col)),
            text(&t.name).size(14).font(SANS).color(TEXT()),
            pick_list(self.sound_menu(t), selected, move |c| pick_sound(id, c))
                .named("Sound")
                .text_size(12)
                .padding([4, 7])
                .style(picker),
            studio.then(|| small("Open in Studio", false, BLUE(), Message::SetView(View::Studio))),
            choice.then(|| tip(
                {
                    use crate::ui::tips::{Nth, plain_group};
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
        // A plugin's own things have a line to themselves: they don't fit on the first.
        let mut head = column![head].spacing(6);
        if self.plugins.contains_key(&id) {
            head = head.push(
                row![
                    small("Open its window", false, MINT(), Message::PluginWindow(id)),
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
        if t.instrument.wants_voice() {
            head = head.push(self.speaks_with(t));
        }
        if t.instrument.given().1 > 0 {
            head = head.push(self.drone_line(t));
        }
        if let Some(o) = (0..3).find(|o| crate::studio::recorded::waiting(&t.instrument, *o)) {
            let says = format!("Wave {} is silent till it has a recording", crate::studio::waves::NAMES[o]);
            let choose = Message::StudioWaveOf(o, super::super::waves::WaveDo::PickSample);
            head = head.push(row![dim(says), small("Choose one…", false, MINT(), choose)].spacing(8));
        }
        let empty = (specs.is_empty() && main.is_empty())
            .then(|| dim("It has no controls to show here. Its window has them all"));
        // The scroll bar has room of its own beside them.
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
            body = body.push(dim(
                "Left is the note, a volt an octave. If its octaves are too wide or too narrow, turn Card gives till they're right. The sound card's outputs have to be DC coupled. Never plug these outputs into speakers",
            ));
        }
        if matches!(t.instrument, crate::model::Instrument::Gear { hear: None, .. }) {
            body = body
                .push(dim("Effects need its sound: plug it into your sound card, and choose where under Heard from"));
        } else if few {
            let all = rest.map(|g| small("All its controls", false, VIOLET(), Message::InstGroup(g)));
            body = body.push(
                row![
                    dim("These shape the sound most. Point at one and press its \u{2026} to have it change by itself"),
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
    pub(super) fn moves<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        use crate::ui::tips::{Nth, plain_move};
        let (id, inst) = (t.id, &t.instrument);
        let specs = crate::params::instrument(inst);
        let find = |id: String| specs.iter().find(|p| p.id == id);
        let word = |s: &'static str| dim(s);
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
                    // What's gone since is still said, where it's chosen.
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
                            .shows(say::percent)
                            .step(0.01_f32)
                            .on_release(Message::Released)
                            .style(either_way(AMBER(), (v + 1.0) / 2.0))
                            .width(90),
                    )
                    .push(text(say::percent(v)).size(11).font(MONO).width(38))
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

    /// Whose sound a vocoder speaks with.
    fn speaks_with<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        use crate::ui::tips::Nth;
        let (id, with) = (t.id, t.instrument.voice());
        let others: Vec<&Track> = self.set.tracks.iter().filter(|x| x.id != id).collect();
        let ids: Vec<Option<u64>> = std::iter::once(None).chain(others.iter().map(|x| Some(x.id))).collect();
        let names = std::iter::once("Nothing yet".to_string()).chain(others.iter().map(|x| x.name.clone()));
        let all: Vec<Nth> = names.enumerate().map(|(i, n)| Nth(i, n)).collect();
        let now = ids.iter().position(|x| *x == with).unwrap_or(0);
        let now = all.get(now).cloned();
        row![
            dim("Speaks with"),
            tip(
                pick_list(all, now, move |n| Message::SpeaksWith(id, ids.get(n.0).copied().flatten()))
                    .named("Speaks with")
                    .text_size(11)
                    .padding([4, 7])
                    .menu_height(260)
                    .style(picker),
                "The track whose sound it makes into notes: a voice or a beat works best",
                "",
                Position::Top
            ),
            with.is_none().then(|| dim("It's silent till it has something to speak with. Choose a track, then play")),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// How gear's played, and where its sound comes back.
    pub(super) fn gear_line<'a>(
        &'a self,
        id: u64,
        (channel, program, hear, ms): (u8, Option<u8>, Option<crate::model::From>, f32),
        port: &str,
    ) -> Element<'a, Message> {
        use crate::model::From;
        use crate::ui::GearDo;
        use crate::ui::arrange::Choice;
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
                dim("Channel"),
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
                dim("Sound"),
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
                dim("Heard from"),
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
                .push(dim("Wait"))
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
    pub(super) fn own_knob<'a>(
        &'a self,
        t: &Track,
        m: &'a crate::model::Modulator,
        col: iced::Color,
    ) -> Element<'a, Message> {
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
    pub(super) fn own_knobs<'a>(&'a self, t: &'a Track) -> Option<Element<'a, Message>> {
        let own: Vec<_> = t.mods.iter().filter(|m| m.turned().is_some()).collect();
        if own.is_empty() {
            return None;
        }
        let mut r = row![dim("Your knobs").width(56)].spacing(4).align_y(Alignment::Center);
        for m in own.into_iter().take(8) {
            r = r.push(self.own_knob(t, m, AMBER()));
        }
        Some(r.into())
    }

    /// Under a sound's controls: keep it, or change it by chance; and a recording's own two.
    pub(in crate::ui) fn make_it_yours<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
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
                r = r.push(dim("You have a sound by this name"));
            } else if !t.devices.is_empty() {
                r = r.push(dim("The track's effects aren't part of it"));
            }
            return r.into();
        }
        if self.view != View::Studio {
            r = r.push(small("+ Layer", false, AMBER(), Message::AddLayer(id)));
        }
        r = r.push(small("Save this sound", false, MINT(), Message::KeepSound(Some(id))));
        if !matches!(t.instrument, crate::model::Instrument::Gear { .. }) {
            r = r.push(small("Surprise me", false, AMBER(), Message::Surprise(id)));
        }
        if let crate::model::Instrument::Sampler { sample: Some(s), .. } = &t.instrument
            && s.chops.is_empty()
        {
            let notes: Vec<String> = (24..=96).map(roll::key_name).collect();
            let now = roll::key_name(s.note.round().clamp(0.0, 127.0) as u8);
            r = r
                .push(Space::new().width(10))
                .push(tip(
                    row![
                        dim("Its note"),
                        pick_list(notes, Some(now), move |n| {
                            let k = (24..=96).find(|k| roll::key_name(*k) == n).unwrap_or(60);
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

    /// The sounds a track's own menu has: those of the kind it has now, and the way to the rest.
    pub(in crate::ui) fn sound_menu(&self, t: &Track) -> Vec<String> {
        let inst = &t.instrument;
        // One of the user's own is still a bass, say, to look among.
        let label = inst.label();
        let kind = kind_of(&label).0;
        let mut v: Vec<String> = Vec::new();
        if matches!(inst, crate::model::Instrument::Font { .. }) {
            v = self.font_menu(inst);
            v.extend(t.mine.is_some().then(|| t.sound()));
        } else if !matches!(inst, crate::model::Instrument::Plugin { .. }) {
            v.extend(self.choices.iter().filter(|c| kind_of(c).0 == kind).cloned());
            if kind != "Mine" {
                v.extend(self.choices.iter().filter(|c| kind_of(c).0 == "Mine").cloned());
            }
        }
        v.push(MORE.into());
        v
    }

    pub(super) fn preset_picker(&self, owner: u64) -> Element<'_, Message> {
        let Some(p) = self.plugins.get(&owner) else { return Space::new().into() };
        let mut names = presets(&p.info.id);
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
}
