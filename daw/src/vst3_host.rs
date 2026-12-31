// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Hosting VST3 plugins, beside CLAP (`clap_host`, which hands out both behind one face).
//!
//! A VST3 plugin is two objects: the component, which makes the sound on the audio thread, and
//! the edit controller, which owns the parameters and the window on the UI thread (often one
//! object playing both parts). The `Instance` is the UI side (parameters, state, the window,
//! its run loop on Linux); the `Processor` is the audio side (notes and parameter changes in,
//! sound out). They share the plugin through an `Arc`. Parameter moves cross between the two
//! through lock-free queues: the plugin's own window reaches the sound, and the DAW's knobs
//! and automation reach the window.
//!
//! Parameters are shown as VST3 has them: 0..1, or a list of steps by index.

#![allow(non_upper_case_globals)]

use std::cell::{Cell, RefCell, UnsafeCell};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use vst3::Steinberg::Linux::{IEventHandlerTrait, ITimerHandlerTrait};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComWrapper, Interface};

use crate::clap_host::{Info, Param};
use crate::instrument::Expression;
use crate::model::Ctl;
use crate::params::ParamSpec;
use crate::wire::{Moves, Offers, Ports, Wire, named};

// ---- modules -------------------------------------------------------------------------------

/// A .vst3 file, open, its entry called (once, however many plugins use it).
pub struct Module {
    lib: libloading::Library,
    factory: std::mem::ManuallyDrop<ComPtr<IPluginFactory>>,
}

unsafe impl Send for Module {}
unsafe impl Sync for Module {}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            // The factory goes before the module's exit.
            std::mem::ManuallyDrop::drop(&mut self.factory);
            let exit: Option<libloading::Symbol<unsafe extern "C" fn() -> bool>> = if cfg!(target_os = "macos") {
                self.lib.get(b"bundleExit\0").ok()
            } else if cfg!(windows) {
                self.lib.get(b"ExitDll\0").ok()
            } else {
                self.lib.get(b"ModuleExit\0").ok()
            };
            if let Some(e) = exit {
                e();
            }
        }
    }
}

/// The binary inside a .vst3 bundle (a single file on Windows can be the .vst3 itself).
fn binary(path: &Path) -> PathBuf {
    if !path.is_dir() {
        return path.to_path_buf();
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let c = path.join("Contents");
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    let tries = if cfg!(target_os = "macos") {
        vec![c.join("MacOS").join(&name)]
    } else if cfg!(windows) {
        vec![c.join(format!("{arch}-win")).join(format!("{name}.vst3"))]
    } else {
        vec![c.join(format!("{arch}-linux")).join(format!("{name}.so"))]
    };
    tries.into_iter().find(|p| p.exists()).unwrap_or_else(|| path.to_path_buf())
}

#[cfg(target_os = "macos")]
mod cf {
    use std::ffi::c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub fn CFURLCreateFromFileSystemRepresentation(
            a: *const c_void,
            buf: *const u8,
            len: isize,
            dir: u8,
        ) -> *const c_void;
        pub fn CFBundleCreate(a: *const c_void, url: *const c_void) -> *mut c_void;
        pub fn CFRelease(x: *const c_void);
    }
}

pub fn module(path: &Path) -> Result<Arc<Module>, String> {
    static OPEN: OnceLock<Mutex<HashMap<PathBuf, Weak<Module>>>> = OnceLock::new();
    let open = OPEN.get_or_init(Default::default);
    let mut open = open.lock().unwrap();
    if let Some(m) = open.get(path).and_then(Weak::upgrade) {
        return Ok(m);
    }
    let lib = unsafe { libloading::Library::new(binary(path)) }.map_err(|e| format!("can't load it: {e}"))?;
    unsafe {
        #[cfg(target_os = "macos")]
        {
            let entry: libloading::Symbol<unsafe extern "C" fn(*mut c_void) -> bool> =
                lib.get(b"bundleEntry\0").map_err(|_| "not a VST3 plugin".to_string())?;
            let p = path.to_string_lossy();
            let url = cf::CFURLCreateFromFileSystemRepresentation(ptr::null(), p.as_ptr(), p.len() as isize, 1);
            let bundle = cf::CFBundleCreate(ptr::null(), url);
            cf::CFRelease(url);
            if !entry(bundle) {
                return Err("it wouldn't start".into());
            }
        }
        #[cfg(windows)]
        {
            if let Ok(init) = lib.get::<unsafe extern "C" fn() -> bool>(b"InitDll\0") {
                init();
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Ok(entry) = lib.get::<unsafe extern "C" fn(*mut c_void) -> bool>(b"ModuleEntry\0") {
                // It wants its own handle.
                let name = CString::new(binary(path).to_string_lossy().as_bytes()).unwrap_or_default();
                let h = libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD);
                if !entry(h) {
                    return Err("it wouldn't start".into());
                }
            }
        }
        let get: libloading::Symbol<unsafe extern "C" fn() -> *mut IPluginFactory> =
            lib.get(b"GetPluginFactory\0").map_err(|_| "not a VST3 plugin".to_string())?;
        let factory = ComPtr::from_raw(get()).ok_or("it has no plugins")?;
        let m = Arc::new(Module { lib, factory: std::mem::ManuallyDrop::new(factory) });
        open.insert(path.to_path_buf(), Arc::downgrade(&m));
        Ok(m)
    }
}

fn cstr(b: &[c_char]) -> String {
    let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..n].iter().map(|c| *c as u8).collect::<Vec<_>>()).into_owned()
}
fn wstr(b: &[TChar]) -> String {
    let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}
fn tuid_hex(t: &TUID) -> String {
    t.iter().map(|b| format!("{:02X}", *b as u8)).collect()
}
fn hex_tuid(s: &str) -> Option<TUID> {
    if s.len() != 32 {
        return None;
    }
    let mut t: TUID = [0; 16];
    for (i, x) in t.iter_mut().enumerate() {
        *x = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()? as c_char;
    }
    Some(t)
}
fn iid<I: Interface>() -> TUID {
    let mut t: TUID = [0; 16];
    for (i, b) in I::IID.iter().enumerate() {
        t[i] = *b as c_char;
    }
    t
}

/// What a .vst3 offers: its audio classes (instruments and effects).
pub fn list(path: &Path) -> Result<Vec<Info>, String> {
    let m = module(path)?;
    let f = &m.factory;
    let f2 = f.cast::<IPluginFactory2>();
    let mut fi: PFactoryInfo = unsafe { std::mem::zeroed() };
    unsafe { f.getFactoryInfo(&mut fi) };
    let vendor = cstr(&fi.vendor);
    let n = unsafe { f.countClasses() };
    let mut out = Vec::new();
    for i in 0..n {
        let mut ci: PClassInfo = unsafe { std::mem::zeroed() };
        if unsafe { f.getClassInfo(i, &mut ci) } != kResultOk {
            continue;
        }
        if cstr(&ci.category) != "Audio Module Class" {
            continue;
        }
        let mut sub = String::new();
        let mut v = vendor.clone();
        if let Some(f2) = &f2 {
            let mut c2: PClassInfo2 = unsafe { std::mem::zeroed() };
            if unsafe { f2.getClassInfo2(i, &mut c2) } == kResultOk {
                sub = cstr(&c2.subCategories);
                let cv = cstr(&c2.vendor);
                if !cv.is_empty() {
                    v = cv;
                }
            }
        }
        out.push(Info {
            path: path.to_path_buf(),
            id: tuid_hex(&ci.cid),
            name: cstr(&ci.name),
            vendor: v,
            instrument: sub.split('|').any(|s| s == "Instrument"),
        });
    }
    Ok(out)
}

/// Where VST3 plugins are kept on this system (and in VST3_PATH).
pub fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        std::env::var_os("VST3_PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        if let Some(h) = &home {
            v.push(h.join("Library/Audio/Plug-Ins/VST3"));
        }
        v.push("/Library/Audio/Plug-Ins/VST3".into());
    } else if cfg!(windows) {
        if let Some(c) = std::env::var_os("COMMONPROGRAMFILES") {
            v.push(PathBuf::from(c).join("VST3"));
        }
    } else {
        if let Some(h) = &home {
            v.push(h.join(".vst3"));
        }
        v.push("/usr/lib/vst3".into());
        v.push("/usr/local/lib/vst3".into());
    }
    v
}

// ---- what the host gives the plugin ------------------------------------------------------------

/// The host itself: its name, and messages for plugins whose two halves talk.
struct HostApp;

impl Class for HostApp {
    type Interfaces = (IHostApplication,);
}

impl IHostApplicationTrait for HostApp {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        let s: Vec<u16> = "Prismo".encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            for (i, c) in s.iter().enumerate() {
                (*name)[i] = *c as TChar;
            }
        }
        kResultOk
    }
    unsafe fn createInstance(&self, cid: *mut TUID, _iid: *mut TUID, obj: *mut *mut c_void) -> tresult {
        unsafe {
            let cid = *cid;
            if cid == iid::<IMessage>() {
                let m = ComWrapper::new(Message {
                    id: RefCell::new(CString::default()),
                    attrs: ComWrapper::new(Attrs::default()),
                });
                *obj = m.to_com_ptr::<IMessage>().unwrap().into_raw() as *mut c_void;
                kResultOk
            } else if cid == iid::<IAttributeList>() {
                let a = ComWrapper::new(Attrs::default());
                *obj = a.to_com_ptr::<IAttributeList>().unwrap().into_raw() as *mut c_void;
                kResultOk
            } else {
                *obj = ptr::null_mut();
                kNoInterface
            }
        }
    }
}

struct Message {
    id: RefCell<CString>,
    attrs: ComWrapper<Attrs>,
}
impl Class for Message {
    type Interfaces = (IMessage,);
}
impl IMessageTrait for Message {
    unsafe fn getMessageID(&self) -> FIDString {
        self.id.borrow().as_ptr()
    }
    unsafe fn setMessageID(&self, id: FIDString) {
        if !id.is_null() {
            *self.id.borrow_mut() = unsafe { CStr::from_ptr(id) }.to_owned();
        }
    }
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.attrs.as_com_ref::<IAttributeList>().map(|r| r.as_ptr()).unwrap_or(ptr::null_mut())
    }
}

#[derive(Clone)]
enum Attr {
    Int(i64),
    Float(f64),
    Str(Vec<TChar>),
    Bin(Vec<u8>),
}

#[derive(Default)]
struct Attrs {
    map: RefCell<HashMap<String, Attr>>,
}
impl Class for Attrs {
    type Interfaces = (IAttributeList,);
}
fn key(id: *const c_char) -> String {
    if id.is_null() { String::new() } else { unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned() }
}
impl IAttributeListTrait for Attrs {
    unsafe fn setInt(&self, id: IAttributeList_::AttrID, value: int64) -> tresult {
        self.map.borrow_mut().insert(key(id), Attr::Int(value));
        kResultOk
    }
    unsafe fn getInt(&self, id: IAttributeList_::AttrID, value: *mut int64) -> tresult {
        match self.map.borrow().get(&key(id)) {
            Some(Attr::Int(v)) => {
                unsafe { *value = *v };
                kResultOk
            }
            _ => kResultFalse,
        }
    }
    unsafe fn setFloat(&self, id: IAttributeList_::AttrID, value: f64) -> tresult {
        self.map.borrow_mut().insert(key(id), Attr::Float(value));
        kResultOk
    }
    unsafe fn getFloat(&self, id: IAttributeList_::AttrID, value: *mut f64) -> tresult {
        match self.map.borrow().get(&key(id)) {
            Some(Attr::Float(v)) => {
                unsafe { *value = *v };
                kResultOk
            }
            _ => kResultFalse,
        }
    }
    unsafe fn setString(&self, id: IAttributeList_::AttrID, s: *const TChar) -> tresult {
        let mut v = Vec::new();
        if !s.is_null() {
            let mut i = 0;
            loop {
                let c = unsafe { *s.add(i) };
                v.push(c);
                if c == 0 {
                    break;
                }
                i += 1;
            }
        }
        self.map.borrow_mut().insert(key(id), Attr::Str(v));
        kResultOk
    }
    unsafe fn getString(&self, id: IAttributeList_::AttrID, s: *mut TChar, size: uint32) -> tresult {
        match self.map.borrow().get(&key(id)) {
            Some(Attr::Str(v)) => {
                let n = (size as usize / 2).min(v.len());
                unsafe { ptr::copy_nonoverlapping(v.as_ptr(), s, n) };
                if n > 0 && n == size as usize / 2 {
                    unsafe { *s.add(n - 1) = 0 };
                }
                kResultOk
            }
            _ => kResultFalse,
        }
    }
    unsafe fn setBinary(&self, id: IAttributeList_::AttrID, data: *const c_void, size: uint32) -> tresult {
        let v = unsafe { std::slice::from_raw_parts(data as *const u8, size as usize) }.to_vec();
        self.map.borrow_mut().insert(key(id), Attr::Bin(v));
        kResultOk
    }
    unsafe fn getBinary(&self, id: IAttributeList_::AttrID, data: *mut *const c_void, size: *mut uint32) -> tresult {
        // The bytes stay in the map, which outlives the call.
        match self.map.borrow().get(&key(id)) {
            Some(Attr::Bin(v)) => {
                unsafe {
                    *data = v.as_ptr() as *const c_void;
                    *size = v.len() as u32;
                }
                kResultOk
            }
            _ => kResultFalse,
        }
    }
}

/// Bytes a plugin writes its state into, or reads it back from.
#[derive(Default)]
struct Stream {
    data: RefCell<Vec<u8>>,
    at: Cell<usize>,
}
impl Class for Stream {
    type Interfaces = (IBStream,);
}
impl IBStreamTrait for Stream {
    unsafe fn read(&self, buffer: *mut c_void, n: int32, read: *mut int32) -> tresult {
        let d = self.data.borrow();
        let at = self.at.get();
        let k = (n.max(0) as usize).min(d.len().saturating_sub(at));
        unsafe { ptr::copy_nonoverlapping(d.as_ptr().add(at), buffer as *mut u8, k) };
        self.at.set(at + k);
        if !read.is_null() {
            unsafe { *read = k as i32 };
        }
        kResultOk
    }
    unsafe fn write(&self, buffer: *mut c_void, n: int32, written: *mut int32) -> tresult {
        let mut d = self.data.borrow_mut();
        let at = self.at.get();
        let n = n.max(0) as usize;
        if d.len() < at + n {
            d.resize(at + n, 0);
        }
        unsafe { ptr::copy_nonoverlapping(buffer as *const u8, d.as_mut_ptr().add(at), n) };
        self.at.set(at + n);
        if !written.is_null() {
            unsafe { *written = n as i32 };
        }
        kResultOk
    }
    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let len = self.data.borrow().len() as i64;
        let base = match mode as u32 {
            IBStream_::IStreamSeekMode_::kIBSeekCur => self.at.get() as i64,
            IBStream_::IStreamSeekMode_::kIBSeekEnd => len,
            _ => 0,
        };
        let p = (base + pos).clamp(0, len.max(base + pos));
        self.at.set(p as usize);
        if !result.is_null() {
            unsafe { *result = p };
        }
        kResultOk
    }
    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        if !pos.is_null() {
            unsafe { *pos = self.at.get() as i64 };
        }
        kResultOk
    }
}

fn stream(data: Vec<u8>) -> ComWrapper<Stream> {
    ComWrapper::new(Stream { data: RefCell::new(data), at: Cell::new(0) })
}
fn stream_ptr(s: &ComWrapper<Stream>) -> *mut IBStream {
    s.as_com_ref::<IBStream>().unwrap().as_ptr()
}

/// The UI thread's end of the parameter queues, and what the plugin's window asks of us.
struct Handler {
    /// Moves made in the plugin's window, for the sound.
    to_audio: Mutex<rtrb::Producer<(u32, f64)>>,
    restart: AtomicBool,
    dirty: AtomicBool,
    moves: Moves,
}
impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}
impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, _: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn performEdit(&self, id: ParamID, v: ParamValue) -> tresult {
        let _ = self.to_audio.lock().unwrap().push((id, v));
        self.moves.put(id, v);
        self.dirty.store(true, Ordering::Relaxed);
        kResultOk
    }
    unsafe fn endEdit(&self, _: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn restartComponent(&self, _: int32) -> tresult {
        self.restart.store(true, Ordering::Relaxed);
        kResultOk
    }
}

/// The window's frame: resizing, and (on Linux) the run loop it schedules its work on.
#[derive(Default)]
struct Frame {
    resize: Mutex<Option<(u32, u32)>>,
    handlers: RefCell<Vec<(ComPtr<Linux::IEventHandler>, i32)>>,
    timers: RefCell<Vec<(ComPtr<Linux::ITimerHandler>, Duration, Instant)>>,
}
impl Class for Frame {
    type Interfaces = (IPlugFrame, Linux::IRunLoop);
}
impl IPlugFrameTrait for Frame {
    unsafe fn resizeView(&self, view: *mut IPlugView, size: *mut ViewRect) -> tresult {
        unsafe {
            let r = *size;
            *self.resize.lock().unwrap() = Some(((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32));
            if let Some(v) = vst3::ComRef::<IPlugView>::from_raw(view) {
                v.onSize(size);
            }
        }
        kResultOk
    }
}
impl Linux::IRunLoopTrait for Frame {
    unsafe fn registerEventHandler(&self, h: *mut Linux::IEventHandler, fd: Linux::FileDescriptor) -> tresult {
        match unsafe { vst3::ComRef::from_raw(h) } {
            Some(r) => {
                self.handlers.borrow_mut().push((r.to_com_ptr(), fd));
                kResultOk
            }
            None => kInvalidArgument,
        }
    }
    unsafe fn unregisterEventHandler(&self, h: *mut Linux::IEventHandler) -> tresult {
        self.handlers.borrow_mut().retain(|(x, _)| x.as_ptr() != h);
        kResultOk
    }
    unsafe fn registerTimer(&self, h: *mut Linux::ITimerHandler, ms: Linux::TimerInterval) -> tresult {
        match unsafe { vst3::ComRef::from_raw(h) } {
            Some(r) => {
                let every = Duration::from_millis(ms.max(1));
                self.timers.borrow_mut().push((r.to_com_ptr(), every, Instant::now() + every));
                kResultOk
            }
            None => kInvalidArgument,
        }
    }
    unsafe fn unregisterTimer(&self, h: *mut Linux::ITimerHandler) -> tresult {
        self.timers.borrow_mut().retain(|(x, _, _)| x.as_ptr() != h);
        kResultOk
    }
}

// ---- what the audio thread hands the plugin each block -----------------------------------------

const MAX_EVENTS: usize = 512;
const MAX_CHANGES: usize = 128;
const MAX_POINTS: usize = 16;

struct Events {
    list: UnsafeCell<Vec<Event>>,
}
impl Class for Events {
    type Interfaces = (IEventList,);
}
impl IEventListTrait for Events {
    unsafe fn getEventCount(&self) -> int32 {
        unsafe { (*self.list.get()).len() as i32 }
    }
    unsafe fn getEvent(&self, i: int32, e: *mut Event) -> tresult {
        match unsafe { (&*self.list.get()).get(i as usize) } {
            Some(x) => {
                unsafe { *e = *x };
                kResultOk
            }
            None => kInvalidArgument,
        }
    }
    unsafe fn addEvent(&self, e: *mut Event) -> tresult {
        let l = unsafe { &mut *self.list.get() };
        if l.len() < l.capacity() {
            l.push(unsafe { *e });
            kResultOk
        } else {
            kResultFalse
        }
    }
}

struct Queue {
    id: Cell<u32>,
    points: UnsafeCell<Vec<(i32, f64)>>,
}
impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}
impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id.get()
    }
    unsafe fn getPointCount(&self) -> int32 {
        unsafe { (*self.points.get()).len() as i32 }
    }
    unsafe fn getPoint(&self, i: int32, offset: *mut int32, value: *mut ParamValue) -> tresult {
        match unsafe { (&*self.points.get()).get(i as usize) } {
            Some((o, v)) => {
                unsafe {
                    *offset = *o;
                    *value = *v;
                }
                kResultOk
            }
            None => kInvalidArgument,
        }
    }
    unsafe fn addPoint(&self, offset: int32, value: ParamValue, index: *mut int32) -> tresult {
        let p = unsafe { &mut *self.points.get() };
        if p.len() >= p.capacity() {
            return kResultFalse;
        }
        p.push((offset, value));
        if !index.is_null() {
            unsafe { *index = p.len() as i32 - 1 };
        }
        kResultOk
    }
}

struct Changes {
    queues: Vec<ComWrapper<Queue>>,
    used: Cell<usize>,
}
impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}
impl Changes {
    fn new() -> ComWrapper<Changes> {
        ComWrapper::new(Changes {
            queues: (0..MAX_CHANGES)
                .map(|_| {
                    ComWrapper::new(Queue { id: Cell::new(0), points: UnsafeCell::new(Vec::with_capacity(MAX_POINTS)) })
                })
                .collect(),
            used: Cell::new(0),
        })
    }
    fn clear(&self) {
        for q in &self.queues[..self.used.get()] {
            unsafe { (*q.points.get()).clear() };
        }
        self.used.set(0);
    }
    /// A value for a parameter at the start of the block (its last, if it has several).
    fn set(&self, id: u32, v: f64) {
        let n = self.used.get();
        let q = match self.queues[..n].iter().find(|q| q.id.get() == id) {
            Some(q) => q,
            None if n < self.queues.len() => {
                self.used.set(n + 1);
                self.queues[n].id.set(id);
                &self.queues[n]
            }
            None => return,
        };
        let p = unsafe { &mut *q.points.get() };
        p.clear();
        p.push((0, v));
    }
}
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> int32 {
        self.used.get() as i32
    }
    unsafe fn getParameterData(&self, i: int32) -> *mut IParamValueQueue {
        if (i as usize) < self.used.get() {
            self.queues[i as usize].as_com_ref::<IParamValueQueue>().unwrap().as_ptr()
        } else {
            ptr::null_mut()
        }
    }
    unsafe fn addParameterData(&self, id: *const ParamID, index: *mut int32) -> *mut IParamValueQueue {
        let id = unsafe { *id };
        let n = self.used.get();
        let i = match self.queues[..n].iter().position(|q| q.id.get() == id) {
            Some(i) => i,
            None if n < self.queues.len() => {
                self.used.set(n + 1);
                self.queues[n].id.set(id);
                unsafe { (*self.queues[n].points.get()).clear() };
                n
            }
            None => return ptr::null_mut(),
        };
        if !index.is_null() {
            unsafe { *index = i as i32 };
        }
        self.queues[i].as_com_ref::<IParamValueQueue>().unwrap().as_ptr()
    }
}

// ---- a plugin --------------------------------------------------------------------------------

struct Shared {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: ComPtr<IEditController>,
    /// The controller is the component (one object).
    single: bool,
    _host: ComWrapper<HostApp>,
    handler: ComWrapper<Handler>,
    frame: ComWrapper<Frame>,
    view: Mutex<Option<ComPtr<IPlugView>>>,
    _module: Arc<Module>,
    processing: AtomicBool,
}
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            if let Some(v) = self.view.lock().unwrap().take() {
                v.removed();
            }
            if self.processing.load(Ordering::Relaxed) {
                self.processor.setProcessing(0);
            }
            self.component.setActive(0);
            if !self.single
                && let (Some(a), Some(b)) =
                    (self.component.cast::<IConnectionPoint>(), self.controller.cast::<IConnectionPoint>())
            {
                a.disconnect(b.as_ptr());
                b.disconnect(a.as_ptr());
            }
            self.controller.setComponentHandler(ptr::null_mut());
            if !self.single {
                self.controller.terminate();
            }
            self.component.terminate();
        }
    }
}

/// The UI thread's end.
pub struct Instance {
    shared: Arc<Shared>,
    pub info: Info,
    pub params: Vec<Param>,
    pub offers: Offers,
    /// Steps per parameter, by id (0: continuous).
    steps: HashMap<u32, i32>,
    /// Values the DAW set on the sound, for the controller (so the window shows them).
    from_audio: Mutex<rtrb::Consumer<(u32, f64)>>,
}

/// The audio thread's end.
pub struct Processor {
    shared: Arc<Shared>,
    events: ComWrapper<Events>,
    out_events: ComWrapper<Events>,
    changes: ComWrapper<Changes>,
    out_changes: ComWrapper<Changes>,
    from_ui: rtrb::Consumer<(u32, f64)>,
    to_ui: rtrb::Producer<(u32, f64)>,
    ins: Ports,
    outs: Ports,
    in_bufs: Vec<AudioBusBuffers>,
    out_bufs: Vec<AudioBusBuffers>,
    block: usize,
    wire: Wire,
    ids: Vec<u32>,
    steps: Vec<i32>,
    last: Vec<f32>,
    rate: f64,
    time: i64,
    started: bool,
    latency: u32,
    /// The parameter each controller moves (then pressure, and the pitch wheel).
    controllers: Vec<Option<u32>>,
}
unsafe impl Send for Processor {}

fn to_norm(steps: i32, v: f32) -> f64 {
    if steps > 0 { (v as f64 / steps as f64).clamp(0.0, 1.0) } else { (v as f64).clamp(0.0, 1.0) }
}
fn from_norm(steps: i32, v: f64) -> f32 {
    if steps > 0 { (v * steps as f64).round() as f32 } else { v as f32 }
}

/// Load a plugin: made, initialised and set going at `rate` for blocks up to `max_block`.
pub fn load(path: &Path, id: &str, rate: f64, max_block: usize) -> Result<(Instance, Processor), String> {
    let m = module(path)?;
    let info =
        list(path)?.into_iter().find(|i| i.id == id).ok_or_else(|| format!("{} has no plugin {id}", path.display()))?;
    let cid = hex_tuid(id).ok_or("a bad plugin id")?;
    let host = ComWrapper::new(HostApp);
    let host_ptr = host.as_com_ref::<IHostApplication>().unwrap().as_ptr() as *mut FUnknown;
    unsafe {
        let mut obj: *mut c_void = ptr::null_mut();
        let ciid = iid::<IComponent>();
        if m.factory.createInstance(cid.as_ptr(), ciid.as_ptr(), &mut obj) != kResultOk || obj.is_null() {
            return Err("it wouldn't make the plugin".into());
        }
        let component = ComPtr::<IComponent>::from_raw(obj as *mut IComponent).ok_or("no component")?;
        if component.initialize(host_ptr) != kResultOk {
            return Err("the plugin wouldn't start".into());
        }
        let processor = component.cast::<IAudioProcessor>().ok_or("it doesn't make sound")?;
        let (controller, single) = match component.cast::<IEditController>() {
            Some(c) => (c, true),
            None => {
                let mut ccid: TUID = [0; 16];
                if component.getControllerClassId(&mut ccid) != kResultOk {
                    return Err("it has no controller".into());
                }
                let mut obj: *mut c_void = ptr::null_mut();
                let eiid = iid::<IEditController>();
                if m.factory.createInstance(ccid.as_ptr(), eiid.as_ptr(), &mut obj) != kResultOk || obj.is_null() {
                    return Err("its controller wouldn't start".into());
                }
                let c = ComPtr::<IEditController>::from_raw(obj as *mut IEditController).ok_or("no controller")?;
                if c.initialize(host_ptr) != kResultOk {
                    return Err("its controller wouldn't start".into());
                }
                (c, false)
            }
        };
        if !single
            && let (Some(a), Some(b)) = (component.cast::<IConnectionPoint>(), controller.cast::<IConnectionPoint>())
        {
            a.connect(b.as_ptr());
            b.connect(a.as_ptr());
        }
        // The controller learns the component's state.
        let s = stream(Vec::new());
        if component.getState(stream_ptr(&s)) == kResultOk {
            s.at.set(0);
            controller.setComponentState(stream_ptr(&s));
        }
        let (to_audio, from_ui) = rtrb::RingBuffer::new(1024);
        let (to_ui, from_audio) = rtrb::RingBuffer::new(4096);
        let handler = ComWrapper::new(Handler {
            to_audio: Mutex::new(to_audio),
            restart: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
            moves: Moves::default(),
        });
        controller.setComponentHandler(handler.as_com_ref::<IComponentHandler>().unwrap().as_ptr());

        // Buses: every output it has, the first input, notes in and out.
        let count = |t: i32, d: i32| component.getBusCount(t, d);
        let inputs = count(MediaTypes_::kAudio as i32, BusDirections_::kInput as i32);
        let outputs = count(MediaTypes_::kAudio as i32, BusDirections_::kOutput as i32);
        let mut want_in: Vec<SpeakerArrangement> = vec![SpeakerArr::kStereo; inputs.max(0) as usize];
        let mut want_out: Vec<SpeakerArrangement> = vec![SpeakerArr::kStereo; outputs.max(0) as usize];
        processor.setBusArrangements(want_in.as_mut_ptr(), inputs, want_out.as_mut_ptr(), outputs);
        for i in 0..inputs.min(1) {
            component.activateBus(MediaTypes_::kAudio as i32, BusDirections_::kInput as i32, i, 1);
        }
        for i in 0..outputs.min(crate::wire::OUTS as i32 + 1) {
            component.activateBus(MediaTypes_::kAudio as i32, BusDirections_::kOutput as i32, i, 1);
        }
        if count(MediaTypes_::kEvent as i32, BusDirections_::kInput as i32) > 0 {
            component.activateBus(MediaTypes_::kEvent as i32, BusDirections_::kInput as i32, 0, 1);
        }
        let notes = count(MediaTypes_::kEvent as i32, BusDirections_::kOutput as i32) > 0;
        if notes {
            component.activateBus(MediaTypes_::kEvent as i32, BusDirections_::kOutput as i32, 0, 1);
        }
        // Asked for in stereo; as many channels as it settled on.
        let buses = |dir: i32, n: i32| -> Vec<(String, usize)> {
            (0..n)
                .map(|i| {
                    let mut b: BusInfo = std::mem::zeroed();
                    if component.getBusInfo(MediaTypes_::kAudio as i32, dir, i, &mut b) != kResultOk {
                        return (String::new(), 2);
                    }
                    let name: Vec<u16> = b.name.iter().copied().take_while(|c| *c != 0).collect();
                    (String::from_utf16_lossy(&name), b.channelCount.clamp(0, 64) as usize)
                })
                .collect()
        };
        let in_buses = buses(BusDirections_::kInput as i32, inputs);
        let out_buses = buses(BusDirections_::kOutput as i32, outputs);
        let offers = Offers {
            outs: out_buses.iter().enumerate().skip(1).take(crate::wire::OUTS).map(|(k, (n, _))| named(n, k)).collect(),
            notes,
        };
        let ports = |b: &[(String, usize)]| {
            let mut p = Ports::new(&b.iter().map(|x| x.1).collect::<Vec<_>>(), max_block);
            let bufs: Vec<AudioBusBuffers> = (0..p.len())
                .map(|k| {
                    let (channels, n) = p.of(k);
                    AudioBusBuffers {
                        numChannels: n as i32,
                        silenceFlags: 0,
                        __field0: AudioBusBuffers__type0 { channelBuffers32: channels },
                    }
                })
                .collect();
            (p, bufs)
        };
        let ((ins, in_bufs), (outs, out_bufs)) = (ports(&in_buses), ports(&out_buses));
        let mut setup = ProcessSetup {
            processMode: ProcessModes_::kRealtime as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: max_block as i32,
            sampleRate: rate,
        };
        if processor.setupProcessing(&mut setup) != kResultOk {
            return Err("it won't run at this rate".into());
        }
        if component.setActive(1) != kResultOk {
            return Err("the plugin wouldn't start".into());
        }
        let shared = Arc::new(Shared {
            component,
            processor,
            controller,
            single,
            _host: host,
            handler,
            frame: ComWrapper::new(Frame::default()),
            view: Mutex::new(None),
            _module: m,
            processing: AtomicBool::new(false),
        });
        let mut inst = Instance {
            shared: shared.clone(),
            info,
            params: Vec::new(),
            offers,
            steps: HashMap::new(),
            from_audio: Mutex::new(from_audio),
        };
        inst.read_params();
        let ids: Vec<u32> = inst.params.iter().map(|p| p.id).collect();
        let steps: Vec<i32> = ids.iter().map(|i| inst.steps.get(i).copied().unwrap_or(0)).collect();
        let last = inst.params.iter().map(|p| inst.value(p.id).unwrap_or(p.spec.def)).collect();
        let latency = inst.shared.processor.getLatencySamples();
        let map = shared.controller.cast::<IMidiMapping>();
        let controllers = (0..130i16)
            .map(|n| {
                let mut id = 0u32;
                let r = map.as_ref()?.getMidiControllerAssignment(0, 0, n, &mut id);
                (r == kResultOk).then_some(id)
            })
            .collect();
        let proc = Processor {
            shared,
            controllers,
            events: ComWrapper::new(Events { list: UnsafeCell::new(Vec::with_capacity(MAX_EVENTS)) }),
            out_events: ComWrapper::new(Events { list: UnsafeCell::new(Vec::with_capacity(MAX_EVENTS)) }),
            changes: Changes::new(),
            out_changes: Changes::new(),
            from_ui,
            to_ui,
            wire: Wire::new(inst.offers.outs.len(), max_block),
            ins,
            outs,
            in_bufs,
            out_bufs,
            block: max_block,
            ids,
            steps,
            last,
            rate,
            time: 0,
            started: false,
            latency,
        };
        Ok((inst, proc))
    }
}

impl Instance {
    fn read_params(&mut self) {
        let c = &self.shared.controller;
        let n = unsafe { c.getParameterCount() };
        let mut out = Vec::new();
        for i in 0..n {
            let mut pi: ParameterInfo = unsafe { std::mem::zeroed() };
            if unsafe { c.getParameterInfo(i, &mut pi) } != kResultOk {
                continue;
            }
            let flags = pi.flags;
            if flags & (ParameterInfo_::ParameterFlags_::kIsHidden | ParameterInfo_::ParameterFlags_::kIsReadOnly) != 0
            {
                continue;
            }
            let steps = pi.stepCount.max(0);
            let units = wstr(&pi.units);
            let mut spec = if steps > 0 {
                ParamSpec::new(
                    &pi.id.to_string(),
                    &wstr(&pi.title),
                    &units,
                    0.0,
                    steps as f32,
                    from_norm(steps, pi.defaultNormalizedValue),
                )
            } else {
                ParamSpec::new(&pi.id.to_string(), &wstr(&pi.title), &units, 0.0, 1.0, pi.defaultNormalizedValue as f32)
            };
            spec.group = "Parameters".into();
            if steps > 0 && steps <= 32 {
                spec.choices = (0..=steps)
                    .map(|k| self.norm_text(pi.id, k as f64 / steps as f64).unwrap_or_else(|| k.to_string()))
                    .collect();
            }
            self.steps.insert(pi.id, steps);
            out.push(Param { id: pi.id, spec });
        }
        self.params = out;
    }

    fn norm_text(&self, id: u32, norm: f64) -> Option<String> {
        let mut s: String128 = [0; 128];
        (unsafe { self.shared.controller.getParamStringByValue(id, norm, &mut s) } == kResultOk).then(|| wstr(&s))
    }

    /// A parameter's value now (a step's index, or 0..1).
    pub fn value(&self, id: u32) -> Option<f32> {
        let steps = self.steps.get(&id).copied().unwrap_or(0);
        Some(from_norm(steps, unsafe { self.shared.controller.getParamNormalized(id) }))
    }

    /// A value as the plugin writes it.
    pub fn text(&self, id: u32, v: f64) -> Option<String> {
        let steps = self.steps.get(&id).copied().unwrap_or(0);
        self.norm_text(id, to_norm(steps, v as f32))
    }

    /// Its state: the component's and the controller's, one after the other.
    pub fn save(&self) -> Option<Vec<u8>> {
        let a = stream(Vec::new());
        if unsafe { self.shared.component.getState(stream_ptr(&a)) } != kResultOk {
            return None;
        }
        let b = stream(Vec::new());
        if !self.shared.single {
            unsafe { self.shared.controller.getState(stream_ptr(&b)) };
        }
        let (a, b) = (a.data.borrow().clone(), b.data.borrow().clone());
        let mut out = b"VST3".to_vec();
        out.extend((a.len() as u32).to_le_bytes());
        out.extend(a);
        out.extend((b.len() as u32).to_le_bytes());
        out.extend(b);
        Some(out)
    }

    /// Load a state it saved.
    pub fn load_state(&self, data: &[u8]) -> bool {
        if data.len() < 8 || &data[..4] != b"VST3" {
            return false;
        }
        let n = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        let Some(a) = data.get(8..8 + n) else { return false };
        let rest = &data[8 + n..];
        let b = if rest.len() >= 4 {
            let m = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
            rest.get(4..4 + m).unwrap_or(&[])
        } else {
            &[]
        };
        unsafe {
            let s = stream(a.to_vec());
            if self.shared.component.setState(stream_ptr(&s)) != kResultOk {
                return false;
            }
            let s = stream(a.to_vec());
            self.shared.controller.setComponentState(stream_ptr(&s));
            if !b.is_empty() && !self.shared.single {
                let s = stream(b.to_vec());
                self.shared.controller.setState(stream_ptr(&s));
            }
        }
        true
    }

    /// Whether its window changed its state since last asked.
    pub fn take_dirty(&self) -> bool {
        self.shared.handler.dirty.swap(false, Ordering::Relaxed)
    }

    /// Controls moved in its window, once let go of.
    pub fn take_moves(&self) -> Vec<(u32, f32)> {
        let steps = |id| self.steps.get(&id).copied().unwrap_or(0);
        self.shared.handler.moves.take().into_iter().map(|(id, v)| (id, from_norm(steps(id), v))).collect()
    }

    /// UI-thread chores: the DAW's moves shown in the controller, and the window's run loop.
    pub fn idle(&self) {
        if let Ok(mut q) = self.from_audio.try_lock() {
            while let Ok((id, v)) = q.pop() {
                unsafe { self.shared.controller.setParamNormalized(id, v) };
            }
        }
        let f = &self.shared.frame;
        let now = Instant::now();
        let due: Vec<ComPtr<Linux::ITimerHandler>> = f
            .timers
            .borrow_mut()
            .iter_mut()
            .filter(|t| t.2 <= now)
            .map(|t| {
                t.2 = now + t.1;
                t.0.clone()
            })
            .collect();
        for t in due {
            unsafe { t.onTimer() };
        }
        #[cfg(unix)]
        {
            let hs: Vec<(ComPtr<Linux::IEventHandler>, i32)> = f.handlers.borrow().clone();
            if !hs.is_empty() {
                let mut polls: Vec<libc::pollfd> =
                    hs.iter().map(|(_, fd)| libc::pollfd { fd: *fd, events: libc::POLLIN, revents: 0 }).collect();
                if unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as _, 0) } > 0 {
                    for (p, (h, fd)) in polls.iter().zip(&hs) {
                        if p.revents != 0 {
                            unsafe { h.onFDIsSet(*fd) };
                        }
                    }
                }
            }
        }
    }

    fn platform() -> &'static CStr {
        if cfg!(target_os = "macos") {
            c"NSView"
        } else if cfg!(windows) {
            c"HWND"
        } else {
            c"X11EmbedWindowID"
        }
    }

    /// The window system its window lives in (VST3 windows always go inside one of ours).
    pub fn gui(&self) -> Option<(&'static CStr, bool)> {
        let v = unsafe { self.shared.controller.createView(c"editor".as_ptr()) };
        let v = unsafe { ComPtr::<IPlugView>::from_raw(v) }?;
        let ok = unsafe { v.isPlatformTypeSupported(Self::platform().as_ptr()) } == kResultTrue;
        let api = if cfg!(target_os = "macos") {
            c"cocoa"
        } else if cfg!(windows) {
            c"win32"
        } else {
            c"x11"
        };
        ok.then_some((api, false))
    }

    /// Open its window inside `parent` (a native window handle). Returns its size.
    pub fn open_gui(&self, parent: Option<usize>) -> Result<(u32, u32), String> {
        let parent = parent.ok_or("it needs a window to live in")?;
        let mut slot = self.shared.view.lock().unwrap();
        unsafe {
            if let Some(v) = slot.take() {
                v.removed();
            }
            let v = ComPtr::<IPlugView>::from_raw(self.shared.controller.createView(c"editor".as_ptr()))
                .ok_or("it has no window")?;
            v.setFrame(self.shared.frame.as_com_ref::<IPlugFrame>().unwrap().as_ptr());
            if v.attached(parent as *mut c_void, Self::platform().as_ptr()) != kResultOk {
                return Err("its window wouldn't go in".into());
            }
            let mut r: ViewRect = std::mem::zeroed();
            v.getSize(&mut r);
            *slot = Some(v);
            Ok(((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32))
        }
    }

    pub fn close_gui(&self) {
        if let Some(v) = self.shared.view.lock().unwrap().take() {
            unsafe {
                v.removed();
                v.setFrame(ptr::null_mut());
            }
        }
    }

    /// A size its window asked for, and whether it closed itself (VST3 windows don't).
    pub fn gui_requests(&self) -> (Option<(u32, u32)>, bool) {
        (self.shared.frame.resize.lock().unwrap().take(), false)
    }
}

impl Processor {
    fn push(&mut self, e: Event) {
        let l = unsafe { &mut *self.events.list.get() };
        if l.len() < l.capacity() {
            l.push(e);
        }
    }

    pub fn note_on(&mut self, key: u8, velocity: f32) {
        let mut e: Event = unsafe { std::mem::zeroed() };
        e.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
        e.__field0.noteOn =
            NoteOnEvent { channel: 0, pitch: key as i16, tuning: 0.0, velocity, length: 0, noteId: key as i32 };
        self.push(e);
    }
    pub fn note_off(&mut self, key: u8) {
        let mut e: Event = unsafe { std::mem::zeroed() };
        e.r#type = Event_::EventTypes_::kNoteOffEvent as u16;
        e.__field0.noteOff =
            NoteOffEvent { channel: 0, pitch: key as i16, velocity: 0.0, noteId: key as i32, tuning: 0.0 };
        self.push(e);
    }
    pub fn control(&mut self, ctl: Ctl, v: f32) {
        // VST3 has no controllers: the plugin says which of its parameters each one is.
        let (n, v) = match ctl {
            Ctl::Pressure => (128, v),
            Ctl::Bend => (129, (v + 1.0) / 2.0),
            Ctl::Cc(n) => (n as usize, v),
        };
        if let Some(id) = self.controllers.get(n).copied().flatten() {
            self.changes.set(id, v.clamp(0.0, 1.0) as f64);
        }
    }
    pub fn expression(&mut self, key: u8, what: Expression, v: f32) {
        let mut e: Event = unsafe { std::mem::zeroed() };
        match what {
            Expression::Pressure => {
                e.r#type = Event_::EventTypes_::kPolyPressureEvent as u16;
                e.__field0.polyPressure =
                    PolyPressureEvent { channel: 0, pitch: key as i16, pressure: v, noteId: key as i32 };
            }
            _ => {
                let bend = what == Expression::Bend;
                e.r#type = Event_::EventTypes_::kNoteExpressionValueEvent as u16;
                e.__field0.noteExpressionValue = NoteExpressionValueEvent {
                    typeId: if bend {
                        NoteExpressionTypeIDs_::kTuningTypeID
                    } else {
                        NoteExpressionTypeIDs_::kBrightnessTypeID
                    },
                    noteId: key as i32,
                    // Tuning is ten octaves each way.
                    value: if bend { 0.5 + v as f64 / 240.0 } else { v as f64 },
                };
            }
        }
        self.push(e);
    }
    pub fn all_notes_off(&mut self) {
        for k in 0..128u8 {
            if unsafe { (*self.events.list.get()).len() } + 1 >= MAX_EVENTS {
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
        let v = to_norm(self.steps[index], value);
        self.changes.set(id, v);
        let _ = self.to_ui.push((id, v));
    }

    pub fn set_params(&mut self, values: &[f32]) {
        for (i, v) in values.iter().enumerate().take(self.ids.len()) {
            if self.last.get(i).is_some_and(|l| l != v) {
                self.set_param(i, *v);
            }
        }
    }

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

    fn run(&mut self, n: usize) {
        let sh = &self.shared;
        if !self.started {
            unsafe { sh.processor.setProcessing(1) };
            sh.processing.store(true, Ordering::Relaxed);
            self.started = true;
        }
        // Moves made in the plugin's window. `last` stays what the song last said: the song hears of
        // these once they're done, and till then what it has isn't to be taken for a move back.
        while let Ok((id, v)) = self.from_ui.pop() {
            self.changes.set(id, v);
        }
        self.outs.clear(n);
        for b in self.in_bufs.iter_mut().chain(&mut self.out_bufs) {
            b.silenceFlags = 0;
        }
        use ProcessContext_::StatesAndFlags_ as Flag;
        let now = self.wire.here();
        let mut ctx: ProcessContext = unsafe { std::mem::zeroed() };
        ctx.sampleRate = self.rate;
        ctx.projectTimeSamples = self.time;
        ctx.continousTimeSamples = self.time;
        ctx.projectTimeMusic = now.beat;
        ctx.barPositionMusic = now.bar;
        ctx.tempo = now.tempo;
        ctx.timeSigNumerator = now.num as i32;
        ctx.timeSigDenominator = now.den as i32;
        ctx.state = Flag::kTempoValid
            | Flag::kTimeSigValid
            | Flag::kProjectTimeMusicValid
            | Flag::kBarPositionValid
            | Flag::kContTimeValid
            | if now.playing != 0 { Flag::kPlaying } else { 0 };
        self.out_changes.clear();
        unsafe { (*self.out_events.list.get()).clear() };
        let list = |b: &mut Vec<AudioBusBuffers>| if b.is_empty() { ptr::null_mut() } else { b.as_mut_ptr() };
        let mut data = ProcessData {
            processMode: ProcessModes_::kRealtime as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: n as i32,
            numInputs: self.in_bufs.len() as i32,
            numOutputs: self.out_bufs.len() as i32,
            inputs: list(&mut self.in_bufs),
            outputs: list(&mut self.out_bufs),
            inputParameterChanges: self.changes.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
            outputParameterChanges: self.out_changes.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
            inputEvents: self.events.as_com_ref::<IEventList>().unwrap().as_ptr(),
            outputEvents: self.out_events.as_com_ref::<IEventList>().unwrap().as_ptr(),
            processContext: &mut ctx,
        };
        unsafe { sh.processor.process(&mut data) };
        unsafe { (*self.events.list.get()).clear() };
        // The notes it made.
        for e in unsafe { &*self.out_events.list.get() } {
            let at = e.sampleOffset.clamp(0, n as i32 - 1) as u32;
            match e.r#type as u32 {
                x if x == Event_::EventTypes_::kNoteOnEvent => {
                    let on = unsafe { e.__field0.noteOn };
                    self.wire.note(at, true, on.pitch, on.velocity);
                }
                x if x == Event_::EventTypes_::kNoteOffEvent => {
                    self.wire.note(at, false, unsafe { e.__field0.noteOff }.pitch, 0.0);
                }
                _ => {}
            }
        }
        self.changes.clear();
        self.time += n as i64;
        self.wire.played(&self.outs, n);
    }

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
    pub fn ids(&self) -> &[u32] {
        &self.ids
    }
    pub fn latency(&self) -> u32 {
        self.latency
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ours() -> Option<PathBuf> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin/build/wrap/out/Prismo.vst3");
        p.exists().then_some(p)
    }

    /// The tests' plugin of many parts, as a VST3 (made with clap-wrapper, where there's one:
    /// PRISMO_PARTS_VST3 says where).
    #[test]
    fn every_output_notes_and_the_time() {
        let Some(path) = std::env::var_os("PRISMO_PARTS_VST3").map(PathBuf::from) else { return };
        let id = list(&path).unwrap()[0].id.clone();
        let (inst, mut p) = load(&path, &id, 48000.0, 256).unwrap();
        eprintln!("{:?}", inst.offers);
        assert_eq!(inst.offers.outs.len(), 3);
        assert!(inst.offers.notes);
        p.wire().begin(crate::wire::Now { tempo: 90.0, beat: 8.0, per_frame: 0.001, playing: 1, ..Default::default() });
        let mut out = vec![0f32; 2 * 256];
        p.note_on(127, 1.0);
        p.process(None, &mut out[..200], 100, false);
        p.note_on(61, 1.0);
        p.process(None, &mut out[200..], 156, false);
        assert!((out[0] - 0.09).abs() < 1e-6 && (out[1] - 0.008).abs() < 1e-6, "{:?}", &out[..2]);
        assert!((out[201] - 0.0081).abs() < 1e-6);
        let w = p.wired();
        assert_eq!((w.outs[0][199], w.outs[0][200], w.outs[1][300]), (0.0, 0.25, 0.0));
        assert_eq!(w.notes.iter().map(|e| (e.frame, e.on, e.key)).collect::<Vec<_>>(), [(100, true, 73)]);
    }

    #[test]
    fn hosts_prismo_as_vst3() {
        let Some(path) = ours() else {
            eprintln!("skipped: build plugin/ (with its VST3 wrapper) first");
            return;
        };
        let list = list(&path).unwrap();
        assert!(!list.is_empty(), "{list:?}");
        let synth = list.iter().find(|i| i.instrument).unwrap_or(&list[0]);
        let (inst, mut proc) = load(&path, &synth.id, 48000.0, 256).unwrap();
        assert!(inst.params.len() > 10, "{} params", inst.params.len());
        proc.note_on(60, 1.0);
        let mut out = vec![0f32; 2 * 4800];
        proc.process(None, &mut out, 4800, false);
        let rms = (out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32).sqrt();
        assert!(rms > 1e-3, "it plays: {rms}");
        let s = inst.save().expect("a state");
        assert!(inst.load_state(&s));
        // A move from the DAW reaches the sound and then the controller.
        let i = inst.params.iter().position(|p| p.spec.label.to_lowercase().contains("cutoff")).unwrap_or(0);
        proc.set_param(i, inst.params[i].spec.min);
        proc.process(None, &mut out, 256, false);
        inst.idle();
        let v = inst.value(inst.params[i].id).unwrap();
        assert!((v - inst.params[i].spec.min).abs() < 1e-3, "{v}");
        drop(proc);
        drop(inst);
    }
}
