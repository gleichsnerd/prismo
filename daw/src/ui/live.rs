// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What goes on in the code while it's there to see: its mistakes are looked for once there's a pause in the writing,
//! its notes light up as they're played, and a number that's turned is heard as it goes.

use std::ops::Range;
use std::time::Duration;

use wish::Place;

use super::marks::{Mark, Why};
use super::update::scripts::replaced;
use super::*;
use crate::model::Track;
use crate::script::{self, Lit, LookedOver, Sound, Stretch, Whose, Written};

/// How long nothing's written for before it's looked over.
const PAUSE: Duration = Duration::from_millis(450);

/// What's known of the two pages of code: the song's script, and the open clip's.
#[derive(Default)]
pub struct Live {
    pages: [Page; 2],
    /// What the script's loops are playing, and are about to.
    lit: Vec<Lights>,
    /// The clip's notes, and where in its code they're from.
    clip: Vec<(Note, Place)>,
    /// The script whose loops are playing, or nothing.
    ran: String,
    /// What the loops play, or will when it gets there: the song's own, and an agent's.
    sounds: [Vec<Sound>; 2],
    /// The track whose loops are open to look at, and the clip they're shown as.
    looking: Option<(u64, u64)>,
    turning: Option<Turning>,
    /// How much there was to undo before a number was turned in the script. All that comes of it is one step.
    since: Option<(usize, std::time::Instant)>,
}

struct Lights {
    lit: Lit,
    /// It's for the next time round the song's loop, which it's asked for a little before.
    waits: bool,
}

#[derive(Default)]
struct Page {
    /// How many times it's been changed: what was asked for before the last of them isn't wanted.
    changes: u64,
    looking: bool,
    /// It was changed while it was being looked over.
    again: bool,
    wrong: Vec<(Trouble, Place)>,
}

/// A number that's being turned, or has just been let go of.
#[derive(Clone, Copy)]
struct Turning {
    clip: bool,
    /// What was there before is what's playing, so this is to be heard too.
    live: bool,
    let_go: bool,
}

/// What's done to a number in the code.
#[derive(Clone, Debug)]
pub enum Turn {
    /// What's there in this line is this now.
    To(bool, usize, Range<usize>, String),
    Done(bool),
    /// The one by the caret, up or down by a step.
    Nudge(bool, i32),
}

/// What came of looking some code over.
#[derive(Clone, Debug)]
pub struct Looked {
    source: Arc<str>,
    /// The clip whose code it is, if it's one's.
    clip: Option<u64>,
    found: LookedOver,
    written: Written,
}

/// Where something in a script is now that it may have been changed since: the lines before what's changed are where
/// they were, and those after it have moved together. Nothing, if it's in what was changed.
pub fn place_now(p: &Place, code: &str) -> Option<(usize, Range<usize>)> {
    if *p.source == *code {
        return Some((p.line, p.at.clone()));
    }
    let (was, is): (Vec<&str>, Vec<&str>) = (p.source.split('\n').collect(), code.split('\n').collect());
    let above = was.iter().zip(&is).take_while(|(a, b)| a == b).count();
    if p.line < above {
        return Some((p.line, p.at.clone()));
    }
    let below = was.iter().rev().zip(is.iter().rev()).take_while(|(a, b)| a == b).count();
    (p.line >= was.len() - below).then(|| (p.line + is.len() - was.len(), p.at.clone()))
}

impl App {
    fn code(&self, clip: bool) -> &marks::Code {
        if clip { &self.clip_code } else { &self.editor }
    }

    // ---- mistakes

    /// The code's been written in: it's looked over when there's a pause.
    pub(super) fn code_changed(&mut self, clip: bool) -> Task<Message> {
        // That was said of the code as it was.
        if clip {
            self.clip_trouble = None
        } else {
            self.script_trouble = None
        }
        let page = &mut self.live.pages[clip as usize];
        page.changes += 1;
        let changes = page.changes;
        Task::perform(async { tokio::time::sleep(PAUSE).await }, move |_| Message::LookOver(clip, changes))
    }

    /// Other code's been put there, and what was known isn't about it.
    pub(super) fn code_replaced(&mut self, clip: bool) {
        let page = &mut self.live.pages[clip as usize];
        page.changes += 1;
        page.wrong.clear();
        self.live.turning = None;
        if clip {
            self.live.clip.clear();
        }
    }

    pub(super) fn look_over(&mut self, clip: bool, changes: u64) -> Task<Message> {
        if self.live.pages[clip as usize].changes == changes { self.look_now(clip) } else { Task::none() }
    }

    /// Look some code over, away from the window's thread: it may take a while, or never end by itself.
    pub(super) fn look_now(&mut self, clip: bool) -> Task<Message> {
        if clip && self.open_clip().is_none() {
            return Task::none();
        }
        let page = &mut self.live.pages[clip as usize];
        if std::mem::replace(&mut page.looking, true) {
            page.again = true;
            return Task::none();
        }
        let look = self.looking(clip);
        Task::perform(async { tokio::task::spawn_blocking(look).await.ok().map(Box::new) }, move |l| {
            Message::LookedOver(clip, l)
        })
    }

    pub(super) fn looking(&self, clip: bool) -> impl FnOnce() -> Looked + std::marker::Send + 'static {
        let source: Arc<str> = self.code(clip).text().into();
        let (set, loops, round) = (self.set.real(), self.loops.clone(), self.clip_round);
        let open = self.open_clip().filter(|_| clip).map(|(t, c)| (t.id, c.id, c.extent()));
        move || {
            let Some((track, id, length)) = open else {
                let found = script::look_over(&set, &source, &loops);
                return Looked { source, clip: None, found, written: Written::default() };
            };
            let how = script::write_clip(&set, track, &source, length, round);
            let (written, amiss) = match how {
                Ok(w) => (w.clone(), w.amiss),
                Err(t) => (Written::default(), vec![t]),
            };
            let again = !written.notes.is_empty() || amiss.is_empty();
            Looked { source, clip: Some(id), found: LookedOver { amiss, again, sounds: vec![] }, written }
        }
    }

    pub(super) fn looked_over(&mut self, clip: bool, looked: Option<Box<Looked>>) -> Task<Message> {
        let page = &mut self.live.pages[clip as usize];
        page.looking = false;
        let again = std::mem::take(&mut page.again);
        let now = self.code(clip).text();
        let ahead = looked.as_ref().filter(|_| !clip).map(|l| (l.source.clone(), l.found.sounds.clone()));
        if let Some(l) = looked
            && *l.source == *now
            && l.clip == self.open.filter(|_| clip)
        {
            self.found_out(clip, *l);
        }
        // What's playing may be what was there before the last few letters.
        if let Some((source, sounds)) = ahead
            && *source == *self.live.ran
        {
            self.live.sounds[Whose::Own as usize] = sounds;
        }
        // (What's turned is heard as it goes, so what's seen along the way was worth having.)
        if again { self.look_now(clip) } else { Task::none() }
    }

    fn found_out(&mut self, clip: bool, l: Looked) {
        let place = |t: &Trouble| {
            let (line, at) = t.place(&l.source)?;
            Some(Place { source: l.source.clone(), line, at })
        };
        let wrong = l.found.amiss.iter().filter_map(|t| Some((t.clone(), place(t)?))).collect();
        self.live.pages[clip as usize].wrong = wrong;
        if let Some(t) = self.live.turning.filter(|t| t.clip == clip) {
            self.hear_turned(t, &l);
        }
        if clip {
            let places = l.written.places.into_iter();
            self.live.clip = l.written.notes.into_iter().zip(places).filter_map(|(n, p)| Some((n, p?))).collect();
        }
    }

    /// Look it over here and now, for where there's no window to wait in.
    pub fn look_over_here(&mut self, clip: bool) {
        let looked = self.looking(clip)();
        let _ = self.looked_over(clip, Some(Box::new(looked)));
    }

    /// What's wrong with the code, and where it is now.
    pub(super) fn wrong(&self, clip: bool) -> Vec<(&Trouble, usize, Range<usize>)> {
        let wrong = &self.live.pages[clip as usize].wrong;
        if wrong.is_empty() {
            return vec![];
        }
        let code = self.code(clip);
        let text = code.text();
        // What's being chosen from the list isn't wrong yet, nor is what comes after it for its not being finished.
        let choosing = self.suggest.as_ref().filter(|s| s.clip == clip).map(|s| {
            let blank = text.split('\n').skip(s.line + 1).take_while(|l| l.trim().is_empty()).count();
            s.line..=s.line + 1 + blank
        });
        let all = wrong.iter().filter_map(|(t, p)| place_now(p, &text).map(|(line, at)| (t, line, at)));
        all.filter(|x| !choosing.as_ref().is_some_and(|c| c.contains(&x.1))).collect()
    }

    // ---- what's playing

    pub fn script_lights(&mut self, lit: Vec<Lit>) {
        let now = self.playhead;
        self.live.lit.extend(lit.into_iter().map(|lit| Lights { waits: now - lit.from > 0.5, lit }));
    }

    /// See what the loops that an agent's just run will play, there and then: it's waiting for its answer anyway.
    pub(super) fn look_ahead(&mut self, whose: Whose, source: &str) {
        let loops = self.loops_of(whose).clone();
        self.loops_are(whose, &loops);
        if loops.is_empty() {
            return;
        }
        let new = script::look_over(&self.set, source, &loops).sounds;
        let all = &mut self.live.sounds[whose as usize];
        // It may have written only some of them, and the rest go on.
        all.retain(|s| !new.iter().any(|n| n.track == s.track));
        all.extend(new);
    }

    /// What the loops really play, in place of what it was thought they would: it's up to chance, in some.
    pub(super) fn loops_sound(&mut self, whose: Whose, stretches: Vec<Stretch>) {
        let all = &mut self.live.sounds[whose as usize];
        for s in stretches {
            all.retain(|x| !(s.from..s.to).contains(&x.note.start));
            all.extend(s.sounds);
        }
    }

    /// Which loops there are now. With none, nothing's to come.
    pub(super) fn loops_are(&mut self, whose: Whose, loops: &[String]) {
        if loops.is_empty() {
            self.live.sounds[whose as usize].clear();
        }
    }

    pub(super) fn loops_sounds(&self) -> impl Iterator<Item = &Sound> {
        self.live.sounds.iter().flatten()
    }

    /// Whether what a track plays is up to a script's loops. (It may have clips of its own as well.)
    pub(super) fn is_wishs(&self, t: &Track) -> bool {
        let there = || self.loops_sounds().any(|s| s.track == t.name);
        t.kind == Kind::Instrument
            && !t.by_hand
            && there()
            && script::player(&self.set, &t.name).is_some_and(|p| p.id == t.id)
    }

    // ---- a loop that's open, to look at and to change

    /// Open what the loops play on a track, as a clip that follows them till it's changed.
    pub(super) fn open_loops(&mut self, track: u64) -> Task<Message> {
        if !self.set.track(track).is_some_and(|t| self.is_wishs(t)) {
            return Task::none();
        }
        if self.live.looking.is_none_or(|l| l.0 != track || self.open != Some(l.1)) {
            self.stop_looking();
            let sounds: Vec<Sound> = self.loops_sounds().cloned().collect();
            let Some(id) = script::clip_of(&mut self.set, track, &sounds) else { return Task::none() };
            if let Some(c) = self.set.clip_mut(id) {
                c.live = true;
            }
            self.live.looking = Some((track, id));
        }
        self.live.looking.map_or(Task::none(), |(_, id)| self.update(Message::OpenClip(id)))
    }

    /// The clip that's only a look at what the loops play, as it is now.
    pub(super) fn live_clip(&self) -> Option<Clip> {
        self.set.clip(self.live.looking?.1).map(|(_, c)| c).filter(|c| c.live).cloned()
    }

    /// Something's been done to the song. If it was to that clip, it's a real one from now on, and the script leaves
    /// its track alone.
    pub(super) fn mind_what_changed(&mut self, was: Option<Clip>) {
        let Some(was) = was else { return };
        let Some((track, id)) = self.live.looking else { return };
        // (A copy of it is real as well, and nobody's business but theirs who made it.)
        for c in self.set.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.id != id) {
            c.live = false;
        }
        let now = self.set.clip(id).map(|(_, c)| c);
        if now == Some(&was) {
            return;
        }
        let gone = now.is_none();
        script::taken(&mut self.set, &[id]);
        let Some(t) = self.set.track_mut(track) else { return };
        if gone {
            t.by_hand = true;
        }
        self.status = format!("{} is yours now, and the script leaves it alone", t.name);
    }

    /// Give a track back to the script: what was changed of its part goes.
    pub(super) fn give_back(&mut self, track: u64) {
        self.edit(|s| {
            if let Some(t) = s.track_mut(track) {
                t.by_hand = false;
                t.clips.retain(|c| !c.from_wish);
            }
        });
        self.after_history();
        let Some(t) = self.set.track(track) else { return };
        self.status = if self.is_wishs(t) {
            format!("{} plays what the script says again", t.name)
        } else {
            format!("{} is the script's again. Run plays it", t.name)
        };
    }

    /// As the loops change, so does what's seen of them, unless something's being done to it.
    pub(super) fn follow_loop(&mut self) {
        let Some((track, id)) = self.live.looking else { return };
        if self.open != Some(id) {
            return self.stop_looking();
        }
        let Some(was) = self.live_clip() else { return };
        if !self.set.track(track).is_some_and(|t| self.is_wishs(t)) {
            self.open = None;
            self.notes.clear();
            return self.stop_looking();
        }
        if self.gesture.is_some() || !self.notes.is_empty() {
            return;
        }
        let name = self.set.track(track).map(|t| t.name.clone()).unwrap_or_default();
        let sounds = || self.loops_sounds().filter(|s| s.track == name).map(|s| &s.note);
        if sounds().count() == was.notes.len() && sounds().all(|n| was.notes.contains(n)) {
            return;
        }
        let notes = sounds().cloned().collect();
        if let Some(c) = self.set.clip_mut(id) {
            c.notes = notes;
        }
    }

    pub(super) fn stop_looking(&mut self) {
        let Some((track, id)) = self.live.looking.take() else { return };
        if let Some(t) = self.set.track_mut(track) {
            t.clips.retain(|c| !(c.id == id && c.live));
        }
        self.selected.retain(|c| self.set.clip(*c).is_some());
    }

    /// The song's as it was before something, or after: what was being looked at isn't in it, so it's put there again.
    pub(super) fn look_again(&mut self) {
        let Some((track, id)) = self.live.looking.filter(|l| self.open == Some(l.1)) else { return };
        if self.set.clip(id).is_some() || !self.set.track(track).is_some_and(|t| self.is_wishs(t)) {
            return;
        }
        let sounds: Vec<Sound> = self.loops_sounds().cloned().collect();
        let Some(new) = script::clip_of(&mut self.set, track, &sounds) else { return };
        if let Some(c) = self.set.clip_mut(new) {
            (c.id, c.live) = (id, true);
        }
    }

    /// The same for the arrangement: what there is on each track, and the bars it's in.
    pub(super) fn looped(&self) -> Vec<timeline::Looped<'_>> {
        let mut all: Vec<timeline::Looped> = vec![];
        for s in self.loops_sounds() {
            let Some(track) = script::player(&self.set, &s.track).filter(|t| !t.by_hand).map(|t| t.id) else {
                continue;
            };
            match all.iter_mut().find(|l| l.track == track) {
                Some(l) => l.notes.push(&s.note),
                None => all.push(timeline::Looped { track, from: 0.0, to: 0.0, notes: vec![&s.note] }),
            }
        }
        for l in &mut all {
            let starts = || l.notes.iter().map(|n| n.start);
            l.from = time::bar_of(&self.set, starts().fold(f64::MAX, f64::min) + 1e-6).1;
            let (_, bar, long) = time::bar_of(&self.set, starts().fold(0.0, f64::max) + 1e-6);
            l.to = bar + long;
        }
        all
    }

    /// Let go of what's been played.
    pub(super) fn lights_tick(&mut self) {
        let (now, playing) = (self.playhead, self.playing);
        self.live.lit.retain_mut(|l| {
            l.waits &= now - l.lit.from > 0.5;
            playing && (l.waits || now < l.lit.to)
        });
    }

    /// All there is to mark in the code.
    pub(super) fn marks(&self, clip: bool) -> Vec<Mark> {
        let wrong = self.wrong(clip).into_iter().map(|(_, line, at)| Mark { line, at, why: Why::Wrong });
        let mut all: Vec<Mark> = vec![];
        if self.playing {
            let now = if clip { self.open_clip().and_then(|(_, c)| self.playhead_in(c)) } else { Some(self.playhead) };
            let lit: Vec<(f64, f64, &Place)> = match (clip, self.open_clip()) {
                (true, Some((_, c))) => {
                    // Only those that are in the clip: the code may have been changed since.
                    let there = |n: &Note| c.notes.iter().any(|x| x.key == n.key && (x.start - n.start).abs() < 1e-6);
                    let ours = self.live.clip.iter().filter(|(n, _)| there(n));
                    ours.map(|(n, p)| (n.start, n.start + n.length, p)).collect()
                }
                (true, None) => vec![],
                _ => {
                    let now = self.live.lit.iter().filter(|l| !l.waits).map(|l| &l.lit);
                    now.map(|l| (l.from, l.to, &l.place)).collect()
                }
            };
            let on = |(from, to, p): (f64, f64, _)| {
                let now = now.filter(|n| (from..to).contains(n))?;
                Some((1.0 - 0.6 * ((now - from) / (to - from)) as f32, p))
            };
            let mut lit = lit.into_iter().filter_map(on).peekable();
            if lit.peek().is_some() {
                let text = self.code(clip).text();
                for (how, p) in lit {
                    let Some((line, at)) = place_now(p, &text) else { continue };
                    // Played twice at once, it's lit once.
                    match all.iter_mut().find(|m| m.line == line && m.at == at) {
                        Some(Mark { why: Why::Played(was), .. }) => *was = was.max(how),
                        _ => all.push(Mark { line, at, why: Why::Played(how) }),
                    }
                }
            }
        }
        all.extend(wrong);
        all
    }

    /// The open clip's code, as it was last made into its notes.
    pub(super) fn clip_script(&self) -> Option<String> {
        self.open_clip().and_then(|(_, c)| c.script.clone())
    }

    /// Undo has changed the clip's code from what it was: what's seen goes with it, unless it's been written in since.
    pub(super) fn clip_code_follows(&mut self, was: Option<String>) {
        if let Some(is) = self.clip_script()
            && was.is_some_and(|was| was != is && self.clip_code.text() == was)
        {
            self.clip_code = marks::Code::with_text(&is);
            self.code_replaced(true);
            self.look_over_here(true);
        }
    }

    // ---- turning a number

    pub(super) fn turn_number(&mut self, turn: Turn) -> Task<Message> {
        match turn {
            Turn::To(clip, line, at, to) => self.turn_to(clip, line, at, &to),
            Turn::Done(clip) => self.turned(clip),
            Turn::Nudge(clip, by) => {
                let code = self.code(clip);
                let caret = code.cursor().position;
                let Some(n) = writing::number_in(code, caret.line, caret.column) else { return Task::none() };
                let to = n.turned(by, false);
                Task::batch([self.turn_to(clip, caret.line, n.at, &to), self.turned(clip)])
            }
        }
    }

    fn turn_to(&mut self, clip: bool, line: usize, at: Range<usize>, to: &str) -> Task<Message> {
        self.suggest = None;
        if self.live.turning.is_none_or(|t| t.clip != clip || t.let_go) {
            let now = self.code(clip).text();
            let live = match clip {
                true => self.open_clip().is_some_and(|(_, c)| c.script.as_deref() == Some(&now)),
                false => !now.is_empty() && self.live.ran == now,
            };
            // One that's turned again before the last was heard goes on from it.
            let live = live || self.live.turning.is_some_and(|t| t.clip == clip && t.live);
            self.live.turning = Some(Turning { clip, live, let_go: false });
            if !clip {
                self.step_done();
                self.live.since = Some((self.history.mark(), std::time::Instant::now()));
            }
        }
        let code = if clip { &mut self.clip_code } else { &mut self.editor };
        if !replaced(code, line, at, to) {
            return Task::none();
        }
        if !clip {
            let text = self.editor.text();
            self.gesture(|s| s.script = text);
        }
        // (It's looked over at once, and not when there's a pause.)
        drop(self.code_changed(clip));
        self.look_now(clip)
    }

    fn turned(&mut self, clip: bool) -> Task<Message> {
        let Some(t) = self.live.turning.as_mut().filter(|t| t.clip == clip) else { return Task::none() };
        t.let_go = true;
        if !clip {
            self.turned_step();
        }
        let page = &self.live.pages[clip as usize];
        // It's over once the last of it's been heard.
        if !(page.looking || page.again) {
            self.turn_over(true);
        }
        Task::none()
    }

    fn turn_over(&mut self, heard: bool) {
        self.turned_step();
        if let Some((_, last)) = &mut self.live.since {
            *last = std::time::Instant::now();
        }
        if let Some(Turning { clip, live: true, .. }) = self.live.turning.take()
            && !heard
        {
            self.status = if clip { "Press Write the notes to hear it" } else { "Press Run to hear it" }.into();
        }
    }

    /// Have what's been turned be heard, if what it was before could be.
    fn hear_turned(&mut self, t: Turning, l: &Looked) {
        let can = t.live && l.found.again;
        if can && t.clip {
            let (notes, code) = (l.written.notes.clone(), l.source.to_string());
            self.gesture(|s| {
                if let Some(c) = l.clip.and_then(|c| s.clip_mut(c)) {
                    (c.notes, c.script) = (notes, Some(code));
                }
            });
            self.notes.clear();
        } else if can {
            self.send_script(l.source.to_string());
        }
        if t.let_go {
            self.turn_over(can);
        }
    }

    /// What the script's loops are from now on, and nothing if they've been stopped.
    pub(super) fn script_is(&mut self, source: String) {
        self.live.ran = source;
        if self.live.ran.is_empty() {
            self.live.lit.clear();
            self.live.sounds = Default::default();
        }
    }

    /// Whether the script's been changed since it was run.
    pub(super) fn script_differs(&self) -> bool {
        self.live.ran.trim_end() != self.editor.text().trim_end()
    }

    /// From where in the history what a script's asked for is one step with the number that was turned, if that's what
    /// ran it and nothing else has been done since.
    pub(super) fn turned_since(&self) -> Option<usize> {
        let now = self.history.mark();
        self.by_turning().filter(|s| (*s..=s + 1).contains(&now))
    }

    /// The number's been turned as far as it goes for now: a step for Undo, or more of the same one.
    fn turned_step(&mut self) {
        let since = self.turned_since();
        self.step_done();
        if let Some(since) = since {
            self.history.as_one(since);
        }
    }

    /// What's heard from the script just now is heard because a number's being turned. (It takes a moment to come.)
    pub(super) fn by_turning(&self) -> Option<usize> {
        let (since, last) = self.live.since?;
        (self.live.turning.is_some() || last.elapsed() < Duration::from_secs(1)).then_some(since)
    }

    /// The script's been run as it is, and not by turning a number.
    pub(super) fn turning_forgotten(&mut self) {
        self.live.since = None;
        self.live.turning = None;
    }
}
