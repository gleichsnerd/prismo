/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* host.c -- the kit demo's side of WebAssembly: one Prismo Kit and the calls the page makes. */
#include "prismo_kit.h"

#include <string.h>

#define EXPORT(name) __attribute__((export_name(#name)))
#define BLOCK 4096

static prismo_kit *kit;
static float out[2 * BLOCK];
static char str[64];

EXPORT(setup) void setup(float sr) { kit = prismo_kit_new(sr, 512); }
EXPORT(str_buf) char *str_buf(void) { return str; }
EXPORT(out_ptr) float *out_ptr(void) { return out; }
EXPORT(render) void render(int n) { prismo_kit_render(kit, out, n > BLOCK ? BLOCK : n); }

EXPORT(trigger) void trigger(int pad, float vel) { prismo_kit_trigger(kit, pad, vel); }
EXPORT(cut) void cut(void) { prismo_kit_cut(kit); }
EXPORT(pad_param) int pad_param(void) { return prismo_kit_pad_param_find(str); }
EXPORT(kit_param) int kit_param(void) { return prismo_kit_param_find(str); }
EXPORT(pad_set) void pad_set(int pad, int p, float v) { prismo_kit_pad_set(kit, pad, p, v); }
EXPORT(pad_get) float pad_get(int pad, int p) { return prismo_kit_pad_get(kit, pad, p); }
EXPORT(kit_set) void kit_set(int p, float v) { prismo_kit_set(kit, p, v); }
EXPORT(kit_get) float kit_get(int p) { return prismo_kit_get(kit, p); }
EXPORT(set_model) void set_model(int pad, int m) { prismo_kit_pad_set_model(kit, pad, m); }
EXPORT(model) int model(int pad) { return prismo_kit_pad_model(kit, pad); }

EXPORT(set_step) void set_step(int pattern, int pad, int step, float vel, float chance, int flam, int ratchet, float nudge) {
    prismo_kit_step s = {vel, chance, flam, ratchet, nudge};
    prismo_kit_set_step(kit, pattern, pad, step, &s);
}
EXPORT(set_length) void set_length(int pattern, int n) { prismo_kit_set_length(kit, pattern, n); }
EXPORT(play) void play(int on) { prismo_kit_play(kit, on); }
EXPORT(rewind_to) void rewind_to(double beat) { prismo_kit_locate(kit, beat); }
EXPORT(queue) void queue(int p) { prismo_kit_queue_pattern(kit, p); }
EXPORT(step_now) int step_now(void) { return (int)prismo_kit_readout(kit, PRISMO_KIT_READ_STEP); }
EXPORT(pattern_now) int pattern_now(void) { return (int)prismo_kit_readout(kit, PRISMO_KIT_READ_PATTERN); }
EXPORT(voices) int voices(void) { return (int)prismo_kit_readout(kit, PRISMO_KIT_READ_VOICES); }
EXPORT(activity) float activity(int pad) { return prismo_kit_pad_activity(kit, pad); }
