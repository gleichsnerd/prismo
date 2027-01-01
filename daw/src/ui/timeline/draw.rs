// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The lanes as they're drawn, from the back.

use super::lanes::{Drag, LaneState, Lanes};
use super::*;

impl Lanes<'_> {
    pub(super) fn draw_rows(&self, f: &mut Frame, size: Size) {
        let (w, h) = (size.width, size.height);
        for (i, row) in self.rows.iter().enumerate() {
            let shade = if row.lane.is_some() {
                color_of(0x080a0f)
            } else if Some(row.track) == self.track {
                color_of(0x0c1019)
            } else if i % 2 == 0 {
                LANE_BG()
            } else {
                LANE_ALT()
            };
            f.fill_rectangle(Point::new(0.0, row.y), Size::new(w, row.h), shade);
            // One that a script plays has its own colour behind it, faintly.
            if row.lane.is_none()
                && self.looped(row.track).is_some()
                && let Some(t) = self.set.track(row.track)
            {
                let tint = alpha(track_color(t.color), WISHS);
                f.fill_rectangle(Point::new(0.0, row.y), Size::new(w, row.h), tint);
            }
            f.fill_rectangle(Point::new(0.0, row.y + row.h - 1.0), Size::new(w, 1.0), LINE());
        }
        let (la, lb) = (self.x(self.set.loop_start), self.x(self.set.loop_end));
        if self.set.looping || self.set.punch {
            f.fill_rectangle(
                Point::new(la, 0.0),
                Size::new(lb - la, h),
                alpha(if self.set.punch { ROSE() } else { VIOLET() }, 0.035),
            );
        }
    }

    /// Bars strong, beats faint, and a line where each part begins.
    pub(super) fn draw_grid(&self, f: &mut Frame, size: Size) {
        let (w, h) = (size.width, size.height);
        let (first, ..) = time::bar_of(self.set, self.scroll.max(0.0));
        let mut bar = first;
        loop {
            let b = time::bar_start(self.set, bar);
            let x = self.x(b).round();
            if x > w {
                break;
            }
            f.fill_rectangle(Point::new(x, 0.0), Size::new(1.0, h), LINE());
            if self.zoom >= 12.0 {
                let (num, _) = time::meter_at_bar(self.set, bar);
                let (_, _, len) = time::bar_of(self.set, b);
                for k in 1..num {
                    let xb = self.x(b + k as f64 * len / num as f64).round();
                    f.fill_rectangle(Point::new(xb, 0.0), Size::new(1.0, h), alpha(LINE(), 0.45));
                }
            }
            bar += 1;
            if bar > first + 4000 {
                break;
            }
        }
        for m in &self.set.markers {
            f.fill_rectangle(Point::new(self.x(m.beat), 0.0), Size::new(1.0, h), alpha(MINT(), 0.25));
        }
    }

    /// On a shared effect: whose sound comes here; or how any's to.
    pub(super) fn draw_who_shares(&self, f: &mut Frame, row: &Row, t: &Track) {
        // Whose sound comes here; or how any's to.
        let from: Vec<&str> =
            self.set.tracks.iter().filter(|x| x.sends.iter().any(|s| s.to == t.id)).map(|x| x.name.as_str()).collect();
        let says = match from[..] {
            [] => "Any track can go through this too: in the Mixer, press Send to\u{2026} on it".to_string(),
            [one] => format!("{one} goes through this too"),
            [one, two] => format!("{one} and {two} go through this too"),
            _ => format!("{} tracks go through this too", from.len()),
        };
        f.fill_text(Text {
            content: says,
            position: Point::new(8.0, row.y + row.h - 18.0),
            color: FAINT(),
            size: 10.0.into(),
            font: SANS,
            ..Text::default()
        });
    }

    /// An empty track says how to fill it.
    pub(super) fn draw_how_to_fill(&self, f: &mut Frame, row: &Row, t: &Track) {
        let color = track_color(t.color);
        let from = match (self.set.behind(t).and_then(|id| self.set.track(id)), self.set.source(t.id)) {
            (Some(s), _) if t.kind == Kind::Audio => {
                format!("Plays one of the outputs of the plugin on {}. Mix it here", s.name)
            }
            (Some(s), _) => format!("Plays the notes the plugin on {} makes", s.name),
            (_, Some(s)) => format!("Plays what {} plays", s.name),
            _ => String::new(),
        };
        let how = match t.kind {
            _ if !from.is_empty() => from.as_str(),
            Kind::Audio if t.arm => "Ready to record: press the red button above",
            // The red button readies the chosen track itself, if none is.
            Kind::Audio if Some(t.id) == self.track && !self.set.tracks.iter().any(|t| t.arm) => {
                "Press the red button above to record here, or drag in a sound file"
            }
            Kind::Audio => "Press Rec on the left to record here, or drag in a sound file",
            _ => "",
        };
        let buttons =
            self.add_buttons(row).into_iter().flatten().zip(["+ Add a clip", crate::ui::panel::ready_made(t)]);
        for (r, word) in buttons {
            let shape = Path::rounded_rectangle(r.position(), r.size(), 6.0.into());
            f.fill(&shape, alpha(color, 0.14));
            f.stroke(&shape, Stroke::default().with_color(alpha(color, 0.6)).with_width(1.0));
            f.fill_text(Text {
                content: word.into(),
                position: r.center(),
                color: TEXT(),
                size: 12.0.into(),
                font: SANS,
                align_x: alignment::Horizontal::Center.into(),
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        }
        if t.clips.is_empty() && !how.is_empty() && self.recording.is_none() {
            f.fill_text(Text {
                content: how.into(),
                position: Point::new(14.0, row.y + row.h / 2.0),
                color: if Some(t.id) == self.track { DIM() } else { FAINT() },
                size: 12.0.into(),
                font: SANS,
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        }
    }

    /// What a script's loops play here: like a clip, but with a broken edge, as it's not one yet.
    pub(super) fn draw_looped(&self, f: &mut Frame, row: &Row, t: &Track, l: &Looped) {
        let color = if t.mute { DIM() } else { track_color(t.color) };
        let wide = f.width();
        // (Only what's in sight: a broken line along a whole song is thousands of pieces.)
        let (x0, x1) = (self.x(l.from).max(-8.0), self.x(l.to).min(wide + 8.0));
        if x1 <= x0 {
            return;
        }
        let r = Rectangle::new(Point::new(x0, row.y + 3.0), Size::new(x1 - x0, row.h - 6.0));
        let body = Path::rounded_rectangle(r.position(), r.size(), 3.0.into());
        f.fill(&body, alpha(BG(), 0.45));
        let broken = canvas::LineDash { segments: &[5.0, 4.0], offset: 0 };
        f.stroke(
            &body,
            Stroke { line_dash: broken, ..Stroke::default().with_width(1.0).with_color(alpha(color, 0.6)) },
        );
        let words = ["Wish · double-click to change it", "Wish"];
        if let Some(words) = words.into_iter().find(|w| w.chars().count() as f32 * 6.0 + 10.0 < r.width) {
            f.fill_text(Text {
                content: words.into(),
                position: Point::new(r.x.max(0.0) + 5.0, r.y + 1.5),
                color,
                size: 10.5.into(),
                font: SANS,
                ..Text::default()
            });
        }
        let (top, height) = (r.y + 18.0, r.height - 21.0);
        let keys = || l.notes.iter().map(|n| n.key as f32);
        let (lo, hi) = (keys().fold(127.0, f32::min), keys().fold(0.0, f32::max));
        let span = (hi - lo).max(11.0);
        let tall = (height / (span + 1.0)).clamp(2.0, 5.0);
        for n in &l.notes {
            let x = self.x(n.start);
            let long = ((n.length * self.zoom as f64) as f32 - 1.0).max(1.5);
            if x + long < 0.0 || x > wide {
                continue;
            }
            let y = top + (hi + (span - (hi - lo)) / 2.0 - n.key as f32) / span * (height - tall);
            let shade = alpha(mix(color, TEXT(), 0.15), 0.55 + 0.45 * n.velocity);
            f.fill_rectangle(Point::new(x, y), Size::new(long, tall), shade);
        }
    }

    pub(super) fn draw_clips(&self, f: &mut Frame, state: &LaneState, row: &Row, t: &Track, w: f32) {
        let color = track_color(t.color);
        let moving = state.moving();
        for c in t.clips.iter().filter(|c| !c.live) {
            let sel = self.selected.contains(&c.id);
            let (mut start, mut length) = (c.start, c.length);
            if let Some(Drag::Trim { clip, start: s, length: l, .. }) = state.drag
                && clip == c.id
            {
                start = s;
                length = l;
            }
            let ghost = sel && moving.is_some_and(|(_, _, copy)| !copy);
            let r = self.clip_rect(row, start, length);
            draw_clip(f, self, r, c, t.kind, color, sel, if ghost { 0.3 } else { 1.0 }, t.mute);
            if sel
                && moving.is_none()
                && let Some(d) = self.dots(r, w)
            {
                for i in 0..3 {
                    let at = Point::new(d.center_x() + (i as f32 - 1.0) * 5.5, d.y + 9.0);
                    f.fill(&Path::circle(at, 1.6), TEXT());
                }
            }
        }
    }

    /// The rows of the tracks themselves, without their automation.
    pub(super) fn track_rows(&self) -> Vec<&Row> {
        self.rows.iter().filter(|r| r.lane.is_none()).collect()
    }

    /// The clips that are being moved, where they'd go.
    pub(super) fn draw_carried(&self, f: &mut Frame, by: f64, rows: i32) {
        let track_rows = self.track_rows();
        for t in &self.set.tracks {
            let Some(from) = track_rows.iter().position(|r| r.track == t.id) else { continue };
            let to = (from as i32 + rows).clamp(0, track_rows.len() as i32 - 1) as usize;
            for c in t.clips.iter().filter(|c| !c.live && self.selected.contains(&c.id)) {
                let r = self.clip_rect(track_rows[to], c.start + by, c.length);
                draw_clip(f, self, r, c, t.kind, track_color(t.color), true, 0.9, false);
            }
        }
    }

    /// Where the clip that's held would start, or how long the one that's stretched would be.
    pub(super) fn label(&self, state: &LaneState) -> Option<Label<'_>> {
        let track_rows = self.track_rows();
        match (&state.drag, state.moving()) {
            (Some(Drag::Move { start, row, by, rows, .. }), Some(_)) => {
                let (said, on) = place(self.set, start + by);
                let from = self.rows[..*row].iter().filter(|r| r.lane.is_none()).count() as i32;
                let r = track_rows[(from + rows).clamp(0, track_rows.len() as i32 - 1) as usize];
                Some(Label { row: r, beat: start + by, words: format!("Starts at {said}"), on_the_beat: on })
            }
            (Some(Drag::Trim { clip, left, start, length }), _) if state.still.is_none() => {
                let edge = if *left { *start } else { start + length };
                let row = self.set.clip(*clip).and_then(|(t, _)| track_rows.iter().find(|r| r.track == t.id));
                row.map(|r| Label {
                    row: r,
                    beat: edge,
                    words: how_long(self.set, *start, *length),
                    on_the_beat: place(self.set, edge).1,
                })
            }
            _ => None,
        }
    }

    pub(super) fn draw_label(&self, f: &mut Frame, size: Size, label: Label) {
        let (w, h) = (size.width, size.height);
        let color = if label.on_the_beat { MINT() } else { AMBER() };
        let x = self.x(label.beat);
        f.fill_rectangle(Point::new(x - 1.0, 0.0), Size::new(2.0, h), alpha(color, 0.8));
        let size = Size::new(label.words.chars().count() as f32 * 5.8 + 14.0, 20.0);
        let at = Point::new(x.min(w - size.width - 4.0).max(4.0), label.row.y + label.row.h - 26.0);
        let tag = Path::rounded_rectangle(at, size, 4.0.into());
        f.fill(&tag, BG());
        f.stroke(&tag, Stroke::default().with_width(1.0).with_color(color));
        f.fill_text(Text {
            content: label.words,
            position: Point::new(at.x + 7.0, at.y + 3.5),
            color: TEXT(),
            size: 11.0.into(),
            font: SANS,
            ..Text::default()
        });
    }

    pub(super) fn draw_recording(&self, f: &mut Frame, from: f64, to: f64) {
        let (x0, x1) = (self.x(from), self.x(to));
        for row in self.rows.iter().filter(|r| r.lane.is_none()) {
            if self.set.track(row.track).is_some_and(|t| t.arm) {
                f.fill_rectangle(
                    Point::new(x0, row.y + 3.0),
                    Size::new((x1 - x0).max(1.0), row.h - 6.0),
                    alpha(ROSE(), 0.25),
                );
                if let Some(n) = self.to_go {
                    self.draw_to_go(f, x0, row, n);
                    continue;
                }
                // What's heard, as it comes: a straight line is a microphone that hears nothing.
                let Some((_, wave)) = self.waves.iter().find(|w| w.0 == row.track) else { continue };
                let each = self.zoom as f64 * self.set.tempo / 60.0 / 50.0;
                let (mid, tall) = (row.y + row.h / 2.0, row.h / 2.0 - 8.0);
                for (i, v) in wave.iter().rev().enumerate() {
                    let x = x1 - (i as f64 * each) as f32;
                    if x < 0.0 {
                        break;
                    }
                    let up = (v.sqrt() * tall).clamp(0.75, tall);
                    f.fill_rectangle(Point::new(x, mid - up), Size::new((each as f32).max(1.0), up * 2.0), ROSE());
                }
            }
        }
    }

    /// Where it'll record from, and how long till it does.
    fn draw_to_go(&self, f: &mut Frame, x: f32, row: &Row, clicks: u32) {
        f.fill_rectangle(Point::new(x - 1.0, row.y), Size::new(3.0, row.h), ROSE());
        let words = format!("Recording starts here in {clicks}");
        let tag = Size::new(words.chars().count() as f32 * 6.5 + 20.0, 26.0);
        let at = Point::new(x + 8.0, row.y + (row.h - tag.height) / 2.0);
        f.fill(&Path::rounded_rectangle(at, tag, 5.0.into()), ROSE());
        f.fill_text(Text {
            content: words,
            position: Point::new(at.x + 10.0, at.y + 5.0),
            color: BG(),
            size: 14.0.into(),
            font: SANS,
            ..Text::default()
        });
    }

    pub(super) fn draw_playhead(&self, f: &mut Frame, size: Size) {
        let (w, h) = (size.width, size.height);
        let px = self.x(self.playhead).round();
        if px >= -1.0 && px <= w {
            f.fill_rectangle(Point::new(px - 3.0, 0.0), Size::new(7.5, h), alpha(TEXT(), 0.09));
            f.fill_rectangle(Point::new(px, 0.0), Size::new(1.5, h), TEXT());
        }
    }

    /// Where what's being dragged here would go.
    pub(super) fn draw_held(&self, f: &mut Frame, size: Size, what: &Hear, p: Point) {
        let (w, h) = (size.width, size.height);
        let on = self.row_at(p.y).map(|i| &self.rows[i]);
        let on = on.and_then(|r| Some((r, self.set.track(r.track).filter(|t| what.suits(t))?)));
        let (y, tall) =
            on.map_or_else(|| self.rows.last().map_or((0.0, h), |r| (r.y + r.h, h - r.y - r.h)), |(r, _)| (r.y, r.h));
        f.fill_rectangle(Point::new(0.0, y), Size::new(w, tall), alpha(MINT(), 0.1));
        // A sound is for the whole track: only what has notes or a recording goes somewhere.
        let sound = what.whole();
        let beat = self.dropped(p.x, false);
        let x = match what {
            Hear::Sound(_) | Hear::Plugin { .. } => p.x,
            // A ready-made part starts with a bar.
            Hear::Pattern(_) => self.x(time::bar_of(self.set, beat).1),
            Hear::File(_) => self.x(beat),
        };
        if !sound {
            f.fill_rectangle(Point::new(x, y), Size::new(2.0, tall), MINT());
        }
        let name = what.name();
        f.fill_text(Text {
            content: match on {
                None if what.effect() => format!("{name} goes on a track"),
                Some((_, t)) if what.effect() => format!("{name} on {}", t.name),
                Some((_, t)) if sound => format!("{} will play {name}", t.name),
                Some(_) => name,
                None => format!("{name}, on a track of its own"),
            },
            position: Point::new(x + 9.0, y + 8.0),
            color: TEXT(),
            size: 12.0.into(),
            font: SANS,
            ..Text::default()
        });
    }
}

/// What's said beside a clip as it's dragged.
pub(super) struct Label<'a> {
    row: &'a Row,
    beat: f64,
    words: String,
    on_the_beat: bool,
}

#[allow(clippy::too_many_arguments)]
fn draw_clip(
    f: &mut Frame,
    l: &Lanes,
    r: Rectangle,
    c: &Clip,
    kind: Kind,
    color: Color,
    selected: bool,
    opacity: f32,
    muted: bool,
) {
    let color = if muted || c.mute { DIM() } else { c.color.map(track_color).unwrap_or(color) };
    let body = Path::rounded_rectangle(r.position(), r.size(), 3.0.into());
    // What's behind it, like the grid, would be mistaken for notes.
    f.fill(&body, alpha(BG(), 0.8 * opacity));
    f.fill(&body, alpha(color, if selected { 0.17 } else { 0.08 } * opacity));
    let head = 15.0f32.min(r.height / 3.0);
    if selected && !paper() {
        for (w, a) in [(9.0, 0.06), (5.0, 0.13)] {
            f.stroke(&body, Stroke::default().with_width(w).with_color(alpha(color, a * opacity)));
        }
    }
    let edge = if selected { mix(color, TEXT(), 0.45) } else { alpha(color, 0.6) };
    let edge = Color { a: edge.a * opacity, ..edge };
    f.stroke(&body, Stroke::default().with_width(if selected { 1.5 } else { 1.0 }).with_color(edge));
    let fits = ((r.width - if selected { 44.0 } else { 12.0 }) / 6.0).max(0.0) as usize;
    // Others to choose from are said, or nobody would know they're there.
    let called = match (c.takes.len(), c.playing()) {
        (0 | 1, _) => c.name.clone(),
        // Which one is what tells the pieces of a recording apart, so there's room for it first.
        (n, Some(i)) if c.name == "Recording" => format!("Take {} of {n}", i + 1),
        (n, Some(i)) => format!("{} · Take {} of {n}", c.name, i + 1),
        (n, None) => format!("{} · {n} takes", c.name),
    };
    let name: String = if called.chars().count() > fits {
        called.chars().take(fits.saturating_sub(1)).chain(std::iter::once('…')).collect()
    } else {
        called
    };
    let named = r.x + 5.0 + name.chars().count() as f32 * 6.2;
    f.fill_text(Text {
        content: name,
        position: Point::new(r.x + 5.0, r.y + 1.5),
        color: alpha(if selected { TEXT() } else { color }, opacity),
        size: 10.5.into(),
        font: SANS,
        ..Text::default()
    });
    let (top, height) = (r.y + head + 3.0, r.height - head - 6.0);
    if c.looped.is_some() {
        // A notch where it goes round again.
        let long = Clip { length: r.width as f64 / l.zoom as f64, notes: vec![], moved: vec![], ..c.clone() };
        for p in long.passes(0.0, long.length).skip(1) {
            let x = r.x + (p.at * l.zoom as f64) as f32;
            // Never through its name.
            let under = if x - 5.0 < named { head } else { 1.0 };
            let line = Size::new(1.0, r.height - 1.0 - under);
            f.fill_rectangle(Point::new(x, r.y + under), line, alpha(color, 0.35 * opacity));
            if x - 5.0 < named {
                continue;
            }
            let notch = Path::new(|b| {
                b.move_to(Point::new(x - 4.0, r.y + 1.0));
                b.line_to(Point::new(x + 5.0, r.y + 1.0));
                b.line_to(Point::new(x + 0.5, r.y + 6.0));
                b.close();
            });
            f.fill(&notch, alpha(color, 0.8 * opacity));
        }
    }
    if let Some(part) = &c.audio {
        // The waveform, from the pool's overview.
        let Some(sound) = l.pool.sounds.get(&part.sound) else {
            // A short clip has room only for its name.
            if r.width < 46.0 {
                return;
            }
            f.fill_text(Text {
                content: "missing".into(),
                position: Point::new(r.x + 5.0, top),
                color: ROSE(),
                size: 10.0.into(),
                font: SANS,
                ..Text::default()
            });
            return;
        };
        let rate = l.pool.rate.max(1.0);
        let mid = top + height / 2.0;
        let g = 10f32.powf(part.gain / 20.0);
        let mut x = r.x.max(0.0);
        let end = (r.x + r.width).min(f.width());
        // All there is between one dot and the next, or a short hit would be there at one zoom and not at
        // another.
        let slice = |x: f32| {
            let into = (l.beat(x) - c.start).max(0.0);
            let into = if c.looped.is_some() { c.content_at(into) } else { into };
            (crate::stretch::sound_at(l.set, c, part, into) * rate).max(0.0) as usize / crate::pool::PEAK
        };
        let mut next = slice(x);
        while x < end {
            let at = next;
            next = slice(x + 1.0);
            // Where it goes round again, or is turned about, the next is before it.
            let to = if next > at && next - at < 4096 { next } else { at + 1 };
            if let Some(some) = sound.peaks.get(at..to.min(sound.peaks.len())).filter(|s| !s.is_empty()) {
                let (lo, hi) = some.iter().fold((0f32, 0f32), |m, p| (m.0.min(p.0), m.1.max(p.1)));
                let y0 = mid - (hi * g).clamp(-1.0, 1.0) * height / 2.0;
                let y1 = mid - (lo * g).clamp(-1.0, 1.0) * height / 2.0;
                f.fill_rectangle(Point::new(x, y0), Size::new(1.0, (y1 - y0).max(1.0)), alpha(color, 0.9 * opacity));
            }
            x += 1.0;
        }
        let fx = |beats: f64| (beats * l.zoom as f64) as f32;
        let line = Stroke::default().with_width(1.0).with_color(TEXT());
        if part.fade_in > 0.0 {
            f.stroke(&Path::line(Point::new(r.x, r.y + r.height), Point::new(r.x + fx(part.fade_in), top)), line);
        }
        if part.fade_out > 0.0 {
            f.stroke(
                &Path::line(
                    Point::new(r.x + r.width - fx(part.fade_out), top),
                    Point::new(r.x + r.width, r.y + r.height),
                ),
                line,
            );
        }
        return;
    }
    if kind != Kind::Instrument || c.notes.is_empty() {
        return;
    }
    let lo = c.notes.iter().map(|n| n.key).min().unwrap_or(60) as f32;
    let hi = c.notes.iter().map(|n| n.key).max().unwrap_or(60) as f32;
    let span = (hi - lo).max(11.0);
    let row = (height / (span + 1.0)).clamp(2.0, 5.0);
    let ppb = l.zoom as f64;
    let shown = r.width as f64 / ppb;
    // As long as it's being dragged to.
    let long = Clip { length: shown, notes: vec![], moved: vec![], ..c.clone() };
    for (p, n) in long.passes(0.0, shown).flat_map(|p| c.notes.iter().map(move |n| (p, n))) {
        if n.start < p.from - 1e-9 || n.start >= p.to - 1e-9 {
            continue;
        }
        let opacity = if p.round > 0 { opacity * 0.6 } else { opacity };
        let x = r.x + ((p.at + n.start - p.from) * ppb) as f32;
        let len = ((n.length.min(p.to - n.start)) * ppb) as f32;
        let y = top + (hi + (span - (hi - lo)) / 2.0 - n.key as f32) / span * (height - row);
        let (at, size) = (Point::new(x, y), Size::new((len - 1.0).max(1.5), row));
        if !paper() {
            let round = Size::new(size.width + 4.0, row + 4.0);
            f.fill_rectangle(at - iced::Vector::new(2.0, 2.0), round, alpha(color, 0.13 * opacity));
        }
        f.fill_rectangle(at, size, alpha(mix(color, TEXT(), 0.15), (0.55 + 0.45 * n.velocity) * opacity));
    }
}

pub(super) fn draw_lane(
    f: &mut Frame,
    l: &Lanes,
    row: &Row,
    ri: usize,
    target: &Target,
    color: Color,
    state: &LaneState,
) {
    let Some(t) = l.set.track(row.track) else { return };
    let lane = t.lane(target);
    let on = lane.is_none_or(|x| x.on);
    let mut pts: Vec<crate::model::Point> = lane.map(|x| x.points.clone()).unwrap_or_default();
    if let Some(Drag::Point { row: r, index, beat, value }) = state.drag
        && r == ri
        && index < pts.len()
    {
        pts[index] = crate::model::Point { beat, value, ..pts[index] };
        pts.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    }
    if let Some(Drag::Bend { row: r, index, bend }) = state.drag
        && r == ri
        && let Some(p) = pts.get_mut(index)
    {
        p.bend = bend;
    }
    let c = if on { color } else { DIM() };
    if l.lane_points(row).is_empty() {
        f.fill_text(Text {
            content: "Click to add points: the control follows the line between them".into(),
            position: Point::new(14.0, row.y + row.h / 2.0 + 4.0),
            color: DIM(),
            size: 11.0.into(),
            font: SANS,
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
    }
    f.fill_text(Text {
        content: target_name(l.set, row.track, target),
        position: Point::new(6.0, row.y + 2.0),
        color: c,
        size: 10.0.into(),
        font: SANS,
        ..Text::default()
    });
    let w = f.width();
    if pts.is_empty() {
        let (_, _, def) = range(l.set, row.track, target);
        let y = l.lane_y(row, def);
        f.stroke(
            &Path::line(Point::new(0.0, y), Point::new(w, y)),
            Stroke::default().with_width(1.0).with_color(alpha(c, 0.3)),
        );
        return;
    }
    let path = Path::new(|b| {
        b.move_to(Point::new(0.0, l.lane_y(row, pts[0].value)));
        for (i, p) in pts.iter().enumerate() {
            let (x, y) = (l.x(p.beat), l.lane_y(row, p.value));
            b.line_to(Point::new(x, y));
            if let Some(next) = pts.get(i + 1).filter(|_| p.bend != 0.0) {
                let (x1, y1) = (l.x(next.beat), l.lane_y(row, next.value));
                for k in 1..24 {
                    let t = k as f32 / 24.0;
                    b.line_to(Point::new(x + (x1 - x) * t, y + (y1 - y) * crate::model::bent(t, p.bend)));
                }
            }
        }
        b.line_to(Point::new(w, l.lane_y(row, pts[pts.len() - 1].value)));
    });
    f.stroke(&path, Stroke::default().with_width(1.5).with_color(c));
    for q in (0..pts.len()).filter_map(|i| l.bender(row, &pts, i)) {
        let ring = Path::circle(q, 3.5);
        f.fill(&ring, BG());
        f.stroke(&ring, Stroke::default().with_width(1.0).with_color(alpha(c, 0.8)));
    }
    for p in &pts {
        f.fill(&Path::circle(Point::new(l.x(p.beat), l.lane_y(row, p.value)), 3.5), c);
    }
}
