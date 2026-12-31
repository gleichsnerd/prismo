// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Prismo, the DAW. A set of tracks (instrument, audio, group and return tracks, and the
//! master), each with clips on a timeline, a chain of devices and a mixer strip; the engines
//! are the monorepo's C engines, built in; the UI is iced.

pub mod alike;
pub mod als;
pub mod ask;
pub mod au_host;
pub mod audio;
pub mod balance;
pub mod bluetooth;
pub mod bodies;
pub mod bring;
pub mod changes;
pub mod chords;
pub mod clap_host;
pub mod cores;
pub mod dawproject;
pub mod devices;
pub mod drums;
pub mod edit;
pub mod effects;
pub mod export;
pub mod ffi;
pub mod film;
pub mod fm;
pub mod fonts;
pub mod gear;
pub mod groove;
pub mod headless;
pub mod hear;
pub mod instrument;
pub mod library;
pub mod link;
pub mod load;
pub mod lost;
#[cfg(target_os = "macos")]
mod mac_window;
pub mod mcp;
pub mod mend;
pub mod midi;
pub mod mine;
pub mod model;
pub mod models;
pub mod network;
pub mod notefx;
pub mod opened;
pub mod params;
pub mod parts;
pub mod patterns;
pub mod plan;
pub mod pool;
pub mod presets;
pub mod preview;
pub mod reader;
pub mod real;
pub mod report;
pub mod rooms;
pub mod sandbox;
pub mod script;
pub mod selfplay;
pub mod shelf;
pub mod sounds;
pub mod stretch;
pub mod studio;
pub mod surface;
pub mod tape;
pub mod tempo;
#[cfg(test)]
#[path = "../tests/plugins/mod.rs"]
mod test_plugins;
pub mod time;
pub mod together;
pub mod tuning;
pub mod ui;
pub mod volts;
pub mod vst3_host;
pub mod waveform;
pub mod wire;
