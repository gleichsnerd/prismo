//! Keyboards and controllers on a wire. All of them play, as they're plugged in; one can be
//! picked to be the only one.

use super::{App, GearDo, Message, With, data_dir};
use crate::audio::Command;
use crate::bluetooth::{Decoder, Pipes, number};
use crate::model::{Instrument, Kind};
use iced::Task;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const ALL: &str = "All of them";
pub const NONE: &str = "None";

/// How often to see whether one's been plugged in.
const LOOK: Duration = Duration::from_secs(3);

struct Wire {
    id: String,
    name: String,
    /// What's held on it, to let go of if it's pulled out.
    held: Arc<Mutex<Decoder>>,
    _open: midir::MidiInputConnection<()>,
}

#[derive(Default)]
pub struct Wires {
    /// Every input there is.
    pub ports: Vec<String>,
    /// The one to play from; None: all.
    pub only: Option<String>,
    open: Vec<Wire>,
    to: Option<Arc<Mutex<Pipes>>>,
    played: Option<rtrb::Consumer<[u8; 3]>>,
    /// The gear there is to play.
    pub gear: Vec<String>,
    /// What of it keeps the song's time.
    pub beats: Vec<String>,
    looked: Option<Instant>,
    /// Controllers, whose pads aren't for playing notes.
    leave: Vec<String>,
    /// Kept, to ask what there is without starting afresh each time.
    eyes: Option<midir::MidiInput>,
    /// This computer has no MIDI at all: don't go on asking.
    dead: bool,
}

impl Wires {
    pub fn load() -> Wires {
        let only = std::fs::read_to_string(data_dir().join("midi")).ok().filter(|s| !s.is_empty());
        let beats = std::fs::read_to_string(data_dir().join("beat")).unwrap_or_default();
        Wires { only, beats: beats.lines().map(Into::into).collect(), ..Default::default() }
    }

    /// Those that are playing.
    pub fn open(&self) -> impl Iterator<Item = &str> {
        self.open.iter().map(|w| w.name.as_str())
    }

    fn wanted(&self, name: &str) -> bool {
        match &self.only {
            // Whoever's beat is followed is heard whatever's chosen.
            _ if crate::together::listening_to(name) => true,
            _ if self.leave.iter().any(|p| p == name) => false,
            Some(n) => n == name,
            // A port that plays back what programs send isn't a keyboard.
            None => !name.contains("Through"),
        }
    }

    /// Close those gone or not wanted, open those that are; the names of the new ones.
    fn look(&mut self, decks: &super::decks::Decks) -> Vec<String> {
        self.looked = Some(Instant::now());
        if self.eyes.is_none() {
            self.eyes = midir::MidiInput::new("prismo").ok();
        }
        let Some(input) = &self.eyes else {
            self.dead = true;
            self.open.clear();
            self.ports.clear();
            return vec![];
        };
        self.dead = false;
        let there: Vec<_> =
            input.ports().into_iter().filter_map(|p| Some((p.id(), input.port_name(&p).ok()?, p))).collect();
        self.ports = there.iter().map(|x| x.1.clone()).collect();
        self.leave = self.ports.iter().filter(|p| decks.alone(p)).cloned().collect();
        let Some(to) = self.to.clone() else { return vec![] };
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|w| self.wanted(&w.name) && there.iter().any(|x| x.0 == w.id));
        self.open = keep;
        for w in gone {
            let Wire { held, name, _open, .. } = w;
            drop(_open);
            let who = number(&name);
            held.lock().unwrap().release(|m| to.lock().unwrap().push_from(who, m));
        }
        let mut new = vec![];
        for (id, name, port) in there {
            if !self.wanted(&name) || self.open.iter().any(|w| w.id == id) {
                continue;
            }
            let Ok(input) = midir::MidiInput::new("prismo") else { continue };
            let held = Arc::new(Mutex::new(Decoder::default()));
            let (to, h, who, from) = (to.clone(), held.clone(), number(&name), name.clone());
            let open = input.connect(
                &port,
                "prismo-in",
                move |_, msg, _| {
                    if matches!(msg.first(), Some(0xf2 | 0xf8..)) {
                        crate::together::hear(&from, msg);
                    }
                    if msg.len() >= 2 && msg[0] < 0xf0 {
                        let m = [msg[0], msg[1] & 0x7f, msg.get(2).copied().unwrap_or(0) & 0x7f];
                        h.lock().unwrap().note(m);
                        to.lock().unwrap().push_from(who, m);
                    }
                },
                (),
            );
            if let Ok(open) = open {
                new.push(name.clone());
                self.open.push(Wire { id, name, held, _open: open });
            }
        }
        new
    }
}

impl App {
    /// See what's plugged in, and play from it.
    pub(super) fn look_for_wires(&mut self) {
        if self.wires.to.is_none() {
            let (tx, rx) = rtrb::RingBuffer::new(1024);
            let (tx_ui, rx_ui) = rtrb::RingBuffer::new(1024);
            self.send(Command::Midi(Some(rx)));
            self.wires.to = Some(Arc::new(Mutex::new(Pipes(tx, tx_ui))));
            self.wires.played = Some(rx_ui);
        }
        let new = self.wires.look(&self.decks);
        self.look_for_gear();
        match &new[..] {
            [] => {}
            [one] => self.status = format!("{one} is connected"),
            some => self.status = format!("{} keyboards and controllers are connected", some.len()),
        }
        self.look_for_decks();
    }

    /// What there is to play, listed with the other sounds.
    pub(super) fn look_for_gear(&mut self) {
        let mut there = crate::gear::ports();
        there.retain(|p| !self.decks.not_gear(p));
        // A sound card with outputs to spare may be plugged into a modular.
        let used = self.set.all_tracks().any(|t| {
            matches!(&t.instrument, crate::model::Instrument::Gear { port, .. } if crate::volts::pair(port).is_some())
        });
        if used || self.early.has(super::early::Early::Modular) {
            there.extend(crate::volts::ports(self.out_channels).map(String::from));
        }
        if there != self.wires.gear {
            let plugged = |p: &&String| !self.wires.gear.contains(p) && crate::volts::pair(p).is_none();
            let new: Vec<&String> = there.iter().filter(plugged).collect();
            if let [one] = new[..] {
                self.status = format!("{one} is here. Play it from a track: Setup, under Your gear");
            }
            self.wires.gear = there;
            self.choices = super::choices();
        }
    }

    /// Who to keep time with.
    pub(super) fn keep_time(&mut self, with: With) {
        use crate::together::{self, Lead, Link};
        if self.with != With::Alone {
            self.status = "Keeping its own time again".into();
        }
        self.with = With::Alone;
        self.lead = match &with {
            With::Alone => {
                together::listen(None);
                None
            }
            With::Link => match Link::join(self.set.tempo) {
                Some(l) => {
                    together::listen(None);
                    Some(Lead::Link(Arc::new(l)))
                }
                None => {
                    self.status = "Couldn't join Link: is there a network?".into();
                    None
                }
            },
            With::Beat(port) => {
                let c = together::listen(Some(port));
                self.look_for_wires();
                Some(Lead::Clock(c))
            }
        };
        if self.lead.is_some() {
            self.status = match &with {
                With::Beat(p) => format!("Waiting for {p} to start. Press play on it"),
                _ => "Playing with anything on your network that has Link switched on".into(),
            };
            self.with = with;
        }
        self.agreed = self.set.tempo;
        self.lead_starts = 0;
        self.lead_going = false;
        self.lead_again();
        self.sync();
    }

    pub(super) fn lead_shown(&self) -> Option<crate::together::Lead> {
        self.lead.clone()
    }

    /// Tell the player who's followed.
    pub(super) fn lead_again(&mut self) {
        let told = self.told.clone();
        let f = self.lead.clone().map(|l| Box::new(crate::together::Follow::new(l, told)));
        self.send(Command::Follow(f));
    }

    /// Whoever's followed goes faster, or starts, or stops.
    pub(super) fn lead_tick(&mut self) -> Task<Message> {
        use crate::together::Lead;
        match self.lead.clone() {
            None => {}
            Some(Lead::Link(l)) => {
                let theirs = l.tempo();
                if (self.set.tempo - self.agreed).abs() > 1e-6 {
                    // Changed here: it's changed for all.
                    l.set_tempo(self.set.tempo);
                    self.agreed = self.set.tempo;
                } else if (theirs - self.agreed).abs() > 0.001 {
                    self.go_at(theirs);
                }
            }
            Some(Lead::Clock(c)) => {
                let (going, starts, now) = {
                    let c = c.lock().unwrap();
                    (c.going(), c.starts(), c.at(Instant::now()))
                };
                if let Some((bpm, _)) = now
                    && (bpm - self.set.tempo).abs() > 0.4
                {
                    self.go_at((bpm * 10.0).round() / 10.0);
                }
                let was = std::mem::replace(&mut self.lead_going, going);
                if going && starts != self.lead_starts {
                    self.lead_starts = starts;
                    if !self.playing {
                        return self.update(Message::TogglePlay);
                    }
                } else if was && !going && self.playing {
                    return self.update(Message::Stop);
                }
            }
        }
        Task::none()
    }

    fn go_at(&mut self, bpm: f64) {
        self.set.tempo = bpm.clamp(20.0, 400.0);
        self.agreed = self.set.tempo;
        self.tempo = format!("{:.1}", self.set.tempo);
        self.dirty = true;
        self.sync();
    }

    /// Tell the player what keeps time with it.
    pub(super) fn beats_again(&mut self) {
        let beats = self.wires.beats.iter().map(|p| crate::gear::Beat::new(p, self.rate)).collect();
        self.send(Command::Beats(beats));
    }

    pub(super) fn beat_to(&mut self, port: String, on: bool) {
        self.wires.beats.retain(|p| *p != port);
        if on {
            self.status = format!("{port} gets the song's beat, and starts and stops with it");
            self.wires.beats.push(port);
        }
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("beat"), self.wires.beats.join("\n"));
        self.beats_again();
    }

    /// Something about the gear a track plays.
    pub(super) fn gear(&mut self, track: u64, what: GearDo) {
        let Some(Instrument::Gear { port, hear, .. }) = self.set.track(track).map(|t| t.instrument.clone()) else {
            return;
        };
        let new = match what {
            GearDo::LineUp => {
                if hear.is_none() {
                    return;
                }
                if self.playing {
                    self.status = "Stop the song first: it listens for one note".into();
                    return;
                }
                crate::gear::port(&port).trip.ask();
                self.status = format!("Listening for {port}…");
                return;
            }
            GearDo::Record => {
                let name = self.set.track(track).map_or(String::new(), |t| format!("{} recorded", t.name));
                let mut made = 0;
                self.edit(|s| {
                    s.tracks.iter_mut().for_each(|t| t.arm = false);
                    made = s.add_track_of(&name, Kind::Audio, Instrument::kit());
                    if let Some(t) = s.track_mut(made) {
                        (t.from, t.arm) = (crate::model::From::Track(track), true);
                    }
                });
                self.track = Some(made);
                self.status = "Ready. Press Record, and it's written down as it plays".into();
                return;
            }
            GearDo::Channel(_) | GearDo::Program(_) | GearDo::Hear(_) | GearDo::Ms(_) => what,
        };
        let turning = matches!(new, GearDo::Ms(_));
        let put = |s: &mut crate::model::Set| {
            let Some(Instrument::Gear { channel, program, hear, ms, .. }) =
                s.track_mut(track).map(|t| &mut t.instrument)
            else {
                return;
            };
            match new {
                GearDo::Channel(c) => *channel = c,
                GearDo::Program(p) => *program = p,
                GearDo::Hear(h) => {
                    if h.is_some() != hear.is_some() {
                        // It means another thing now.
                        *ms = 0.0;
                    }
                    *hear = h;
                }
                GearDo::Ms(v) => *ms = v,
                _ => {}
            }
        };
        if turning {
            self.gesture(put)
        } else {
            self.edit(put)
        }
        if let (false, Some(Instrument::Gear { hear: Some(_), ms: 0.0, .. })) =
            (turning, self.set.track(track).map(|t| &t.instrument))
        {
            self.status = "Now press Line it up, so it's in time with the rest".into();
        } else if !turning {
            self.try_sound(track);
        }
    }

    /// Trips that have been timed.
    pub(super) fn trips(&mut self) {
        let all: Vec<(u64, String)> = self
            .set
            .tracks
            .iter()
            .filter_map(|t| match &t.instrument {
                Instrument::Gear { port, hear: Some(_), .. } => Some((t.id, port.clone())),
                _ => None,
            })
            .collect();
        let boxes: Vec<u64> =
            self.set.all_tracks().flat_map(|t| &t.devices).filter(|d| d.kind == "outside").map(|d| d.id).collect();
        for id in boxes {
            match crate::effects::trip(id).and_then(|t| t.take()) {
                Some(Some(frames)) => {
                    let ms = frames as f32 / self.rate as f32 * 1000.0;
                    self.edit(|s| {
                        if let Some(p) = s.device_mut(id).and_then(|d| d.params.get_mut(4)) {
                            *p = ms.min(200.0);
                        }
                    });
                    self.status = format!("It takes {ms:.0} ms to go out and back, and that's made up for now");
                }
                Some(None) => {
                    self.status = "Nothing came back. Is it switched on, and are those the right sockets?".into();
                }
                None => {}
            }
        }
        for (id, name) in all {
            match crate::gear::port(&name).trip.take() {
                Some(Some(frames)) => {
                    let ms = frames as f32 / self.rate as f32 * 1000.0;
                    self.edit(|s| {
                        for t in &mut s.tracks {
                            if let Instrument::Gear { port, hear: Some(_), ms: m, .. } = &mut t.instrument
                                && *port == name
                            {
                                *m = ms;
                            }
                        }
                    });
                    self.status = format!("{name} takes {ms:.0} ms to come back, and that's made up for now");
                }
                Some(None) => {
                    self.track = Some(id);
                    self.status =
                        format!("Nothing came back from {name}. Is it turned up, and is that the right input?");
                }
                None => {}
            }
        }
    }

    pub(super) fn pick_wire(&mut self, name: String) -> Task<Message> {
        self.wires.only = (name != ALL).then_some(name);
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("midi"), self.wires.only.as_deref().unwrap_or(""));
        self.look_for_wires();
        Task::none()
    }

    /// The player is a new one: play into that.
    pub(super) fn wires_again(&mut self) {
        self.wires.open.clear();
        self.wires.to = None;
        self.look_for_wires();
    }

    /// What was played, and now and then a look for new ones.
    pub(super) fn hear_wires(&mut self, played: &mut Vec<[u8; 3]>) {
        if let Some(q) = &mut self.wires.played {
            while let Ok(m) = q.pop() {
                played.push(m);
            }
        }
        if !self.wires.dead && self.wires.looked.is_some_and(|t| t.elapsed() > LOOK) {
            self.look_for_wires();
        }
    }
}
