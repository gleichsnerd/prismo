// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A library of sounds to start from: drum hits, basses, notes, chords, textures, effects, and
//! loops in fourteen styles. They aren't shipped: each is a recipe here, and Prismo plays and
//! records them itself on the user's computer. So there's nothing to download, and nobody
//! else's rights in any of it: what comes out is free for anyone to use.
//!
//! Every loop is in A minor and C major (the same notes), so any of them goes with any other.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::model::{Instrument, Note, Point, Set, Target};

pub const NAME: &str = "Prismo sounds";
const RATE: u32 = 48000;

/// One sound of the library.
pub struct Item {
    /// Its folder and name, without the ending.
    pub name: String,
    make: Make,
}

enum Make {
    /// A drum on its own: the kit, its key and its number in the kit.
    Hit(Instrument, u8, usize),
    /// Keys held for so many seconds, with this much of a room round them.
    Held(&'static str, Vec<u8>, f64, f32),
    /// A cymbal backwards, up to its beginning.
    Reversed(Instrument, u8),
    /// A recording of a real one.
    Real(&'static str),
    /// Everything low and loud at once, in a big room.
    Impact(Instrument),
    Loop(usize, Piece),
}

#[derive(Clone, Copy, PartialEq)]
enum Piece {
    Drums(usize),
    /// A beat without its kick, snare and clap, to lay over another.
    Tops,
    Fill,
    Bass(usize),
    Chords(usize),
    Tune(usize),
}

/// What a style's loops are made of. Drums: a line a drum by its key, a letter a sixteenth (`X`
/// hard, `x` as usual, `-` soft), two bars. The rest: `step.length.which` in sixteenths, bar by
/// bar with `|` between; `which` counts up the scale from the chord's root (bass, tune), or
/// picks the chord's notes (0 all, 1 to 4 one).
struct Style {
    name: &'static str,
    bpm: f64,
    swing: f32,
    kit: &'static str,
    /// Its four chords, by their roots.
    roots: [u8; 4],
    /// Chords of four notes, not three.
    rich: bool,
    /// The chords duck at each beat, as if under a kick.
    pump: bool,
    drums: [&'static str; 2],
    bass: (&'static str, [&'static str; 2]),
    chords: (&'static str, [&'static str; 2]),
    tune: (&'static str, [&'static str; 2]),
}

const A: u8 = 9;
const B: u8 = 11;
const C: u8 = 0;
const D: u8 = 2;
const E: u8 = 4;
const F: u8 = 5;
const G: u8 = 7;

const STYLES: &[Style] = &[
    Style {
        name: "House",
        bpm: 124.0,
        swing: 0.12,
        kit: "",
        roots: [A, F, C, G],
        rich: true,
        pump: true,
        drums: [
            "36 X...X...X...X...X...X...X...X... 39 ....X.......X.......X.......X..- 41 ..x...x...x...x...x...x...x...x. 40 x.-xx.-xx.-xx.-xx.-xx.-xx.-xx.-x 48 -.--.-.--.--.-.--.--.-.--.--.-.-",
            "36 X...X...X...X...X...X...X...X.x. 38 ....X.......X.......X.......X... 41 ..X...X...X...X...X...X...X...X. 47 ...x..x....x..x....x..x....x.x..",
        ],
        bass: ("Bass · Round bass", ["2.2.0 6.2.0 10.2.0 14.2.7", "0.2.0 3.2.0 6.2.7 10.2.0 13.1.4 14.2.7"]),
        chords: ("Keys · Dance piano", ["0.3.0 3.3.0 6.4.0 11.3.0", "2.2.0 6.2.0 10.2.0 13.3.0"]),
        tune: (
            "Pluck · Trance pluck",
            [
                "0.2.0 3.2.2 6.2.4 8.2.2 11.2.4 14.2.6|0.2.4 3.2.2 6.2.0 10.4.2",
                "2.1.4 3.1.4 6.2.2 10.1.4 11.1.4 14.2.6",
            ],
        ),
    },
    Style {
        name: "Techno",
        bpm: 132.0,
        swing: 0.0,
        kit: "Heavy",
        roots: [A, A, F, G],
        rich: false,
        pump: true,
        drums: [
            "36 X...X...X...X...X...X...X...X... 41 ..x...x...x...x...x...x...x...x. 40 -.-x-.-x-.-x-.-x-.-x-.-x-.-x-.-x 37 ......x..x............x..x....x.",
            "36 X...X...X...X...X...X...X...X..x 39 ............X...............X... 46 ..x...x...x...x...x...x...x...x. 48 x-x-x-x-x-x-x-x-x-x-x-x-x-x-x-x-",
        ],
        bass: (
            "Bass · Acid bass",
            [
                "0.1.0 2.1.0 3.1.7 5.1.0 6.1.0 8.1.2 10.1.0 11.1.7 13.1.0 14.1.4",
                "2.1.0 3.1.0 6.1.0 7.1.0 10.1.0 11.1.0 14.1.0 15.1.7",
            ],
        ),
        chords: ("Synth · Metal bass", ["3.1.0 6.1.0 11.1.0 14.1.0", "0.1.0 3.1.0 6.1.0 9.1.0 12.1.0"]),
        tune: ("Pluck · Echo pluck", ["0.1.0 3.1.0 6.1.2 9.1.0 12.1.4", "4.1.4 7.1.4 12.1.2 15.1.0"]),
    },
    Style {
        name: "Hip hop",
        bpm: 90.0,
        swing: 0.32,
        kit: "Dusty",
        roots: [A, D, F, E],
        rich: true,
        pump: false,
        drums: [
            "36 X..x...x..X.....X..x....x.X..x.. 38 ....X.......X..-....X..-....X... 40 x.x.x.x.x.x.x.x.x.x.x.x.x.x.xx..",
            "36 X.....x.X.x.....X.....x...x..x.. 38 ....X.......X.......X.......X.-x 40 x.-.x.-.x.-.x.-.x.-.x.-.x.-..... 41 ..............................x.",
        ],
        bass: ("Bass · Plucked upright", ["0.3.0 3.2.0 7.2.4 10.4.0 14.2.2", "0.6.0 8.1.0 10.3.2 13.3.4"]),
        chords: ("Keys · Dusty piano", ["0.6.0 10.5.0", "0.3.0 6.2.0 8.7.0"]),
        tune: (
            "Pluck · Muted guitar",
            ["0.2.4 2.2.6 4.4.4 10.2.2 12.4.0", "2.1.0 3.1.2 4.3.4 8.2.2 11.3.0|2.1.4 3.1.6 4.6.7 12.4.4"],
        ),
    },
    Style {
        name: "Lo-fi",
        bpm: 78.0,
        swing: 0.38,
        kit: "Quiet room",
        roots: [F, E, D, C],
        rich: true,
        pump: false,
        drums: [
            "36 X......x..x.....X......x..x...-. 38 ....x.......x.......x.......x..- 40 x.-.x.-.x.-.x.-.x.-.x.-.x.-.x.--",
            "36 X.....x...x.....X..x......x..... 37 ....x.......x.......x.......x... 46 ..-...-...-...-...-...-...-...-. 48 -.-.-.-.-.-.-.-.-.-.-.-.-.-.-.-.",
        ],
        bass: ("Bass · Round bass", ["0.6.0 7.1.0 10.5.4", "0.4.0 6.2.2 8.4.4 14.2.2"]),
        chords: ("Keys · Electric keys", ["0.7.0 8.2.0 11.4.0", "0.4.1 1.4.2 2.5.3 3.6.4 10.5.0"]),
        tune: ("Keys · Vibraphone", ["2.3.4 6.2.6 8.6.4|2.3.2 6.2.4 8.6.0", "0.2.0 2.2.2 4.6.4 12.2.2 14.2.1"]),
    },
    Style {
        name: "Trap",
        bpm: 140.0,
        swing: 0.0,
        kit: "Boomy",
        roots: [A, A, F, E],
        rich: false,
        pump: false,
        drums: [
            "36 X.....x...X.........x..x..X..... 39 ........X...............X....... 38 ........X...............X......- 40 x.x.x.xxx.x.xxxxx.x.xxx.x.x.x-x-",
            "36 X..x......X..x..X......x..X...x. 38 ........X...............X..-.... 40 x-x-x-x-x-xxx-x-x-x-xxxxx-x-x-x- 41 ..............x...............x.",
        ],
        bass: ("Bass · Gliding sub", ["0.6.0 10.5.0", "0.3.0 3.6.0 10.3.7 13.3.4"]),
        chords: ("Keys · Glass keys", ["0.15.0", "0.2.1 2.2.3 4.2.2 6.2.3 8.2.1 10.2.3 12.2.2 14.2.3"]),
        tune: (
            "Keys · Tubular bells",
            ["0.3.4 3.3.2 6.4.0 12.4.1|0.3.4 3.3.2 6.8.6", "0.2.0 2.2.4 4.2.2 6.2.4 8.2.0 10.2.4 12.2.1 14.2.4"],
        ),
    },
    Style {
        name: "Drum and bass",
        bpm: 174.0,
        swing: 0.0,
        kit: "Tight",
        roots: [A, F, G, E],
        rich: true,
        pump: false,
        drums: [
            "36 X.........X.....X.........X..... 38 ....X..-.-..X..-....X..-.-..X... 40 x.x.x.x.x.x.x.x.x.x.x.x.x.x.x.x. 46 ..-...-...-...-...-...-...-...-.",
            "36 X..x......X.....X.x.......X..x.. 38 ....X..-.x..X..-....X..-.x..X.xx 40 x-x-x-x-x-x-x-x-x-x-x-x-x-x-x-x-",
        ],
        bass: ("Bass · Dirty wobble", ["0.6.0 6.2.0 10.6.0", "0.3.0 4.1.0 6.4.2 12.3.0"]),
        chords: ("Pad · Warm pad", ["0.16.0", "0.6.0 10.6.0"]),
        tune: (
            "Lead · Smooth lead",
            ["0.6.4 6.2.6 8.8.7|0.6.4 6.2.2 8.8.0", "0.1.0 2.1.2 4.1.4 6.1.7 8.1.4 10.1.2 12.3.0"],
        ),
    },
    Style {
        name: "Garage",
        bpm: 132.0,
        swing: 0.5,
        kit: "Tight",
        roots: [D, G, C, A],
        rich: true,
        pump: false,
        drums: [
            "36 X.........x.....X......x..x..... 38 ....X.......X.......X.......X..- 40 x.xxx.x.x.xxx.x.x.xxx.x.x.xxx.x. 41 ..x...x...x...x...x...x...x...x.",
            "36 X..x......X.....X..x......X..x.. 39 ....X.......X.......X.......X... 37 .......x.-.........-...x.-....x. 48 x-xxx-x-x-xxx-x-x-xxx-x-x-xxx-x-",
        ],
        bass: ("Bass · Organ bass", ["0.2.0 3.1.0 6.2.4 10.2.0 13.2.7", "0.1.0 3.3.0 7.1.7 10.2.4 14.1.2"]),
        chords: ("Keys · Soft organ", ["3.2.0 6.1.0 11.2.0 14.1.0", "0.2.0 3.1.0 7.1.0 10.3.0"]),
        tune: ("Pluck · Bubble", ["0.1.4 3.1.6 6.1.4 7.1.2 10.2.4 14.1.0", "2.1.7 3.1.6 6.2.4 11.1.2 12.2.4"]),
    },
    Style {
        name: "Reggaeton",
        bpm: 95.0,
        swing: 0.0,
        kit: "Deep",
        roots: [A, F, C, G],
        rich: false,
        pump: false,
        drums: [
            "36 X...X...X...X...X...X...X...X... 38 ...x..x....x..x....x..x....x..xx 40 x.x.x.x.x.x.x.x.x.x.x.x.x.x.x.x.",
            "36 X...X...X...X...X...X...X...X.x. 37 ...X..X....X..X....X..X....X..X. 48 x-x-x-x-x-x-x-x-x-x-x-x-x-x-x-x- 41 ..............x...............x.",
        ],
        bass: ("Bass · Deep sub", ["0.3.0 3.3.0 6.2.0 8.3.0 11.3.0 14.2.4", "0.3.0 4.2.0 7.1.4 8.3.0 12.4.7"]),
        chords: (
            "Pluck · Nylon guitar",
            ["0.2.1 2.2.3 4.2.2 6.2.4 8.2.1 10.2.3 12.2.2 14.2.4", "0.3.0 3.3.0 6.2.0 11.3.0"],
        ),
        tune: ("Pluck · Steel drum", ["0.2.4 3.2.4 6.2.6 8.2.4 11.2.2 14.2.0", "0.3.0 3.3.2 6.4.4|0.3.4 3.3.6 6.6.7"]),
    },
    Style {
        name: "Disco",
        bpm: 118.0,
        swing: 0.0,
        kit: "Bright",
        roots: [D, G, C, A],
        rich: true,
        pump: false,
        drums: [
            "36 X...X...X...X...X...X...X...X... 38 ....X.......X.......X.......X.-x 41 ..x...x...x...x...x...x...x...x. 40 x...x...x...x...x...x...x...x...",
            "36 X...X...X...X...X...X...X...X... 39 ....X.......X.......X.......X... 41 ..x...x...x...x...x...x...x...x. 47 x.xx.xx.x.xx.xx.x.xx.xx.x.xx.xx. 48 -x-x-x-x-x-x-x-x-x-x-x-x-x-x-x-x",
        ],
        bass: (
            "Bass · Picked bass",
            [
                "0.2.0 2.2.7 4.2.0 6.2.7 8.2.0 10.2.7 12.2.0 14.2.7",
                "0.2.0 2.1.0 4.2.7 7.1.0 8.2.0 10.1.4 12.2.5 14.2.6",
            ],
        ),
        chords: ("Keys · Funky keys", ["2.1.0 3.1.0 6.1.0 10.1.0 11.1.0 14.1.0", "0.1.0 3.1.0 6.2.0 11.1.0 14.1.0"]),
        tune: ("Pad · String section", ["0.8.4 8.4.6 12.4.7|0.12.4 12.4.2", "0.2.7 2.2.6 4.4.4 10.2.4 12.4.2"]),
    },
    Style {
        name: "Synthwave",
        bpm: 100.0,
        swing: 0.0,
        kit: "",
        roots: [A, F, C, G],
        rich: false,
        pump: true,
        drums: [
            "36 X.......X.......X.......X.x..... 38 ....X.......X.......X.......X... 40 x.x.x.x.x.x.x.x.x.x.x.x.x.x.x.x.",
            "36 X...X...X...X...X...X...X...X... 38 ....X.......X.......X.......X... 40 xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx 44 ............................x.x. 42 ..............................x.",
        ],
        bass: (
            "Bass · Square bass",
            [
                "0.1.0 2.1.0 4.1.0 6.1.0 8.1.0 10.1.0 12.1.0 14.1.0",
                "0.1.0 1.1.0 2.1.7 4.1.0 5.1.0 6.1.7 8.1.0 9.1.0 10.1.7 12.1.0 13.1.0 14.1.7",
            ],
        ),
        chords: ("Pad · Slow sweep", ["0.16.0", "0.3.0 4.3.0 8.3.0 12.3.0"]),
        tune: (
            "Lead · Retro game",
            [
                "0.6.4 6.2.2 8.4.0 12.4.2|0.6.4 6.2.6 8.8.7",
                "0.1.0 1.1.2 2.1.4 3.1.7 4.1.0 5.1.2 6.1.4 7.1.7 8.1.0 9.1.2 10.1.4 11.1.7 12.1.0 13.1.2 14.1.4 15.1.7",
            ],
        ),
    },
    Style {
        name: "Ambient",
        bpm: 80.0,
        swing: 0.0,
        kit: "Quiet room",
        roots: [C, A, F, G],
        rich: true,
        pump: false,
        drums: [
            "36 X...............x............... 48 ..-...-...-...-...-...-...-...-. 46 ........-...............-.......",
            "36 X.........-.....X............... 37 ............-...............-... 42 ......................-.........",
        ],
        bass: ("Bass · Deep sub", ["0.16.0", "0.8.0 8.8.4"]),
        chords: ("Pad · Velvet", ["0.16.0", "0.8.0 8.8.0"]),
        tune: ("Pluck · Music box", ["0.4.4 6.4.6 12.4.2|2.4.0 8.8.4", "0.2.0 3.2.4 6.2.7 9.2.4 12.2.2"]),
    },
    Style {
        name: "Pop",
        bpm: 110.0,
        swing: 0.0,
        kit: "Bright",
        roots: [C, G, A, F],
        rich: false,
        pump: false,
        drums: [
            "36 X.......X.x.....X.......X.x...x. 38 ....X.......X.......X.......X... 40 x.x.x.x.x.x.x.x.x.x.x.x.x.x.x.x.",
            "36 X..x..x.X..x..x.X..x..x.X..x..x. 39 ....X.......X.......X.......X... 48 -.x.-.x.-.x.-.x.-.x.-.x.-.x.-.x.",
        ],
        bass: (
            "Bass · Picked bass",
            ["0.2.0 2.2.0 4.2.0 6.2.0 8.2.0 10.2.0 12.2.0 14.2.0", "0.3.0 3.3.0 6.2.0 8.3.0 11.3.4 14.2.2"],
        ),
        chords: ("Keys · Warm keys", ["0.3.0 4.3.0 8.3.0 12.3.0", "0.3.0 3.3.0 6.4.0 10.5.0"]),
        tune: ("Lead · Whistle", ["0.2.4 2.2.4 4.2.2 6.4.0 12.2.2 14.2.4|0.6.4 8.6.2", "0.3.7 3.3.6 6.2.4 8.6.4"]),
    },
    Style {
        name: "Afrobeats",
        bpm: 108.0,
        swing: 0.14,
        kit: "Deep",
        roots: [A, G, F, G],
        rich: true,
        pump: false,
        drums: [
            "36 X..x..x...x.....X..x..x...x..x.. 37 ...x..x...x.x.....x..x...x.x.... 48 x-xxx-xxx-xxx-xxx-xxx-xxx-xxx-xx",
            "36 X.....x...x.....X.....x...x..... 38 ...x......x........x......x..... 47 x..x..x...x.x...x..x..x...x.x... 40 ..x...x...x...x...x...x...x...x. 42 ..............xx................",
        ],
        bass: ("Bass · Rubber bass", ["0.2.0 3.2.0 6.2.4 10.2.0 12.2.2", "3.2.0 6.2.0 10.3.4 14.2.2"]),
        chords: ("Pluck · Marimba", ["0.1.1 3.1.2 6.1.3 8.1.1 11.1.2 14.1.4", "2.1.0 5.1.0 8.1.0 11.1.0"]),
        tune: ("Pluck · Thumb piano", ["0.2.4 3.2.2 6.2.0 8.2.2 11.2.4 14.2.2", "2.1.7 3.1.6 5.2.4 8.2.6 10.4.4"]),
    },
    Style {
        name: "Dubstep",
        bpm: 140.0,
        swing: 0.0,
        kit: "Crunchy",
        roots: [A, A, F, G],
        rich: false,
        pump: false,
        drums: [
            "36 X.........x.....X..x......x..... 38 ........X...............X....... 40 x.-.x.-.x.-.x.-.x.-.x.-.x.-.x-x-",
            "36 X..x..........x.X.....x...x..x.. 39 ........X...............X....... 41 ....x.......x.......x.......x... 48 x-x-x-x-x-x-x-x-x-x-x-x-x-x-x-x-",
        ],
        bass: ("Bass · Talking bass", ["0.6.0 6.2.0 8.4.0 12.4.4", "0.2.0 3.2.0 6.2.7 8.6.0 14.2.2"]),
        chords: ("Pad · Dark drone", ["0.16.0", "0.7.0 8.7.0"]),
        tune: (
            "Lead · Hyper lead",
            ["0.4.0 4.2.2 6.2.4 8.8.2|0.4.4 4.2.6 6.2.4 8.8.0", "0.1.7 2.1.7 3.1.6 6.1.4 8.1.7 10.1.7 11.1.6 14.1.4"],
        ),
    },
];

/// What each of the kit's drums is called here, by its number.
const DRUMS: [(&str, &str); 16] = [
    ("Kicks", "kick"),
    ("Snares", "rim"),
    ("Snares", "snare"),
    ("Claps", "clap"),
    ("Hats", "closed hat"),
    ("Hats", "open hat"),
    ("Percussion", "low tom"),
    ("Percussion", "mid tom"),
    ("Percussion", "high tom"),
    ("Hats", "crash"),
    ("Hats", "ride"),
    ("Percussion", "cowbell"),
    ("Percussion", "shaker"),
    ("Kicks", "long kick"),
    ("Snares", "short snare"),
    ("Hats", "pedal hat"),
];

fn kit(name: &str) -> Instrument {
    if name.is_empty() { Instrument::kit() } else { Instrument::drums(name) }
}

/// Everything there is to be made.
pub fn items() -> Vec<Item> {
    let mut v = vec![];
    let mut add = |name: String, make: Make| v.push(Item { name, make });
    let pads = crate::instrument::kit_pads();
    let kits: Vec<&'static str> = std::iter::once("").chain(crate::sounds::KITS.iter().map(|k| k.0)).collect();
    for k in &kits {
        let called = if k.is_empty() { "Plain" } else { k };
        for (i, (dir, drum)) in DRUMS.iter().enumerate() {
            if let Some((key, _)) = pads.get(i) {
                add(format!("Drums/{dir}/{called} {drum}"), Make::Hit(kit(k), *key, i));
            }
        }
        add(format!("Effects/{called} impact"), Make::Impact(kit(k)));
        add(format!("Effects/{called} reverse sweep"), Make::Reversed(kit(k), 45));
    }
    for h in crate::real::hits() {
        add(h.name.clone(), Make::Real(&h.file));
    }
    for (group, sound, _) in crate::sounds::SYNTH {
        let s: &'static str = sound;
        match *group {
            "Bass" => {
                for (n, key) in [("C", 36), ("F", 41), ("A", 45)] {
                    add(format!("Bass/{s} {n}"), Make::Held(s, vec![key], 0.9, 0.0));
                }
            }
            "Keys" | "Pluck" | "Lead" => {
                add(format!("Notes/{s} note C"), Make::Held(s, vec![60], 0.8, 0.12));
                if *group != "Lead" {
                    for (n, root) in [("Am", A), ("C", C), ("F", F), ("G", G)] {
                        add(format!("Chords/{s} chord {n}"), Make::Held(s, voiced(root, true), 0.7, 0.15));
                    }
                }
            }
            "Pad" => {
                for (n, root) in [("Am", A), ("C", C), ("F", F), ("G", G)] {
                    add(format!("Chords/{s} chord {n}"), Make::Held(s, voiced(root, true), 2.5, 0.2));
                }
                add(format!("Textures/{s} texture Am"), Make::Held(s, vec![45, 57, 64, 71, 76], 12.0, 0.6));
                add(format!("Textures/{s} texture C"), Make::Held(s, vec![48, 55, 62, 67, 76], 12.0, 0.6));
            }
            "Effect" => {
                for (n, key, secs) in [("short", 72, 0.6), ("long", 60, 4.0)] {
                    add(format!("Effects/{s} fx {n}"), Make::Held(s, vec![key], secs, 0.25));
                }
            }
            _ => {}
        }
    }
    for (i, s) in STYLES.iter().enumerate() {
        use Piece::*;
        let all = [
            ("drum loop 1", Drums(0)),
            ("drum loop 2", Drums(1)),
            ("top loop", Tops),
            ("drum fill", Fill),
            ("bass loop 1", Bass(0)),
            ("bass loop 2", Bass(1)),
            ("chord loop 1", Chords(0)),
            ("chord loop 2", Chords(1)),
            ("melody loop 1", Tune(0)),
            ("melody loop 2", Tune(1)),
        ];
        for (what, piece) in all {
            let key = if matches!(piece, Drums(_) | Tops | Fill) { "" } else { " Am" };
            add(format!("Loops/{0}/{0} {what} {1}bpm{key}", s.name, s.bpm), Make::Loop(i, piece));
        }
    }
    v
}

/// Steps up the scale of white keys from a note.
const SCALE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
fn above(root: i32, steps: i32) -> i32 {
    let from = root / 12 * 7 + SCALE.iter().position(|s| *s == root % 12).unwrap_or(0) as i32;
    let to = from + steps;
    to.div_euclid(7) * 12 + SCALE[to.rem_euclid(7) as usize]
}

/// A chord's notes, close to one another round middle C, whatever its root.
fn voiced(root: u8, rich: bool) -> Vec<u8> {
    // The seventh on B's chord and the like would be sour next to the rest: B has none.
    let steps: &[i32] = if rich && root != B { &[0, 2, 4, 6] } else { &[0, 2, 4] };
    let mut v: Vec<u8> = steps
        .iter()
        .map(|s| (above(60 + root as i32, *s) % 12) as u8)
        .map(|class| 55 + (class + 12 - 55 % 12) % 12)
        .collect();
    v.sort();
    v
}

fn note(key: i32, at: f64, long: f64, velocity: f32) -> Note {
    Note { key: key.clamp(0, 127) as u8, start: at / 4.0, length: long / 4.0, velocity, ..Default::default() }
}

/// A beat's notes, for so many bars. No two alike in weight, as a hand's aren't, though always
/// the same.
fn beat(text: &str, bars: usize, tops: bool) -> Vec<Note> {
    let mut out = vec![];
    let words: Vec<&str> = text.split_whitespace().collect();
    for w in words.chunks_exact(2) {
        let key: i32 = w[0].parse().unwrap_or(36);
        if tops && [36, 38, 39].contains(&key) {
            continue;
        }
        let line = w[1].as_bytes();
        for i in 0..bars * 16 {
            let v = match line[i % line.len()] {
                b'X' => 1.0,
                b'x' => 0.76,
                b'-' => 0.42,
                _ => continue,
            };
            let hand = ((i * 7 + key as usize * 13) % 11) as f32 / 11.0 - 0.5;
            out.push(note(key, i as f64, 1.0, (v + hand * 0.1f32).min(1.0)));
        }
    }
    out
}

/// Writes one bar: from its root, the numbers written for it, and the beat it starts at.
type Bar<'a> = &'a dyn Fn(u8, &[i32], &mut Vec<Note>, f64);

impl Style {
    /// What a piece plays, how long it is in beats, and what on.
    fn piece(&self, p: Piece) -> (Vec<Note>, f64, Instrument) {
        let sound = |label: &str| crate::ui::instrument_from(label).unwrap_or_else(|| named(label));
        let tuned = |bars: &str, f: Bar| {
            let bars: Vec<&str> = bars.split('|').collect();
            let mut out = vec![];
            for (bar, root) in self.roots.iter().enumerate() {
                for w in bars[bar % bars.len()].split_whitespace() {
                    let n: Vec<i32> = w.split('.').filter_map(|x| x.parse().ok()).collect();
                    f(*root, &n, &mut out, (bar * 16) as f64);
                }
            }
            out
        };
        let weight = |step: i32| {
            if step % 8 == 0 {
                0.88
            } else if step % 4 == 0 {
                0.8
            } else {
                0.72
            }
        };
        match p {
            Piece::Drums(i) => (beat(self.drums[i], 4, false), 16.0, kit(self.kit)),
            Piece::Tops => (beat(self.drums[0], 4, true), 16.0, kit(self.kit)),
            Piece::Fill => {
                // The beat's first half, then a run down the drums.
                let mut v = beat(self.drums[0], 1, false);
                v.retain(|n| n.start < 2.0);
                let run = [38, 38, 44, 44, 43, 43, 42, 42];
                let busy = self.bpm < 125.0;
                for (i, key) in run.iter().enumerate().filter(|(i, _)| busy || i % 2 == 0 || *i > 5) {
                    v.push(note(*key, 8.0 + i as f64, 1.0, 0.6 + 0.05 * i as f32));
                }
                (v, 4.0, kit(self.kit))
            }
            Piece::Bass(i) => {
                let play = |root: u8, n: &[i32], out: &mut Vec<Note>, bar: f64| {
                    let low = 40 + (root as i32 + 12 - 40 % 12) % 12;
                    out.push(note(above(low, n[2]), bar + n[0] as f64, n[1] as f64 - 0.15, weight(n[0])));
                };
                (tuned(self.bass.1[i], &play), 16.0, sound(self.bass.0))
            }
            Piece::Chords(i) => {
                let play = |root: u8, n: &[i32], out: &mut Vec<Note>, bar: f64| {
                    let keys = voiced(root, self.rich);
                    for (k, key) in keys.iter().enumerate() {
                        if n[2] == 0 || (n[2] as usize - 1) % keys.len() == k {
                            out.push(note(*key as i32, bar + n[0] as f64, n[1] as f64 - 0.15, weight(n[0]) - 0.08));
                        }
                    }
                };
                (tuned(self.chords.1[i], &play), 16.0, sound(self.chords.0))
            }
            Piece::Tune(i) => {
                let play = |root: u8, n: &[i32], out: &mut Vec<Note>, bar: f64| {
                    let from = 57 + (root as i32 + 12 - 57 % 12) % 12;
                    let key = above(from, n[2]);
                    out.push(note(
                        if key > 84 { key - 12 } else { key },
                        bar + n[0] as f64,
                        n[1] as f64 - 0.15,
                        weight(n[0]),
                    ));
                };
                (tuned(self.tune.1[i], &play), 16.0, sound(self.tune.0))
            }
        }
    }
}

/// A sound by its own name alone.
fn named(label: &str) -> Instrument {
    Instrument::prism(Some(label.rsplit(" · ").next().unwrap_or(label)))
}

/// Put an effect on a track, with some of its controls set by their names.
fn effect(s: &mut Set, track: u64, kind: &str, set: &[(&str, f32)]) {
    let Some(id) = s.add_device(track, kind) else { return };
    let Some(spec) = crate::devices::spec(kind) else { return };
    let Some(d) = s.track_mut(track).and_then(|t| t.devices.iter_mut().find(|d| d.id == id)) else { return };
    for (label, v) in set {
        if let Some((i, p)) = spec.params.iter().enumerate().find(|(_, p)| p.label == *label) {
            d.params[i] = p.real.map_or(*v, |r| r.of(*v));
        }
    }
}

/// Bounce it, and take out what's lower than can be heard: a sound that sits off centre clicks
/// where it's cut.
fn play(s: &Set, tail: f64) -> Vec<f32> {
    let mut x = crate::audio::bounce_on(1, s, &Default::default(), RATE as f64, tail);
    let k = 1.0 - (-std::f64::consts::TAU * 8.0 / RATE as f64).exp();
    let mut low = [0f64; 2];
    for f in x.chunks_exact_mut(2) {
        for (v, low) in f.iter_mut().zip(&mut low) {
            *low += (*v as f64 - *low) * k;
            *v -= *low as f32;
        }
    }
    x
}

/// A set that plays these notes from its beginning, a beat a second.
fn holding(inst: Instrument, notes: &[(u8, f32)], secs: f64) -> (Set, u64) {
    let mut s = Set { tempo: 60.0, ..Set::default() };
    let t = s.add_track("Sound", inst);
    if let Some(c) = s.add_clip(t, 0.0, secs).and_then(|c| s.clip_mut(c)) {
        c.notes = notes
            .iter()
            .map(|(key, velocity)| Note {
                key: *key,
                start: 0.0,
                length: secs,
                velocity: *velocity,
                ..Default::default()
            })
            .collect();
    }
    (s, t)
}

impl Item {
    /// Whether it goes round.
    pub fn loops(&self) -> bool {
        matches!(self.make, Make::Loop(..))
    }

    /// Play it, and hand over the sound: two channels, at 48 kHz.
    pub fn render(&self) -> Vec<f32> {
        match &self.make {
            Make::Hit(kit, key, pad) => {
                let mut kit = kit.clone();
                // In the middle: where it goes is for whoever uses it to say.
                kit.set_value(&format!("pad{}.pan", pad + 1), 0.0);
                let (s, _) = holding(kit, &[(*key, 1.0)], 0.25);
                finish(play(&s, 4.0), 0.89)
            }
            Make::Real(file) => {
                let (x, ch) = crate::real::sound(file).unwrap_or_default();
                let x = if ch == 1 { x.iter().flat_map(|v| [*v, *v]).collect() } else { x };
                finish(x, 0.89)
            }
            Make::Held(sound, keys, secs, room) => {
                let v = if keys.len() > 1 { 0.7 } else { 0.9 };
                let keys: Vec<(u8, f32)> = keys.iter().map(|k| (*k, v)).collect();
                let (mut s, t) = holding(Instrument::prism(Some(sound)), &keys, *secs);
                if *room > 0.0 {
                    let long = if *room > 0.5 { 6.0 } else { 1.8 };
                    effect(&mut s, t, "reverb", &[("Mix", *room), ("Decay", long)]);
                }
                finish(play(&s, if *room > 0.5 { 6.0 } else { 3.0 }), 0.7)
            }
            Make::Reversed(kit, key) => {
                let (mut s, t) = holding(kit.clone(), &[(*key, 1.0)], 0.25);
                effect(&mut s, t, "reverb", &[("Mix", 0.35), ("Decay", 2.5)]);
                let there = finish(play(&s, 3.0), 0.7);
                let mut back: Vec<f32> = there.chunks_exact(2).rev().flatten().copied().collect();
                // Its beginning was a strike; now it's the end, and stops without a click.
                fade(&mut back, 0.004);
                back
            }
            Make::Impact(kit) => {
                let (mut s, t) = holding(kit.clone(), &[(36, 1.0), (49, 1.0), (45, 0.7), (42, 0.8)], 0.5);
                effect(&mut s, t, "reverb", &[("Mix", 0.4), ("Decay", 5.0), ("Size", 0.9)]);
                finish(play(&s, 6.0), 0.89)
            }
            Make::Loop(style, piece) => {
                let st = &STYLES[*style];
                let (notes, long, inst) = st.piece(*piece);
                let mut s = Set { tempo: st.bpm, swing: st.swing, ..Set::default() };
                let t = s.add_track("Loop", inst);
                // Played three times, and the second kept: what rings past its end is at its start.
                if let Some(c) = s.add_clip(t, 0.0, long * 3.0).and_then(|c| s.clip_mut(c)) {
                    let at = |k: f64| notes.iter().map(move |n| Note { start: n.start + k * long, ..n.clone() });
                    c.notes = at(0.0).chain(at(1.0)).chain(at(2.0)).collect();
                }
                match piece {
                    Piece::Drums(_) | Piece::Tops | Piece::Fill => {
                        effect(&mut s, t, "reverb", &[("Mix", 0.05), ("Decay", 0.6)]);
                    }
                    Piece::Bass(_) => {}
                    Piece::Chords(_) => effect(&mut s, t, "reverb", &[("Mix", 0.16), ("Decay", 1.8)]),
                    Piece::Tune(_) => {
                        effect(&mut s, t, "delay", &[("Mix", 0.2), ("In time", 0.5), ("Feedback", 0.3)]);
                        effect(&mut s, t, "reverb", &[("Mix", 0.18), ("Decay", 2.2)]);
                    }
                }
                if st.pump
                    && matches!(piece, Piece::Chords(_))
                    && let Some(track) = s.track_mut(t)
                {
                    track.lane_mut(&Target::Volume).points = (0..(long * 3.0) as usize)
                        .flat_map(|b| {
                            let b = b as f64;
                            [(b, -11.0), (b + 0.55, 0.0), (b + 0.97, 0.0)]
                        })
                        .map(|(beat, value)| Point { beat, value, bend: 0.0 })
                        .collect();
                }
                let all = play(&s, 0.5);
                let frames = (long * 60.0 / st.bpm * RATE as f64).round() as usize;
                let mut out: Vec<f32> = all.iter().copied().skip(2 * frames).take(2 * frames).collect();
                out.resize(2 * frames, 0.0);
                // A chorus or a drifting wave isn't where it was a round ago: its beginning comes
                // in over how the end went on, so there's no seam.
                let over = RATE as usize / 60;
                for (i, (f, on)) in
                    out.chunks_exact_mut(2).zip(all[4 * frames..].chunks_exact(2)).take(over).enumerate()
                {
                    let w = i as f32 / over as f32;
                    f[0] = f[0] * w + on[0] * (1.0 - w);
                    f[1] = f[1] * w + on[1] * (1.0 - w);
                }
                let drums = matches!(piece, Piece::Drums(_) | Piece::Tops | Piece::Fill);
                level(&mut out, if drums { -13.0 } else { -17.0 });
                out
            }
        }
    }
}

/// Bring a loop to a loudness, but never past what fits.
fn level(x: &mut [f32], lufs: f32) {
    let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    let now = crate::export::loudness(x, RATE);
    if peak < 1e-5 || !now.is_finite() {
        return;
    }
    let g = 10f32.powf((lufs - now) / 20.0).min(0.89 / peak);
    x.iter_mut().for_each(|v| *v *= g);
}

/// Without the silence round it, at this peak.
fn finish(mut x: Vec<f32>, peak: f32) -> Vec<f32> {
    let top = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    if top < 1e-5 {
        return x;
    }
    x.iter_mut().for_each(|v| *v *= peak / top);
    let loud = |f: &[f32], than: f32| f[0].abs() > than || f[1].abs() > than;
    let first = x.chunks_exact(2).position(|f| loud(f, 3e-4)).unwrap_or(0);
    let last = x.chunks_exact(2).rposition(|f| loud(f, 1e-3)).unwrap_or(0) + 1;
    let mut x = x[2 * first..2 * last].to_vec();
    let ends = (x.len() as f64 / 2.0 / RATE as f64 * 0.1).clamp(0.003, 0.4);
    fade(&mut x, ends);
    x
}

/// The last of it dies away over so many seconds.
fn fade(x: &mut [f32], secs: f64) {
    let frames = x.len() / 2;
    let n = ((secs * RATE as f64) as usize).clamp(1, frames.max(1));
    for (i, f) in x.chunks_exact_mut(2).enumerate().skip(frames - n.min(frames)) {
        let g = (frames - i) as f32 / n as f32;
        f[0] *= g;
        f[1] *= g;
    }
}

/// How many are still to be made in a folder.
pub fn wanting(dir: &Path) -> usize {
    items().iter().filter(|i| !dir.join(format!("{}.flac", i.name)).is_file()).count()
}

/// How a making of it is going.
#[derive(Default)]
pub struct Going {
    pub done: AtomicUsize,
    pub of: AtomicUsize,
    pub stop: AtomicBool,
}

const ABOUT: &str = "These sounds were made by Prismo, on this computer, all but the real drums and bells among\n\
them: those are from the Versilian Community Sample Library, which its makers gave to everybody.\n\n\
They're yours to use in anything, sold or not, changed or not. Nobody needs asking or thanking.\n\
(Prismo's makers give up any rights in them, as Versilian Studios did: https://creativecommons.org/publicdomain/zero/1.0/)\n\n\
Every loop with \"Am\" in its name is in A minor and C major, which share their notes, so any of\n\
them goes with any other. The number is its tempo: Prismo fits a loop to your song's as it's added.\n";

/// Make those that aren't there yet, on some of the computer's cores. How many were made.
pub fn make(dir: &Path, going: &Going) -> Result<usize, String> {
    let want: Vec<Item> = items().into_iter().filter(|i| !dir.join(format!("{}.flac", i.name)).is_file()).collect();
    going.of.store(want.len(), Ordering::Relaxed);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("About these sounds.txt"), ABOUT).map_err(|e| e.to_string())?;
    let next = AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(None);
    // One's left for the song that may be playing.
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).clamp(1, 8);
    std::thread::scope(|s| {
        for _ in 0..hands {
            s.spawn(|| {
                while !going.stop.load(Ordering::Relaxed) {
                    let Some(i) = want.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    if let Err(e) = write(dir, i) {
                        *failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                        going.stop.store(true, Ordering::Relaxed);
                        break;
                    }
                    going.done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    match failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
        Some(e) => Err(e),
        None => Ok(going.done.load(Ordering::Relaxed)),
    }
}

/// Write one, whole or not at all.
fn write(dir: &Path, i: &Item) -> Result<(), String> {
    use crate::export::{Format, Options, encode};
    let o = Options { format: Format::Flac16, rate: RATE, ..Options::default() };
    let bytes = encode(&i.render(), &o)?;
    let to = dir.join(format!("{}.flac", i.name));
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let part = to.with_extension("part");
    std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, &to)).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_makes_sense() {
        let all = items();
        let mut names: Vec<_> = all.iter().map(|i| i.name.to_lowercase()).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!((names.len(), n > 500), (n, true), "{n} of them, each with a name of its own");
        for i in &all {
            // Each can be found by its kind.
            let f = crate::shelf::Found::new(format!("/x/{NAME}/{}.flac", i.name).into());
            let kind = f.kind.map(|k| crate::shelf::KINDS[k as usize].0);
            let dir = i.name.split('/').rev().nth(1).unwrap();
            let want = if i.loops() { "Loops" } else { dir };
            assert_eq!(kind, Some(want), "{}", i.name);
        }
        for s in STYLES {
            assert!(s.kit.is_empty() || crate::sounds::KITS.iter().any(|k| k.0 == s.kit), "{}", s.kit);
            for d in s.drums {
                for w in d.split_whitespace().collect::<Vec<_>>().chunks(2) {
                    assert_eq!(w[1].len(), 32, "{} {}", s.name, w[0]);
                }
            }
            for sound in [s.bass.0, s.chords.0, s.tune.0] {
                let name = sound.rsplit(" · ").next().unwrap();
                assert!(crate::sounds::SYNTH.iter().any(|x| x.1 == name), "{sound}");
            }
            for p in
                [Piece::Bass(0), Piece::Bass(1), Piece::Chords(0), Piece::Chords(1), Piece::Tune(0), Piece::Tune(1)]
            {
                let (notes, long, _) = s.piece(p);
                assert!(!notes.is_empty());
                for n in notes {
                    assert!(SCALE.contains(&(n.key as i32 % 12)), "{}: {} is out of key", s.name, n.key);
                    assert!(n.start + n.length <= long, "{}: past its end", s.name);
                }
            }
        }
        assert_eq!((voiced(A, false), voiced(C, true)), (vec![57, 60, 64], vec![55, 59, 60, 64]));
    }

    #[test]
    fn a_few_of_them_are_made() {
        let all = items();
        for want in ["Kicks/Heavy kick", "House drum fill", "Trap bass loop 1", "Effects/Plain impact"] {
            let i = all.iter().find(|i| i.name.contains(want)).unwrap();
            check(i).unwrap();
        }
    }

    /// What can be told without ears: it sounds, it fits, it doesn't click, and it's its length.
    fn check(i: &Item) -> Result<String, String> {
        let x = i.render();
        let secs = x.len() as f64 / 2.0 / RATE as f64;
        let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
        let bad = |why: &str| Err(format!("{}: {why} (peak {peak:.2}, rms {rms:.4}, {secs:.2} s)", i.name));
        if x.iter().any(|v| !v.is_finite()) {
            return bad("broken");
        }
        if !(0.05..=0.9).contains(&peak) || rms < 0.004 {
            return bad("too quiet or too loud");
        }
        if !(0.02..=26.0).contains(&secs) {
            return bad("its length");
        }
        let dc = x.iter().sum::<f32>() / x.len() as f32;
        if dc.abs() > 0.01 {
            return bad("off centre");
        }
        let end = x[x.len() - 2].abs().max(x[x.len() - 1].abs());
        if !i.loops() && end > 0.01 {
            return bad("stops short");
        }
        if let Make::Loop(s, _) = i.make {
            // Round the end is no more of a jump than there is anywhere else in it.
            let jump = (x[0] - x[x.len() - 2]).abs();
            let most =
                x.chunks_exact(2).zip(x.chunks_exact(2).skip(1)).fold(0f32, |m, (a, b)| m.max((a[0] - b[0]).abs()));
            if jump > most.max(0.02) {
                return bad(&format!("clicks as it goes round: {jump:.3}, {most:.3}"));
            }
            let beats = secs * STYLES[s].bpm / 60.0;
            if (beats - beats.round()).abs() > 1e-3 {
                return bad("not whole beats");
            }
            // And its tempo's known when it's added to a song.
            let name = i.name.rsplit('/').next().unwrap_or("");
            let found = crate::tempo::of_loop(name, &x, RATE as f64);
            if !found.is_some_and(|(bpm, n)| (bpm - STYLES[s].bpm).abs() < 0.05 && n == beats.round()) {
                return bad(&format!("its tempo's taken for {found:?}"));
            }
        }
        Ok(format!("{secs:6.2} s  peak {peak:.2}  rms {rms:.3}  {}", i.name))
    }

    /// All of them: cargo test --release --lib every_sound -- --ignored --nocapture.
    #[test]
    #[ignore]
    fn every_sound_is_all_right() {
        let mut bad = vec![];
        for i in items() {
            match check(&i) {
                Ok(s) => println!("{s}"),
                Err(e) => bad.push(e),
            }
        }
        assert!(bad.is_empty(), "{} of them:\n{}", bad.len(), bad.join("\n"));
    }
}
