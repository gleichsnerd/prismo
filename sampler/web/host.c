/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* host.c -- the sampler demo's side of WebAssembly: four instruments built here from sounds
 * made in code, and the few calls the page needs. One sampler per instrument, so switching
 * is instant. */
#include "prismo_sampler.h"

#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define EXPORT(name) __attribute__((export_name(#name)))
#define BLOCK 4096
#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

enum { KEYS, KIT, PAD, ALIAS, INSTRUMENTS };
static prismo_sampler *inst[INSTRUMENTS];
static int cur = KEYS;
static float rate = 48000.f;
static float out[2 * BLOCK];
static int zones_now[256];

static uint32_t seed = 0x12345678u;
static float noise(void) {
    seed ^= seed << 13, seed ^= seed >> 17, seed ^= seed << 5;
    return (float)(int32_t)seed / 2147483648.f;
}

/* a sine by rotation: cheap enough to build every instrument at start-up */
typedef struct { double c, s, k; } osc;
static osc osc_make(double hz, double phase) {
    osc o = {cos(phase), sin(phase), 2 * M_PI * hz / rate};
    return o;
}
static inline float osc_next(osc *o, double cw, double sw) {
    double c = o->c * cw - o->s * sw, s = o->s * cw + o->c * sw;
    o->c = c, o->s = s;
    return (float)s;
}

/* ---- keys: a struck tone, two layers, two takes, five roots, and a key-up thunk ---- */
static float *struck(float note, float bright, int take, int frames) {
    float *x = calloc((size_t)frames * 2, sizeof(float));
    double hz = 440.0 * pow(2.0, (note - 69.0) / 12.0);
    for (int h = 1; h <= 10; h++) {
        double f = hz * h * (1.0 + 0.0004 * h * h);
        if (f > rate * 0.45) break;
        double amp = pow(bright, h - 1) / h, decay = exp(-1.0 / ((1.2 + 3.0 / h + 0.3 * take) * rate));
        for (int c = 0; c < 2; c++) {
            double w = 2 * M_PI * f * (c ? 1.0 + 0.0007 * (take ? 1 : -1) : 1.0) / rate, cw = cos(w), sw = sin(w);
            osc o = {cos(0.3 * h * (c + 1) + take), sin(0.3 * h * (c + 1) + take), 0};
            double e = 0.25 * amp;
            for (int i = 0; i < frames; i++, e *= decay) x[2 * i + c] += (float)(e * osc_next(&o, cw, sw));
        }
    }
    for (int i = 0; i < 64; i++) x[2 * i] *= i / 64.f, x[2 * i + 1] *= i / 64.f;
    return x;
}

static int add(prismo_sampler *s, float *audio, int frames) {
    int id = prismo_sampler_add_sample(s, audio, frames, 2, rate);
    free(audio);
    return id;
}

static void build_keys(prismo_sampler *s) {
    int len = (int)(2.5f * rate);
    for (int r = 0; r < 5; r++) {
        float root = 36.f + 12.f * r;
        for (int layer = 0; layer < 2; layer++)
            for (int take = 0; take < 2; take++) {
                prismo_sampler_zone z;
                prismo_sampler_zone_init(&z, add(s, struck(root, layer ? 0.75f : 0.4f, take, len), len));
                z.root = root;
                z.key_lo = r ? root - 6.f : 0.f, z.key_hi = r < 4 ? root + 7.f : 127.f;
                z.key_fade_lo = r ? 2.f : 0.f, z.key_fade_hi = r < 4 ? 2.f : 0.f;
                if (layer) z.vel_lo = 0.45f, z.vel_fade_lo = 0.2f;
                else z.vel_hi = 0.65f, z.vel_fade_hi = 0.2f;
                z.rr_group = 1 + r * 2 + layer;
                z.rr_slot = take + 1;
                prismo_sampler_add_zone(s, &z);
            }
    }
    int tl = (int)(rate / 4);
    float *t = calloc((size_t)tl * 2, sizeof(float)), lp = 0;
    for (int i = 0; i < tl; i++) {
        lp += 0.05f * (noise() - lp);
        t[2 * i] = t[2 * i + 1] = 0.6f * lp * expf(-i / (0.02f * rate));
    }
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, add(s, t, tl));
    z.trigger = PRISMO_SAMPLER_TRIGGER_RELEASE;
    z.key_track = 0.f, z.gain_db = -12.f, z.release_decay_db = 6.f;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_set_by_id(s, "amp_release", 0.4f);
    prismo_sampler_set_by_id(s, "vel_amp", 0.5f);
    prismo_sampler_set_by_id(s, "volume", -4.f);
}

/* ---- kit: nine one-shot pads; three snare takes in turn; the hats choke each other ---- */
static float *drum(int kind, int take, int frames) {
    float *x = calloc((size_t)frames * 2, sizeof(float));
    float hp = 0, lp = 0, prev = 0;
    double ph = 0;
    for (int i = 0; i < frames; i++) {
        float t = i / rate, v = 0, n = noise();
        switch (kind) {
        case 0: { /* kick: a sine falling 150 to 45 Hz */
            double f = 45 + 105 * exp(-t / 0.035);
            ph += 2 * M_PI * f / rate;
            v = 0.9f * (float)sin(ph) * expf(-t / 0.35f) + 0.2f * n * expf(-t / 0.002f);
        } break;
        case 1: { /* snare: a body and a rattle, a little different each take */
            ph += 2 * M_PI * (185 + 12 * take) / rate;
            hp = n - prev, prev = n;
            v = 0.45f * (float)sin(ph) * expf(-t / 0.06f) + (0.42f + 0.05f * take) * hp * expf(-t / (0.12f + 0.02f * take));
        } break;
        case 2: { /* clap: four bursts, then a tail */
            float env = 0;
            for (int b = 0; b < 4; b++) {
                float tb = t - b * 0.011f;
                if (tb >= 0) env = fmaxf(env, expf(-tb / 0.006f));
            }
            env = fmaxf(env, 0.5f * expf(-(t - 0.033f) / 0.09f) * (t > 0.033f));
            lp += 0.3f * (n - lp);
            v = 0.8f * (n - lp) * env;
        } break;
        case 3: case 4: { /* hats: bright noise, closed short, open long */
            hp = n - prev, prev = n;
            lp += 0.6f * (hp - lp);
            v = 0.5f * lp * expf(-t / (kind == 3 ? 0.04f : 0.45f));
        } break;
        case 5: case 6: { /* toms */
            double f0 = kind == 5 ? 95 : 150, f = f0 * (1 + 0.5 * exp(-t / 0.05));
            ph += 2 * M_PI * f / rate;
            v = 0.8f * (float)sin(ph) * expf(-t / 0.3f);
        } break;
        case 7: { /* crash */
            hp = n - prev, prev = n;
            v = 0.35f * hp * expf(-t / 1.2f) * (1 - expf(-t / 0.002f));
        } break;
        default: { /* rim */
            ph += 2 * M_PI * 1700 / rate;
            v = 0.6f * (float)sin(ph) * expf(-t / 0.012f) + 0.3f * n * expf(-t / 0.004f);
        }
        }
        x[2 * i] = v * (kind == 3 || kind == 4 ? 0.85f : 1.f);
        x[2 * i + 1] = v * (kind == 3 || kind == 4 ? 1.f : (kind == 5 ? 0.9f : 1.f));
    }
    return x;
}

static void pad_zone(prismo_sampler *s, int kind, int take, int note, float secs, int rr, int slot, int choke) {
    int len = (int)(secs * rate);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, add(s, drum(kind, take, len), len));
    z.key_lo = z.key_hi = z.root = (float)note;
    z.one_shot = 1;
    z.rr_group = rr, z.rr_slot = slot, z.choke_group = choke;
    prismo_sampler_add_zone(s, &z);
}

static void build_kit(prismo_sampler *s) {
    pad_zone(s, 0, 0, 36, 0.9f, 0, 0, 0);
    for (int k = 0; k < 3; k++) pad_zone(s, 1, k, 38, 0.6f, 1, k + 1, 0);
    pad_zone(s, 2, 0, 39, 0.5f, 0, 0, 0);
    pad_zone(s, 3, 0, 42, 0.3f, 0, 0, 1);
    pad_zone(s, 4, 0, 46, 1.6f, 0, 0, 1);
    pad_zone(s, 5, 0, 45, 0.9f, 0, 0, 0);
    pad_zone(s, 6, 0, 48, 0.9f, 0, 0, 0);
    pad_zone(s, 7, 0, 49, 3.0f, 0, 0, 0);
    pad_zone(s, 8, 0, 37, 0.15f, 0, 0, 0);
    prismo_sampler_set_by_id(s, "amp_attack", 0.f);
    prismo_sampler_set_by_id(s, "vel_amp", 0.6f);
    prismo_sampler_set_by_id(s, "polyphony", 64.f);
    prismo_sampler_set_by_id(s, "volume", -14.f);
}

/* ---- pad: a breathing choir-ish tone at three roots, looped while held ---- */
static float *choir(float note, int frames) {
    float *x = calloc((size_t)frames * 2, sizeof(float));
    double hz = 440.0 * pow(2.0, (note - 69.0) / 12.0);
    static const float formant[] = {1.0f, 0.6f, 0.9f, 0.5f, 0.35f, 0.5f, 0.25f, 0.15f, 0.2f, 0.1f, 0.08f, 0.05f};
    for (int h = 1; h <= 12; h++) {
        if (hz * h > rate * 0.45) break;
        for (int c = 0; c < 2; c++)
            for (int voice = 0; voice < 3; voice++) {
                double det = 1.0 + (voice - 1) * 0.0035 + c * 0.0011;
                double w = 2 * M_PI * hz * h * det / rate, cw = cos(w), sw = sin(w);
                osc o = {cos(h * 1.7 + voice * 2.1 + c), sin(h * 1.7 + voice * 2.1 + c), 0};
                float a = 0.06f * formant[h - 1], sw2 = 0.f;
                double lw = 2 * M_PI * (0.23 + 0.07 * voice + 0.05 * h) / rate;
                for (int i = 0; i < frames; i++) {
                    if (!(i & 63)) sw2 = a * (0.75f + 0.25f * sinf((float)(lw * i))); /* the slow swell, every 64 frames */
                    x[2 * i + c] += sw2 * osc_next(&o, cw, sw);
                }
            }
    }
    for (int i = 0; i < 2400; i++) x[2 * i] *= i / 2400.f, x[2 * i + 1] *= i / 2400.f;
    return x;
}

static void build_pad(prismo_sampler *s) {
    int len = (int)(5.f * rate);
    for (int r = 0; r < 3; r++) {
        float root = 48.f + 12.f * r;
        prismo_sampler_zone z;
        prismo_sampler_zone_init(&z, add(s, choir(root, len), len));
        z.root = root;
        z.key_lo = r ? root - 6.f : 0.f, z.key_hi = r < 2 ? root + 5.f : 127.f;
        z.loop_mode = PRISMO_SAMPLER_LOOP_FORWARD;
        z.loop_start = (int)(1.2f * rate), z.loop_end = (int)(4.6f * rate), z.loop_fade = (int)(1.0f * rate);
        prismo_sampler_add_zone(s, &z);
    }
    prismo_sampler_set_by_id(s, "amp_attack", 0.35f);
    prismo_sampler_set_by_id(s, "amp_release", 1.6f);
    prismo_sampler_set_by_id(s, "filter", 2.f);
    prismo_sampler_set_by_id(s, "cutoff", 1800.f);
    prismo_sampler_set_by_id(s, "resonance", 0.2f);
    prismo_sampler_set_by_id(s, "fenv_amount", 1.5f);
    prismo_sampler_set_by_id(s, "fenv_attack", 0.6f);
    prismo_sampler_set_by_id(s, "fenv_decay", 2.f);
    prismo_sampler_set_by_id(s, "fenv_sustain", 0.4f);
    prismo_sampler_set_by_id(s, "vel_amp", 0.3f);
}

/* ---- aliasing: a bright saw with partials up to 20 kHz, one root, played up high ---- */
static void build_alias(prismo_sampler *s) {
    int len = (int)(2.f * rate);
    float *x = calloc((size_t)len * 2, sizeof(float));
    double hz = 220.0;
    for (int h = 1; hz * h < 20000; h++) {
        double w = 2 * M_PI * hz * h / rate, cw = cos(w), sw = sin(w);
        osc o = {1, 0, 0};
        float a = 0.3f / h;
        for (int i = 0; i < len; i++) {
            float v = a * osc_next(&o, cw, sw);
            x[2 * i] += v, x[2 * i + 1] += v;
        }
    }
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, add(s, x, len));
    z.root = 57;
    z.loop_mode = PRISMO_SAMPLER_LOOP_FORWARD;
    z.loop_start = 4800, z.loop_end = 4800 + 218 * 20; /* whole periods: 220 Hz at 48 kHz is 218.18 frames */
    z.loop_fade = 2000;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_set_by_id(s, "amp_release", 0.15f);
    prismo_sampler_set_by_id(s, "vel_amp", 0.f);
    prismo_sampler_set_by_id(s, "volume", -8.f);
}

/* ---- the calls the page makes ---- */

EXPORT(setup) void setup(float sr) {
    rate = sr;
    void (*build[INSTRUMENTS])(prismo_sampler *) = {build_keys, build_kit, build_pad, build_alias};
    for (int i = 0; i < INSTRUMENTS; i++) {
        inst[i] = prismo_sampler_new(sr, 512);
        build[i](inst[i]);
    }
}
EXPORT(choose) void choose(int i) {
    if (i < 0 || i >= INSTRUMENTS || i == cur) return;
    prismo_sampler_all_notes_off(inst[cur]);
    cur = i;
}
EXPORT(note_on) void note_on(int note, float vel) { prismo_sampler_note_on(inst[cur], note, vel); }
EXPORT(note_off) void note_off(int note) { prismo_sampler_note_off(inst[cur], note); }
EXPORT(sustain) void sustain(int down) { prismo_sampler_sustain(inst[cur], down); }
EXPORT(panic) void panic(void) { prismo_sampler_all_sound_off(inst[cur]); }
EXPORT(set) void set(int p, float v) { prismo_sampler_set(inst[cur], p, v); }
EXPORT(get) float get(int p) { return prismo_sampler_get(inst[cur], p); }
EXPORT(param_find) int param_find(const char *id) { return prismo_sampler_param_find(id); }
EXPORT(str_buf) char *str_buf(void) {
    static char b[64];
    return b;
}
EXPORT(out_ptr) float *out_ptr(void) { return out; }

/* render n frames (at most BLOCK) of every instrument: the one let go keeps ringing out */
EXPORT(render) void render(int n) {
    if (n > BLOCK) n = BLOCK;
    prismo_sampler_render(inst[0], out, n);
    for (int i = 1; i < INSTRUMENTS; i++)
        if (prismo_sampler_readout(inst[i], PRISMO_SAMPLER_READ_VOICES) > 0.f || i == cur)
            prismo_sampler_render_add(inst[i], out, n);
}
EXPORT(voices) int voices(void) { return (int)prismo_sampler_readout(inst[cur], PRISMO_SAMPLER_READ_VOICES); }
EXPORT(last_zone) int last_zone(void) { return (int)prismo_sampler_readout(inst[cur], PRISMO_SAMPLER_READ_LAST_ZONE); }
EXPORT(zones_ptr) int *zones_ptr(void) { return zones_now; }
EXPORT(zones_now_count) int zones_now_count(void) { return prismo_sampler_voice_zones(inst[cur], zones_now, 256); }

/* zone i of instrument k: 0 key_lo, 1 key_hi, 2 vel_lo, 3 vel_hi, 4 rr group, 5 rr slot, 6 choke,
 * 7 loop mode, 8 trigger, 9 root, 10 key fade lo, 11 key fade hi, 12 vel fade lo, 13 vel fade hi */
EXPORT(zone_count) int zone_count(int k) { return prismo_sampler_zone_count(inst[k]); }
EXPORT(zone_field) float zone_field(int k, int i, int f) {
    prismo_sampler_zone z;
    if (prismo_sampler_get_zone(inst[k], i, &z)) return 0;
    float v[14] = {z.key_lo, z.key_hi, z.vel_lo, z.vel_hi, (float)z.rr_group, (float)z.rr_slot, (float)z.choke_group,
                   (float)z.loop_mode, (float)z.trigger, z.root, z.key_fade_lo, z.key_fade_hi, z.vel_fade_lo, z.vel_fade_hi};
    return f >= 0 && f < 14 ? v[f] : 0;
}
