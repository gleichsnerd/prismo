// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The lanes: which clip or point is where, and what the mouse does to it.

use super::draw::draw_lane;
use super::*;

pub struct Lanes<'a> {
    /// How far down is in sight: from and to.
    pub seen: (f32, f32),
    pub set: &'a Set,
    pub pool: &'a Pool,
    pub rows: Vec<Row>,
    pub zoom: f32,
    pub scroll: f64,
    pub playhead: f64,
    pub selected: &'a [u64],
    pub looped: Vec<Looped<'a>>,
    pub track: Option<u64>,
    pub recording: Option<(f64, f64)>,
    /// How loud what's being recorded has been, by track, a fiftieth of a second each, up to now.
    pub waves: Vec<(u64, &'a [f32])>,
    /// How many clicks till it records, if it doesn't yet.
    pub to_go: Option<u32>,
    /// What's being dragged here from Browse.
    pub holding: Option<Hear>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Drag {
    /// Moving the selection: where the grabbed clip started, the pointer's offset into it, the
    /// row it started on, and the move so far (beats, track rows).
    Move {
        grab: f64,
        start: f64,
        row: usize,
        by: f64,
        rows: i32,
        copy: bool,
    },
    Trim {
        clip: u64,
        left: bool,
        start: f64,
        length: f64,
    },
    Box {
        from: Point,
        to: Point,
    },
    Point {
        row: usize,
        index: usize,
        beat: f64,
        value: f32,
    },
    /// The line after a point, bent.
    Bend {
        row: usize,
        index: usize,
        bend: f32,
    },
}

#[derive(Default)]
pub struct LaneState {
    pub(super) drag: Option<Drag>,
    last: Option<Click>,
    modifiers: keyboard::Modifiers,
    /// Where the button went down, until it's plain that something's being dragged.
    pub(super) still: Option<Point>,
}

impl Lanes<'_> {
    pub(super) fn beat(&self, x: f32) -> f64 {
        self.scroll + (x / self.zoom) as f64
    }

    pub(super) fn x(&self, beat: f64) -> f32 {
        ((beat - self.scroll) * self.zoom as f64) as f32
    }

    pub(super) fn looped(&self, track: u64) -> Option<&Looped<'_>> {
        self.looped.iter().find(|l| l.track == track)
    }

    /// The buttons on an instrument track with nothing on it: an empty clip, and one already filled.
    pub(super) fn add_buttons(&self, row: &Row) -> Option<[Rectangle; 2]> {
        let t = self.set.track(row.track)?;
        (row.lane.is_none()
            && t.kind == Kind::Instrument
            && t.hears.is_none()
            && t.clips.iter().all(|c| c.live)
            && self.looped(t.id).is_none()
            && self.recording.is_none())
        .then(|| {
            let at = |x, w| Rectangle::new(Point::new(x, row.y + row.h / 2.0 - 13.0), Size::new(w, 26.0));
            [at(10.0, 94.0), at(112.0, 126.0)]
        })
    }

    pub(super) fn row_at(&self, y: f32) -> Option<usize> {
        self.rows.iter().position(|r| y >= r.y && y < r.y + r.h)
    }

    pub(super) fn clip_rect(&self, row: &Row, start: f64, length: f64) -> Rectangle {
        Rectangle::new(
            Point::new(self.x(start), row.y + 3.0),
            Size::new((length * self.zoom as f64) as f32, row.h - 6.0),
        )
    }

    /// The clip under a point: its row, the clip, and which edge (-1 left, 1 right, 0 body).
    fn hit(&self, p: Point) -> Option<(usize, &Clip, i8)> {
        let ri = self.row_at(p.y)?;
        let row = &self.rows[ri];
        if row.lane.is_some() {
            return None;
        }
        let t = self.set.track(row.track)?;
        t.clips.iter().filter(|c| !c.live).rev().find_map(|c| {
            let r = self.clip_rect(row, c.start, c.length);
            r.contains(p).then(|| {
                let edge = if p.x > r.x + r.width - edge(r.width) {
                    1
                } else if p.x < r.x + edge(r.width) {
                    -1
                } else {
                    0
                };
                (ri, c, edge)
            })
        })
    }

    /// Where a chosen clip's "…" is, as on a track: at the right of what's in sight of it, in a
    /// view this wide, and clear of the edge that makes it longer. A tiny clip has no room for one.
    pub(super) fn dots(&self, r: Rectangle, wide: f32) -> Option<Rectangle> {
        let (from, to) = (r.x.max(0.0), (r.x + r.width).min(wide));
        (to - from >= 52.0).then(|| Rectangle::new(Point::new(to - EDGE - 28.0, r.y), Size::new(28.0, 22.0)))
    }

    /// The chosen clip whose "…" is under a point, and where its menu goes.
    fn dots_at(&self, p: Point, wide: f32) -> Option<(u64, Point)> {
        let (ri, c, _) = self.hit(p)?;
        let d = self.dots(self.clip_rect(&self.rows[ri], c.start, c.length), wide)?;
        (self.selected.contains(&c.id) && d.contains(p)).then(|| (c.id, Point::new(d.x, d.y + d.height)))
    }

    pub(super) fn lane_y(&self, row: &Row, v: f32) -> f32 {
        let (lo, hi, _) = range(self.set, row.track, row.lane.as_ref().unwrap());
        let n = if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
        row.y + 14.0 + (1.0 - n.clamp(0.0, 1.0)) * (row.h - 20.0)
    }

    fn lane_value(&self, row: &Row, y: f32) -> f32 {
        let (lo, hi, _) = range(self.set, row.track, row.lane.as_ref().unwrap());
        let n = 1.0 - ((y - row.y - 14.0) / (row.h - 20.0)).clamp(0.0, 1.0);
        lo + (hi - lo) * n
    }

    /// The handle that bends the line after a point: halfway along, where the line is.
    pub(super) fn bender(&self, row: &Row, p: &[crate::model::Point], i: usize) -> Option<Point> {
        let (a, b) = (p.get(i)?, p.get(i + 1)?);
        let (x0, x1) = (self.x(a.beat), self.x(b.beat));
        let (y0, y1) = (self.lane_y(row, a.value), self.lane_y(row, b.value));
        // Nothing to bend on a flat one, and no room on a short one.
        if x1 - x0 < 28.0 || (y1 - y0).abs() < 8.0 {
            return None;
        }
        Some(Point::new((x0 + x1) / 2.0, y0 + (y1 - y0) * crate::model::bent(0.5, a.bend)))
    }

    pub(super) fn lane_points(&self, row: &Row) -> &[crate::model::Point] {
        self.set
            .track(row.track)
            .and_then(|t| t.lane(row.lane.as_ref().unwrap()))
            .map(|l| l.points.as_slice())
            .unwrap_or(&[])
    }

    /// A clip that's held, where the pointer has it.
    fn follow(&self, drag: &mut Drag, p: Point, grid: f64, free: bool) -> Option<()> {
        match drag {
            Drag::Move { grab, start, row, by, rows, .. } => {
                let to = self.beat(p.x) - *grab;
                let s = if free { to } else { land(self.set, to, self.zoom, grid, Some(*start)) }.max(0.0);
                *by = s - *start;
                let now = self.row_at(p.y).unwrap_or(if p.y < 0.0 { 0 } else { self.rows.len().saturating_sub(1) });
                // Count only track rows.
                let tracks = |i: usize| self.rows[..i].iter().filter(|r| r.lane.is_none()).count() as i32;
                let order: Vec<u64> = self.track_rows().iter().map(|r| r.track).collect();
                (*by, *rows) = edit::as_far(self.set, self.selected, *by, tracks(now) - tracks(*row), &order);
            }
            Drag::Trim { clip, left, start, length } => {
                let (_, c) = self.set.clip(*clip)?;
                let b = self.beat(p.x);
                let b = if free { b } else { land(self.set, b, self.zoom, grid, None) };
                if *left {
                    let s = b.clamp(0.0, c.start + c.length - 0.25);
                    *start = s;
                    *length = c.start + c.length - s;
                } else {
                    *length = (b - c.start).max(0.25);
                }
            }
            _ => {}
        }
        Some(())
    }

    /// Where something let go of at `x` goes.
    pub(super) fn dropped(&self, x: f32, free: bool) -> f64 {
        let b = self.beat(x);
        if free { b } else { land(self.set, b, self.zoom, self.set.snap, None) }.max(0.0)
    }

    /// How far along the view's to go, for a clip held at `x` in something this wide.
    fn past(&self, x: f32, wide: f32) -> f32 {
        const EDGE: f32 = 24.0;
        let over = if x < 0.0 { x } else { (x - (wide - EDGE)).max(0.0) };
        (over * 0.25).clamp(-16.0, 16.0)
    }

    // ---- the mouse

    /// A press on an automation lane: on a point, on the middle of a line to bend it, or for a new one.
    fn press_lane(
        &self,
        state: &mut LaneState,
        ri: usize,
        target: &Target,
        p: Point,
        double: bool,
    ) -> Option<Action<Message>> {
        let (free, grid) = (state.modifiers.alt(), self.set.snap);
        let row = &self.rows[ri];
        let pts = self.lane_points(row);
        // The nearest, of those a hand might have meant.
        let far = |q: &crate::model::Point| Point::new(self.x(q.beat), self.lane_y(row, q.value)).distance(p);
        let near =
            (0..pts.len()).filter(|i| far(&pts[*i]) < 10.0).min_by(|a, b| far(&pts[*a]).total_cmp(&far(&pts[*b])));
        if let Some(i) = near {
            if double {
                state.drag = None;
                let m = Message::RemovePoint { track: row.track, target: target.clone(), index: i };
                return Some(Action::publish(m).and_capture());
            }
            state.drag = Some(Drag::Point { row: ri, index: i, beat: pts[i].beat, value: pts[i].value });
            return Some(Action::request_redraw().and_capture());
        }
        let bend = (0..pts.len())
            .find(|i| self.bender(row, pts, *i).is_some_and(|q| (q.x - p.x).abs() < 8.0 && (q.y - p.y).abs() < 8.0));
        if let Some(i) = bend {
            if double {
                state.drag = None;
                let m = Message::BendPoint { track: row.track, target: target.clone(), index: i, bend: 0.0 };
                return Some(Action::publish(m).and_capture());
            }
            state.drag = Some(Drag::Bend { row: ri, index: i, bend: pts[i].bend });
            return Some(Action::request_redraw().and_capture());
        }
        let beat = snap(self.beat(p.x), grid, free).max(0.0);
        // One just made, pressed again to be moved, isn't to be taken off.
        state.last = None;
        let m = Message::AddPoint { track: row.track, target: target.clone(), beat, value: self.lane_value(row, p.y) };
        Some(Action::publish(m).and_capture())
    }

    /// `edge`: which end of the clip, if it's one of them: -1 or 1.
    fn press_clip(
        &self,
        state: &mut LaneState,
        (ri, clip, edge): (usize, &Clip, i8),
        p: Point,
        bounds: Rectangle,
        double: bool,
    ) -> Option<Action<Message>> {
        if double {
            state.drag = None;
            return Some(Action::publish(Message::OpenClip(clip.id)).and_capture());
        }
        if !state.modifiers.shift()
            && let Some((id, below)) = self.dots_at(p, bounds.width)
        {
            state.drag = None;
            let at = Point::new(bounds.x + below.x, bounds.y + below.y);
            let menu = Menu { at, of: MenuOf::Clip(id, None) };
            return Some(Action::publish(Message::OpenMenu(menu)).and_capture());
        }
        let pick = if state.modifiers.shift() {
            Message::ToggleClip(clip.id)
        } else if self.selected.contains(&clip.id) {
            Message::HoldClips(self.rows[ri].track)
        } else {
            Message::SelectClip(Some(clip.id))
        };
        state.drag = Some(if edge != 0 {
            Drag::Trim { clip: clip.id, left: edge < 0, start: clip.start, length: clip.length }
        } else {
            Drag::Move {
                grab: self.beat(p.x) - clip.start,
                start: clip.start,
                row: ri,
                by: 0.0,
                rows: 0,
                copy: state.modifiers.alt(),
            }
        });
        Some(Action::publish(pick).and_capture())
    }

    fn press_empty(&self, state: &mut LaneState, row: &Row, p: Point, double: bool) -> Option<Action<Message>> {
        let over = self.add_buttons(row).and_then(|b| b.iter().position(|r| r.contains(p)));
        if over == Some(1) {
            state.drag = None;
            return Some(Action::publish(Message::ReadyMade(row.track)).and_capture());
        }
        if over == Some(0) {
            state.drag = None;
            // At the first bar that's all in view.
            let (_, bar, len) = time::bar_of(self.set, self.scroll.max(0.0));
            let start = if self.scroll > bar + 1e-6 { bar + len } else { bar };
            return Some(Action::publish(Message::CreateClip { track: row.track, start }).and_capture());
        }
        if double {
            let t = self.set.track(row.track)?;
            if self.looped(t.id).is_some_and(|l| (l.from..l.to).contains(&self.beat(p.x))) {
                state.drag = None;
                return Some(Action::publish(Message::OpenLoops(t.id)).and_capture());
            }
            if t.kind == Kind::Instrument {
                let (_, start, _) = time::bar_of(self.set, self.beat(p.x).max(0.0));
                return Some(Action::publish(Message::CreateClip { track: row.track, start }).and_capture());
            }
            return None;
        }
        state.drag = Some(Drag::Box { from: p, to: p });
        Some(Action::publish(Message::SelectTrack(row.track)).and_capture())
    }

    /// How much a line between two points bends, for it to go through this height halfway along.
    fn bend_to(&self, row: usize, index: usize, y: f32) -> Option<f32> {
        let r = &self.rows[row];
        let pts = self.lane_points(r);
        let (a, b) = (pts.get(index)?, pts.get(index + 1)?);
        let (y0, y1) = (self.lane_y(r, a.value), self.lane_y(r, b.value));
        // How far along it should be, halfway through.
        let t = ((y - y0) / (y1 - y0)).clamp(0.05, 0.95);
        let bend = (2.0 * (1.0 / t - 1.0).ln() / 6.0).clamp(-1.0, 1.0);
        Some(if bend.abs() < 0.04 { 0.0 } else { bend })
    }

    fn let_go(&self, state: &mut LaneState) -> Option<Action<Message>> {
        let free = state.modifiers.alt();
        let drag = state.drag.take()?;
        if state.still.take().is_some() && !matches!(drag, Drag::Box { .. }) {
            return Some(Action::request_redraw());
        }
        let message = match drag {
            Drag::Move { by, rows, copy, .. } if by != 0.0 || rows != 0 => Message::MoveClips { by, rows, copy },
            Drag::Move { .. } => return Some(Action::request_redraw()),
            Drag::Trim { clip, left, start, length } => Message::TrimClip { clip, left, start, length },
            Drag::Box { from, to } => {
                if (from.x - to.x).abs() < 3.0 && (from.y - to.y).abs() < 3.0 {
                    return Some(Action::publish(Message::Seek(
                        if free { self.beat(from.x) } else { land(self.set, self.beat(from.x), self.zoom, 0.25, None) }
                            .max(0.0),
                    )));
                }
                let (b0, b1) = (self.beat(from.x.min(to.x)), self.beat(from.x.max(to.x)));
                let (y0, y1) = (from.y.min(to.y), from.y.max(to.y));
                let ids = self
                    .rows
                    .iter()
                    .filter(|r| r.lane.is_none() && r.y + r.h > y0 && r.y < y1)
                    .filter_map(|r| self.set.track(r.track))
                    .flat_map(|t| {
                        t.clips.iter().filter(|c| !c.live && c.start < b1 && c.start + c.length > b0).map(|c| c.id)
                    })
                    .collect();
                Message::SelectClips(ids)
            }
            Drag::Bend { row, index, bend } => {
                let r = &self.rows[row];
                if self.lane_points(r).get(index).is_none_or(|p| p.bend == bend) {
                    return Some(Action::request_redraw());
                }
                Message::BendPoint { track: r.track, target: r.lane.clone().unwrap(), index, bend }
            }
            Drag::Point { row, index, beat, value } => {
                let r = &self.rows[row];
                Message::MovePoint { track: r.track, target: r.lane.clone().unwrap(), index, beat, value }
            }
        };
        Some(Action::publish(message))
    }

    fn wheel(&self, state: &LaneState, p: Point, delta: &mouse::ScrollDelta) -> Option<Action<Message>> {
        let (dx, dy) = match delta {
            mouse::ScrollDelta::Lines { x, y } => (x * 40.0, y * 40.0),
            mouse::ScrollDelta::Pixels { x, y } => (*x, *y),
        };
        if state.modifiers.command() || state.modifiers.control() {
            let anchor = self.beat(p.x);
            Some(Action::publish(Message::Zoom { factor: (dy / 200.0).exp(), anchor }).and_capture())
        } else if state.modifiers.shift() || dx.abs() > dy.abs() {
            let d = if dx.abs() > dy.abs() { -dx } else { -dy };
            Some(Action::publish(Message::Scroll((d / self.zoom) as f64)).and_capture())
        } else {
            None
        }
    }
}

impl LaneState {
    /// How far the chosen clips have been moved, along and down, and whether they're to be copied.
    pub(super) fn moving(&self) -> Option<(f64, i32, bool)> {
        match self.drag {
            Some(Drag::Move { by, rows, copy, .. }) if by != 0.0 || rows != 0 => Some((by, rows, copy)),
            _ => None,
        }
    }
}

impl canvas::Program<Message> for Lanes<'_> {
    type State = LaneState;

    fn update(
        &self,
        state: &mut LaneState,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            state.modifiers = *m;
            return None;
        }
        // Something from Browse, let go of over a track, or under them all.
        if self.holding.is_some() {
            return match event {
                Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                    let p = cursor.position_in(bounds)?;
                    let track = self.row_at(p.y).map(|i| self.rows[i].track);
                    let beat = self.dropped(p.x, state.modifiers.alt());
                    Some(Action::publish(Message::DropOn(track, beat)).and_capture())
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) => Some(Action::request_redraw()),
                _ => None,
            };
        }
        // Never mind
        if state.drag.is_some()
            && matches!(
                event,
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                })
            )
        {
            state.drag = None;
            return Some(Action::request_redraw().and_capture());
        }
        // A drag goes on past the edges, where the pointer's over something else.
        let cursor = if state.drag.is_some() { cursor.land() } else { cursor };
        if let Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) = event {
            state.still = cursor.position();
        }
        let free = state.modifiers.alt();
        let grid = self.set.snap;
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                let p = cursor.position_in(bounds)?;
                let at = cursor.position()?;
                let of = match (self.hit(p), self.row_at(p.y).map(|i| &self.rows[i])) {
                    (Some((_, c, _)), _) => MenuOf::Clip(c.id, Some(self.beat(p.x))),
                    (_, Some(r)) if r.lane.is_none() => MenuOf::Lane(r.track, self.beat(p.x).max(0.0)),
                    _ => return None,
                };
                Some(Action::publish(Message::OpenMenu(Menu { at, of })).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, state.last);
                state.last = Some(click);
                let double = click.double;
                let ri = self.row_at(p.y);
                // Automation lanes
                if let Some(ri) = ri
                    && let Some(target) = &self.rows[ri].lane
                {
                    return self.press_lane(state, ri, target, p, double);
                }
                if let Some((ri, clip, edge)) = self.hit(p) {
                    return self.press_clip(state, (ri, clip, edge), p, bounds, double);
                }
                if let Some(ri) = ri {
                    return self.press_empty(state, &self.rows[ri], p, double);
                }
                state.drag = Some(Drag::Box { from: p, to: p });
                Some(Action::publish(Message::SelectClip(None)).and_capture())
            }
            // Held at the edge of what's in view, a clip takes the view along.
            Event::Window(iced::window::Event::RedrawRequested(_))
                if state.still.is_none() && matches!(state.drag, Some(Drag::Move { .. } | Drag::Trim { .. })) =>
            {
                let p = cursor.position_from(bounds.position())?;
                self.follow(state.drag.as_mut()?, p, grid, free)?;
                let by = self.past(p.x, bounds.width);
                if by == 0.0 || by < 0.0 && self.scroll <= 0.0 {
                    return None;
                }
                Some(Action::publish(Message::Scroll((by / self.zoom) as f64)))
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let drag = state.drag.as_mut()?;
                if let (Some(from), Some(to)) = (state.still, cursor.position())
                    && !matches!(drag, Drag::Box { .. })
                    && from.distance(to) < SHAKE
                {
                    return None;
                }
                state.still = None;
                let p = cursor.position_from(bounds.position())?;
                match drag {
                    Drag::Move { .. } | Drag::Trim { .. } => self.follow(drag, p, grid, free)?,
                    Drag::Box { to, .. } => *to = p,
                    Drag::Bend { row, index, bend } => {
                        *bend = self.bend_to(*row, *index, p.y)?;
                    }
                    Drag::Point { row, beat, value, .. } => {
                        let r = &self.rows[*row];
                        *beat = snap(self.beat(p.x), grid, free).max(0.0);
                        *value = self.lane_value(r, p.y);
                    }
                }
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => self.let_go(state),
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                self.wheel(state, cursor.position_in(bounds)?, delta)
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &LaneState,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (f, size) = (&mut frame, bounds.size());
        f.fill_rectangle(Point::ORIGIN, size, BG());
        self.draw_rows(f, size);
        self.draw_grid(f, size);
        for (i, row) in self.rows.iter().enumerate() {
            // A clip being moved can come from a row that's out of sight.
            let in_sight = row.y <= self.seen.1 && row.y + row.h >= self.seen.0;
            let Some(track) = self.set.track(row.track).filter(|_| in_sight || state.moving().is_some()) else {
                continue;
            };
            if let Some(target) = &row.lane {
                draw_lane(f, self, row, i, target, track_color(track.color), state);
                continue;
            }
            if track.kind == Kind::Return {
                self.draw_who_shares(f, row, track);
            }
            self.draw_how_to_fill(f, row, track);
            if let Some(l) = self.looped(track.id) {
                self.draw_looped(f, row, track, l);
            }
            self.draw_clips(f, state, row, track, size.width);
        }
        if let Some((by, rows, _)) = state.moving() {
            self.draw_carried(f, by, rows);
        }
        if let Some(label) = self.label(state) {
            self.draw_label(f, size, label);
        }
        if let Some(Drag::Box { from, to }) = state.drag {
            draw_box(f, from, to);
        }
        if let Some((from, to)) = self.recording {
            self.draw_recording(f, from, to);
        }
        self.draw_playhead(f, size);
        if let (Some(what), Some(p)) = (&self.holding, cursor.position_in(bounds)) {
            self.draw_held(f, size, what, p);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &LaneState, bounds: Rectangle, cursor: Cursor) -> Interaction {
        match state.drag {
            Some(Drag::Bend { .. }) => return Interaction::ResizingVertically,
            Some(Drag::Move { .. }) | Some(Drag::Point { .. }) => return Interaction::Grabbing,
            Some(Drag::Trim { .. }) => return Interaction::ResizingHorizontally,
            _ => {}
        }
        let Some(p) = cursor.position_in(bounds) else { return Interaction::default() };
        if self.holding.is_some() {
            return Interaction::Grabbing;
        }
        match self.hit(p) {
            Some(_) if self.dots_at(p, bounds.width).is_some() => Interaction::Pointer,
            Some((_, _, e)) if e != 0 => Interaction::ResizingHorizontally,
            Some(_) => Interaction::Grab,
            None if self.rows.iter().any(|r| self.add_buttons(r).is_some_and(|b| b.iter().any(|b| b.contains(p)))) => {
                Interaction::Pointer
            }
            None => Interaction::Crosshair,
        }
    }
}
