// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Hosting Audio Units on macOS, beside CLAP and VST3 (`clap_host` hands out all three behind
//! one face).
//!
//! Audio Units aren't files: the system keeps a registry of them. Prismo names them by a path of
//! `AudioUnit` and an id of their type, subtype and maker as four-letter codes
//! (`aumu:Psin:Prsm`). The host uses AudioToolbox's C API: AudioComponentFindNext to list,
//! AudioComponentInstanceNew to make one, stereo non-interleaved float buses, AudioUnitRender
//! (effects pull their input from a render callback), MusicDeviceMIDIEvent for notes, the
//! parameter list and ClassInfo (the plugin's state as a property list) for parameters and
//! presets, and the Cocoa view for its window.
//!
//! Off macOS, `sys` is a stand-in AudioToolbox with two units (a sine instrument and a gain
//! effect), so the host itself is compiled and tested everywhere; on macOS, `sys` is the real
//! framework.

#![allow(non_upper_case_globals, non_snake_case, clippy::upper_case_acronyms)]

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Arc, Mutex};

use crate::clap_host::{Info, Param};
use crate::notefx::Key as Event;
use crate::params::ParamSpec;
use crate::wire::{Now, OUTS, Offers, Wire, named};

/// The path every Audio Unit has.
pub const PATH: &str = "AudioUnit";

pub fn is_au(path: &Path) -> bool {
    path.as_os_str() == PATH
}

// ---- AudioToolbox's types ------------------------------------------------------------------

pub type OSStatus = i32;
pub type AudioUnit = *mut c_void;
pub type AudioComponent = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioComponentDescription {
    pub componentType: u32,
    pub componentSubType: u32,
    pub componentManufacturer: u32,
    pub componentFlags: u32,
    pub componentFlagsMask: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioStreamBasicDescription {
    pub mSampleRate: f64,
    pub mFormatID: u32,
    pub mFormatFlags: u32,
    pub mBytesPerPacket: u32,
    pub mFramesPerPacket: u32,
    pub mBytesPerFrame: u32,
    pub mChannelsPerFrame: u32,
    pub mBitsPerChannel: u32,
    pub mReserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AudioBuffer {
    pub mNumberChannels: u32,
    pub mDataByteSize: u32,
    pub mData: *mut c_void,
}

/// An AudioBufferList with room for two buffers (left and right).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AudioBufferList2 {
    pub mNumberBuffers: u32,
    pub mBuffers: [AudioBuffer; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SMPTETime {
    pub mSubframes: i16,
    pub mSubframeDivisor: i16,
    pub mCounter: u32,
    pub mType: u32,
    pub mFlags: u32,
    pub mHours: i16,
    pub mMinutes: i16,
    pub mSeconds: i16,
    pub mFrames: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioTimeStamp {
    pub mSampleTime: f64,
    pub mHostTime: u64,
    pub mRateScalar: f64,
    pub mWordClockTime: u64,
    pub mSMPTETime: SMPTETime,
    pub mFlags: u32,
    pub mReserved: u32,
}

pub type AURenderCallback = unsafe extern "C" fn(
    refcon: *mut c_void,
    flags: *mut u32,
    time: *const AudioTimeStamp,
    bus: u32,
    frames: u32,
    data: *mut AudioBufferList2,
) -> OSStatus;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AURenderCallbackStruct {
    pub inputProc: Option<AURenderCallback>,
    pub inputProcRefCon: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AudioUnitParameterInfo {
    pub name: [u8; 52],
    pub unitName: *const c_void,
    pub clumpID: u32,
    pub cfNameString: *const c_void,
    pub unit: u32,
    pub minValue: f32,
    pub maxValue: f32,
    pub defaultValue: f32,
    pub flags: u32,
}

/// How a unit asks where the song is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostCallbackInfo {
    pub hostUserData: *mut c_void,
    pub beatAndTempoProc: Option<unsafe extern "C" fn(*mut c_void, *mut f64, *mut f64) -> OSStatus>,
    pub musicalTimeLocationProc:
        Option<unsafe extern "C" fn(*mut c_void, *mut u32, *mut f32, *mut u32, *mut f64) -> OSStatus>,
    pub transportStateProc:
        Option<unsafe extern "C" fn(*mut c_void, *mut u8, *mut u8, *mut f64, *mut u8, *mut f64, *mut f64) -> OSStatus>,
    pub transportStateProc2: Option<
        unsafe extern "C" fn(*mut c_void, *mut u8, *mut u8, *mut u8, *mut f64, *mut u8, *mut f64, *mut f64) -> OSStatus,
    >,
}

/// How a unit hands over the MIDI it makes (the last is a MIDIPacketList).
pub type AUMIDIOutputCallback =
    unsafe extern "C" fn(*mut c_void, *const AudioTimeStamp, u32, *const c_void) -> OSStatus;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AUMIDIOutputCallbackStruct {
    pub midiOutputCallback: Option<AUMIDIOutputCallback>,
    pub userData: *mut c_void,
}

pub const kAudioUnitType_MusicDevice: u32 = fourcc(b"aumu");
pub const kAudioUnitType_Effect: u32 = fourcc(b"aufx");
pub const kAudioUnitType_MusicEffect: u32 = fourcc(b"aumf");
pub const kAudioFormatLinearPCM: u32 = fourcc(b"lpcm");
pub const kAudioFormatFlagsFloatNonInterleaved: u32 = 1 | 8 | (1 << 5);

pub const kAudioUnitProperty_ClassInfo: u32 = 0;
pub const kAudioUnitProperty_ParameterList: u32 = 3;
pub const kAudioUnitProperty_ParameterInfo: u32 = 4;
pub const kAudioUnitProperty_StreamFormat: u32 = 8;
pub const kAudioUnitProperty_ElementCount: u32 = 11;
pub const kAudioUnitProperty_Latency: u32 = 12;
pub const kAudioUnitProperty_MaximumFramesPerSlice: u32 = 14;
pub const kAudioUnitProperty_SetRenderCallback: u32 = 23;
pub const kAudioUnitProperty_HostCallbacks: u32 = 27;
pub const kAudioUnitProperty_CocoaUI: u32 = 31;
pub const kAudioUnitProperty_MIDIOutputCallbackInfo: u32 = 47;
pub const kAudioUnitProperty_MIDIOutputCallback: u32 = 48;
pub const kAudioUnitScope_Global: u32 = 0;
pub const kAudioUnitScope_Input: u32 = 1;
pub const kAudioUnitScope_Output: u32 = 2;
/// A parameter shows its values as a list of names.
pub const kAudioUnitParameterUnit_Indexed: u32 = 1;
pub const kAudioUnitParameterUnit_Boolean: u32 = 2;
pub const kAudioUnitParameterFlag_IsWritable: u32 = 1 << 31;

pub const fn fourcc(s: &[u8; 4]) -> u32 {
    (s[0] as u32) << 24 | (s[1] as u32) << 16 | (s[2] as u32) << 8 | s[3] as u32
}
fn code(x: u32) -> String {
    x.to_be_bytes().iter().map(|b| if b.is_ascii_graphic() || *b == b' ' { *b as char } else { '?' }).collect()
}
fn uncode(s: &str) -> Option<u32> {
    let b = s.as_bytes();
    (b.len() == 4).then(|| fourcc(&[b[0], b[1], b[2], b[3]]))
}

// ---- the framework, or a stand-in ------------------------------------------------------------

#[cfg(target_os = "macos")]
mod sys {
    use super::*;

    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        pub fn AudioComponentFindNext(after: AudioComponent, desc: *const AudioComponentDescription) -> AudioComponent;
        pub fn AudioComponentGetDescription(c: AudioComponent, desc: *mut AudioComponentDescription) -> OSStatus;
        pub fn AudioComponentCopyName(c: AudioComponent, name: *mut *const c_void) -> OSStatus;
        pub fn AudioComponentInstanceNew(c: AudioComponent, out: *mut AudioUnit) -> OSStatus;
        pub fn AudioComponentInstanceDispose(u: AudioUnit) -> OSStatus;
        pub fn AudioUnitInitialize(u: AudioUnit) -> OSStatus;
        pub fn AudioUnitUninitialize(u: AudioUnit) -> OSStatus;
        pub fn AudioUnitGetPropertyInfo(
            u: AudioUnit,
            id: u32,
            scope: u32,
            element: u32,
            size: *mut u32,
            writable: *mut u8,
        ) -> OSStatus;
        pub fn AudioUnitGetProperty(
            u: AudioUnit,
            id: u32,
            scope: u32,
            element: u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> OSStatus;
        pub fn AudioUnitSetProperty(
            u: AudioUnit,
            id: u32,
            scope: u32,
            element: u32,
            data: *const c_void,
            size: u32,
        ) -> OSStatus;
        pub fn AudioUnitGetParameter(u: AudioUnit, id: u32, scope: u32, element: u32, value: *mut f32) -> OSStatus;
        pub fn AudioUnitSetParameter(
            u: AudioUnit,
            id: u32,
            scope: u32,
            element: u32,
            value: f32,
            offset: u32,
        ) -> OSStatus;
        pub fn AudioUnitRender(
            u: AudioUnit,
            flags: *mut u32,
            time: *const AudioTimeStamp,
            bus: u32,
            frames: u32,
            data: *mut AudioBufferList2,
        ) -> OSStatus;
        pub fn MusicDeviceMIDIEvent(u: AudioUnit, status: u32, d1: u32, d2: u32, offset: u32) -> OSStatus;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(s: *const c_void, buf: *mut u8, size: isize, encoding: u32) -> u8;
        fn CFRelease(x: *const c_void);
        fn CFPropertyListCreateData(
            alloc: *const c_void,
            plist: *const c_void,
            format: isize,
            options: usize,
            error: *mut *const c_void,
        ) -> *const c_void;
        fn CFPropertyListCreateWithData(
            alloc: *const c_void,
            data: *const c_void,
            options: usize,
            format: *mut isize,
            error: *mut *const c_void,
        ) -> *const c_void;
        fn CFDataCreate(alloc: *const c_void, bytes: *const u8, len: isize) -> *const c_void;
        fn CFDataGetLength(d: *const c_void) -> isize;
        fn CFDataGetBytePtr(d: *const c_void) -> *const u8;
    }

    /// A CFString's text (let go of, if `release`).
    pub unsafe fn string(s: *const c_void, release: bool) -> String {
        if s.is_null() {
            return String::new();
        }
        let mut buf = [0u8; 512];
        let ok = unsafe { CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as isize, 0x0800_0100) };
        if release {
            unsafe { CFRelease(s) };
        }
        if ok == 0 {
            return String::new();
        }
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    /// The unit's state (ClassInfo) as a binary property list.
    pub unsafe fn state(u: AudioUnit) -> Option<Vec<u8>> {
        let mut plist: *const c_void = ptr::null();
        let mut size = std::mem::size_of::<*const c_void>() as u32;
        let st = unsafe {
            AudioUnitGetProperty(
                u,
                kAudioUnitProperty_ClassInfo,
                kAudioUnitScope_Global,
                0,
                &mut plist as *mut _ as *mut c_void,
                &mut size,
            )
        };
        if st != 0 || plist.is_null() {
            return None;
        }
        let data = unsafe { CFPropertyListCreateData(ptr::null(), plist, 200, 0, ptr::null_mut()) };
        unsafe { CFRelease(plist) };
        if data.is_null() {
            return None;
        }
        let out =
            unsafe { std::slice::from_raw_parts(CFDataGetBytePtr(data), CFDataGetLength(data) as usize).to_vec() };
        unsafe { CFRelease(data) };
        Some(out)
    }

    pub unsafe fn set_state(u: AudioUnit, bytes: &[u8]) -> bool {
        let data = unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as isize) };
        if data.is_null() {
            return false;
        }
        let plist = unsafe { CFPropertyListCreateWithData(ptr::null(), data, 0, ptr::null_mut(), ptr::null_mut()) };
        unsafe { CFRelease(data) };
        if plist.is_null() {
            return false;
        }
        let st = unsafe {
            AudioUnitSetProperty(
                u,
                kAudioUnitProperty_ClassInfo,
                kAudioUnitScope_Global,
                0,
                &plist as *const _ as *const c_void,
                std::mem::size_of::<*const c_void>() as u32,
            )
        };
        unsafe { CFRelease(plist) };
        st == 0
    }

    pub fn installed() -> bool {
        true
    }
}

#[cfg(not(target_os = "macos"))]
#[allow(clippy::missing_safety_doc)] // They're as safe as the framework's own.
pub mod sys {
    //! A stand-in AudioToolbox: two units, enough to run the host against.
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    static ON: AtomicBool = AtomicBool::new(false);
    /// Put the stand-in units in the registry (tests do; nothing else).
    pub fn install() {
        ON.store(true, Ordering::Relaxed);
    }
    pub fn installed() -> bool {
        ON.load(Ordering::Relaxed)
    }

    const UNITS: [(AudioComponentDescription, &str); 2] = [
        (
            AudioComponentDescription {
                componentType: kAudioUnitType_MusicDevice,
                componentSubType: fourcc(b"Psin"),
                componentManufacturer: fourcc(b"Prsm"),
                componentFlags: 0,
                componentFlagsMask: 0,
            },
            "Prismo: Test sine",
        ),
        (
            AudioComponentDescription {
                componentType: kAudioUnitType_Effect,
                componentSubType: fourcc(b"Gain"),
                componentManufacturer: fourcc(b"Prsm"),
                componentFlags: 0,
                componentFlagsMask: 0,
            },
            "Prismo: Test gain",
        ),
    ];

    struct Unit {
        desc: AudioComponentDescription,
        rate: f64,
        params: [f32; 2],
        notes: Vec<(u8, f64)>,
        callback: Option<AURenderCallbackStruct>,
        input: Vec<f32>,
        ready: bool,
        host: Option<HostCallbackInfo>,
        midi: Option<AUMIDIOutputCallbackStruct>,
        /// Notes it was told of, to pass on.
        told: Vec<[u8; 3]>,
    }

    fn unit<'a>(u: AudioUnit) -> &'a mut Unit {
        unsafe { &mut *(u as *mut Unit) }
    }

    pub unsafe fn AudioComponentFindNext(after: AudioComponent, d: *const AudioComponentDescription) -> AudioComponent {
        if !installed() {
            return ptr::null_mut();
        }
        let d = unsafe { *d };
        let start = if after.is_null() { 0 } else { after as usize };
        for (i, (u, _)) in UNITS.iter().enumerate().skip(start) {
            let fits = |want: u32, have: u32| want == 0 || want == have;
            if fits(d.componentType, u.componentType)
                && fits(d.componentSubType, u.componentSubType)
                && fits(d.componentManufacturer, u.componentManufacturer)
            {
                return (i + 1) as AudioComponent;
            }
        }
        ptr::null_mut()
    }
    pub unsafe fn AudioComponentGetDescription(c: AudioComponent, d: *mut AudioComponentDescription) -> OSStatus {
        unsafe { *d = UNITS[c as usize - 1].0 };
        0
    }
    pub unsafe fn AudioComponentInstanceNew(c: AudioComponent, out: *mut AudioUnit) -> OSStatus {
        let u = Box::new(Unit {
            desc: UNITS[c as usize - 1].0,
            rate: 44100.0,
            params: [0.5, 1.0],
            notes: vec![],
            callback: None,
            input: vec![],
            ready: false,
            host: None,
            midi: None,
            told: vec![],
        });
        unsafe { *out = Box::into_raw(u) as AudioUnit };
        0
    }
    pub unsafe fn AudioComponentInstanceDispose(u: AudioUnit) -> OSStatus {
        drop(unsafe { Box::from_raw(u as *mut Unit) });
        0
    }
    pub unsafe fn AudioUnitInitialize(u: AudioUnit) -> OSStatus {
        unit(u).ready = true;
        0
    }
    pub unsafe fn AudioUnitUninitialize(u: AudioUnit) -> OSStatus {
        unit(u).ready = false;
        0
    }
    pub unsafe fn AudioUnitGetPropertyInfo(
        u: AudioUnit,
        id: u32,
        _scope: u32,
        _element: u32,
        size: *mut u32,
        _w: *mut u8,
    ) -> OSStatus {
        match id {
            kAudioUnitProperty_ParameterList => {
                let n = if unit(u).desc.componentType == kAudioUnitType_MusicDevice { 2 } else { 1 };
                unsafe { *size = 4 * n };
                0
            }
            // The synth passes the notes it's given on.
            kAudioUnitProperty_MIDIOutputCallbackInfo if unit(u).desc.componentType == kAudioUnitType_MusicDevice => {
                unsafe { *size = 8 };
                0
            }
            _ => -10879,
        }
    }
    pub unsafe fn AudioUnitGetProperty(
        u: AudioUnit,
        id: u32,
        scope: u32,
        element: u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> OSStatus {
        let x = unit(u);
        match id {
            // The synth has a second output: the first an octave down in level.
            kAudioUnitProperty_ElementCount if scope == kAudioUnitScope_Output => {
                let n = if x.desc.componentType == kAudioUnitType_MusicDevice { 2 } else { 1 };
                unsafe { *(data as *mut u32) = n };
                0
            }
            kAudioUnitProperty_ParameterList => {
                let n = unsafe { *size } as usize / 4;
                for i in 0..n {
                    unsafe { *(data as *mut u32).add(i) = i as u32 * 10 };
                }
                0
            }
            kAudioUnitProperty_ParameterInfo => {
                let (name, min, max, def, unit_kind) =
                    match (x.desc.componentType == kAudioUnitType_MusicDevice, element) {
                        (true, 0) => ("Level", 0.0, 1.0, 0.5, 0),
                        (true, _) => ("Octave", 0.0, 2.0, 1.0, kAudioUnitParameterUnit_Indexed),
                        _ => ("Gain", 0.0, 2.0, 1.0, 0),
                    };
                let mut info = AudioUnitParameterInfo {
                    name: [0; 52],
                    unitName: ptr::null(),
                    clumpID: 0,
                    cfNameString: ptr::null(),
                    unit: unit_kind,
                    minValue: min,
                    maxValue: max,
                    defaultValue: def,
                    flags: kAudioUnitParameterFlag_IsWritable,
                };
                info.name[..name.len()].copy_from_slice(name.as_bytes());
                unsafe { *(data as *mut AudioUnitParameterInfo) = info };
                0
            }
            kAudioUnitProperty_Latency => {
                unsafe { *(data as *mut f64) = 0.0 };
                0
            }
            _ => -10879,
        }
    }
    pub unsafe fn AudioUnitSetProperty(
        u: AudioUnit,
        id: u32,
        _scope: u32,
        _element: u32,
        data: *const c_void,
        _size: u32,
    ) -> OSStatus {
        let x = unit(u);
        match id {
            kAudioUnitProperty_StreamFormat => {
                let f = unsafe { *(data as *const AudioStreamBasicDescription) };
                if f.mFormatID != kAudioFormatLinearPCM || f.mFormatFlags != kAudioFormatFlagsFloatNonInterleaved {
                    return -10868;
                }
                x.rate = f.mSampleRate;
                0
            }
            kAudioUnitProperty_SetRenderCallback => {
                x.callback = Some(unsafe { *(data as *const AURenderCallbackStruct) });
                0
            }
            kAudioUnitProperty_HostCallbacks => {
                x.host = Some(unsafe { *(data as *const HostCallbackInfo) });
                0
            }
            kAudioUnitProperty_MIDIOutputCallback => {
                x.midi = Some(unsafe { *(data as *const AUMIDIOutputCallbackStruct) });
                0
            }
            kAudioUnitProperty_MaximumFramesPerSlice => {
                x.input = vec![0.0; 2 * unsafe { *(data as *const u32) } as usize];
                0
            }
            _ => -10879,
        }
    }
    pub unsafe fn AudioUnitGetParameter(u: AudioUnit, id: u32, _s: u32, _e: u32, v: *mut f32) -> OSStatus {
        unsafe { *v = unit(u).params[(id / 10) as usize % 2] };
        0
    }
    pub unsafe fn AudioUnitSetParameter(u: AudioUnit, id: u32, _s: u32, _e: u32, v: f32, _o: u32) -> OSStatus {
        unit(u).params[(id / 10) as usize % 2] = v;
        0
    }
    pub unsafe fn AudioUnitRender(
        u: AudioUnit,
        flags: *mut u32,
        time: *const AudioTimeStamp,
        bus: u32,
        frames: u32,
        data: *mut AudioBufferList2,
    ) -> OSStatus {
        let x = unit(u);
        if !x.ready {
            return -10867;
        }
        let n = frames as usize;
        let bl = unsafe { &mut *data };
        let (l, r) = unsafe {
            (
                std::slice::from_raw_parts_mut(bl.mBuffers[0].mData as *mut f32, n),
                std::slice::from_raw_parts_mut(bl.mBuffers[1].mData as *mut f32, n),
            )
        };
        if bus == 1 {
            // The tempo and the beat, as levels.
            let (mut beat, mut tempo) = (0.0, 0.0);
            if let Some(h) = x.host {
                unsafe { (h.beatAndTempoProc.unwrap())(h.hostUserData, &mut beat, &mut tempo) };
            }
            l.fill(tempo as f32 / 1000.0);
            r.fill(beat as f32 / 1000.0);
            return 0;
        }
        if x.desc.componentType == kAudioUnitType_MusicDevice {
            if let (Some(m), false) = (x.midi, x.told.is_empty()) {
                // A packet list, laid out as CoreMIDI does.
                let mut list: Vec<u8> = (x.told.len() as u32).to_ne_bytes().to_vec();
                for b in x.told.drain(..) {
                    if cfg!(not(target_arch = "x86_64")) {
                        list.resize(list.len().next_multiple_of(4), 0);
                    }
                    list.extend(3u64.to_ne_bytes());
                    list.extend(3u16.to_ne_bytes());
                    list.extend(b);
                }
                unsafe { (m.midiOutputCallback.unwrap())(m.userData, time, 0, list.as_ptr() as *const c_void) };
            }
            l.fill(0.0);
            r.fill(0.0);
            let level = x.params[0];
            let oct = 2f64.powf(x.params[1].round() as f64 - 1.0);
            for (k, phase) in x.notes.iter_mut() {
                let hz = 440.0 * 2f64.powf((*k as f64 - 69.0) / 12.0) * oct;
                for i in 0..n {
                    let v = (*phase * std::f64::consts::TAU).sin() as f32 * level * 0.3;
                    l[i] += v;
                    r[i] += v;
                    *phase = (*phase + hz / x.rate).fract();
                }
            }
        } else {
            // An effect asks for its input, then scales it.
            let Some(cb) = x.callback else { return -10876 };
            let st = unsafe { (cb.inputProc.unwrap())(cb.inputProcRefCon, flags, time, 0, frames, data) };
            if st != 0 {
                return st;
            }
            for i in 0..n {
                l[i] *= x.params[0];
                r[i] *= x.params[0];
            }
        }
        0
    }
    pub unsafe fn MusicDeviceMIDIEvent(u: AudioUnit, status: u32, d1: u32, d2: u32, _o: u32) -> OSStatus {
        let x = unit(u);
        x.told.push([status as u8, d1 as u8, d2 as u8]);
        match status & 0xf0 {
            0x90 if d2 > 0 => x.notes.push((d1 as u8, 0.0)),
            0x80 | 0x90 => x.notes.retain(|(k, _)| *k as u32 != d1),
            _ => {}
        }
        0
    }

    static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());
    pub unsafe fn AudioComponentCopyName(c: AudioComponent, name: *mut *const c_void) -> OSStatus {
        let mut n = NAMES.lock().unwrap();
        n.push(UNITS[c as usize - 1].1.to_string());
        unsafe { *name = (n.len()) as *const c_void };
        0
    }
    pub unsafe fn string(s: *const c_void, _release: bool) -> String {
        NAMES.lock().unwrap().get(s as usize - 1).cloned().unwrap_or_default()
    }
    /// The stand-in's state: its parameters as bytes.
    pub unsafe fn state(u: AudioUnit) -> Option<Vec<u8>> {
        Some(unit(u).params.iter().flat_map(|p| p.to_le_bytes()).collect())
    }
    pub unsafe fn set_state(u: AudioUnit, b: &[u8]) -> bool {
        if b.len() != 8 {
            return false;
        }
        let x = unit(u);
        x.params = [f32::from_le_bytes(b[..4].try_into().unwrap()), f32::from_le_bytes(b[4..].try_into().unwrap())];
        true
    }
}

use sys::*;

// ---- listing -------------------------------------------------------------------------------

/// Every Audio Unit instrument and effect the system has.
pub fn list() -> Vec<Info> {
    if !sys::installed() {
        return vec![];
    }
    let mut out = Vec::new();
    for t in [kAudioUnitType_MusicDevice, kAudioUnitType_Effect, kAudioUnitType_MusicEffect] {
        let want = AudioComponentDescription { componentType: t, ..Default::default() };
        let mut c: AudioComponent = ptr::null_mut();
        loop {
            c = unsafe { AudioComponentFindNext(c, &want) };
            if c.is_null() {
                break;
            }
            let mut d = AudioComponentDescription::default();
            unsafe { AudioComponentGetDescription(c, &mut d) };
            let mut name: *const c_void = ptr::null();
            unsafe { AudioComponentCopyName(c, &mut name) };
            // "Maker: Name"
            let full = unsafe { string(name, true) };
            let (vendor, name) = match full.split_once(": ") {
                Some((v, n)) => (v.to_string(), n.to_string()),
                None => (code(d.componentManufacturer), full),
            };
            out.push(Info {
                path: PathBuf::from(PATH),
                id: format!("{}:{}:{}", code(d.componentType), code(d.componentSubType), code(d.componentManufacturer)),
                name,
                vendor,
                instrument: t == kAudioUnitType_MusicDevice,
            });
        }
    }
    out
}

fn describe(id: &str) -> Option<AudioComponentDescription> {
    let mut p = id.split(':');
    Some(AudioComponentDescription {
        componentType: uncode(p.next()?)?,
        componentSubType: uncode(p.next()?)?,
        componentManufacturer: uncode(p.next()?)?,
        ..Default::default()
    })
}

// ---- a unit --------------------------------------------------------------------------------

struct Shared {
    unit: AudioUnit,
    gui_open: std::sync::atomic::AtomicBool,
    moves: crate::wire::Moves,
    /// Tells `moves` what's moved in its window, while that's open.
    listener: Mutex<Option<cocoa::Listener>>,
}
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Drop for Shared {
    fn drop(&mut self) {
        *self.listener.get_mut().unwrap() = None;
        unsafe {
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
        }
    }
}

/// The UI thread's end.
pub struct Instance {
    shared: Arc<Shared>,
    pub info: Info,
    pub params: Vec<Param>,
    pub offers: Offers,
}

/// The audio thread's end.
pub struct Processor {
    shared: Arc<Shared>,
    /// What effects read as their input, set before each render.
    input: Box<[Vec<f32>; 2]>,
    out: [Vec<f32>; 2],
    /// Where the main output waits while the others are fetched.
    side: [Vec<f32>; 2],
    ids: Vec<u32>,
    last: Vec<f32>,
    effect: bool,
    time: f64,
    latency: u32,
    /// What the unit's callbacks read and write while it renders.
    now: Box<UnsafeCell<Now>>,
    made: Box<UnsafeCell<Vec<Event>>>,
    wire: Wire,
}
unsafe impl Send for Processor {}

unsafe extern "C" fn say_beat(from: *mut c_void, beat: *mut f64, tempo: *mut f64) -> OSStatus {
    let now = unsafe { *(from as *const Now) };
    unsafe {
        if !beat.is_null() {
            *beat = now.beat;
        }
        if !tempo.is_null() {
            *tempo = now.tempo;
        }
    }
    0
}
unsafe extern "C" fn say_bar(
    from: *mut c_void,
    next: *mut u32,
    num: *mut f32,
    den: *mut u32,
    bar: *mut f64,
) -> OSStatus {
    let now = unsafe { *(from as *const Now) };
    unsafe {
        if !next.is_null() {
            let left = now.beat.ceil() - now.beat;
            *next = if now.per_frame > 0.0 { (left / now.per_frame) as u32 } else { 0 };
        }
        if !num.is_null() {
            *num = now.num as f32;
        }
        if !den.is_null() {
            *den = now.den as u32;
        }
        if !bar.is_null() {
            *bar = now.bar;
        }
    }
    0
}
unsafe extern "C" fn say_playing(
    from: *mut c_void,
    playing: *mut u8,
    changed: *mut u8,
    sample: *mut f64,
    round: *mut u8,
    start: *mut f64,
    end: *mut f64,
) -> OSStatus {
    let now = unsafe { *(from as *const Now) };
    unsafe {
        for (to, v) in [(playing, now.playing as u8), (changed, 0), (round, 0)] {
            if !to.is_null() {
                *to = v;
            }
        }
        if !sample.is_null() {
            *sample = if now.per_frame > 0.0 { now.beat / now.per_frame } else { 0.0 };
        }
        for to in [start, end] {
            if !to.is_null() {
                *to = 0.0;
            }
        }
    }
    0
}

/// MIDI it made: a MIDIPacketList, whose times are frames into what's being rendered.
unsafe extern "C" fn take_midi(to: *mut c_void, _: *const AudioTimeStamp, _: u32, list: *const c_void) -> OSStatus {
    let to = unsafe { &mut *(to as *mut Vec<Event>) };
    if list.is_null() {
        return 0;
    }
    let mut p = list as *const u8;
    let n = unsafe { (p as *const u32).read_unaligned() };
    p = unsafe { p.add(4) };
    for _ in 0..n.min(1024) {
        let (time, len) = unsafe { ((p as *const u64).read_unaligned(), (p.add(8) as *const u16).read_unaligned()) };
        let data = unsafe { std::slice::from_raw_parts(p.add(10), len as usize) };
        for b in data.chunks_exact(3) {
            if let Some((on, key, v)) = crate::wire::midi([b[0], b[1], b[2]]) {
                crate::wire::push(to, 0, time.min(u16::MAX as u64) as u32, on, key, v);
            }
        }
        p = unsafe { p.add(10 + len as usize) };
        // On ARM each packet starts on a multiple of four.
        if cfg!(not(target_arch = "x86_64")) {
            p = unsafe { p.add(p.align_offset(4)) };
        }
    }
    0
}

/// The render callback an effect pulls its input through: the processor's input buffers.
unsafe extern "C" fn give_input(
    refcon: *mut c_void,
    _flags: *mut u32,
    _time: *const AudioTimeStamp,
    _bus: u32,
    frames: u32,
    data: *mut AudioBufferList2,
) -> OSStatus {
    let input = unsafe { &*(refcon as *const [Vec<f32>; 2]) };
    let bl = unsafe { &mut *data };
    let n = (frames as usize).min(input[0].len());
    for (c, buf) in bl.mBuffers.iter_mut().enumerate().take(bl.mNumberBuffers.min(2) as usize) {
        if buf.mData.is_null() {
            // It asked for our memory: lend it the input itself.
            buf.mData = input[c].as_ptr() as *mut c_void;
        } else {
            unsafe { ptr::copy_nonoverlapping(input[c].as_ptr(), buf.mData as *mut f32, n) };
        }
        buf.mDataByteSize = (n * 4) as u32;
    }
    0
}

fn stereo(rate: f64) -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        mSampleRate: rate,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagsFloatNonInterleaved,
        mBytesPerPacket: 4,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4,
        mChannelsPerFrame: 2,
        mBitsPerChannel: 32,
        mReserved: 0,
    }
}

/// Make a unit: stereo float at `rate`, blocks up to `max_block`.
pub fn load(id: &str, rate: f64, max_block: usize) -> Result<(Instance, Processor), String> {
    let info = list().into_iter().find(|i| i.id == id).ok_or_else(|| format!("no Audio Unit {id}"))?;
    let want = describe(id).ok_or("a bad Audio Unit id")?;
    let c = unsafe { AudioComponentFindNext(ptr::null_mut(), &want) };
    if c.is_null() {
        return Err(format!("no Audio Unit {id}"));
    }
    let mut unit: AudioUnit = ptr::null_mut();
    if unsafe { AudioComponentInstanceNew(c, &mut unit) } != 0 || unit.is_null() {
        return Err("it wouldn't make the unit".into());
    }
    let shared = Arc::new(Shared {
        unit,
        gui_open: Default::default(),
        moves: Default::default(),
        listener: Default::default(),
    });
    let effect = want.componentType != kAudioUnitType_MusicDevice;
    let fmt = stereo(rate);
    let set = |id: u32, scope: u32, data: *const c_void, size: usize| unsafe {
        AudioUnitSetProperty(unit, id, scope, 0, data, size as u32)
    };
    let st = set(
        kAudioUnitProperty_StreamFormat,
        kAudioUnitScope_Output,
        &fmt as *const _ as *const c_void,
        std::mem::size_of::<AudioStreamBasicDescription>(),
    );
    if st != 0 {
        return Err(format!("it won't play stereo float at {rate} Hz ({st})"));
    }
    let frames = max_block as u32;
    set(kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, &frames as *const _ as *const c_void, 4);
    let input: Box<[Vec<f32>; 2]> = Box::new([vec![0.0; max_block], vec![0.0; max_block]]);
    if effect {
        set(
            kAudioUnitProperty_StreamFormat,
            kAudioUnitScope_Input,
            &fmt as *const _ as *const c_void,
            std::mem::size_of::<AudioStreamBasicDescription>(),
        );
        let cb = AURenderCallbackStruct {
            inputProc: Some(give_input),
            inputProcRefCon: &*input as *const [Vec<f32>; 2] as *mut c_void,
        };
        let st = set(
            kAudioUnitProperty_SetRenderCallback,
            kAudioUnitScope_Input,
            &cb as *const _ as *const c_void,
            std::mem::size_of::<AURenderCallbackStruct>(),
        );
        if st != 0 {
            return Err(format!("it won't take our input ({st})"));
        }
    }
    // Its other outputs, as many as will play in stereo.
    let mut outs = 1u32;
    let mut size = 4u32;
    unsafe {
        AudioUnitGetProperty(
            unit,
            kAudioUnitProperty_ElementCount,
            kAudioUnitScope_Output,
            0,
            &mut outs as *mut u32 as *mut c_void,
            &mut size,
        )
    };
    let more = (1..outs.min(OUTS as u32 + 1))
        .take_while(|k| unsafe {
            let (data, size) = (&fmt as *const _ as *const c_void, std::mem::size_of::<AudioStreamBasicDescription>());
            AudioUnitSetProperty(unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, *k, data, size as u32)
                == 0
        })
        .count();
    let now = Box::new(UnsafeCell::new(Now::default()));
    let host = HostCallbackInfo {
        hostUserData: now.get() as *mut c_void,
        beatAndTempoProc: Some(say_beat),
        musicalTimeLocationProc: Some(say_bar),
        transportStateProc: Some(say_playing),
        transportStateProc2: None,
    };
    set(
        kAudioUnitProperty_HostCallbacks,
        kAudioUnitScope_Global,
        &host as *const _ as *const c_void,
        std::mem::size_of::<HostCallbackInfo>(),
    );
    let made = Box::new(UnsafeCell::new(Vec::with_capacity(crate::wire::NOTES)));
    let (mut size, mut writable) = (0u32, 0u8);
    let notes = unsafe {
        AudioUnitGetPropertyInfo(
            unit,
            kAudioUnitProperty_MIDIOutputCallbackInfo,
            kAudioUnitScope_Global,
            0,
            &mut size,
            &mut writable,
        )
    } == 0
        && size > 0;
    if notes {
        let cb =
            AUMIDIOutputCallbackStruct { midiOutputCallback: Some(take_midi), userData: made.get() as *mut c_void };
        set(
            kAudioUnitProperty_MIDIOutputCallback,
            kAudioUnitScope_Global,
            &cb as *const _ as *const c_void,
            std::mem::size_of::<AUMIDIOutputCallbackStruct>(),
        );
    }
    let offers = Offers { outs: (1..=more).map(|k| named("", k)).collect(), notes };
    if unsafe { AudioUnitInitialize(unit) } != 0 {
        return Err("the unit wouldn't start".into());
    }
    let mut latency = 0f64;
    let mut size = 8u32;
    unsafe {
        AudioUnitGetProperty(
            unit,
            kAudioUnitProperty_Latency,
            kAudioUnitScope_Global,
            0,
            &mut latency as *mut f64 as *mut c_void,
            &mut size,
        )
    };
    let mut inst = Instance { shared: shared.clone(), info, params: vec![], offers };
    inst.params = inst.read_params();
    let ids: Vec<u32> = inst.params.iter().map(|p| p.id).collect();
    let last = inst.params.iter().map(|p| inst.value(p.id).unwrap_or(p.spec.def)).collect();
    let proc = Processor {
        shared,
        input,
        out: [vec![0.0; max_block], vec![0.0; max_block]],
        side: [vec![0.0; max_block], vec![0.0; max_block]],
        ids,
        last,
        effect,
        time: 0.0,
        latency: (latency.max(0.0) * rate) as u32,
        now,
        made,
        wire: Wire::new(more, max_block),
    };
    Ok((inst, proc))
}

impl Instance {
    fn read_params(&self) -> Vec<Param> {
        let u = self.shared.unit;
        let mut size = 0u32;
        let mut w = 0u8;
        if unsafe {
            AudioUnitGetPropertyInfo(u, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, &mut size, &mut w)
        } != 0
        {
            return vec![];
        }
        let mut ids = vec![0u32; size as usize / 4];
        if unsafe {
            AudioUnitGetProperty(
                u,
                kAudioUnitProperty_ParameterList,
                kAudioUnitScope_Global,
                0,
                ids.as_mut_ptr() as *mut c_void,
                &mut size,
            )
        } != 0
        {
            return vec![];
        }
        let mut out = vec![];
        for id in ids {
            let mut info: AudioUnitParameterInfo = unsafe { std::mem::zeroed() };
            let mut sz = std::mem::size_of::<AudioUnitParameterInfo>() as u32;
            if unsafe {
                AudioUnitGetProperty(
                    u,
                    kAudioUnitProperty_ParameterInfo,
                    kAudioUnitScope_Global,
                    id,
                    &mut info as *mut _ as *mut c_void,
                    &mut sz,
                )
            } != 0
            {
                continue;
            }
            if info.flags & kAudioUnitParameterFlag_IsWritable == 0 {
                continue;
            }
            const HAS_CF_NAME: u32 = 1 << 27;
            const CF_NAME_RELEASE: u32 = 1 << 4;
            let name = if info.flags & HAS_CF_NAME != 0 && !info.cfNameString.is_null() {
                unsafe { string(info.cfNameString, info.flags & CF_NAME_RELEASE != 0) }
            } else {
                let n = info.name.iter().position(|c| *c == 0).unwrap_or(info.name.len());
                String::from_utf8_lossy(&info.name[..n]).into_owned()
            };
            let mut spec = ParamSpec::new(&id.to_string(), &name, "", info.minValue, info.maxValue, info.defaultValue);
            spec.group = "Parameters".into();
            if matches!(info.unit, kAudioUnitParameterUnit_Indexed | kAudioUnitParameterUnit_Boolean)
                && info.maxValue - info.minValue <= 32.0
            {
                spec.choices = (info.minValue as i64..=info.maxValue as i64).map(|v| v.to_string()).collect();
            }
            out.push(Param { id, spec });
        }
        out
    }

    pub fn value(&self, id: u32) -> Option<f32> {
        let mut v = 0f32;
        (unsafe { AudioUnitGetParameter(self.shared.unit, id, kAudioUnitScope_Global, 0, &mut v) } == 0).then_some(v)
    }

    pub fn text(&self, id: u32, v: f64) -> Option<String> {
        let p = self.params.iter().find(|p| p.id == id)?;
        Some(p.spec.show(v as f32))
    }

    pub fn save(&self) -> Option<Vec<u8>> {
        unsafe { state(self.shared.unit) }
    }

    pub fn load_state(&self, data: &[u8]) -> bool {
        unsafe { set_state(self.shared.unit, data) }
    }

    pub fn take_dirty(&self) -> bool {
        false
    }

    /// Controls moved in its window, once let go of.
    pub fn take_moves(&self) -> Vec<(u32, f32)> {
        self.shared.moves.take().into_iter().map(|(id, v)| (id, v as f32)).collect()
    }

    pub fn idle(&self) {}

    /// Its window: the Cocoa view the unit names, put inside one of ours.
    pub fn gui(&self) -> Option<(&'static std::ffi::CStr, bool)> {
        cocoa::has_view(self.shared.unit).then_some((c"cocoa", false))
    }

    pub fn open_gui(&self, parent: Option<usize>) -> Result<(u32, u32), String> {
        let parent = parent.ok_or("it needs a window to live in")?;
        let size = cocoa::open_view(self.shared.unit, parent)?;
        self.shared.gui_open.store(true, std::sync::atomic::Ordering::Relaxed);
        // (it's let go of before `moves` goes: see Drop)
        let ids = self.params.iter().map(|p| p.id);
        *self.shared.listener.lock().unwrap() = cocoa::Listener::new(self.shared.unit, ids, &self.shared.moves);
        Ok(size)
    }

    pub fn close_gui(&self) {
        // The view goes with the window it lives in.
        self.shared.gui_open.store(false, std::sync::atomic::Ordering::Relaxed);
        *self.shared.listener.lock().unwrap() = None;
    }

    pub fn gui_requests(&self) -> (Option<(u32, u32)>, bool) {
        (None, false)
    }
}

impl Processor {
    fn midi(&mut self, status: u32, d1: u32, d2: u32) {
        unsafe { MusicDeviceMIDIEvent(self.shared.unit, status, d1, d2, 0) };
    }
    pub fn note_on(&mut self, key: u8, velocity: f32) {
        self.midi(0x90, key as u32, (velocity * 127.0).round().clamp(1.0, 127.0) as u32);
    }
    pub fn note_off(&mut self, key: u8) {
        self.midi(0x80, key as u32, 0);
    }
    pub fn control(&mut self, ctl: crate::model::Ctl, v: f32) {
        let [a, b, c] = crate::clap_host::midi_bytes(ctl, v);
        self.midi(a as u32, b as u32, c as u32);
    }
    /// Of what one note can do alone, Audio Units' MIDI has only pressure.
    pub fn expression(&mut self, key: u8, what: crate::instrument::Expression, v: f32) {
        if what == crate::instrument::Expression::Pressure {
            self.midi(0xa0, key as u32, (v * 127.0).round().clamp(0.0, 127.0) as u32);
        }
    }
    pub fn all_notes_off(&mut self) {
        self.midi(0xb0, 123, 0);
        for k in 0..128 {
            self.note_off(k);
        }
    }
    pub fn set_param(&mut self, index: usize, value: f32) {
        let Some(&id) = self.ids.get(index) else { return };
        self.last[index] = value;
        unsafe { AudioUnitSetParameter(self.shared.unit, id, kAudioUnitScope_Global, 0, value, 0) };
    }
    pub fn set_params(&mut self, values: &[f32]) {
        for (i, v) in values.iter().enumerate().take(self.ids.len()) {
            if self.last[i] != *v {
                self.set_param(i, *v);
            }
        }
    }

    /// One of its outputs, into `out`.
    fn render(&mut self, bus: u32, n: usize) {
        let mut flags = 0u32;
        let ts = AudioTimeStamp { mSampleTime: self.time, mFlags: 1, ..Default::default() };
        let mut bl = AudioBufferList2 {
            mNumberBuffers: 2,
            mBuffers: [0, 1].map(|c| AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: (n * 4) as u32,
                mData: self.out[c].as_mut_ptr() as *mut c_void,
            }),
        };
        let st = unsafe { AudioUnitRender(self.shared.unit, &mut flags, &ts, bus, n as u32, &mut bl) };
        if st != 0 {
            self.out[0][..n].fill(0.0);
            self.out[1][..n].fill(0.0);
        } else {
            // A unit may hand back its own buffers instead of filling ours.
            for c in 0..2 {
                let p = bl.mBuffers[c].mData as *const f32;
                if !p.is_null() && p != self.out[c].as_ptr() {
                    unsafe { ptr::copy_nonoverlapping(p, self.out[c].as_mut_ptr(), n) };
                }
            }
        }
    }

    /// A piece of the block: every output (the first is left in `out`), and what it made.
    fn run(&mut self, n: usize) {
        unsafe {
            *self.now.get() = self.wire.here();
            (*self.made.get()).clear();
        }
        // The main one first: that's when a unit works out all of them.
        self.render(0, n);
        std::mem::swap(&mut self.out, &mut self.side);
        for k in 0..self.wire.outs.len() {
            self.render(k as u32 + 1, n);
            let at = self.wire.at;
            for (i, f) in self.wire.outs[k].chunks_exact_mut(2).skip(at).take(n).enumerate() {
                (f[0], f[1]) = (self.out[0][i], self.out[1][i]);
            }
        }
        std::mem::swap(&mut self.out, &mut self.side);
        for e in unsafe { &*self.made.get() } {
            self.wire.note(e.frame, e.on, e.key as i16, e.velocity);
        }
        self.wire.at += n;
        self.time += n as f64;
    }

    pub fn wire(&mut self) -> &mut Wire {
        &mut self.wire
    }
    pub fn wired(&self) -> &Wire {
        &self.wire
    }

    pub fn process(&mut self, input: Option<&[f32]>, out: &mut [f32], frames: usize, add: bool) {
        let mut done = 0;
        let block = self.out[0].len();
        while done < frames {
            let n = (frames - done).min(block);
            for i in 0..n {
                let (l, r) = input.map(|x| (x[2 * (done + i)], x[2 * (done + i) + 1])).unwrap_or((0.0, 0.0));
                self.input[0][i] = l;
                self.input[1][i] = r;
            }
            self.run(n);
            for i in 0..n {
                let (l, r) = (self.out[0][i], self.out[1][i]);
                if add {
                    out[2 * (done + i)] += l;
                    out[2 * (done + i) + 1] += r;
                } else {
                    out[2 * (done + i)] = l;
                    out[2 * (done + i) + 1] = r;
                }
            }
            done += n;
        }
    }

    pub fn process_in_place(&mut self, io: &mut [f32], frames: usize) {
        if !self.effect {
            return;
        }
        let copy = io[..frames * 2].to_vec();
        self.process(Some(&copy), io, frames, false);
    }

    pub fn ids(&self) -> &[u32] {
        &self.ids
    }
    pub fn latency(&self) -> u32 {
        self.latency
    }
}

// ---- its window (macOS) ------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod cocoa {
    use super::*;
    use std::ffi::{CStr, c_char};

    #[repr(C)]
    struct AudioUnitCocoaViewInfo {
        bundle: *const c_void,
        class: [*const c_void; 1],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSSize {
        w: f64,
        h: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
        #[cfg(target_arch = "x86_64")]
        fn objc_msgSend_stret();
    }
    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {
        fn NSClassFromString(s: *const c_void) -> *mut c_void;
    }
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    unsafe fn sel(s: &CStr) -> *mut c_void {
        unsafe { sel_registerName(s.as_ptr()) }
    }

    fn info(unit: AudioUnit) -> Option<AudioUnitCocoaViewInfo> {
        let mut size = 0u32;
        let mut w = 0u8;
        if unsafe {
            AudioUnitGetPropertyInfo(unit, kAudioUnitProperty_CocoaUI, kAudioUnitScope_Global, 0, &mut size, &mut w)
        } != 0
            || size == 0
        {
            return None;
        }
        let mut v = AudioUnitCocoaViewInfo { bundle: ptr::null(), class: [ptr::null()] };
        let mut sz = std::mem::size_of::<AudioUnitCocoaViewInfo>() as u32;
        (unsafe {
            AudioUnitGetProperty(
                unit,
                kAudioUnitProperty_CocoaUI,
                kAudioUnitScope_Global,
                0,
                &mut v as *mut _ as *mut c_void,
                &mut sz,
            )
        } == 0
            && !v.bundle.is_null())
        .then_some(v)
    }

    pub fn has_view(unit: AudioUnit) -> bool {
        info(unit).is_some()
    }

    #[repr(C)]
    struct AudioUnitParameter {
        unit: AudioUnit,
        id: u32,
        scope: u32,
        element: u32,
    }
    type Heard = extern "C" fn(*mut c_void, *mut c_void, *const AudioUnitParameter, f32);

    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn AUListenerCreate(
            heard: Heard,
            data: *mut c_void,
            run_loop: *mut c_void,
            mode: *const c_void,
            interval: f32,
            out: *mut *mut c_void,
        ) -> OSStatus;
        fn AUListenerDispose(l: *mut c_void) -> OSStatus;
        fn AUListenerAddParameter(l: *mut c_void, object: *mut c_void, p: *const AudioUnitParameter) -> OSStatus;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopCommonModes: *const c_void;
        fn CFRunLoopGetMain() -> *mut c_void;
    }

    /// Hears of controls moved in a unit's window (what the host sets isn't told to it).
    pub struct Listener(*mut c_void);

    impl Listener {
        /// `to` has to outlive it.
        pub fn new(unit: AudioUnit, ids: impl Iterator<Item = u32>, to: &crate::wire::Moves) -> Option<Listener> {
            extern "C" fn heard(to: *mut c_void, _: *mut c_void, p: *const AudioUnitParameter, v: f32) {
                unsafe { (*(to as *const crate::wire::Moves)).put((*p).id, v as f64) };
            }
            let data = to as *const _ as *mut c_void;
            let mut l = ptr::null_mut();
            unsafe {
                if AUListenerCreate(heard, data, CFRunLoopGetMain(), kCFRunLoopCommonModes, 0.03, &mut l) != 0 {
                    return None;
                }
                for id in ids {
                    let p = AudioUnitParameter { unit, id, scope: kAudioUnitScope_Global, element: 0 };
                    AUListenerAddParameter(l, ptr::null_mut(), &p);
                }
            }
            Some(Listener(l))
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            unsafe { AUListenerDispose(self.0) };
        }
    }

    /// The unit's view, made from its bundle's factory class and put in `parent` (an NSView).
    pub fn open_view(unit: AudioUnit, parent: usize) -> Result<(u32, u32), String> {
        let v = info(unit).ok_or("it has no window")?;
        unsafe {
            type Id = *mut c_void;
            let send0: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let send1: unsafe extern "C" fn(Id, Id, Id) -> Id =
                std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let make_view: unsafe extern "C" fn(Id, Id, AudioUnit, NSSize) -> Id =
                std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            // A struct this big comes back through memory on Intel (objc_msgSend_stret).
            #[cfg(target_arch = "x86_64")]
            let frame = |v: Id, s: Id| -> NSRect {
                let f: unsafe extern "C" fn(*mut NSRect, Id, Id) =
                    std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
                let mut r = NSRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                f(&mut r, v, s);
                r
            };
            #[cfg(not(target_arch = "x86_64"))]
            let frame: unsafe extern "C" fn(Id, Id) -> NSRect =
                std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            // The bundle, loaded; the factory class by its name.
            let bundle = send1(objc_getClass(c"NSBundle".as_ptr()), sel(c"bundleWithURL:"), v.bundle as Id);
            if bundle.is_null() {
                return Err("its view's bundle won't open".into());
            }
            send0(bundle, sel(c"load"));
            let class = NSClassFromString(v.class[0]);
            if class.is_null() {
                return Err("its view's class is missing".into());
            }
            let factory = send0(send0(class, sel(c"alloc")), sel(c"init"));
            let view = make_view(factory, sel(c"uiViewForAudioUnit:withSize:"), unit, NSSize { w: 800.0, h: 600.0 });
            if view.is_null() {
                return Err("its view wouldn't open".into());
            }
            send1(parent as Id, sel(c"addSubview:"), view);
            let r = frame(view, sel(c"frame"));
            Ok((r.w.max(1.0) as u32, r.h.max(1.0) as u32))
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod cocoa {
    use super::*;
    pub struct Listener;
    impl Listener {
        pub fn new(_: AudioUnit, _: impl Iterator<Item = u32>, _: &crate::wire::Moves) -> Option<Listener> {
            None
        }
    }
    pub fn has_view(_: AudioUnit) -> bool {
        false
    }
    pub fn open_view(_: AudioUnit, _: usize) -> Result<(u32, u32), String> {
        Err("Audio Unit windows open on macOS".into())
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn hosts_audio_units() {
        sys::install();
        let l = list();
        assert_eq!(l.len(), 2, "{l:?}");
        let synth = l.iter().find(|i| i.instrument).unwrap();
        assert_eq!(
            (synth.id.as_str(), synth.name.as_str(), synth.vendor.as_str()),
            ("aumu:Psin:Prsm", "Test sine", "Prismo")
        );
        let (inst, mut proc) = load(&synth.id, 48000.0, 256).unwrap();
        assert_eq!(inst.params.len(), 2);
        assert_eq!(inst.params[1].spec.choices.len(), 3);
        proc.note_on(69, 1.0);
        let mut out = vec![0f32; 2 * 4800];
        proc.process(None, &mut out, 4800, false);
        let rms = (out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32).sqrt();
        assert!(rms > 0.05, "it plays: {rms}");
        // A parameter move lands, and state comes back.
        proc.set_param(0, 0.0);
        let saved = inst.save().unwrap();
        proc.set_param(0, 0.8);
        assert!(inst.load_state(&saved));
        assert_eq!(inst.value(inst.params[0].id), Some(0.0));
        proc.process(None, &mut out, 4800, false);
        assert!(out.iter().all(|x| x.abs() < 1e-6), "level 0 is silent");

        // Where the song is reaches it, and its other output and the notes it passes on come back.
        assert_eq!(inst.offers, Offers { outs: vec!["Output 2".into()], notes: true });
        proc.wire().begin(Now { tempo: 90.0, beat: 8.0, per_frame: 0.0, ..Now::default() });
        proc.note_on(64, 1.0);
        proc.note_off(69);
        proc.process(None, &mut out, 200, false);
        assert_eq!(&proc.wire().outs[0][..2], [0.09, 0.008]);
        let n: Vec<_> = proc.wire().notes.iter().map(|e| (e.frame, e.on, e.key)).collect();
        assert_eq!(n[n.len() - 2..], [(3, true, 64), (3, false, 69)]);

        // The effect pulls its input through the callback.
        let fx = l.iter().find(|i| !i.instrument).unwrap();
        let (fi, mut fp) = load(&fx.id, 48000.0, 256).unwrap();
        fp.set_param(0, 0.5);
        let mut io = vec![0.4f32; 2 * 1000];
        fp.process_in_place(&mut io, 1000);
        assert!(io.iter().all(|x| (x - 0.2).abs() < 1e-6), "{:?}", &io[..4]);
        drop((fi, fp, inst, proc));
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;

    /// Apple's own units: the DLS synth and the delay, played through the host.
    #[test]
    fn hosts_apples_audio_units() {
        let l = list();
        eprintln!("{} Audio Units", l.len());
        let synth = l.iter().find(|i| i.id == "aumu:dls :appl").expect("Apple's DLS synth is listed");
        let (inst, mut proc) = load(&synth.id, 48000.0, 512).unwrap();
        eprintln!("DLS: {} parameters, view: {:?}", inst.params.len(), inst.gui());
        proc.note_on(60, 1.0);
        let mut out = vec![0f32; 2 * 24000];
        proc.process(None, &mut out, 24000, false);
        let rms = (out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32).sqrt();
        eprintln!("DLS rms {rms}");
        assert!(rms > 1e-4, "it plays: {rms}");
        let state = inst.save().expect("a state");
        assert!(inst.load_state(&state), "its state goes back");

        let fx = l.iter().find(|i| i.id == "aufx:dely:appl").expect("Apple's delay is listed");
        let (fi, mut fp) = load(&fx.id, 48000.0, 512).unwrap();
        eprintln!("delay: {} parameters, view: {:?}", fi.params.len(), fi.gui());
        let mut io: Vec<f32> = (0..2 * 4800).map(|i| if i < 200 { 0.8 } else { 0.0 }).collect();
        fp.process_in_place(&mut io, 4800);
        let energy: f32 = io.iter().map(|x| x * x).sum();
        eprintln!("delay energy {energy}");
        assert!(energy > 0.0, "the delay passes sound");
    }
}
