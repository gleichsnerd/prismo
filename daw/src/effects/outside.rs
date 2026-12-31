// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sound sent out to a box on the desk, and brought back in time.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use rtrb::{Consumer, Producer, RingBuffer};

use super::{OUTS, Ring, db};

/// What's on its way out by other outputs than the song's: which pair, and the sound.
static GOING: Mutex<Vec<(usize, Consumer<f32>)>> = Mutex::new(Vec::new());

/// Tests that listen to the other outputs take turns: there's one of each.
#[cfg(test)]
pub static LISTENING: Mutex<()> = Mutex::new(());

/// A way out by a pair of other outputs. (On the window's thread.)
pub fn way_out(pair: usize) -> Producer<f32> {
    let (tx, rx) = RingBuffer::new(16384 * 2);
    let mut going = GOING.lock().unwrap_or_else(|e| e.into_inner());
    // Those nobody sends by any more.
    going.retain(|g| !g.1.is_abandoned());
    going.push((pair, rx));
    tx
}

/// Put what's going out by other outputs into a sound card's frames. (If the list's being
/// changed just now it waits for the next lump: this mustn't.)
pub fn go_out(data: &mut [f32], channels: usize) {
    let Ok(mut all) = GOING.try_lock() else { return };
    for (pair, from) in all.iter_mut() {
        let at = 2 + *pair * 2;
        if at + 1 >= channels {
            while from.pop().is_ok() {}
            continue;
        }
        for f in data.chunks_exact_mut(channels) {
            if from.slots() < 2 {
                break;
            }
            f[at] += from.pop().unwrap_or(0.0);
            f[at + 1] += from.pop().unwrap_or(0.0);
        }
    }
}

type Trips = HashMap<u64, Weak<crate::gear::Trip>>;

static TRIPS: Mutex<Option<Trips>> = Mutex::new(None);

/// The timing of a box's trip, by its device.
pub fn trip(device: u64) -> Option<Arc<crate::gear::Trip>> {
    TRIPS.lock().unwrap().as_ref()?.get(&device)?.upgrade()
}

pub struct Outside {
    rate: f32,
    to: Option<(usize, Producer<f32>)>,
    /// How late what comes back is, in frames: as it was told when it was made ready.
    pub late: usize,
    trip: Arc<crate::gear::Trip>,
    /// A trip being timed: frames since its click went.
    timing: Option<usize>,
    dry: Ring,
}

impl Outside {
    pub(super) fn new(rate: f32) -> Outside {
        Outside { rate, to: None, late: 0, trip: Arc::default(), timing: None, dry: Ring::new((rate * 0.25) as usize) }
    }
    /// Ready to go out by a pair (on the window's thread).
    pub fn is(&mut self, device: u64, p: &[f32]) {
        let mut all = TRIPS.lock().unwrap();
        let all = all.get_or_insert_with(HashMap::new);
        all.retain(|_, t| t.strong_count() > 0);
        all.insert(device, Arc::downgrade(&self.trip));
        let pair = p.first().map_or(0, |x| x.round() as usize).min(OUTS.len() - 1);
        self.late = (p.get(4).copied().unwrap_or(0.0) / 1000.0 * self.rate) as usize;
        self.to = Some((pair, way_out(pair)));
    }
    /// The pair of inputs, or the one, it comes back by.
    pub fn from(p: &[f32]) -> crate::model::From {
        use crate::model::From;
        match p[1].round().max(0.0) as u16 {
            n @ 0..=3 => From::Pair(n * 2),
            n => From::One(n - 4),
        }
    }
    pub fn process(&mut self, io: &mut [f32], p: &[f32], back: impl Iterator<Item = (f32, f32)>) {
        if self.trip.wanted() {
            self.timing = Some(0);
        }
        let (send, ret) = (db(p[2]), db(p[3]));
        let mut back = back;
        for f in io.chunks_exact_mut(2) {
            let (mut l, mut r) = (f[0] * send, f[1] * send);
            // While it's timed nothing goes but the click.
            if let Some(n) = self.timing {
                let click = if n < 48 { 0.7 } else { 0.0 };
                (l, r) = (click, click);
            }
            if let Some((_, to)) = &mut self.to
                && to.slots() >= 2
            {
                let _ = to.push(l);
                let _ = to.push(r);
            }
            let (l, r) = back.next().unwrap_or((0.0, 0.0));
            if let Some(n) = &mut self.timing {
                if l.abs().max(r.abs()) > 0.05 {
                    self.trip.tell(Some(*n as u32));
                    self.timing = None;
                } else if *n as f32 > self.rate {
                    self.trip.tell(None);
                    self.timing = None;
                } else {
                    *n += 1;
                }
                f.fill(0.0);
                continue;
            }
            // The sound itself waits, to be beside what's come back.
            self.dry.push(f[0], f[1]);
            let dry = if self.late == 0 { [f[0], f[1]] } else { self.dry.back(self.late as f32) };
            for (c, w) in [l * ret, r * ret].into_iter().enumerate() {
                f[c] = dry[c] + (w - dry[c]) * p[5];
            }
        }
    }
}
