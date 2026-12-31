/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* pipes.c -- the war pipes
 *
 * A bag keeps three drones and a chanter sounding without a breath between
 * notes. Each is a reed on a bore, as a waveguide. The drones are
 * cylindrical single reeds, so they sound odd harmonics, hollow and
 * buzzing: the bass on DRONE NOTE and two tenors an octave up, a hair apart
 * so they beat slowly. The chanter is a conical double reed, loud and
 * bright, with every harmonic.
 *
 * Because the bag never stops, a piper can't separate two notes of the
 * same pitch by stopping: they cut each new note with a gracenote, a flick
 * of the top finger. GRACE is how long that flick is (0: none): on each new
 * note the chanter jumps to high G for that long first. The chanter's
 * scale is built from DRONE NOTE: its low A two octaves above the bass
 * drone, high G ten semitones over that and an octave up.
 *
 * BAG is how steady the piper's arm is: the pressure (and with it the
 * pitch) wavers, and at the start the drones groan up into tune. Striking
 * in from an empty bag, the chanter's first note squeals an octave high
 * for a moment before the pressure settles: longer for a looser arm.
 * CHANTER is the reed's brightness.
 *
 * readouts: 0 bag pressure (0..1), 1 the chanter's level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"
#include "wave.h"

enum { pipes_CHANTER, pipes_DRONES, pipes_DNOTE, pipes_GRACE, pipes_BAG, pipes_LEVEL, pipes_A, pipes_D, pipes_S,
       pipes_R, pipes_GLIDE, pipes_MODE, pipes_COUNT };
static const pi_param_info pipes_params[pipes_COUNT] = {
    {"chanter", "CHANTER", "", 0.f, 1.f, 0.6f, 0},
    {"drones", "DRONES", "", 0.f, 1.f, 0.55f, 0},
    {"drone_note", "DRONE NOTE", "note", 33.f, 52.f, 45.f, PI_PARAM_STEPPED},
    {"grace", "GRACE", "ms", 0.f, 80.f, 32.f, 0},
    {"bag", "BAG", "", 0.f, 1.f, 0.25f, 0},
    {"level", "LEVEL", "", 0.f, 1.f, 0.6f, 0},
    PI_ENV_PARAMS(15.f, 100.f, 1.f, 120.f),
    PI_GLIDE_PARAM,
    {"play_mode", "PLAY MODE", "POLY|MONO|LEGATO", 0.f, 2.f, 2.f, PI_PARAM_STEPPED},
};
typedef struct {
    pi_wline up, down;
    float zero;
    pi_dcblock dc;
    pi_onepole tone;
} pp_reed;
typedef struct {
    const pi_ctx *ctx;
    float sr, p[pipes_COUNT];
    pi_poly poly;
    pp_reed chanter[PI_POLY_VOICES];
    pp_reed drone[3];
    pi_drift drift[PI_POLY_VOICES];
    float grace_left[PI_POLY_VOICES];
    float bag, bag_wobble, bag_target, groan, strike;
    int wobble_count;
    uint32_t rng;
    float show[2];
} pipes;
static void pipes_init(pipes *m) {
    memset(m->chanter, 0, sizeof(m->chanter));
    memset(m->drone, 0, sizeof(m->drone));
    memset(m->drift, 0, sizeof(m->drift));
    memset(m->grace_left, 0, sizeof(m->grace_left));
    m->bag = m->bag_wobble = m->bag_target = 0.f;
    m->groan = 1.f;
    m->strike = 0.f;
    m->wobble_count = 0;
    m->rng = 0xBA6u;
    m->show[0] = m->show[1] = 0.f;
}
static void pipes_start(pipes *m, int i, int fresh) {
    if (fresh) memset(&m->chanter[i], 0, sizeof(m->chanter[i]));
    pi_drift_start(&m->drift[i], 0xB16u * (uint32_t)(i + 3));
    /* a gracenote between notes; the very first note of a tune gets one too */
    m->grace_left[i] = m->p[pipes_GRACE] * 0.001f * m->sr;
    if (m->bag < 0.05f) { /* the bag was empty: the drones groan up again, the chanter squeals */
        m->groan = 1.f;
        m->strike = 1.f;
    }
}
/* The two bores below follow the Synthesis ToolKit's: its licence is in STK-LICENSE.txt. */

/* a conical double reed (STK Saxofony), one sample */
static inline float pp_cone(pp_reed *r, float len, float press, float slope, float c) {
    const float pos = 0.2f;
    float b0 = pi_wline_out(&r->up, len * (1.f - pos));
    float lp = c * b0 + (1.f - c) * r->zero;
    r->zero = b0;
    float temp = -0.95f * lp;
    float out = temp - pi_wline_out(&r->down, len * pos);
    float diff = press - out;
    pi_wline_in(&r->down, temp);
    pi_wline_in(&r->up, press - diff * pi_reed(diff, 0.7f, slope) - temp);
    return out;
}
/* a cylinder closed by a single reed (STK Clarinet), one sample */
static inline float pp_cylinder(pp_reed *r, float len, float press, float slope) {
    float back = pi_wline_out(&r->up, len);
    float lp = 0.5f * (back + r->zero);
    r->zero = back;
    float diff = -0.95f * lp - press;
    pi_wline_in(&r->up, press + diff * pi_reed(diff, 0.7f, slope));
    return back;
}
static void pipes_process(void *self, float *io, int frames) {
    pipes *m = (pipes *)self;
    PI_POLY_ENV(pipes, m, env);
    const float amp = PI_POLY_LEVEL(pipes, m) * 0.6f;
    const float bright = m->p[pipes_CHANTER], drones = m->p[pipes_DRONES], steady = 1.f - m->p[pipes_BAG];
    const float dnote = floorf(m->p[pipes_DNOTE] + 0.5f);
    const float high_g = dnote + 34.f;
    const float bag_k = 1.f - expf(-1.f / (0.08f * m->sr));
    const float groan_k = expf(-1.f / (0.35f * m->sr));
    const float tone_k = 1.f - expf(-2.f * (float)M_PI * (2500.f + 5500.f * bright) / m->sr);
    const float slope = 0.3f, c = 0.42f + 0.16f * bright;
    const float strike_k = expf(-1.f / ((0.06f + 0.2f * m->p[pipes_BAG]) * m->sr));
    float loud = 0.f;
    int any = 0;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) any |= !pi_voice_idle(&m->poly.v[vi]);
    /* the arm on the bag: new targets now and then, the pressure following */
    m->wobble_count -= frames;
    if (m->wobble_count <= 0) {
        m->bag_target = pi_noise(&m->rng) * (1.f - steady);
        m->wobble_count = (int)(m->sr * (0.15f + 0.25f * (0.5f + 0.5f * pi_noise(&m->rng))));
    }
    float notes[PI_POLY_VOICES];
    for (int vi = 0; vi < PI_POLY_VOICES; vi++)
        notes[vi] = pi_voice_idle(&m->poly.v[vi]) ? 0.f : pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(pipes, m), frames);
    float dlen[3] = {0.f, 0.f, 0.f};
    for (int i = 0; i < frames; i++) {
        float out = 0.f;
        for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
            pi_voice *v = &m->poly.v[vi];
            if (pi_voice_idle(v)) continue;
            float e = pi_voice_adsr(v, &env);
            float note = notes[vi];
            float squeal = 0.f;
            if (m->grace_left[vi] > 0.f) {
                note = high_g;
                m->grace_left[vi] -= 1.f;
            } else if (m->strike > 0.f) { /* striking in: overblown until the bag settles */
                squeal = m->strike;
                if (squeal > 0.35f) note += 12.f;
            }
            float bend = pi_drift_step(&m->drift[vi], m->sr, 0.15f + 0.4f * m->p[pipes_BAG], 0.f, 5.f);
            float hz = pi_note_hz(note + bend + m->bag_wobble * 0.1f);
            float press = (0.62f + 0.18f * v->vel) * e * (0.9f + 0.1f * m->bag) * (1.f + 0.3f * squeal);
            press += press * 0.02f * pi_noise(&m->rng); /* the air through the reed */
            float x = pp_cone(&m->chanter[vi], m->sr / hz - 0.5f, press, slope, c);
            x = pi_dcblock_run(&m->chanter[vi].dc, x);
            x = pi_onepole_run(&m->chanter[vi].tone, x, tone_k);
            out += x;
            if (fabsf(x) > loud) loud = fabsf(x);
        }
        if (m->strike > 0.f) { /* the squeal passes once the grace is played */
            int graced = 0;
            for (int vi = 0; vi < PI_POLY_VOICES; vi++) graced |= m->grace_left[vi] > 0.f;
            if (!graced) m->strike = m->strike > 1e-3f ? m->strike * strike_k : 0.f;
        }
        /* the bag fills while anything is played, and the drones go with it */
        float target = any ? 1.f + 0.04f * m->bag_target : 0.f;
        m->bag += (target - m->bag) * bag_k;
        m->bag_wobble += (m->bag_target - m->bag_wobble) * bag_k * 0.5f;
        if (m->bag > 1e-4f && drones > 0.f) {
            float groan = m->groan;
            m->groan = groan > 1e-5f ? groan * groan_k : 0.f;
            if ((i & 15) == 0 || dlen[0] == 0.f) {
                static const float dmul[3] = {0.f, 12.f, 12.f};
                static const float dcents[3] = {0.f, 0.f, 3.f}; /* the tenors a hair apart: a slow beat */
                for (int k = 0; k < 3; k++) {
                    float hz = pi_note_hz(dnote + dmul[k] - 1.5f * groan + dcents[k] * 0.01f + m->bag_wobble * 0.05f);
                    dlen[k] = 0.5f * m->sr / hz - 0.6f;
                }
            }
            float press = 0.68f * m->bag;
            press += press * 0.03f * pi_noise(&m->rng);
            float d = 0.f;
            for (int k = 0; k < 3; k++) {
                float x = pp_cylinder(&m->drone[k], dlen[k], press, -0.33f);
                d += pi_dcblock_run(&m->drone[k].dc, x) * (k == 0 ? 0.75f : 0.5f);
            }
            out += d * drones * 0.55f;
        }
        float y = pi_soft(out * amp * 1.4f);
        io[2 * i] += y;
        io[2 * i + 1] += y;
    }
    m->show[0] = fminf(1.f, m->bag);
    m->show[1] = fminf(1.f, loud);
}
static float pipes_readout(void *self, int what) {
    pipes *m = (pipes *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(pipes, "pipes", "War pipes")
