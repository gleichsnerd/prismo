use super::*;
use btleplug::api::*;
use btleplug::platform::PeripheralId;
use std::collections::BTreeSet;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

fn read(d: &mut Decoder, p: &[u8]) -> Vec<[u8; 3]> {
    let mut v = vec![];
    d.packet(p, |m| v.push(m));
    v
}

#[test]
fn packets() {
    let d = &mut Decoder::default();
    // One note
    assert_eq!(read(d, &[0x80, 0x80, 0x90, 60, 100]), [[0x90, 60, 100]]);
    // Two, each with its own time and status; then running status, with a time and without.
    assert_eq!(read(d, &[0x80, 0x81, 0x90, 60, 0, 0x82, 0xb1, 7, 90]), [[0x90, 60, 0], [0xb1, 7, 90]]);
    assert_eq!(read(d, &[0x80, 0x81, 0x90, 60, 1, 64, 2, 0x82, 67, 3]), [[0x90, 60, 1], [0x90, 64, 2], [0x90, 67, 3]]);
    // One data byte
    assert_eq!(read(d, &[0x80, 0x80, 0xd0, 55, 0x80, 0xc2, 4]), [[0xd0, 55, 0], [0xc2, 4, 0]]);
    // The clock, between notes, leaves running status be.
    assert_eq!(read(d, &[0x80, 0x80, 0x90, 60, 9, 0x81, 0xf8, 0x82, 61, 9]), [[0x90, 60, 9], [0x90, 61, 9]]);
    // Sysex over two packets, a clock in it, and a timestamp that looks like its end.
    assert_eq!(read(d, &[0x80, 0x80, 0xf0, 1, 2, 3]), [[0u8; 3]; 0]);
    assert_eq!(read(d, &[0x80, 4, 5, 0x80, 0xf8, 6, 0xf7, 0xf7, 0x81, 0x90, 62, 7]), [[0x90, 62, 7]]);
    // Nonsense, and packets cut short.
    for p in [&[][..], &[0x80], &[0x12, 0x90, 1, 2], &[0x80, 0x80], &[0x80, 0x80, 0x90], &[0x80, 0x80, 0x90, 60]] {
        assert_eq!(read(d, p), [[0u8; 3]; 0]);
    }
}

#[test]
fn any_bytes_are_safe() {
    let mut d = Decoder::default();
    let mut x = 1u32;
    for _ in 0..200_000 {
        let mut p = vec![];
        for _ in 0..x >> 28 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            p.push((x >> 23) as u8);
        }
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        for m in read(&mut d, &p) {
            assert!(m[0] >= 0x80 && m[0] < 0xf0 && m[1] < 0x80 && m[2] < 0x80);
        }
    }
}

// ---- a keyboard, and a radio, that aren't there ---------------------------------------------------

struct World {
    on: bool,
    /// In reach, and calling out.
    there: bool,
    answers: bool,
    connected: bool,
    scanning: bool,
    events: broadcast::Sender<CentralEvent>,
    notes: broadcast::Sender<ValueNotification>,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<World>>);

impl std::fmt::Debug for Fake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("fake")
    }
}

type R<T> = btleplug::Result<T>;
type S<T> = Pin<Box<dyn futures::Stream<Item = T> + Send>>;

fn pid() -> PeripheralId {
    // A system's id can't be made, only read.
    #[cfg(target_os = "linux")]
    let id = serde_json::json!({ "object_path": "/org/bluez/hci0/dev_11_22_33_44_55_66" });
    #[cfg(target_os = "macos")]
    let id = serde_json::json!("11111111-2222-3333-4444-555555555555");
    #[cfg(target_os = "windows")]
    let id = serde_json::json!([1, 2, 3, 4, 5, 6]);
    serde_json::from_value(id).unwrap()
}

fn midi_io() -> Characteristic {
    Characteristic {
        uuid: uuid(MIDI_IO),
        service_uuid: uuid(SERVICE),
        properties: CharPropFlags::NOTIFY,
        descriptors: BTreeSet::new(),
    }
}

fn stream<T: Clone + Send + 'static>(rx: broadcast::Receiver<T>) -> S<T> {
    Box::pin(futures::stream::unfold(rx, |mut rx| async { rx.recv().await.ok().map(|x| (x, rx)) }))
}

#[async_trait::async_trait]
impl Peripheral for Fake {
    fn id(&self) -> PeripheralId {
        pid()
    }
    fn address(&self) -> BDAddr {
        BDAddr::default()
    }
    fn mtu(&self) -> u16 {
        23
    }
    async fn properties(&self) -> R<Option<PeripheralProperties>> {
        Ok(Some(PeripheralProperties {
            local_name: Some("Keys".into()),
            services: vec![uuid(SERVICE)],
            ..Default::default()
        }))
    }
    fn services(&self) -> BTreeSet<Service> {
        [Service { uuid: uuid(SERVICE), primary: true, characteristics: [midi_io()].into() }].into()
    }
    async fn is_connected(&self) -> R<bool> {
        Ok(self.0.lock().unwrap().connected)
    }
    async fn connect(&self) -> R<()> {
        let mut w = self.0.lock().unwrap();
        w.connected = w.there && w.answers;
        if w.connected { Ok(()) } else { Err(btleplug::Error::NotConnected) }
    }
    async fn disconnect(&self) -> R<()> {
        self.0.lock().unwrap().connected = false;
        Ok(())
    }
    async fn discover_services(&self) -> R<()> {
        Ok(())
    }
    async fn write(&self, _: &Characteristic, _: &[u8], _: WriteType) -> R<()> {
        Ok(())
    }
    async fn read(&self, _: &Characteristic) -> R<Vec<u8>> {
        Ok(vec![])
    }
    async fn subscribe(&self, _: &Characteristic) -> R<()> {
        Ok(())
    }
    async fn unsubscribe(&self, _: &Characteristic) -> R<()> {
        Ok(())
    }
    async fn notifications(&self) -> R<S<ValueNotification>> {
        Ok(stream(self.0.lock().unwrap().notes.subscribe()))
    }
    async fn write_descriptor(&self, _: &Descriptor, _: &[u8]) -> R<()> {
        Ok(())
    }
    async fn read_descriptor(&self, _: &Descriptor) -> R<Vec<u8>> {
        Ok(vec![])
    }
}

#[async_trait::async_trait]
impl Central for Fake {
    type Peripheral = Fake;
    async fn events(&self) -> R<S<CentralEvent>> {
        Ok(stream(self.0.lock().unwrap().events.subscribe()))
    }
    async fn start_scan(&self, f: ScanFilter) -> R<()> {
        assert_eq!(f.services, [uuid(SERVICE)]);
        self.0.lock().unwrap().scanning = true;
        Ok(())
    }
    async fn stop_scan(&self) -> R<()> {
        self.0.lock().unwrap().scanning = false;
        Ok(())
    }
    async fn peripherals(&self) -> R<Vec<Fake>> {
        let w = self.0.lock().unwrap();
        Ok(if w.there && w.scanning { vec![self.clone()] } else { vec![] })
    }
    async fn peripheral(&self, _: &PeripheralId) -> R<Fake> {
        Ok(self.clone())
    }
    async fn add_peripheral(&self, _: &PeripheralId) -> R<Fake> {
        Ok(self.clone())
    }
    async fn clear_peripherals(&self) -> R<()> {
        Ok(())
    }
    async fn adapter_info(&self) -> R<String> {
        Ok("fake".into())
    }
    async fn adapter_state(&self) -> R<CentralState> {
        Ok(if self.0.lock().unwrap().on { CentralState::PoweredOn } else { CentralState::PoweredOff })
    }
}

struct Room {
    world: Fake,
    ask: UnboundedSender<Ask>,
    say: mpsc::Receiver<Say>,
    state: State,
    found: Vec<Found>,
    failed: u32,
    connected: u32,
}

impl Room {
    fn new(on: bool) -> (Room, impl Future<Output = ()>) {
        let world = Fake(Arc::new(Mutex::new(World {
            on,
            there: true,
            answers: true,
            connected: false,
            scanning: false,
            events: broadcast::channel(16).0,
            notes: broadcast::channel(16).0,
        })));
        let (ask, asked) = unbounded_channel();
        let (tx, say) = mpsc::channel();
        let work = run(world.clone(), asked, tx);
        (Room { world, ask, say, state: State::Idle, found: vec![], failed: 0, connected: 0 }, work)
    }

    /// Let a few seconds go by (the clock is the test's own).
    async fn wait(&mut self) {
        tokio::time::sleep(Duration::from_secs(5)).await;
        for s in self.say.try_iter() {
            match s {
                Say::State(s) => self.state = s,
                Say::Found(f) => self.found = f,
                Say::Failed(_) => self.failed += 1,
                Say::Connected(_) => self.connected += 1,
            }
        }
    }

    fn with(&self, f: impl FnOnce(&mut World)) {
        f(&mut self.world.0.lock().unwrap())
    }

    fn ask(&self, a: Ask) {
        assert!(self.ask.send(a).is_ok());
    }

    fn play(&self, packet: &[u8]) {
        let n = ValueNotification { uuid: uuid(MIDI_IO), service_uuid: uuid(SERVICE), value: packet.to_vec() };
        let _ = self.world.0.lock().unwrap().notes.send(n);
    }
}

fn pipes() -> (Pipes, impl FnMut() -> Vec<[u8; 3]>) {
    let (a, mut heard) = rtrb::RingBuffer::new(64);
    let (b, mut seen) = rtrb::RingBuffer::new(64);
    let all = move || {
        let v: Vec<[u8; 3]> = std::iter::from_fn(|| heard.pop().ok()).map(|m: [u8; 4]| [m[0], m[1], m[2]]).collect();
        let w: Vec<[u8; 3]> = std::iter::from_fn(|| seen.pop().ok()).collect();
        assert_eq!(v, w);
        v
    };
    (Pipes(a, b), all)
}

fn story<F: Future<Output = ()>>(on: bool, f: impl FnOnce(Room) -> F) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap();
    rt.block_on(async {
        let (room, work) = Room::new(on);
        // The radio's work ends when the window has let go of it.
        tokio::join!(work, f(room));
    });
}

fn keys() -> Found {
    Found { id: pid().to_string(), name: "Keys".into() }
}

#[test]
fn found_played_lost_and_back() {
    story(true, |mut r| async move {
        r.wait().await;
        assert!(!r.world.0.lock().unwrap().scanning, "nothing is looked for until it's wanted");
        r.ask(Ask::Look);
        r.wait().await;
        assert_eq!((&r.state, &r.found[..]), (&State::Looking, &[keys()][..]));

        let (p, mut heard) = pipes();
        r.ask(Ask::Connect { device: keys(), known: false, pipes: p });
        r.wait().await;
        assert_eq!((&r.state, r.connected), (&State::On("Keys".into()), 1));
        assert!(!r.world.0.lock().unwrap().scanning, "no looking while playing");
        r.play(&[0x80, 0x80, 0x90, 60, 100, 0x80, 0x90, 64, 100, 0x80, 0x80, 60, 0]);
        r.wait().await;
        assert_eq!(heard(), [[0x90, 60, 100], [0x90, 64, 100], [0x80, 60, 0]]);

        // It's switched off with a note held: the note ends.
        r.with(|w| {
            (w.there, w.connected) = (false, false);
            let _ = w.events.send(CentralEvent::DeviceDisconnected(pid()));
        });
        r.wait().await;
        assert_eq!(heard(), [[0x80, 64, 0]]);
        assert_eq!(r.state, State::Waiting("Keys".into()));

        // And back, by itself, into the same pipes.
        r.with(|w| w.there = true);
        r.wait().await;
        assert_eq!(r.state, State::On("Keys".into()));
        r.play(&[0x80, 0x80, 0x90, 72, 1]);
        r.wait().await;
        assert_eq!(heard(), [[0x90, 72, 1]]);

        // The sound output is opened again: still connected, and heard in the new place.
        let (p, mut heard_now) = pipes();
        r.ask(Ask::Pipes(p));
        r.wait().await;
        r.play(&[0x80, 0x80, 0x90, 74, 1]);
        r.wait().await;
        assert_eq!((&r.state, heard_now()), (&State::On("Keys".into()), vec![[0x90, 74, 1]]));

        r.ask(Ask::Leave);
        r.wait().await;
        assert_eq!((&r.state, heard_now()), (&State::Idle, vec![[0x80, 74, 0]]));
        assert!(!r.world.0.lock().unwrap().connected);
    });
}

#[test]
fn one_that_does_not_answer() {
    story(true, |mut r| async move {
        r.with(|w| w.answers = false);
        r.ask(Ask::Look);
        r.wait().await;
        let (p, _) = pipes();
        r.ask(Ask::Connect { device: keys(), known: false, pipes: p });
        r.wait().await;
        assert_eq!((&r.state, r.failed), (&State::Looking, 1), "said, and still looking");
    });
}

#[test]
fn last_times_keyboard_with_bluetooth_off() {
    story(false, |mut r| async move {
        let (p, _) = pipes();
        r.ask(Ask::Connect { device: keys(), known: true, pipes: p });
        r.wait().await;
        assert_eq!(r.state, State::Off);
        r.with(|w| w.on = true);
        r.wait().await;
        assert_eq!(r.state, State::On("Keys".into()));
        // Off again, while it plays.
        r.with(|w| (w.on, w.connected) = (false, false));
        r.wait().await;
        assert_eq!(r.state, State::Off);
    });
}
