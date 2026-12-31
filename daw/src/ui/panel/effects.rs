// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sound & effects: the chosen track's effects, and the plugins there are.

use super::sound::{INSTRUMENT_W, LAYER_W, layer_card};
use iced::widget::column;

use super::super::room::needs_room;
use super::*;

/// The knobs a modulator has: rate and phase (an LFO), attack, decay, sustain, release.
/// What a knob of one's own is, by its name. (Kept for good: there are never many.)
pub(super) fn named(name: &str) -> &'static ParamSpec {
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
pub(super) fn moved(t: &Track) -> impl Iterator<Item = &Target> {
    t.mods.iter().filter(|m| m.on).flat_map(|m| &m.routes).map(|r| &r.target)
}

/// Which of an effect's controls a line or something else moves.
pub(in crate::ui) fn moving(t: &Track, id: u64) -> Vec<usize> {
    let lines = t.automation.iter().filter(|l| !l.points.is_empty()).map(|l| &l.target);
    let of = |g: &Target| match *g {
        Target::Device { device, param } if device == id => Some(param),
        _ => None,
    };
    lines.chain(moved(t)).filter_map(of).collect()
}

pub(super) const EFFECTS_W: f32 = 340.0;

pub(super) const READY_W: f32 = 400.0;

/// How wide an effect's card is: four knobs, or five for one with many.
/// A looper's buttons, what it's doing, and how far round it is.
pub(super) fn looper_face<'a>(id: u64, col: iced::Color) -> Element<'a, Message> {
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

/// Whether an effect has settings to compare. One that only shows something hasn't, a looper's are what it
/// has recorded, and a box outside is how it's plugged in. A split's are those of the effects in it.
pub(in crate::ui) fn comparable(d: &Device) -> bool {
    !matches!(d.kind.as_str(), "looper" | "outside" | "split")
        && (d.kind.starts_with("clap:")
            || crate::devices::spec(&d.kind).is_some_and(|s| !s.analyzer && s.params.iter().any(|p| !p.hidden)))
}

pub(super) fn device_width(kind: &str) -> f32 {
    if kind == "spectrum" {
        return 380.0;
    }
    if kind == "looper" || kind == "split" {
        return 330.0;
    }
    let shown = crate::devices::spec(kind).map(|s| s.params.iter().filter(|p| !p.hidden).count()).unwrap_or(0);
    let knobs = (if shown > 8 { 5.0 } else { 4.0 }) * (widgets::KNOB_W + 2.0) + 20.0;
    // And room for its name beside all its buttons.
    let name = crate::devices::spec(kind).map_or(0, |s| s.name.chars().count());
    knobs.max(name as f32 * 7.8 + 302.0)
}

pub(super) const NOTE_FX_W: f32 = 176.0;

/// A note effect, before the instrument.
pub(super) fn note_fx_card<'a>(t: &'a Track, f: &'a crate::notefx::NoteFx) -> Element<'a, Message> {
    use crate::notefx::{Does, NoteFx, Order};
    let track = t.id;
    let set = move |does: Does| Message::NoteFx(track, NoteFx { id: f.id, on: f.on, does });
    let word = |s: &'static str| dim(s).width(56);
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
    body.push(dim(f.does.words())).into()
}

/// The parametric EQ's curve, or a spectrum: 20 Hz to 20 kHz across, ±24 dB (curve) or
/// -90..0 dB (spectrum) up.
pub(super) struct EqCurve<'a> {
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

impl App {
    pub(super) fn devices_tab(&self) -> Element<'_, Message> {
        let Some(t) = self.track.and_then(|id| self.set.track(id)) else {
            return container(if self.set.tracks.is_empty() {
                tips::empty("Nothing here yet", "Once there's a track, its sound and its effects show here.")
            } else {
                tips::empty("No track selected", "Click a track on the left. Its sound and effects show here.")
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
                chain = chain.push(say::place(Place::NoteFx(t.id, f.id), card(note_fx_card(t, f), NOTE_FX_W)));
            }
            chain = chain.push(self.instrument_card(t));
        }
        if let Some(c) = self.ready_card(t) {
            chain = chain.push(c);
        }
        for d in self.effects_shown(t) {
            let one = if d.kind == "split" { self.split_card(t, d) } else { self.device_card(t, d) };
            chain = chain.push(say::place(Place::Effect(t.id, d.id), one));
        }

        chain = chain.push(self.effects_card(t));
        // A knob's own menu starts one: this is for those there are.
        if self.all_fx || !t.mods.is_empty() {
            chain = chain.push(self.mod_card(t));
        }
        say::sideways(
            scrollable(container(chain).padding(10))
                .id("devices")
                .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new()))
                .width(Fill)
                .height(Fill),
        )
    }

    /// Those of a track's effects there are cards for: of a split's, one part's at a time.
    pub(super) fn effects_shown<'a>(&self, t: &'a Track) -> Vec<&'a Device> {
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
    pub(super) fn part_shown(&self, split: &Device) -> u8 {
        let n = crate::effects::parts(&split.params).len() as u8;
        self.shown_part.get(&split.id).copied().unwrap_or(0).min(n - 1)
    }

    /// An effect's name, and its buttons.
    pub(super) fn effect_head<'a>(&self, t: &Track, d: &Device, name: String) -> iced::widget::Row<'a, Message> {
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
    pub(super) fn split_card<'a>(&'a self, t: &'a Track, d: &'a Device) -> Element<'a, Message> {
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
            row![dim("Split into"), choice(id)].spacing(6).align_y(Alignment::Center),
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
                    .shows(say::db)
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
                    dim(says).width(Fill),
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
        for (_, kinds) in tips::EFFECTS {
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
        // Where one part ends and the next begins.
        let by_pitch = names[0] == "Lows";
        if by_pitch {
            let mut r = row![].spacing(2);
            for i in 5..4 + names.len() {
                let p = &spec.params[i];
                let menu = Message::KnobMenu(
                    tid,
                    Target::Device { device: id, param: i },
                    tips::plain(&p.label).into(),
                    p.def,
                );
                let on = move |x| Message::DeviceParam(id, i, x);
                r = r.push(self.knob_with(p, d.params[i], col, false, None, Some(menu), on));
            }
            body = body.push(r);
        } else {
            body = body.push(dim("Press a part to see its effects, on the right"));
        }
        self.effect_card(body.into(), &d.kind)
    }

    /// An effect's card. Where the panel's low, it scrolls: nothing on it is out of reach.
    pub(super) fn effect_card<'a>(&self, body: Element<'a, Message>, kind: &str) -> Element<'a, Message> {
        if self.panel_h() < PANEL_H {
            let room = iced::Padding::ZERO.right(10);
            return card(scrollable(container(body).padding(room)), device_width(kind) + 10.0);
        }
        card(body, device_width(kind))
    }

    /// How wide the list of effects to add is: a little less in a small window, so that beside what
    /// comes before it's all there.
    pub(super) fn effects_w(&self, t: &Track) -> f32 {
        let room = self.size.0 - 20.0 - self.before_effects(t);
        // Where that's not enough it scrolls, and has what it likes.
        if self.all_fx || room < EFFECTS_W - 60.0 { EFFECTS_W } else { room.min(EFFECTS_W) }
    }

    /// How much there is before it: the instrument, and the effects there are.
    pub(super) fn before_effects(&self, t: &Track) -> f32 {
        let inst = if t.kind == Kind::Instrument { INSTRUMENT_W + 8.0 } else { 0.0 };
        let notes = t.note_fx.len() as f32 * (NOTE_FX_W + 8.0) + if t.hears.is_some() { LAYER_W + 8.0 } else { 0.0 };
        let ready = if self.ready_shown(t) { READY_W + 8.0 } else { 0.0 };
        inst + notes + ready + self.effects_shown(t).iter().map(|d| device_width(&d.kind) + 8.0).sum::<f32>()
    }

    /// The sets of effects that suit what's on a track, where there's room to say what each does.
    pub(in crate::ui) fn ready_for(t: &Track) -> &'static [&'static str] {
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
    pub(in crate::ui) fn ready_shown(&self, t: &Track) -> bool {
        let trying = |d: &Device| self.chain_put.as_ref().is_some_and(|p| p.0 == t.id && p.1.contains(&d.id));
        !Self::ready_for(t).is_empty() && !self.all_fx && t.devices.iter().all(trying)
    }

    /// Whole sets of effects to try, one after another.
    pub(super) fn ready_card<'a>(&'a self, t: &'a Track) -> Option<Element<'a, Message>> {
        if !self.ready_shown(t) {
            return None;
        }
        let of = FxOf::All(t.id);
        let now = if t.devices.is_empty() { "" } else { self.chain_name.as_str() };
        let mut list = column![container(dim("Ready-made: press one, and listen")).padding([4, 0])].spacing(6);
        let none = (!t.devices.is_empty()).then_some(("None", "As it was, with no effects"));
        let sets = crate::presets::CHAINS.iter().filter(|c| Self::ready_for(t).contains(&c.0)).map(|c| (c.0, c.1));
        for (name, words) in sets.chain(none) {
            let b = button(text(name).size(12).font(SANS).width(Fill).align_x(Alignment::Center))
                .padding([4, 7])
                .width(124)
                .style(chip(now == name, track_color(t.color)))
                .on_press(Message::UseFx(of, name.into()));
            list = list.push(row![b.on(now == name), dim(words)].spacing(10).align_y(Alignment::Center));
        }
        Some(card(scrollable(container(list).padding(iced::Padding::ZERO.right(14))), READY_W))
    }

    /// Effects to add, by what they're for.
    pub(super) fn effects_card<'a>(&'a self, t: &'a Track) -> Element<'a, Message> {
        let id = t.id;
        let of = FxOf::All(id);
        let mut head = row![
            // Short, where there's a list beside it.
            dim(if t.devices.is_empty() && !self.ready_shown(t) { "Effects" } else { "Add an effect" }).width(Fill),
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
            // The ones most songs use, each with what it does.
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
                let words = tips::EFFECTS.iter().flat_map(|e| e.1).find(|e| e.0 == kind).map_or("", |e| e.1);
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
                list = list.push(row![b.on_press(m), dim(words)].spacing(10).align_y(Alignment::Center));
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
            list =
                list.push(row![dim("Notes").width(66), container(r.wrap().vertical_spacing(4)).width(Fill)].spacing(4));
        }
        let mut known: Vec<&str> = Vec::new();
        for (heading, kinds) in tips::EFFECTS {
            let mut r = row![].spacing(4);
            for (kind, words) in *kinds {
                let Some(d) = crate::devices::spec(kind) else { continue };
                known.push(kind);
                let b = button(text(d.name).size(11).font(SANS))
                    .padding([4, 7])
                    // The one the first steps suggest is lit, or it'd have to be found.
                    .style(if *kind == "delay" && self.pointing_at(4) {
                        chip(true, AMBER())
                    } else {
                        chip(false, track_color(t.color))
                    })
                    .on_press(Message::AddDevice(id, d.kind.to_string()));
                r = r.push(tip(b, *words, "", Position::Top));
            }
            list = list
                .push(row![dim(*heading).width(66), container(r.wrap().vertical_spacing(4)).width(Fill)].spacing(4));
        }
        debug_assert!(crate::devices::all().iter().all(|d| known.contains(&d.kind)), "an effect isn't listed");
        list = list.push(dim("Plugins are in Browse. Sound goes through effects from left to right."));
        card(scrollable(container(list).padding(iced::Padding::ZERO.right(14))), EFFECTS_W)
    }

    pub(super) fn device_card<'a>(&'a self, t: &'a Track, d: &'a Device) -> Element<'a, Message> {
        let Some(spec) = crate::devices::spec(&d.kind) else { return Space::new().into() };
        let col = if d.on { track_color(t.color) } else { DIM() };
        let id = d.id;
        let tid = t.id;
        let of = FxOf::One(id);
        // One that's in a split says which part it's for.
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
        let plugin = self.plugins.contains_key(&id);
        let automated = moving(t, id);
        let visible: Vec<(usize, &ParamSpec)> =
            (spec.params.iter().enumerate()).filter(|(_, p)| !p.hidden && !needs_room(d, p)).collect();
        if !self.plugins.contains_key(&id) && !visible.is_empty() && d.kind != "looper" {
            head = head.push(self.fx_picker(of, Some(&d.kind), "Presets"));
        }
        let compare = (comparable(d) && d.other.is_none()).then(|| small("A/B", false, AMBER(), Message::Compare(id)));
        let mut body = column![].spacing(6);
        if plugin {
            // A plugin's own things have a line to themselves, or there's no room for its name.
            let own = row![small("Open its window", false, MINT(), Message::PluginWindow(id)), self.preset_picker(id)];
            body = body.push(head).push(own.push(compare).spacing(6).align_y(Alignment::Center));
        } else {
            body = body.push(head.push(compare));
        }
        if d.other.is_some() {
            body = body.push(self.compare_row(d));
        }
        if self.keeping_fx.as_ref().is_some_and(|k| k.0 == of) {
            body = body.push(self.fx_name(Some(&d.kind)));
        }
        // What the device shows: a curve, a spectrum, a pitch, a meter.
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
            "convolve" => body = body.push(self.room_face(d, col)),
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
                        dim("LUFS short-term")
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
                    dim(what),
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
        // An equalizer's bands a row each, under what isn't a band's.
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
                    tips::plain(&p.label).into(),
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

    /// The two settings being compared: which is heard, and what to do with them. Either letter goes to the
    /// other, so that it can be done over and over without looking.
    fn compare_row<'a>(&self, d: &Device) -> Element<'a, Message> {
        let id = d.id;
        let (heard, other) = d.letters();
        let mut r = row![
            small("A", heard == "A", AMBER(), Message::Compare(id)),
            small("B", heard == "B", AMBER(), Message::Compare(id)),
            Space::new().width(Fill),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if !self.is_same(d) {
            r = r.push(small(format!("Copy to {other}"), false, VIOLET(), Message::CompareCopy(id)));
        }
        r.push(small(format!("Keep {heard}"), false, MINT(), Message::CompareKeep(id))).into()
    }

    /// Settings to choose from: one's own, then the ready-made.
    pub(super) fn fx_picker<'a>(&self, of: FxOf, kind: Option<&str>, words: &'a str) -> Element<'a, Message> {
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
        // It opens upwards: a list shorter than its room would hang in the air.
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
    pub(super) fn fx_name(&self, kind: Option<&str>) -> Element<'_, Message> {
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

    /// A plugin's presets: load one, or keep how it is now as a new one.
    /// Tracks for a plugin's other outputs, if it has any.
    pub(super) fn outputs_picker(&self, of: u64) -> Option<Element<'_, Message>> {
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
            return Some(dim("Each output has a track").into());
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
    pub(super) fn makes_notes(&self, t: &Track) -> bool {
        let does = |id: &u64| self.plugins.get(id).is_some_and(|p| p.offers.notes);
        does(&t.id) || t.devices.iter().any(|d| does(&d.id))
    }

    /// A button that has another track play the notes a plugin makes, if it makes any.
    pub(super) fn plays_made(&self, t: &Track) -> Option<Element<'_, Message>> {
        // A layer can't be a layer's: it would be a riddle.
        (t.hears.is_none() && self.makes_notes(t))
            .then(|| small("Play its notes", false, AMBER(), Message::PlayMade(t.id)))
    }

    pub(super) fn plugin_list(&self) -> Element<'_, Message> {
        let mut list = column![
            row![
                small("Look for plugins", false, VIOLET(), Message::ScanPlugins),
                tip(
                    dim("Instruments and effects from other makers, once you've installed them"),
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
            let mut r = row![text(p.name.clone()).size(12).font(SANS).width(200), dim(p.vendor.clone()).width(140),]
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
}
