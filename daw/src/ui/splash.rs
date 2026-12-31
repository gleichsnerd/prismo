// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The opening: Prismo's logo on a board of dots, over the start screen. Light comes in from the left, the prism
//! lights up and splits it, and the colours roll out over the board and leave the name behind. A click or a key
//! goes straight on.
//!
//! It's the Brick's own (`pocket/app/splash.py`), from the same picture, on a board as big as the window. The logo
//! has a pixel for each dot there; here they're blown up, and a sheet with a hole for each dot goes over them.

use std::cell::RefCell;
use std::time::Instant;

use iced::advanced::image::{FilterMethod, Handle, Image};
use iced::widget::canvas::{self, Frame, Geometry};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, mouse};

use super::*;

/// The logo's parts, one below the other. `make splash` in `pocket/` draws it from `brand/`.
const PICTURE: &[u8] = include_bytes!("../../../pocket/app/splash.png");
const COLS: usize = 128;
const ROWS: usize = 96;
/// The parts, down the picture.
const MARK: usize = 0;
const NAME: usize = 1;
const BIG: usize = 2;
const SMALL: usize = 3;
const DOT: usize = 4;

/// How long it takes, and from when it fades away.
const LENGTH: f32 = 3.0;
const FADE: f32 = 2.7;

type Rgb = [f32; 3];
const NIGHT: Rgb = [3.0, 4.0, 9.0];
const UNLIT: Rgb = [17.0, 19.0, 30.0];
const WHITE: Rgb = [255.0; 3];
const CREAM: Rgb = [255.0, 244.0, 230.0];
const SPECTRUM: [Rgb; 6] = [
    [255.0, 92.0, 138.0],
    [255.0, 158.0, 100.0],
    [255.0, 226.0, 120.0],
    [120.0, 240.0, 176.0],
    [110.0, 200.0, 255.0],
    [170.0, 130.0, 255.0],
];
/// Where light meets the prism, where it leaves, and what the colours roll out from, in dots of the logo's.
const HIT: (f32, f32) = (53.0, 34.0);
const OUT: (f32, f32) = (72.0, 34.0);
const HEART: (f32, f32) = (63.0, 38.0);
/// The middle of what's drawn, which goes in the middle of the window.
const MIDDLE: (f32, f32) = (64.0, 51.0);
/// How wide each colour is, and all of them.
const RING: f32 = 6.0;
const RINGS: f32 = RING * SPECTRUM.len() as f32;
/// The sparkles: which part, its middle, and when it opens.
const SPARKLES: [(usize, (f32, f32), f32); 3] =
    [(BIG, (78.0, 18.0), 1.62), (SMALL, (85.0, 30.0), 1.78), (DOT, (49.0, 66.0), 1.94)];
/// Dots to a side of the sheet with the holes: it's laid as often as the window needs.
const SHEET: usize = 16;

pub struct Splash {
    /// Seconds in.
    at: f32,
    last: Option<Instant>,
    logo: Vec<Rgb>,
    /// The sheet, and how many of the screen's pixels its dots are apart.
    sheet: RefCell<Option<(usize, Handle)>>,
}

impl Default for Splash {
    fn default() -> Self {
        Splash { at: 0.0, last: None, logo: logo().expect("the logo's picture"), sheet: RefCell::new(None) }
    }
}

fn logo() -> Option<Vec<Rgb>> {
    let mut png = png::Decoder::new(std::io::Cursor::new(PICTURE)).read_info().ok()?;
    let mut bytes = vec![0; png.output_buffer_size()?];
    let info = png.next_frame(&mut bytes).ok()?;
    let fits =
        (info.width as usize, info.height as usize) == (COLS, ROWS * 5) && info.color_type == png::ColorType::Rgb;
    fits.then(|| bytes.chunks_exact(3).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect())
}

/// 0 before `start`, 1 once `length` has passed, and slowing down on the way.
fn ease(t: f32, start: f32, length: f32) -> f32 {
    1.0 - (1.0 - ((t - start) / length).clamp(0.0, 1.0)).powi(3)
}

fn apart(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn add(to: &mut Rgb, c: Rgb, k: f32) {
    for (a, b) in to.iter_mut().zip(c) {
        *a += b * k;
    }
}

/// The colour `far` from the heart, once the first of them is `front` out: none yet, or none any more, is None.
fn ring(front: f32, far: f32) -> Option<Rgb> {
    let behind = front - far;
    (behind >= 0.0).then(|| SPECTRUM.get((behind / RING) as usize).copied()).flatten()
}

/// The dots a window has, from its top left on.
struct Board {
    /// From one to the next.
    step: f32,
    cols: usize,
    rows: usize,
    /// The logo's first dot.
    logo: (f32, f32),
}

impl Board {
    /// `scale` is how many of the screen's pixels there are to one of ours: dots are a whole number of them apart, or
    /// some would look wider than others.
    fn new(size: Size, scale: f32) -> Board {
        let step = ((size.width / 140.0).min(size.height / 110.0) * scale).floor().max(2.0) / scale;
        let before = |long: f32, middle: f32| (long / 2.0 / step - middle).round();
        Board {
            step,
            cols: (size.width / step).ceil() as usize,
            rows: (size.height / step).ceil() as usize,
            logo: (before(size.width, MIDDLE.0), before(size.height, MIDDLE.1)),
        }
    }
}

impl Splash {
    /// On to the next picture. False once it's over.
    pub fn go_on(&mut self, now: Instant) -> bool {
        // What holds a picture up makes the opening wait, not jump.
        let gone = self.last.map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f32().min(0.1));
        self.last = Some(now);
        self.at += gone;
        self.at < LENGTH
    }

    pub fn skip(&mut self) {
        self.at = self.at.max(FADE);
    }

    /// It's on its way out, and what's under it can be used.
    pub fn is_leaving(&self) -> bool {
        self.at >= FADE
    }

    fn strength(&self) -> f32 {
        1.0 - ((self.at - FADE) / (LENGTH - FADE)).clamp(0.0, 1.0)
    }

    /// Every dot's colour, as red, green, blue and all there.
    fn dots(&self, board: &Board) -> Vec<u8> {
        let t = self.at;
        let left = -board.logo.0;
        let (right, bottom) = (left + board.cols as f32, board.rows as f32 - board.logo.1);
        let reach = [(left, -board.logo.1), (right, -board.logo.1), (left, bottom), (right, bottom)]
            .map(|c| apart(c, HEART))
            .into_iter()
            .fold(0.0, f32::max);
        let front = (reach + RINGS) * ((t - 0.95) / 0.95).clamp(0.0, 1.0);
        let unlit = 0.35 + 0.65 * ease(t, 0.0, 0.4);
        let beam = 1.0 - ease(t, 1.2, 0.5);
        let tip = left + (HIT.0 - left) * ((t - 0.15) / 0.35).clamp(0.0, 1.0);
        let fan = OUT.0 + (right - OUT.0) * ease(t, 0.7, 0.4);
        let lit = ease(t, 0.5, 0.4) * 62.0;
        let flash = if t > 0.5 { 0.6 * (1.0 - ease(t, 0.55, 0.7)) } else { 0.0 };

        let mut out = Vec::with_capacity(board.cols * board.rows * 4);
        for row in 0..board.rows {
            for col in 0..board.cols {
                let (x, y) = (col as f32 - board.logo.0, row as f32 - board.logo.1);
                let far = apart((x, y), HEART);
                let mut c = UNLIT.map(|v| v * unlit);
                // The colours pass under everything.
                let colour = (front > 0.0).then(|| ring(front, far)).flatten();
                if let Some(r) = colour {
                    add(&mut c, r, 0.34);
                }
                if beam > 0.0 && x < tip {
                    let line = HIT.1 + (HIT.0 - x) * 12.0 / HIT.0;
                    add(&mut c, WHITE, beam * (1.4 - (y - line).abs()).clamp(0.0, 1.0));
                }
                if beam > 0.0 && x > OUT.0 && x < fan {
                    let band = ((y - OUT.1) * (COLS as f32 - OUT.0) / (x - OUT.0) + 10.0) / RING;
                    if band >= 0.0 && band < SPECTRUM.len() as f32 {
                        add(&mut c, SPECTRUM[band as usize], beam * 0.85);
                    }
                }
                if let Some(at) = place(x, y) {
                    // The prism fills from where it was hit.
                    if lit > 0.0 && apart((x, y), HIT) <= lit {
                        let mark = self.logo[MARK * COLS * ROWS + at];
                        for (a, b) in c.iter_mut().zip(mark) {
                            *a = a.max(b);
                        }
                        add(&mut c, mark, flash);
                    }
                    if front > far {
                        let light = colour.unwrap_or(WHITE);
                        let name = self.logo[NAME * COLS * ROWS + at];
                        add(&mut c, [0, 1, 2].map(|i| name[i] * light[i] / 255.0), 1.0);
                    }
                }
                for (part, middle, start) in SPARKLES {
                    let open = ease(t, start, 0.3);
                    if open == 0.0 {
                        continue;
                    }
                    // Each opens from its middle, and glints.
                    if let Some(at) = place(x, y).filter(|_| apart((x, y), middle) <= 1.0 + 10.0 * open) {
                        add(&mut c, self.logo[part * COLS * ROWS + at], 1.0);
                    }
                    let (dx, dy) = ((x - middle.0).abs(), (y - middle.1).abs());
                    if dx.min(dy) < 0.5 && dx.max(dy) <= 12.0 * open {
                        add(&mut c, CREAM, 0.7 * (1.0 - ease(t, start + 0.1, 0.5)));
                    }
                }
                out.extend(c.map(|v| v.min(255.0) as u8));
                out.push(255);
            }
        }
        out
    }

    /// Night, with a round hole for each dot.
    fn sheet(&self, step: usize) -> Handle {
        let mut kept = self.sheet.borrow_mut();
        if let Some((_, sheet)) = kept.as_ref().filter(|(of, _)| *of == step) {
            return sheet.clone();
        }
        let side = SHEET * step;
        let (middle, round) = (step as f32 / 2.0, step as f32 * 0.4);
        let mut out = Vec::with_capacity(side * side * 4);
        for y in 0..side {
            for x in 0..side {
                let at = ((x % step) as f32 + 0.5, (y % step) as f32 + 0.5);
                let cover = (apart(at, (middle, middle)) - round + 0.5).clamp(0.0, 1.0);
                out.extend(NIGHT.map(|v| v as u8));
                out.push((cover * 255.0) as u8);
            }
        }
        let sheet = Handle::from_rgba(side as u32, side as u32, out);
        *kept = Some((step, sheet.clone()));
        sheet
    }
}

/// Where in a part of the logo a dot is, if it's in it.
fn place(x: f32, y: f32) -> Option<usize> {
    let inside = x >= 0.0 && y >= 0.0 && x < COLS as f32 && y < ROWS as f32;
    inside.then(|| y as usize * COLS + x as usize)
}

#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Dots,
    Sheet,
}

struct Drawing<'a> {
    of: &'a Splash,
    layer: Layer,
    scale: f32,
}

impl canvas::Program<Message> for Drawing<'_> {
    type State = ();

    fn draw(&self, (): &(), r: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let board = Board::new(bounds.size(), self.scale);
        let mut lay = |handle: Handle, filter: FilterMethod, at: Point, size: Size| {
            let image = Image::new(handle).filter_method(filter).opacity(self.of.strength()).snap(true);
            f.draw_image(Rectangle::new(at, size), image);
        };
        match self.layer {
            Layer::Dots => {
                let dots = Handle::from_rgba(board.cols as u32, board.rows as u32, self.of.dots(&board));
                let size = Size::new(board.cols as f32 * board.step, board.rows as f32 * board.step);
                lay(dots, FilterMethod::Nearest, Point::ORIGIN, size);
            }
            Layer::Sheet => {
                let sheet = self.of.sheet((board.step * self.scale).round() as usize);
                let side = SHEET as f32 * board.step;
                for row in 0..board.rows.div_ceil(SHEET) {
                    for col in 0..board.cols.div_ceil(SHEET) {
                        let at = Point::new(col as f32 * side, row as f32 * side);
                        lay(sheet.clone(), FilterMethod::Nearest, at, Size::new(side, side));
                    }
                }
            }
        }
        vec![f.into_geometry()]
    }
}

impl App {
    /// The page, and the opening over it while it lasts.
    pub(super) fn under_splash<'a>(&'a self, page: Element<'a, Message>) -> Element<'a, Message> {
        let Some(splash) = &self.splash else { return page };
        let scale = self.round.scale.max(0.5) * self.scale_window(self.main);
        let layer = |layer| iced::widget::canvas(Drawing { of: splash, layer, scale }).width(Fill).height(Fill);
        let [r, g, b] = NIGHT.map(|v| v / 255.0);
        let night = Color { r, g, b, a: splash.strength() };
        let behind = container(iced::widget::Space::new()).width(Fill).height(Fill).style(move |_: &Theme| {
            container::Style { background: Some(iced::Background::Color(night)), ..Default::default() }
        });
        let board = stack![behind, layer(Layer::Dots), layer(Layer::Sheet)];
        if splash.is_leaving() {
            return stack![page, board].into();
        }
        stack![page, opaque(iced::widget::mouse_area(board).on_press(Message::SplashSkip))].into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_ends_and_waits_for_what_holds_it_up() {
        let (mut s, start) = (Splash::default(), Instant::now());
        assert!(s.go_on(start) && s.go_on(start + Duration::from_secs(60)));
        assert!(s.at <= 0.1, "a long wait isn't skipped over");
        let mut now = start + Duration::from_secs(60);
        let mut pictures = 0;
        while s.go_on(now) {
            now += Duration::from_millis(16);
            pictures += 1;
        }
        assert!((178..=190).contains(&pictures), "{pictures}");
        let mut s = Splash::default();
        assert!(!s.is_leaving());
        s.skip();
        assert!(s.is_leaving() && s.at < LENGTH);
    }

    #[test]
    fn the_board_covers_every_window() {
        for (w, h) in [(1480.0, 940.0), (1100.0, 700.0), (3840.0, 1200.0), (900.0, 1600.0)] {
            for scale in [1.0, 1.25, 2.0] {
                let b = Board::new(Size::new(w, h), scale);
                assert!(b.cols as f32 * b.step >= w && b.rows as f32 * b.step >= h);
                assert!((b.step * scale).fract() < 1e-3 || (b.step * scale).fract() > 0.999);
                assert!(b.logo.0 >= 0.0 && b.logo.0 + COLS as f32 <= b.cols as f32, "all of the logo's in it");
                assert!(b.logo.1 >= 0.0 && b.logo.1 + ROWS as f32 <= b.rows as f32);
            }
        }
    }
}
