/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* string.c -- a polyphonic plucked-string model
 *
 * Controls: TENSION, DECAY, DETUNE, IMPULSE, plus DAMP and LEVEL, and the
 * shared envelope (voice.h), which shapes each voice's output on top of
 * the string's own ringing: slow ATTACK for a bowed swell, low SUSTAIN for
 * a choked pluck. Its defaults leave the string alone.
 *
 * Each voice is two strings tuned DETUNE cents apart, one leaning left and
 * one right. A string is a loop: a delay line, a loss filter, two
 * dispersion allpasses and a fine-tuning allpass. A note fills the loop
 * with one period of shaped noise (the pluck) and the loop rings it out.
 *
 *   TENSION  slack and dark (0) to taut, bright and slightly metallic (1):
 *            moves the loss filter and the dispersion, which stretches
 *            the upper partials sharp the way a stiff string does.
 *   DECAY    time for the fundamental to fall by 60 dB while held.
 *   DETUNE   cents between the two strings: beating and stereo width.
 *   IMPULSE  the pluck: a soft thumb (0) to a hard pick near the bridge (1).
 *   DAMP     time to fall by 60 dB after the key is let go. Set it longer
 *            than DECAY to let notes ring.
 *
 * The loop is tuned exactly: the phase delay of every filter at the note's
 * frequency is subtracted from the delay length, so pitch stays put as
 * TENSION changes.
 */
#include "instrument.h"
#include "voice.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

#define ST_VOICES 8
#define ST_LEN 4096 /* power of two; holds a 20 Hz period at 96 kHz */
#define ST_MASK (ST_LEN - 1)
#define ST_DISP 4   /* dispersion stages */
#define ST_SILENT 1e-5f

enum { SP_TENSION, SP_DECAY, SP_DETUNE, SP_IMPULSE, SP_DAMP, SP_LEVEL,
       SP_ATTACK, SP_EDECAY, SP_SUSTAIN, SP_RELEASE, SP_COUNT };
static const pi_param_info string_params[SP_COUNT] = {
    {"tension", "TENSION", "", 0.f, 1.f, 0.55f, 0},
    {"decay", "DECAY", "s", 0.05f, 20.f, 3.f, PI_PARAM_LOG},
    {"detune", "DETUNE", "ct", 0.f, 50.f, 6.f, 0},
    {"impulse", "IMPULSE", "", 0.f, 1.f, 0.5f, 0},
    {"damp", "DAMP", "ms", 10.f, 5000.f, 180.f, PI_PARAM_LOG},
    {"level", "LEVEL", "", 0.f, 1.f, 0.7f, 0},
    PI_ENV_PARAMS(0.5f, 1000.f, 1.f, 10000.f),
};

typedef struct {
    float buf[ST_LEN];
    unsigned w;
    int n;           /* whole samples of delay */
    float s;         /* loss filter: y = s*x + (1-s)*x[n-1] */
    float c;         /* dispersion allpass coefficient */
    float eta;       /* fine-tuning allpass coefficient */
    float gain;      /* per-pass loss that sets the decay */
    float fx1;       /* loss filter state */
    float ax1[ST_DISP], ay1[ST_DISP];
    float tx1, ty1;
} st_string;

typedef struct {
    float sr, p[SP_COUNT];
    pi_voice v[ST_VOICES];
    st_string str[ST_VOICES][2];
    uint32_t clock, rng;
    float bend;
    pi_expr x; /* tuning, per-note bend */
    float dc_x[2], dc_y[2];
    float burst[ST_LEN];
} string_mod;

static inline float st_clamp(float v, float lo, float hi) { return v < lo ? lo : (v > hi ? hi : v); }

static inline float st_rand(string_mod *m) { /* -1..1 */
    uint32_t x = m->rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    m->rng = x;
    return (float)(x >> 8) * (2.f / 16777216.f) - 1.f;
}

/* Phase delay, in samples, of the allpass (c + z^-1)/(1 + c z^-1) at w. */
static double ap_delay(double c, double w) {
    double num = atan2(-sin(w), c + cos(w));
    double den = atan2(-c * sin(w), 1.0 + c * cos(w));
    return -(num - den) / w;
}

/* Fit one string's loop to frequency f with a release time t60 (seconds). */
static void st_tune(string_mod *m, st_string *s, float f, float t60) {
    const float t = m->p[SP_TENSION];
    f = st_clamp(f, 20.f, m->sr * 0.16f); /* the filters need about six samples of loop */
    const double period = m->sr / f, w = 2.0 * M_PI * f / m->sr;

    s->s = 0.5f + 0.48f * t;
    /* Stiffness: the dispersion chain is given a share of the period as its
     * low-frequency delay (up to 14% at full tension). Its delay falls with
     * frequency, so upper partials come round sooner and land sharp. Sizing
     * it by the period keeps the stretch the same at every pitch: at full
     * tension the 12th partial sits about 80 cents sharp, at half about 14. */
    double stage = 0.14 * t * period / ST_DISP; /* each stage's delay at DC */
    if (stage < 1.0) stage = 1.0;               /* 1 = a plain one-sample delay */
    double disp = (1.0 - stage) / (1.0 + stage);
    s->c = (float)disp;

    /* phase delay of the loss filter and the dispersion at this frequency */
    double re = s->s + (1.0 - s->s) * cos(w), im = -(1.0 - s->s) * sin(w);
    double fixed = -atan2(im, re) / w + ST_DISP * ap_delay(s->c, w);
    double rest = period - fixed;

    /* whole samples, plus a fine-tuning allpass whose own delay lands in
     * 0.5..1.5 samples, where it behaves best */
    int n = (int)floor(rest - 0.5);
    if (n < 1) n = 1;
    if (n > ST_LEN - 2) n = ST_LEN - 2;
    double want = rest - n, d = want;
    for (int k = 0; k < 3; k++) { /* nudge until its delay at w is the one we want */
        double eta = (1.0 - d) / (1.0 + d);
        d += want - ap_delay(eta, w);
        if (d < 0.05) d = 0.05;
    }
    s->n = n;
    s->eta = (float)((1.0 - d) / (1.0 + d));

    /* loss per pass so the fundamental falls 60 dB in t60 seconds; the loss
     * filter already removes some, and the loop must never gain */
    double mag = sqrt(re * re + im * im);
    double g = exp(-6.907755 / (t60 * f)) / (mag > 1e-6 ? mag : 1e-6);
    s->gain = (float)(g > 0.99999 ? 0.99999 : g);
}

static float voice_t60(string_mod *m, const pi_voice *v) {
    float decay = m->p[SP_DECAY];
    if (v->gate) return decay;
    float damp = m->p[SP_DAMP] * 0.001f;
    return damp < decay ? damp : decay;
}

static void voice_tune(string_mod *m, int vi) {
    const pi_voice *v = &m->v[vi];
    float half = m->p[SP_DETUNE] * 0.005f; /* cents/2 -> semitones */
    float t60 = voice_t60(m, v), n = (float)v->note + m->bend + pi_expr_pitch(&m->x, m->v, vi);
    st_tune(m, &m->str[vi][0], pi_note_hz(n - half), t60);
    st_tune(m, &m->str[vi][1], pi_note_hz(n + half), t60);
}

static void retune_all(string_mod *m) {
    for (int i = 0; i < ST_VOICES; i++)
        if (!pi_voice_idle(&m->v[i])) voice_tune(m, i);
}

static void st_clear(st_string *s) {
    memset(s->buf, 0, sizeof(s->buf));
    s->fx1 = s->tx1 = s->ty1 = 0.f;
    for (int k = 0; k < ST_DISP; k++) s->ax1[k] = s->ay1[k] = 0.f;
}

/* Lay one period of pluck into the samples the loop reads next. */
static void st_pluck(st_string *s, const float *burst, int len) {
    int n = s->n < len ? s->n : len;
    for (int i = 0; i < n; i++) s->buf[(s->w - (unsigned)s->n + (unsigned)i) & ST_MASK] += burst[i];
}

/* One period of noise shaped by IMPULSE and velocity: a low-passed burst
 * whose brightness rises with both, taken through a comb that places the
 * pluck along the string (near the middle is round, near the end is thin). */
static int make_burst(string_mod *m, int len, float vel) {
    if (len > ST_LEN) len = ST_LEN;
    const float imp = m->p[SP_IMPULSE];
    const float k = st_clamp(0.03f + 0.97f * imp * imp * (0.45f + 0.55f * vel), 0.01f, 1.f);
    float y = 0.f, mean = 0.f, peak = 0.f;
    for (int i = 0; i < len; i++) {
        y += k * (st_rand(m) - y);
        m->burst[i] = y;
    }
    int pos = (int)(len * (0.5f - 0.38f * imp));
    for (int i = len - 1; i >= pos && pos > 0; i--) m->burst[i] -= m->burst[i - pos];
    for (int i = 0; i < len; i++) mean += m->burst[i];
    mean /= (float)len;
    for (int i = 0; i < len; i++) {
        m->burst[i] -= mean;
        float a = fabsf(m->burst[i]);
        if (a > peak) peak = a;
    }
    float scale = peak > 1e-9f ? 0.35f * vel / peak : 0.f;
    for (int i = 0; i < len; i++) m->burst[i] *= scale;
    return len;
}

static void *string_create(const pi_ctx *ctx) {
    string_mod *m = (string_mod *)calloc(1, sizeof(*m));
    if (!m) return NULL;
    m->sr = ctx->sample_rate;
    m->rng = 0x2545F491u;
    for (int i = 0; i < SP_COUNT; i++) m->p[i] = string_params[i].def;
    return m;
}

static void string_destroy(void *self) { free(self); }

static void string_reset(void *self) {
    string_mod *m = (string_mod *)self;
    m->rng = 0x2545F491u; /* the same plucks every time from a reset */
    memset(m->v, 0, sizeof(m->v));
    for (int i = 0; i < ST_VOICES; i++) {
        st_clear(&m->str[i][0]);
        st_clear(&m->str[i][1]);
    }
    m->bend = 0.f;
    m->dc_x[0] = m->dc_x[1] = m->dc_y[0] = m->dc_y[1] = 0.f;
}

static void string_set_param(void *self, int i, float v) {
    string_mod *m = (string_mod *)self;
    if (i < 0 || i >= SP_COUNT) return;
    m->p[i] = v;
    if (i == SP_TENSION || i == SP_DECAY || i == SP_DETUNE || i == SP_DAMP) retune_all(m);
}

static void string_event(void *self, const pi_event *ev) {
    string_mod *m = (string_mod *)self;
    if (pi_expr_event(&m->x, m->v, ST_VOICES, ev)) {
        if (ev->type == PI_EV_NOTE_BEND || ev->type == PI_EV_POLYPHONY) retune_all(m);
        return;
    }
    switch (ev->type) {
    case PI_EV_NOTE_ON: {
        int before[ST_VOICES];
        for (int i = 0; i < ST_VOICES; i++) before[i] = pi_voice_idle(&m->v[i]) ? -1 : m->v[i].note;
        int vi = pi_voice_on(m->v, pi_voices_allowed(m->x.limit, ST_VOICES), &m->clock, ev->note, ev->value, NULL);
        pi_expr_start(&m->x, vi);
        if (before[vi] != ev->note) { /* idle or taken from another note: start clean */
            st_clear(&m->str[vi][0]);
            st_clear(&m->str[vi][1]);
        } /* the same note again: pluck the string that is already ringing */
        voice_tune(m, vi);
        int len = make_burst(m, m->str[vi][0].n, ev->value);
        st_pluck(&m->str[vi][0], m->burst, len);
        st_pluck(&m->str[vi][1], m->burst, len);
        break;
    }
    case PI_EV_NOTE_OFF:
        for (int i = 0; i < ST_VOICES; i++)
            if (m->v[i].gate && m->v[i].note == ev->note) {
                pi_voice_release(&m->v[i]);
                voice_tune(m, i);
            }
        break;
    case PI_EV_ALL_OFF:
        for (int i = 0; i < ST_VOICES; i++)
            if (m->v[i].gate) {
                pi_voice_release(&m->v[i]);
                voice_tune(m, i);
            }
        break;
    case PI_EV_BEND:
        m->bend = ev->value;
        retune_all(m);
        break;
    default: break;
    }
}

/* Run one string for `frames` samples, adding it to io with gains gl, gr.
 * Returns the loudest sample it produced. */
static float st_run(st_string *s, float *io, int frames, float gl, float gr) {
    const float sw = s->s, sp = 1.f - s->s, c = s->c, eta = s->eta, g = s->gain;
    const unsigned n = (unsigned)s->n;
    unsigned w = s->w;
    float fx1 = s->fx1, ax[ST_DISP], ay[ST_DISP];
    float tx1 = s->tx1, ty1 = s->ty1, peak = 0.f;
    memcpy(ax, s->ax1, sizeof(ax));
    memcpy(ay, s->ay1, sizeof(ay));
    for (int i = 0; i < frames; i++) {
        float x = s->buf[(w - n) & ST_MASK];
        float y = sw * x + sp * fx1;
        fx1 = x;
        for (int k = 0; k < ST_DISP; k++) {
            float z = c * (y - ay[k]) + ax[k];
            ax[k] = y;
            ay[k] = z;
            y = z;
        }
        float z = eta * (y - ty1) + tx1;
        tx1 = y;
        ty1 = z;
        s->buf[w & ST_MASK] = z * g + 1e-20f;
        w++;
        io[2 * i] += x * gl;
        io[2 * i + 1] += x * gr;
        float a = fabsf(x);
        if (a > peak) peak = a;
    }
    s->w = w;
    s->fx1 = fx1;
    memcpy(s->ax1, ax, sizeof(ax));
    memcpy(s->ay1, ay, sizeof(ay));
    s->tx1 = tx1;
    s->ty1 = ty1;
    return peak;
}

static void string_process(void *self, float *io, int frames) {
    string_mod *m = (string_mod *)self;
    const float level = m->p[SP_LEVEL];
    /* each voice's two strings: one leaning left, one right */
    const float near = 0.85f * level, far = 0.35f * level;
    float tmp[2 * 64], one[2 * 64];
    pi_adsr env;
    pi_adsr_set(&env, m->p[SP_ATTACK], m->p[SP_EDECAY], m->p[SP_SUSTAIN], m->p[SP_RELEASE], m->sr);
    for (int off = 0; off < frames; off += 64) {
        int n = frames - off < 64 ? frames - off : 64;
        memset(tmp, 0, sizeof(float) * 2 * (size_t)n);
        for (int vi = 0; vi < ST_VOICES; vi++) {
            pi_voice *v = &m->v[vi];
            if (pi_voice_idle(v)) continue;
            memset(one, 0, sizeof(float) * 2 * (size_t)n);
            float p0 = st_run(&m->str[vi][0], one, n, near, far);
            float p1 = st_run(&m->str[vi][1], one, n, far, near);
            for (int i = 0; i < n; i++) {
                float g = pi_voice_adsr(v, &env);
                tmp[2 * i] += one[2 * i] * g;
                tmp[2 * i + 1] += one[2 * i + 1] * g;
            }
            if ((p0 > p1 ? p0 : p1) < ST_SILENT) { /* rung out: free the voice */
                v->gate = 0;
                v->env = 0.f;
                v->stage = PI_ENV_IDLE;
            }
        }
        /* remove any DC the loops build up, then add to the output */
        float *out = io + 2 * off;
        for (int c = 0; c < 2; c++) {
            float x1 = m->dc_x[c], y1 = m->dc_y[c];
            for (int i = 0; i < n; i++) {
                float x = tmp[2 * i + c];
                float y = x - x1 + 0.9995f * y1;
                x1 = x;
                y1 = y;
                out[2 * i + c] += y;
            }
            m->dc_x[c] = x1;
            m->dc_y[c] = y1;
        }
    }
}

static float string_readout(void *self, int what) {
    string_mod *m = (string_mod *)self;
    if (what == 1) {
        int n = 0;
        for (int i = 0; i < ST_VOICES; i++) n += !pi_voice_idle(&m->v[i]);
        return (float)n;
    }
    return 0.f;
}

const pi_desc pi_string = {"string", "String", SP_COUNT, string_params, string_create, string_destroy, string_reset,
                           string_set_param, string_process, string_event, string_readout, NULL, 0};
