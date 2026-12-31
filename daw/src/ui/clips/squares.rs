// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The squares as they're drawn, and the mouse on them.

use super::*;

pub(super) struct Squares<'a> {
    pub(super) set: &'a Set,
    pub(super) cols: Vec<&'a Track>,
    pub(super) rows: usize,
    pub(super) now: Vec<(u64, u64, f64)>,
    pub(super) at: Option<(u64, usize)>,
    pub(super) track: Option<u64>,
    /// Being recorded into, and whether it's begun.
    pub(super) taking: Option<(u64, usize, bool)>,
    pub(super) blink: bool,
    pub(super) playing: bool,
    /// The squares there are pads for on a controller: the first column and row, and how many.
    pub(super) pads: Option<(usize, usize, usize, usize)>,
    /// What's being dragged here from Browse.
    pub(super) holding: Option<Hear>,
}

#[derive(Default)]
pub(super) struct Hand {
    last: Option<Click>,
    /// A clip picked up: which, from where, and where it is now.
    drag: Option<(u64, Point, Point)>,
    pressed: bool,
    modifiers: keyboard::Modifiers,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Over {
    Scene(usize, bool),
    /// A track's name, or its stop.
    Track(usize, bool),
    /// A square, and whether its starting end.
    Square(usize, usize, bool),
}

impl Squares<'_> {
    fn over(&self, p: Point) -> Option<Over> {
        let row = ((p.y - HEAD) / ROW).floor();
        if p.y >= HEAD && row as usize >= self.rows {
            return None;
        }
        if p.x < SCENES {
            return (p.y >= HEAD).then_some(Over::Scene(row as usize, p.x < START + 6.0));
        }
        let c = ((p.x - SCENES) / COL) as usize;
        let x = p.x - SCENES - c as f32 * COL;
        if c >= self.cols.len() {
            return None;
        }
        if p.y < HEAD {
            return Some(Over::Track(c, x > COL - 32.0));
        }
        Some(Over::Square(c, row as usize, x < START))
    }

    /// Where what's held would go: a track that can take it, or a new one, and the row.
    fn landing(&self, what: &Hear, p: Point) -> (Option<usize>, usize) {
        let row = (((p.y - HEAD) / ROW).max(0.0) as usize).min(self.rows - 1);
        let c = ((p.x - SCENES) / COL).floor();
        let c = Some(c as usize).filter(|i| c >= 0.0 && self.cols.get(*i).is_some_and(|t| what.suits(t)));
        let sound = what.whole();
        (c, c.filter(|_| !sound).map_or(row, |c| free(self.set, self.cols[c].id, row)))
    }

    /// Where the "…" is that opens the menu of what's here: on every scene, and on the clip and the
    /// track that are chosen.
    pub(super) fn dots(&self, at: Over) -> Option<Rectangle> {
        let small = |x, y| Some(Rectangle::new(Point::new(x, y), Size::new(28.0, 22.0)));
        match at {
            Over::Scene(r, _) if r < self.set.scenes.len() => {
                small(SCENES - 34.0, HEAD + r as f32 * ROW + ROW / 2.0 - 11.0)
            }
            Over::Square(c, r, _) if self.at == Some((self.cols[c].id, r)) && self.clip(c, r).is_some() => {
                let q = self.rect(c, r);
                small(q.x + q.width - 28.0, q.y)
            }
            Over::Track(c, _) if self.track == Some(self.cols[c].id) => {
                small(SCENES + c as f32 * COL + COL - 68.0, HEAD / 2.0 - 13.0)
            }
            _ => None,
        }
    }

    fn menu(&self, at: Over) -> Option<MenuOf> {
        match at {
            Over::Square(c, r, _) => Some(MenuOf::Square(self.cols[c].id, r)),
            Over::Scene(r, _) if r < self.set.scenes.len() => Some(MenuOf::Scene(r)),
            Over::Scene(..) => None,
            Over::Track(c, _) => Some(MenuOf::Track(self.cols[c].id)),
        }
    }

    fn rect(&self, c: usize, r: usize) -> Rectangle {
        square(c, r)
    }

    /// The top square of a track with no clips at all: it says what it's for, and one click does it.
    /// The square under a new track's first, which has something ready-made to begin with, as Arrange does.
    fn ready(&self, c: usize, r: usize) -> bool {
        self.cols.get(c).is_some_and(|t| {
            let bare = t.slots.is_empty() && t.clips.is_empty() && t.hears.is_none();
            r == 1 && t.kind == Kind::Instrument && bare && !t.arm && self.taking.is_none()
        })
    }

    fn first(&self, c: usize, r: usize) -> bool {
        r == 0 && (0..self.rows).all(|r| self.clip(c, r).is_none())
    }

    fn clip(&self, c: usize, r: usize) -> Option<&Clip> {
        there(self.set, self.cols[c].id, r)
    }

    // ---- drawing

    /// The top of a column: the track's name, and what stops it.
    fn draw_track(&self, f: &mut Frame, column: usize, over: Option<Over>, pointer: Option<Point>) {
        let t = self.cols[column];
        let x = SCENES + column as f32 * COL;
        let color = track_color(t.color);
        let chosen = self.track == Some(t.id);
        let line = alpha(color, if chosen { 1.0 } else { 0.5 });
        f.fill_rectangle(Point::new(x + 3.0, HEAD - 4.0), Size::new(COL - 6.0, 2.0), line);
        let name = cut(&t.name, if chosen { 9 } else { 13 });
        words(f, name, Point::new(x + 8.0, HEAD / 2.0 - 2.0), if chosen { TEXT() } else { color }, 13.0);
        self.draw_dots(f, Over::Track(column, false), DIM(), pointer);
        // Stop's lit when there's something to stop.
        let (on, next, _) = self.now[column];
        let going = on != 0 && on != NOTHING;
        let stop = if next == NOTHING && self.blink {
            TEXT()
        } else if going || over == Some(Over::Track(column, true)) {
            ROSE()
        } else {
            alpha(DIM(), 0.5)
        };
        f.fill_rectangle(Point::new(x + COL - 22.0, HEAD / 2.0 - 7.0), Size::new(10.0, 10.0), stop);
        if t.arm {
            f.fill(&Path::circle(Point::new(x + COL - 36.0, HEAD / 2.0 - 2.0), 4.0), ROSE());
        }
    }

    /// The start of a row: its name, and what starts all of it.
    fn draw_scene(&self, f: &mut Frame, row: usize, over: Option<Over>, pointer: Option<Point>, width: f32) {
        let y = HEAD + row as f32 * ROW + ROW / 2.0;
        let hot = matches!(over, Some(Over::Scene(r, _)) if r == row);
        if let Some(scene) = self.set.scenes.get(row) {
            let clips = (0..self.cols.len()).filter_map(|c| self.clip(c, row).map(|clip| self.now[c].0 == clip.id));
            let (count, on) = clips.fold((0, 0), |(count, on), plays| (count + 1, on + plays as usize));
            let color = match (count > 0 && on == count, hot) {
                (true, _) => MINT(),
                (_, true) => TEXT(),
                _ => mix(DIM(), TEXT(), 0.4),
            };
            if count > 0 {
                f.fill(&triangle(Point::new(18.0, y), 13.0), color);
            }
            words(f, cut(&scene.name, 11), Point::new(36.0, y), color, 13.0);
            let dots = if hot { mix(DIM(), TEXT(), 0.5) } else { alpha(DIM(), 0.7) };
            self.draw_dots(f, Over::Scene(row, false), dots, pointer);
        } else if row == self.set.scenes.len() {
            words(f, "+ Scene".into(), Point::new(36.0, y), if hot { TEXT() } else { DIM() }, 12.0);
        }
        f.fill_rectangle(Point::new(0.0, y + ROW / 2.0), Size::new(width, 1.0), alpha(LINE(), 0.4));
    }

    /// The three dots that open a menu.
    fn draw_dots(&self, f: &mut Frame, at: Over, color: iced::Color, pointer: Option<Point>) {
        let Some(d) = self.dots(at) else { return };
        let hot = pointer.is_some_and(|p| d.contains(p));
        for i in 0..3 {
            let at = Point::new(d.center_x() + (i as f32 - 1.0) * 5.0, d.center_y());
            f.fill(&Path::circle(at, 1.5), if hot { TEXT() } else { color });
        }
    }

    /// What's on a controller's pads: its corners.
    fn draw_pads(&self, f: &mut Frame) {
        let Some((column, row, wide, high)) = self.pads else { return };
        let (right, below) = ((column + wide).min(self.cols.len()), (row + high).min(self.rows));
        if column >= right || row >= below {
            return;
        }
        let (first, last) = (self.rect(column, row), self.rect(right - 1, below - 1));
        let (x0, y0) = (first.x - 3.0, first.y - 3.0);
        let (x1, y1) = (last.x + last.width + 3.0, last.y + last.height + 3.0);
        for (x, y, dx, dy) in
            [(x0, y0, 14.0, 14.0), (x1, y0, -14.0, 14.0), (x0, y1, 14.0, -14.0), (x1, y1, -14.0, -14.0)]
        {
            let corner = Path::new(|p| {
                p.move_to(Point::new(x + dx, y));
                p.line_to(Point::new(x, y));
                p.line_to(Point::new(x, y + dy));
            });
            f.stroke(&corner, Stroke::default().with_width(2.0).with_color(AMBER()));
        }
    }

    /// A square with nothing in it, which says what a press would do. `recording`: a take's going in it, or
    /// (false) is about to.
    fn draw_empty(&self, f: &mut Frame, (column, row): (usize, usize), over: Option<Over>, recording: Option<bool>) {
        let track = self.cols[column];
        let q = self.rect(column, row);
        let shape = outline(q);
        let middle = q.y + q.height / 2.0;
        let (first, second) = (Point::new(q.x + 9.0, middle), Point::new(q.x + 28.0, middle));
        let light = Point::new(q.x + 14.0, middle);
        let chosen = self.at == Some((track.id, row));
        let hot = matches!(over, Some(Over::Square(c, r, _)) if (c, r) == (column, row));
        let edge = if chosen { alpha(TEXT(), 0.7) } else { alpha(LINE(), if hot { 1.0 } else { 0.55 }) };
        f.stroke(&shape, Stroke::default().with_width(1.0).with_color(edge));
        if let Some(begun) = recording {
            f.fill(&shape, alpha(ROSE(), if begun || self.blink { 0.3 } else { 0.08 }));
            f.fill(&Path::circle(light, 5.0), ROSE());
            words(f, if begun { "Recording" } else { "Ready…" }.into(), second, TEXT(), 12.0);
        } else if track.arm {
            f.fill(&Path::circle(light, 4.5), alpha(ROSE(), if hot { 1.0 } else { 0.45 }));
            if hot {
                words(f, "Record here".into(), second, DIM(), 11.0);
            }
        } else if let Some(of) = self.set.source(track.id).filter(|_| row == 0 && !hot && !chosen) {
            // A layer has its notes already.
            words(f, cut(&format!("Plays with {}", of.name), 20), first, DIM(), 11.0);
        } else if self.ready(column, row) {
            let color = if hot { TEXT() } else { track_color(track.color) };
            words(f, crate::ui::panel::ready_made(track).into(), first, color, 11.0);
        } else if hot || chosen || self.first(column, row) {
            words(f, "+".into(), first, if hot { TEXT() } else { DIM() }, 16.0);
            words(f, "Add a clip".into(), second, DIM(), 11.0);
        }
    }

    fn draw_clip(
        &self,
        f: &mut Frame,
        clip: &Clip,
        (column, row): (usize, usize),
        over: Option<Over>,
        pointer: Option<Point>,
    ) {
        let track = self.cols[column];
        let (on, next, into) = self.now[column];
        let q = self.rect(column, row);
        let shape = outline(q);
        let color = track_color(clip.color.unwrap_or(track.color));
        let chosen = self.at == Some((track.id, row));
        let hot = matches!(over, Some(Over::Square(c, r, _)) if (c, r) == (column, row));
        let playing = on == clip.id && self.playing;
        // It blinks till it's its turn.
        let lit = playing || next == clip.id && self.blink;
        let inside = match (playing, hot) {
            (true, _) => 0.26,
            (_, true) => 0.14,
            _ => 0.08,
        };
        f.fill(&shape, alpha(color, inside));
        if lit && !paper() {
            for (width, glow) in [(8.0, 0.07), (4.0, 0.16)] {
                f.stroke(&shape, Stroke::default().with_width(width).with_color(alpha(color, glow)));
            }
        }
        let edge = match (chosen, lit) {
            (true, _) => TEXT(),
            (_, true) => color,
            _ => alpha(color, 0.5),
        };
        let width = if chosen || playing { 1.5 } else { 1.0 };
        f.stroke(&shape, Stroke::default().with_width(width).with_color(edge));
        let start = match (over == Some(Over::Square(column, row, true)), playing) {
            (true, _) => TEXT(),
            (_, true) => color,
            _ => alpha(color, 0.75),
        };
        let middle = q.y + q.height / 2.0;
        f.fill(&triangle(Point::new(q.x + 13.0, middle), 12.0), start);
        let is_empty = clip.notes.is_empty() && clip.audio.is_none();
        let name = Point::new(q.x + START, if is_empty { middle } else { q.y + 12.0 });
        words(f, cut(&clip.name, if chosen { 11 } else { 15 }), name, if playing { TEXT() } else { color }, 12.0);
        self.draw_dots(f, Over::Square(column, row, false), TEXT(), pointer);
        let at = Rectangle::new(Point::new(q.x + START, q.y + 22.0), Size::new(q.width - START - 8.0, q.height - 28.0));
        draw_inside(f, clip, at, color);
        if playing {
            // How far round it is.
            let far = (clip.content_at(into.max(0.0)) / clip.extent().max(0.25)).clamp(0.0, 1.0) as f32;
            let top = Point::new(at.x + far * at.width, q.y + 3.0);
            f.fill_rectangle(top, Size::new(1.5, q.height - 6.0), TEXT());
        }
    }

    /// Where what's being dragged here would go. Without a column, it's on a track of its own.
    fn draw_coming(&self, f: &mut Frame, what: &Hear, column: Option<usize>, row: usize) {
        let mut q = self.rect(column.unwrap_or(self.cols.len()), row);
        let name = Point::new(q.x + 9.0, q.y + 13.0);
        // A sound is for the whole track.
        if what.whole() {
            (q.y, q.height) = (HEAD + 3.0, self.rows as f32 * ROW - 6.0);
        }
        draw_target(f, q);
        words(f, cut(&what.name(), 17), name, TEXT(), 12.0);
        let then = match column {
            None if what.effect() => "goes on a track",
            None => "on a new track",
            Some(_) if what.whole() => "for this track",
            Some(_) => "goes here",
        };
        words(f, then.into(), Point::new(name.x, name.y + 15.0), MINT(), 11.0);
    }
}

fn triangle(at: Point, s: f32) -> Path {
    Path::new(|b| {
        b.move_to(at + Vector::new(-s * 0.45, -s * 0.55));
        b.line_to(at + Vector::new(s * 0.6, 0.0));
        b.line_to(at + Vector::new(-s * 0.45, s * 0.55));
        b.close();
    })
}

fn words(f: &mut Frame, content: String, position: Point, color: iced::Color, size: f32) {
    f.fill_text(Text {
        content,
        position,
        color,
        size: size.into(),
        font: SANS,
        align_y: alignment::Vertical::Center,
        ..Text::default()
    });
}

/// A name that fits: this many letters of it.
fn cut(name: &str, letters: usize) -> String {
    if name.chars().count() <= letters {
        return name.into();
    }
    name.chars().take(letters - 1).chain(['…']).collect()
}

fn outline(q: Rectangle) -> Path {
    Path::rounded_rectangle(q.position(), q.size(), 5.0.into())
}

/// Where something would go if it were let go of.
fn draw_target(f: &mut Frame, q: Rectangle) {
    f.fill(&outline(q), alpha(MINT(), 0.15));
    f.stroke(&outline(q), Stroke::default().with_width(2.0).with_color(MINT()));
}

/// What's in a clip, small: its notes, or something like a wave.
fn draw_inside(f: &mut Frame, clip: &Clip, at: Rectangle, color: iced::Color) {
    let long = clip.extent().max(0.25);
    let low = clip.notes.iter().map(|n| n.key).min().unwrap_or(60) as f32;
    let high = clip.notes.iter().map(|n| n.key).max().unwrap_or(60) as f32;
    for n in clip.notes.iter().filter(|n| n.start < long) {
        let x = at.x + (n.start / long) as f32 * at.width;
        let width = ((n.length.min(long - n.start) / long) as f32 * at.width).max(1.5);
        let y = at.y + (1.0 - (n.key as f32 - low) / (high - low).max(1.0)) * (at.height - 2.0);
        f.fill_rectangle(Point::new(x, y), Size::new(width, 2.0), alpha(color, 0.8));
    }
    if clip.audio.is_some() {
        for i in 0..(at.width / 3.0) as usize {
            let loud = ((i * 7919 + clip.id as usize * 31) % 11) as f32 / 11.0;
            let tall = at.height * (0.25 + 0.7 * loud);
            let top = Point::new(at.x + i as f32 * 3.0, at.y + (at.height - tall) / 2.0);
            f.fill_rectangle(top, Size::new(1.0, tall), alpha(color, 0.5));
        }
    }
}

impl canvas::Program<Message> for Squares<'_> {
    type State = Hand;

    fn update(&self, hand: &mut Hand, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        if let Some(what) = &self.holding {
            return match event {
                Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                    let (c, row) = self.landing(what, cursor.position_in(bounds)?);
                    Some(Action::publish(Message::DropIn(c.map(|c| self.cols[c].id), row)).and_capture())
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) => Some(Action::request_redraw()),
                _ => None,
            };
        }
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                hand.modifiers = *m;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                let p = cursor.position_in(bounds)?;
                let at = cursor.position()?;
                let of = self.menu(self.over(p)?)?;
                Some(Action::publish(Message::OpenMenu(Menu { at, of })).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, hand.last);
                hand.last = Some(click);
                let double = click.double;
                hand.pressed = true;
                let over = self.over(p)?;
                if !double
                    && self.dots(over).is_some_and(|d| d.contains(p))
                    && let Some(of) = self.menu(over)
                {
                    let at = cursor.position()?;
                    return Some(Action::publish(Message::OpenMenu(Menu { at, of })).and_capture());
                }
                let m = match over {
                    Over::Scene(r, _) if r >= self.set.scenes.len() => Message::AddScene,
                    Over::Scene(r, false) if double => Message::SceneRename(Some(self.set.scenes[r].id)),
                    Over::Scene(_, false) => return None,
                    Over::Scene(r, true) => Message::GridScene(r),
                    Over::Track(c, true) => Message::GridStop(Some(self.cols[c].id)),
                    Over::Track(c, false) => Message::SelectTrack(self.cols[c].id),
                    Over::Square(c, r, start) => {
                        let track = self.cols[c].id;
                        match self.clip(c, r) {
                            Some(clip) if start => Message::GridPress(clip.id),
                            Some(clip) => {
                                hand.drag = Some((clip.id, p, p));
                                Message::GridChoose(track, r)
                            }
                            None if self.ready(c, r) => Message::ReadyMade(track),
                            // It says "Add a clip", so it does.
                            None => Message::GridAdd(track, r),
                        }
                    }
                };
                Some(Action::publish(m).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some((_, _, to)) = &mut hand.drag {
                    *to = cursor.position_from(bounds.position())?;
                }
                cursor.position_in(bounds).map(|_| Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                if !std::mem::take(&mut hand.pressed) {
                    return None;
                }
                if let Some((clip, from, to)) = hand.drag.take()
                    && (from.x - to.x).abs().max((from.y - to.y).abs()) > 8.0
                    && let Some(Over::Square(c, row, _)) = self.over(to)
                    && self.clip(c, row).is_none_or(|x| x.id != clip)
                {
                    let track = self.cols[c].id;
                    return Some(Action::publish(Message::GridMove { clip, track, row, copy: hand.modifiers.alt() }));
                }
                Some(Action::publish(Message::GridRelease))
            }
            _ => None,
        }
    }

    fn draw(&self, hand: &Hand, renderer: &Renderer, _: &Theme, bounds: Rectangle, cursor: Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let f = &mut frame;
        let pointer = cursor.position_in(bounds);
        let over = pointer.and_then(|p| self.over(p));
        // Where what's being dragged here would go, and the square its name is written over.
        let coming = self.holding.as_ref().zip(pointer).map(|(what, p)| {
            let (column, row) = self.landing(what, p);
            (what, column, row)
        });
        let covered = coming.map(|(_, column, row)| (column.unwrap_or(self.cols.len()), row));
        for column in 0..self.cols.len() {
            self.draw_track(f, column, over, pointer);
        }
        for row in 0..self.rows {
            self.draw_scene(f, row, over, pointer, bounds.width);
        }
        self.draw_pads(f);
        for (column, track) in self.cols.iter().enumerate() {
            for row in (0..self.rows).filter(|r| covered != Some((column, *r))) {
                let taking = self.taking.filter(|x| (x.0, x.1) == (track.id, row));
                match self.clip(column, row) {
                    Some(clip) if taking.is_none() => self.draw_clip(f, clip, (column, row), over, pointer),
                    _ => self.draw_empty(f, (column, row), over, taking.map(|t| t.2)),
                }
            }
        }
        // A clip that's being moved would go here.
        if let Some((_, from, to)) = hand.drag
            && (from.x - to.x).abs().max((from.y - to.y).abs()) > 8.0
            && let Some(Over::Square(column, row, _)) = self.over(to)
        {
            draw_target(f, self.rect(column, row));
        }
        if let Some((what, column, row)) = coming {
            self.draw_coming(f, what, column, row);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, hand: &Hand, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if self.holding.is_some() && cursor.is_over(bounds) {
            return Interaction::Grabbing;
        }
        if hand.drag.is_some_and(|(_, a, b)| (a.x - b.x).abs().max((a.y - b.y).abs()) > 8.0) {
            return Interaction::Grabbing;
        }
        match cursor.position_in(bounds).and_then(|p| self.over(p)) {
            Some(Over::Scene(r, false)) if r < self.set.scenes.len() => Interaction::default(),
            Some(_) => Interaction::Pointer,
            None => Interaction::default(),
        }
    }
}
