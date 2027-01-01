// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What's marked in code: a note as it's played, a mistake, and a number that can be turned. The page that's written
//! in is iced's, which doesn't say where on the screen its words are. So it's drawn to an [`Onlooker`] first, which
//! is told, and passes it on to the screen.

use std::ops::Range;

use iced::advanced::graphics::text::editor::Weak;
use iced::advanced::{Renderer as _, image, renderer::Quad, text};
use iced::{Background, Border, Color, Font, Pixels, Point, Rectangle, Renderer, Size, Transformation, border};

use super::style::*;

/// What's written, where it's an [`Onlooker`] that sees it drawn.
pub type Code = iced::widget::text_editor::Content<Onlooker>;

/// Why a piece of the code is marked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// It's being played: 1 as it begins, and less as it goes on.
    Played(f32),
    Wrong,
    /// It's a number, and the pointer's on it.
    Turns,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub line: usize,
    pub at: Range<usize>,
    pub why: Why,
}

/// One row of the code as it's seen. A long line may have several.
struct Row {
    line: usize,
    top: f32,
    height: f32,
    /// Each letter: where it is in the line, and on the screen.
    letters: Vec<(Range<usize>, Range<f32>)>,
}

/// Is drawn to in place of the screen, and remembers what was.
#[derive(Default)]
pub struct Onlooker {
    quads: Vec<(Quad, Background)>,
    text: Option<(Weak, Point, Color, Rectangle)>,
    rows: Vec<Row>,
}

impl Onlooker {
    /// Draw it all where it was meant to go, with these marks behind the words.
    pub fn pass_on(&self, to: &mut Renderer, marks: &[Mark]) {
        let Some((words, at, color, within)) = &self.text else {
            self.quads.iter().for_each(|(q, b)| to.fill_quad(*q, *b));
            return;
        };
        let mut quads = self.quads.iter();
        // The page itself, and the marks on it. What's left is the caret, or what's selected.
        quads.by_ref().take(1).for_each(|(q, b)| to.fill_quad(*q, *b));
        for m in marks {
            self.places(m.line, &m.at).filter_map(|r| r.intersection(within)).for_each(|r| draw(to, r, m.why));
        }
        quads.for_each(|(q, b)| to.fill_quad(*q, *b));
        if let Some(words) = words.upgrade() {
            text::Renderer::fill_editor(to, &words, *at, *color, *within);
        }
    }

    /// Where on the screen a piece of a line is.
    pub fn places(&self, line: usize, at: &Range<usize>) -> impl Iterator<Item = Rectangle> {
        let found = self.rows.iter().filter(move |r| r.line == line).filter_map(|r| {
            let mut inside = r.letters.iter().filter(|l| l.0.start < at.end && l.0.end > at.start).map(|l| &l.1);
            let first = inside.next()?;
            let (from, to) = inside.fold((first.start, first.end), |x, l| (x.0.min(l.start), x.1.max(l.end)));
            Some(Rectangle::new(Point::new(from, r.top), Size::new(to - from, r.height)))
        });
        found.collect::<Vec<_>>().into_iter()
    }

    /// The line and the letter that are at a point.
    pub fn letter_at(&self, p: Point) -> Option<(usize, usize)> {
        let row = self.rows.iter().find(|r| (r.top..r.top + r.height).contains(&p.y))?;
        row.letters.iter().find(|l| l.1.contains(&p.x)).map(|l| (row.line, l.0.start))
    }
}

fn draw(to: &mut Renderer, r: Rectangle, why: Why) {
    let plain = |bounds| Quad { bounds, ..Quad::default() };
    let foot = r.y + r.height;
    match why {
        Why::Played(how) => {
            let bounds = Rectangle { x: r.x - 2.0, width: r.width + 4.0, ..r };
            let edge = Border { color: alpha(AMBER(), how * 0.9), width: 1.0, radius: border::radius(4) };
            to.fill_quad(Quad { border: edge, ..plain(bounds) }, alpha(AMBER(), how * 0.4));
        }
        Why::Turns => {
            let bounds = Rectangle { y: foot - 1.0, height: 1.0, ..r };
            to.fill_quad(plain(bounds), AMBER());
        }
        // A line that goes up and down.
        Why::Wrong => {
            const STEP: f32 = 2.0;
            for i in 0..(r.width / STEP).ceil() as usize {
                let down = [0.0, 1.0, 2.0, 1.0][i % 4];
                let bounds = Rectangle::new(Point::new(r.x + i as f32 * STEP, foot - 3.0 + down), Size::new(STEP, 1.5));
                to.fill_quad(plain(bounds), ROSE());
            }
        }
    }
}

impl iced::advanced::Renderer for Onlooker {
    fn fill_quad(&mut self, quad: Quad, background: impl Into<Background>) {
        self.quads.push((quad, background.into()));
    }
    fn reset(&mut self, _: Rectangle) {
        *self = Onlooker::default();
    }
    // A page that's written in has none of these.
    fn start_layer(&mut self, _: Rectangle) {}
    fn end_layer(&mut self) {}
    fn start_transformation(&mut self, _: Transformation) {}
    fn end_transformation(&mut self) {}
    fn allocate_image(
        &mut self,
        _: &image::Handle,
        _: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
    ) {
    }
}

impl text::Renderer for Onlooker {
    type Font = Font;
    type Paragraph = <Renderer as text::Renderer>::Paragraph;
    type Editor = <Renderer as text::Renderer>::Editor;

    const ICON_FONT: Font = <Renderer as text::Renderer>::ICON_FONT;
    const CHECKMARK_ICON: char = <Renderer as text::Renderer>::CHECKMARK_ICON;
    const ARROW_DOWN_ICON: char = <Renderer as text::Renderer>::ARROW_DOWN_ICON;
    const SCROLL_UP_ICON: char = <Renderer as text::Renderer>::SCROLL_UP_ICON;
    const SCROLL_DOWN_ICON: char = <Renderer as text::Renderer>::SCROLL_DOWN_ICON;
    const SCROLL_LEFT_ICON: char = <Renderer as text::Renderer>::SCROLL_LEFT_ICON;
    const SCROLL_RIGHT_ICON: char = <Renderer as text::Renderer>::SCROLL_RIGHT_ICON;
    const ICED_LOGO: char = <Renderer as text::Renderer>::ICED_LOGO;

    // (The code says which font and size it's in.)
    fn default_font(&self) -> Font {
        MONO
    }
    fn default_size(&self) -> Pixels {
        Pixels(13.0)
    }
    fn fill_paragraph(&mut self, _: &Self::Paragraph, _: Point, _: Color, _: Rectangle) {}
    fn fill_text(&mut self, _: text::Text, _: Point, _: Color, _: Rectangle) {}
    fn fill_editor(&mut self, words: &Self::Editor, at: Point, color: Color, within: Rectangle) {
        let rows = words.buffer().layout_runs().map(|r| Row {
            line: r.line_i,
            top: at.y + r.line_top,
            height: r.line_height,
            letters: r.glyphs.iter().map(|g| (g.start..g.end, at.x + g.x..at.x + g.x + g.w)).collect(),
        });
        self.rows = rows.collect();
        self.text = Some((words.downgrade(), at, color, within));
    }
}
