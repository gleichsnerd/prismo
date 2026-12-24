//! Keyboards and controllers on a wire. All of them play, as they're plugged in; one can be
//! picked to be the only one.

use super::{App, Message, data_dir};
use crate::audio::Command;
use crate::bluetooth::{Decoder, Pipes, number};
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
    /// what's held on it, to let go of if it's pulled out
    held: Arc<Mutex<Decoder>>,
    _open: midir::MidiInputConnection<()>,
}

#[derive(Default)]
pub struct Wires {
    /// every input there is
    pub ports: Vec<String>,
    /// the one to play from; None: all
    pub only: Option<String>,
    open: Vec<Wire>,
    to: Option<Arc<Mutex<Pipes>>>,
    played: Option<rtrb::Consumer<[u8; 3]>>,
    looked: Option<Instant>,
    /// kept, to ask what there is without starting afresh each time
    eyes: Option<midir::MidiInput>,
    /// this computer has no MIDI at all: don't go on asking
    dead: bool,
}

impl Wires {
    pub fn load() -> Wires {
        let only = std::fs::read_to_string(data_dir().join("midi")).ok().filter(|s| !s.is_empty());
        Wires { only, ..Default::default() }
    }

    /// Those that are playing.
    pub fn open(&self) -> impl Iterator<Item = &str> {
        self.open.iter().map(|w| w.name.as_str())
    }

    fn wanted(&self, name: &str) -> bool {
        match &self.only {
            Some(n) => n == name,
            // (a port that plays back what programs send isn't a keyboard)
            None => !name.contains("Through"),
        }
    }

    /// Close those gone or not wanted, open those that are; the names of the new ones.
    fn look(&mut self) -> Vec<String> {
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
            let (to, h, who) = (to.clone(), held.clone(), number(&name));
            let open = input.connect(
                &port,
                "prismo-in",
                move |_, msg, _| {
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
        let new = self.wires.look();
        match &new[..] {
            [] => {}
            [one] => self.status = format!("{one} is connected"),
            some => self.status = format!("{} keyboards and controllers are connected", some.len()),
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
