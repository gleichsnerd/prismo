/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* brass.c -- the bugle and its valved cousins
 *
 * Lips buzzing into a cup, a long tube, a flared bell, as a waveguide: the
 * lips are a resonance the pressure across them drives open and shut, and
 * the tube sends that pressure back to them. Which of the tube's natural
 * notes sounds depends on how tight the lips are.
 *
 * A bugle has no valves, so its tube never changes length: it can only
 * play its natural harmonics. With PITCHES set to BUGLE, the tube is KEY's
 * pedal note long, and each key tightens the lips towards the nearest
 * harmonic (partials 2 to 12), which the tube then locks to. They're tuned
 * the way nature tunes them, so the fifth partial is a little flat and the
 * seventh well flat. That is the sound of every reveille, last post and
 * charge. VALVES gives every key a tube of its own (a cornet, a field
 * trumpet, a horn).
 *
 * LIPS is how tight the embouchure is: brighter and edgier. As with any
 * brass, playing louder makes the tone much brighter, more than in
 * proportion. BLAT is the attack: a burst of pressure and the lips scooping
 * up into the note. MUTE pushes a straight mute into the bell: thin, nasal
 * and distant.
 *
 * How: the lips open and shut once a cycle, and the opening is a rounded
 * pulse that narrows as they're driven harder, which is where brass gets
 * brighter with loudness. The buzz goes into the tube, a feedback delay as
 * long as the tube, which rings at its own harmonics and takes a few cycles
 * to build up, giving the bloom at the start of each note. Then out through
 * the bell, which radiates the highs better than the lows. The player's
 * breath noise, drift and vibrato come from wave.h.
 *
 * readouts: 0 the loudest voice's breath pressure (0..1), 1 its level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"
#include "wave.h"

enum { brass_PITCHES, brass_KEY, brass_LIPS, brass_BLAT, brass_MUTE, brass_LEVEL, brass_A, brass_D, brass_S, brass_R,
       brass_GLIDE, brass_MODE, brass_COUNT };
static const pi_param_info brass_params[brass_COUNT] = {
    {"pitches", "PITCHES", "BUGLE|VALVES", 0.f, 1.f, 0.f, PI_PARAM_STEPPED},
    {"key", "KEY", "note", 24.f, 48.f, 34.f, PI_PARAM_STEPPED},
    {"lips", "LIPS", "", 0.f, 1.f, 0.5f, 0},
    {"blat", "BLAT", "", 0.f, 1.f, 0.4f, 0},
    {"mute", "MUTE", "", 0.f, 1.f, 0.f, 0},
    {"level", "LEVEL", "", 0.f, 1.f, 0.7f, 0},
    PI_ENV_PARAMS(25.f, 300.f, 0.8f, 120.f),
    PI_GLIDE_PARAM,
    {"play_mode", "PLAY MODE", "POLY|MONO|LEGATO", 0.f, 2.f, 1.f, PI_PARAM_STEPPED},
};
typedef struct {
    pi_wline bore;
    pi_onepole loss, breath_lp;
    pi_dcblock dc;
    pi_drift drift;
    pi_svf mute, bell;
    float ph, scoop, hp, rad;
} br_voice;
typedef struct {
    const pi_ctx *ctx;
    float sr, p[brass_COUNT];
    pi_poly poly;
    br_voice v[PI_POLY_VOICES];
    uint32_t rng;
    float show[2];
} brass;
static void brass_init(brass *m) {
    memset(m->v, 0, sizeof(m->v));
    m->rng = 0xB0661Eu;
    m->show[0] = m->show[1] = 0.f;
}
static void brass_start(brass *m, int i, int fresh) {
    if (fresh) {
        uint32_t keep = m->v[i].drift.rng;
        memset(&m->v[i], 0, sizeof(m->v[i]));
        m->v[i].drift.rng = keep;
    }
    m->v[i].scoop = 1.f; /* each note is tongued: the lips catch again */
    if (fresh) m->v[i].ph = 0.25f;
    pi_drift_start(&m->v[i].drift, 0xB4A55u * (uint32_t)(i + 1));
}
/* the natural harmonic nearest to `note`, as a fractional note: partials 2..12 of `key` */
static float brass_partial(float note, float key) {
    float want = pi_note_hz(note), f0 = pi_note_hz(key);
    int best = 2;
    float err = 1e9f;
    for (int n = 2; n <= 12; n++) {
        float d = fabsf(logf(f0 * (float)n / want));
        if (d < err) {
            err = d;
            best = n;
        }
    }
    return key + 12.f * log2f((float)best);
}
/* the lips' opening over a cycle: a rounded pulse, narrower (brighter) as `sharp` grows */
static inline float br_lips(float ph, float sharp) {
    float c = 0.5f - 0.5f * cosf(2.f * (float)M_PI * ph); /* 0..1, open in the middle */
    float x = c;
    for (float p = 1.f; p < sharp; p *= 2.f) x *= x;   /* powers of two: cheap, and smooth */
    return x;
}
static void brass_process(void *self, float *io, int frames) {
    brass *m = (brass *)self;
    PI_POLY_ENV(brass, m, env);
    const int bugle = m->p[brass_PITCHES] < 0.5f;
    const float key = floorf(m->p[brass_KEY] + 0.5f), lips = m->p[brass_LIPS], blat = m->p[brass_BLAT];
    const float mute = m->p[brass_MUTE];
    const float amp = PI_POLY_LEVEL(brass, m) * 0.55f * (1.f - 0.45f * mute);
    const float scoop_k = expf(-1.f / (0.04f * m->sr));
    const float mute_g = pi_svf_g(1700.f, m->sr), mute_k = pi_svf_k(0.8f);
    const float bell_g = pi_svf_g(1200.f + 600.f * lips, m->sr), bell_k = pi_svf_k(0.35f);
    const float hp_k = 1.f - expf(-2.f * (float)M_PI * 120.f / m->sr);
    const float rad_k = 1.f - expf(-2.f * (float)M_PI * 350.f / m->sr);
    const float loss_k = 1.f - expf(-2.f * (float)M_PI * 3200.f / m->sr);
    const float noise_k = 1.f - expf(-2.f * (float)M_PI * 2500.f / m->sr);
    float loud = 0.f, glare = 0.f;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
        pi_voice *v = &m->poly.v[vi];
        if (pi_voice_idle(v)) continue;
        br_voice *s = &m->v[vi];
        float note = pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(brass, m), frames);
        float sounding = bugle ? brass_partial(note, key) + m->poly.bend : note;
        /* the tube: a bugle's is always its key's length; with valves, the note's */
        float tube = m->sr / pi_note_hz(bugle ? key : sounding);
        float hz = pi_note_hz(sounding);
        for (int i = 0; i < frames; i++) {
            float sc = s->scoop;
            s->scoop = sc > 1e-5f ? sc * scoop_k : 0.f;
            if ((i & 15) == 0) {
                float bend = 0.f;
                for (int k = 0; k < 16; k++) bend = pi_drift_step(&s->drift, m->sr, 0.35f, 0.07f, 5.5f);
                hz = pi_note_hz(sounding + bend - 1.5f * blat * sc);
            }
            float e = pi_voice_adsr(v, &env);
            float drive = e * (0.35f + 0.65f * v->vel) * (1.f + 0.5f * blat * sc);
            /* the lips: their opening narrows (brightens) much faster than the level rises */
            float sharp = 1.f + (2.f + 14.f * lips) * drive * drive;
            s->ph += hz / m->sr;
            s->ph -= floorf(s->ph);
            float buzz = br_lips(s->ph, sharp) - 0.35f / sharp;
            float air = pi_onepole_run(&s->breath_lp, pi_noise(&m->rng), noise_k) * (0.04f + 0.7f * blat * sc); /* the splat of air on the attack */
            float x = (buzz + air * (0.4f + buzz)) * drive;
            /* the tube rings at its harmonics and blooms over a few cycles */
            float back = pi_wline_out(&s->bore, tube);
            back = pi_onepole_run(&s->loss, back, loss_k);
            pi_wline_in(&s->bore, x + 0.72f * back);
            float y = pi_dcblock_run(&s->dc, x + 0.72f * back);
            /* the bell radiates the highs better than the lows */
            s->rad += (y - s->rad) * rad_k;
            y = y - 0.7f * s->rad;
            float bb;
            pi_svf_run(&s->bell, y, bell_g, bell_k, &bb, NULL);
            y += 0.5f * bb;
            if (mute > 0.f) { /* a straight mute: the low end gone, a nasal peak */
                float mb;
                pi_svf_run(&s->mute, y, mute_g, mute_k, &mb, NULL);
                s->hp += (y - s->hp) * hp_k;
                y = y * (1.f - mute) + mute * (1.6f * mb + 0.3f * (y - s->hp));
            }
            y = pi_soft(y * 1.1f) * amp;
            io[2 * i] += y;
            io[2 * i + 1] += y;
            if (fabsf(y) > loud) {
                loud = fabsf(y);
                glare = drive;
            }
        }
    }
    m->show[0] = fminf(1.f, glare);
    m->show[1] = fminf(1.f, loud * 2.f);
}
static float brass_readout(void *self, int what) {
    brass *m = (brass *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(brass, "brass", "Bugle")
