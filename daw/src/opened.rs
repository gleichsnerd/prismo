// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Files the system asks to have opened: a double click on a project, or one dropped on the icon.
//! Elsewhere they come as arguments, but macOS tells the running app, through its delegate.

use std::path::PathBuf;
use std::sync::Mutex;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

type Ends = (UnboundedSender<PathBuf>, Option<UnboundedReceiver<PathBuf>>);
static ASKED: Mutex<Option<Ends>> = Mutex::new(None);

/// A file to open. (They wait until somebody's listening.)
pub fn push(p: PathBuf) {
    let mut a = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let (tx, rx) = unbounded();
    let _ = a.get_or_insert((tx, Some(rx))).0.unbounded_send(p);
}

/// The files, as they're asked for. For one listener.
pub fn files() -> UnboundedReceiver<PathBuf> {
    let mut a = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let (tx, rx) = unbounded();
    let a = a.get_or_insert((tx, Some(rx)));
    a.1.take().unwrap_or_else(|| unbounded().1)
}

/// Have the system's asking come here. Once there's an event loop, before it runs.
#[cfg(not(target_os = "macos"))]
pub fn listen() {}
#[cfg(target_os = "macos")]
pub fn listen() {
    mac::listen();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, OsStr, c_char, c_void};
    use std::os::unix::ffi::OsStrExt;

    type Id = *mut c_void;

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn object_getClass(object: Id) -> Id;
        fn sel_registerName(name: *const c_char) -> Id;
        fn objc_msgSend();
        fn class_addMethod(class: Id, sel: Id, imp: extern "C" fn(Id, Id, Id, Id), types: *const c_char) -> bool;
    }

    macro_rules! send {
        ($to:expr, $sel:literal $(, $arg:expr => $t:ty)* ; $ret:ty) => {{
            let f: unsafe extern "C" fn(Id, Id $(, $t)*) -> $ret =
                std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            f($to, sel_registerName($sel.as_ptr()) $(, $arg)*)
        }};
    }

    /// application:openFiles: with an array of their paths.
    extern "C" fn open_files(_: Id, _: Id, app: Id, names: Id) {
        unsafe {
            for i in 0..send!(names, c"count"; usize) {
                let s = send!(names, c"objectAtIndex:", i => usize; Id);
                let path = send!(s, c"fileSystemRepresentation"; *const c_char);
                if !path.is_null() {
                    super::push(OsStr::from_bytes(CStr::from_ptr(path).to_bytes()).into());
                }
            }
            // done (0: it went well)
            send!(app, c"replyToOpenOrPrint:", 0 => usize; ());
        }
    }

    /// The window library has a delegate of its own, which it needs: it's taught to do this too.
    pub fn listen() {
        unsafe {
            let app = send!(objc_getClass(c"NSApplication".as_ptr()), c"sharedApplication"; Id);
            let delegate = if app.is_null() { app } else { send!(app, c"delegate"; Id) };
            if delegate.is_null() {
                return;
            }
            let sel = sel_registerName(c"application:openFiles:".as_ptr());
            if class_addMethod(object_getClass(delegate), sel, open_files, c"v@:@@".as_ptr()) {
                // (what it can do is noted when it's set)
                send!(app, c"setDelegate:", delegate => Id; ());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn files_wait_to_be_listened_for() {
        super::push("a.prismo".into());
        super::push("b.wish".into());
        let mut rx = super::files();
        assert_eq!(rx.try_recv().unwrap(), std::path::PathBuf::from("a.prismo"));
        assert_eq!(rx.try_recv().unwrap(), std::path::PathBuf::from("b.wish"));
    }
}
