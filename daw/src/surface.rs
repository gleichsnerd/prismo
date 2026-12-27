// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Controllers that are known: what each one's pads, faders and buttons are for, and how to
//! light them to show what they do. Plugged in, they work. Only words here: bytes to what was
//! meant, and what there is to show to bytes. (ui/decks.rs does it.)
//!
//! The numbers are from the makers' own guides: Novation's programmer's references, Akai's
//! communication protocols, Korg's and Mackie's.

/// What's been plugged in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Launchpad X, Mini MK3 and Pro MK3, by the number in their messages.
    Launchpad(u8),
    LaunchpadMk2,
    ApcMini,
    ApcMini2,
    /// A Launchkey MK3, its port for programs.
    Launchkey,
    NanoKontrol,
    /// A box of faders that speaks Mackie Control.
    Mackie,
    /// A keyboard with knobs: their numbers.
    Knobs(&'static [u8]),
}

const MPK: &[u8] = &[70, 71, 72, 73, 74, 75, 76, 77];
const MINILAB3: &[u8] = &[86, 87, 89, 90, 110, 111, 116, 117];

/// What a port is, by its name.
pub fn known(port: &str) -> Option<Kind> {
    let n = port.to_lowercase();
    let has = |s: &str| n.contains(s);
    // Novation's have two ports: one for notes, one for programs. Windows only numbers them.
    let second =
        |word: &str| if cfg!(windows) { n.starts_with("midiin2") || n.starts_with("midiout2") } else { has(word) };
    if has("launchpad x") || has("lpx") {
        return second("lpx midi").then_some(Kind::Launchpad(0x0c));
    }
    if has("launchpad mini mk3") || has("lpminimk3") {
        return second("lpminimk3 midi").then_some(Kind::Launchpad(0x0d));
    }
    if has("launchpad pro mk3") || has("lppromk3") {
        return second("lppromk3 midi").then_some(Kind::Launchpad(0x0e));
    }
    if has("launchpad mk2") {
        return Some(Kind::LaunchpadMk2);
    }
    if has("launchkey") && has("mk3") || has("lkmk3") {
        return second("daw").then_some(Kind::Launchkey);
    }
    if has("apc mini mk2") {
        return (!has("notes")).then_some(Kind::ApcMini2);
    }
    if has("apc mini") {
        return Some(Kind::ApcMini);
    }
    if has("nanokontrol2") {
        return Some(Kind::NanoKontrol);
    }
    if has("mpk mini") {
        return Some(Kind::Knobs(MPK));
    }
    if has("minilab3") || has("minilab 3") {
        return (!has("mcu") && !has("din") && !has("alv")).then_some(Kind::Knobs(MINILAB3));
    }
    let faders = ["mackie control", "mcu pro", "platform m", "qcon"];
    if faders.iter().any(|f| has(f)) || has("x-touch") && !has("mini") && !has("compact") {
        return Some(Kind::Mackie);
    }
    None
}

/// Whether a port's one of those makers' controllers, any of its ports: not something to play
/// notes on.
pub fn brand(port: &str) -> bool {
    let n = port.to_lowercase();
    [
        "launchpad",
        "lpx",
        "lpmini",
        "lppro",
        "launchkey",
        "lkmk3",
        "apc mini",
        "nanokontrol",
        "x-touch",
        "mackie control",
    ]
    .iter()
    .any(|b| n.contains(b))
}

impl Kind {
    /// What it's called where its port's name says too much.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Launchpad(0x0c) => "Launchpad X",
            Kind::Launchpad(0x0d) => "Launchpad Mini",
            Kind::Launchpad(_) => "Launchpad Pro",
            Kind::LaunchpadMk2 => "Launchpad MK2",
            Kind::ApcMini => "APC mini",
            Kind::ApcMini2 => "APC mini mk2",
            Kind::Launchkey => "Launchkey",
            Kind::NanoKontrol => "nanoKONTROL2",
            Kind::Mackie => "Fader box",
            Kind::Knobs(MPK) => "MPK mini",
            Kind::Knobs(_) => "MiniLab 3",
        }
    }

    /// What it does, in a line.
    pub fn does(self) -> &'static str {
        match self {
            Kind::Launchpad(0x0e) => {
                "Pads start clips, the right side starts rows. The arrows move, and Play and Record do"
            }
            Kind::Launchpad(_) | Kind::LaunchpadMk2 => {
                "Pads start clips, the right side starts rows. On top: move by the arrows, play, stop all, record"
            }
            Kind::ApcMini | Kind::ApcMini2 => {
                "Pads start clips, faders are volumes. The buttons below stop a track, or what you choose with Shift"
            }
            Kind::Launchkey => "Pads start clips, knobs turn the chosen sound's main controls, faders are volumes",
            Kind::NanoKontrol => "Faders are volumes, knobs move left and right, S, M and R do as on the tracks",
            Kind::Mackie => "Its faders move with the song's, and the screens say which tracks they are",
            Kind::Knobs(_) => "The knobs turn the chosen sound's main controls",
        }
    }

    /// Its pads and keys aren't for playing notes.
    pub fn alone(self) -> bool {
        !matches!(self, Kind::Knobs(_))
    }
    pub fn motors(self) -> bool {
        self == Kind::Mackie
    }
    /// How much of the clip grid it has: columns and rows.
    pub fn grid(self) -> Option<(usize, usize)> {
        match self {
            Kind::Launchpad(_) | Kind::LaunchpadMk2 | Kind::ApcMini | Kind::ApcMini2 => Some((8, 8)),
            Kind::Launchkey => Some((8, 2)),
            _ => None,
        }
    }
    /// Its knobs are the chosen track's sound (or else each track's pan).
    pub fn knobs_for_sound(self) -> bool {
        matches!(self, Kind::Launchkey | Kind::Knobs(_))
    }

    /// What it's told first, and last.
    pub fn hello(self) -> Vec<Vec<u8>> {
        match self {
            // Its own note layouts put away: every pad a light and a button.
            Kind::Launchpad(id) => vec![vec![0xf0, 0, 0x20, 0x29, 2, id, 0x0e, 1, 0xf7]],
            Kind::LaunchpadMk2 => vec![vec![0xf0, 0, 0x20, 0x29, 2, 0x18, 0x22, 0, 0xf7]],
            // A program's here; the knobs for the sound, the faders for volumes.
            Kind::Launchkey => vec![vec![0x9f, 0x0c, 0x7f], vec![0xbf, 9, 2], vec![0xbf, 10, 1]],
            _ => vec![],
        }
    }
    pub fn goodbye(self) -> Vec<Vec<u8>> {
        match self {
            Kind::Launchpad(id) => vec![vec![0xf0, 0, 0x20, 0x29, 2, id, 0x0e, 0, 0xf7]],
            Kind::Launchkey => vec![vec![0x9f, 0x0c, 0]],
            _ => vec![],
        }
    }
}

/// What was meant by a press or a turn. Columns count from the left of what it shows, rows from
/// the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    Pad {
        col: usize,
        row: usize,
        down: bool,
    },
    Scene(usize),
    /// What it shows, that many columns and rows on.
    Move(i32, i32),
    /// How far up, 0 to 1 (column 8: the master).
    Fader(usize, f32),
    /// Let go of, or taken hold of (where it can tell).
    Touch(usize, bool),
    /// A knob that stops at both ends, 0 to 1.
    Knob(usize, f32),
    /// One that goes round, by so much of its whole range.
    Turn(usize, f32),
    Play,
    Stop,
    Record,
    Loop,
    Click,
    StopAll,
    Below(Below, usize),
}

/// What the buttons below the columns are for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Below {
    #[default]
    Stop,
    Solo,
    Mute,
    Arm,
    Choose,
}

pub type Rgb = [u8; 3];
pub const OFF: Rgb = [0; 3];

/// A column, as it's to be shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    pub there: bool,
    pub name: String,
    /// Its volume in decibels, as words.
    pub level: String,
    /// Where its fader is, 0 to 1.
    pub fader: f32,
    /// 0 to 1, the middle a half.
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub arm: bool,
    pub chosen: bool,
    pub going: bool,
}

/// Everything there is to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub pads: [[Rgb; 8]; 8],
    pub scenes: [Rgb; 8],
    pub columns: [Column; 8],
    pub master: f32,
    pub playing: bool,
    pub recording: bool,
    pub looping: bool,
    pub click: bool,
}

/// One that's plugged in, and what's held on it.
#[derive(Clone, Debug)]
pub struct Surface {
    pub kind: Kind,
    shift: bool,
    pub below: Below,
    touched: [bool; 9],
}

impl Surface {
    pub fn new(kind: Kind) -> Surface {
        Surface { kind, shift: false, below: Below::Stop, touched: [false; 9] }
    }

    /// What a message from it means, if it means anything.
    pub fn hear(&mut self, m: [u8; 3]) -> Option<Does> {
        let (what, ch) = (m[0] & 0xf0, m[0] & 0x0f);
        let (n, v) = (m[1] as usize, m[2] as f32 / 127.0);
        let note = matches!(what, 0x80 | 0x90);
        let cc = what == 0xb0;
        let down = m[2] > 0 && what != 0x80;
        // A button that does something once, as it goes down.
        let once = |d: Does| if down { Some(d) } else { None };
        match self.kind {
            Kind::Launchpad(_) | Kind::LaunchpadMk2 => {
                let (tens, ones) = (n / 10, n % 10);
                if note && (1..=8).contains(&tens) && (1..=8).contains(&ones) {
                    return Some(Does::Pad { col: ones - 1, row: 8 - tens, down });
                }
                if (note || cc) && (1..=8).contains(&tens) && ones == 9 {
                    return once(Does::Scene(8 - tens));
                }
                if !cc {
                    return None;
                }
                if self.kind == Kind::Launchpad(0x0e) {
                    return once(match n {
                        80 => Does::Move(0, -1),
                        70 => Does::Move(0, 1),
                        91 => Does::Move(-1, 0),
                        92 => Does::Move(1, 0),
                        20 => Does::Play,
                        10 => Does::Record,
                        8 => Does::StopAll,
                        _ => return None,
                    });
                }
                let first = if self.kind == Kind::LaunchpadMk2 { 104 } else { 91 };
                once(match n.checked_sub(first)? {
                    0 => Does::Move(0, -1),
                    1 => Does::Move(0, 1),
                    2 => Does::Move(-1, 0),
                    3 => Does::Move(1, 0),
                    4 => Does::Play,
                    5 => Does::StopAll,
                    7 => Does::Record,
                    _ => return None,
                })
            }
            Kind::ApcMini | Kind::ApcMini2 => {
                let new = self.kind == Kind::ApcMini2;
                let (below, side, shift) = if new { (100, 112, 122) } else { (64, 82, 98) };
                if cc && (48..=56).contains(&n) {
                    return Some(Does::Fader(n - 48, v));
                }
                if !note {
                    return None;
                }
                if n < 64 {
                    return Some(Does::Pad { col: n % 8, row: 7 - n / 8, down });
                }
                if n == shift {
                    self.shift = down;
                    return None;
                }
                if (below..below + 8).contains(&n) {
                    let k = n - below;
                    if !self.shift {
                        return once(Does::Below(self.below, k));
                    }
                    // The arrows are printed on the first four of one, the last four of the other.
                    return once(match if new { k.checked_sub(4)? } else { k } {
                        0 => Does::Move(0, -1),
                        1 => Does::Move(0, 1),
                        2 => Does::Move(-1, 0),
                        3 => Does::Move(1, 0),
                        _ => return None,
                    });
                }
                if (side..side + 8).contains(&n) {
                    let k = n - side;
                    if !self.shift {
                        return once(Does::Scene(k));
                    }
                    if !down {
                        return None;
                    }
                    self.below = match k {
                        0 => Below::Stop,
                        1 => Below::Solo,
                        2 if new => Below::Mute,
                        2 => Below::Arm,
                        3 if new => Below::Arm,
                        3 => Below::Mute,
                        4 => Below::Choose,
                        7 => return Some(Does::StopAll),
                        _ => return None,
                    };
                }
                None
            }
            Kind::Launchkey => {
                if note && ch == 0 {
                    return match n {
                        96..=103 => Some(Does::Pad { col: n - 96, row: 0, down }),
                        112..=119 => Some(Does::Pad { col: n - 112, row: 1, down }),
                        _ => None,
                    };
                }
                if !cc || ch != 15 {
                    return None;
                }
                match n {
                    21..=28 => Some(Does::Knob(n - 21, v)),
                    53..=61 => Some(Does::Fader(n - 53, v)),
                    37..=44 => once(Does::Below(Below::Choose, n - 37)),
                    102 => once(Does::Move(1, 0)),
                    103 => once(Does::Move(-1, 0)),
                    104 => once(Does::Move(0, -1)),
                    105 => once(Does::Move(0, 1)),
                    115 => once(Does::Play),
                    116 => once(Does::Stop),
                    117 => once(Does::Record),
                    118 => once(Does::Loop),
                    _ => None,
                }
            }
            Kind::NanoKontrol => {
                if !cc {
                    return None;
                }
                match n {
                    0..=7 => Some(Does::Fader(n, v)),
                    16..=23 => Some(Does::Knob(n - 16, v)),
                    32..=39 => once(Does::Below(Below::Solo, n - 32)),
                    48..=55 => once(Does::Below(Below::Mute, n - 48)),
                    64..=71 => once(Does::Below(Below::Arm, n - 64)),
                    41 => once(Does::Play),
                    42 => once(Does::Stop),
                    45 => once(Does::Record),
                    46 => once(Does::Loop),
                    58 => once(Does::Move(-8, 0)),
                    59 => once(Does::Move(8, 0)),
                    _ => None,
                }
            }
            Kind::Mackie => {
                if what == 0xe0 && ch < 9 {
                    let at = (m[1] as u16 | (m[2] as u16) << 7) as f32 / 16383.0;
                    return Some(Does::Fader(ch as usize, at));
                }
                if cc && (16..24).contains(&n) {
                    let by = (m[2] & 0x3f) as f32 / 100.0;
                    return Some(Does::Turn(n - 16, if m[2] & 0x40 != 0 { -by } else { by }));
                }
                if !note {
                    return None;
                }
                if (104..=112).contains(&n) {
                    self.touched[n - 104] = down;
                    return Some(Does::Touch(n - 104, down));
                }
                once(match n {
                    0..=7 => Does::Below(Below::Arm, n),
                    8..=15 => Does::Below(Below::Solo, n - 8),
                    16..=23 => Does::Below(Below::Mute, n - 16),
                    24..=31 => Does::Below(Below::Choose, n - 24),
                    46 => Does::Move(-8, 0),
                    47 => Does::Move(8, 0),
                    48 => Does::Move(-1, 0),
                    49 => Does::Move(1, 0),
                    86 => Does::Loop,
                    89 => Does::Click,
                    93 => Does::Stop,
                    94 => Does::Play,
                    95 => Does::Record,
                    _ => return None,
                })
            }
            Kind::Knobs(at) => {
                let i = at.iter().position(|x| *x as usize == n).filter(|_| cc)?;
                Some(Does::Knob(i, v))
            }
        }
    }

    /// What it's to be sent to show that. Each is a light, a motor or some words by a number of
    /// its own, so only those that change need sending.
    pub fn show(&self, l: &Look) -> Vec<(u16, Vec<u8>)> {
        let mut out: Vec<(u16, Vec<u8>)> = vec![];
        let white = [90, 90, 90];
        let (green, red) = ([0, 255, 60], [255, 0, 20]);
        let lit = |on: bool, c: Rgb| if on { c } else { c.map(|x| x / 6) };
        let below = |c: &Column| {
            let on = match self.below {
                Below::Stop => c.going,
                Below::Solo => c.solo,
                Below::Mute => c.mute,
                Below::Arm => c.arm,
                Below::Choose => c.chosen,
            };
            c.there && on
        };
        match self.kind {
            Kind::Launchpad(id) => {
                let mut led = |n: usize, c: Rgb| {
                    let [r, g, b] = c.map(|x| x / 2);
                    out.push((n as u16, vec![0xf0, 0, 0x20, 0x29, 2, id, 3, 3, n as u8, r, g, b, 0xf7]));
                };
                self.launchpad(l, &mut led);
                let arrows: &[usize] = if id == 0x0e { &[80, 70, 91, 92] } else { &[91, 92, 93, 94] };
                arrows.iter().for_each(|n| led(*n, white));
                let (play, stop, rec) = if id == 0x0e { (20, 8, 10) } else { (95, 96, 98) };
                led(play, lit(l.playing, green));
                led(stop, lit(l.columns.iter().any(|c| c.going), [255, 90, 0]));
                led(rec, lit(l.recording, red));
            }
            Kind::LaunchpadMk2 => {
                let mut led = |n: usize, c: Rgb| {
                    let [r, g, b] = c.map(|x| x / 4);
                    out.push((n as u16, vec![0xf0, 0, 0x20, 0x29, 2, 0x18, 0x0b, n as u8, r, g, b, 0xf7]));
                };
                self.launchpad(l, &mut led);
                (104..108).for_each(|n| led(n, white));
                led(108, lit(l.playing, green));
                led(109, lit(l.columns.iter().any(|c| c.going), [255, 90, 0]));
                led(111, lit(l.recording, red));
            }
            Kind::ApcMini => {
                let mut led = |n: usize, v: u8| out.push((n as u16, vec![0x90, n as u8, v]));
                for (row, pads) in l.pads.iter().enumerate() {
                    for (col, c) in pads.iter().enumerate() {
                        led((7 - row) * 8 + col, three(*c));
                    }
                }
                for k in 0..8 {
                    led(64 + k, below(&l.columns[k]) as u8);
                    led(82 + k, (l.scenes[k] != OFF) as u8);
                }
            }
            Kind::ApcMini2 => {
                let mut led = |n: usize, ch: u8, v: u8| out.push((n as u16, vec![0x90 | ch, n as u8, v]));
                for (row, pads) in l.pads.iter().enumerate() {
                    for (col, c) in pads.iter().enumerate() {
                        // The sixth channel: as bright as they go.
                        led((7 - row) * 8 + col, 6, palette(*c));
                    }
                }
                for k in 0..8 {
                    led(100 + k, 0, below(&l.columns[k]) as u8);
                    led(112 + k, 0, (l.scenes[k] != OFF) as u8);
                }
            }
            Kind::Launchkey => {
                for (row, first) in [(0, 96u8), (1, 112)] {
                    for (col, c) in l.pads[row].iter().enumerate() {
                        let n = first + col as u8;
                        out.push((n as u16, vec![0x90, n, palette(*c)]));
                    }
                }
            }
            Kind::NanoKontrol | Kind::Knobs(_) => {}
            Kind::Mackie => {
                let mut led = |n: usize, on: bool| out.push((n as u16, vec![0x90, n as u8, if on { 127 } else { 0 }]));
                for (k, c) in l.columns.iter().enumerate() {
                    led(k, c.arm);
                    led(8 + k, c.solo);
                    led(16 + k, c.mute);
                    led(24 + k, c.chosen);
                }
                led(86, l.looping);
                led(89, l.click);
                led(93, !l.playing);
                led(94, l.playing);
                led(95, l.recording);
                for (k, c) in l.columns.iter().enumerate() {
                    // A hand on it is stronger.
                    if !self.touched[k] {
                        out.push((200 + k as u16, bend(k as u8, c.fader)));
                    }
                    // A ring of eleven, one lit: where it is from side to side.
                    let ring = if c.there { 1 + (c.pan * 10.0).round() as u8 } else { 0 };
                    out.push((220 + k as u16, vec![0xb0, 48 + k as u8, ring]));
                    for (line, said) in [&c.name, &c.level].into_iter().enumerate() {
                        let mut m = vec![0xf0, 0, 0, 0x66, 0x14, 0x12, (line * 56 + k * 7) as u8];
                        m.extend(short(said));
                        m.push(0xf7);
                        out.push((240 + (line * 8 + k) as u16, m));
                    }
                }
                if !self.touched[8] {
                    out.push((208, bend(8, l.master)));
                }
            }
        }
        out
    }

    /// The grid and the side, on any Launchpad.
    fn launchpad(&self, l: &Look, led: &mut dyn FnMut(usize, Rgb)) {
        for (row, pads) in l.pads.iter().enumerate() {
            for (col, c) in pads.iter().enumerate() {
                led((8 - row) * 10 + col + 1, *c);
            }
            led((8 - row) * 10 + 9, l.scenes[row]);
        }
    }
}

fn bend(ch: u8, at: f32) -> Vec<u8> {
    let v = (at.clamp(0.0, 1.0) * 16383.0).round() as u16;
    vec![0xe0 | ch, (v & 0x7f) as u8, (v >> 7) as u8]
}

/// Six letters and a space, plain ones.
fn short(s: &str) -> [u8; 7] {
    let mut out = [b' '; 7];
    let plain = s.chars().map(|c| if c == '\u{2212}' { '-' } else { c }).filter(|c| (' '..='~').contains(c));
    for (o, c) in out.iter_mut().zip(plain.take(6)) {
        *o = c as u8;
    }
    out
}

/// Green, red or yellow: all the first APC mini has.
fn three([r, g, b]: Rgb) -> u8 {
    if r.max(g).max(b) == 0 {
        0
    } else if g > 200 && r < 90 && b < 120 {
        1
    } else if r > 200 && g < 90 && b < 90 {
        3
    } else {
        5
    }
}

/// The nearest of the hundred and twenty-eight colours Novation and Akai number alike: fourteen
/// hues, each pale, full, dimmer and dim.
pub fn palette([r, g, b]: Rgb) -> u8 {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    if hi == 0 {
        return 0;
    }
    let (rf, gf, bf, d) = (r as f32, g as f32, b as f32, (hi - lo) as f32);
    if d < hi as f32 * 0.15 {
        return if hi > 170 {
            3
        } else if hi > 80 {
            2
        } else {
            1
        };
    }
    let hue = 60.0
        * if hi == r {
            ((gf - bf) / d).rem_euclid(6.0)
        } else if hi == g {
            (bf - rf) / d + 2.0
        } else {
            (rf - gf) / d + 4.0
        };
    const HUES: [f32; 14] =
        [0.0, 22.0, 60.0, 95.0, 120.0, 135.0, 150.0, 165.0, 195.0, 215.0, 240.0, 262.0, 300.0, 340.0];
    let far = |h: f32| {
        let d = (h - hue).abs();
        d.min(360.0 - d)
    };
    let k = (0..14).min_by(|a, b| far(HUES[*a]).total_cmp(&far(HUES[*b]))).unwrap_or(0) as u8;
    4 + k * 4
        + if hi > 170 {
            1
        } else if hi > 70 {
            2
        } else {
            3
        }
}

/// A fader's place for a level, and back: the top's 6 dB, and most of the travel is where it's
/// used.
pub fn place(db: f32) -> f32 {
    if db <= -59.9 { 0.0 } else { 10f32.powf((db - 6.0) / 40.0).clamp(0.0, 1.0) }
}
pub fn level(at: f32) -> f32 {
    if at <= 0.001 { -60.0 } else { (40.0 * at.log10() + 6.0).clamp(-60.0, 6.0) }
}

/// A knob or a fader that can't move itself: it takes hold when it comes to where the control
/// is, so nothing jumps.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hold {
    was: Option<f32>,
    has: bool,
}

impl Hold {
    /// It's moved to `to`, and the control's at `now`: does it have it?
    pub fn moved(&mut self, to: f32, now: f32) -> bool {
        let was = self.was.replace(to);
        let past = was.is_some_and(|w| (w - now) * (to - now) <= 0.0);
        self.has = self.has || past || (to - now).abs() < 0.03;
        self.has
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_known() {
        for (name, kind) in [
            ("APC MINI", Some(Kind::ApcMini)),
            ("APC mini mk2 Control", Some(Kind::ApcMini2)),
            ("APC mini mk2 Notes", None),
            ("nanoKONTROL2 SLIDER/KNOB", Some(Kind::NanoKontrol)),
            ("X-Touch INT", Some(Kind::Mackie)),
            ("X-TOUCH MINI", None),
            ("MPK mini 3", Some(Kind::Knobs(MPK))),
            ("Keystation 49", None),
        ] {
            assert_eq!(known(name), kind, "{name}");
        }
        #[cfg(not(windows))]
        for (name, kind) in [
            ("Launchpad X LPX MIDI Out", Some(Kind::Launchpad(0x0c))),
            ("Launchpad X LPX DAW Out", None),
            ("Launchpad Mini MK3 LPMiniMK3 MIDI Out", Some(Kind::Launchpad(0x0d))),
            ("Launchkey MK3 49 LKMK3 DAW Out", Some(Kind::Launchkey)),
            ("Launchkey MK3 49 LKMK3 MIDI Out", None),
        ] {
            assert_eq!(known(name), kind, "{name}");
        }
    }

    #[test]
    fn a_pad_lights_where_its_pressed() {
        // Whatever the numbers, the pad pressed is the one that's lit for that square.
        for kind in [Kind::Launchpad(0x0c), Kind::LaunchpadMk2, Kind::ApcMini, Kind::ApcMini2, Kind::Launchkey] {
            let (cols, rows) = kind.grid().unwrap();
            let mut s = Surface::new(kind);
            let blank = s.show(&Look::default());
            for (col, row) in (0..cols).flat_map(|c| (0..rows).map(move |r| (c, r))) {
                let mut l = Look::default();
                l.pads[row][col] = [0, 255, 60];
                let new: Vec<_> = s.show(&l).into_iter().zip(&blank).filter(|(a, b)| a != *b).collect();
                assert_eq!(new.len(), 1);
                let n = new[0].0.0 as u8;
                let want = |down| Some(Does::Pad { col, row, down });
                assert_eq!(s.hear([0x90, n, 100]), want(true), "{kind:?} {n}");
                assert_eq!(s.hear([0x90, n, 0]), want(false));
                assert_eq!(s.hear([0x80, n, 64]), want(false));
            }
        }
        // The corners, as the guides have them: the first is top left, 81 on a Launchpad.
        let mut s = Surface::new(Kind::Launchpad(0x0d));
        assert_eq!(s.hear([0x90, 81, 127]), Some(Does::Pad { col: 0, row: 0, down: true }));
        assert_eq!(s.hear([0x90, 18, 127]), Some(Does::Pad { col: 7, row: 7, down: true }));
        assert_eq!(s.hear([0xb0, 89, 127]), Some(Does::Scene(0)));
        let mut s = Surface::new(Kind::ApcMini2);
        assert_eq!(s.hear([0x90, 0x38, 127]), Some(Does::Pad { col: 0, row: 0, down: true }));
    }

    #[test]
    fn shift_changes_whats_below() {
        let mut s = Surface::new(Kind::ApcMini2);
        assert_eq!(s.hear([0x90, 102, 127]), Some(Does::Below(Below::Stop, 2)));
        s.hear([0x90, 122, 127]);
        assert_eq!(s.hear([0x90, 113, 127]), None);
        assert_eq!(s.hear([0x90, 107, 127]), Some(Does::Move(1, 0)));
        s.hear([0x80, 122, 0]);
        assert_eq!(s.hear([0x90, 102, 127]), Some(Does::Below(Below::Solo, 2)));
        let mut l = Look::default();
        (l.columns[2].there, l.columns[2].solo) = (true, true);
        assert!(s.show(&l).contains(&(102, vec![0x90, 102, 1])));
    }

    #[test]
    fn faders_say_and_do_the_same() {
        let mut s = Surface::new(Kind::Mackie);
        for db in [-40.0f32, -12.0, 0.0, 6.0] {
            let mut l = Look::default();
            l.columns[3] =
                Column { there: true, name: "Bass drum".into(), fader: place(db), pan: 0.5, ..Column::default() };
            let sent = s.show(&l);
            let m = &sent.iter().find(|x| x.0 == 203).unwrap().1;
            let Some(Does::Fader(3, at)) = s.hear([m[0], m[1], m[2]]) else { panic!() };
            assert!((level(at) - db).abs() < 0.02, "{db} {}", level(at));
            let words = &sent.iter().find(|x| x.0 == 243).unwrap().1;
            assert_eq!(words[..7], [0xf0, 0, 0, 0x66, 0x14, 0x12, 21]);
            assert_eq!(&words[7..14], b"Bass d ");
        }
        // Held, it isn't fought with.
        s.hear([0x90, 107, 127]);
        assert!(s.show(&Look::default()).iter().all(|x| x.0 != 203));
        assert_eq!(s.hear([0xb0, 16, 0x41]), Some(Does::Turn(0, -0.01)));
    }

    #[test]
    fn nothing_jumps() {
        let mut h = Hold::default();
        assert!(!h.moved(0.1, 0.7) && !h.moved(0.4, 0.7));
        assert!(h.moved(0.8, 0.7), "past it");
        assert!(h.moved(0.2, 0.8), "and it has it now");
    }

    #[test]
    fn colours_are_near() {
        assert_eq!([palette(OFF), palette([255, 0, 0]), palette([0, 255, 0]), palette([0, 0, 255])], [0, 5, 21, 45]);
        assert_eq!(palette([255, 0, 84]), 57, "as Akai's table has it");
        assert_eq!(palette([30, 30, 30]), 1);
    }
}
