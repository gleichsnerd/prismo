// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The C engines' public APIs, as much of them as the DAW uses: Prismo Engine
//! (`engine/include/prismo_engine.h`), Prismo Sampler, Prismo Kit and Prismo Instruments.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_float, c_int, c_void};

#[repr(C)]
pub struct prismo {
    _private: [u8; 0],
}
#[repr(C)]
pub struct prismo_sampler {
    _private: [u8; 0],
}
#[repr(C)]
pub struct prismo_kit {
    _private: [u8; 0],
}

#[repr(C)]
pub struct prismo_instrument {
    _private: [u8; 0],
}

#[repr(C)]
pub struct prismo_param {
    pub id: *const c_char,
    pub label: *const c_char,
    pub unit: *const c_char,
    pub min: c_float,
    pub max: c_float,
    pub def: c_float,
    pub flags: c_int,
}

#[repr(C)]
pub struct prismo_instrument_param {
    pub id: *const c_char,
    pub label: *const c_char,
    pub unit: *const c_char,
    pub min: c_float,
    pub max: c_float,
    pub def: c_float,
    pub flags: c_int,
}
pub const PRISMO_INSTRUMENT_LOG: c_int = 1;
pub const PRISMO_INSTRUMENT_STEPPED: c_int = 2;
pub const PRISMO_INSTRUMENT_TOGGLE: c_int = 4;

#[repr(C)]
pub struct prismo_fx {
    _private: [u8; 0],
}

#[repr(C)]
pub struct prismo_limiter {
    _private: [u8; 0],
}

#[repr(C)]
pub struct prismo_kit_param {
    pub id: *const c_char,
    pub label: *const c_char,
    pub unit: *const c_char,
    pub min: c_float,
    pub max: c_float,
    pub def: c_float,
    pub choices: c_int,
    pub choice_names: *const *const c_char,
}

#[repr(C)]
pub struct prismo_sampler_param {
    pub id: *const c_char,
    pub label: *const c_char,
    pub unit: *const c_char,
    pub min: c_float,
    pub max: c_float,
    pub def: c_float,
    pub choices: c_int,
    pub choice_names: *const *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct prismo_sampler_zone {
    pub sample: c_int,
    pub root: c_float,
    pub tune: c_float,
    pub key_track: c_float,
    pub key_lo: c_float,
    pub key_hi: c_float,
    pub vel_lo: c_float,
    pub vel_hi: c_float,
    pub key_fade_lo: c_float,
    pub key_fade_hi: c_float,
    pub vel_fade_lo: c_float,
    pub vel_fade_hi: c_float,
    pub gain_db: c_float,
    pub pan: c_float,
    pub start: c_int,
    pub end: c_int,
    pub loop_mode: c_int,
    pub loop_start: c_int,
    pub loop_end: c_int,
    pub loop_fade: c_int,
    pub trigger: c_int,
    pub release_decay_db: c_float,
    pub one_shot: c_int,
    pub rr_group: c_int,
    pub rr_slot: c_int,
    pub choke_group: c_int,
}

pub const PRISMO_SAMPLER_MAX_ZONES: usize = 4096;
pub const PRISMO_SAMPLER_MAX_SAMPLES: usize = 4096;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct prismo_sampler_shape {
    pub delay: c_float,
    pub amp_attack: c_float,
    pub amp_hold: c_float,
    pub amp_decay: c_float,
    pub amp_release: c_float,
    pub amp_sustain: c_float,
    pub vel_amp: c_float,
    pub cutoff: c_float,
    pub resonance: c_float,
    pub fenv_amount: c_float,
    pub fenv_attack: c_float,
    pub fenv_decay: c_float,
    pub fenv_release: c_float,
    pub fenv_sustain: c_float,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct prismo_sampler_lfo {
    pub wave: c_int,
    pub delay: c_float,
    pub fade: c_float,
    pub rate: c_float,
    pub pitch: c_float,
    pub level: c_float,
    pub cutoff: c_float,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct prismo_sampler_motion {
    pub lfo: [prismo_sampler_lfo; 3],
    pub penv_amount: c_float,
    pub penv_delay: c_float,
    pub penv_attack: c_float,
    pub penv_hold: c_float,
    pub penv_decay: c_float,
    pub penv_sustain: c_float,
    pub penv_release: c_float,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct prismo_sampler_route {
    pub from: c_int,
    pub to: c_int,
    pub curve: c_int,
    pub lo: c_float,
    pub hi: c_float,
    pub both_ways: c_int,
    pub by: c_int,
    pub amount: c_float,
}

#[repr(C)]
pub struct prismo_font {
    _p: [u8; 0],
}
#[repr(C)]
pub struct prismo_font_sound {
    _p: [u8; 0],
}

#[repr(C)]
pub struct prismo_font_source {
    pub path: *const c_char,
    pub packed: c_int,
    pub channels: c_int,
    pub frames: c_int,
    pub rate: c_float,
}

#[repr(C)]
pub struct prismo_font_place {
    pub source: c_int,
    pub rests: c_int,
    pub loop_fade: c_float,
    pub zone: prismo_sampler_zone,
    pub shape: prismo_sampler_shape,
    pub motion: prismo_sampler_motion,
    pub routes: *const prismo_sampler_route,
    pub route_count: c_int,
}

#[repr(C)]
pub struct prismo_sampler_streams {
    pub block_frames: c_int,
    pub user: *mut c_void,
    pub block: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> *const c_float,
    pub frames: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
}

unsafe extern "C" {
    // Prismo Engine
    pub fn prismo_new(sample_rate: c_float, max_block: c_int) -> *mut prismo;
    pub fn prismo_free(p: *mut prismo);
    pub fn prismo_param_count() -> c_int;
    pub fn prismo_param_info(index: c_int) -> *const prismo_param;
    pub fn prismo_param_find(id: *const c_char) -> c_int;
    pub fn prismo_set(p: *mut prismo, index: c_int, value: c_float);
    pub fn prismo_set_now(p: *mut prismo, index: c_int, value: c_float);
    pub fn prismo_get(p: *const prismo, index: c_int) -> c_float;
    pub fn prismo_defaults(p: *mut prismo);
    pub fn prismo_note_on(p: *mut prismo, note: c_int, velocity: c_float);
    pub fn prismo_note_off(p: *mut prismo, note: c_int);
    pub fn prismo_all_notes_off(p: *mut prismo);
    pub fn prismo_set_tempo(p: *mut prismo, bpm: c_float);
    pub fn prismo_render_add(p: *mut prismo, out: *mut c_float, frames: c_int);
    pub fn prismo_load_wavetable(
        p: *mut prismo,
        osc: c_int,
        frames: *const c_float,
        frame_len: c_int,
        count: c_int,
    ) -> c_int;
    pub fn prismo_load_morph(
        p: *mut prismo,
        osc: c_int,
        frames: *const c_float,
        frame_len: c_int,
        count: c_int,
    ) -> c_int;
    pub fn prismo_draw_lfo(p: *mut prismo, lfo: c_int, points: *const c_float, count: c_int) -> c_int;
    pub fn prismo_load_sample_simple(
        p: *mut prismo,
        osc: c_int,
        audio: *const c_float,
        frames: c_int,
        channels: c_int,
        sample_rate: c_float,
        root: c_float,
    ) -> c_int;

    pub fn prismo_pitch_bend(p: *mut prismo, semitones: c_float);
    pub fn prismo_note_bend(p: *mut prismo, note: c_int, semitones: c_float);
    pub fn prismo_pressure(p: *mut prismo, note: c_int, amount: c_float);
    pub fn prismo_tune(p: *mut prismo, note: c_int, semitones: c_float);
    pub fn prismo_slide(p: *mut prismo, note: c_int, amount: c_float);
    pub fn prismo_note_mod(p: *mut prismo, note: c_int, index: c_int, amount: c_float);

    // Standalone effects
    pub fn prismo_fx_new(sample_rate: c_float, max_block: c_int) -> *mut prismo_fx;
    pub fn prismo_fx_free(f: *mut prismo_fx);
    pub fn prismo_fx_reset(f: *mut prismo_fx);
    pub fn prismo_fx_process(
        f: *mut prismo_fx,
        kind: c_int,
        io: *mut c_float,
        frames: c_int,
        knobs: *const c_float,
        mix: c_float,
        bpm: c_float,
        wet_lo: c_float,
        wet_hi: c_float,
    );
    pub fn prismo_fx_peak(f: *const prismo_fx) -> c_float;
    pub fn prismo_fx_load_impulse(
        f: *mut prismo_fx,
        audio: *const c_float,
        frames: c_int,
        channels: c_int,
        sample_rate: c_float,
        max_seconds: c_float,
    ) -> c_int;
    pub fn prismo_limiter_new(sample_rate: c_float) -> *mut prismo_limiter;
    pub fn prismo_limiter_free(l: *mut prismo_limiter);
    pub fn prismo_limiter_latency(l: *const prismo_limiter) -> c_int;
    pub fn prismo_limiter_process(
        l: *mut prismo_limiter,
        io: *mut c_float,
        frames: c_int,
        gain_db: c_float,
        ceiling_db: c_float,
        release_ms: c_float,
    );
    pub fn prismo_limiter_reduction(l: *const prismo_limiter) -> c_float;

    // Prismo Sampler
    pub fn prismo_sampler_share_samples(s: *mut prismo_sampler, from: *const prismo_sampler) -> c_int;
    pub fn prismo_sampler_param_count() -> c_int;
    pub fn prismo_sampler_param_info(index: c_int) -> *const prismo_sampler_param;
    pub fn prismo_sampler_param_find(id: *const c_char) -> c_int;
    pub fn prismo_sampler_set(s: *mut prismo_sampler, index: c_int, value: c_float);
    pub fn prismo_sampler_tune(s: *mut prismo_sampler, note: c_int, semitones: c_float);
    pub fn prismo_sampler_pitch_bend(s: *mut prismo_sampler, semitones: c_float);
    pub fn prismo_sampler_new(sample_rate: c_float, max_block: c_int) -> *mut prismo_sampler;
    pub fn prismo_sampler_free(s: *mut prismo_sampler);
    pub fn prismo_sampler_add_sample(
        s: *mut prismo_sampler,
        audio: *const c_float,
        frames: c_int,
        channels: c_int,
        sample_rate: c_float,
    ) -> c_int;
    pub fn prismo_sampler_set_streams(s: *mut prismo_sampler, streams: *const prismo_sampler_streams) -> c_int;
    pub fn prismo_sampler_add_sample_stream(
        s: *mut prismo_sampler,
        left: c_int,
        right: c_int,
        sample_rate: c_float,
    ) -> c_int;
    pub fn prismo_sampler_sample_count(s: *const prismo_sampler) -> c_int;
    pub fn prismo_font_open(path: *const c_char, why: *mut c_char, size: c_int) -> *mut prismo_font;
    pub fn prismo_font_close(f: *mut prismo_font);
    pub fn prismo_font_count(f: *const prismo_font) -> c_int;
    pub fn prismo_font_id(f: *const prismo_font, i: c_int) -> *const c_char;
    pub fn prismo_font_name(f: *const prismo_font, i: c_int) -> *const c_char;
    pub fn prismo_font_file_count(f: *mut prismo_font) -> c_int;
    pub fn prismo_font_file(f: *const prismo_font, i: c_int) -> *const c_char;
    pub fn prismo_font_read(
        f: *mut prismo_font,
        id: *const c_char,
        why: *mut c_char,
        size: c_int,
    ) -> *mut prismo_font_sound;
    pub fn prismo_font_sound_free(x: *mut prismo_font_sound);
    pub fn prismo_font_source_count(x: *const prismo_font_sound) -> c_int;
    pub fn prismo_font_source_at(x: *const prismo_font_sound, i: c_int) -> *const prismo_font_source;
    pub fn prismo_font_audio(x: *const prismo_font_sound, i: c_int, out: *mut c_float) -> c_int;
    pub fn prismo_font_packed(x: *const prismo_font_sound, i: c_int, out: *mut c_void) -> c_int;
    pub fn prismo_font_place_count(x: *const prismo_font_sound) -> c_int;
    pub fn prismo_font_place_at(x: *const prismo_font_sound, i: c_int) -> *const prismo_font_place;
    pub fn prismo_font_missing(x: *const prismo_font_sound) -> c_int;
    pub fn prismo_font_value_count(x: *const prismo_font_sound) -> c_int;
    pub fn prismo_font_value_id(x: *const prismo_font_sound, i: c_int) -> *const c_char;
    pub fn prismo_font_value(x: *const prismo_font_sound, i: c_int) -> c_float;
    pub fn prismo_font_begins(x: *const prismo_font_sound, controller: c_int) -> c_float;
    pub fn prismo_font_listens(x: *const prismo_font_sound, controller: c_int) -> c_int;
    pub fn prismo_font_give(
        x: *const prismo_font_sound,
        s: *mut prismo_sampler,
        samples: *const c_int,
        rates: *const c_float,
    ) -> c_int;
    pub fn prismo_sampler_sustain(s: *mut prismo_sampler, down: c_int);
    pub fn prismo_sampler_control(s: *mut prismo_sampler, from: c_int, value: c_float);
    pub fn prismo_sampler_zone_init(z: *mut prismo_sampler_zone, sample: c_int);
    pub fn prismo_sampler_add_zone(s: *mut prismo_sampler, z: *const prismo_sampler_zone) -> c_int;
    pub fn prismo_sampler_set_by_id(s: *mut prismo_sampler, id: *const c_char, value: c_float) -> c_int;
    pub fn prismo_sampler_note_on(s: *mut prismo_sampler, note: c_int, velocity: c_float);
    pub fn prismo_sampler_note_off(s: *mut prismo_sampler, note: c_int);
    pub fn prismo_sampler_all_notes_off(s: *mut prismo_sampler);
    pub fn prismo_sampler_render_add(s: *mut prismo_sampler, out: *mut c_float, frames: c_int);

    // Prismo Instruments
    pub fn prismo_instruments_count() -> c_int;
    pub fn prismo_instruments_name(index: c_int) -> *const c_char;
    pub fn prismo_instruments_param_count(index: c_int) -> c_int;
    pub fn prismo_instruments_params(index: c_int) -> *const prismo_instrument_param;
    pub fn prismo_instruments_samples(index: c_int) -> c_int;
    pub fn prismo_instruments_find(id: *const c_char) -> c_int;
    pub fn prismo_instrument_new(id: *const c_char, sample_rate: c_float, max_block: c_int) -> *mut prismo_instrument;
    pub fn prismo_instrument_free(p: *mut prismo_instrument);
    pub fn prismo_instrument_set(p: *mut prismo_instrument, param: c_int, value: c_float);
    pub fn prismo_instrument_load_sample(
        p: *mut prismo_instrument,
        which: c_int,
        mono: *const c_float,
        frames: c_int,
        sample_rate: c_float,
        root: c_int,
    ) -> c_int;
    pub fn prismo_instrument_set_tempo(p: *mut prismo_instrument, bpm: c_float);
    pub fn prismo_instrument_note_on(p: *mut prismo_instrument, note: c_int, velocity: c_float);
    pub fn prismo_instrument_note_off(p: *mut prismo_instrument, note: c_int);
    pub fn prismo_instrument_all_off(p: *mut prismo_instrument);
    pub fn prismo_instrument_bend(p: *mut prismo_instrument, semitones: c_float);
    pub fn prismo_instrument_note_bend(p: *mut prismo_instrument, note: c_int, semitones: c_float);
    pub fn prismo_instrument_pressure(p: *mut prismo_instrument, note: c_int, amount: c_float);
    pub fn prismo_instrument_slide(p: *mut prismo_instrument, note: c_int, amount: c_float);
    pub fn prismo_instrument_tune(p: *mut prismo_instrument, note: c_int, semitones: c_float);
    pub fn prismo_instrument_render_add(p: *mut prismo_instrument, io: *mut c_float, frames: c_int);

    // Prismo Kit
    pub fn prismo_kit_new(sample_rate: c_float, max_block: c_int) -> *mut prismo_kit;
    pub fn prismo_kit_free(k: *mut prismo_kit);
    pub fn prismo_kit_note_on(k: *mut prismo_kit, note: c_int, velocity: c_float);
    pub fn prismo_kit_note_off(k: *mut prismo_kit, note: c_int);
    pub fn prismo_kit_cut(k: *mut prismo_kit);
    pub fn prismo_kit_set_by_id(k: *mut prismo_kit, id: *const c_char, value: c_float) -> c_int;
    pub fn prismo_kit_pad_add_layer(
        k: *mut prismo_kit,
        pad: c_int,
        audio: *const c_float,
        frames: c_int,
        channels: c_int,
        sample_rate: c_float,
        vel_lo: c_float,
        vel_hi: c_float,
        take: c_int,
    ) -> c_int;
    pub fn prismo_kit_pad_name(k: *const prismo_kit, pad: c_int) -> *const c_char;
    pub fn prismo_kit_pad_note(k: *const prismo_kit, pad: c_int) -> c_int;
    pub fn prismo_kit_param_count() -> c_int;
    pub fn prismo_kit_param_info(index: c_int) -> *const prismo_kit_param;
    pub fn prismo_kit_param_find(id: *const c_char) -> c_int;
    pub fn prismo_kit_set(k: *mut prismo_kit, index: c_int, value: c_float);
    pub fn prismo_kit_pad_param_count() -> c_int;
    pub fn prismo_kit_pad_param_info(index: c_int) -> *const prismo_kit_param;
    pub fn prismo_kit_pad_get(k: *const prismo_kit, pad: c_int, index: c_int) -> c_float;
    pub fn prismo_kit_pad_param_find(id: *const c_char) -> c_int;
    pub fn prismo_kit_pad_set(k: *mut prismo_kit, pad: c_int, index: c_int, value: c_float);
    pub fn prismo_kit_render_add(k: *mut prismo_kit, out: *mut c_float, frames: c_int);
}
