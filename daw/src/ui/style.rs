// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The look: the DAW design's palette and type, as an iced theme and a few widget styles.

use iced::widget::{button, container, pick_list, slider, text_input};
use iced::{Background, Border, Color, Font, Theme, color};

const BG_: Color = color!(0x040508);
const PANEL_: Color = color!(0x07090e);
const LANE_BG_: Color = color!(0x05060a);
const LANE_ALT_: Color = color!(0x07090e);
const LINE_: Color = color!(0x171b26);
const TEXT_: Color = color!(0xf3f6ff);
const DIM_: Color = color!(0x8d95aa);
const VIOLET_: Color = color!(0xa66bff);
const BLUE_: Color = color!(0x19e8ff);
const AMBER_: Color = color!(0xffc21a);
const ROSE_: Color = color!(0xff3d6e);
const MINT_: Color = color!(0x2bff9a);

#[allow(non_snake_case)]
pub fn BG() -> Color {
    ink(BG_)
}
#[allow(non_snake_case)]
pub fn PANEL() -> Color {
    ink(PANEL_)
}
#[allow(non_snake_case)]
pub fn LANE_ALT() -> Color {
    ink(LANE_ALT_)
}
#[allow(non_snake_case)]
pub fn LINE() -> Color {
    ink(LINE_)
}
#[allow(non_snake_case)]
pub fn TEXT() -> Color {
    ink(TEXT_)
}
#[allow(non_snake_case)]
pub fn DIM() -> Color {
    ink(DIM_)
}
#[allow(non_snake_case)]
pub fn VIOLET() -> Color {
    ink(VIOLET_)
}
#[allow(non_snake_case)]
pub fn BLUE() -> Color {
    ink(BLUE_)
}
#[allow(non_snake_case)]
pub fn AMBER() -> Color {
    ink(AMBER_)
}
#[allow(non_snake_case)]
pub fn ROSE() -> Color {
    ink(ROSE_)
}
#[allow(non_snake_case)]
pub fn MINT() -> Color {
    ink(MINT_)
}
#[allow(non_snake_case)]
pub fn LANE_BG() -> Color {
    ink(LANE_BG_)
}

static PAPER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Switch between the dark theme and paper (light).
pub fn set_paper(on: bool) {
    PAPER.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub fn paper() -> bool {
    PAPER.load(std::sync::atomic::Ordering::Relaxed)
}

/// A colour of the dark design as the theme in use shows it. Paper turns the near-greys over
/// (dark grounds become warm paper, light text becomes ink) and deepens the accents so they read
/// on white.
pub fn ink(c: Color) -> Color {
    if !paper() {
        return c;
    }
    let (r, g, b) = (c.r, c.g, c.b);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let sat = if max == min { 0.0 } else { (max - min) / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4) };
    if sat < 0.3 || max - min < 0.12 {
        // A grey: turn it over, onto a warm paper.
        let t = 0.965 - l * 0.93;
        let paper = [1.0, 0.985, 0.955];
        Color { r: t * paper[0], g: t * paper[1], b: t * paper[2], a: c.a }
    } else {
        // An accent: deeper, and the brightest (green, blue, amber) as deep as it takes to be read.
        let light = 0.2126 * r.powf(2.2) + 0.7152 * g.powf(2.2) + 0.0722 * b.powf(2.2);
        let k = (0.13 / light.max(1e-3)).powf(1.0 / 2.2).min(0.62);
        Color { r: r * k, g: g * k, b: b * k, a: c.a }
    }
}

/// Words that matter less than others: as faint as they can be and still be read.
#[allow(non_snake_case)]
pub fn FAINT() -> Color {
    alpha(DIM(), if paper() { 1.0 } else { 0.82 })
}

/// Track colours, by the index a track keeps.
#[allow(non_snake_case)]
pub fn TRACK() -> [Color; 6] {
    TRACK_.map(ink)
}
const TRACK_: [Color; 6] = [VIOLET_, BLUE_, AMBER_, ROSE_, MINT_, color!(0x5b8cff)];

/// What they're called.
pub const TRACK_NAMES: [&str; 6] = ["Violet", "Cyan", "Yellow", "Red", "Green", "Blue"];

// A weight has to be asked for by name: one that isn't here gets another font altogether.
pub const SANS: Font = Font { weight: iced::font::Weight::Medium, ..Font::with_name("Space Grotesk") };
/// The same, lighter, for big words.
pub const LIGHT: Font = Font { weight: iced::font::Weight::Light, ..SANS };
pub const MONO: Font = Font::with_name("JetBrains Mono");

pub const FONTS: [&[u8]; 3] = [
    include_bytes!("../../../plugin/third_party/fonts/SpaceGrotesk-Medium.ttf"),
    include_bytes!("../../../plugin/third_party/fonts/SpaceGrotesk-Light.ttf"),
    include_bytes!("../../../plugin/third_party/fonts/JetBrainsMono-Regular.ttf"),
];

pub fn track_color(i: u8) -> Color {
    TRACK()[i as usize % 6]
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

pub fn theme() -> Theme {
    Theme::custom(
        "Prismo",
        iced::theme::Palette {
            background: BG(),
            text: TEXT(),
            primary: BLUE(),
            success: MINT(),
            warning: AMBER(),
            danger: ROSE(),
        },
    )
}

pub fn panel(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(PANEL())),
        border: Border { color: LINE(), width: 1.0, radius: 0.0.into() },
        text_color: Some(TEXT()),
        ..container::Style::default()
    }
}

pub fn fill(c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(Background::Color(c)), ..container::Style::default() }
}

/// The same, glowing.
pub fn lit(c: Color, on: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(c)),
        shadow: halo(c, on),
        ..container::Style::default()
    }
}

/// The light round something that's on. Paper has none: ink doesn't glow.
fn halo(c: Color, on: bool) -> iced::Shadow {
    iced::Shadow {
        color: if on && !paper() { alpha(c, 0.2) } else { Color::TRANSPARENT },
        offset: iced::Vector::ZERO,
        blur_radius: 10.0,
    }
}

/// A thin line round a thing, or none.
fn hair(a: f32) -> Color {
    alpha(TEXT(), if paper() { a * 1.6 } else { a })
}

/// A flat button, outlined; `on` lights it in `accent` (a toggle that's on, the playing
/// transport).
pub fn chip(on: bool, accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| word(on, accent, 0.13, status)
}

/// The same with no outline till it's pointed at, for where they're in rows by themselves.
pub fn quiet(on: bool, accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| word(on, accent, 0.0, status)
}

fn word(on: bool, accent: Color, edge: f32, status: button::Status) -> button::Style {
    let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let (bg, fg, edge) = match (on, status) {
        (true, _) => (alpha(accent, if hover { 0.24 } else { 0.12 }), accent, alpha(accent, 0.75)),
        (_, button::Status::Disabled) => (Color::TRANSPARENT, alpha(DIM(), 0.5), hair(edge * 0.6)),
        _ if hover => (hair(0.07), TEXT(), hair(0.34)),
        _ => (Color::TRANSPARENT, alpha(TEXT(), 0.84), hair(edge)),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border { color: edge, width: 1.0, radius: 3.0.into() },
        shadow: halo(accent, on),
        ..button::Style::default()
    }
}

pub fn picker(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let hover = matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened { .. });
    pick_list::Style {
        text_color: TEXT(),
        placeholder_color: DIM(),
        handle_color: DIM(),
        background: Background::Color(if hover { hair(0.07) } else { Color::TRANSPARENT }),
        border: Border { color: hair(if hover { 0.34 } else { 0.13 }), width: 1.0, radius: 3.0.into() },
    }
}

pub fn field(_: &Theme, status: text_input::Status) -> text_input::Style {
    let focus = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: Background::Color(hair(0.03)),
        border: Border { color: if focus { BLUE() } else { hair(0.13) }, width: 1.0, radius: 3.0.into() },
        icon: DIM(),
        placeholder: DIM(),
        value: TEXT(),
        selection: alpha(BLUE(), 0.3),
    }
}

pub fn fader(accent: Color) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_, status| {
        let hover = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
        slider::Style {
            rail: slider::Rail {
                backgrounds: (Background::Color(accent), Background::Color(hair(0.16))),
                width: 2.0,
                border: Border { radius: 2.0.into(), ..Border::default() },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Rectangle { width: if hover { 5 } else { 3 }, border_radius: 1.0.into() },
                background: Background::Color(TEXT()),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}

/// The same for what goes either way from its middle: lit from there to where it is. `at` is how far
/// along it is, 0 .. 1.
pub fn either_way(accent: Color, at: f32) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |theme, status| {
        let mut s = fader(accent)(theme, status);
        let rest = hair(0.16);
        // Each side of the handle is a line of its own, and the middle's somewhere along one of them.
        let side = |a: Color, b: Color, turn: f32| {
            let line = iced::gradient::Linear::new(iced::Degrees(90.0)).add_stop(0.0, a).add_stop(turn, a);
            Background::Gradient(line.add_stop((turn + 0.001).min(1.0), b).add_stop(1.0, b).into())
        };
        s.rail.backgrounds = match at - 0.5 {
            d if d > 0.01 => (side(rest, accent, 0.5 / at), Background::Color(rest)),
            d if d < -0.01 => (Background::Color(rest), side(accent, rest, -d / (1.0 - at))),
            _ => (Background::Color(rest), Background::Color(rest)),
        };
        s
    }
}

/// Small quiet words: what something's for, or what it's set to.
pub fn dim<'a>(words: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    iced::widget::text(words).size(11).font(SANS).color(DIM())
}

/// How much of its colour is behind a track that a script plays.
pub const WISHS: f32 = 0.16;

#[cfg(test)]
mod legible {
    use super::*;
    fn lum(c: Color) -> f32 {
        let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }
    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (a + 0.05) / (b + 0.05)
    }
    #[test]
    fn words_stand_out() {
        for light in [false, true] {
            set_paper(light);
            for (n, c) in [
                ("text", TEXT()),
                ("dim", DIM()),
                ("violet", VIOLET()),
                ("blue", BLUE()),
                ("amber", AMBER()),
                ("rose", ROSE()),
                ("mint", MINT()),
            ] {
                let by = contrast(c, PANEL()).min(contrast(c, BG()));
                // What's asked of small words, by the web's rules for those who see less well.
                assert!(by >= 4.5, "light: {light}, {n}: {by:.1}");
            }
            // As it comes out, over what's behind it.
            let f = FAINT();
            let over = |b: Color| {
                let m = |x: f32, y: f32| x * f.a + y * (1.0 - f.a);
                contrast(Color::from_rgb(m(f.r, b.r), m(f.g, b.g), m(f.b, b.b)), b)
            };
            let by = over(PANEL()).min(over(BG())).min(over(LANE_BG()));
            assert!(by >= 4.5, "light: {light}, faint: {by:.2}");
        }
        set_paper(false);
    }
}
