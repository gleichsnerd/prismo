// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Plugins in a process of their own: a plugin that crashes takes only its process down. Prismo
//! hears silence from it for a moment, starts it again, gives it back its last state, and plays
//! on.
//!
//! The plugin runs in `prismo --plugin-host`, a child process. The two share a block of memory
//! (a mapped file): each audio block, the player writes the block's events and input there, bumps
//! a counter, and waits (spinning, a few milliseconds at most) for the child to bump its own
//! after writing the output. Everything else (parameters, state, the window) goes over the
//! child's stdin and stdout as lines, `@@ ` before each of the child's (a plugin printing to
//! stdout can't confuse them).
//!
//! In the child, one thread plays and the main one does the rest, so a window being dragged never
//! holds up the sound. Its window is embedded in one of Prismo's where the window system allows
//! it (X11, by window id); on macOS the child opens one of its own (see `mac_window`). On
//! Windows the plugin is played from its knobs.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;

use crate::clap_host::{Info, Param};
use crate::instrument::Expression;
use crate::model::Ctl;
use crate::wire::{NOTES, Now, OUTS, Offers, Wire};

/// The longest block that crosses (the player cuts longer ones).
pub const MAX: usize = 2048;
const EVENTS: usize = 512;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Ev {
    /// 0 note on, 1 note off, 2 parameter, 3 all notes off, 4 a controller (`index`: its
    /// number, 128 pressure, 129 the pitch wheel), 5 one note's bend, 6 pressure, 7 slide.
    kind: u32,
    key: u32,
    index: u32,
    value: f32,
}

/// The shared block.
#[repr(C)]
struct Shm {
    req: AtomicU64,
    done: AtomicU64,
    frames: AtomicU32,
    /// 0: render (an instrument), 1: process the input in place (an effect).
    mode: AtomicU32,
    events: AtomicU32,
    /// Set when a window of the child's own is closed there.
    closed: AtomicU32,
    ev: [Ev; EVENTS],
    /// How the audio thread is scheduled, for the child's to be the same.
    priority: AtomicU64,
    /// Where the song is.
    now: Now,
    /// The notes it made: `index` is the frame.
    made: AtomicU32,
    notes: [Ev; NOTES],
    input: [f32; 2 * MAX],
    output: [f32; 2 * MAX],
    /// Its other outputs
    outs: [[f32; 2 * MAX]; OUTS],
}

struct Map {
    map: memmap2::MmapMut,
    file: PathBuf,
}
unsafe impl Send for Map {}
unsafe impl Sync for Map {}

impl Map {
    fn create() -> std::io::Result<Map> {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = if Path::new("/dev/shm").is_dir() { PathBuf::from("/dev/shm") } else { std::env::temp_dir() };
        let file = dir.join(format!("prismo-{}-{}.shm", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&file)?;
        f.set_len(std::mem::size_of::<Shm>() as u64)?;
        let map = unsafe { memmap2::MmapMut::map_mut(&f)? };
        Ok(Map { map, file })
    }
    fn open(file: &Path) -> std::io::Result<Map> {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(file)?;
        let map = unsafe { memmap2::MmapMut::map_mut(&f)? };
        Ok(Map { map, file: file.to_path_buf() })
    }
    #[allow(clippy::mut_from_ref)]
    fn shm(&self) -> &mut Shm {
        unsafe { &mut *(self.map.as_ptr() as *mut Shm) }
    }
}

// ---- which plugins run on their own -----------------------------------------------------------

static ON: AtomicBool = AtomicBool::new(false);
static EXE: OnceLock<PathBuf> = OnceLock::new();

/// Shared blocks a Prismo that's no longer running left behind (it was killed), cleared away.
pub fn tidy() {
    let dir = if Path::new("/dev/shm").is_dir() { PathBuf::from("/dev/shm") } else { std::env::temp_dir() };
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) =
            name.strip_prefix("prismo-").and_then(|r| r.split('-').next()).and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        if name.ends_with(".shm") && !Path::new(&format!("/proc/{pid}")).exists() && cfg!(target_os = "linux") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Whether plugins load in a process of their own.
pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}
pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
/// The program that hosts them (Prismo itself, unless a test says otherwise).
pub fn set_exe(p: PathBuf) {
    let _ = EXE.set(p);
}
fn exe() -> Option<PathBuf> {
    EXE.get().cloned().or_else(|| std::env::current_exe().ok())
}

// ---- the parent's side ---------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize)]
struct Hello {
    info: Info,
    params: Vec<Param>,
    offers: Offers,
    latency: u32,
    gui: Option<(String, bool)>,
}

struct Proc {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

/// What both ends share: the memory, and whether the child is gone.
struct Shared {
    map: Map,
    dead: AtomicBool,
    /// How many times its process has started (the player sends its values again on a change).
    epoch: AtomicU32,
}

impl Drop for Shared {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.map.file);
    }
}

/// The UI thread's end: the child process, and talking to it.
pub struct Instance {
    shared: Arc<Shared>,
    proc: Mutex<Option<Proc>>,
    pub info: Info,
    pub params: Vec<Param>,
    pub offers: Offers,
    path: PathBuf,
    id: String,
    rate: f64,
    gui: Option<(String, bool)>,
    /// The state to give it back if it starts again.
    last_state: Mutex<Option<Vec<u8>>>,
    last_save: Mutex<Instant>,
    last_moves: Mutex<Instant>,
    /// Times it has been started again since last asked.
    restarts: AtomicU32,
    /// The open window: inside this one of ours, or (None) its process's own.
    window: Mutex<Option<Option<usize>>>,
}

/// The audio thread's end.
pub struct Processor {
    shared: Arc<Shared>,
    events: Vec<Ev>,
    last: Vec<f32>,
    ids: Vec<u32>,
    latency: u32,
    rate: f64,
    epoch: u32,
    /// It hasn't answered since then.
    late: Option<Instant>,
    /// The audio thread's, once it has played.
    priority: Option<u64>,
    wire: Wire,
}

/// How long a plugin can go without answering before it's started again.
const STUCK: Duration = Duration::from_secs(2);

fn spawn(path: &Path, id: &str, rate: f64, shm: &Path) -> Result<(Proc, Hello), String> {
    let exe = exe().ok_or("can't find Prismo to host the plugin")?;
    let mut child = Command::new(exe)
        .arg("--plugin-host")
        .arg(path)
        .arg(id)
        .arg(rate.to_string())
        .arg(shm)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("can't start its process: {e}"))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = BufReader::new(child.stdout.take().ok_or("no stdout")?);
    let mut p = Proc { child, stdin, stdout };
    let line = read(&mut p).ok_or("its process stopped before it started")?;
    if let Some(e) = line.strip_prefix("error ") {
        return Err(e.to_string());
    }
    let hello: Hello =
        serde_json::from_str(line.strip_prefix("hello ").ok_or("a strange answer")?).map_err(|e| e.to_string())?;
    Ok((p, hello))
}

/// The line that asks for its window.
fn gui_line(parent: Option<usize>) -> String {
    match parent {
        Some(w) => format!("gui {w}"),
        None => "gui own".into(),
    }
}

/// The child's next line of ours (others are the plugin's own talk).
fn read(p: &mut Proc) -> Option<String> {
    loop {
        let mut l = String::new();
        if p.stdout.read_line(&mut l).ok()? == 0 {
            return None;
        }
        if let Some(x) = l.trim_end().strip_prefix("@@ ") {
            return Some(x.to_string());
        }
    }
}

/// Load a plugin in a process of its own.
pub fn load(path: &Path, id: &str, rate: f64, max_block: usize) -> Result<(Instance, Processor), String> {
    let map = Map::create().map_err(|e| e.to_string())?;
    let (proc, hello) = spawn(path, id, rate, &map.file)?;
    let shared = Arc::new(Shared { map, dead: AtomicBool::new(false), epoch: AtomicU32::new(0) });
    let ids = hello.params.iter().map(|p| p.id).collect();
    let last = hello.params.iter().map(|p| p.spec.def).collect();
    let inst = Instance {
        shared: shared.clone(),
        proc: Mutex::new(Some(proc)),
        info: hello.info.clone(),
        params: hello.params.clone(),
        offers: hello.offers.clone(),
        path: path.to_path_buf(),
        id: id.to_string(),
        rate,
        gui: hello.gui.clone(),
        last_state: Mutex::new(None),
        last_save: Mutex::new(Instant::now()),
        last_moves: Mutex::new(Instant::now()),
        restarts: AtomicU32::new(0),
        window: Mutex::new(None),
    };
    let p = Processor {
        shared,
        events: Vec::with_capacity(EVENTS),
        last,
        ids,
        latency: hello.latency,
        rate,
        epoch: 0,
        late: None,
        priority: None,
        wire: Wire::new(hello.offers.outs.len(), max_block),
    };
    Ok((inst, p))
}

impl Instance {
    /// Ask the child something; its answer.
    fn ask(&self, line: &str) -> Option<String> {
        let mut g = self.proc.lock().ok()?;
        let p = g.as_mut()?;
        writeln!(p.stdin, "{line}").ok()?;
        p.stdin.flush().ok()?;
        read(p)
    }

    pub fn value(&self, id: u32) -> Option<f32> {
        self.ask(&format!("value {id}"))?.strip_prefix("value ")?.parse().ok()
    }
    pub fn text(&self, id: u32, v: f64) -> Option<String> {
        self.ask(&format!("text {id} {v}"))?.strip_prefix("text ").map(String::from)
    }
    pub fn save(&self) -> Option<Vec<u8>> {
        let a = self.ask("save")?;
        let b = base64::engine::general_purpose::STANDARD.decode(a.strip_prefix("state ")?).ok()?;
        *self.last_state.lock().unwrap() = Some(b.clone());
        Some(b)
    }
    pub fn load_state(&self, data: &[u8]) -> bool {
        *self.last_state.lock().unwrap() = Some(data.to_vec());
        let b = base64::engine::general_purpose::STANDARD.encode(data);
        self.ask(&format!("load {b}")).as_deref() == Some("ok")
    }
    pub fn take_dirty(&self) -> bool {
        false
    }
    /// Controls moved in its window, once let go of. It's asked now and then, while there's a window.
    pub fn take_moves(&self) -> Vec<(u32, f32)> {
        let mut asked = self.last_moves.lock().unwrap();
        if self.window.lock().unwrap().is_none() || asked.elapsed() < Duration::from_millis(250) {
            return vec![];
        }
        *asked = Instant::now();
        let a = self.ask("moves");
        a.as_deref().and_then(|a| serde_json::from_str(a.strip_prefix("moves ")?).ok()).unwrap_or_default()
    }
    /// Its process's id, while it runs.
    pub fn pid(&self) -> Option<u32> {
        self.proc.lock().ok()?.as_ref().map(|p| p.child.id())
    }

    /// How many times it was started again (after crashing) since last asked.
    pub fn take_restarts(&self) -> u32 {
        self.restarts.swap(0, Ordering::Relaxed)
    }

    /// UI-thread chores: keep its state at hand, and if its process has gone, start it again.
    pub fn idle(&self) {
        let gone = {
            let mut g = self.proc.lock().unwrap();
            match g.as_mut() {
                Some(p) => !matches!(p.child.try_wait(), Ok(None)) || self.shared.dead.load(Ordering::Relaxed),
                None => true,
            }
        };
        if gone {
            self.restart();
            return;
        }
        let due = self.last_save.lock().unwrap().elapsed() > Duration::from_secs(3);
        if due {
            *self.last_save.lock().unwrap() = Instant::now();
            let _ = self.save();
        }
    }

    /// Start its process again, at its last state, its window back where it was.
    pub fn restart(&self) {
        let mut g = self.proc.lock().unwrap();
        if let Some(mut old) = g.take() {
            let _ = old.child.kill();
            let _ = old.child.wait();
        }
        let shm = self.shared.map.shm();
        shm.events.store(0, Ordering::Relaxed);
        let Ok((p, _)) = spawn(&self.path, &self.id, self.rate, &self.shared.map.file) else { return };
        *g = Some(p);
        drop(g);
        if let Some(s) = self.last_state.lock().unwrap().clone() {
            let b = base64::engine::general_purpose::STANDARD.encode(&s);
            let _ = self.ask(&format!("load {b}"));
        }
        shm.closed.store(0, Ordering::Relaxed);
        let window = *self.window.lock().unwrap();
        if let Some(w) = window {
            let _ = self.ask(&gui_line(w));
        }
        self.shared.epoch.fetch_add(1, Ordering::Relaxed);
        self.shared.dead.store(false, Ordering::Relaxed);
        self.restarts.fetch_add(1, Ordering::Relaxed);
    }

    /// Its window: embedded where the window system allows one process's window in another's, or
    /// (true) its process's own.
    pub fn gui(&self) -> Option<(&'static std::ffi::CStr, bool)> {
        let (api, floating) = self.gui.as_ref()?;
        match api.as_str() {
            "x11" if !floating => Some((c"x11", false)),
            "cocoa" => Some((c"cocoa", true)),
            _ => None,
        }
    }
    pub fn open_gui(&self, parent: Option<usize>) -> Result<(u32, u32), String> {
        if parent.is_none() && !self.gui().is_some_and(|(_, own)| own) {
            return Err("it needs a window to live in".into());
        }
        self.shared.map.shm().closed.store(0, Ordering::Relaxed);
        let a = self.ask(&gui_line(parent)).ok_or("its process is gone")?;
        let size = a.strip_prefix("size ").ok_or_else(|| a.strip_prefix("err ").unwrap_or(&a).to_string())?;
        *self.window.lock().unwrap() = Some(parent);
        let mut it = size.split(' ');
        let w: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(400);
        let h: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(300);
        Ok((w, h))
    }
    pub fn close_gui(&self) {
        if self.window.lock().unwrap().take().is_some() {
            let _ = self.ask("close");
        }
    }
    pub fn gui_requests(&self) -> (Option<(u32, u32)>, bool) {
        // Closed over there: it isn't opened again if the process restarts.
        let closed = self.shared.map.shm().closed.swap(0, Ordering::Relaxed) != 0;
        if closed {
            *self.window.lock().unwrap() = None;
        }
        (None, closed)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if let Some(mut p) = self.proc.lock().unwrap().take() {
            let _ = writeln!(p.stdin, "quit");
            let _ = p.stdin.flush();
            let deadline = Instant::now() + Duration::from_millis(500);
            while Instant::now() < deadline && matches!(p.child.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = p.child.kill();
            let _ = p.child.wait();
        }
    }
}

impl Processor {
    fn push(&mut self, e: Ev) {
        if self.events.len() < EVENTS {
            self.events.push(e);
        }
    }
    pub fn note_on(&mut self, key: u8, velocity: f32) {
        self.push(Ev { kind: 0, key: key as u32, index: 0, value: velocity });
    }
    pub fn note_off(&mut self, key: u8) {
        self.push(Ev { kind: 1, key: key as u32, index: 0, value: 0.0 });
    }
    pub fn control(&mut self, ctl: Ctl, v: f32) {
        let index = match ctl {
            Ctl::Cc(n) => n as u32,
            Ctl::Pressure => 128,
            Ctl::Bend => 129,
        };
        self.push(Ev { kind: 4, key: 0, index, value: v });
    }
    pub fn expression(&mut self, key: u8, what: Expression, v: f32) {
        self.push(Ev { kind: 5 + what as u32, key: key as u32, index: 0, value: v });
    }
    pub fn all_notes_off(&mut self) {
        self.push(Ev { kind: 3, ..Ev::default() });
    }
    pub fn set_param(&mut self, index: usize, value: f32) {
        if let Some(l) = self.last.get_mut(index) {
            *l = value;
        }
        self.push(Ev { kind: 2, key: 0, index: index as u32, value });
    }
    pub fn set_params(&mut self, values: &[f32]) {
        for (i, v) in values.iter().enumerate().take(self.ids.len()) {
            if self.last.get(i).is_some_and(|l| l != v) {
                self.set_param(i, *v);
            }
        }
    }
    pub fn ids(&self) -> &[u32] {
        &self.ids
    }
    pub fn latency(&self) -> u32 {
        self.latency
    }

    /// One block across: false if the child didn't answer (gone, or too slow).
    fn run(&mut self, n: usize, mode: u32) -> bool {
        let shm = self.shared.map.shm();
        if self.shared.dead.load(Ordering::Relaxed) {
            self.events.clear();
            return false;
        }
        // Started again: it has its last saved state; the values set here since go again.
        let epoch = self.shared.epoch.load(Ordering::Relaxed);
        if epoch != self.epoch {
            self.epoch = epoch;
            let mut again: Vec<Ev> =
                self.last.iter().enumerate().map(|(i, v)| Ev { kind: 2, key: 0, index: i as u32, value: *v }).collect();
            again.truncate(EVENTS.saturating_sub(self.events.len()));
            again.append(&mut self.events);
            self.events = again;
            self.late = None;
        }
        if let Some(since) = self.late {
            // A slow answer isn't a crash: silence until it comes, and what's been played since
            // is kept for it. After a good while of nothing, it's stuck.
            if shm.done.load(Ordering::Acquire) != shm.req.load(Ordering::Relaxed) {
                if since.elapsed() > STUCK {
                    self.shared.dead.store(true, Ordering::Relaxed);
                }
                self.wire.at += n;
                return false;
            }
            self.late = None;
        }
        let k = self.events.len().min(EVENTS);
        shm.ev[..k].copy_from_slice(&self.events[..k]);
        self.events.clear();
        shm.events.store(k as u32, Ordering::Relaxed);
        shm.frames.store(n as u32, Ordering::Relaxed);
        shm.mode.store(mode, Ordering::Relaxed);
        shm.now = self.wire.here();
        // Asked for once: which thread it is doesn't change what that is.
        if self.priority.is_none() {
            let p = crate::cores::own_priority();
            self.priority = Some(p);
            shm.priority.store(p, Ordering::Relaxed);
        }
        let want = shm.req.load(Ordering::Relaxed) + 1;
        shm.req.store(want, Ordering::Release);
        // As long as the block lasts, and a little more: then this one goes without.
        let budget = Duration::from_secs_f64((n as f64 / self.rate) * 4.0).max(Duration::from_millis(30));
        let start = Instant::now();
        let mut spins = 0u32;
        while shm.done.load(Ordering::Acquire) != want {
            spins += 1;
            if spins < 4096 {
                std::hint::spin_loop();
                continue;
            }
            // Each of these can take milliseconds on a busy computer: the time's looked at
            // every time, and after the first few the processor's truly let go of.
            let waited = start.elapsed();
            if waited < Duration::from_millis(1) {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_micros(100));
            }
            if waited > budget {
                self.late = Some(start);
                self.wire.at += n;
                return false;
            }
        }
        let at = self.wire.at;
        for (to, from) in self.wire.outs.iter_mut().zip(&shm.outs) {
            let end = (2 * (at + n)).min(to.len());
            let to = &mut to[(2 * at).min(end)..end];
            to.copy_from_slice(&from[..to.len()]);
        }
        let made = (shm.made.load(Ordering::Relaxed) as usize).min(NOTES);
        for e in &shm.notes[..made] {
            self.wire.note(e.index, e.kind == 0, e.key as i16, e.value);
        }
        self.wire.at += n;
        true
    }

    pub fn wire(&mut self) -> &mut Wire {
        &mut self.wire
    }
    pub fn wired(&self) -> &Wire {
        &self.wire
    }

    pub fn process(&mut self, _input: Option<&[f32]>, out: &mut [f32], frames: usize, add: bool) {
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(MAX);
            let ok = self.run(n, 0);
            let shm = self.shared.map.shm();
            let o = &mut out[2 * done..2 * (done + n)];
            if ok {
                if add {
                    for (a, b) in o.iter_mut().zip(&shm.output[..2 * n]) {
                        *a += b;
                    }
                } else {
                    o.copy_from_slice(&shm.output[..2 * n]);
                }
            } else if !add {
                o.fill(0.0);
            }
            done += n;
        }
    }

    pub fn process_in_place(&mut self, io: &mut [f32], frames: usize) {
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(MAX);
            self.shared.map.shm().input[..2 * n].copy_from_slice(&io[2 * done..2 * (done + n)]);
            // A gone effect passes its input through.
            if self.run(n, 1) {
                io[2 * done..2 * (done + n)].copy_from_slice(&self.shared.map.shm().output[..2 * n]);
            }
            done += n;
        }
    }
}

// ---- the child's side ----------------------------------------------------------------------------

/// `prismo --plugin-host PATH ID RATE SHM`: host one plugin for the parent.
pub fn host_main(args: &[String]) -> ! {
    let (Some(path), Some(id), Some(rate), Some(shm)) = (args.first(), args.get(1), args.get(2), args.get(3)) else {
        say("error usage: --plugin-host PATH ID RATE SHM");
        std::process::exit(2);
    };
    let rate: f64 = rate.parse().unwrap_or(48000.0);
    crate::clap_host::set_main_thread();
    let map = match Map::open(Path::new(shm)) {
        Ok(m) => m,
        Err(e) => {
            say(&format!("error {e}"));
            std::process::exit(1);
        }
    };
    let (inst, mut proc) = match crate::clap_host::load_direct(Path::new(path), id, rate, MAX) {
        Ok(x) => x,
        Err(e) => {
            say(&format!("error {e}"));
            std::process::exit(1);
        }
    };
    let gui = inst.gui().map(|(api, floating)| (api.to_string_lossy().into_owned(), floating));
    let hello = Hello {
        info: inst.info.clone(),
        params: inst.params.clone(),
        offers: inst.offers.clone(),
        latency: proc.latency(),
        gui,
    };
    // Start where the parent is (a restart joins a running count). That's looked at before it's
    // told this is ready: what it asks from then on is all to be played.
    let last = map.shm().req.load(Ordering::Acquire);
    map.shm().done.store(last, Ordering::Release);
    say(&format!("hello {}", serde_json::to_string(&hello).unwrap_or_default()));

    // Commands, read on their own thread.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines() {
            match l {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    // The playing, on a thread of its own.
    let map = Arc::new(map);
    let stop = Arc::new(AtomicBool::new(false));
    let player = {
        let (map, stop) = (map.clone(), stop.clone());
        std::thread::spawn(move || serve(map.shm(), &mut proc, last, &stop))
    };
    let mut host = Host { inst, map, stop, player: Some(player), own: Own::default() };

    #[cfg(target_os = "macos")]
    crate::mac_window::run(&mut || {
        while let Some(c) = host.next(&rx, Duration::ZERO) {
            host.command(&c);
        }
        host.chores();
        host.own.used
    });
    #[cfg(not(target_os = "macos"))]
    loop {
        let from = Instant::now();
        while let Some(c) = host.next(&rx, Duration::from_millis(10).saturating_sub(from.elapsed())) {
            host.command(&c);
        }
        host.chores();
    }
}

/// Play blocks as the parent asks for them, until `stop`.
fn serve(shm: &mut Shm, proc: &mut crate::clap_host::Processor, mut last: u64, stop: &AtomicBool) {
    let mut quiet = 0u32;
    let mut out = vec![0f32; 2 * MAX];
    let mut priority = 0;
    while !stop.load(Ordering::Relaxed) {
        let req = shm.req.load(Ordering::Acquire);
        if req == last {
            quiet = quiet.saturating_add(1);
            if quiet < 20000 {
                std::hint::spin_loop();
            } else {
                std::thread::sleep(Duration::from_micros(200));
            }
            continue;
        }
        let p = shm.priority.load(Ordering::Relaxed);
        if p != priority {
            crate::cores::follow(p);
            priority = p;
        }
        let n = (shm.frames.load(Ordering::Relaxed) as usize).min(MAX);
        proc.begin(shm.now);
        let k = (shm.events.load(Ordering::Relaxed) as usize).min(EVENTS);
        for e in &shm.ev[..k] {
            match e.kind {
                0 => proc.note_on(e.key as u8, e.value),
                1 => proc.note_off(e.key as u8),
                2 => proc.set_param(e.index as usize, e.value),
                4 => proc.control(
                    match e.index {
                        128 => Ctl::Pressure,
                        129 => Ctl::Bend,
                        n => Ctl::Cc(n as u8),
                    },
                    e.value,
                ),
                5 => proc.expression(e.key as u8, Expression::Bend, e.value),
                6 => proc.expression(e.key as u8, Expression::Pressure, e.value),
                7 => proc.expression(e.key as u8, Expression::Slide, e.value),
                _ => proc.all_notes_off(),
            }
        }
        if shm.mode.load(Ordering::Relaxed) == 1 {
            out[..2 * n].copy_from_slice(&shm.input[..2 * n]);
            proc.process_in_place(&mut out[..2 * n], n);
        } else {
            proc.process(None, &mut out[..2 * n], n, false);
        }
        shm.output[..2 * n].copy_from_slice(&out[..2 * n]);
        let wire = proc.wire();
        for (to, from) in shm.outs.iter_mut().zip(&wire.outs) {
            to[..2 * n].copy_from_slice(&from[..2 * n]);
        }
        for (to, e) in shm.notes.iter_mut().zip(&wire.notes) {
            *to = Ev { kind: !e.on as u32, key: e.key as u32, index: e.frame, value: e.velocity };
        }
        shm.made.store(wire.notes.len().min(NOTES) as u32, Ordering::Relaxed);
        shm.done.store(req, Ordering::Release);
        last = req;
        quiet = 0;
    }
}

/// A window of the child's own.
#[derive(Default)]
struct Own {
    /// There has been one.
    #[cfg(target_os = "macos")]
    used: bool,
    #[cfg(target_os = "macos")]
    window: Option<crate::mac_window::Window>,
}

/// The child's main thread: the parent's questions, the plugin's chores, its window.
struct Host {
    inst: crate::clap_host::Instance,
    /// To say its own window was closed.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    map: Arc<Map>,
    stop: Arc<AtomicBool>,
    player: Option<std::thread::JoinHandle<()>>,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    own: Own,
}

fn say(s: &str) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "@@ {s}");
    let _ = o.flush();
}

impl Host {
    /// The parent's next line, if one comes in time.
    fn next(&mut self, rx: &std::sync::mpsc::Receiver<String>, wait: Duration) -> Option<String> {
        use std::sync::mpsc::RecvTimeoutError::*;
        match rx.recv_timeout(wait) {
            Ok(c) => Some(c),
            Err(Timeout) => None,
            // The parent is gone.
            Err(Disconnected) => self.quit(),
        }
    }

    fn quit(&mut self) -> ! {
        // The plugin isn't left playing while its library is taken down.
        self.stop.store(true, Ordering::Relaxed);
        if let Some(p) = self.player.take() {
            let _ = p.join();
        }
        std::process::exit(0)
    }

    fn chores(&mut self) {
        self.inst.idle();
        #[cfg(target_os = "macos")]
        self.window_chores();
    }

    /// What the plugin's window asks for, and whether it's been closed.
    #[cfg(target_os = "macos")]
    fn window_chores(&mut self) {
        if !self.own.used {
            return;
        }
        let (resize, mut closed) = self.inst.gui_requests();
        if let Some(w) = &self.own.window {
            if let Some((a, b)) = resize {
                w.resize(a, b);
            }
            closed |= w.closed();
        }
        if closed {
            self.close();
            self.map.shm().closed.store(1, Ordering::Relaxed);
        }
    }

    /// Open the plugin's window in one of this process's own (or let it open its own).
    #[cfg(target_os = "macos")]
    fn open_own(&mut self) -> Result<(u32, u32), String> {
        self.own.used = true;
        if let Some(w) = &self.own.window {
            w.show();
            return Ok((0, 0));
        }
        let w = crate::mac_window::Window::new(&self.inst.info.name).ok_or("there's no screen to open it on")?;
        if self.inst.gui().is_some_and(|(_, floating)| floating) {
            return self.inst.open_gui(None);
        }
        let size = self.inst.open_gui(Some(w.view()))?;
        w.resize(size.0, size.1);
        w.center();
        w.show();
        self.own.window = Some(w);
        Ok(size)
    }
    #[cfg(not(target_os = "macos"))]
    fn open_own(&mut self) -> Result<(u32, u32), String> {
        Err("it needs a window to live in".into())
    }

    fn close(&mut self) {
        self.inst.close_gui();
        #[cfg(target_os = "macos")]
        {
            self.own.window = None;
        }
    }

    fn command(&mut self, cmd: &str) {
        use base64::engine::general_purpose::STANDARD;
        let mut w = cmd.splitn(3, ' ');
        match w.next().unwrap_or("") {
            "value" => {
                let v = w.next().and_then(|x| x.parse().ok()).and_then(|i| self.inst.value(i));
                say(&format!("value {}", v.map(|v| v.to_string()).unwrap_or("none".into())));
            }
            "text" => {
                let i = w.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                let v = w.next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
                say(&format!("text {}", self.inst.text(i, v).unwrap_or_default()));
            }
            "save" => say(&format!("state {}", STANDARD.encode(self.inst.save().unwrap_or_default()))),
            "load" => {
                let state = w.next().and_then(|b| STANDARD.decode(b).ok());
                say(if state.is_some_and(|b| self.inst.load_state(&b)) { "ok" } else { "err" });
            }
            "moves" => say(&format!("moves {}", serde_json::to_string(&self.inst.take_moves()).unwrap_or_default())),
            "gui" => {
                let size = match w.next() {
                    Some("own") => self.open_own(),
                    x => self.inst.open_gui(x.and_then(|x| x.parse::<usize>().ok())),
                };
                match size {
                    Ok((a, b)) => say(&format!("size {a} {b}")),
                    Err(e) => say(&format!("err {e}")),
                }
            }
            "close" => {
                self.close();
                say("ok");
            }
            "quit" => self.quit(),
            _ => say("err what?"),
        }
    }
}
