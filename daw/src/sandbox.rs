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
//! Windows of plugins in their own process are embedded by window id where the window system
//! allows it (X11); elsewhere the plugin is played from its knobs.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;

use crate::clap_host::{Info, Param};

/// The longest block that crosses (the player cuts longer ones).
pub const MAX: usize = 2048;
const EVENTS: usize = 512;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Ev {
    /// 0 note on, 1 note off, 2 parameter, 3 all notes off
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
    /// 0: render (an instrument), 1: process the input in place (an effect)
    mode: AtomicU32,
    events: AtomicU32,
    _pad: u32,
    ev: [Ev; EVENTS],
    input: [f32; 2 * MAX],
    output: [f32; 2 * MAX],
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
        let Some(pid) = name.strip_prefix("prismo-").and_then(|r| r.split('-').next()).and_then(|p| p.parse::<u32>().ok())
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
    /// how many times its process has started (the player sends its values again on a change)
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
    path: PathBuf,
    id: String,
    rate: f64,
    gui: Option<(String, bool)>,
    /// the state to give it back if it starts again
    last_state: Mutex<Option<Vec<u8>>>,
    last_save: Mutex<Instant>,
    /// times it has been started again since last asked
    restarts: AtomicU32,
    parent_window: Mutex<Option<usize>>,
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
}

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
    let hello: Hello = serde_json::from_str(line.strip_prefix("hello ").ok_or("a strange answer")?)
        .map_err(|e| e.to_string())?;
    Ok((p, hello))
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
pub fn load(path: &Path, id: &str, rate: f64, _max_block: usize) -> Result<(Instance, Processor), String> {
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
        path: path.to_path_buf(),
        id: id.to_string(),
        rate,
        gui: hello.gui.clone(),
        last_state: Mutex::new(None),
        last_save: Mutex::new(Instant::now()),
        restarts: AtomicU32::new(0),
        parent_window: Mutex::new(None),
    };
    let p = Processor { shared, events: Vec::with_capacity(EVENTS), last, ids, latency: hello.latency, rate, epoch: 0 };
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
        if let Some(w) = *self.parent_window.lock().unwrap() {
            let _ = self.ask(&format!("gui {w}"));
        }
        self.shared.epoch.fetch_add(1, Ordering::Relaxed);
        self.shared.dead.store(false, Ordering::Relaxed);
        self.restarts.fetch_add(1, Ordering::Relaxed);
    }

    /// Its window, embedded where the window system allows one process's window in another's.
    pub fn gui(&self) -> Option<(&'static std::ffi::CStr, bool)> {
        let (api, floating) = self.gui.as_ref()?;
        (api == "x11" && !floating).then_some((c"x11", false))
    }
    pub fn open_gui(&self, parent: Option<usize>) -> Result<(u32, u32), String> {
        let w = parent.ok_or("it needs a window to live in")?;
        *self.parent_window.lock().unwrap() = Some(w);
        let a = self.ask(&format!("gui {w}")).ok_or("its process is gone")?;
        let mut it = a.strip_prefix("size ").ok_or(a.clone())?.split(' ');
        let w: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(400);
        let h: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(300);
        Ok((w, h))
    }
    pub fn close_gui(&self) {
        *self.parent_window.lock().unwrap() = None;
        let _ = self.ask("close");
    }
    pub fn gui_requests(&self) -> (Option<(u32, u32)>, bool) {
        (None, false)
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
        // started again: it has its last saved state; the values set here since go again
        let epoch = self.shared.epoch.load(Ordering::Relaxed);
        if epoch != self.epoch {
            self.epoch = epoch;
            let mut again: Vec<Ev> = self
                .last
                .iter()
                .enumerate()
                .map(|(i, v)| Ev { kind: 2, key: 0, index: i as u32, value: *v })
                .collect();
            again.truncate(EVENTS.saturating_sub(self.events.len()));
            again.append(&mut self.events);
            self.events = again;
        }
        let k = self.events.len().min(EVENTS);
        shm.ev[..k].copy_from_slice(&self.events[..k]);
        self.events.clear();
        shm.events.store(k as u32, Ordering::Relaxed);
        shm.frames.store(n as u32, Ordering::Relaxed);
        shm.mode.store(mode, Ordering::Relaxed);
        let want = shm.req.load(Ordering::Relaxed) + 1;
        shm.req.store(want, Ordering::Release);
        // as long as the block lasts, and a little more: then it's taken as gone
        let budget = Duration::from_secs_f64((n as f64 / self.rate) * 4.0).max(Duration::from_millis(30));
        let start = Instant::now();
        let mut spins = 0u32;
        while shm.done.load(Ordering::Acquire) != want {
            spins += 1;
            if spins < 4096 {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
            if spins % 256 == 0 && start.elapsed() > budget {
                self.shared.dead.store(true, Ordering::Relaxed);
                return false;
            }
        }
        true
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
            // a gone effect passes its input through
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
    let say = |s: &str| {
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "@@ {s}");
        let _ = o.flush();
    };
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
    let hello = Hello { info: inst.info.clone(), params: inst.params.clone(), latency: proc.latency(), gui };
    say(&format!("hello {}", serde_json::to_string(&hello).unwrap_or_default()));

    // commands, read on their own thread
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
    let shm = map.shm();
    // start where the parent is (a restart joins a running count)
    let mut last = shm.req.load(Ordering::Acquire);
    shm.done.store(last, Ordering::Release);
    let mut idle = Instant::now();
    let mut quiet = 0u32;
    let mut out = vec![0f32; 2 * MAX];
    loop {
        let req = shm.req.load(Ordering::Acquire);
        if req != last {
            let n = (shm.frames.load(Ordering::Relaxed) as usize).min(MAX);
            let k = (shm.events.load(Ordering::Relaxed) as usize).min(EVENTS);
            for e in &shm.ev[..k] {
                match e.kind {
                    0 => proc.note_on(e.key as u8, e.value),
                    1 => proc.note_off(e.key as u8),
                    2 => proc.set_param(e.index as usize, e.value),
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
            shm.done.store(req, Ordering::Release);
            last = req;
            quiet = 0;
            continue;
        }
        quiet += 1;
        if quiet < 20000 {
            std::hint::spin_loop();
        } else {
            std::thread::sleep(Duration::from_micros(200));
        }
        if idle.elapsed() > Duration::from_millis(10) {
            idle = Instant::now();
            inst.idle();
            loop {
                match rx.try_recv() {
                    Ok(cmd) => {
                        let mut w = cmd.splitn(3, ' ');
                        match w.next().unwrap_or("") {
                            "value" => {
                                let v = w.next().and_then(|x| x.parse().ok()).and_then(|i| inst.value(i));
                                say(&format!("value {}", v.map(|v| v.to_string()).unwrap_or("none".into())));
                            }
                            "text" => {
                                let i = w.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                                let v = w.next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
                                say(&format!("text {}", inst.text(i, v).unwrap_or_default()));
                            }
                            "save" => {
                                let s = inst.save().unwrap_or_default();
                                say(&format!("state {}", base64::engine::general_purpose::STANDARD.encode(s)));
                            }
                            "load" => {
                                let ok = w
                                    .next()
                                    .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
                                    .is_some_and(|b| inst.load_state(&b));
                                say(if ok { "ok" } else { "err" });
                            }
                            "gui" => {
                                let parent = w.next().and_then(|x| x.parse::<usize>().ok());
                                match inst.open_gui(parent) {
                                    Ok((a, b)) => say(&format!("size {a} {b}")),
                                    Err(e) => say(&format!("err {e}")),
                                }
                            }
                            "close" => {
                                inst.close_gui();
                                say("ok");
                            }
                            "quit" => std::process::exit(0),
                            _ => say("err what?"),
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    // the parent is gone
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => std::process::exit(0),
                }
            }
        }
    }
}
