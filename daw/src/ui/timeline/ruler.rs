// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The ruler: bars, the loop, markers, tempo and meter changes, and the playhead.

use super::*;

pub struct Ruler<'a> {
    pub set: &'a Set,
    pub zoom: f32,
    pub scroll: f64,
    pub playhead: f64,
}

#[derive(Default)]
pub struct RulerState {
    drag: Option<(f64, f64)>,
    /// A part's flag that's held: which, where it was taken hold of, and where it'd go.
    flag: Option<(usize, f32, Option<f64>)>,
    /// The pointer's where parts are named.
    over: bool,
    last: Option<Click>,
}

impl Ruler<'_> {
    /// The part whose flag, or name beside it, is here.
    fn flag_at(&self, p: Point) -> Option<usize> {
        let over = |m: &crate::model::Marker| {
            let x = self.x(m.beat);
            p.x > x - 6.0 && p.x < x + 14.0 + 6.0 * m.name.chars().count() as f32
        };
        // The last of them's the one on top.
        (p.y < 16.0).then(|| self.set.markers.iter().rposition(over)).flatten()
    }

    pub(super) fn beat(&self, x: f32) -> f64 {
        self.scroll + (x / self.zoom) as f64
    }

    pub(super) fn x(&self, b: f64) -> f32 {
        ((b - self.scroll) * self.zoom as f64) as f32
    }
}

impl canvas::Program<Message> for Ruler<'_> {
    type State = RulerState;

    fn update(
        &self,
        state: &mut RulerState,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Right)) => {
                let p = cursor.position_in(bounds)?;
                let at = self.flag_at(p).map_or(self.beat(p.x).max(0.0), |i| self.set.markers[i].beat);
                let menu = Menu { at: cursor.position()?, of: MenuOf::Time(at) };
                Some(Action::publish(Message::OpenMenu(menu)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let click = Click::new(p, state.last);
                state.last = Some(click);
                let b = self.beat(p.x).max(0.0);
                if click.double {
                    (state.drag, state.flag) = (None, None);
                    let at = self.flag_at(p).map_or(time::nearest_bar(self.set, b), |i| self.set.markers[i].beat);
                    return Some(Action::publish(Message::AddMarker(at)).and_capture());
                }
                // A part's flag: go there, or drag it to where the part should begin.
                if let Some(i) = self.flag_at(p) {
                    state.flag = Some((i, p.x, None));
                    return Some(Action::request_redraw().and_capture());
                }
                state.drag = Some((b, b));
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.flag.is_some() => {
                let (i, from, to) = state.flag.as_mut()?;
                let x = dragged_to(cursor, bounds)?.x;
                if to.is_some() || (x - *from).abs() >= SHAKE {
                    let was = self.set.markers.get(*i)?.beat;
                    let b = was + ((x - *from) / self.zoom) as f64;
                    *to = Some(land(self.set, b.max(0.0), self.zoom, self.set.snap.max(0.25), None).max(0.0));
                }
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) if state.flag.is_some() => {
                let (i, _, to) = state.flag.take()?;
                Some(Action::publish(match to {
                    Some(b) => Message::MoveMarker(i, b),
                    None => Message::Seek(self.set.markers.get(i)?.beat),
                }))
            }
            // What's said about the place pointed at goes along with the pointer, and away with it.
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.drag.is_none() => {
                let over = cursor.position_in(bounds).is_some_and(|p| p.y < 16.0);
                let was = std::mem::replace(&mut state.over, over);
                (over || was).then(Action::request_redraw)
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let d = state.drag.as_mut()?;
                d.1 = self.beat(dragged_to(cursor, bounds)?.x).max(0.0);
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                let (from, to) = state.drag.take()?;
                let grid = self.set.snap.max(0.25);
                Some(Action::publish(if (to - from).abs() * (self.zoom as f64) < 4.0 {
                    Message::Seek(land(self.set, from, self.zoom, 0.25, None))
                } else {
                    let at = |b: f64| land(self.set, b, self.zoom, grid, None);
                    let (a, b) = (at(from.min(to)), at(from.max(to)));
                    if b > a {
                        Message::SetLoop(a, b)
                    } else {
                        Message::Seek(land(self.set, from, self.zoom, 0.25, None))
                    }
                }))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &RulerState,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), color_of(0x080a0e));
        // Bars
        let (first, ..) = time::bar_of(self.set, self.scroll.max(0.0));
        let mut bar = first;
        let mut last_label = -1000.0;
        loop {
            let b = time::bar_start(self.set, bar);
            let x = self.x(b).round();
            if x > w {
                break;
            }
            let (num, _) = time::meter_at_bar(self.set, bar);
            let (_, _, len) = time::bar_of(self.set, b);
            f.fill_rectangle(Point::new(x, h - 12.0), Size::new(1.0, 12.0), DIM());
            // One off the left edge would be drawn over what's beside the ruler.
            if x >= -4.0 && x - last_label >= 44.0 {
                f.fill_text(Text {
                    content: format!("{}", bar + 1),
                    position: Point::new(x + 4.0, h - 24.0),
                    color: DIM(),
                    size: 11.0.into(),
                    font: MONO,
                    ..Text::default()
                });
                last_label = x;
            }
            if self.zoom >= 10.0 {
                let step = len / num as f64;
                for k in 1..num {
                    let xb = self.x(b + k as f64 * step).round();
                    f.fill_rectangle(Point::new(xb, h - 5.0), Size::new(1.0, 5.0), alpha(DIM(), 0.5));
                }
            }
            bar += 1;
            if bar > first + 4000 {
                break;
            }
        }
        // The loop
        let (la, lb) = (self.x(self.set.loop_start), self.x(self.set.loop_end));
        let lc = if self.set.punch {
            ROSE()
        } else if self.set.looping {
            VIOLET()
        } else {
            DIM()
        };
        let a = if self.set.looping || self.set.punch { 0.9 } else { 0.4 };
        f.fill_rectangle(Point::new(la, h - 27.0), Size::new(lb - la, 3.0), alpha(lc, a));
        // Markers, tempo and meter changes
        // pointed at where there's no part's name, what there is to do there (where it'd be, and clear of
        // the names beside it).
        let free = cursor.position_in(bounds).filter(|p| p.y < 16.0 && state.drag.is_none() && state.flag.is_none());
        if let Some(p) = free.filter(|p| self.flag_at(*p).is_none()) {
            let at = time::nearest_bar(self.set, self.beat(p.x));
            let x = self.x(at);
            let taken = self.set.markers.iter().any(|m| (m.beat - at).abs() < 1e-3);
            let next = self.set.markers.iter().map(|m| self.x(m.beat)).filter(|m| *m > x + 1.0).fold(w, f32::min);
            let room = next - x - 14.0;
            let says = ["Double-click to name a part", "Double-click", "+"].into_iter();
            let says = says.map(|t| (t, 5.6 * t.len() as f32)).find(|(_, long)| *long < room);
            if let (false, Some((says, _))) = (taken, says) {
                f.fill_rectangle(Point::new(x, 2.0), Size::new(1.5, 12.0), alpha(MINT(), 0.6));
                f.fill_text(Text {
                    content: says.into(),
                    position: Point::new(x + 6.0, -1.0),
                    color: alpha(MINT(), 0.7),
                    size: 10.0.into(),
                    font: SANS,
                    ..Text::default()
                });
            }
        }
        for (i, m) in self.set.markers.iter().enumerate() {
            let held = state.flag.filter(|f| f.0 == i).and_then(|f| f.2);
            let x = self.x(held.unwrap_or(m.beat));
            if x < -100.0 || x > w {
                continue;
            }
            f.fill(
                &Path::new(|p| {
                    p.move_to(Point::new(x, 2.0));
                    p.line_to(Point::new(x + 8.0, 2.0));
                    p.line_to(Point::new(x + 8.0, 10.0));
                    p.line_to(Point::new(x, 14.0));
                    p.close();
                }),
                MINT(),
            );
            f.fill_text(Text {
                content: m.name.clone(),
                position: Point::new(x + 11.0, -1.0),
                color: MINT(),
                size: 10.0.into(),
                font: SANS,
                ..Text::default()
            });
        }
        for c in &self.set.tempo_changes {
            let x = self.x(c.beat);
            if x >= -60.0 && x <= w {
                f.fill_text(Text {
                    content: if c.smooth { format!("\u{2192} {:.0} bpm", c.bpm) } else { format!("{:.0} bpm", c.bpm) },
                    position: Point::new(x + 2.0, -1.0),
                    color: AMBER(),
                    size: 10.0.into(),
                    font: MONO,
                    ..Text::default()
                });
            }
        }
        for m in &self.set.meters {
            let x = self.x(time::bar_start(self.set, m.bar));
            if x >= -60.0 && x <= w {
                f.fill_text(Text {
                    content: format!("{}/{}", m.num, m.den),
                    position: Point::new(x + 2.0, 14.0),
                    color: BLUE(),
                    size: 10.0.into(),
                    font: MONO,
                    ..Text::default()
                });
            }
        }
        if let Some((a, b)) = state.drag {
            let (x0, x1) = (self.x(a.min(b)), self.x(a.max(b)));
            f.fill_rectangle(Point::new(x0, 0.0), Size::new(x1 - x0, h), alpha(VIOLET(), 0.15));
        }
        f.fill_rectangle(Point::new(0.0, h - 1.0), Size::new(w, 1.0), LINE());
        let px = self.x(self.playhead).round();
        if px >= -8.0 && px <= w {
            f.fill(
                &Path::new(|b| {
                    b.move_to(Point::new(px - 6.0, h - 12.0));
                    b.line_to(Point::new(px + 7.5, h - 12.0));
                    b.line_to(Point::new(px + 0.75, h - 2.0));
                    b.close();
                }),
                TEXT(),
            );
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, state: &RulerState, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if state.flag.is_some_and(|f| f.2.is_some()) {
            return Interaction::Grabbing;
        }
        if cursor.position_in(bounds).is_some_and(|p| self.flag_at(p).is_some()) {
            return Interaction::Grab;
        }
        if cursor.is_over(bounds) { Interaction::Pointer } else { Interaction::default() }
    }
}
