/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* drone.c -- a drone maker
 *
 * Each key held is a drone of up to four sources, each one a voice of its
 * own (CHOIR, ORGAN, REED, BOWED, GLASS, AIR) or a loaded sample (SAMPLE
 * 1-4), at its own level, octave and interval, beating against itself
 * (BEAT: three copies a few cents apart, spread across the stereo field by
 * SPREAD) and coloured by TONE. MODE plays a source as it is (PLAY), as
 * grains of its own last moments (GRAIN), or as grains of the first moment
 * it made, held forever (FREEZE; a sample freezes where POSITION says).
 *
 * Then per voice a comb resonator tuned to the note (COMB TUNE semitones
 * away, FEEDBACK, MIX) and a low-pass; two LFOs, each with its own depth
 * on PITCH, COMB, SWELL (the level breathing), FILTER and POSITION.
 *
 * Behind it, sixteen beds, ambiences that need no key: wind, rain, rumble,
 * hiss, crackle, bells, chant, hum, water, fire, insects, chains, breath,
 * shimmer, thunder and void, each with a LEVEL and a TONE (what TONE does
 * is each bed's own: brighter, busier, nearer). The pitched ones (bells,
 * chant, hum, shimmer, void) sit on the last key played. SPACE sends them
 * deeper into the reverb than the drone; WIDTH spreads them.
 *
 * Last: TAPE (DRIVE, WOW), a DELAY (TIME or SYNC, FEEDBACK crossing
 * sides, TONE) and a long REVERB (SIZE, DECAY in seconds, DAMP, SHIMMER:
 * an octave up fed back into it, MIX).
 *
 * It takes four samples, mono, each with the note it was recorded at: the
 * sounds SAMPLE 1-4 play. They may be streams (prismo_instrument_load_stream).
 *
 * readouts: 0 the loudest voice, 1 and 2 the LFOs (-1..1), 3 how full the
 * newest voice's freeze is (0..1), 10 + n: sample n's length in seconds.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define NSRC 4
#define NSAMP 4
#define NBED 16
#define RING 32768 /* a source's memory for GRAIN and FREEZE: 0.68 s at 48 kHz */
#define GRAINS 8
#define COMB 4096
#define CR 64      /* samples between LFO steps */
#define RV_LINES 8
#define RV_MAX 8192
#define SH_N 4096

#define SOURCE_TYPES "OFF|CHOIR|ORGAN|REED|BOWED|GLASS|AIR|SAMPLE 1|SAMPLE 2|SAMPLE 3|SAMPLE 4"
enum { T_OFF, T_CHOIR, T_ORGAN, T_REED, T_BOWED, T_GLASS, T_AIR, T_SAMPLE };
enum { M_PLAY, M_GRAIN, M_FREEZE };
#define SRC_PARAMS(p, P, type, lvl, oct)                                                   \
    {p "_type", P " TYPE", SOURCE_TYPES, 0.f, 10.f, type, PI_PARAM_STEPPED},                \
    {p "_level", P " LEVEL", "", 0.f, 1.f, lvl, 0},                                         \
    {p "_octave", P " OCTAVE", "", -3.f, 3.f, oct, PI_PARAM_STEPPED},                       \
    {p "_interval", P " INTERVAL", "st", -12.f, 12.f, 0.f, PI_PARAM_STEPPED},               \
    {p "_beat", P " BEAT", "ct", 0.f, 30.f, 6.f, 0},                                        \
    {p "_spread", P " SPREAD", "", 0.f, 1.f, 0.7f, 0},                                      \
    {p "_tone", P " TONE", "", 0.f, 1.f, 0.5f, 0},                                          \
    {p "_mode", P " MODE", "PLAY|GRAIN|FREEZE", 0.f, 2.f, 0.f, PI_PARAM_STEPPED}
enum { SP_TYPE, SP_LEVEL, SP_OCT, SP_INT, SP_BEAT, SP_SPREAD, SP_TONE, SP_MODE, SP_N };
#define LFO_PARAMS(p, P, rate, swell)                                                      \
    {p "_rate", P " RATE", "Hz", 0.01f, 10.f, rate, PI_PARAM_LOG},                          \
    {p "_sync", P " SYNC", PI_DIVISIONS, 0.f, 15.f, 0.f, PI_PARAM_STEPPED},                 \
    {p "_shape", P " SHAPE", "SINE|TRIANGLE|RANDOM|SMOOTH", 0.f, 3.f, 0.f, PI_PARAM_STEPPED}, \
    {p "_pitch", P " PITCH", "", -1.f, 1.f, 0.f, 0},                                        \
    {p "_comb", P " COMB", "", -1.f, 1.f, 0.f, 0},                                          \
    {p "_swell", P " SWELL", "", 0.f, 1.f, swell, 0},                                       \
    {p "_filter", P " FILTER", "", -1.f, 1.f, 0.f, 0},                                      \
    {p "_position", P " POSITION", "", -1.f, 1.f, 0.f, 0}
enum { LP_RATE, LP_SYNC, LP_SHAPE, LP_PITCH, LP_COMB, LP_SWELL, LP_FILTER, LP_POS, LP_N };
#define BED(n, name) {"bed" #n "_level", name, "", 0.f, 1.f, 0.f, 0}, {"bed" #n "_tone", name " TONE", "", 0.f, 1.f, 0.5f, 0}
enum { B_WIND, B_RAIN, B_RUMBLE, B_HISS, B_CRACKLE, B_BELLS, B_CHANT, B_HUM, B_WATER, B_FIRE, B_INSECTS, B_CHAINS,
       B_BREATH, B_SHIMMER, B_THUNDER, B_VOID };

enum { drone_SRC = 0, drone_GRAIN = drone_SRC + NSRC * SP_N, drone_COMB = drone_GRAIN + 6, drone_FILTER = drone_COMB + 3,
       drone_LFO = drone_FILTER + 2, drone_BED = drone_LFO + 2 * LP_N, drone_BEDS = drone_BED + 2 * NBED,
       drone_TAPE = drone_BEDS + 2, drone_DELAY = drone_TAPE + 2, drone_REVERB = drone_DELAY + 5,
       drone_LEVEL = drone_REVERB + 5, drone_COUNT = drone_LEVEL + PI_POLY_COUNT };
enum { G_SIZE, G_DENSITY, G_SCATTER, G_JITTER, G_POS, G_REVERSE };

static const pi_param_info drone_params[drone_COUNT] = {
    SRC_PARAMS("s1", "S1", 1.f, 0.8f, 0.f),
    SRC_PARAMS("s2", "S2", 2.f, 0.5f, -1.f),
    SRC_PARAMS("s3", "S3", 0.f, 0.5f, 0.f),
    SRC_PARAMS("s4", "S4", 0.f, 0.5f, 0.f),
    {"grain_size", "GRAIN SIZE", "ms", 20.f, 1000.f, 180.f, PI_PARAM_LOG},
    {"grain_density", "DENSITY", "", 1.f, 8.f, 3.f, 0},
    {"grain_scatter", "SCATTER", "", 0.f, 1.f, 0.4f, 0},
    {"grain_jitter", "JITTER", "", 0.f, 1.f, 0.f, 0},
    {"grain_position", "POSITION", "", 0.f, 1.f, 0.3f, 0},
    {"grain_reverse", "REVERSE", "", 0.f, 1.f, 0.f, 0},
    {"comb_mix", "COMB MIX", "", 0.f, 1.f, 0.f, 0},
    {"comb_tune", "COMB TUNE", "st", -24.f, 24.f, 0.f, 0},
    {"comb_feedback", "COMB FEEDBACK", "", 0.f, 0.98f, 0.8f, 0},
    {"filter_cutoff", "FILTER", "Hz", 60.f, 20000.f, 9000.f, PI_PARAM_LOG},
    {"filter_reso", "RESO", "", 0.f, 1.f, 0.1f, 0},
    LFO_PARAMS("lfo1", "LFO 1", 0.08f, 0.3f),
    LFO_PARAMS("lfo2", "LFO 2", 0.3f, 0.f),
    BED(1, "WIND"), BED(2, "RAIN"), BED(3, "RUMBLE"), BED(4, "HISS"), BED(5, "CRACKLE"), BED(6, "BELLS"),
    BED(7, "CHANT"), BED(8, "HUM"), BED(9, "WATER"), BED(10, "FIRE"), BED(11, "INSECTS"), BED(12, "CHAINS"),
    BED(13, "BREATH"), BED(14, "SHIMMER"), BED(15, "THUNDER"), BED(16, "VOID"),
    {"beds_space", "BEDS SPACE", "", 0.f, 1.f, 0.6f, 0},
    {"beds_width", "BEDS WIDTH", "", 0.f, 1.f, 0.8f, 0},
    {"tape_drive", "DRIVE", "", 0.f, 1.f, 0.f, 0},
    {"tape_wow", "WOW", "", 0.f, 1.f, 0.f, 0},
    {"delay_time", "DELAY TIME", "ms", 20.f, 2000.f, 500.f, PI_PARAM_LOG},
    {"delay_sync", "DELAY SYNC", PI_DIVISIONS, 0.f, 15.f, 0.f, PI_PARAM_STEPPED},
    {"delay_feedback", "DELAY FEEDBACK", "", 0.f, 0.95f, 0.45f, 0},
    {"delay_tone", "DELAY TONE", "", 0.f, 1.f, 0.5f, 0},
    {"delay_mix", "DELAY MIX", "", 0.f, 1.f, 0.f, 0},
    {"reverb_size", "REVERB SIZE", "", 0.f, 1.f, 0.7f, 0},
    {"reverb_decay", "REVERB DECAY", "s", 0.5f, 40.f, 8.f, PI_PARAM_LOG},
    {"reverb_damp", "REVERB DAMP", "", 0.f, 1.f, 0.4f, 0},
    {"reverb_shimmer", "SHIMMER", "", 0.f, 1.f, 0.f, 0},
    {"reverb_mix", "REVERB MIX", "", 0.f, 1.f, 0.35f, 0},
    PI_POLY_PARAMS(1200.f, 2000.f, 1.f, 4000.f),
};

/* ---- small helpers ----------------------------------------------------------------------- */
static inline float fsin(float p) { /* sin(2 pi p), close enough for sound, for any p */
    float x = 2.f * (p - floorf(p)) - 1.f;
    float y = 4.f * x * (1.f - fabsf(x));
    return -(0.225f * (y * fabsf(y) - y) + y);
}
static inline float urand(uint32_t *s) {
    *s = *s * 1664525u + 1013904223u;
    return (float)(*s >> 8) / 16777216.f;
}
static inline float band(pi_svf *f, float x, float g, float k) { /* a band-pass, peak gain about 1 */
    float b;
    pi_svf_run(f, x, g, k, &b, NULL);
    return b * k;
}

/* ---- state ---------------------------------------------------------------------------------- */
typedef struct {
    double pos, inc;
    float env, env_inc, gl, gr;
    int on;
    pi_reader rd; /* a streamed sample, where this grain reads */
} grain;
typedef struct {
    double ph[3];   /* the three copies */
    float part[3];  /* glass's upper partials, per copy */
    pi_svf f[2][3]; /* per side: formants or body */
    float jit, nlp[2];
    double play[2]; /* a sample's read heads (left, right) */
    pi_reader rd[2], fade[2]; /* a streamed sample: where each head reads, and where its loop fade reads */
    float *ring;
    int w, filled;
    grain g[GRAINS];
    float until; /* samples to the next grain */
} srcst;
typedef struct {
    srcst s[NSRC];
    float *comb;
    int comb_w;
    pi_svf lp[2];
} dvoice;
typedef struct {
    float *data;    /* in memory, or NULL and ... */
    int stream;     /* ... a stream of the host's (see prismo_instrument_streams), or -1 */
    int frames, root;
    float sr;
} sample;
#define SMP_ON(s) ((s)->data || (s)->stream >= 0)
typedef struct { /* one bed's running state */
    pi_svf f[4];
    float a, b, c, d, e, ph[4], env[4], t;
} bed;
typedef struct {
    const pi_ctx *ctx;
    float sr, p[drone_COUNT];
    pi_poly poly;
    dvoice v[PI_POLY_VOICES];
    float *rings, *combs;
    sample smp[NSAMP];
    uint32_t rng;
    int newest, bed_note;
    /* the LFOs */
    float lfo_ph[2], lfo_held[2], lfo_prev[2], lfo[2];
    /* beds */
    bed bd[NBED];
    /* tape, delay, reverb */
    float *wow, *dl[2], *rv[RV_LINES], *sh, *ap[4];
    int wow_w, dl_n, dl_w, rv_w[RV_LINES], sh_w, ap_w[4];
    float dl_time, dl_lp[2], rv_lp[RV_LINES], rv_mph, sh_ph, sh_out, wow_ph[2];
    float rv_size, rv_t60, rv_shim, rv_g[RV_LINES], sh_fb, sh_dc; /* see reverb_set */
    float show[4];
    float buf[2 * CR], beds[2 * CR];
    float outpk; /* the loudest sample post_run wrote this call */
    int hush;    /* frames since anything was playing or ringing: past a second, process does nothing */
} drone;

/* ---- the LFOs ------------------------------------------------------------------------------ */
static float lfo_step(drone *m, int i, int n) {
    const float *q = m->p + drone_LFO + i * LP_N;
    int sync = (int)(q[LP_SYNC] + 0.5f), shape = (int)(q[LP_SHAPE] + 0.5f);
    float hz = q[LP_RATE];
    if (sync > 0 && sync < PI_DIVISION_COUNT) {
        float bpm = m->ctx && m->ctx->bpm > 0.f ? m->ctx->bpm : 120.f;
        hz = bpm / 60.f / pi_division_beats[sync];
    }
    float ph = m->lfo_ph[i], v;
    switch (shape) {
    case 1: v = ph < 0.5f ? 4.f * ph - 1.f : 3.f - 4.f * ph; break;
    case 2: v = m->lfo_held[i]; break;
    case 3: {
        float t = ph * ph * (3.f - 2.f * ph);
        v = m->lfo_prev[i] + (m->lfo_held[i] - m->lfo_prev[i]) * t;
        break;
    }
    default: v = fsin(ph); break;
    }
    ph += hz * (float)n / m->sr;
    if (ph >= 1.f) {
        ph -= floorf(ph);
        m->lfo_prev[i] = m->lfo_held[i];
        m->lfo_held[i] = urand(&m->rng) * 2.f - 1.f;
    }
    m->lfo_ph[i] = ph;
    return v;
}
static float lfo_sum(const drone *m, int what) { /* both LFOs times their depths on `what` */
    return m->lfo[0] * m->p[drone_LFO + what] + m->lfo[1] * m->p[drone_LFO + LP_N + what];
}

/* ---- the sources ---------------------------------------------------------------------------- */
static const float VOWEL[5][3] = {{325, 700, 2530}, {450, 800, 2830}, {800, 1150, 2800}, {450, 1800, 2600},
                                  {300, 2200, 3000}}; /* u o a e i: dark to bright */
typedef struct { /* a source, worked out for the next CR samples */
    int type, mode, on;
    float level, inc[3], cl[3], cr[3], g[3], k, tone, gk[3], spread;
    const sample *smp;
    double sinc[2];
} srcnow;

static void src_setup(drone *m, int si, float note, srcnow *o) {
    const float *q = m->p + drone_SRC + si * SP_N;
    o->type = (int)(q[SP_TYPE] + 0.5f);
    o->mode = (int)(q[SP_MODE] + 0.5f);
    o->level = q[SP_LEVEL];
    o->on = o->type != T_OFF && o->level > 0.0001f;
    o->smp = NULL;
    if (o->type >= T_SAMPLE) {
        o->smp = &m->smp[o->type - T_SAMPLE];
        if (!SMP_ON(o->smp)) o->on = 0;
    }
    if (!o->on) return;
    o->tone = q[SP_TONE];
    float pitch = note + 12.f * roundf(q[SP_OCT]) + roundf(q[SP_INT]);
    float beat = q[SP_BEAT], spread = q[SP_SPREAD];
    o->spread = spread;
    for (int c = 0; c < 3; c++) {
        float cents = (float)(c - 1) * beat;
        o->inc[c] = pi_note_hz(pitch + cents / 100.f) / m->sr;
        float pan = (float)(c - 1) * spread, a = (pan + 1.f) * 0.25f * (float)M_PI;
        o->cl[c] = cosf(a) * 0.82f;
        o->cr[c] = sinf(a) * 0.82f;
    }
    if (o->smp) {
        float ratio = powf(2.f, (pitch - (float)o->smp->root) / 12.f) * o->smp->sr / m->sr;
        o->sinc[0] = ratio * powf(2.f, -beat / 2400.f);
        o->sinc[1] = ratio * powf(2.f, beat / 2400.f);
    }
    switch (o->type) {
    case T_CHOIR: { /* three formants, the vowel by TONE */
        float x = o->tone * 4.f;
        int i = (int)x < 4 ? (int)x : 3;
        float f = x - (float)i;
        for (int k = 0; k < 3; k++) {
            float hz = VOWEL[i][k] + (VOWEL[i + 1][k] - VOWEL[i][k]) * f;
            o->g[k] = pi_svf_g(hz, m->sr);
        }
        o->k = pi_svf_k(0.88f);
        o->gk[0] = 1.f, o->gk[1] = 0.55f, o->gk[2] = 0.3f;
        break;
    }
    case T_REED: /* a nasal pipe: two fixed resonances, brighter with TONE */
        o->g[0] = pi_svf_g(900.f + 900.f * o->tone, m->sr);
        o->g[1] = pi_svf_g(2400.f + 1600.f * o->tone, m->sr);
        o->g[2] = pi_svf_g(1500.f + 8000.f * o->tone, m->sr);
        o->k = pi_svf_k(0.7f);
        break;
    case T_BOWED: /* a wooden body */
        o->g[0] = pi_svf_g(280.f, m->sr);
        o->g[1] = pi_svf_g(2600.f, m->sr);
        o->g[2] = pi_svf_g(700.f + 7000.f * o->tone, m->sr);
        o->k = pi_svf_k(0.6f);
        break;
    case T_AIR: /* noise rung at the pitch: TONE narrows it */
        o->g[0] = pi_svf_g(fminf(pi_note_hz(pitch), m->sr * 0.4f), m->sr);
        o->k = pi_svf_k(0.85f + 0.14f * o->tone);
        break;
    default: break;
    }
}
static inline float smp_at(const drone *m, const sample *s, pi_reader *r, long i) {
    if (s->data) return s->data[i];
    r->stream = s->stream;
    return pi_reader_at(r, m->ctx, i);
}
/* the whole sample looped over its last three quarters */
static inline float smp_read(const drone *m, const sample *s, double pos, pi_reader *r, pi_reader *rf) {
    const int n = s->frames, ls = n / 4, len = n - ls;
    int xf = len / 2 < 2400 ? len / 2 : 2400;
    if (xf > ls) xf = ls; /* the fade reads back from the loop's start */
    if (xf < 1) xf = 1;
    if (pos >= n) pos = ls + fmod(pos - ls, (double)len);
    int i = (int)pos;
    float fr = (float)(pos - i);
    float a = smp_at(m, s, r, i), b = smp_at(m, s, r, i + 1 < n ? i + 1 : ls);
    float x = a + (b - a) * fr;
    if (i >= n - xf) { /* fade into the loop's start */
        float t = (float)(i - (n - xf)) / (float)xf;
        int j = i - len;
        float y0 = smp_at(m, s, rf, j), y = y0 + (smp_at(m, s, rf, j + 1) - y0) * fr;
        x = x * (1.f - t) + y * t;
    }
    return x;
}
/* one sample of a source, playing: into *l, *r */
static inline void src_play(drone *m, srcst *s, const srcnow *o, float *l, float *r) {
    float L = 0.f, R = 0.f;
    switch (o->type) {
    case T_CHOIR: {
        for (int c = 0; c < 3; c++) {
            float ph = (float)s->ph[c], x = pi_saw(ph, o->inc[c]);
            L += x * o->cl[c];
            R += x * o->cr[c];
        }
        float br = pi_noise(&m->rng) * 0.04f; /* breath */
        float yl = 0.f, yr = 0.f;
        for (int k = 0; k < 3; k++) {
            yl += band(&s->f[0][k], L + br, o->g[k], o->k) * o->gk[k];
            yr += band(&s->f[1][k], R + br, o->g[k], o->k) * o->gk[k];
        }
        L = yl * 1.6f, R = yr * 1.6f;
        break;
    }
    case T_ORGAN: { /* ranks: 16' 8' 5 1/3' 4' 2 2/3' 2' 1', the upper ones by TONE */
        static const float H[7] = {1, 2, 3, 4, 6, 8, 16};
        static const float W[7] = {0.8f, 1.f, 0.5f, 0.6f, 0.4f, 0.35f, 0.25f};
        for (int c = 0; c < 3; c++) {
            float ph = s->part[c], x = 0.f; /* a phase at half the note: the 16' rank is an octave down */
            for (int h = 0; h < 7; h++) {
                if (o->inc[c] * H[h] * 0.5f > 0.45f) break;
                float w = W[h] * (h < 2 ? 1.f : o->tone * 1.4f);
                x += w * fsin(ph * H[h]);
            }
            s->part[c] += o->inc[c] * 0.5f;
            if (s->part[c] >= 1.f) s->part[c] -= 1.f;
            x *= 0.4f;
            L += x * o->cl[c];
            R += x * o->cr[c];
        }
        break;
    }
    case T_REED: {
        for (int c = 0; c < 3; c++) {
            float x = pi_pulse((float)s->ph[c], o->inc[c], 0.22f);
            L += x * o->cl[c];
            R += x * o->cr[c];
        }
        float yl = band(&s->f[0][0], L, o->g[0], o->k) + 0.6f * band(&s->f[0][1], L, o->g[1], o->k);
        float yr = band(&s->f[1][0], R, o->g[0], o->k) + 0.6f * band(&s->f[1][1], R, o->g[1], o->k);
        L = 0.7f * yl + 0.3f * pi_svf_run(&s->f[0][2], L, o->g[2], 1.4f, NULL, NULL);
        R = 0.7f * yr + 0.3f * pi_svf_run(&s->f[1][2], R, o->g[2], 1.4f, NULL, NULL);
        break;
    }
    case T_BOWED: {
        s->jit += (pi_noise(&m->rng) - s->jit) * 0.002f; /* the bow's grip, wandering */
        float grip = 1.f + 6.f * s->jit;
        for (int c = 0; c < 3; c++) {
            float x = pi_saw((float)s->ph[c], o->inc[c]) * grip;
            L += x * o->cl[c];
            R += x * o->cr[c];
        }
        for (int side = 0; side < 2; side++) {
            float x = side ? R : L;
            float y = 0.5f * x + 0.8f * band(&s->f[side][0], x, o->g[0], o->k) + 0.5f * band(&s->f[side][1], x, o->g[1], o->k);
            y = pi_svf_run(&s->f[side][2], y, o->g[2], 1.2f, NULL, NULL);
            if (side) R = y * 0.6f;
            else L = y * 0.6f;
        }
        break;
    }
    case T_GLASS: {
        for (int c = 0; c < 3; c++) {
            float ph = (float)s->ph[c];
            float x = fsin(ph) + o->tone * 0.35f * fsin(s->part[c]) + o->tone * o->tone * 0.2f * fsin(s->part[c] * 1.957f);
            s->part[c] += o->inc[c] * 2.76f;
            if (s->part[c] >= 1000.f) s->part[c] -= 1000.f;
            L += x * o->cl[c] * 0.6f;
            R += x * o->cr[c] * 0.6f;
        }
        break;
    }
    case T_AIR: {
        L = band(&s->f[0][0], pi_noise(&m->rng), o->g[0], o->k) * 2.f + 0.08f * fsin((float)s->ph[1]);
        R = band(&s->f[1][0], pi_noise(&m->rng), o->g[0], o->k) * 2.f + 0.08f * fsin((float)s->ph[1]);
        break;
    }
    default: /* a sample: two heads, a few cents apart */
        L = smp_read(m, o->smp, s->play[0], &s->rd[0], &s->fade[0]);
        R = smp_read(m, o->smp, s->play[1], &s->rd[1], &s->fade[1]);
        for (int c = 0; c < 2; c++) {
            s->play[c] += o->sinc[c];
            const int n = o->smp->frames, ls = n / 4;
            if (s->play[c] >= n) s->play[c] = ls + fmod(s->play[c] - ls, (double)(n - ls));
        }
        break;
    }
    for (int c = 0; c < 3; c++) {
        double ph = s->ph[c] + o->inc[c];
        s->ph[c] = ph - floor(ph);
    }
    *l = L, *r = R;
}
/* GRAIN and FREEZE: grains of the ring (or of the sample) */
static inline void src_grains(drone *m, srcst *s, const srcnow *o, float in, float *l, float *r) {
    const float *g = m->p + drone_GRAIN;
    const int freeze = o->mode == M_FREEZE;
    if (!o->smp && (!freeze || s->filled < RING)) { /* listen: FREEZE only until the ring is full */
        s->ring[s->w] = in;
        s->w = (s->w + 1) & (RING - 1);
        if (s->filled < RING) s->filled++;
    }
    if (--s->until <= 0.f) {
        float size = g[G_SIZE] * 0.001f * m->sr;
        if (!o->smp && size > RING / 3) size = RING / 3;
        if (o->smp) size = fminf(size, (float)((o->smp->frames - 2) / o->sinc[0])); /* no longer than there is to read */
        if (size < 1.f) size = 1.f;
        s->until = size / g[G_DENSITY];
        for (int k = 0; k < GRAINS; k++) {
            grain *gr = &s->g[k];
            if (gr->on) continue;
            float semis = 0.f;
            if (urand(&m->rng) < g[G_JITTER]) {
                static const float JUMP[5] = {12.f, -12.f, 7.f, 19.f, 24.f};
                semis = JUMP[(int)(urand(&m->rng) * 4.999f)];
            }
            double rate = pow(2.0, semis / 12.0);
            float pos = clampf(g[G_POS] + 0.5f * lfo_sum(m, LP_POS), 0.f, 1.f);
            float scat = g[G_SCATTER] * (urand(&m->rng) - 0.5f);
            if (o->smp) {
                rate *= o->sinc[0];
                size = fmaxf(1.f, fminf(size, (float)((o->smp->frames - 2) / rate)));
                double span = o->smp->frames - size * rate - 2;
                gr->pos = span > 0 ? clampf(pos + (freeze ? 0.1f : 1.f) * scat * 0.3f, 0.f, 1.f) * span : 0.0;
            } else if (freeze) {
                double span = s->filled - size * rate - 2;
                double at = span > 0 ? clampf(pos + scat, 0.f, 1.f) * span : 0.0;
                gr->pos = (s->filled < RING ? 0 : s->w) + at;
            } else { /* behind the write head, far enough that it never catches up */
                double back = size * fmax(rate, 1.0) + 64 + fabs(scat) * 2.f * (RING - size * 2.5f);
                gr->pos = (double)s->w - back;
            }
            if (urand(&m->rng) < g[G_REVERSE]) {
                gr->pos += size * rate;
                rate = -rate;
            }
            gr->inc = rate;
            gr->env = 0.f;
            gr->env_inc = 1.f / size;
            float pan = (urand(&m->rng) * 2.f - 1.f) * o->spread;
            float a = (clampf(pan, -1.f, 1.f) + 1.f) * 0.25f * (float)M_PI;
            gr->gl = cosf(a), gr->gr = sinf(a);
            gr->on = 1;
            break;
        }
    }
    float L = 0.f, R = 0.f;
    const float norm = 1.2f / sqrtf(g[G_DENSITY]);
    for (int k = 0; k < GRAINS; k++) {
        grain *gr = &s->g[k];
        if (!gr->on) continue;
        float x;
        if (o->smp) {
            double p = gr->pos;
            p = p < 0 ? 0 : fmin(p, o->smp->frames - 2);
            int i = (int)p;
            float fr = (float)(p - i);
            float x0 = smp_at(m, o->smp, &gr->rd, i);
            x = x0 + (smp_at(m, o->smp, &gr->rd, i + 1) - x0) * fr;
        } else {
            double p = gr->pos;
            long i = (long)floor(p);
            float fr = (float)(p - (double)i);
            float a = s->ring[i & (RING - 1)], b = s->ring[(i + 1) & (RING - 1)];
            x = a + (b - a) * fr;
        }
        float w = fsin(gr->env * 0.5f);
        x *= w * w * norm;
        L += x * gr->gl;
        R += x * gr->gr;
        gr->pos += gr->inc;
        gr->env += gr->env_inc;
        if (gr->env >= 1.f) gr->on = 0;
    }
    *l = L, *r = R;
}

/* ---- the beds -------------------------------------------------------------------------------- */
/* each bed's own trim, so that LEVEL 1 is about as present for all of them */
static const float BED_GAIN[NBED] = {1.f, 1.f, 0.4f, 2.5f, 1.f, 1.6f, 1.2f, 0.35f, 1.6f, 1.2f, 2.f, 2.5f, 1.f, 2.5f, 0.3f, 0.3f};
static void beds_run(drone *m, float *out, int n) {
    memset(out, 0, sizeof(float) * 2 * n);
    const float *q = m->p + drone_BED;
    const float width = m->p[drone_BEDS + 1];
    const float sr = m->sr;
    const float root = pi_note_hz((float)m->bed_note);
    for (int b = 0; b < NBED; b++) {
        const float level = q[2 * b] * BED_GAIN[b], tone = q[2 * b + 1];
        if (level <= 0.0001f) continue;
        bed *d = &m->bd[b];
        for (int i = 0; i < n; i++) {
            float L = 0.f, R = 0.f;
            switch (b) {
            case B_WIND: { /* noise through a band that drifts */
                d->a += (urand(&m->rng) - 0.5f) * 0.0004f;
                d->a = clampf(d->a, -1.f, 1.f);
                float hz = (250.f + 900.f * tone) * powf(2.f, 1.5f * d->a);
                float g = pi_svf_g(hz, sr), k = pi_svf_k(0.75f);
                L = band(&d->f[0], pi_noise(&m->rng), g, k) * 1.6f;
                R = band(&d->f[1], pi_noise(&m->rng), g * 1.07f, k) * 1.6f;
                break;
            }
            case B_RAIN: { /* hiss and drops */
                float h = pi_noise(&m->rng);
                float hp = h - pi_svf_run(&d->f[0], h, pi_svf_g(3000.f, sr), 1.4f, NULL, NULL);
                if (urand(&m->rng) < (10.f + 80.f * tone) / sr) d->env[0] = 0.3f + 0.7f * urand(&m->rng), d->b = 2000.f + 5000.f * urand(&m->rng), d->c = urand(&m->rng);
                float drop = d->env[0] * fsin(d->ph[0]);
                d->ph[0] += d->b / sr;
                d->env[0] *= 0.996f;
                L = hp * 0.15f + drop * 0.4f * (1.f - d->c);
                R = hp * 0.15f + drop * 0.4f * d->c;
                break;
            }
            case B_RUMBLE: { /* brown noise, low */
                d->a = d->a * 0.999f + pi_noise(&m->rng) * 0.02f;
                d->b += (urand(&m->rng) - 0.5f) * 0.0002f;
                d->b = clampf(d->b, 0.3f, 1.f);
                float y = pi_svf_run(&d->f[0], d->a, pi_svf_g(50.f + 200.f * tone, sr), 1.2f, NULL, NULL) * 3.f * d->b;
                L = R = y;
                break;
            }
            case B_HISS: {
                float l = pi_noise(&m->rng), r = pi_noise(&m->rng);
                float gl = pi_svf_run(&d->f[0], l, pi_svf_g(1000.f + 9000.f * tone, sr), 1.4f, NULL, NULL);
                float gr = pi_svf_run(&d->f[1], r, pi_svf_g(1000.f + 9000.f * tone, sr), 1.4f, NULL, NULL);
                L = gl * 0.12f, R = gr * 0.12f;
                break;
            }
            case B_CRACKLE: { /* sparse clicks, louder now and then */
                if (urand(&m->rng) < (5.f + 120.f * tone) / sr) d->env[0] = urand(&m->rng), d->c = urand(&m->rng);
                float x = d->env[0] * pi_noise(&m->rng);
                d->env[0] *= 0.7f;
                float hp = x - pi_svf_run(&d->f[0], x, pi_svf_g(800.f, sr), 1.4f, NULL, NULL);
                L = hp * (1.f - d->c) * 0.9f, R = hp * d->c * 0.9f;
                break;
            }
            case B_BELLS: { /* now and then, far off, on the chord of the last key */
                if (!d->e || urand(&m->rng) < (0.12f + 0.6f * tone) / sr) { /* the first strike as it's turned up */
                    d->e = 1.f;
                    static const float CH[4] = {12.f, 19.f, 24.f, 16.f};
                    int k = (int)(urand(&m->rng) * 3.999f);
                    d->a = root * powf(2.f, CH[k] / 12.f);
                    d->env[0] = 0.5f + 0.5f * urand(&m->rng), d->c = urand(&m->rng);
                }
                float x = fsin(d->ph[0]) + 0.5f * fsin(d->ph[1]) + 0.3f * fsin(d->ph[2]);
                d->ph[0] += d->a / sr, d->ph[1] += d->a * 2.76f / sr, d->ph[2] += d->a * 5.4f / sr;
                for (int k = 0; k < 3; k++) d->ph[k] -= floorf(d->ph[k]);
                x *= d->env[0] * 0.25f;
                d->env[0] = pi_fade(d->env[0], 0.99997f);
                L = x * (1.f - d->c * 0.8f), R = x * (0.2f + d->c * 0.8f);
                break;
            }
            case B_CHANT: { /* a low voice and its fifth, the vowel wandering */
                d->t += (0.02f + 0.2f * tone) / sr;
                float x = 2.f * d->ph[0] - 1.f + 0.6f * (2.f * d->ph[1] - 1.f);
                d->ph[0] += root * 0.5f / sr, d->ph[1] += root * 0.75f / sr;
                for (int k = 0; k < 2; k++) d->ph[k] -= floorf(d->ph[k]);
                float v = 0.5f + 0.5f * fsin(d->t);
                int vi = (int)(v * 3.999f);
                float k = pi_svf_k(0.9f);
                float y = band(&d->f[0], x, pi_svf_g(VOWEL[vi][0], sr), k) + 0.5f * band(&d->f[1], x, pi_svf_g(VOWEL[vi][1], sr), k);
                L = R = y * 0.5f;
                break;
            }
            case B_HUM: {
                float f = root * 0.25f, x = fsin(d->ph[0]) + 0.5f * fsin(d->ph[0] * 2.f) + tone * 0.4f * fsin(d->ph[0] * 3.f) +
                                         tone * 0.3f * fsin(d->ph[0] * 5.f);
                d->ph[0] += f / sr;
                if (d->ph[0] >= 64.f) d->ph[0] -= 64.f;
                L = R = x * 0.3f;
                break;
            }
            case B_WATER: { /* bubbles: a resonance leaping up */
                if (urand(&m->rng) < (4.f + 40.f * tone) / sr) d->a = 300.f + 1200.f * urand(&m->rng), d->env[0] = 0.6f * urand(&m->rng), d->c = urand(&m->rng);
                d->a *= 1.00008f;
                float x = fsin(d->ph[0]) * d->env[0];
                d->ph[0] += d->a / sr;
                d->ph[0] -= floorf(d->ph[0]);
                d->env[0] *= 0.9995f;
                float flow = band(&d->f[0], pi_noise(&m->rng), pi_svf_g(600.f, sr), pi_svf_k(0.3f)) * 0.15f;
                L = flow + x * (1.f - d->c) * 0.5f, R = flow + x * d->c * 0.5f;
                break;
            }
            case B_FIRE: { /* a roar and pops */
                float roar = pi_svf_run(&d->f[0], pi_noise(&m->rng), pi_svf_g(180.f + 300.f * tone, sr), 1.3f, NULL, NULL);
                if (urand(&m->rng) < (8.f + 60.f * tone) / sr) d->env[0] = urand(&m->rng), d->c = urand(&m->rng);
                float pop = d->env[0] * pi_noise(&m->rng);
                d->env[0] *= 0.85f;
                L = roar * 0.5f + pop * (1.f - d->c) * 0.7f, R = roar * 0.5f + pop * d->c * 0.7f;
                break;
            }
            case B_INSECTS: { /* chirps in trains */
                d->t -= 1.f / sr;
                if (d->t <= 0.f) d->t = 0.3f + 2.5f * (1.f - tone) * urand(&m->rng), d->a = 3800.f + 2500.f * urand(&m->rng), d->b = 0.f, d->c = urand(&m->rng);
                d->b += 1.f / sr;
                float gate = d->b < 0.25f ? (fsin(d->b * 28.f) > 0.3f ? 1.f : 0.f) : 0.f;
                d->env[0] += (gate - d->env[0]) * 0.01f;
                float x = fsin(d->ph[0]) * d->env[0] * 0.15f;
                d->ph[0] += d->a / sr;
                d->ph[0] -= floorf(d->ph[0]);
                L = x * (1.f - d->c), R = x * d->c;
                break;
            }
            case B_CHAINS: { /* metal struck, inharmonic, ringing */
                if (!d->e || urand(&m->rng) < (0.15f + 0.6f * tone) / sr) d->e = 1.f, d->a = (300.f + 900.f * (1.f - tone)) * (0.8f + 0.4f * urand(&m->rng)), d->env[0] = 0.4f + 0.6f * urand(&m->rng), d->c = urand(&m->rng);
                static const float R4[4] = {1.f, 2.32f, 3.87f, 5.61f};
                float x = 0.f;
                for (int k = 0; k < 4; k++) {
                    x += fsin(d->ph[k]) / (1.f + k);
                    d->ph[k] += d->a * R4[k] / sr;
                    d->ph[k] -= floorf(d->ph[k]);
                }
                x *= d->env[0] * 0.2f;
                d->env[0] = pi_fade(d->env[0], 0.99993f);
                L = x * (1.f - d->c), R = x * d->c;
                break;
            }
            case B_BREATH: { /* slow breaths in and out */
                d->t += 1.f / ((2.f + 6.f * (1.f - tone)) * sr);
                d->t -= floorf(d->t);
                float swell = fsin(d->t * 0.5f);
                swell *= swell;
                float x = band(&d->f[0], pi_noise(&m->rng), pi_svf_g(700.f + 500.f * swell, sr), pi_svf_k(0.4f));
                L = R = x * swell * 0.8f;
                break;
            }
            case B_SHIMMER: { /* high partials of the last key, glinting */
                static const float UP[4] = {36.f, 43.f, 48.f, 52.f};
                float x = 0.f, y = 0.f;
                for (int k = 0; k < 4; k++) {
                    if (urand(&m->rng) < (0.3f + 2.f * tone) / sr) d->env[k] = 1.f;
                    d->env[k] *= 0.99993f;
                    float hz = root * powf(2.f, UP[k] / 12.f);
                    float s = fsin(d->ph[k]) * d->env[k] * d->env[k];
                    d->ph[k] += fminf(hz, sr * 0.45f) / sr;
                    d->ph[k] -= floorf(d->ph[k]);
                    if (k & 1) y += s;
                    else x += s;
                }
                L = x * 0.08f, R = y * 0.08f;
                break;
            }
            case B_THUNDER: { /* far off, now and then, a long roll */
                if (d->env[0] < 0.01f && (!d->e || urand(&m->rng) < (0.03f + 0.15f * tone) / sr)) d->e = 1.f, d->b = 1.f, d->c = 0.f;
                if (d->b > 0.f) { /* swell up over a second, then die away */
                    d->c += 1.f / sr;
                    d->env[0] = d->c < 1.f ? d->c : d->env[0] * 0.99996f;
                    if (d->c > 1.f && d->env[0] < 0.01f) d->b = 0.f;
                }
                d->a = d->a * 0.998f + pi_noise(&m->rng) * 0.04f;
                float y = pi_svf_run(&d->f[0], d->a, pi_svf_g(90.f + 160.f * tone, sr), 1.1f, NULL, NULL) * 4.f * d->env[0];
                L = R = y;
                break;
            }
            default: { /* VOID: far below the key, two sines beating */
                float f = fmaxf(20.f, root * 0.125f);
                L = fsin(d->ph[0]) * 0.5f;
                R = fsin(d->ph[1]) * 0.5f;
                d->ph[0] += f / sr, d->ph[1] += f * (1.f + 0.002f + 0.01f * tone) / sr;
                for (int k = 0; k < 2; k++) d->ph[k] -= floorf(d->ph[k]);
                break;
            }
            }
            float mid = 0.5f * (L + R), side = 0.5f * (L - R) * width;
            out[2 * i] += (mid + side) * level;
            out[2 * i + 1] += (mid - side) * level;
        }
    }
}

/* ---- tape, delay, reverb ------------------------------------------------------------------- */
static const int RV_LEN[RV_LINES] = {1557, 1617, 1491, 1422, 1277, 1356, 1188, 1116};
static const int AP_LEN[4] = {142, 107, 379, 277};

/* What the lines keep each time round, and how much shimmer goes back in: the less they lose (1 - g^2 of
 * their power), the less they can take before it comes back louder than it went, for ever. The limit only
 * bites on a long decay in a small room. */
static void reverb_set(drone *m, float size, float t60, float shim) {
    float kept = 0.f;
    m->rv_size = size, m->rv_t60 = t60, m->rv_shim = shim;
    for (int i = 0; i < RV_LINES; i++) {
        float len = (float)RV_LEN[i] * size * m->sr / 48000.f;
        m->rv_g[i] = powf(10.f, -3.f * len / (t60 * m->sr));
        kept += m->rv_g[i] * m->rv_g[i] / RV_LINES;
    }
    m->sh_fb = fminf(shim * 0.6f, 8.f * (1.f - kept));
}

static void reverb_run(drone *m, float in_l, float in_r, float *l, float *r) {
    const float size = 0.5f + 2.f * m->p[drone_REVERB];
    const float t60 = m->p[drone_REVERB + 1];
    const float damp = 1.f - 0.9f * m->p[drone_REVERB + 2];
    const float shim = m->p[drone_REVERB + 3];
    if (size != m->rv_size || t60 != m->rv_t60 || shim != m->rv_shim) reverb_set(m, size, t60, shim);
    float x = 0.5f * (in_l + in_r) + m->sh_fb * m->sh_out;
    for (int a = 0; a < 4; a++) { /* diffuse what comes in */
        float *b = m->ap[a];
        int len = AP_LEN[a], w = m->ap_w[a];
        float d = b[w];
        float y = -0.6f * x + d;
        b[w] = x + 0.6f * y;
        m->ap_w[a] = (w + 1) % len;
        x = y;
    }
    float out[RV_LINES];
    m->rv_mph += 0.3f / m->sr;
    if (m->rv_mph >= 1.f) m->rv_mph -= 1.f;
    for (int i = 0; i < RV_LINES; i++) {
        float len = (float)RV_LEN[i] * size * m->sr / 48000.f;
        if (i == 0 || i == 3) len += 6.f * fsin(m->rv_mph + 0.25f * i); /* a little movement: no ringing */
        if (len > RV_MAX - 2) len = RV_MAX - 2;
        float rp = (float)m->rv_w[i] - len;
        while (rp < 0.f) rp += RV_MAX;
        int i0 = (int)rp;
        float fr = rp - (float)i0;
        float a = m->rv[i][i0 & (RV_MAX - 1)], b = m->rv[i][(i0 + 1) & (RV_MAX - 1)];
        out[i] = a + (b - a) * fr;
    }
    /* mix by a Hadamard: every line feeds every other, nothing lost */
    float h[RV_LINES];
    for (int i = 0; i < RV_LINES; i++) h[i] = out[i];
    for (int len = 1; len < RV_LINES; len <<= 1)
        for (int i = 0; i < RV_LINES; i += 2 * len)
            for (int j = i; j < i + len; j++) {
                float u = h[j], v = h[j + len];
                h[j] = u + v, h[j + len] = u - v;
            }
    for (int i = 0; i < RV_LINES; i++) {
        float y = h[i] * 0.35355f * m->rv_g[i]; /* 1/sqrt(8) keeps the mix lossless */
        m->rv_lp[i] += (y - m->rv_lp[i]) * damp;
        m->rv[i][m->rv_w[i]] = m->rv_lp[i] + x * ((i & 1) ? -0.5f : 0.5f);
        m->rv_w[i] = (m->rv_w[i] + 1) & (RV_MAX - 1);
    }
    *l = (out[0] - out[2] + out[4] - out[6]) * 0.5f;
    *r = (out[1] - out[3] + out[5] - out[7]) * 0.5f;
    if (shim > 0.f) { /* an octave up of what rings, fed back in: two heads, crossfaded */
        float in = 0.5f * (*l + *r);
        m->sh_dc += (in - m->sh_dc) * (130.f / m->sr); /* not what's under 20 Hz: an octave up from nothing is nothing */
        m->sh[m->sh_w] = in - m->sh_dc;
        m->sh_ph += 1.f / (SH_N / 2);
        if (m->sh_ph >= 1.f) m->sh_ph -= 1.f;
        float y = 0.f;
        for (int k = 0; k < 2; k++) {
            float ph = m->sh_ph + 0.5f * k;
            ph -= floorf(ph);
            float d = (1.f - ph) * (SH_N / 2) + 2.f;
            float rp = (float)m->sh_w - d;
            while (rp < 0.f) rp += SH_N;
            int i0 = (int)rp;
            float fr = rp - i0;
            float s = m->sh[i0 & (SH_N - 1)] + (m->sh[(i0 + 1) & (SH_N - 1)] - m->sh[i0 & (SH_N - 1)]) * fr;
            float w = fsin(ph * 0.5f);
            y += s * w * w;
        }
        m->sh_w = (m->sh_w + 1) & (SH_N - 1);
        m->sh_out = y;
    } else {
        m->sh_out = 0.f;
    }
}
static void post_run(drone *m, float *io, const float *dry, const float *beds, int n) {
    const float drive = m->p[drone_TAPE], wow = m->p[drone_TAPE + 1];
    const float *dq = m->p + drone_DELAY;
    int sync = (int)(dq[1] + 0.5f);
    float dms = dq[0];
    if (sync > 0 && sync < PI_DIVISION_COUNT) {
        float bpm = m->ctx && m->ctx->bpm > 0.f ? m->ctx->bpm : 120.f;
        dms = 60000.f / bpm * pi_division_beats[sync];
    }
    float target = clampf(dms * 0.001f * m->sr, 1.f, (float)(m->dl_n - 4));
    const float fb = dq[2], dtone = pi_svf_g(800.f + 12000.f * dq[3], m->sr) / (1.f + pi_svf_g(800.f + 12000.f * dq[3], m->sr));
    const float dmix = dq[4], rmix = m->p[drone_REVERB + 4], space = m->p[drone_BEDS];
    const float gain = 1.f + 3.f * drive;
    for (int i = 0; i < n; i++) {
        float l = dry[2 * i], r = dry[2 * i + 1];
        if (drive > 0.f) l = pi_soft(l * gain) / sqrtf(gain), r = pi_soft(r * gain) / sqrtf(gain);
        if (wow > 0.f) { /* a slow wow and a quick flutter, the two sides apart */
            float y[2] = {l, r};
            for (int c = 0; c < 2; c++) {
                float *b = m->wow + c * 1024;
                b[m->wow_w] = y[c];
                float d = 0.002f * m->sr + wow * m->sr * (0.0015f * fsin(m->wow_ph[c]) + 0.0002f * fsin(m->wow_ph[c] * 11.f));
                float rp = (float)m->wow_w - d;
                while (rp < 0.f) rp += 1024.f;
                int i0 = (int)rp;
                float fr = rp - i0;
                y[c] = b[i0 & 1023] + (b[(i0 + 1) & 1023] - b[i0 & 1023]) * fr;
                m->wow_ph[c] += (0.55f + 0.07f * c) / m->sr;
                if (m->wow_ph[c] >= 1.f) m->wow_ph[c] -= 1.f;
            }
            m->wow_w = (m->wow_w + 1) & 1023;
            l = y[0], r = y[1];
        }
        l += beds[2 * i], r += beds[2 * i + 1];
        if (dmix > 0.f) { /* the delay: each side feeds the other */
            m->dl_time += (target - m->dl_time) * 0.0005f;
            float rp = (float)m->dl_w - m->dl_time;
            while (rp < 0.f) rp += m->dl_n;
            if (rp >= m->dl_n) rp = 0.f; /* a hair under 0 rounds up to the very end */
            int i0 = (int)rp;
            float fr = rp - i0;
            int i1 = i0 + 1 < m->dl_n ? i0 + 1 : 0;
            float el = m->dl[0][i0] + (m->dl[0][i1] - m->dl[0][i0]) * fr;
            float er = m->dl[1][i0] + (m->dl[1][i1] - m->dl[1][i0]) * fr;
            m->dl_lp[0] += (er - m->dl_lp[0]) * dtone;
            m->dl_lp[1] += (el - m->dl_lp[1]) * dtone;
            m->dl[0][m->dl_w] = l + fb * m->dl_lp[0];
            m->dl[1][m->dl_w] = r + fb * m->dl_lp[1];
            m->dl_w = m->dl_w + 1 < m->dl_n ? m->dl_w + 1 : 0;
            float dg = pi_dry_gain(dmix);
            l = l * dg + el * dmix;
            r = r * dg + er * dmix;
        }
        float wl, wr;
        float send = rmix > 0.f || space > 0.f ? 1.f : 0.f;
        if (send > 0.f) {
            reverb_run(m, l * rmix + beds[2 * i] * space, r * rmix + beds[2 * i + 1] * space, &wl, &wr);
            float dg = pi_dry_gain(rmix);
            l = l * dg + wl;
            r = r * dg + wr;
        }
        io[2 * i] += l;
        io[2 * i + 1] += r;
        m->outpk = fmaxf(m->outpk, fmaxf(fabsf(l), fabsf(r)));
    }
}

/* ---- the voices ----------------------------------------------------------------------------- */
static void drone_start(drone *m, int i, int fresh) {
    m->newest = i;
    m->bed_note = m->poly.v[i].note;
    if (!fresh) return;
    dvoice *v = &m->v[i];
    for (int s = 0; s < NSRC; s++) {
        srcst *st = &v->s[s];
        float *ring = st->ring;
        memset(st, 0, sizeof(*st));
        st->ring = ring;
        for (int c = 0; c < 3; c++) st->ph[c] = urand(&m->rng), st->part[c] = urand(&m->rng);
        st->play[0] = st->play[1] = 0.0;
    }
    memset(v->comb, 0, sizeof(float) * 2 * COMB);
    memset(v->lp, 0, sizeof(v->lp));
}

static void drone_process(void *self, float *io, int frames) {
    drone *m = (drone *)self;
    PI_POLY_ENV(drone, m, env);
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) /* a streamed block is good for one call only */
        for (int s = 0; s < NSRC; s++) {
            srcst *st = &m->v[vi].s[s];
            for (int c = 0; c < 2; c++) pi_reader_begin(&st->rd[c]), pi_reader_begin(&st->fade[c]);
            for (int k = 0; k < GRAINS; k++) pi_reader_begin(&st->g[k].rd);
        }
    int busy = 0; /* a voice sounding, or a bed up: beds play with no keys held */
    for (int vi = 0; vi < PI_POLY_VOICES && !busy; vi++) busy = !pi_voice_idle(&m->poly.v[vi]);
    for (int b = 0; b < NBED && !busy; b++) busy = m->p[drone_BED + 2 * b] > 0.f;
    if (!busy && m->hush >= (int)m->sr) { /* silent, its tails rung out: skip the effects too */
        m->show[0] = 0.f;
        return;
    }
    m->outpk = 0.f;
    const float level = PI_POLY_LEVEL(drone, m) * 0.5f;
    float loud = 0.f;
    for (int at = 0; at < frames; at += CR) {
        const int n = frames - at < CR ? frames - at : CR;
        m->lfo[0] = lfo_step(m, 0, n);
        m->lfo[1] = lfo_step(m, 1, n);
        memset(m->buf, 0, sizeof(float) * 2 * n);
        const float swell = 1.f - clampf(0.5f * (m->lfo[0] + 1.f) * m->p[drone_LFO + LP_SWELL] +
                                         0.5f * (m->lfo[1] + 1.f) * m->p[drone_LFO + LP_N + LP_SWELL], 0.f, 1.f);
        for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
            pi_voice *pv = &m->poly.v[vi];
            if (pi_voice_idle(pv)) continue;
            dvoice *v = &m->v[vi];
            const float note = pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(drone, m), n) + 2.f * lfo_sum(m, LP_PITCH);
            srcnow src[NSRC];
            for (int s = 0; s < NSRC; s++) src_setup(m, s, note, &src[s]);
            const float cmix = m->p[drone_COMB];
            const float chz = pi_note_hz(note + m->p[drone_COMB + 1] + 12.f * lfo_sum(m, LP_COMB));
            const float cdel = clampf(m->sr / chz, 2.f, (float)COMB - 2.f), cfb = m->p[drone_COMB + 2];
            const float cut = clampf(m->p[drone_FILTER] * powf(2.f, 4.f * lfo_sum(m, LP_FILTER)), 30.f, m->sr * 0.45f);
            const float fg = pi_svf_g(cut, m->sr), fk = pi_svf_k(m->p[drone_FILTER + 1]);
            const int filtered = cut < 18000.f;
            for (int i = 0; i < n; i++) {
                float L = 0.f, R = 0.f;
                for (int s = 0; s < NSRC; s++) {
                    const srcnow *o = &src[s];
                    if (!o->on) continue;
                    float l, r;
                    if (o->mode == M_PLAY) {
                        src_play(m, &v->s[s], o, &l, &r);
                    } else {
                        float pl = 0.f, pr = 0.f;
                        if (!o->smp && !(o->mode == M_FREEZE && v->s[s].filled >= RING)) src_play(m, &v->s[s], o, &pl, &pr);
                        src_grains(m, &v->s[s], o, 0.5f * (pl + pr), &l, &r);
                    }
                    L += l * o->level;
                    R += r * o->level;
                }
                if (cmix > 0.f) { /* the comb: rings at the note */
                    float y[2] = {L, R};
                    for (int c = 0; c < 2; c++) {
                        float *b = v->comb + c * COMB;
                        float rp = (float)v->comb_w - cdel;
                        if (rp < 0.f) rp += COMB;
                        int i0 = (int)rp;
                        float fr = rp - i0;
                        float d = b[i0 & (COMB - 1)] + (b[(i0 + 1) & (COMB - 1)] - b[i0 & (COMB - 1)]) * fr;
                        b[v->comb_w] = pi_soft(y[c] + cfb * d);
                        y[c] += (d - y[c]) * cmix;
                    }
                    v->comb_w = (v->comb_w + 1) & (COMB - 1);
                    L = y[0], R = y[1];
                }
                if (filtered) {
                    L = pi_svf_run(&v->lp[0], L, fg, fk, NULL, NULL);
                    R = pi_svf_run(&v->lp[1], R, fg, fk, NULL, NULL);
                }
                float e = pi_voice_adsr(pv, &env) * pv->vel * level * swell;
                m->buf[2 * i] += L * e;
                m->buf[2 * i + 1] += R * e;
                if (e > loud) loud = e;
            }
            if (vi == m->newest) {
                int fs = -1;
                for (int s = 0; s < NSRC; s++)
                    if (src[s].on && src[s].mode == M_FREEZE && !src[s].smp) fs = s;
                m->show[3] = fs >= 0 ? (float)v->s[fs].filled / RING : 0.f;
            }
        }
        beds_run(m, m->beds, n);
        post_run(m, io + 2 * at, m->buf, m->beds, n);
    }
    m->show[0] = fminf(1.f, loud * 2.f);
    m->show[1] = m->lfo[0], m->show[2] = m->lfo[1];
    m->hush = busy || m->outpk > 1e-5f ? 0 : m->hush + frames;
}

static int drone_load(void *self, int which, const float *data, int stream, int n, float rate, int root) {
    drone *m = (drone *)self;
    float *d = NULL;
    if (n < 64) return -1;
    if (data) { /* else a stream of the host's: nothing to copy */
        d = (float *)malloc(sizeof(float) * (size_t)n);
        if (!d) return -1;
        memcpy(d, data, sizeof(float) * (size_t)n);
    }
    free(m->smp[which].data);
    m->smp[which].data = d;
    m->smp[which].stream = stream;
    m->smp[which].frames = n;
    m->smp[which].root = root;
    m->smp[which].sr = rate > 0.f ? rate : m->sr;
    for (int i = 0; i < PI_POLY_VOICES; i++) /* heads back to the start: the old ones may be past the end */
        for (int s = 0; s < NSRC; s++) m->v[i].s[s].play[0] = m->v[i].s[s].play[1] = 0.0, memset(m->v[i].s[s].g, 0, sizeof(m->v[i].s[s].g));
    return 0;
}
static float drone_readout(void *self, int what) {
    drone *m = (drone *)self;
    if (what >= 0 && what < 4) return m->show[what];
    if (what >= 10 && what < 10 + NSAMP) return SMP_ON(&m->smp[what - 10]) ? m->smp[what - 10].frames / m->smp[what - 10].sr : 0.f;
    return 0.f;
}
static void drone_destroy(void *self) {
    drone *m = (drone *)self;
    if (!m) return;
    free(m->rings);
    free(m->combs);
    free(m->wow);
    free(m->dl[0]);
    for (int i = 0; i < RV_LINES; i++) free(m->rv[i]);
    free(m->sh);
    for (int i = 0; i < 4; i++) free(m->ap[i]);
    for (int i = 0; i < NSAMP; i++) free(m->smp[i].data);
    free(m);
}
static void drone_clear(drone *m) {
    memset(m->rings, 0, sizeof(float) * (size_t)PI_POLY_VOICES * NSRC * RING);
    memset(m->combs, 0, sizeof(float) * (size_t)PI_POLY_VOICES * 2 * COMB);
    memset(m->wow, 0, sizeof(float) * 2 * 1024);
    memset(m->dl[0], 0, sizeof(float) * 2 * (size_t)m->dl_n);
    for (int i = 0; i < RV_LINES; i++) memset(m->rv[i], 0, sizeof(float) * RV_MAX), m->rv_w[i] = 0, m->rv_lp[i] = 0.f;
    memset(m->sh, 0, sizeof(float) * SH_N);
    for (int i = 0; i < 4; i++) memset(m->ap[i], 0, sizeof(float) * AP_LEN[i]), m->ap_w[i] = 0;
    memset(m->bd, 0, sizeof(m->bd));
    m->dl_lp[0] = m->dl_lp[1] = 0.f;
    m->sh_out = 0.f;
    for (int i = 0; i < PI_POLY_VOICES; i++)
        for (int s = 0; s < NSRC; s++) {
            float *ring = m->v[i].s[s].ring;
            memset(&m->v[i].s[s], 0, sizeof(srcst));
            m->v[i].s[s].ring = ring;
        }
    m->lfo_ph[0] = m->lfo_ph[1] = 0.f;
}
static void *drone_create(const pi_ctx *ctx) {
    drone *m = (drone *)calloc(1, sizeof(drone));
    if (!m) return NULL;
    m->ctx = ctx;
    m->sr = ctx->sample_rate;
    for (int i = 0; i < drone_COUNT; i++) m->p[i] = drone_params[i].def;
    m->rng = 0x6d2b79f5u;
    m->bed_note = 48;
    for (int i = 0; i < NSAMP; i++) m->smp[i].stream = -1;
    m->rings = (float *)malloc(sizeof(float) * (size_t)PI_POLY_VOICES * NSRC * RING);
    m->combs = (float *)malloc(sizeof(float) * (size_t)PI_POLY_VOICES * 2 * COMB);
    m->wow = (float *)malloc(sizeof(float) * 2 * 1024);
    m->dl_n = (int)(2.05f * m->sr) + 8;
    m->dl[0] = (float *)malloc(sizeof(float) * 2 * (size_t)m->dl_n);
    m->dl[1] = m->dl[0] ? m->dl[0] + m->dl_n : NULL;
    int ok = m->rings && m->combs && m->wow && m->dl[0];
    for (int i = 0; i < RV_LINES; i++) ok = (m->rv[i] = (float *)malloc(sizeof(float) * RV_MAX)) && ok;
    ok = (m->sh = (float *)malloc(sizeof(float) * SH_N)) && ok;
    for (int i = 0; i < 4; i++) ok = (m->ap[i] = (float *)malloc(sizeof(float) * AP_LEN[i])) && ok;
    if (!ok) {
        drone_destroy(m);
        return NULL;
    }
    for (int i = 0; i < PI_POLY_VOICES; i++) {
        for (int s = 0; s < NSRC; s++) m->v[i].s[s].ring = m->rings + ((size_t)i * NSRC + s) * RING;
        m->v[i].comb = m->combs + (size_t)i * 2 * COMB;
    }
    m->dl_time = 0.5f * m->sr;
    drone_clear(m);
    pi_poly_init(&m->poly, m->sr);
    return m;
}
static void drone_reset(void *self) {
    drone *m = (drone *)self;
    pi_poly_reset(&m->poly);
    drone_clear(m);
}
static void drone_set_param(void *self, int i, float v) {
    if (i >= 0 && i < drone_COUNT) ((drone *)self)->p[i] = v;
}
static void drone_event(void *self, const pi_event *ev) {
    drone *m = (drone *)self;
    int fresh = 0;
    int i = pi_poly_event_mode(&m->poly, ev, PI_POLY_GLIDE(drone, m), (int)(m->p[drone_COUNT - 1] + 0.5f), &fresh);
    if (i >= 0) drone_start(m, i, fresh);
}
const pi_desc pi_drone = {"drone", "Drone", drone_COUNT, drone_params, drone_create, drone_destroy, drone_reset,
                          drone_set_param, drone_process, drone_event, drone_readout, drone_load, NSAMP};
