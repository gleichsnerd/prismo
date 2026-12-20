/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* factory.c -- Prismo Sampler's factory instruments, made in code (as in the sampler's web
 * demo), so the plugin carries no recordings: Keys (a struck tone, two velocity layers, two
 * takes each, five roots and a key-up thunk) and Choir (a breathing pad at three roots, looped
 * while held). Made once, at 48 kHz, the first time one is asked for; a project that uses one
 * saves its name, not its audio. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

#define RATE 48000.0
#define PI 3.14159265358979323846

static uint32_t seed = 0x12345678u;
static float noise(void) {
    seed ^= seed << 13, seed ^= seed >> 17, seed ^= seed << 5;
    return (float)(int32_t)seed / 2147483648.f;
}

typedef struct osc {
    double c, s;
} osc;
static inline float osc_next(osc *o, double cw, double sw) {
    double c = o->c * cw - o->s * sw, s = o->s * cw + o->c * sw;
    o->c = c, o->s = s;
    return (float)s;
}

static float *struck(float note, float bright, int take, int frames) {
    float *x = calloc((size_t)frames * 2, sizeof(float));
    if (!x) return NULL;
    double hz = 440.0 * pow(2.0, (note - 69.0) / 12.0);
    for (int h = 1; h <= 10; h++) {
        double f = hz * h * (1.0 + 0.0004 * h * h);
        if (f > RATE * 0.45) break;
        double amp = pow(bright, h - 1) / h, decay = exp(-1.0 / ((1.2 + 3.0 / h + 0.3 * take) * RATE));
        for (int c = 0; c < 2; c++) {
            double w = 2 * PI * f * (c ? 1.0 + 0.0007 * (take ? 1 : -1) : 1.0) / RATE, cw = cos(w), sw = sin(w);
            osc o = {cos(0.3 * h * (c + 1) + take), sin(0.3 * h * (c + 1) + take)};
            double e = 0.25 * amp;
            for (int i = 0; i < frames; i++, e *= decay) x[2 * i + c] += (float)(e * osc_next(&o, cw, sw));
        }
    }
    for (int i = 0; i < 64; i++) x[2 * i] *= (float)i / 64.f, x[2 * i + 1] *= (float)i / 64.f;
    return x;
}

static float *choir(float note, int frames) {
    float *x = calloc((size_t)frames * 2, sizeof(float));
    if (!x) return NULL;
    double hz = 440.0 * pow(2.0, (note - 69.0) / 12.0);
    static const float formant[] = {1.0f, 0.6f, 0.9f, 0.5f, 0.35f, 0.5f, 0.25f, 0.15f, 0.2f, 0.1f, 0.08f, 0.05f};
    for (int h = 1; h <= 12; h++) {
        if (hz * h > RATE * 0.45) break;
        for (int c = 0; c < 2; c++)
            for (int voice = 0; voice < 3; voice++) {
                double det = 1.0 + (voice - 1) * 0.0035 + c * 0.0011;
                double w = 2 * PI * hz * h * det / RATE, cw = cos(w), sw = sin(w);
                osc o = {cos(h * 1.7 + voice * 2.1 + c), sin(h * 1.7 + voice * 2.1 + c)};
                float a = 0.06f * formant[h - 1], sw2 = 0.f;
                double lw = 2 * PI * (0.23 + 0.07 * voice + 0.05 * h) / RATE;
                for (int i = 0; i < frames; i++) {
                    if (!(i & 63)) sw2 = a * (0.75f + 0.25f * sinf((float)(lw * i)));
                    x[2 * i + c] += sw2 * osc_next(&o, cw, sw);
                }
            }
    }
    for (int i = 0; i < 2400; i++) x[2 * i] *= (float)i / 2400.f, x[2 * i + 1] *= (float)i / 2400.f;
    return x;
}

/* ---- the instruments ------------------------------------------------------------------------- */

typedef struct made {
    sm_sample **samples;
    int n;
    prismo_sampler_zone zones[64];
    int nzones;
    struct { const char *id; float v; } values[12];
    int nvalues;
} made;

static made keys, pad;
static atomic_int made_keys, made_pad; /* 0 not yet, 1 making, 2 made */

static int add(made *m, float *audio, int frames, const char *name) {
    if (!audio) return -1;
    pu_audio a = {audio, frames, 2, (float)RATE, 0};
    sm_sample **t = realloc(m->samples, sizeof *t * (size_t)(m->n + 1));
    if (!t) {
        free(audio);
        return -1;
    }
    m->samples = t;
    m->samples[m->n] = sm_sample_new(&a, name);
    return m->n++;
}

static void set(made *m, const char *id, float v) { m->values[m->nvalues].id = id, m->values[m->nvalues++].v = v; }

static void make_keys(made *m) {
    int len = (int)(2.5 * RATE);
    static const char *const notes[] = {"C2", "C3", "C4", "C5", "C6"};
    for (int r = 0; r < 5; r++) {
        float root = 36.f + 12.f * (float)r;
        for (int layer = 0; layer < 2; layer++)
            for (int take = 0; take < 2; take++) {
                char name[64];
                snprintf(name, sizeof name, "keys %s %s %d", notes[r], layer ? "hard" : "soft", take + 1);
                prismo_sampler_zone *z = &m->zones[m->nzones++];
                prismo_sampler_zone_init(z, add(m, struck(root, layer ? 0.75f : 0.4f, take, len), len, name));
                z->root = root;
                z->key_lo = r ? root - 6.f : 0.f, z->key_hi = r < 4 ? root + 7.f : 127.f;
                z->key_fade_lo = r ? 2.f : 0.f, z->key_fade_hi = r < 4 ? 2.f : 0.f;
                if (layer) z->vel_lo = 0.45f, z->vel_fade_lo = 0.2f;
                else z->vel_hi = 0.65f, z->vel_fade_hi = 0.2f;
                z->rr_group = 1 + r * 2 + layer;
                z->rr_slot = take + 1;
            }
    }
    int tl = (int)(RATE / 4);
    float *t = calloc((size_t)tl * 2, sizeof(float)), lp = 0;
    if (t)
        for (int i = 0; i < tl; i++) {
            lp += 0.05f * (noise() - lp);
            t[2 * i] = t[2 * i + 1] = 0.6f * lp * expf(-(float)i / (0.02f * (float)RATE));
        }
    prismo_sampler_zone *z = &m->zones[m->nzones++];
    prismo_sampler_zone_init(z, add(m, t, tl, "keys release"));
    z->trigger = PRISMO_SAMPLER_TRIGGER_RELEASE;
    z->key_track = 0.f, z->gain_db = -12.f, z->release_decay_db = 6.f;
    set(m, "amp_release", 0.4f);
    set(m, "vel_amp", 0.5f);
    set(m, "volume", -4.f);
}

static void make_pad(made *m) {
    int len = (int)(5.0 * RATE);
    static const char *const notes[] = {"C3", "C4", "C5"};
    for (int r = 0; r < 3; r++) {
        float root = 48.f + 12.f * (float)r;
        char name[64];
        snprintf(name, sizeof name, "choir %s", notes[r]);
        prismo_sampler_zone *z = &m->zones[m->nzones++];
        prismo_sampler_zone_init(z, add(m, choir(root, len), len, name));
        z->root = root;
        z->key_lo = r ? root - 6.f : 0.f, z->key_hi = r < 2 ? root + 5.f : 127.f;
        z->loop_mode = PRISMO_SAMPLER_LOOP_FORWARD;
        z->loop_start = (int)(1.2 * RATE), z->loop_end = (int)(4.6 * RATE), z->loop_fade = (int)(1.0 * RATE);
    }
    set(m, "amp_attack", 0.35f);
    set(m, "amp_release", 1.6f);
    set(m, "filter", 2.f);
    set(m, "cutoff", 1800.f);
    set(m, "resonance", 0.2f);
    set(m, "fenv_amount", 1.5f);
    set(m, "fenv_attack", 0.6f);
    set(m, "fenv_decay", 2.f);
    set(m, "fenv_sustain", 0.4f);
    set(m, "vel_amp", 0.3f);
}

static const char *const names[] = {"Keys", "Choir"};

int sm_factory_count(void) { return 2; }
const char *sm_factory_name(int i) { return i >= 0 && i < 2 ? names[i] : NULL; }

static made *get(int i) {
    made *m = i ? &pad : &keys;
    atomic_int *flag = i ? &made_pad : &made_keys;
    int expect = 0;
    if (atomic_compare_exchange_strong(flag, &expect, 1)) {
        if (i) make_pad(m);
        else make_keys(m);
        atomic_store(flag, 2);
    } else {
        while (atomic_load(flag) != 2) {
        }
    }
    return m;
}

bool sm_factory_build(int i, sm_inst *inst, float *values) {
    if (i < 0 || i >= 2) return false;
    made *m = get(i);
    if (m->n <= 0) return false;
    for (int k = 0; k < m->n; k++)
        if (!m->samples[k]) return false;
    inst->samples = calloc((size_t)m->n, sizeof *inst->samples);
    if (!inst->samples) return false;
    for (int k = 0; k < m->n; k++) {
        sm_sample_ref(m->samples[k]);
        inst->samples[k] = m->samples[k];
    }
    inst->nsamples = inst->builtin_samples = m->n;
    snprintf(inst->builtin, sizeof inst->builtin, "%s", names[i]);
    memcpy(inst->zones, m->zones, sizeof m->zones[0] * (size_t)m->nzones);
    inst->nzones = m->nzones;
    for (int k = 0; k < m->nvalues; k++) {
        int p = prismo_sampler_param_find(m->values[k].id);
        if (p >= 0) values[p] = m->values[k].v;
    }
    return true;
}

void sm_factory_free(void) {
    made *all[2] = {&keys, &pad};
    atomic_int *flags[2] = {&made_keys, &made_pad};
    for (int i = 0; i < 2; i++) {
        if (atomic_load(flags[i]) != 2) continue;
        for (int k = 0; k < all[i]->n; k++) sm_sample_unref(all[i]->samples[k]);
        free(all[i]->samples);
        memset(all[i], 0, sizeof *all[i]);
        atomic_store(flags[i], 0);
    }
}
