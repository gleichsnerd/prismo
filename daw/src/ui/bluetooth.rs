//! Bluetooth keyboards, in the window: the line in Setup, and what the radio says.

use super::arrange::small;
use super::panel::line;
use super::style::*;
use super::{App, Message};
use crate::audio::Command;
use crate::bluetooth::{Ask, Found, Pipes, Radio, Say, State};
use iced::widget::{row, text};
use iced::{Alignment, Element};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long to look before saying what may be wrong.
const PATIENCE: Duration = Duration::from_secs(12);

/// The radio, once it's been wanted, and what it last said.
#[derive(Default)]
pub struct Air {
    pub radio: Option<Radio>,
    pub state: State,
    pub found: Vec<Found>,
    /// one that didn't answer
    pub failed: Option<String>,
    pub since: Option<Instant>,
    played: Option<rtrb::Consumer<[u8; 3]>>,
}

/// Where the last one connected is written down.
pub(super) fn remembered_in() -> PathBuf {
    super::data_dir().join("bluetooth.json")
}

pub(super) fn remembered() -> Option<Found> {
    serde_json::from_str(&std::fs::read_to_string(remembered_in()).ok()?).ok()
}

impl App {
    /// Ask the radio, starting it if it isn't there (or had given up: things may have changed).
    fn ask_radio(&mut self, a: Ask) {
        let gone = matches!(self.air.state, State::NotAllowed | State::NoRadio | State::NotInApp);
        if self.air.radio.is_none() || gone {
            self.air.radio = Some(Radio::start());
            self.air.state = State::Idle;
        }
        if let Some(r) = &self.air.radio {
            r.ask(a);
        }
    }

    pub(super) fn air_is_on(&self) -> bool {
        matches!(self.air.state, State::On(_))
    }

    pub(super) fn look_for_bluetooth(&mut self, on: bool) {
        if !on {
            self.ask_radio(Ask::StopLooking);
            return;
        }
        self.tab = super::Tab::Setup;
        self.air.failed = None;
        self.air.since = Some(Instant::now());
        self.ask_radio(Ask::Look);
        // (said at once: the radio takes a moment to start)
        self.air.state = State::Looking;
    }

    /// New queues for what's played: one end to the player and the window, the other to give away.
    fn air_pipes(&mut self) -> Pipes {
        let (tx, rx) = rtrb::RingBuffer::<[u8; 4]>::new(1024);
        let (tx_ui, rx_ui) = rtrb::RingBuffer::<[u8; 3]>::new(1024);
        self.send(Command::Bluetooth(Some(rx)));
        self.air.played = Some(rx_ui);
        Pipes(tx, tx_ui)
    }

    pub(super) fn join_bluetooth(&mut self, device: Found, known: bool) {
        let pipes = self.air_pipes();
        self.air.failed = None;
        self.ask_radio(Ask::Connect { device, known, pipes });
    }

    /// The player is a new one: what's connected plays into it.
    pub(super) fn bluetooth_again(&mut self) {
        if self.air.radio.is_some() {
            let pipes = self.air_pipes();
            self.ask_radio(Ask::Pipes(pipes));
        } else if let Some(d) = remembered() {
            self.join_bluetooth(d, true);
        }
    }

    /// What the radio has to say, and what was played.
    pub(super) fn hear_bluetooth(&mut self, played: &mut Vec<[u8; 3]>) {
        if let Some(q) = &mut self.air.played {
            while let Ok(m) = q.pop() {
                played.push(m);
            }
        }
        let said: Vec<Say> = self.air.radio.iter().flat_map(|r| r.say.try_iter()).collect();
        for s in said {
            self.bluetooth_said(s);
        }
    }

    pub fn bluetooth_said(&mut self, s: Say) {
        match s {
            Say::Found(l) => self.air.found = l,
            Say::Failed(name) => {
                self.air.since = Some(Instant::now());
                self.air.failed = Some(name);
            }
            Say::Connected(d) => {
                let _ = std::fs::create_dir_all(super::data_dir());
                let _ = std::fs::write(remembered_in(), serde_json::to_string(&d).unwrap_or_default());
            }
            Say::State(s) => {
                match (&self.air.state, &s) {
                    (_, State::On(n)) => self.status = format!("{n} is connected"),
                    (State::On(n), State::Waiting(_) | State::Off) => self.status = format!("{n} went away"),
                    _ => {}
                }
                self.air.state = s;
            }
        }
    }

    /// The line in Setup: one thing to press, and what to do if it doesn't work.
    pub(super) fn bluetooth_line(&self) -> Element<'_, Message> {
        let find = |label| small(label, false, VIOLET(), Message::BluetoothLook(true));
        let say = |s: String, c| text(s).size(12).font(SANS).color(c);
        let mut r = row![].spacing(8).align_y(Alignment::Center);
        let words;
        match &self.air.state {
            State::Idle => {
                r = r.push(find("Find a Bluetooth keyboard"));
                words = "Switch it on first";
            }
            State::Looking => {
                r = r.push(say(if self.air.found.is_empty() { "Looking…" } else { "Found" }.into(), TEXT()));
                for d in &self.air.found {
                    r = r.push(small(d.name.clone(), false, MINT(), Message::BluetoothJoin(d.clone())));
                }
                r = r.push(small("Stop", false, VIOLET(), Message::BluetoothLook(false)));
                let long = self.air.since.is_some_and(|t| t.elapsed() > PATIENCE);
                words = match (&self.air.failed, self.air.found.is_empty()) {
                    (Some(_), _) => "It didn't answer. Is it still connected to a phone or tablet?",
                    (_, true) if long => "Nothing yet. Is it on, and not connected to a phone or tablet?",
                    (_, true) => "",
                    _ => "Press one to play from it",
                };
            }
            State::Connecting(n) => {
                r = r.push(say(format!("Connecting to {n}…"), TEXT()));
                r = r.push(small("Cancel", false, VIOLET(), Message::BluetoothLeave));
                words = "If the computer asks to pair, say yes";
            }
            State::On(n) => {
                r = r.push(say(format!("● {n}"), MINT()));
                r = r.push(small("Disconnect", false, VIOLET(), Message::BluetoothLeave));
                words = "Connected. It plays the track you've chosen";
            }
            State::Waiting(n) => {
                r = r.push(say(format!("○ {n}"), DIM()));
                r = r.push(small("Forget it", false, VIOLET(), Message::BluetoothLeave));
                r = r.push(find("Find another"));
                words = "Not there now. It connects by itself when it's on";
            }
            State::Off => {
                r = r.push(say("Bluetooth is off".into(), AMBER()));
                words = "Switch it on in your computer's settings, and Prismo carries on";
            }
            State::NotAllowed => {
                r = r.push(say("Prismo may not use Bluetooth".into(), AMBER())).push(find("Try again"));
                words = "Allow it in System Settings, Privacy & Security, Bluetooth";
            }
            State::NoRadio => {
                r = r.push(say("No Bluetooth found on this computer".into(), AMBER())).push(find("Try again"));
                words = "";
            }
            State::NotInApp => {
                r = r.push(say("Only in the Prismo app".into(), AMBER()));
                words = "macOS keeps Bluetooth from programs run in a terminal. Open Prismo.app instead";
            }
        }
        line("Bluetooth", r.into(), words)
    }
}
