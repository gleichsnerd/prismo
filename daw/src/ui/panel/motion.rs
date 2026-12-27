// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Motion: what moves a control over and over, or as notes play.

use iced::widget::column;

use super::*;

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
                        say::vertical_slider(-1.0..=1.0, *v, move |x| Message::ModStep(tid, mid, i, x))
                            .named(format!("Step {}", i + 1))
                            .shows(say::percent)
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
                    text(timeline::target_name(&self.set, tid, &r.target))
                        .size(11)
                        .font(SANS)
                        .color(TEXT())
                        .width(Fill),
                    slider(-1.0..=1.0, r.depth, move |v| Message::ModDepth(tid, mid, i, v))
                        .named("How far")
                        .shows(say::percent)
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
        let mut targets = arrange::lane_targets(&self.set, t);
        targets.retain(|(_, g)| !matches!(g, Target::Knob { .. }));
        if t.kind == Kind::Instrument {
            for p in crate::params::instrument(&t.instrument) {
                let tg = Target::Instrument { id: p.id.clone() };
                if !p.hidden && !targets.iter().any(|(_, x)| *x == tg) {
                    targets.push((timeline::target_name(&self.set, tid, &tg), tg));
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
