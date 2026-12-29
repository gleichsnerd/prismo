/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fm.c -- a polyphonic four-operator FM synth
 *
 * Each voice has four sine operators. Some are carriers (heard), the rest
 * modulators (they bend the phase of the operators below them). TOPOLOGY
 * picks how they are wired:
 *
 *   STACK   4 -> 3 -> 2 -> 1          one carrier, the deepest sound
 *   TWIN    4 -> 3,  2 -> 1           two pairs, the second an octave up
 *   FAN     4 + 3 + 2 -> 1            three modulators into one carrier
 *   BRANCH  4 -> 3 -> (2 and 1)       one chain into two carriers
 *   ORGAN   1 + 2 + 3 + 4             no modulation: AMOUNT brings in partials
 *   LOOP    2 -> 1,  4 -> 3           two pairs, each modulator feeding back
 *
 *   AMOUNT     how hard the modulators push: from a pure sine to bright and
 *              buzzy. Velocity adds to it.
 *   FREQUENCY  the modulators' frequency as a ratio to the note. Whole and
 *              half numbers give harmonic tones and are easy to land on (the
 *              knob snaps within 3% of them); in between gives bells and
 *              clangs.
 *   DETUNE     spreads the operators apart, in cents: shimmer and beating.
 *   FEEDBACK   the top operator modulating itself: grit, then noise.
 *   FADE       how long the modulation takes to die away after a note
 *              starts, so a note can begin bright and mellow as it rings.
 *
 * Plus LEVEL and the shared envelope (voice.h).
 */
#include "instrument.h"
#include "voice.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#define FM_VOICES 8
#define FM_OPS 4
#define FM_TABLE 2048

enum { FP_AMOUNT, FP_FREQ, FP_TOPOLOGY, FP_DETUNE, FP_FEEDBACK, FP_FADE, FP_LEVEL,
       FP_ATTACK, FP_DECAY, FP_SUSTAIN, FP_RELEASE, FP_GLIDE, FP_COUNT };

/* A stepped parameter can name its steps in its unit, separated by "|". */
static const pi_param_info fm_params[FP_COUNT] = {
    {"amount", "AMOUNT", "", 0.f, 1.f, 0.35f, 0},
    {"frequency", "FREQUENCY", "x", 0.25f, 12.f, 2.f, PI_PARAM_LOG},
    {"topology", "TOPOLOGY", "STACK|TWIN|FAN|BRANCH|ORGAN|LOOP", 0.f, 5.f, 0.f, PI_PARAM_STEPPED},
    {"detune", "DETUNE", "ct", 0.f, 50.f, 4.f, 0},
    {"feedback", "FEEDBACK", "", 0.f, 1.f, 0.15f, 0},
    {"fade", "FADE", "ms", 20.f, 20000.f, 1500.f, PI_PARAM_LOG},
    {"level", "LEVEL", "", 0.f, 1.f, 0.7f, 0},
    PI_ENV_PARAMS(2.f, 800.f, 0.7f, 400.f),
    PI_GLIDE_PARAM,
};

/* Per topology, for operators 1..4 (index 0..3):
 *   mods   which operators modulate this one (bit j = operator j+1)
 *   carry  how loud each operator is in the output (0 = a modulator)
 *   ratio  a carrier's ratio to the note, or a modulator's multiple of FREQUENCY
 *   fb     which operators feed back on themselves */
typedef struct {
    unsigned char mods[FM_OPS];
    float carry[FM_OPS];
    float ratio[FM_OPS];
    unsigned char fb;
} fm_topology;

static const fm_topology topologies[6] = {
    /* STACK  */ {{1 << 1, 1 << 2, 1 << 3, 0}, {1, 0, 0, 0}, {1, 1, 1, 1}, 1 << 3},
    /* TWIN   */ {{1 << 1, 0, 1 << 3, 0}, {1, 0, 0.7f, 0}, {1, 1, 2, 2}, 1 << 3},
    /* FAN    */ {{(1 << 1) | (1 << 2) | (1 << 3), 0, 0, 0}, {1, 0, 0, 0}, {1, 1, 2, 0.5f}, 1 << 3},
    /* BRANCH */ {{1 << 2, 1 << 2, 1 << 3, 0}, {1, 0.8f, 0, 0}, {1, 1, 1, 1}, 1 << 3},
    /* ORGAN  */ {{0, 0, 0, 0}, {1, 1, 1, 1}, {1, 1, 2, 3}, 0},
    /* LOOP   */ {{1 << 1, 0, 1 << 3, 0}, {1, 0, 0.8f, 0}, {1, 1, 1, 1}, (1 << 1) | (1 << 3)},
};

/* Each operator's share of DETUNE: a spread that never lines two up. */
static const float detune_spread[FM_OPS] = {0.f, 1.f, -1.f, 0.5f};

typedef struct {
    float phase[FM_OPS]; /* cycles, 0..1 */
    float prev[FM_OPS][2]; /* last two outputs, for feedback */
    float fade;           /* modulation level, falls from 1 after the note starts */
} fm_voice;

typedef struct {
    float sr, p[FP_COUNT];
    float ratio; /* FREQUENCY after snapping */
    pi_voice v[FM_VOICES];
    fm_voice ops[FM_VOICES];
    uint32_t clock;
    float bend;
    pi_expr x; /* tuning, per-note bend */
    pi_glide glide[FM_VOICES];
    float last_note; /* for GLIDE; -1 before the first */
    float table[FM_TABLE + 1];
} fm_mod;

static inline float fm_sin(const fm_mod *m, float cycles) {
    cycles -= floorf(cycles);
    float x = cycles * FM_TABLE;
    int i = x < FM_TABLE ? (int)x : FM_TABLE - 1; /* a hair below a whole cycle rounds up to one */
    float f = x - (float)i;
    return m->table[i] + (m->table[i + 1] - m->table[i]) * f;
}

/* Whole and half ratios are what most patches want: snap to them within 3%. */
static float snap_ratio(float r) {
    float near = floorf(r * 2.f + 0.5f) * 0.5f;
    return near > 0.f && fabsf(r - near) < 0.03f * near ? near : r;
}

static void *fm_create(const pi_ctx *ctx) {
    fm_mod *m = (fm_mod *)calloc(1, sizeof(*m));
    if (!m) return NULL;
    m->sr = ctx->sample_rate;
    m->last_note = -1.f;
    for (int i = 0; i <= FM_TABLE; i++) m->table[i] = sinf(2.f * 3.14159265f * (float)i / FM_TABLE);
    for (int i = 0; i < FP_COUNT; i++) m->p[i] = fm_params[i].def;
    m->ratio = snap_ratio(m->p[FP_FREQ]);
    return m;
}

static void fm_destroy(void *self) { free(self); }

static void fm_reset(void *self) {
    fm_mod *m = (fm_mod *)self;
    memset(m->v, 0, sizeof(m->v));
    memset(m->ops, 0, sizeof(m->ops));
    m->bend = 0.f;
}

static void fm_set_param(void *self, int i, float v) {
    fm_mod *m = (fm_mod *)self;
    if (i < 0 || i >= FP_COUNT) return;
    m->p[i] = v;
    if (i == FP_FREQ) m->ratio = snap_ratio(v);
}

static void fm_event(void *self, const pi_event *ev) {
    fm_mod *m = (fm_mod *)self;
    int fresh = 0, i;
    if (pi_expr_event(&m->x, m->v, FM_VOICES, ev)) return;
    switch (ev->type) {
    case PI_EV_NOTE_ON:
        i = pi_voice_on(m->v, pi_voices_allowed(m->x.limit, FM_VOICES), &m->clock, ev->note, ev->value, &fresh);
        pi_expr_start(&m->x, i);
        if (fresh) memset(&m->ops[i], 0, sizeof(m->ops[i])); /* start in phase: a clean attack */
        m->ops[i].fade = 1.f;
        pi_glide_start(&m->glide[i], m->last_note, ev->note, m->p[FP_GLIDE]);
        m->last_note = (float)ev->note;
        break;
    case PI_EV_NOTE_OFF: pi_voice_off(m->v, FM_VOICES, ev->note); break;
    case PI_EV_ALL_OFF: pi_voice_all_off(m->v, FM_VOICES); break;
    case PI_EV_BEND: m->bend = ev->value; break;
    default: break;
    }
}

static void fm_process(void *self, float *io, int frames) {
    fm_mod *m = (fm_mod *)self;
    int topo = (int)(m->p[FP_TOPOLOGY] + 0.5f);
    if (topo < 0) topo = 0;
    if (topo > 5) topo = 5;
    const fm_topology *t = &topologies[topo];
    const int organ = topo == 4;
    const float amount = m->p[FP_AMOUNT];
    const float fb = m->p[FP_FEEDBACK] * m->p[FP_FEEDBACK] * 0.35f; /* cycles */
    const float fade_mul = expf(-6.9078f / pi_frames(m->p[FP_FADE], m->sr));
    const float level = m->p[FP_LEVEL] * 0.25f;
    pi_adsr env;
    pi_adsr_set(&env, m->p[FP_ATTACK], m->p[FP_DECAY], m->p[FP_SUSTAIN], m->p[FP_RELEASE], m->sr);

    float carry[FM_OPS], carry_sum = 0.f;
    for (int k = 0; k < FM_OPS; k++) {
        carry[k] = organ && k > 0 ? t->carry[k] * amount / (float)(k + 1) : t->carry[k];
        carry_sum += carry[k];
    }
    const float out_scale = level / (carry_sum > 0.f ? carry_sum : 1.f);

    for (int vi = 0; vi < FM_VOICES; vi++) {
        pi_voice *v = &m->v[vi];
        if (pi_voice_idle(v)) continue;
        fm_voice *o = &m->ops[vi];
        const float hz = pi_note_hz(pi_glide_step(&m->glide[vi], v->note, m->p[FP_GLIDE], frames, m->sr) + m->bend +
                                      pi_expr_pitch(&m->x, m->v, vi));
        float inc[FM_OPS];
        for (int k = 0; k < FM_OPS; k++) {
            float r = t->carry[k] > 0.f ? t->ratio[k] : m->ratio * t->ratio[k];
            if (organ) r = k == 0 ? 1.f : m->ratio * t->ratio[k];
            r *= powf(2.f, m->p[FP_DETUNE] * detune_spread[k] / 1200.f);
            inc[k] = hz * r / m->sr;
            if (inc[k] > 0.49f) inc[k] = 0.49f;
        }
        /* how far modulation reaches, in cycles: up to ~1.6 (about 10
         * radians), harder with velocity, gentler on high notes where it
         * would only alias. Linear in AMOUNT: each quarter turn roughly doubles
         * the brightness of a STACK */
        float reach = amount * 0.5f * (0.55f + 0.45f * v->vel);
        float keyscale = 1500.f / hz;
        if (keyscale < 1.f) reach *= sqrtf(keyscale);
        if (organ) reach = 0.f;
        const float amp = v->vel * out_scale;

        for (int i = 0; i < frames; i++) {
            const float g = pi_voice_adsr(v, &env) * amp;
            const float depth = reach * o->fade;
            o->fade *= fade_mul;
            float out[FM_OPS], sum = 0.f;
            for (int k = FM_OPS - 1; k >= 0; k--) { /* top down: modulators before what they modulate */
                float in = 0.f;
                for (int j = k + 1; j < FM_OPS; j++)
                    if (t->mods[k] & (1u << j)) in += out[j];
                in *= depth;
                if (t->fb & (1u << k)) in += fb * 0.5f * (o->prev[k][0] + o->prev[k][1]);
                out[k] = fm_sin(m, o->phase[k] + in);
                o->prev[k][1] = o->prev[k][0];
                o->prev[k][0] = out[k];
                o->phase[k] += inc[k];
                if (o->phase[k] >= 1.f) o->phase[k] -= 1.f;
                sum += out[k] * carry[k];
            }
            const float s = sum * g;
            io[2 * i] += s;
            io[2 * i + 1] += s;
        }
    }
}

static float fm_readout(void *self, int what) {
    fm_mod *m = (fm_mod *)self;
    if (what == 1) {
        int n = 0;
        for (int i = 0; i < FM_VOICES; i++) n += !pi_voice_idle(&m->v[i]);
        return (float)n;
    }
    return 0.f;
}

const pi_desc pi_fm = {"fm", "FM", FP_COUNT, fm_params, fm_create, fm_destroy, fm_reset,
                       fm_set_param, fm_process, fm_event, fm_readout, NULL, 0};
