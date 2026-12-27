// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A window of the plugin process's own, on macOS. A view can't live in another process's window
//! there, so a plugin running by itself gets a window from its own process, kept above the DAW's.
//!
//! The process stays a plain one (no Dock icon) until it first needs a window; from then on
//! AppKit runs its main thread, and the host's chores happen on a timer that keeps going while
//! a knob is dragged or a menu is open.

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;

type Id = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    w: f64,
    h: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    at: Point,
    size: Size,
}

#[repr(C)]
struct TimerContext {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    describe: *const c_void,
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Id;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    static kCFRunLoopCommonModes: *const c_void;
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_source: u8) -> i32;
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFRunLoopTimerCreate(
        allocator: *const c_void,
        first: f64,
        interval: f64,
        flags: u64,
        order: isize,
        callback: extern "C" fn(*mut c_void, *mut c_void),
        context: *mut TimerContext,
    ) -> *mut c_void;
    fn CFRunLoopAddTimer(run_loop: *mut c_void, timer: *mut c_void, mode: *const c_void);
}

/// Send a message: the receiver, the selector, then each argument with its type.
macro_rules! send {
    ($to:expr, $sel:literal $(, $arg:expr => $t:ty)* ; $ret:ty) => {{
        let f: unsafe extern "C" fn(Id, Id $(, $t)*) -> $ret =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        f($to, sel_registerName($sel.as_ptr()) $(, $arg)*)
    }};
}

fn class(name: &CStr) -> Id {
    unsafe { objc_getClass(name.as_ptr()) }
}

/// One open window. Main thread only.
pub struct Window(Id);

impl Window {
    /// Make one, not shown yet.
    pub fn new(title: &str) -> Option<Window> {
        unsafe {
            let app = send!(class(c"NSApplication"), c"sharedApplication"; Id);
            if app.is_null() {
                return None;
            }
            // An accessory: windows, but no Dock icon or menu bar.
            send!(app, c"setActivationPolicy:", 1 => isize; bool);
            let w = send!(class(c"NSWindow"), c"alloc"; Id);
            let at = Rect { at: Point { x: 0.0, y: 0.0 }, size: Size { w: 640.0, h: 480.0 } };
            // Titled, closable, miniaturizable; buffered.
            let w = send!(w, c"initWithContentRect:styleMask:backing:defer:",
                at => Rect, 7 => usize, 2 => usize, false => bool; Id);
            if w.is_null() {
                return None;
            }
            // It's ours to let go of, not its close button's.
            send!(w, c"setReleasedWhenClosed:", false => bool; ());
            // Above the DAW's own window, as a plugin's window is expected to be.
            send!(w, c"setLevel:", 3 => isize; ());
            let title = CString::new(title.replace('\0', "")).unwrap_or_default();
            let t = send!(class(c"NSString"), c"stringWithUTF8String:", title.as_ptr() => *const c_char; Id);
            if !t.is_null() {
                send!(w, c"setTitle:", t => Id; ());
            }
            Some(Window(w))
        }
    }

    /// The view a plugin puts its own in.
    pub fn view(&self) -> usize {
        unsafe { send!(self.0, c"contentView"; Id) as usize }
    }

    pub fn resize(&self, w: u32, h: u32) {
        let s = Size { w: w.max(1) as f64, h: h.max(1) as f64 };
        unsafe { send!(self.0, c"setContentSize:", s => Size; ()) };
    }

    pub fn center(&self) {
        unsafe { send!(self.0, c"center"; ()) };
    }

    /// Bring it forward, with the keyboard.
    pub fn show(&self) {
        unsafe {
            let app = send!(class(c"NSApplication"), c"sharedApplication"; Id);
            send!(app, c"activateIgnoringOtherApps:", true => bool; ());
            send!(self.0, c"makeKeyAndOrderFront:", ptr::null_mut() => Id; ());
        }
    }

    /// Whether its close button has been pressed.
    pub fn closed(&self) -> bool {
        unsafe { !send!(self.0, c"isVisible"; bool) && !send!(self.0, c"isMiniaturized"; bool) }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            send!(self.0, c"close"; ());
            send!(self.0, c"release"; ());
        }
    }
}

/// Run the main thread for good, calling `tick` about every 5 ms. It returns whether there's
/// been a window: from then on AppKit is in charge.
pub fn run(tick: &mut dyn FnMut() -> bool) -> ! {
    loop {
        let windowed = unsafe {
            let pool = objc_autoreleasePoolPush();
            let w = tick();
            // Plugins may have work waiting on the main run loop.
            if !w {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.005, 0);
            }
            objc_autoreleasePoolPop(pool);
            w
        };
        if windowed {
            break;
        }
    }
    extern "C" fn fire(_: *mut c_void, info: *mut c_void) {
        let t = info as *mut Tick;
        unsafe {
            // A plugin that runs the loop from inside a chore mustn't start another.
            if (*t).busy {
                return;
            }
            (*t).busy = true;
            let f: *mut dyn FnMut() -> bool = (*t).f;
            (*f)();
            (*t).busy = false;
        }
    }
    struct Tick<'a> {
        f: &'a mut dyn FnMut() -> bool,
        busy: bool,
    }
    let mut t = Tick { f: tick, busy: false };
    let mut context = TimerContext {
        version: 0,
        info: &mut t as *mut _ as *mut c_void,
        retain: ptr::null(),
        release: ptr::null(),
        describe: ptr::null(),
    };
    unsafe {
        let timer = CFRunLoopTimerCreate(ptr::null(), CFAbsoluteTimeGetCurrent(), 0.005, 0, 0, fire, &mut context);
        // The common modes take in dragging and menus.
        CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
        let app = send!(class(c"NSApplication"), c"sharedApplication"; Id);
        loop {
            send!(app, c"run"; ());
        }
    }
}
