// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Hosting CLAP plugins: finding them, loading one, and running it as a track's instrument or a
//! device in its chain.
//!
//! A loaded plugin has two ends. [`ClapInstance`] stays on the UI thread for what CLAP calls
//! main-thread work: its parameters' names and values, saving and loading its state, its window,
//! its timers. [`ClapProcessor`] goes to the audio thread and runs it: notes and parameter changes in
//! as events, audio in and out. Both hold the plugin; it's destroyed when the last of them goes,
//! which the player arranges to be on the UI thread.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::*;
use clap_sys::ext::audio_ports::{CLAP_EXT_AUDIO_PORTS, clap_audio_port_info, clap_plugin_audio_ports};
use clap_sys::ext::gui::{CLAP_EXT_GUI, clap_host_gui, clap_plugin_gui, clap_window, clap_window_handle};
use clap_sys::ext::log::{CLAP_EXT_LOG, clap_host_log, clap_log_severity};
use clap_sys::ext::note_ports::{CLAP_EXT_NOTE_PORTS, clap_plugin_note_ports};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_HIDDEN, CLAP_PARAM_IS_STEPPED, clap_host_params, clap_param_info, clap_plugin_params,
};
use clap_sys::ext::posix_fd_support::{
    CLAP_EXT_POSIX_FD_SUPPORT, clap_host_posix_fd_support, clap_plugin_posix_fd_support,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_host_state, clap_plugin_state};
use clap_sys::ext::thread_check::{CLAP_EXT_THREAD_CHECK, clap_host_thread_check};
use clap_sys::ext::timer_support::{CLAP_EXT_TIMER_SUPPORT, clap_host_timer_support, clap_plugin_timer_support};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::id::clap_id;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::clap_process;
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::CLAP_VERSION;

use crate::instrument::Expression;
use crate::model::Ctl;
use crate::params::ParamSpec;
use crate::wire::{Moves, Now, Offers, Ports, Wire, named};
use clap_sys::fixedpoint::CLAP_BEATTIME_FACTOR;

// ---- threads ---------------------------------------------------------------------------------

thread_local! {
    static AUDIO: Cell<bool> = const { Cell::new(false) };
}
static MAIN: OnceLock<std::thread::ThreadId> = OnceLock::new();

/// Call once on the UI thread: CLAP's "main thread".
pub fn set_main_thread() {
    let _ = MAIN.set(std::thread::current().id());
}
fn is_main() -> bool {
    MAIN.get().is_none_or(|m| *m == std::thread::current().id())
}

// ---- libraries -------------------------------------------------------------------------------

/// A plugin file, open, its entry initialised (once, however many plugins use it).
pub struct Library {
    _lib: libloading::Library,
    entry: *const clap_plugin_entry,
    pub path: PathBuf,
}

unsafe impl Send for Library {}
unsafe impl Sync for Library {}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            if let Some(deinit) = (*self.entry).deinit {
                deinit();
            }
        }
    }
}

/// The file inside a bundle: a Mac `.clap` is a folder.
fn binary(path: &Path) -> PathBuf {
    if path.is_dir() {
        let name = path.file_stem().unwrap_or_default();
        let mac = path.join("Contents/MacOS").join(name);
        if mac.exists() {
            return mac;
        }
    }
    path.to_path_buf()
}

pub fn library(path: &Path) -> Result<Arc<Library>, String> {
    static OPEN: OnceLock<Mutex<HashMap<PathBuf, Weak<Library>>>> = OnceLock::new();
    let open = OPEN.get_or_init(Default::default);
    let mut open = open.lock().unwrap();
    if let Some(l) = open.get(path).and_then(Weak::upgrade) {
        return Ok(l);
    }
    let lib = unsafe { libloading::Library::new(binary(path)) }.map_err(|e| format!("can't load it: {e}"))?;
    let entry: *const clap_plugin_entry =
        unsafe { *lib.get::<*const clap_plugin_entry>(b"clap_entry\0").map_err(|_| "not a CLAP plugin".to_string())? };
    if entry.is_null() {
        return Err("not a CLAP plugin".into());
    }
    let p = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    let ok = unsafe { (*entry).init.is_some_and(|init| init(p.as_ptr())) };
    if !ok {
        return Err("it wouldn't start".into());
    }
    let l = Arc::new(Library { _lib: lib, entry, path: path.to_path_buf() });
    open.insert(path.to_path_buf(), Arc::downgrade(&l));
    Ok(l)
}

impl Library {
    fn factory(&self) -> Option<&clap_plugin_factory> {
        unsafe {
            let f = (*self.entry).get_factory?(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
            f.as_ref()
        }
    }
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

/// A plugin a file offers.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Info {
    pub path: PathBuf,
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub instrument: bool,
}

/// What a file offers.
pub fn list_clap(path: &Path) -> Result<Vec<Info>, String> {
    let lib = library(path)?;
    let f = lib.factory().ok_or("it has no plugins")?;
    let n = unsafe { f.get_plugin_count.map(|c| c(f)).unwrap_or(0) };
    let mut out = Vec::new();
    for i in 0..n {
        let d = unsafe { f.get_plugin_descriptor.and_then(|g| g(f, i).as_ref()) };
        let Some(d) = d else { continue };
        let mut features = Vec::new();
        if !d.features.is_null() {
            let mut k = 0;
            loop {
                let s = unsafe { *d.features.add(k) };
                if s.is_null() {
                    break;
                }
                features.push(cstr(s));
                k += 1;
            }
        }
        out.push(Info {
            path: path.to_path_buf(),
            id: cstr(d.id),
            name: cstr(d.name),
            vendor: cstr(d.vendor),
            instrument: features.iter().any(|f| f == "instrument"),
        });
    }
    Ok(out)
}

/// Where CLAP plugins are kept on this system (and in CLAP_PATH).
pub fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        std::env::var_os("CLAP_PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        if let Some(h) = &home {
            v.push(h.join("Library/Audio/Plug-Ins/CLAP"));
        }
        v.push("/Library/Audio/Plug-Ins/CLAP".into());
    } else if cfg!(windows) {
        if let Some(c) = std::env::var_os("COMMONPROGRAMFILES") {
            v.push(PathBuf::from(c).join("CLAP"));
        }
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(l).join("Programs/Common/CLAP"));
        }
    } else {
        if let Some(h) = &home {
            v.push(h.join(".clap"));
        }
        v.push("/usr/lib/clap".into());
        v.push("/usr/local/lib/clap".into());
    }
    v
}

/// Whether a plugin's one that's installed: in a folder where they're kept, or an Audio Unit. (By its path as it's
/// written, so one that's a link to where it was built counts, and one that climbs back out of the folder doesn't.)
pub fn installed(path: &Path) -> bool {
    crate::au_host::is_au(path)
        || (!path.components().any(|c| matches!(c, std::path::Component::ParentDir))
            && folders()
                .iter()
                .chain(&crate::vst3_host::folders())
                .any(|f| f.is_absolute() && path != f && path.starts_with(f)))
}

/// The plugin files in the usual folders.
pub fn files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in folders().into_iter().chain(crate::vst3_host::folders()) {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "clap" || x == "vst3") {
                out.push(p);
            }
        }
    }
    out.sort();
    // The system's Audio Units, as one entry (looked at in one go).
    if cfg!(target_os = "macos") {
        out.push(PathBuf::from(crate::au_host::PATH));
    }
    out
}

/// Read `prismo --plugins FILE`'s lines back into plugins.
pub fn parse_listing(text: &str) -> Vec<Info> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (path, id) = f.next()?.rsplit_once('#')?;
            Some(Info {
                path: PathBuf::from(path),
                id: id.to_string(),
                name: f.next()?.to_string(),
                vendor: f.next().unwrap_or("").to_string(),
                instrument: f.next() == Some("instrument"),
            })
        })
        .collect()
}

/// Every plugin in the usual folders (a file that won't load is skipped).
pub fn scan() -> Vec<Info> {
    let mut out = Vec::new();
    for dir in folders().into_iter().chain(crate::vst3_host::folders()) {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "clap" || x == "vst3")
                && let Ok(list) = list(&p)
            {
                out.extend(list);
            }
        }
    }
    out.extend(crate::au_host::list());
    out
}

// ---- the host side of a plugin ---------------------------------------------------------------

struct Timer {
    id: clap_id,
    every: Duration,
    next: Instant,
}

/// What the plugin asks of us, kept until the UI thread gets round to it.
#[derive(Default)]
struct Requests {
    callback: AtomicBool,
    restart: AtomicBool,
    params_changed: AtomicBool,
    dirty: AtomicBool,
    resize: Mutex<Option<(u32, u32)>>,
    closed: AtomicBool,
    timers: Mutex<Vec<Timer>>,
    fds: Mutex<Vec<(i32, u32)>>,
    next_timer: Mutex<clap_id>,
}

/// The host struct a plugin is given, and what it points to.
struct Host {
    clap: clap_host,
    req: Requests,
}

unsafe fn req<'a>(h: *const clap_host) -> &'a Requests {
    unsafe { &(*((*h).host_data as *const Host)).req }
}

unsafe extern "C" fn host_get_extension(_: *const clap_host, id: *const c_char) -> *const c_void {
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_EXT_THREAD_CHECK {
        &THREAD_CHECK as *const _ as *const c_void
    } else if id == CLAP_EXT_LOG {
        &LOG as *const _ as *const c_void
    } else if id == CLAP_EXT_PARAMS {
        &PARAMS as *const _ as *const c_void
    } else if id == CLAP_EXT_STATE {
        &STATE as *const _ as *const c_void
    } else if id == CLAP_EXT_GUI {
        &GUI as *const _ as *const c_void
    } else if id == CLAP_EXT_TIMER_SUPPORT {
        &TIMERS as *const _ as *const c_void
    } else if id == CLAP_EXT_POSIX_FD_SUPPORT && cfg!(unix) {
        &FDS as *const _ as *const c_void
    } else {
        ptr::null()
    }
}
unsafe extern "C" fn host_request_restart(h: *const clap_host) {
    unsafe { req(h) }.restart.store(true, Ordering::Relaxed);
}
unsafe extern "C" fn host_request_process(_: *const clap_host) {}
unsafe extern "C" fn host_request_callback(h: *const clap_host) {
    unsafe { req(h) }.callback.store(true, Ordering::Relaxed);
}

static THREAD_CHECK: clap_host_thread_check =
    clap_host_thread_check { is_main_thread: Some(tc_main), is_audio_thread: Some(tc_audio) };
unsafe extern "C" fn tc_main(_: *const clap_host) -> bool {
    is_main() && !AUDIO.with(|a| a.get())
}
unsafe extern "C" fn tc_audio(_: *const clap_host) -> bool {
    AUDIO.with(|a| a.get())
}

static LOG: clap_host_log = clap_host_log { log: Some(log) };
unsafe extern "C" fn log(_: *const clap_host, severity: clap_log_severity, msg: *const c_char) {
    if severity >= 2 {
        eprintln!("plugin: {}", cstr(msg));
    }
}

static PARAMS: clap_host_params =
    clap_host_params { rescan: Some(p_rescan), clear: Some(p_clear), request_flush: Some(p_flush) };
unsafe extern "C" fn p_rescan(h: *const clap_host, _: u32) {
    unsafe { req(h) }.params_changed.store(true, Ordering::Relaxed);
}
unsafe extern "C" fn p_clear(_: *const clap_host, _: clap_id, _: u32) {}
unsafe extern "C" fn p_flush(_: *const clap_host) {}

static STATE: clap_host_state = clap_host_state { mark_dirty: Some(s_dirty) };
unsafe extern "C" fn s_dirty(h: *const clap_host) {
    unsafe { req(h) }.dirty.store(true, Ordering::Relaxed);
}

static GUI: clap_host_gui = clap_host_gui {
    resize_hints_changed: Some(g_hints),
    request_resize: Some(g_resize),
    request_show: Some(g_show),
    request_hide: Some(g_hide),
    closed: Some(g_closed),
};
unsafe extern "C" fn g_hints(_: *const clap_host) {}
unsafe extern "C" fn g_resize(h: *const clap_host, w: u32, hh: u32) -> bool {
    *unsafe { req(h) }.resize.lock().unwrap() = Some((w, hh));
    true
}
unsafe extern "C" fn g_show(_: *const clap_host) -> bool {
    true
}
unsafe extern "C" fn g_hide(_: *const clap_host) -> bool {
    true
}
unsafe extern "C" fn g_closed(h: *const clap_host, _: bool) {
    unsafe { req(h) }.closed.store(true, Ordering::Relaxed);
}

static TIMERS: clap_host_timer_support =
    clap_host_timer_support { register_timer: Some(t_register), unregister_timer: Some(t_unregister) };
unsafe extern "C" fn t_register(h: *const clap_host, period_ms: u32, id: *mut clap_id) -> bool {
    let r = unsafe { req(h) };
    let mut next = r.next_timer.lock().unwrap();
    *next += 1;
    let every = Duration::from_millis(period_ms.max(10) as u64);
    r.timers.lock().unwrap().push(Timer { id: *next, every, next: Instant::now() + every });
    unsafe { *id = *next };
    true
}
unsafe extern "C" fn t_unregister(h: *const clap_host, id: clap_id) -> bool {
    unsafe { req(h) }.timers.lock().unwrap().retain(|t| t.id != id);
    true
}

static FDS: clap_host_posix_fd_support = clap_host_posix_fd_support {
    register_fd: Some(f_register),
    modify_fd: Some(f_modify),
    unregister_fd: Some(f_unregister),
};
unsafe extern "C" fn f_register(h: *const clap_host, fd: i32, flags: u32) -> bool {
    unsafe { req(h) }.fds.lock().unwrap().push((fd, flags));
    true
}
unsafe extern "C" fn f_modify(h: *const clap_host, fd: i32, flags: u32) -> bool {
    for f in unsafe { req(h) }.fds.lock().unwrap().iter_mut() {
        if f.0 == fd {
            f.1 = flags;
        }
    }
    true
}
unsafe extern "C" fn f_unregister(h: *const clap_host, fd: i32) -> bool {
    unsafe { req(h) }.fds.lock().unwrap().retain(|f| f.0 != fd);
    true
}

// ---- a plugin --------------------------------------------------------------------------------

/// The plugin itself, shared by its two ends.
struct Shared {
    plugin: *const clap_plugin,
    host: Box<Host>,
    _lib: Arc<Library>,
    gui_open: AtomicBool,
}

unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    fn ext<T>(&self, id: &CStr) -> Option<&T> {
        unsafe { ((*self.plugin).get_extension?(self.plugin, id.as_ptr()) as *const T).as_ref() }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            if self.gui_open.load(Ordering::Relaxed)
                && let Some(g) = self.ext::<clap_plugin_gui>(CLAP_EXT_GUI)
                && let Some(d) = g.destroy
            {
                d(self.plugin);
            }
            // Stopping is an audio-thread call; the audio thread is done with it, so this thread
            // stands in for it.
            AUDIO.with(|a| a.set(true));
            if let Some(stop) = (*self.plugin).stop_processing {
                stop(self.plugin);
            }
            AUDIO.with(|a| a.set(false));
            if let Some(d) = (*self.plugin).deactivate {
                d(self.plugin);
            }
            if let Some(d) = (*self.plugin).destroy {
                d(self.plugin);
            }
        }
    }
}

/// A parameter: its CLAP id and how to show it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Param {
    pub id: clap_id,
    pub spec: ParamSpec,
}

/// The UI thread's end.
pub struct ClapInstance {
    shared: Arc<Shared>,
    pub info: Info,
    pub params: Vec<Param>,
    offers: Offers,
    /// What the audio thread hears was moved in its window.
    moved: Mutex<rtrb::Consumer<(u32, f64)>>,
    moves: Moves,
}

/// The audio thread's end.
pub struct ClapProcessor {
    shared: Arc<Shared>,
    started: bool,
    events: Vec<EventSlot>,
    ins: Ports,
    outs: Ports,
    in_bufs: Vec<clap_audio_buffer>,
    out_bufs: Vec<clap_audio_buffer>,
    block: usize,
    wire: Wire,
    /// The parameters' CLAP ids, by index.
    ids: Vec<clap_id>,
    /// What each parameter was last set to, by index.
    last: Vec<f32>,
    steady: i64,
    /// Frames it delays its sound by.
    latency: u32,
}

unsafe impl Send for ClapProcessor {}

#[repr(C)]
#[derive(Clone, Copy)]
union EventSlot {
    header: clap_event_header,
    note: clap_event_note,
    param: clap_event_param_value,
    midi: clap_event_midi,
    expression: clap_event_note_expression,
}

const MAX_EVENTS: usize = 512;

/// Load a plugin: made, initialised and activated at `rate` for blocks up to `max_block`.
pub fn load_clap(path: &Path, id: &str, rate: f64, max_block: usize) -> Result<(ClapInstance, ClapProcessor), String> {
    set_main_thread();
    let lib = library(path)?;
    let infos = list_clap(path)?;
    let info =
        infos.into_iter().find(|i| i.id == id).ok_or_else(|| format!("{} has no plugin {id}", path.display()))?;
    let f = lib.factory().ok_or("it has no plugins")?;
    let mut host = Box::new(Host {
        clap: clap_host {
            clap_version: CLAP_VERSION,
            host_data: ptr::null_mut(),
            name: c"Prismo".as_ptr(),
            vendor: c"Prismo".as_ptr(),
            url: c"https://github.com/gleichsnerd/prismo".as_ptr(),
            version: c"0.4.0".as_ptr(),
            get_extension: Some(host_get_extension),
            request_restart: Some(host_request_restart),
            request_process: Some(host_request_process),
            request_callback: Some(host_request_callback),
        },
        req: Requests::default(),
    });
    host.clap.host_data = &mut *host as *mut Host as *mut c_void;
    let cid = CString::new(id).map_err(|e| e.to_string())?;
    let plugin = unsafe { f.create_plugin.map(|c| c(f, &host.clap, cid.as_ptr())).unwrap_or(ptr::null()) };
    if plugin.is_null() {
        return Err("it wouldn't make the plugin".into());
    }
    let shared = Arc::new(Shared { plugin, host, _lib: lib, gui_open: AtomicBool::new(false) });
    unsafe {
        if !(*plugin).init.is_some_and(|i| i(plugin)) {
            return Err("the plugin wouldn't start".into());
        }
        if !(*plugin).activate.is_some_and(|a| a(plugin, rate, 1, max_block as u32)) {
            return Err("the plugin wouldn't activate".into());
        }
    }
    let ports = shared.ext::<clap_plugin_audio_ports>(CLAP_EXT_AUDIO_PORTS);
    // Every port it has, with the channels it says (one that says nothing has a stereo output).
    let ports_of = |input: bool| -> Vec<(String, usize)> {
        let Some(p) = ports else { return if input { vec![] } else { vec![(String::new(), 2)] } };
        let n = unsafe { p.count.map(|c| c(plugin, input)).unwrap_or(0) };
        (0..n)
            .map(|i| {
                let mut info: clap_audio_port_info = unsafe { std::mem::zeroed() };
                match p.get {
                    Some(g) if unsafe { g(plugin, i, input, &mut info) } => {
                        (cstr(info.name.as_ptr()), info.channel_count.min(64) as usize)
                    }
                    _ => (String::new(), 2),
                }
            })
            .collect()
    };
    let (ins, outs) = (ports_of(true), ports_of(false));
    let notes = shared
        .ext::<clap_plugin_note_ports>(CLAP_EXT_NOTE_PORTS)
        .and_then(|p| p.count)
        .is_some_and(|c| unsafe { c(plugin, false) } > 0);
    let offers = Offers {
        outs: outs.iter().enumerate().skip(1).take(crate::wire::OUTS).map(|(k, (n, _))| named(n, k)).collect(),
        notes,
    };
    let counts = |v: &[(String, usize)]| v.iter().map(|x| x.1).collect::<Vec<_>>();
    let (mut ins, mut outs) = (Ports::new(&counts(&ins), max_block), Ports::new(&counts(&outs), max_block));
    let bufs = |p: &mut Ports| -> Vec<clap_audio_buffer> {
        (0..p.len())
            .map(|k| {
                let (data32, n) = p.of(k);
                clap_audio_buffer {
                    data32,
                    data64: ptr::null_mut(),
                    channel_count: n as u32,
                    latency: 0,
                    constant_mask: 0,
                }
            })
            .collect()
    };
    let (in_bufs, out_bufs) = (bufs(&mut ins), bufs(&mut outs));
    let latency = shared
        .ext::<clap_sys::ext::latency::clap_plugin_latency>(clap_sys::ext::latency::CLAP_EXT_LATENCY)
        .and_then(|l| l.get)
        .map(|g| unsafe { g(plugin) })
        .unwrap_or(0);
    let (say_moved, moved) = rtrb::RingBuffer::new(1024);
    let inst = ClapInstance {
        shared: shared.clone(),
        info,
        params: Vec::new(),
        offers,
        moved: Mutex::new(moved),
        moves: Moves::default(),
    };
    let params = inst.read_params();
    let ids = params.iter().map(|p| p.id).collect::<Vec<_>>();
    let last = params.iter().map(|p| inst.value(p.id).unwrap_or(p.spec.def)).collect();
    let proc = ClapProcessor {
        shared,
        started: false,
        events: Vec::with_capacity(MAX_EVENTS),
        wire: Wire { moved: Some(say_moved), ..Wire::new(inst.offers.outs.len(), max_block) },
        ins,
        outs,
        in_bufs,
        out_bufs,
        block: max_block,
        ids,
        last,
        steady: 0,
        latency,
    };
    Ok((ClapInstance { params, ..inst }, proc))
}

impl ClapInstance {
    fn read_params(&self) -> Vec<Param> {
        let Some(p) = self.shared.ext::<clap_plugin_params>(CLAP_EXT_PARAMS) else { return vec![] };
        let plugin = self.shared.plugin;
        let n = unsafe { p.count.map(|c| c(plugin)).unwrap_or(0) };
        let mut out = Vec::new();
        for i in 0..n {
            let mut info: clap_param_info = unsafe { std::mem::zeroed() };
            if !unsafe { p.get_info.is_some_and(|g| g(plugin, i, &mut info)) } || info.flags & CLAP_PARAM_IS_HIDDEN != 0
            {
                continue;
            }
            let name = cstr(info.name.as_ptr());
            let module = cstr(info.module.as_ptr());
            let mut spec = ParamSpec::new(
                &info.id.to_string(),
                &name,
                "",
                info.min_value as f32,
                info.max_value as f32,
                info.default_value as f32,
            );
            spec.group = module.split('/').next().filter(|s| !s.is_empty()).unwrap_or("Parameters").to_string();
            if info.flags & CLAP_PARAM_IS_STEPPED != 0 && info.max_value - info.min_value <= 32.0 {
                spec.choices = (info.min_value as i64..=info.max_value as i64)
                    .map(|v| self.text(info.id, v as f64).unwrap_or_else(|| v.to_string()))
                    .collect();
            }
            out.push(Param { id: info.id, spec });
        }
        out
    }

    /// A parameter's value now.
    pub fn value(&self, id: clap_id) -> Option<f32> {
        let p = self.shared.ext::<clap_plugin_params>(CLAP_EXT_PARAMS)?;
        let mut v = 0.0;
        unsafe { p.get_value?(self.shared.plugin, id, &mut v) }.then_some(v as f32)
    }

    /// A value as the plugin writes it.
    pub fn text(&self, id: clap_id, v: f64) -> Option<String> {
        let p = self.shared.ext::<clap_plugin_params>(CLAP_EXT_PARAMS)?;
        let mut buf = [0 as c_char; 128];
        unsafe { p.value_to_text?(self.shared.plugin, id, v, buf.as_mut_ptr(), 128) }.then(|| cstr(buf.as_ptr()))
    }

    /// Its state, as the plugin saves it.
    pub fn save(&self) -> Option<Vec<u8>> {
        let s = self.shared.ext::<clap_plugin_state>(CLAP_EXT_STATE)?;
        let mut out: Vec<u8> = Vec::new();
        unsafe extern "C" fn write(st: *const clap_ostream, buf: *const c_void, size: u64) -> i64 {
            let v = unsafe { &mut *((*st).ctx as *mut Vec<u8>) };
            v.extend_from_slice(unsafe { std::slice::from_raw_parts(buf as *const u8, size as usize) });
            size as i64
        }
        let stream = clap_ostream { ctx: &mut out as *mut Vec<u8> as *mut c_void, write: Some(write) };
        unsafe { s.save?(self.shared.plugin, &stream) }.then_some(out)
    }

    /// Load a state it saved.
    pub fn load_state(&self, data: &[u8]) -> bool {
        let Some(s) = self.shared.ext::<clap_plugin_state>(CLAP_EXT_STATE) else { return false };
        struct Reader<'a> {
            data: &'a [u8],
            at: usize,
        }
        unsafe extern "C" fn read(st: *const clap_istream, buf: *mut c_void, size: u64) -> i64 {
            let r = unsafe { &mut *((*st).ctx as *mut Reader) };
            let n = (size as usize).min(r.data.len() - r.at);
            unsafe { ptr::copy_nonoverlapping(r.data.as_ptr().add(r.at), buf as *mut u8, n) };
            r.at += n;
            n as i64
        }
        let mut r = Reader { data, at: 0 };
        let stream = clap_istream { ctx: &mut r as *mut Reader as *mut c_void, read: Some(read) };
        unsafe { s.load.is_some_and(|l| l(self.shared.plugin, &stream)) }
    }

    /// Whether it changed its own state (a preset picked in its window) since last asked.
    pub fn take_dirty(&self) -> bool {
        self.shared.host.req.dirty.swap(false, Ordering::Relaxed)
    }

    /// Controls moved in its window, once let go of.
    pub fn take_moves(&self) -> Vec<(u32, f32)> {
        self.moves.take().into_iter().map(|(id, v)| (id, v as f32)).collect()
    }

    /// Main-thread chores: the callback it asked for, its timers, its file descriptors.
    pub fn idle(&self) {
        while let Ok((id, v)) = self.moved.lock().unwrap().pop() {
            self.moves.put(id, v);
        }
        let plugin = self.shared.plugin;
        let req = &self.shared.host.req;
        if req.callback.swap(false, Ordering::Relaxed) {
            unsafe {
                if let Some(cb) = (*plugin).on_main_thread {
                    cb(plugin);
                }
            }
        }
        let now = Instant::now();
        let due: Vec<clap_id> = {
            let mut t = req.timers.lock().unwrap();
            t.iter_mut()
                .filter(|t| t.next <= now)
                .map(|t| {
                    t.next = now + t.every;
                    t.id
                })
                .collect()
        };
        if !due.is_empty()
            && let Some(ts) = self.shared.ext::<clap_plugin_timer_support>(CLAP_EXT_TIMER_SUPPORT)
            && let Some(on) = ts.on_timer
        {
            for id in due {
                unsafe { on(plugin, id) };
            }
        }
        #[cfg(unix)]
        {
            let fds: Vec<(i32, u32)> = req.fds.lock().unwrap().clone();
            if !fds.is_empty()
                && let Some(fs) = self.shared.ext::<clap_plugin_posix_fd_support>(CLAP_EXT_POSIX_FD_SUPPORT)
                && let Some(on) = fs.on_fd
            {
                let mut polls: Vec<libc::pollfd> = fds
                    .iter()
                    .map(|(fd, fl)| libc::pollfd {
                        fd: *fd,
                        events: (if fl & 1 != 0 { libc::POLLIN } else { 0 })
                            | (if fl & 2 != 0 { libc::POLLOUT } else { 0 }),
                        revents: 0,
                    })
                    .collect();
                let n = unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as _, 0) };
                if n > 0 {
                    for p in polls.iter().filter(|p| p.revents != 0) {
                        let mut flags = 0;
                        if p.revents & libc::POLLIN != 0 {
                            flags |= 1;
                        }
                        if p.revents & libc::POLLOUT != 0 {
                            flags |= 2;
                        }
                        if p.revents & (libc::POLLERR | libc::POLLHUP) != 0 {
                            flags |= 4;
                        }
                        unsafe { on(plugin, p.fd, flags) };
                    }
                }
            }
        }
    }

    /// What window system its window can live in, and whether it opens its own (floating).
    pub fn gui(&self) -> Option<(&'static CStr, bool)> {
        let g = self.shared.ext::<clap_plugin_gui>(CLAP_EXT_GUI)?;
        let api: &'static CStr = if cfg!(target_os = "macos") {
            c"cocoa"
        } else if cfg!(windows) {
            c"win32"
        } else {
            c"x11"
        };
        let ok =
            |floating| unsafe { g.is_api_supported.is_some_and(|f| f(self.shared.plugin, api.as_ptr(), floating)) };
        if ok(false) {
            Some((api, false))
        } else if ok(true) {
            Some((api, true))
        } else {
            None
        }
    }

    /// Open its window: inside `parent` (a native window handle), or floating on its own.
    /// Returns its size.
    pub fn open_gui(&self, parent: Option<usize>) -> Result<(u32, u32), String> {
        let (api, floating) = self.gui().ok_or("it has no window")?;
        let g = self.shared.ext::<clap_plugin_gui>(CLAP_EXT_GUI).ok_or("it has no window")?;
        let p = self.shared.plugin;
        unsafe {
            if self.shared.gui_open.load(Ordering::Relaxed) {
                if let Some(show) = g.show {
                    show(p);
                }
                let (mut w, mut h) = (0, 0);
                g.get_size.map(|f| f(p, &mut w, &mut h));
                return Ok((w, h));
            }
            if !g.create.is_some_and(|c| c(p, api.as_ptr(), floating)) {
                return Err("its window wouldn't open".into());
            }
            self.shared.gui_open.store(true, Ordering::Relaxed);
            if !floating {
                let parent = parent.ok_or("it needs a window to live in")?;
                let specific = if cfg!(target_os = "macos") {
                    clap_window_handle { cocoa: parent as *mut c_void }
                } else if cfg!(windows) {
                    clap_window_handle { win32: parent as *mut c_void }
                } else {
                    clap_window_handle { x11: parent as _ }
                };
                let w = clap_window { api: api.as_ptr(), specific };
                if !g.set_parent.is_some_and(|s| s(p, &w)) {
                    return Err("its window wouldn't go in".into());
                }
            } else if let Some(t) = g.suggest_title {
                let title = CString::new(self.info.name.clone()).unwrap_or_default();
                t(p, title.as_ptr());
            }
            if let Some(show) = g.show {
                show(p);
            }
            let (mut w, mut h) = (0, 0);
            g.get_size.map(|f| f(p, &mut w, &mut h));
            Ok((w, h))
        }
    }

    pub fn close_gui(&self) {
        if !self.shared.gui_open.swap(false, Ordering::Relaxed) {
            return;
        }
        if let Some(g) = self.shared.ext::<clap_plugin_gui>(CLAP_EXT_GUI) {
            unsafe {
                if let Some(h) = g.hide {
                    h(self.shared.plugin);
                }
                if let Some(d) = g.destroy {
                    d(self.shared.plugin);
                }
            }
        }
    }

    /// A size its window asked for, and whether it closed itself.
    pub fn gui_requests(&self) -> (Option<(u32, u32)>, bool) {
        let r = &self.shared.host.req;
        (r.resize.lock().unwrap().take(), r.closed.swap(false, Ordering::Relaxed))
    }
}

unsafe extern "C" fn in_size(list: *const clap_input_events) -> u32 {
    unsafe { (*((*list).ctx as *const Vec<EventSlot>)).len() as u32 }
}
unsafe extern "C" fn in_get(list: *const clap_input_events, i: u32) -> *const clap_event_header {
    let v = unsafe { &*((*list).ctx as *const Vec<EventSlot>) };
    v.get(i as usize).map(|e| unsafe { &e.header } as *const _).unwrap_or(ptr::null())
}
/// Notes it makes are kept; the rest is let go by.
unsafe extern "C" fn out_push(list: *const clap_output_events, e: *const clap_event_header) -> bool {
    unsafe {
        let wire = &mut *((*list).ctx as *mut Wire);
        let h = &*e;
        if h.space_id != CLAP_CORE_EVENT_SPACE_ID {
            return true;
        }
        match h.type_ {
            CLAP_EVENT_NOTE_ON | CLAP_EVENT_NOTE_OFF => {
                let n = &*(e as *const clap_event_note);
                let on = h.type_ == CLAP_EVENT_NOTE_ON;
                // Softest is still a note: only MIDI makes silence of it.
                wire.note(h.time, on, n.key, if on { (n.velocity as f32).max(1e-3) } else { 0.0 });
            }
            CLAP_EVENT_MIDI => {
                if let Some((on, key, v)) = crate::wire::midi((*(e as *const clap_event_midi)).data) {
                    wire.note(h.time, on, key, v);
                }
            }
            CLAP_EVENT_PARAM_VALUE => {
                let p = &*(e as *const clap_event_param_value);
                if let Some(m) = &mut wire.moved {
                    let _ = m.push((p.param_id, p.value));
                }
            }
            _ => {}
        }
    }
    true
}

/// A controller as MIDI has it, on the first channel.
pub fn midi_bytes(ctl: Ctl, v: f32) -> [u8; 3] {
    let seven = |v: f32| (v * 127.0).round().clamp(0.0, 127.0) as u8;
    match ctl {
        Ctl::Bend => {
            let x = (8192.0 + v * 8192.0).round().clamp(0.0, 16383.0) as u16;
            [0xe0, (x & 0x7f) as u8, (x >> 7) as u8]
        }
        Ctl::Pressure => [0xd0, seven(v), 0],
        Ctl::Cc(n) => [0xb0, n & 0x7f, seven(v)],
    }
}

impl ClapProcessor {
    fn push(&mut self, e: EventSlot) {
        if self.events.len() < self.events.capacity() {
            self.events.push(e);
        }
    }

    pub fn note_on(&mut self, key: u8, velocity: f32) {
        self.note(CLAP_EVENT_NOTE_ON, key, velocity);
    }
    pub fn note_off(&mut self, key: u8) {
        self.note(CLAP_EVENT_NOTE_OFF, key, 0.0);
    }
    fn note(&mut self, kind: u16, key: u8, velocity: f32) {
        let header = clap_event_header {
            size: std::mem::size_of::<clap_event_note>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: kind,
            flags: 0,
        };
        self.push(EventSlot {
            note: clap_event_note {
                header,
                note_id: -1,
                port_index: 0,
                channel: 0,
                key: key as i16,
                velocity: velocity as f64,
            },
        });
    }
    pub fn control(&mut self, ctl: Ctl, v: f32) {
        let header = clap_event_header {
            size: std::mem::size_of::<clap_event_midi>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_MIDI,
            flags: 0,
        };
        self.push(EventSlot { midi: clap_event_midi { header, port_index: 0, data: midi_bytes(ctl, v) } });
    }
    pub fn expression(&mut self, key: u8, what: Expression, v: f32) {
        let header = clap_event_header {
            size: std::mem::size_of::<clap_event_note_expression>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_EXPRESSION,
            flags: 0,
        };
        let expression_id = match what {
            Expression::Bend => CLAP_NOTE_EXPRESSION_TUNING,
            Expression::Pressure => CLAP_NOTE_EXPRESSION_PRESSURE,
            Expression::Slide => CLAP_NOTE_EXPRESSION_BRIGHTNESS,
        };
        self.push(EventSlot {
            expression: clap_event_note_expression {
                header,
                expression_id,
                note_id: -1,
                port_index: 0,
                channel: 0,
                key: key as i16,
                value: v as f64,
            },
        });
    }
    pub fn all_notes_off(&mut self) {
        for k in 0..128u8 {
            if self.events.len() + 1 >= self.events.capacity() {
                break;
            }
            self.note_off(k);
        }
    }

    /// Set parameter `index` (by the instance's list).
    pub fn set_param(&mut self, index: usize, value: f32) {
        let Some(&id) = self.ids.get(index) else { return };
        if let Some(l) = self.last.get_mut(index) {
            *l = value;
        }
        let header = clap_event_header {
            size: std::mem::size_of::<clap_event_param_value>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_VALUE,
            flags: 0,
        };
        self.push(EventSlot {
            param: clap_event_param_value {
                header,
                param_id: id,
                cookie: ptr::null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value: value as f64,
            },
        });
    }

    /// Set the parameters that differ from what it has (a device's values, automation applied).
    pub fn set_params(&mut self, values: &[f32]) {
        for (i, v) in values.iter().enumerate().take(self.ids.len()) {
            if self.last.get(i).is_some_and(|l| l != v) {
                self.set_param(i, *v);
            }
        }
    }

    /// Run it: `input` (stereo interleaved) in, the result added into `out` (stereo
    /// interleaved, `frames` long).
    pub fn process(&mut self, input: Option<&[f32]>, out: &mut [f32], frames: usize, add: bool) {
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(self.block);
            self.ins.clear(n);
            if let Some(inp) = input {
                for (i, f) in inp[2 * done..2 * (done + n)].chunks_exact(2).enumerate() {
                    self.ins.set(0, i, f[0], f[1]);
                }
            }
            self.run(n);
            for (i, f) in out[2 * done..2 * (done + n)].chunks_exact_mut(2).enumerate() {
                let (l, r) = self.outs.get(0, i);
                if add {
                    f[0] += l;
                    f[1] += r;
                } else {
                    (f[0], f[1]) = (l, r);
                }
            }
            done += n;
        }
    }

    /// One call to the plugin: `n` frames from the input buffers to the output ones.
    fn run(&mut self, n: usize) {
        let plugin = self.shared.plugin;
        AUDIO.with(|a| a.set(true));
        if !self.started {
            unsafe {
                if let Some(s) = (*plugin).start_processing {
                    s(plugin);
                }
            }
            self.started = true;
        }
        self.outs.clear(n);
        for b in self.in_bufs.iter_mut().chain(&mut self.out_bufs) {
            b.constant_mask = 0;
        }
        let in_events = clap_input_events {
            ctx: &self.events as *const Vec<EventSlot> as *mut c_void,
            size: Some(in_size),
            get: Some(in_get),
        };
        let now = self.wire.here();
        let beats = |b: f64| (b * CLAP_BEATTIME_FACTOR as f64).round() as i64;
        let transport = clap_event_transport {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_transport>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_TRANSPORT,
                flags: 0,
            },
            flags: CLAP_TRANSPORT_HAS_TEMPO
                | CLAP_TRANSPORT_HAS_BEATS_TIMELINE
                | CLAP_TRANSPORT_HAS_TIME_SIGNATURE
                | if now.playing != 0 { CLAP_TRANSPORT_IS_PLAYING } else { 0 },
            song_pos_beats: beats(now.beat),
            song_pos_seconds: 0,
            tempo: now.tempo,
            tempo_inc: 0.0,
            loop_start_beats: 0,
            loop_end_beats: 0,
            loop_start_seconds: 0,
            loop_end_seconds: 0,
            bar_start: beats(now.bar),
            bar_number: now.bars,
            tsig_num: now.num,
            tsig_denom: now.den,
        };
        let out_events =
            clap_output_events { ctx: &mut self.wire as *mut Wire as *mut c_void, try_push: Some(out_push) };
        let proc = clap_process {
            steady_time: self.steady,
            frames_count: n as u32,
            transport: &transport,
            audio_inputs: self.in_bufs.as_ptr(),
            audio_outputs: self.out_bufs.as_mut_ptr(),
            audio_inputs_count: self.in_bufs.len() as u32,
            audio_outputs_count: self.out_bufs.len() as u32,
            in_events: &in_events,
            out_events: &out_events,
        };
        unsafe {
            if let Some(p) = (*plugin).process {
                p(plugin, &proc);
            }
        }
        self.events.clear();
        self.steady += n as i64;
        self.wire.played(&self.outs, n);
        AUDIO.with(|a| a.set(false));
    }

    /// Run it as an effect on `io` (stereo interleaved), in place.
    pub fn process_in_place(&mut self, io: &mut [f32], frames: usize) {
        for part in io[..2 * frames].chunks_mut(2 * self.block) {
            let n = part.len() / 2;
            self.ins.clear(n);
            for (i, f) in part.chunks_exact(2).enumerate() {
                self.ins.set(0, i, f[0], f[1]);
            }
            self.run(n);
            for (i, f) in part.chunks_exact_mut(2).enumerate() {
                (f[0], f[1]) = self.outs.get(0, i);
            }
        }
    }

    pub fn wire(&mut self) -> &mut Wire {
        &mut self.wire
    }
    pub fn wired(&self) -> &Wire {
        &self.wire
    }
    pub fn ids(&self) -> &[clap_id] {
        &self.ids
    }
    pub fn latency(&self) -> u32 {
        self.latency
    }
}

// ---- every format: CLAP and VST3, behind one face ----------------------------------------------

fn is_vst3(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vst3"))
}

/// What a plugin file offers (a .clap or a .vst3).
pub fn list(path: &Path) -> Result<Vec<Info>, String> {
    if crate::au_host::is_au(path) {
        Ok(crate::au_host::list())
    } else if is_vst3(path) {
        crate::vst3_host::list(path)
    } else {
        list_clap(path)
    }
}

/// A plugin, either kind: the UI thread's end.
pub struct Instance {
    pub info: Info,
    pub params: Vec<Param>,
    pub offers: Offers,
    kind: InstanceKind,
}

enum InstanceKind {
    Clap(ClapInstance),
    Vst3(crate::vst3_host::Instance),
    Au(crate::au_host::Instance),
    Sandboxed(crate::sandbox::Instance),
}

/// A plugin, either kind: the audio thread's end.
pub enum Processor {
    Clap(ClapProcessor),
    Vst3(crate::vst3_host::Processor),
    Au(crate::au_host::Processor),
    Sandboxed(crate::sandbox::Processor),
}

/// Load a plugin of any kind, by its file: in a process of its own if that's on.
pub fn load(path: &Path, id: &str, rate: f64, max_block: usize) -> Result<(Instance, Processor), String> {
    if crate::sandbox::enabled() {
        set_main_thread();
        let (i, p) = crate::sandbox::load(path, id, rate, max_block)?;
        return Ok((
            Instance {
                info: i.info.clone(),
                params: i.params.clone(),
                offers: i.offers.clone(),
                kind: InstanceKind::Sandboxed(i),
            },
            Processor::Sandboxed(p),
        ));
    }
    load_direct(path, id, rate, max_block)
}

/// Load a plugin here, in this process.
pub fn load_direct(path: &Path, id: &str, rate: f64, max_block: usize) -> Result<(Instance, Processor), String> {
    if crate::au_host::is_au(path) {
        set_main_thread();
        let (i, p) = crate::au_host::load(id, rate, max_block)?;
        return Ok((
            Instance {
                info: i.info.clone(),
                params: i.params.clone(),
                offers: i.offers.clone(),
                kind: InstanceKind::Au(i),
            },
            Processor::Au(p),
        ));
    }
    if is_vst3(path) {
        set_main_thread();
        let (i, p) = crate::vst3_host::load(path, id, rate, max_block)?;
        Ok((
            Instance {
                info: i.info.clone(),
                params: i.params.clone(),
                offers: i.offers.clone(),
                kind: InstanceKind::Vst3(i),
            },
            Processor::Vst3(p),
        ))
    } else {
        let (i, p) = load_clap(path, id, rate, max_block)?;
        Ok((
            Instance {
                info: i.info.clone(),
                params: i.params.clone(),
                offers: i.offers.clone(),
                kind: InstanceKind::Clap(i),
            },
            Processor::Clap(p),
        ))
    }
}

macro_rules! both {
    ($self:expr, $x:ident => $e:expr) => {
        match $self {
            InstanceKind::Clap($x) => $e,
            InstanceKind::Vst3($x) => $e,
            InstanceKind::Au($x) => $e,
            InstanceKind::Sandboxed($x) => $e,
        }
    };
}
macro_rules! each {
    ($self:expr, $x:ident => $e:expr) => {
        match $self {
            Processor::Clap($x) => $e,
            Processor::Vst3($x) => $e,
            Processor::Au($x) => $e,
            Processor::Sandboxed($x) => $e,
        }
    };
}

impl Instance {
    pub fn value(&self, id: u32) -> Option<f32> {
        both!(&self.kind, i => i.value(id))
    }
    pub fn text(&self, id: u32, v: f64) -> Option<String> {
        both!(&self.kind, i => i.text(id, v))
    }
    pub fn save(&self) -> Option<Vec<u8>> {
        both!(&self.kind, i => i.save())
    }
    pub fn load_state(&self, data: &[u8]) -> bool {
        both!(&self.kind, i => i.load_state(data))
    }
    pub fn take_dirty(&self) -> bool {
        both!(&self.kind, i => i.take_dirty())
    }
    /// Controls moved in its own window, by their ids, once they've been let go of.
    pub fn take_moves(&self) -> Vec<(u32, f32)> {
        both!(&self.kind, i => i.take_moves())
    }
    pub fn idle(&self) {
        both!(&self.kind, i => i.idle())
    }
    pub fn gui(&self) -> Option<(&'static CStr, bool)> {
        both!(&self.kind, i => i.gui())
    }
    pub fn open_gui(&self, parent: Option<usize>) -> Result<(u32, u32), String> {
        both!(&self.kind, i => i.open_gui(parent))
    }
    pub fn close_gui(&self) {
        both!(&self.kind, i => i.close_gui())
    }
    pub fn gui_requests(&self) -> (Option<(u32, u32)>, bool) {
        both!(&self.kind, i => i.gui_requests())
    }
    /// The process it runs in, if it has one of its own.
    pub fn pid(&self) -> Option<u32> {
        match &self.kind {
            InstanceKind::Sandboxed(i) => i.pid(),
            _ => None,
        }
    }
    /// Times its process was started again after crashing, since last asked (0 for a plugin in
    /// this process).
    pub fn take_restarts(&self) -> u32 {
        match &self.kind {
            InstanceKind::Sandboxed(i) => i.take_restarts(),
            _ => 0,
        }
    }
}

impl Processor {
    pub fn note_on(&mut self, key: u8, velocity: f32) {
        each!(self, p => p.note_on(key, velocity))
    }
    pub fn note_off(&mut self, key: u8) {
        each!(self, p => p.note_off(key))
    }
    pub fn control(&mut self, ctl: Ctl, v: f32) {
        each!(self, p => p.control(ctl, v))
    }
    pub fn expression(&mut self, key: u8, what: Expression, v: f32) {
        each!(self, p => p.expression(key, what, v))
    }
    pub fn all_notes_off(&mut self) {
        each!(self, p => p.all_notes_off())
    }
    pub fn set_param(&mut self, index: usize, value: f32) {
        each!(self, p => p.set_param(index, value))
    }
    pub fn set_params(&mut self, values: &[f32]) {
        each!(self, p => p.set_params(values))
    }
    pub fn process(&mut self, input: Option<&[f32]>, out: &mut [f32], frames: usize, add: bool) {
        each!(self, p => p.process(input, out, frames, add))
    }
    pub fn process_in_place(&mut self, io: &mut [f32], frames: usize) {
        each!(self, p => p.process_in_place(io, frames))
    }
    pub fn ids(&self) -> &[u32] {
        each!(self, p => p.ids())
    }
    /// What it has besides its main sound, this block and as it's filled.
    pub fn wire(&mut self) -> &mut Wire {
        each!(self, p => p.wire())
    }
    pub fn wired(&self) -> &Wire {
        each!(self, p => p.wired())
    }
    /// A block starts, there in the song.
    pub fn begin(&mut self, now: Now) {
        self.wire().begin(now)
    }
    /// Frames it delays its sound by.
    pub fn latency(&self) -> u32 {
        each!(self, p => p.latency())
    }
}

/// Each plugin's parameters, by its file and its id there.
type ParamsTable = HashMap<(PathBuf, String), &'static [ParamSpec]>;

static PARAMS_TABLE: OnceLock<Mutex<ParamsTable>> = OnceLock::new();

/// Remember (and hand out) a plugin type's parameters.
pub fn params_for(path: &Path, id: &str, params: Option<&[Param]>) -> Option<&'static [ParamSpec]> {
    let t = PARAMS_TABLE.get_or_init(Default::default);
    let mut t = t.lock().unwrap();
    let key = (path.to_path_buf(), id.to_string());
    if let Some(p) = t.get(&key) {
        return Some(p);
    }
    let p = params?;
    let leaked: &'static [ParamSpec] =
        Box::leak(p.iter().map(|x| x.spec.clone()).collect::<Vec<_>>().into_boxed_slice());
    t.insert(key, leaked);
    Some(leaked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ours() -> Option<PathBuf> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin/build/prismo.clap");
        p.exists().then_some(p)
    }

    #[test]
    fn listings_read_back() {
        let l = parse_listing("/a/b.clap#com.x.synth\tSynth\tX\tinstrument\n/a/c.vst3#ABCD\tVerb\tY\n");
        assert_eq!(l.len(), 2);
        assert!(l[0].instrument && !l[1].instrument);
        assert_eq!((l[1].path.to_str(), l[1].id.as_str(), l[1].name.as_str()), (Some("/a/c.vst3"), "ABCD", "Verb"));
    }

    #[test]
    fn hosts_prismos_own_plugins() {
        let Some(path) = ours() else {
            eprintln!("skipped: build plugin/ first");
            return;
        };
        let list = list(&path).unwrap();
        assert_eq!(list.len(), 3, "{list:?}");
        assert!(list.iter().all(|i| i.instrument));
        let synth = list
            .iter()
            .find(|i| i.name.contains("Prism") && !i.name.contains("Kit") && !i.name.contains("Sampler"))
            .unwrap();
        let (inst, mut proc) = load(&path, &synth.id, 48000.0, 256).unwrap();
        assert!(inst.params.len() > 100);
        proc.note_on(60, 1.0);
        let mut out = vec![0f32; 2 * 4800];
        proc.process(None, &mut out, 4800, false);
        let rms = (out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32).sqrt();
        assert!(rms > 1e-3, "it plays: {rms}");
        // State round trip
        let s = inst.save().expect("a state");
        assert!(!s.is_empty());
        assert!(inst.load_state(&s));
        // A parameter change lands.
        let i = inst.params.iter().position(|p| p.spec.label.to_lowercase().contains("cutoff")).unwrap_or(0);
        proc.set_param(i, inst.params[i].spec.min);
        proc.process(None, &mut out, 256, false);
        let v = inst.value(inst.params[i].id).unwrap();
        assert!((v - inst.params[i].spec.min).abs() < 1e-3, "{v}");
        inst.idle();
        drop(proc);
        drop(inst);
    }
}
