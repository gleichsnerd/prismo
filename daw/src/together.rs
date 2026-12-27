// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing in time with others: with every program and box on the network that has Ableton Link,
//! or after the beat a drum machine or a sequencer sends by MIDI.

use std::collections::VecDeque;
use std::ffi::{CString, c_char, c_void};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn prismo_link_new(bpm: f64, name: *const c_char) -> *mut c_void;
    fn prismo_link_free(l: *mut c_void);
    fn prismo_link_on(l: *mut c_void, on: bool);
    fn prismo_link_others(l: *mut c_void) -> u64;
    fn prismo_link_now(l: *mut c_void) -> i64;
    fn prismo_link_tempo(l: *mut c_void) -> f64;
    fn prismo_link_set_tempo(l: *mut c_void, bpm: f64);
    fn prismo_link_at(l: *mut c_void, t: i64, quantum: f64, bpm: *mut f64, phase: *mut f64);
    fn prismo_link_be(l: *mut c_void, beat: f64, t: i64, quantum: f64);
}

/// Ableton Link, joined for as long as this is kept.
pub struct Link(pub(crate) *mut c_void);

// Its functions for the window's thread and for the audio thread may be called at once.
unsafe impl Send for Link {}
unsafe impl Sync for Link {}

impl Link {
    pub fn join(bpm: f64) -> Option<Link> {
        // What others see it as, beside what it shares.
        let name = CString::new(whose()).unwrap_or_default();
        let l = unsafe { prismo_link_new(bpm, name.as_ptr()) };
        if l.is_null() {
            return None;
        }
        unsafe { prismo_link_on(l, true) };
        Some(Link(l))
    }
    /// How many others there are.
    pub fn others(&self) -> usize {
        unsafe { prismo_link_others(self.0) as usize }
    }
    pub fn tempo(&self) -> f64 {
        unsafe { prismo_link_tempo(self.0) }
    }
    pub fn set_tempo(&self, bpm: f64) {
        unsafe { prismo_link_set_tempo(self.0, bpm) }
    }
    /// A moment by its own clock.
    pub(crate) fn when(&self, t: Instant) -> i64 {
        let now = Instant::now();
        let ahead =
            t.saturating_duration_since(now).as_micros() as i64 - now.saturating_duration_since(t).as_micros() as i64;
        unsafe { prismo_link_now(self.0) + ahead }
    }
    /// How fast it's going, and how far into a bar of `quantum` beats, at a moment. (Audio
    /// thread.)
    pub fn at(&self, t: Instant, quantum: f64) -> (f64, f64) {
        let (mut bpm, mut phase) = (0.0, 0.0);
        unsafe { prismo_link_at(self.0, self.when(t), quantum, &mut bpm, &mut phase) };
        (bpm, phase)
    }
    /// Have the bar start where it does here: for when nobody else is playing. (Audio thread.)
    pub fn be(&self, beat: f64, t: Instant, quantum: f64) {
        unsafe { prismo_link_be(self.0, beat, self.when(t), quantum) }
    }
}

/// Tests on the network take turns: there's only the one.
#[cfg(test)]
pub static ALONE: Mutex<()> = Mutex::new(());

/// "Prismo on kitchen": for several on one network.
fn whose() -> String {
    let named = |v: &str| std::env::var(v).ok().filter(|s| !s.trim().is_empty());
    #[cfg(unix)]
    let here = {
        let mut b = [0u8; 256];
        let ok = unsafe { libc::gethostname(b.as_mut_ptr() as *mut _, b.len() - 1) } == 0;
        let long = String::from_utf8_lossy(&b[..b.iter().position(|x| *x == 0).unwrap_or(0)]).into_owned();
        ok.then(|| long.split('.').next().unwrap_or_default().to_string()).filter(|s| !s.is_empty())
    };
    #[cfg(not(unix))]
    let here = named("COMPUTERNAME");
    match here.or_else(|| named("HOSTNAME")) {
        Some(n) => format!("Prismo on {n}"),
        None => "Prismo".into(),
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            prismo_link_on(self.0, false);
            prismo_link_free(self.0);
        }
    }
}

/// The beat something sends by MIDI: twenty-four ticks to each, none quite when it should be.
#[derive(Default)]
pub struct Clock {
    /// The last few ticks.
    ticks: VecDeque<Instant>,
    /// Ticks since the song's start.
    count: i64,
    /// It's playing (it goes on ticking when it isn't).
    going: bool,
    /// Times it's started or gone on, and stopped.
    starts: u64,
}

const LAST: usize = 24;

impl Clock {
    /// A message from it, and when it came.
    pub fn hear(&mut self, m: &[u8], t: Instant) {
        match m {
            [0xf8, ..] => {
                // One after a silence says nothing of how fast it's going.
                if self.ticks.back().is_some_and(|l| t.saturating_duration_since(*l) > Duration::from_millis(500)) {
                    self.ticks.clear();
                }
                if self.ticks.len() == LAST {
                    self.ticks.pop_front();
                }
                self.ticks.push_back(t);
                if self.going {
                    self.count += 1;
                }
            }
            // The tick after a start is the start.
            [0xfa, ..] => (self.count, self.going, self.starts) = (-1, true, self.starts + 1),
            [0xfb, ..] => (self.going, self.starts) = (true, self.starts + 1),
            [0xfc, ..] => self.going = false,
            [0xf2, low, high, ..] => self.count = ((*high as i64) << 7 | *low as i64) * 6 - 1,
            _ => {}
        }
    }
    pub fn going(&self) -> bool {
        self.going && self.fresh()
    }
    pub fn starts(&self) -> u64 {
        self.starts
    }
    /// It's still sending.
    pub fn fresh(&self) -> bool {
        self.ticks.back().is_some_and(|t| t.elapsed() < Duration::from_millis(500))
    }
    /// How fast it's going, and the song's beat at a moment. None till it's been heard enough.
    pub fn at(&self, t: Instant) -> Option<(f64, f64)> {
        let n = self.ticks.len();
        if n < 6 {
            return None;
        }
        let first = self.ticks[0];
        let since = |t: Instant| t.saturating_duration_since(first).as_secs_f64();
        // The straight line nearest all of them.
        let mid = (n - 1) as f64 / 2.0;
        let mean = self.ticks.iter().map(|t| since(*t)).sum::<f64>() / n as f64;
        let (mut up, mut along) = (0.0, 0.0);
        for (i, t) in self.ticks.iter().enumerate() {
            let x = i as f64 - mid;
            up += x * (since(*t) - mean);
            along += x * x;
        }
        let each = up / along;
        if !(0.004..0.15).contains(&each) {
            return None;
        }
        let last = mean + each * mid;
        let ticks = self.count as f64 + (since(t) - last) / each;
        Some((60.0 / (each * 24.0), ticks / 24.0))
    }
}

/// The port whose beat is followed, for whatever hears it.
static HEARD: Mutex<Option<(String, Arc<Mutex<Clock>>)>> = Mutex::new(None);

/// Listen for this port's beat (None: for nobody's).
pub fn listen(port: Option<&str>) -> Arc<Mutex<Clock>> {
    let c = Arc::new(Mutex::new(Clock::default()));
    *HEARD.lock().unwrap() = port.map(|p| (p.to_string(), c.clone()));
    c
}
pub fn listening_to(port: &str) -> bool {
    HEARD.lock().unwrap().as_ref().is_some_and(|h| h.0 == port)
}
/// A message about the beat, from a port.
pub fn hear(port: &str, m: &[u8]) {
    let now = Instant::now();
    if let Some((p, c)) = &*HEARD.lock().unwrap()
        && p == port
    {
        c.lock().unwrap().hear(m, now);
    }
}

/// Whoever's followed.
#[derive(Clone)]
pub enum Lead {
    Link(Arc<Link>),
    Clock(Arc<Mutex<Clock>>),
}

/// What the player and the window tell each other of it.
#[derive(Default)]
pub struct Told {
    /// How fast they're going (f64 bits), as last heard.
    pub bpm: AtomicU64,
}

/// Following somebody, for the player.
pub struct Follow {
    pub lead: Lead,
    pub(crate) wall: crate::gear::Wall,
    pub told: Arc<Told>,
    /// For their bar to come round to where the song is.
    pub waiting: bool,
}

/// How the next frames are to be played.
pub struct Pace {
    /// How much faster than the song's own tempo.
    pub ratio: f64,
    /// Frames to wait before going on.
    pub wait: usize,
    /// Go to this beat first.
    pub jump: Option<f64>,
}

/// Where the song is.
pub struct Here {
    pub beat: f64,
    /// Where its bar starts, and how many beats long that is.
    pub bar: (f64, f64),
    pub bpm: f64,
    /// The loop, if it's going round one.
    pub round: Option<(f64, f64)>,
}

impl Follow {
    pub fn new(lead: Lead, told: Arc<Told>) -> Follow {
        Follow { lead, wall: Default::default(), told, waiting: true }
    }
    /// How fast to play for these frames, which are heard at `t`.
    pub fn pace(&mut self, playing: bool, here: Here, t: Instant, rate: f64) -> Pace {
        let Here { beat: b0, bar, bpm, round } = here;
        let mut p = Pace { ratio: 1.0, wait: 0, jump: None };
        // A little faster or slower till they're together: too little to hear.
        let nudge = |off: f64| 1.0 + (off * 0.25).clamp(-0.01, 0.01);
        match &self.lead {
            Lead::Link(l) => {
                let quantum = bar.1.max(1.0);
                let (theirs, phase) = l.at(t, quantum);
                if theirs <= 0.0 {
                    return p;
                }
                self.told.bpm.store(theirs.to_bits(), Relaxed);
                let here = (b0 - bar.0).rem_euclid(quantum);
                if !playing {
                    self.waiting = true;
                    return p;
                }
                if self.waiting {
                    if l.others() == 0 {
                        l.be(here, t, quantum);
                    } else {
                        let left = (here - phase).rem_euclid(quantum) * 60.0 / theirs * rate;
                        // Just past it's as good as there.
                        let bar = quantum * 60.0 / theirs * rate;
                        if left >= 1.0 && left < bar - 0.004 * rate {
                            p.wait = left as usize;
                            return p;
                        }
                    }
                    self.waiting = false;
                }
                let off = (phase - here + quantum / 2.0).rem_euclid(quantum) - quantum / 2.0;
                p.ratio = theirs / bpm * nudge(off);
            }
            Lead::Clock(c) => {
                // If it's being told something this instant, on as before.
                let Ok(c) = c.try_lock() else { return p };
                let Some((theirs, beat)) = c.at(t) else { return p };
                self.told.bpm.store(theirs.to_bits(), Relaxed);
                if !playing || !c.going() {
                    return p;
                }
                let mut beat = beat;
                if let Some((from, to)) = round
                    && beat >= to
                {
                    beat = from + (beat - from).rem_euclid(to - from);
                }
                let mut off = beat - b0;
                if let Some((from, to)) = round {
                    // Either side of where it goes round.
                    let long = to - from;
                    off = (off + long / 2.0).rem_euclid(long) - long / 2.0;
                }
                if off.abs() > 0.2 {
                    p.jump = Some(beat.max(0.0));
                    off = 0.0;
                }
                p.ratio = theirs / bpm * nudge(off);
            }
        }
        p.ratio = p.ratio.clamp(0.1, 10.0);
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsteady_beat_is_heard_steadily() {
        let mut c = Clock::default();
        let start = Instant::now();
        let each = 60.0 / 97.0 / 24.0;
        let when = |k: i64| start + Duration::from_secs_f64(1.0 + k as f64 * each);
        c.hear(&[0xf2, 16, 0], start);
        c.hear(&[0xfb], start);
        for k in 0..60 {
            // Up to three milliseconds late, as they come by USB.
            let late = Duration::from_micros(((k * 7919) % 3000) as u64);
            c.hear(&[0xf8], when(k) + late);
        }
        let (bpm, beat) = c.at(when(72)).unwrap();
        assert!((bpm - 97.0).abs() < 1.5, "{bpm}");
        // From bar two, three beats on.
        assert!((beat - 7.0).abs() < 0.04, "{beat}");
        c.hear(&[0xfc], when(60));
        assert!(!c.going());
        c.hear(&[0xfa], when(60));
        c.hear(&[0xf8], when(61));
        assert!(c.at(when(61)).unwrap().1.abs() < 0.04, "from the top");
        assert_eq!(c.starts(), 2);
    }

    #[test]
    fn two_find_each_other() {
        let _turn = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        // Over the network this computer has with itself, if it has one.
        let (Some(a), Some(b)) = (Link::join(120.0), Link::join(120.0)) else { return };
        let began = Instant::now();
        while a.others() == 0 && began.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(50));
        }
        if a.others() == 0 {
            eprintln!("no network to try it on");
            return;
        }
        a.set_tempo(93.0);
        std::thread::sleep(Duration::from_millis(600));
        assert!((b.tempo() - 93.0).abs() < 0.01, "{}", b.tempo());
        let t = Instant::now();
        let (x, y) = (a.at(t, 4.0), b.at(t, 4.0));
        let off = (x.1 - y.1 + 2.0).rem_euclid(4.0) - 2.0;
        assert!(off.abs() < 0.02, "{} {}", x.1, y.1);
    }
}
