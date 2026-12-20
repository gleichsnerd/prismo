// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Prismo, the DAW: its first piece, the Timeline. A set of tracks, each playing Prism, Prismo
//! Kit or Prismo Sampler from MIDI clips laid out on a timeline, through a strip of volume,
//! pan, mute and solo. The UI is iced; the engines are the monorepo's C engines, built in.

pub mod audio;
pub mod ffi;
pub mod instrument;
pub mod model;
pub mod ui;
