// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Motion: what moves a control over and over, or as notes play.

use iced::widget::column;

use super::*;
use crate::model::Modulator;

/// How long a recording goes on.
pub(super) const RECORD: [&str; 2] = ["Until you stop", "Only inside the loop"];

/// The rest of what can move a knob: what it's called here, and to `Message::AddModOf`.
pub(super) const MORE_MOTION: [(&str, &str); 4] =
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
            // One that follows a sound, by how loud it is.
            ParamSpec::new("attack", "Rises in", "s", 0.001, 10.0, 0.01).log(),
            ParamSpec::new("release", "Falls in", "s", 0.001, 10.0, 0.2).log(),
        ]
    })
}

/// A modulator's shape over a few cycles (an LFO) or its rise and fall (an envelope), with where
/// it is now.
pub(super) struct ModShape<'a> {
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
                // Two cycles, ending at the playhead.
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
                // A rough loudness curve, as a hint.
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

impl App {
    /// The track's LFOs and envelopes: pick one to see its shape, its knobs and what it moves.
    pub(super) fn mod_card<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let id = t.id;
        let more = |name| MORE_MOTION.iter().find(|m| m.0 == name).map_or("Knob", |m| m.1);
        let head = row![
            dim("Motion").width(Fill),
            small("+ In time", false, VIOLET(), Message::AddMod(id, false)),
            small("+ On each note", false, VIOLET(), Message::AddMod(id, true)),
            pick_list(MORE_MOTION.map(|m| m.0).to_vec(), None::<&str>, move |k| Message::AddModOf(id, more(k).into()))
                .named("Add more motion")
                .placeholder("+ more")
                .width(98)
                .text_size(11)
                .padding([4, 6])
                .style(picker),
        ]
        .spacing(4);
        let Some(first) = t.mods.first() else {
            let about = "These turn knobs for you, over and over in time with the song, or each time a note plays. \
                         The quickest way: point at a knob, press its \u{2026} and choose Make it move by itself";
            return card(column![head, dim(about)].spacing(6), 300.0);
        };
        let chosen = t.mods.iter().find(|m| Some(m.id) == self.mod_sel).unwrap_or(first);
        let color = track_color(t.color);
        let names = t.mods.iter().map(|m| small(&m.name, m.id == chosen.id, color, Message::ModSelect(m.id)));
        let names = scrollable(row(names).spacing(4))
            .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(2).scroller_width(2)));
        let (settings, knobs) = self.mod_controls(t, chosen);
        let controls = row![
            small(if chosen.on { "On" } else { "Off" }, chosen.on, MINT(), Message::ModOn(id, chosen.id)),
            small("x", false, ROSE(), Message::ModRemove(id, chosen.id)),
        ]
        .extend(settings)
        .spacing(4)
        .align_y(Alignment::Center);
        let body = column![
            head,
            names,
            controls,
            row![knobs, self.mod_picture(chosen, color)].align_y(Alignment::Center).spacing(6),
            scrollable(self.mod_routes(id, chosen)).height(Fill),
            self.mod_targets(t, chosen),
        ];
        card(body.spacing(6), 330.0)
    }

    /// What there is to set, which depends on its kind: first what goes in the line at the top, then its knobs.
    fn mod_controls<'a>(&'a self, t: &'a Track, m: &'a Modulator) -> (Vec<Element<'a, Message>>, Element<'a, Message>) {
        let (track, id) = (t.id, m.id);
        let color = track_color(t.color);
        let specs = mod_specs();
        // `field`: which setting it is, for `Message::ModSet`.
        let knob = |field: usize, spec: usize, now: f32| {
            self.knob(&specs[spec], now, color, false, move |v| Message::ModSet(track, id, field, v))
        };
        let knobs = |all: Vec<Element<'a, Message>>| Element::from(row(all).spacing(2));
        match m.source {
            Source::Lfo { wave, beats, phase } => {
                let named = |name| Wave::ALL.into_iter().find(|w| w.plain() == name).unwrap_or_default();
                let shapes = Wave::ALL.map(|w| w.plain()).to_vec();
                let shape = pick_list(shapes, Some(wave.plain()), move |name| Message::ModWave(track, id, named(name)))
                    .named("Shape")
                    .text_size(11)
                    .padding([4, 6])
                    .style(picker);
                (vec![shape.into()], knobs(vec![knob(0, 0, beats), knob(1, 1, phase)]))
            }
            Source::Knob { .. } => {
                let name = text_input("Name it", &m.name)
                    .on_input(move |v| Message::ModName(track, id, v))
                    .on_submit(Message::Released)
                    .size(12)
                    .padding([4, 7])
                    .width(Fill)
                    .style(field);
                (vec![name.into()], knobs(vec![self.own_knob(t, m, color)]))
            }
            Source::Envelope { attack, decay, sustain, release } => {
                let all = [(2, attack), (3, decay), (4, sustain), (5, release)];
                (vec![], knobs(all.map(|(field, now)| knob(field, field, now)).into()))
            }
            Source::Follower { track: follows, attack, release, gain } => {
                const ITSELF: &str = "Itself";
                let now = follows.and_then(|s| self.set.track(s)).map_or(ITSELF.into(), |x| x.name.clone());
                let others = self.set.tracks.iter().filter(|x| x.id != track).map(|x| x.name.clone());
                let all: Vec<String> = [ITSELF.into()].into_iter().chain(others).collect();
                let list = pick_list(all, Some(now), move |n| Message::ModFollow(track, id, n))
                    .named("Follows")
                    .text_size(11)
                    .padding([4, 6])
                    .style(picker);
                (vec![list.into()], knobs(vec![knob(2, 8, attack), knob(5, 9, release), knob(6, 6, gain)]))
            }
            Source::Steps { beats, ref values } => {
                let count = vec![
                    small("-", false, VIOLET(), Message::ModStepCount(track, id, -1)),
                    text(format!("{} steps", values.len())).size(11).font(MONO).into(),
                    small("+", false, VIOLET(), Message::ModStepCount(track, id, 1)),
                ];
                let step = |(i, now): (usize, &f32)| {
                    say::vertical_slider(-1.0..=1.0, *now, move |v| Message::ModStep(track, id, i, v))
                        .named(format!("Step {}", i + 1))
                        .shows(say::percent)
                        .step(0.01_f32)
                        .on_release(Message::Released)
                        .height(KNOB_H)
                        .width(10)
                        .into()
                };
                let steps = row(values.iter().enumerate().map(step)).spacing(1);
                (count, knobs(vec![knob(0, 0, beats), steps.into()]))
            }
            Source::Wish { ref text, beats, .. } => {
                let code = text_input("an expression of x", text)
                    .on_input(move |v| Message::ModExpr(track, id, v))
                    .on_submit(Message::Released)
                    .font(MONO)
                    .size(11)
                    .padding([2, 4])
                    .width(200)
                    .style(field);
                (vec![code.into()], knobs(vec![knob(0, 0, beats)]))
            }
        }
    }

    /// Its shape. A knob has none: there it says what to do with it.
    fn mod_picture<'a>(&'a self, m: &'a Modulator, color: iced::Color) -> Element<'a, Message> {
        if m.turned().is_none() {
            let shape = ModShape { m, beat: self.playhead, color };
            return iced::widget::canvas(shape).width(Fill).height(KNOB_H).into();
        }
        let words = if m.routes.is_empty() {
            "Turns nothing yet. Point at another knob, press its \u{2026} and choose to turn it with this one"
        } else {
            "Turns these. Drag to say how far each goes, and which way"
        };
        dim(words).width(Fill).into()
    }

    /// What it moves, and how far each goes.
    fn mod_routes<'a>(&'a self, track: u64, m: &'a Modulator) -> Element<'a, Message> {
        let id = m.id;
        let title = (!m.routes.is_empty() && m.turned().is_none()).then(|| dim("What it moves, and how far"));
        let mut list = column![title].spacing(3);
        for (i, route) in m.routes.iter().enumerate() {
            let depth = slider(-1.0..=1.0, route.depth, move |v| Message::ModDepth(track, id, i, v))
                .named("How far")
                .shows(say::percent)
                .step(0.01_f32)
                .on_release(Message::Released)
                .style(either_way(AMBER(), (route.depth + 1.0) / 2.0))
                .width(90);
            let line = row![
                text(timeline::target_name(&self.set, track, &route.target))
                    .size(11)
                    .font(SANS)
                    .color(TEXT())
                    .width(Fill),
                depth,
                text(format!("{:+.0}%", route.depth * 100.0)).size(11).font(MONO).color(DIM()).width(40),
                small("x", false, ROSE(), Message::ModUnroute(track, id, i)),
            ];
            list = list.push(line.spacing(6).align_y(Alignment::Center));
        }
        list.into()
    }

    /// Every control it could move.
    fn mod_targets<'a>(&'a self, t: &'a Track, m: &Modulator) -> Element<'a, Message> {
        let track = t.id;
        let mut targets = arrange::lane_targets(&self.set, t);
        targets.retain(|(_, target)| !matches!(target, Target::Knob { .. }));
        if t.kind == Kind::Instrument {
            for param in crate::params::instrument(&t.instrument).iter().filter(|p| !p.hidden) {
                let target = Target::Instrument { id: param.id.clone() };
                if targets.iter().all(|(_, x)| *x != target) {
                    targets.push((timeline::target_name(&self.set, track, &target), target));
                }
            }
        }
        let names: Vec<String> = targets.iter().map(|(name, _)| name.clone()).collect();
        let choose = move |name: String| {
            let target = targets.iter().find(|t| t.0 == name).map_or(Target::Volume, |t| t.1.clone());
            Message::ModRoute(track, target)
        };
        pick_list(names, None::<String>, choose)
            .placeholder(if m.routes.is_empty() { "Choose what it moves…" } else { "Move something else, too…" })
            .text_size(11)
            .padding([4, 6])
            .style(picker)
            .into()
    }
}
