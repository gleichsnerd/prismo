// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The look: the DAW design's palette and type, as an iced theme and a few widget styles.

use iced::widget::{button, container, pick_list, slider, text_input};
use iced::{Background, Border, Color, Font, Theme, color};

pub const BG: Color = color!(0x06070a);
pub const PANEL: Color = color!(0x0c0e14);
pub const LANE: Color = color!(0x0a0c11);
pub const LANE_ALT: Color = color!(0x0d1016);
pub const LINE: Color = color!(0x1b1f2a);
pub const TEXT: Color = color!(0xe8e6f0);
pub const DIM: Color = color!(0x7d7f8c);
pub const VIOLET: Color = color!(0xb69cff);
pub const BLUE: Color = color!(0x7aa2ff);
pub const AMBER: Color = color!(0xffc06b);
pub const ROSE: Color = color!(0xff7a8a);
pub const MINT: Color = color!(0x6fe0b8);

/// Track colours, by the index a track keeps.
pub const TRACK: [Color; 6] = [VIOLET, BLUE, AMBER, ROSE, MINT, color!(0x8fd3ff)];

pub const SANS: Font = Font::with_name("Space Grotesk");
pub const MONO: Font = Font::with_name("JetBrains Mono");

pub const FONTS: [&[u8]; 2] = [
    include_bytes!("../../../plugin/third_party/fonts/SpaceGrotesk-Medium.ttf"),
    include_bytes!("../../../plugin/third_party/fonts/JetBrainsMono-Regular.ttf"),
];

pub fn track_color(i: u8) -> Color {
    TRACK[i as usize % TRACK.len()]
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

pub fn theme() -> Theme {
    Theme::custom(
        "Prismo",
        iced::theme::Palette {
            background: BG,
            text: TEXT,
            primary: VIOLET,
            success: MINT,
            warning: AMBER,
            danger: ROSE,
        },
    )
}

pub fn panel(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(PANEL)),
        border: Border { color: LINE, width: 1.0, radius: 0.0.into() },
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

pub fn fill(c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(Background::Color(c)), ..container::Style::default() }
}

/// A flat button; `on` lights it in `accent` (a toggle that's on, the playing transport).
pub fn chip(on: bool, accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let disabled = matches!(status, button::Status::Disabled);
        let (bg, fg, edge) = if on {
            (alpha(accent, if hover { 0.32 } else { 0.22 }), accent, alpha(accent, 0.7))
        } else {
            (
                if hover { color!(0x171a23) } else { color!(0x10131a) },
                if disabled { alpha(DIM, 0.5) } else { TEXT },
                LINE,
            )
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border { color: edge, width: 1.0, radius: 6.0.into() },
            ..button::Style::default()
        }
    }
}

pub fn picker(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let hover = matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened { .. });
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: DIM,
        handle_color: DIM,
        background: Background::Color(if hover { color!(0x171a23) } else { color!(0x10131a) }),
        border: Border { color: LINE, width: 1.0, radius: 6.0.into() },
    }
}

pub fn field(_: &Theme, status: text_input::Status) -> text_input::Style {
    let focus = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: Background::Color(color!(0x10131a)),
        border: Border { color: if focus { VIOLET } else { LINE }, width: 1.0, radius: 6.0.into() },
        icon: DIM,
        placeholder: DIM,
        value: TEXT,
        selection: alpha(VIOLET, 0.35),
    }
}

pub fn fader(accent: Color) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_, status| {
        let hover = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
        slider::Style {
            rail: slider::Rail {
                backgrounds: (Background::Color(alpha(accent, 0.8)), Background::Color(color!(0x1d2130))),
                width: 3.0,
                border: Border { radius: 2.0.into(), ..Border::default() },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: if hover { 6.0 } else { 5.0 } },
                background: Background::Color(TEXT),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}
