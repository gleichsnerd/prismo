// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Edits on a set, as plain functions: what the arrangement and the piano roll do to clips and
//! notes, kept apart from the window so they can be tested on their own.

mod clips;
mod key;
mod lines;
mod notes;
mod recordings;
mod song;
#[cfg(test)]
mod tests;
mod tracks;

pub use clips::*;
pub use key::*;
pub use lines::*;
pub use notes::*;
pub use recordings::*;
pub use song::*;
pub use tracks::*;
