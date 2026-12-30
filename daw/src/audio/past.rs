// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Where the song was a moment ago. Sound that's been held back, so that every track is heard
//! together, is moved by what was drawn where it was played, and not by what's drawn further on.

use std::collections::VecDeque;

/// Blocks remembered: as far back as anything's held, and in blocks cut short.
const BLOCKS: usize = 4096;

/// Where the song was.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Was {
    pub(super) beat: f64,
    /// From the song's beats to beats played.
    pub(super) lead: f64,
    /// Which time round the loop it was.
    pub(super) pass: u32,
}

#[derive(Clone, Copy)]
struct Played {
    /// Frames since the player was made.
    clock: u64,
    then: Was,
    /// None while it's stopped.
    per_frame: f64,
}

pub(super) struct Past(VecDeque<Played>);

impl Past {
    pub(super) fn new() -> Past {
        Past(VecDeque::with_capacity(BLOCKS))
    }

    /// A block begins.
    pub(super) fn block(&mut self, clock: u64, then: Was, per_frame: f64) {
        if self.0.len() == BLOCKS {
            self.0.pop_front();
        }
        self.0.push_back(Played { clock, then, per_frame });
    }

    /// Where it was at this frame (before anything's remembered, where it began).
    pub(super) fn at(&self, clock: u64) -> Option<Was> {
        let i = self.0.partition_point(|p| p.clock <= clock);
        let p = self.0.get(i.saturating_sub(1))?;
        let on = clock.saturating_sub(p.clock) as f64 * p.per_frame;
        Some(Was { beat: p.then.beat + on, ..p.then })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_back_over_a_loop() {
        let mut p = Past::new();
        assert_eq!(p.at(10), None);
        p.block(100, Was { beat: 3.0, lead: 0.0, pass: 0 }, 0.01);
        p.block(200, Was { beat: 0.0, lead: 4.0, pass: 1 }, 0.01);
        assert_eq!(p.at(50), Some(Was { beat: 3.0, lead: 0.0, pass: 0 }));
        let then = p.at(150).unwrap();
        assert!((then.beat - 3.5).abs() < 1e-9 && then.pass == 0);
        let then = p.at(250).unwrap();
        assert!((then.beat - 0.5).abs() < 1e-9 && then.pass == 1);
    }
}
