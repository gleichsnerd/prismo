// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A picture of a song's sound: time from left to right, low to high up the side, brighter where there's more
//! of it. The song's parts are named along the top and its bars numbered below, and under that is how loud it
//! gets. It's drawn a pixel at a time, so it needs no screen.

use iced::advanced::graphics::text::cosmic_text as text;
use text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache};

use super::ear::{self, BANDS, Bands, Ear, HOP, band_of, db};
use super::{Bars, Listening};

pub const WIDTH: usize = 1500;
pub const HEIGHT: usize = 760;

type Rgb = [u8; 3];
const NIGHT: Rgb = [12, 13, 22];
const LINE: Rgb = [70, 74, 100];
const WORDS: Rgb = [214, 216, 232];
const LOUD: Rgb = [110, 200, 255];
/// From nothing to the most there is.
const GLOW: [(f32, [f32; 3]); 6] = [
    (0.0, [12.0, 13.0, 22.0]),
    (0.25, [48.0, 28.0, 92.0]),
    (0.5, [150.0, 44.0, 138.0]),
    (0.7, [255.0, 92.0, 118.0]),
    (0.87, [255.0, 178.0, 96.0]),
    (1.0, [255.0, 248.0, 222.0]),
];

/// Where the sound's drawn, and how loud it is under that: left, top, right, bottom.
const SOUND: [usize; 4] = [84, 74, WIDTH - 20, 590];
const UNDER: [usize; 4] = [84, 632, WIDTH - 20, 734];
/// How far down from the brightest is dark, in dB.
const DEEP: f32 = 60.0;
/// The top and bottom of how loud it is, in LUFS.
const LOUDEST: f32 = -5.0;
const QUIETEST: f32 = -45.0;

struct Page {
    pixels: Vec<u8>,
    fonts: FontSystem,
    cache: SwashCache,
}

impl Page {
    fn new() -> Page {
        let mut db = text::fontdb::Database::new();
        crate::ui::style::FONTS.iter().for_each(|f| db.load_font_data(f.to_vec()));
        Page {
            pixels: NIGHT.repeat(WIDTH * HEIGHT),
            fonts: FontSystem::new_with_locale_and_db("en".into(), db),
            cache: SwashCache::new(),
        }
    }

    fn put(&mut self, x: usize, y: usize, c: Rgb, much: f32) {
        if x < WIDTH && y < HEIGHT {
            let p = &mut self.pixels[(y * WIDTH + x) * 3..][..3];
            p.iter_mut().zip(c).for_each(|(p, c)| *p = (*p as f32 + (c as f32 - *p as f32) * much).round() as u8);
        }
    }

    fn down(&mut self, x: usize, from: usize, to: usize, much: f32) {
        (from..to).for_each(|y| self.put(x, y, LINE, much));
    }

    fn across(&mut self, y: usize, from: usize, to: usize, much: f32) {
        (from..to).for_each(|x| self.put(x, y, LINE, much));
    }

    /// Some words made ready, and how wide they are.
    fn set(&mut self, words: &str, size: f32) -> (Buffer, f32) {
        let mut b = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.2));
        b.set_size(&mut self.fonts, None, None);
        let how = Attrs::new().family(Family::Name("Space Grotesk")).weight(text::Weight(500));
        b.set_text(&mut self.fonts, words, &how, Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fonts, false);
        let wide = b.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
        (b, wide)
    }

    /// Write something with its left side here: or its middle (0.5), or its right (1).
    fn write(&mut self, words: &str, size: f32, x: f32, y: f32, from: f32) {
        let (b, wide) = self.set(words, size);
        let left = (x - wide * from).round() as i32;
        let mut dots = vec![];
        let ink = text::Color::rgb(WORDS[0], WORDS[1], WORDS[2]);
        b.draw(&mut self.fonts, &mut self.cache, ink, |x, y, w, h, c| {
            for (i, j) in (0..w as i32).flat_map(|i| (0..h as i32).map(move |j| (i, j))) {
                dots.push((x + i, y + j, c.a() as f32 / 255.0));
            }
        });
        for (dx, dy, much) in dots {
            if let (Ok(x), Ok(y)) = (usize::try_from(left + dx), usize::try_from(y as i32 + dy)) {
                self.put(x, y, WORDS, much);
            }
        }
    }

    /// As much of a name as there's room for.
    fn cut(&mut self, words: &str, size: f32, room: f32) -> String {
        if self.set(words, size).1 <= room {
            return words.into();
        }
        let mut some: Vec<char> = words.chars().collect();
        while some.pop().is_some() {
            let short: String = some.iter().collect::<String>().trim_end().to_string() + "…";
            if self.set(&short, size).1 <= room {
                return if some.is_empty() { String::new() } else { short };
            }
        }
        String::new()
    }
}

fn glow(much: f32) -> Rgb {
    let much = much.clamp(0.0, 1.0);
    let i = GLOW.iter().rposition(|g| g.0 <= much).unwrap_or(0).min(GLOW.len() - 2);
    let ((a, from), (b, to)) = (GLOW[i], GLOW[i + 1]);
    std::array::from_fn(|k| (from[k] + (to[k] - from[k]) * (much - a) / (b - a)) as u8)
}

/// What there was over a column: the most of what's in it, or between two if it's narrower than they are apart.
fn column(looks: &[Bands], from: f64, to: f64) -> Bands {
    let last = looks.len().saturating_sub(1);
    let (a, b) = (from.ceil() as usize, to.ceil() as usize);
    if b > a {
        let some = &looks[a.min(last)..b.min(last + 1).max(a.min(last) + 1)];
        return std::array::from_fn(|k| some.iter().map(|l| l[k]).fold(0.0, f32::max));
    }
    let (i, on) = ((from as usize).min(last), from.fract() as f32);
    let next = &looks[(i + 1).min(last)];
    std::array::from_fn(|k| looks[i][k] + (next[k] - looks[i][k]) * on)
}

impl Listening {
    /// The picture, as a PNG: of the whole song, or of the track with this name.
    pub fn picture(&self, track: Option<&str>) -> Result<Vec<u8>, String> {
        let ear = match track {
            None => &self.whole,
            Some(name) => {
                let is = |id: u64| self.track(id).name.eq_ignore_ascii_case(name.trim());
                &self.tracks.iter().find(|t| is(t.0)).ok_or_else(|| self.no_track(name))?.1
            }
        };
        let mut page = Page::new();
        let title = track.map_or(self.set.name.clone(), |t| format!("{}: {t}", self.set.name));
        page.write(&title, 20.0, SOUND[0] as f32, 10.0, 0.0);
        self.draw_sound(&mut page, ear);
        self.draw_loudness(&mut page, ear);
        self.draw_bars(&mut page);
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, WIDTH as u32, HEIGHT as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&page.pixels).map_err(|e| e.to_string())?;
        w.finish().map_err(|e| e.to_string())?;
        Ok(out)
    }

    fn no_track(&self, name: &str) -> String {
        let all: Vec<&str> = self.tracks.iter().map(|t| self.track(t.0).name.as_str()).collect();
        format!("there's no track called {name} that makes sound. There's {}", super::words::listed(&all))
    }

    /// How many frames there are from the left side to the right.
    fn long(&self) -> usize {
        self.frames(self.all()).1
    }

    /// Where a frame is, from left to right.
    fn across(&self, frame: usize) -> f32 {
        SOUND[0] as f32 + (SOUND[2] - SOUND[0]) as f32 * (frame as f64 / self.long() as f64) as f32
    }

    fn draw_sound(&self, page: &mut Page, ear: &Ear) {
        let [left, top, right, bottom] = SOUND;
        let looks = self.long() as f64 / HOP as f64 / (right - left) as f64;
        let all: Vec<Bands> =
            (0..right - left).map(|x| column(&ear.looks, x as f64 * looks, (x + 1) as f64 * looks)).collect();
        // Nothing at all is dark, and not whatever's the most of nothing.
        let most = all.iter().flatten().fold(-60.0f32, |m, p| m.max(db(*p)));
        for (x, bands) in all.iter().enumerate() {
            let dbs = bands.map(db);
            for y in top..bottom {
                let at = (bottom - y) as f32 / (bottom - top) as f32 * BANDS as f32 - 0.5;
                let (i, on) = (at.max(0.0) as usize, at.max(0.0).fract());
                let much = dbs[i] + (dbs[(i + 1).min(BANDS - 1)] - dbs[i]) * on;
                page.put(left + x, y, glow(1.0 + (much - most) / DEEP), 1.0);
            }
        }
        for (hz, said) in [
            (50.0, "50 Hz"),
            (100.0, "100 Hz"),
            (200.0, "200 Hz"),
            (500.0, "500 Hz"),
            (1000.0, "1 kHz"),
            (2000.0, "2 kHz"),
            (5000.0, "5 kHz"),
            (10000.0, "10 kHz"),
        ] {
            let y = height_of(hz);
            page.across(y as usize, left, right, 0.35);
            page.write(said, 15.0, left as f32 - 10.0, y - 10.0, 1.0);
        }
    }

    fn draw_loudness(&self, page: &mut Page, ear: &Ear) {
        let [left, top, right, bottom] = UNDER;
        let up = |l: f32| ((l - QUIETEST) / (LOUDEST - QUIETEST)).clamp(0.0, 1.0) * (bottom - top) as f32;
        for x in left..right {
            let secs = (x - left) as f64 / (right - left) as f64 * self.long() as f64 / self.rate;
            let Some(l) = ear.going.get((secs / ear::BEAT) as usize) else { continue };
            (bottom - up(*l) as usize..bottom).for_each(|y| page.put(x, y, LOUD, 0.75));
        }
        for l in [-10.0, -20.0, -30.0] {
            let y = bottom as f32 - up(l);
            page.across(y as usize, left, right, 0.6);
            page.write(&format!("{l:.0} LUFS"), 15.0, left as f32 - 10.0, y - 10.0, 1.0);
        }
    }

    fn draw_bars(&self, page: &mut Page) {
        let start = self.bars[0].from;
        let wide = (SOUND[2] - SOUND[0]) as f32 / self.bars.len() as f32;
        // Every one, or every second or fourth and so on, for there to be room.
        let every = (0..).map(|i| 1u32 << i).find(|n| wide * *n as f32 >= 44.0).unwrap_or(1);
        for b in &self.bars {
            let numbered = (b.n - 1) % every == 0;
            if numbered || wide > 10.0 {
                let x = self.across(b.from - start);
                let much = if numbered { 0.7 } else { 0.25 };
                page.down(x as usize, SOUND[1], SOUND[3] + if numbered { 6 } else { 0 }, much);
                page.down(x as usize, UNDER[1], UNDER[3], much * 0.6);
                if numbered {
                    page.write(&b.n.to_string(), 16.0, x + 3.0, SOUND[3] as f32 + 6.0, 0.0);
                }
            }
        }
        page.write("Bar", 15.0, SOUND[0] as f32 - 10.0, SOUND[3] as f32 + 6.0, 1.0);
        for (name, bars) in self.parts.iter().filter(|p| !p.0.is_empty()) {
            let (from, to) = self.frames(Bars { ..*bars });
            let (x, end) = (self.across(from), self.across(to));
            let name = page.cut(name, 17.0, end - x - 10.0);
            page.down(x as usize, SOUND[1] - 28, SOUND[1], 1.0);
            page.write(&name, 17.0, x + 6.0, SOUND[1] as f32 - 26.0, 0.0);
        }
    }
}

/// How far down the page a pitch is.
pub(super) fn height_of(hz: f64) -> f32 {
    let b = band_of(hz);
    let on = (hz / ear::edge(b as f64)).ln() / (ear::edge(b as f64 + 1.0) / ear::edge(b as f64)).ln();
    SOUND[3] as f32 - (b as f32 + on as f32) / BANDS as f32 * (SOUND[3] - SOUND[1]) as f32
}

/// Where the sound's drawn: left, top, right, bottom.
#[cfg(test)]
pub(super) const INSIDE: [usize; 4] = SOUND;
