/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* forge.c -- the forge
 *
 * The smithy as a drum kit. STRIKE picks the sound, and KIT spreads them
 * across the keys:
 *
 *   ANVIL    a hammer on the anvil's face: a bright, ringing, out-of-tune
 *            clang (the keys tune it, a semitone a key from C4)
 *   HAMMER   a sledge on a stone block: a dull, heavy thump
 *   CHAIN    a chain dropped on the floor: a rattle of small strikes
 *   QUENCH   hot iron into the trough: a hiss and its crackle
 *   BELLOWS  a breath of the bellows, in and out
 *   KIT      C2 hammer, D2 anvil, E2 chain, F2 quench, G2 bellows, and from
 *            C3 up, anvils at the key's pitch
 *
 * An anvil, like a bell, is never perfect: each of its modes is a close
 * pair that beats as it rings, the same anvil the same way every time, and
 * where the hammer lands on the face changes the balance from blow to blow.
 *
 * METAL is the anvil's steel, soft iron (short and dull) to hard tool steel
 * (long and bright); WEIGHT is the hammer, a light peen to a sledge (lower,
 * more thump); DAMP is a hand on the work to stop it ringing.
 *
 * readouts: 0 how many sounds are going.
 */
#include "instrument.h"
#include "dsp.h"
#include "voice.h"

#include <stdlib.h>
#include <string.h>

#define FG_HITS 16
#define FG_MODES 6
#define FG_PENDING 24
enum { FG_ANVIL, FG_HAMMER, FG_CHAIN, FG_QUENCH, FG_BELLOWS, FG_KIT };
enum { FG_STRIKE, FG_METAL, FG_WEIGHT, FG_DAMP, FG_LEVEL, FG_COUNT };
static const pi_param_info forge_params[FG_COUNT] = {
    {"strike", "STRIKE", "ANVIL|HAMMER|CHAIN|QUENCH|BELLOWS|KIT", 0.f, 5.f, 5.f, PI_PARAM_STEPPED},
    {"metal", "METAL", "", 0.f, 1.f, 0.6f, 0},
    {"weight", "WEIGHT", "", 0.f, 1.f, 0.5f, 0},
    {"damp", "DAMP", "", 0.f, 1.f, 0.f, 0},
    {"level", "LEVEL", "", 0.f, 1.f, 0.8f, 0},
};
/* an anvil's modes are far from harmonic; a stone block's are few and low */
static const float FG_ANVIL_RATIO[FG_MODES] = {1.f, 2.71f, 4.18f, 5.93f, 7.47f, 9.96f};
static const float FG_ANVIL_GAIN[FG_MODES] = {1.f, 0.8f, 0.7f, 0.5f, 0.4f, 0.3f};
static const float FG_BLOCK_RATIO[FG_MODES] = {1.f, 1.71f, 2.39f, 3.1f, 0.f, 0.f};

typedef struct {
    int on, kind;
    float vel, env, fall, noise, noise_fall, breath_t, breath_len;
    float c[FG_MODES], s[FG_MODES], rc[FG_MODES], rs[FG_MODES], mag[FG_MODES], mfall[FG_MODES], gain[FG_MODES];
    float bc[FG_MODES], bs[FG_MODES], brc[FG_MODES], brs[FG_MODES], bdepth[FG_MODES]; /* an anvil's modes beat */
    pi_svf f;
    uint32_t born;
} fg_hit;
typedef struct {
    int frames, kind;
    float hz, vel;
} fg_pending;
typedef struct {
    float sr, p[FG_COUNT];
    fg_hit h[FG_HITS];
    fg_pending q[FG_PENDING];
    uint32_t clock, rng;
} forge_mod;

static void *forge_create(const pi_ctx *ctx) {
    forge_mod *m = (forge_mod *)calloc(1, sizeof(*m));
    if (!m) return NULL;
    m->sr = ctx->sample_rate;
    for (int i = 0; i < FG_COUNT; i++) m->p[i] = forge_params[i].def;
    m->rng = 0xF0563u;
    return m;
}
static void forge_destroy(void *self) { free(self); }
static void forge_reset(void *self) {
    forge_mod *m = (forge_mod *)self;
    memset(m->h, 0, sizeof(m->h));
    memset(m->q, 0, sizeof(m->q));
    m->rng = 0xF0563u;
}
static void forge_set_param(void *self, int i, float v) {
    if (i >= 0 && i < FG_COUNT) ((forge_mod *)self)->p[i] = v;
}

static void fg_strike(forge_mod *m, int kind, float hz, float vel) {
    int pick = 0;
    for (int i = 0; i < FG_HITS; i++) {
        if (!m->h[i].on) {
            pick = i;
            break;
        }
        if (m->h[i].born < m->h[pick].born) pick = i;
    }
    fg_hit *h = &m->h[pick];
    memset(h, 0, sizeof(*h));
    h->on = 1;
    h->kind = kind;
    vel = clampf(vel * (1.f + 0.08f * pi_noise(&m->rng)), 0.02f, 1.f); /* no two blows alike */
    hz *= 1.f + 0.01f * pi_noise(&m->rng);
    h->vel = vel;
    h->born = ++m->clock;
    const float metal = m->p[FG_METAL], weight = m->p[FG_WEIGHT], damp = m->p[FG_DAMP];
    float ring = 0.f, nlen = 0.01f;
    const float *ratio = FG_ANVIL_RATIO;
    switch (kind) {
    case FG_ANVIL:
        ring = (0.4f + 2.6f * metal) * (1.f - 0.85f * damp);
        nlen = 0.004f + 0.01f * weight;
        h->noise = 0.6f;
        break;
    case FG_HAMMER:
        ratio = FG_BLOCK_RATIO;
        hz *= 1.f - 0.4f * weight;
        ring = 0.12f + 0.12f * weight;
        nlen = 0.02f + 0.03f * weight;
        h->noise = 0.9f;
        break;
    case FG_CHAIN: /* a few small links ringing; the rest come as pending strikes */
        ring = 0.05f + 0.08f * metal;
        nlen = 0.003f;
        h->noise = 0.5f;
        break;
    case FG_QUENCH:
        h->noise = 0.7f;
        nlen = 0.9f + 0.6f * weight;
        break;
    case FG_BELLOWS:
        h->breath_len = (0.5f + 0.4f * weight) * m->sr;
        h->noise = 0.f;
        break;
    }
    h->noise_fall = expf(-6.9078f / (nlen * m->sr));
    for (int k = 0; k < FG_MODES && ring > 0.f; k++) {
        if (ratio[k] <= 0.f) break;
        float f = fminf(hz * ratio[k] * (kind == FG_ANVIL ? 1.f + 0.004f * (float)k * k * metal : 1.f), 0.45f * m->sr);
        float w = 2.f * (float)M_PI * f / m->sr;
        h->rc[k] = cosf(w);
        h->rs[k] = sinf(w);
        h->s[k] = 1.f;
        h->mag[k] = 1.f;
        float dk = ring / (1.f + (float)k * (1.2f - 0.9f * metal));
        h->mfall[k] = expf(-6.9078f / (dk * m->sr));
        h->gain[k] = (kind == FG_ANVIL ? FG_ANVIL_GAIN[k] : 1.f / (1.f + (float)k)) * (0.4f + 0.8f * vel);
        /* a heavy hammer drives the low modes; a light peen picks out the high ones */
        h->gain[k] *= (0.6f + 0.8f * weight) * (1.f - 0.7f * weight * (float)k / (FG_MODES - 1));
        h->bc[k] = 1.f;
        h->bs[k] = 0.f;
        h->brc[k] = 1.f;
        h->brs[k] = 0.f;
        h->bdepth[k] = 0.f;
        if (kind == FG_ANVIL) {
            /* where the hammer lands on the face moves the balance of the modes */
            h->gain[k] *= 1.f + 0.3f * pi_noise(&m->rng) * (k > 0);
            /* the same anvil beats the same way every time: each mode a close pair,
               heard as a pulse 1.5-6 times a second (a hash of its pitch) */
            uint32_t hsh = (uint32_t)(12.f * log2f(hz / 55.f) + 0.5f) * 2654435761u ^ (uint32_t)(k + 1) * 40503u;
            hsh ^= hsh >> 15;
            hsh *= 2246822519u;
            hsh ^= hsh >> 13;
            float beat = 1.5f + 4.5f * (float)(hsh & 0xFFFF) / 65535.f;
            float bw = 2.f * (float)M_PI * beat / m->sr;
            h->brc[k] = cosf(bw);
            h->brs[k] = sinf(bw);
            float ph = (float)M_PI * pi_noise(&m->rng);
            h->bc[k] = cosf(ph);
            h->bs[k] = sinf(ph);
            h->bdepth[k] = (k == 0 ? 0.15f : 0.45f) * (0.4f + 0.6f * metal);
        }
    }
}

static void fg_queue(forge_mod *m, int frames, int kind, float hz, float vel) {
    for (int i = 0; i < FG_PENDING; i++)
        if (m->q[i].vel <= 0.f) {
            m->q[i] = (fg_pending){frames < 1 ? 1 : frames, kind, hz, vel};
            return;
        }
}

static void forge_event(void *self, const pi_event *ev) {
    forge_mod *m = (forge_mod *)self;
    if (ev->type == PI_EV_ALL_OFF) {
        for (int i = 0; i < FG_HITS; i++)
            for (int k = 0; k < FG_MODES; k++) m->h[i].mag[k] *= 0.1f;
        memset(m->q, 0, sizeof(m->q));
        return;
    }
    if (ev->type != PI_EV_NOTE_ON) return;
    int kind = (int)(m->p[FG_STRIKE] + 0.5f);
    float hz = 880.f * powf(2.f, (float)(ev->note - 60) / 12.f);
    if (kind == FG_KIT) {
        int n = ev->note;
        if (n >= 48) {
            kind = FG_ANVIL;
            hz = pi_note_hz((float)n) * 2.f;
        } else if (n <= 37) {
            kind = FG_HAMMER, hz = 140.f;
        } else if (n <= 39) {
            kind = FG_ANVIL, hz = 880.f;
        } else if (n == 40) {
            kind = FG_CHAIN, hz = 2600.f;
        } else if (n <= 42) {
            kind = FG_QUENCH, hz = 1000.f;
        } else {
            kind = FG_BELLOWS, hz = 400.f;
        }
    } else if (kind == FG_HAMMER) {
        hz = 140.f * powf(2.f, (float)(ev->note - 60) / 12.f);
    } else if (kind == FG_CHAIN) {
        hz = 2600.f * powf(2.f, (float)(ev->note - 60) / 24.f);
    }
    fg_strike(m, kind, hz, ev->value);
    if (kind == FG_CHAIN) { /* the links landing one after another, quieter and closer together */
        int t = 0;
        for (int k = 0; k < 10; k++) {
            t += (int)((0.012f + 0.03f * (0.5f + 0.5f * pi_noise(&m->rng))) * m->sr * (1.f - 0.06f * (float)k));
            float jitter = 1.f + 0.25f * pi_noise(&m->rng);
            fg_queue(m, t, FG_CHAIN, hz * jitter, ev->value * (0.85f - 0.07f * (float)k));
        }
    }
}

static void forge_render(forge_mod *m, float *io, int frames) {
    const float amp = m->p[FG_LEVEL] * 0.5f;
    for (int vi = 0; vi < FG_HITS; vi++) {
        fg_hit *h = &m->h[vi];
        if (!h->on) continue;
        float g, k;
        switch (h->kind) {
        case FG_QUENCH: g = pi_svf_g(3500.f, m->sr), k = pi_svf_k(0.2f); break;
        case FG_BELLOWS: g = pi_svf_g(500.f, m->sr), k = pi_svf_k(0.5f); break;
        case FG_HAMMER: g = pi_svf_g(900.f, m->sr), k = pi_svf_k(0.1f); break;
        default: g = pi_svf_g(6000.f, m->sr), k = pi_svf_k(0.1f); break;
        }
        for (int i = 0; i < frames; i++) {
            float body = 0.f;
            for (int q = 0; q < FG_MODES; q++) {
                if (h->mag[q] <= 0.f) continue;
                float c = h->c[q] * h->rc[q] - h->s[q] * h->rs[q], s = h->c[q] * h->rs[q] + h->s[q] * h->rc[q];
                float norm = 1.f / sqrtf(c * c + s * s + 1e-20f);
                h->c[q] = c * norm;
                h->s[q] = s * norm;
                h->mag[q] = h->mag[q] > 1e-5f ? h->mag[q] * h->mfall[q] : 0.f;
                float pulse = 1.f;
                if (h->bdepth[q] > 0.f) { /* the beating: a slow phasor, kept round with the mode's */
                    float bc = h->bc[q] * h->brc[q] - h->bs[q] * h->brs[q];
                    float bs = h->bc[q] * h->brs[q] + h->bs[q] * h->brc[q];
                    float bn = 1.f / sqrtf(bc * bc + bs * bs + 1e-20f);
                    h->bc[q] = bc * bn;
                    h->bs[q] = bs * bn;
                    pulse = 1.f + h->bdepth[q] * h->bc[q];
                }
                body += h->s[q] * h->mag[q] * h->gain[q] * pulse;
            }
            float n = pi_noise(&m->rng), noise = 0.f;
            if (h->kind == FG_BELLOWS) { /* breath in, a pause, breath out */
                float t = h->breath_t / fmaxf(h->breath_len, 1.f);
                float shape = t < 1.f ? sinf((float)M_PI * t) : 0.f;
                noise = pi_svf_run(&h->f, n, g, k, NULL, NULL) * shape * 0.9f;
                h->breath_t += 1.f;
            } else if (h->noise > 1e-5f) {
                float x = n;
                if (h->kind == FG_QUENCH && (0.5f + 0.5f * pi_noise(&m->rng)) < 0.0015f)
                    x += 6.f * pi_noise(&m->rng); /* a crackle of steam */
                float band;
                pi_svf_run(&h->f, x, g, k, &band, NULL);
                noise = band * h->noise;
                h->noise *= h->noise_fall;
            } else {
                h->noise = 0.f;
            }
            float y = pi_soft((body * 0.5f + noise) * h->vel * amp * 1.6f);
            io[2 * i] += y;
            io[2 * i + 1] += y;
        }
        float left = h->noise;
        for (int q = 0; q < FG_MODES; q++) left += h->mag[q];
        if (h->kind == FG_BELLOWS) left = h->breath_t < h->breath_len ? 1.f : 0.f;
        if (left < 1e-4f) h->on = 0;
    }
}

static void forge_process(void *self, float *io, int frames) {
    forge_mod *m = (forge_mod *)self;
    for (int done = 0; done < frames; done += 32) {
        int n = frames - done < 32 ? frames - done : 32;
        for (int i = 0; i < FG_PENDING; i++) {
            fg_pending *q = &m->q[i];
            if (q->vel <= 0.f) continue;
            q->frames -= n;
            if (q->frames <= 0) {
                fg_strike(m, q->kind, q->hz, q->vel);
                q->vel = 0.f;
            }
        }
        forge_render(m, io + 2 * done, n);
    }
}
static float forge_readout(void *self, int what) {
    forge_mod *m = (forge_mod *)self;
    int n = 0;
    for (int i = 0; i < FG_HITS; i++) n += m->h[i].on;
    return what == 0 ? (float)n : 0.f;
}
const pi_desc pi_forge = {"forge", "Forge", FG_COUNT, forge_params, forge_create, forge_destroy, forge_reset,
                          forge_set_param, forge_process, forge_event, forge_readout, NULL, 0};
