//! Keyboards and controllers over Bluetooth (BLE-MIDI).
//!
//! The radio has a thread of its own, started the first time it's wanted: the system asks the
//! user about Bluetooth then, and not before. It looks for devices that offer the MIDI service,
//! connects to the chosen one, and pushes what's played into the same kind of queues a wired
//! port fills. If the keyboard goes away its notes are let go, and it's picked up again when
//! it comes back.

use btleplug::api::{
    Central, CentralEvent, CentralState, Characteristic, Manager as _, Peripheral, RetrievePeripheralsOptions,
    ScanFilter, ValueNotification,
};
use futures::StreamExt;
use futures::future::{BoxFuture, OptionFuture};
use futures::stream::BoxStream;
use rtrb::Producer;
use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// The MIDI service, and the one characteristic it has.
pub const SERVICE: u128 = 0x03b80e5a_ede8_4b33_a751_6ce34ec4c700;
pub const MIDI_IO: u128 = 0x7772e5db_3868_4112_a1a9_f2669d106bf3;

/// How often the radio looks at how things stand.
const BEAT: Duration = Duration::from_secs(1);
/// How long a keyboard has to answer.
const ANSWER: Duration = Duration::from_secs(12);

// ---- what's in a packet -------------------------------------------------------------------------

/// Reads BLE-MIDI packets: a header, then messages with timestamps between them. (The timestamps
/// are passed over: notes sound as soon as they arrive.).
#[derive(Default)]
pub struct Decoder {
    /// Inside a system-exclusive message, which can go on over several packets.
    sysex: bool,
    held: [u128; 16],
    pedal: u16,
    bent: u16,
}

impl Decoder {
    pub fn packet(&mut self, p: &[u8], mut out: impl FnMut([u8; 3])) {
        if p.first().is_none_or(|h| h & 0x80 == 0) {
            return;
        }
        let mut status = 0u8;
        let mut i = 1;
        while i < p.len() {
            if p[i] & 0x80 != 0 {
                // A timestamp, and after it a status byte or (running on) data.
                i += 1;
                let Some(&b) = p.get(i) else { return };
                if b & 0x80 != 0 {
                    i += 1;
                    match b {
                        // Clock and the like can come anywhere, even inside sysex.
                        0xf8.. => continue,
                        0xf0 => {
                            self.sysex = true;
                            continue;
                        }
                        0xf1..=0xf7 => {
                            self.sysex = false;
                            i += match b {
                                0xf1 | 0xf3 => 1,
                                0xf2 => 2,
                                _ => 0,
                            };
                            continue;
                        }
                        _ => {
                            self.sysex = false;
                            status = b;
                        }
                    }
                }
            }
            if self.sysex || status == 0 {
                i += 1;
                continue;
            }
            let n = if matches!(status & 0xf0, 0xc0 | 0xd0) { 1 } else { 2 };
            let Some(data) = p.get(i..i + n) else { return };
            if data.iter().any(|d| d & 0x80 != 0) {
                // Cut short: what's there is the next message's.
                i += data.iter().position(|d| d & 0x80 != 0).unwrap_or(0);
                continue;
            }
            i += n;
            let m = [status, data[0], data.get(1).copied().unwrap_or(0)];
            self.note(m);
            out(m);
        }
    }

    pub(crate) fn note(&mut self, m: [u8; 3]) {
        let ch = (m[0] & 0x0f) as usize;
        let flag = |bits: &mut u16, on: bool| if on { *bits |= 1 << ch } else { *bits &= !(1 << ch) };
        match m[0] & 0xf0 {
            0x90 if m[2] > 0 => self.held[ch] |= 1 << m[1],
            0x80 | 0x90 => self.held[ch] &= !(1 << m[1]),
            0xb0 if m[1] == 64 => flag(&mut self.pedal, m[2] >= 64),
            0xe0 => flag(&mut self.bent, (m[1], m[2]) != (0, 64)),
            _ => {}
        }
    }

    /// Let go of everything: the keyboard can't any more.
    pub fn release(&mut self, mut out: impl FnMut([u8; 3])) {
        for ch in 0..16u8 {
            for key in 0..128u8 {
                if self.held[ch as usize] >> key & 1 == 1 {
                    out([0x80 | ch, key, 0]);
                }
            }
            if self.pedal >> ch & 1 == 1 {
                out([0xb0 | ch, 64, 0]);
            }
            if self.bent >> ch & 1 == 1 {
                out([0xe0 | ch, 0, 64]);
            }
        }
        *self = Decoder::default();
    }
}

// ---- the radio, as the window sees it -----------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Found {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Looking,
    Connecting(String),
    On(String),
    /// It was connected, or was last time: it's picked up when it's there.
    Waiting(String),
    /// Bluetooth is switched off.
    Off,
    /// The user (or the system) said no.
    NotAllowed,
    NoRadio,
    /// MacOS stops a program that touches Bluetooth outside an app.
    NotInApp,
}

pub enum Say {
    State(State),
    Found(Vec<Found>),
    /// It didn't answer
    Failed(String),
    /// Connected: worth remembering
    Connected(Found),
}

/// Where the notes go: to the player, and to the window (for scripts and knobs).
pub struct Pipes(pub Producer<[u8; 4]>, pub Producer<[u8; 3]>);

/// What the one over Bluetooth is called, when a track's told which keyboard plays it.
pub const AIR: &str = "Bluetooth keyboard";

/// A keyboard's name as a number that fits beside a message (never 0: that's nobody in
/// particular, like the computer's own keys).
pub fn number(name: &str) -> u8 {
    let h = name.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    (h % 255) as u8 + 1
}

impl Pipes {
    pub(crate) fn push(&mut self, m: [u8; 3]) {
        self.push_from(number(AIR), m);
    }
    /// From which keyboard
    pub(crate) fn push_from(&mut self, who: u8, m: [u8; 3]) {
        let _ = self.0.push([m[0], m[1], m[2], who]);
        let _ = self.1.push(m);
    }
}

pub enum Ask {
    Look,
    StopLooking,
    /// `known`: it has been connected before, so keep waiting for it.
    Connect {
        device: Found,
        known: bool,
        pipes: Pipes,
    },
    /// The notes go here from now on (the sound output was opened again).
    Pipes(Pipes),
    Leave,
}

pub struct Radio {
    ask: UnboundedSender<Ask>,
    pub say: mpsc::Receiver<Say>,
}

impl Radio {
    pub fn start() -> Radio {
        let (ask, asked) = unbounded_channel();
        let (tx, say) = mpsc::channel();
        let _ = std::thread::Builder::new().name("bluetooth".into()).spawn(move || {
            if !allowed_here() {
                let _ = tx.send(Say::State(State::NotInApp));
                return;
            }
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            rt.block_on(async {
                match adapter().await {
                    Ok(central) => run(central, asked, tx).await,
                    Err(btleplug::Error::PermissionDenied) => {
                        let _ = tx.send(Say::State(State::NotAllowed));
                    }
                    Err(_) => {
                        let _ = tx.send(Say::State(State::NoRadio));
                    }
                }
            });
        });
        Radio { ask, say }
    }

    /// False once the radio has given up (there's none, or it isn't allowed).
    pub fn ask(&self, a: Ask) -> bool {
        self.ask.send(a).is_ok()
    }
}

/// MacOS ends a program that uses Bluetooth without having said why in its app's Info.plist.
fn allowed_here() -> bool {
    !cfg!(target_os = "macos")
        || std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
}

async fn adapter() -> btleplug::Result<btleplug::platform::Adapter> {
    let all = btleplug::platform::Manager::new().await?.adapters().await?;
    all.into_iter().next().ok_or(btleplug::Error::NoAdapterAvailable)
}

// ---- the radio's own work -----------------------------------------------------------------------

type Notes = BoxStream<'static, ValueNotification>;

async fn connect<P: Peripheral + 'static>(p: P) -> btleplug::Result<Notes> {
    p.connect_with_timeout(ANSWER).await?;
    p.discover_services_with_timeout(ANSWER).await?;
    let midi: Characteristic = p
        .characteristics()
        .into_iter()
        .find(|c| c.uuid.as_u128() == MIDI_IO)
        .ok_or(btleplug::Error::NoSuchCharacteristic)?;
    let notes = p.notifications().await?;
    // Reading it is how the two agree to pair, where the keyboard wants that.
    let _ = tokio::time::timeout(ANSWER, p.read(&midi)).await;
    tokio::time::timeout(ANSWER, p.subscribe(&midi)).await.map_err(|_| btleplug::Error::TimedOut(ANSWER))??;
    Ok(notes)
}

struct Want {
    device: Found,
    known: bool,
    pipes: Pipes,
}

struct Desk<C: Central> {
    central: C,
    say: mpsc::Sender<Say>,
    state: State,
    /// Say it even if it's the same: the window has just asked.
    again: bool,
    list: Vec<Found>,
    devices: BTreeMap<String, C::Peripheral>,
    looking: bool,
    scanning: bool,
    /// Is Bluetooth on? Not known at first.
    power: Option<bool>,
    want: Option<Want>,
    joining: Option<BoxFuture<'static, btleplug::Result<Notes>>>,
    notes: Option<Notes>,
    decoder: Decoder,
}

impl<C: Central> Desk<C>
where
    C::Peripheral: 'static,
{
    /// Say how things stand, if that changed.
    fn tell(&mut self) {
        let name = self.want.as_ref().map(|w| w.device.name.clone());
        let now = match name {
            Some(n) if self.notes.is_some() => State::On(n),
            _ if self.power == Some(false) && (self.looking || self.want.is_some()) => State::Off,
            Some(n) if self.want.as_ref().is_some_and(|w| !w.known) => State::Connecting(n),
            _ if self.looking => State::Looking,
            Some(n) => State::Waiting(n),
            None => State::Idle,
        };
        if now != self.state || std::mem::take(&mut self.again) {
            self.state = now.clone();
            let _ = self.say.send(Say::State(now));
        }
    }

    /// Scan while there's something to look for, and not while playing (it takes from the radio).
    async fn scan(&mut self) {
        let should = self.power == Some(true) && self.notes.is_none() && (self.looking || self.want.is_some());
        if should && !self.scanning {
            let services = vec![uuid(SERVICE)];
            self.scanning = self.central.start_scan(ScanFilter { services: services.clone() }).await.is_ok();
            // Those the system already has don't call out, so they'd not be found.
            let options = RetrievePeripheralsOptions { services: Some(services), ..Default::default() };
            for p in self.central.retrieve_peripherals(options).await.unwrap_or_default() {
                self.devices.insert(p.id().to_string(), p);
            }
        } else if !should && self.scanning {
            let _ = self.central.stop_scan().await;
            self.scanning = false;
        }
    }

    async fn gather(&mut self) {
        for p in self.central.peripherals().await.unwrap_or_default() {
            let id = p.id().to_string();
            if self.devices.contains_key(&id) {
                continue;
            }
            // The system may know of headphones and mice too.
            let midi = matches!(p.properties().await, Ok(Some(x)) if x.services.contains(&uuid(SERVICE)));
            if midi {
                self.devices.insert(id, p);
            }
        }
        let mut list = vec![];
        for (id, p) in &self.devices {
            let name = p.properties().await.ok().flatten().and_then(|x| x.local_name.or(x.advertisement_name));
            let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Keyboard with no name".into());
            list.push(Found { id: id.clone(), name });
        }
        if list != self.list {
            self.list = list.clone();
            let _ = self.say.send(Say::Found(list));
        }
    }

    fn join(&mut self) {
        if self.joining.is_some() || self.notes.is_some() || self.power != Some(true) {
            return;
        }
        if let Some(p) = self.want.as_ref().and_then(|w| self.devices.get(&w.device.id)) {
            self.joining = Some(Box::pin(connect(p.clone())));
        }
    }

    async fn joined(&mut self, r: btleplug::Result<Notes>) {
        self.joining = None;
        let Some(w) = &mut self.want else { return };
        match r {
            Ok(notes) => {
                self.notes = Some(notes);
                w.known = true;
                self.looking = false;
                let _ = self.say.send(Say::Connected(w.device.clone()));
            }
            Err(_) => {
                if let Some(p) = self.devices.get(&w.device.id) {
                    let _ = tokio::time::timeout(BEAT, p.disconnect()).await;
                }
                if !w.known {
                    let _ = self.say.send(Say::Failed(w.device.name.clone()));
                    self.want = None;
                    self.looking = true;
                }
            }
        }
    }

    /// The keyboard is gone, or not wanted: nothing it held may go on sounding.
    fn let_go(&mut self) {
        self.notes = None;
        if let Some(w) = &mut self.want {
            self.decoder.release(|m| w.pipes.push(m));
        }
    }

    async fn leave(&mut self) {
        self.let_go();
        self.joining = None;
        if let Some(p) = self.want.take().and_then(|w| self.devices.get(&w.device.id).cloned()) {
            let _ = tokio::time::timeout(BEAT, p.disconnect()).await;
        }
    }

    async fn asked(&mut self, a: Ask) {
        self.again = true;
        match a {
            Ask::Look => self.looking = true,
            Ask::StopLooking => self.looking = false,
            Ask::Connect { device, known, pipes } => {
                self.leave().await;
                self.want = Some(Want { device, known, pipes });
                self.join();
            }
            Ask::Pipes(p) => {
                if let Some(w) = &mut self.want {
                    self.decoder.release(|m| w.pipes.push(m));
                    w.pipes = p;
                }
            }
            Ask::Leave => {
                self.leave().await;
                self.looking = false;
            }
        }
    }

    async fn beat(&mut self, beats: u32) {
        let on = match self.central.adapter_state().await {
            Ok(CentralState::PoweredOn) => Some(true),
            // It says so too while it starts, and while the user is being asked: give that a moment.
            Ok(_) if beats < 3 && self.power.is_none() => None,
            Ok(_) => Some(false),
            Err(_) => Some(true),
        };
        if on != self.power {
            self.power = on;
            self.scanning = false;
        }
        if self.notes.is_some() {
            let p = self.want.as_ref().and_then(|w| self.devices.get(&w.device.id));
            if let Some(p) = p
                && !p.is_connected().await.unwrap_or(true)
            {
                self.let_go();
            }
        }
        if self.scanning {
            self.gather().await;
        }
        self.join();
    }
}

fn uuid(x: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(x)
}

async fn run<C: Central>(central: C, mut asked: UnboundedReceiver<Ask>, say: mpsc::Sender<Say>)
where
    C::Peripheral: 'static,
{
    let mut events = match central.events().await {
        Ok(e) => e,
        Err(_) => {
            let _ = say.send(Say::State(State::NoRadio));
            return;
        }
    };
    let mut desk = Desk {
        central,
        say,
        state: State::Idle,
        again: false,
        list: vec![],
        devices: BTreeMap::new(),
        looking: false,
        scanning: false,
        power: None,
        want: None,
        joining: None,
        notes: None,
        decoder: Decoder::default(),
    };
    let mut clock = tokio::time::interval(BEAT);
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut beats = 0;
    loop {
        tokio::select! {
            biased;
            Some(n) = OptionFuture::from(desk.notes.as_mut().map(|n| n.next())) => match n {
                Some(n) => {
                    if n.uuid == uuid(MIDI_IO) && let Some(w) = &mut desk.want {
                        desk.decoder.packet(&n.value, |m| w.pipes.push(m));
                    }
                    continue;
                }
                None => desk.let_go(),
            },
            a = asked.recv() => match a {
                Some(a) => desk.asked(a).await,
                // The window has closed.
                None => {
                    desk.leave().await;
                    return;
                }
            },
            Some(r) = OptionFuture::from(desk.joining.as_mut()) => desk.joined(r).await,
            e = events.next() => match e {
                Some(CentralEvent::DeviceDisconnected(id)) => {
                    if desk.notes.is_some()
                        && desk.want.as_ref().is_some_and(|w| w.device.id == id.to_string())
                    {
                        desk.let_go();
                    }
                }
                Some(CentralEvent::DeviceDiscovered(_)) => desk.gather().await,
                Some(_) => continue,
                None => {
                    desk.let_go();
                    let _ = desk.say.send(Say::State(State::NoRadio));
                    return;
                }
            },
            _ = clock.tick() => {
                beats += 1;
                desk.beat(beats).await;
            }
        }
        desk.scan().await;
        desk.tell();
    }
}

#[cfg(test)]
mod tests;
