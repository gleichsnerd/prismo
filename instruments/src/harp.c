/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* harp.c -- the harp
 *
 * Gut strings plucked by the fingers over a light soundboard. Each voice is
 * a string: a delay line as long as the note's period with a gentle loss at
 * each pass, plucked with a soft shaped pulse. TONE is where and how it's
 * plucked (soft and round with the flesh of the finger, bright and close to
 * the soundboard with the nail). DECAY is how long a string rings. BODY is
 * the soundboard's warmth.
 *
 * SHIMMER is the strings that weren't plucked ringing along: a small bank
 * tuned to the open fifths and octaves of each note picks up what it hears.
 * RUN plays a glissando into every note: the strings below it in a
 * pentatonic sweep, up to eight of them, quick as a hand dragged across.
 *
 * ACTION is the hands themselves: the finger leaving the string with a soft
 * snap (a fleshy thud for a round TONE, a nail's click for a bright one),
 * and the palm landing on a string to stop it when a note is let go.
 *
 * readouts: 0 the last note plucked, 1 its level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define HP_LEN 4096
#define HP_RUN 8
#define HP_SYM 3
enum { harp_TONE, harp_DECAY, harp_BODY, harp_SHIMMER, harp_RUN, harp_ACTION, harp_LEVEL, harp_A, harp_D, harp_S, harp_R,
       harp_GLIDE, harp_MODE, harp_COUNT };
static const pi_param_info harp_params[harp_COUNT] = {
    {"tone", "TONE", "", 0.f, 1.f, 0.4f, 0},
    {"decay", "DECAY", "s", 0.3f, 12.f, 4.f, PI_PARAM_LOG},
    {"body", "BODY", "", 0.f, 1.f, 0.5f, 0},
    {"shimmer", "SHIMMER", "", 0.f, 1.f, 0.3f, 0},
    {"run", "RUN", "", 0.f, 8.f, 0.f, PI_PARAM_STEPPED},
    {"action", "ACTION", "", 0.f, 1.f, 0.35f, 0},
    PI_POLY_PARAMS(0.5f, 8000.f, 1.f, 2500.f),
};
typedef struct {
    float line[HP_LEN];
    int w;
    float len, lp, loss;
} hp_string;
typedef struct {
    int note, left;   /* a glissando note waiting its turn */
    float vel;
} hp_pending;
typedef struct {
    const pi_ctx *ctx;
    float sr, p[harp_COUNT];
    pi_poly poly;
    hp_string s[PI_POLY_VOICES];
    hp_string sym[HP_SYM];   /* the strings that ring along */
    hp_pending run[PI_POLY_VOICES][HP_RUN + 1]; /* the sweep, then the note itself */
    int nrun[PI_POLY_VOICES];
    pi_svf body[2];
    float snap, palm;          /* the finger leaving a string; a palm stopping one */
    pi_svf snap_f, palm_f;
    int gate_was[PI_POLY_VOICES];
    uint32_t rng;
    float show[2];
} harp;

static void hp_clear(hp_string *s) { memset(s, 0, sizeof(*s)); }
static void harp_init(harp *m) {
    for (int i = 0; i < PI_POLY_VOICES; i++) hp_clear(&m->s[i]);
    for (int i = 0; i < HP_SYM; i++) hp_clear(&m->sym[i]);
    memset(m->run, 0, sizeof(m->run));
    memset(m->nrun, 0, sizeof(m->nrun));
    memset(m->body, 0, sizeof(m->body));
    m->snap = m->palm = 0.f;
    memset(&m->snap_f, 0, sizeof(m->snap_f));
    memset(&m->palm_f, 0, sizeof(m->palm_f));
    memset(m->gate_was, 0, sizeof(m->gate_was));
    m->rng = 0x4A2Bu;
    m->show[0] = -1.f;
    m->show[1] = 0.f;
}
/* pluck a string at `hz`: a soft pulse whose width follows TONE */
static void hp_pluck(harp *m, hp_string *s, float hz, float vel) {
    vel = clampf(vel * (1.f + 0.08f * pi_noise(&m->rng)), 0.02f, 1.f); /* no two fingers alike */
    float len = clampf(m->sr / hz - 0.5f, 4.f, (float)HP_LEN - 4.f);
    s->len = len;
    float decay = m->p[harp_DECAY];
    s->loss = powf(10.f, -3.f / (decay * hz)); /* -60 dB over DECAY at this pitch */
    float width = clampf(0.5f - 0.42f * m->p[harp_TONE] + 0.05f * pi_noise(&m->rng), 0.04f, 0.6f);
    int n = (int)len;
    for (int i = 0; i < n; i++) {
        float x = (float)i / (float)n;
        float shape = x < width ? x / width : (1.f - x) / (1.f - width); /* a triangle: the finger's shape */
        float add = (shape - 0.5f) * vel * 0.9f + 0.04f * m->p[harp_TONE] * vel * pi_noise(&m->rng);
        int at = (s->w - n + i + HP_LEN) & (HP_LEN - 1);
        s->line[at] += add;
    }
    m->snap = fmaxf(m->snap, vel);
}
static void harp_start(harp *m, int i, int fresh) {
    (void)fresh;
    pi_voice *v = &m->poly.v[i];
    int runs = (int)(m->p[harp_RUN] + 0.5f);
    m->nrun[i] = 0;
    if (runs > 0) { /* a sweep up a pentatonic into the note: the main pluck comes last */
        static const int penta[5] = {0, 2, 4, 7, 9};
        int notes[HP_RUN], k = 0, n = v->note - 1;
        while (k < runs && n > v->note - 24) {
            int pc = ((n - v->note) % 12 + 12) % 12;
            for (int j = 0; j < 5; j++)
                if (pc == penta[j]) {
                    notes[k++] = n;
                    break;
                }
            n--;
        }
        int step = (int)(0.035f * m->sr); /* about 28 strings a second */
        for (int j = 0; j < k; j++) {
            m->run[i][j].note = notes[k - 1 - j];
            m->run[i][j].left = 1 + j * step;
            m->run[i][j].vel = v->vel * (0.5f + 0.4f * (float)j / (float)(k > 1 ? k - 1 : 1));
        }
        m->run[i][k] = (hp_pending){v->note, 1 + k * step, v->vel}; /* the note itself, after the sweep */
        m->nrun[i] = k + 1;
        return;
    }
    hp_pluck(m, &m->s[i], pi_note_hz((float)v->note), v->vel);
    m->show[0] = (float)v->note;
}
static void harp_process(void *self, float *io, int frames) {
    harp *m = (harp *)self;
    PI_POLY_ENV(harp, m, env);
    const float amp = PI_POLY_LEVEL(harp, m) * 0.7f, shimmer = m->p[harp_SHIMMER], bodyamt = m->p[harp_BODY];
    const float bright = 0.25f + 0.55f * m->p[harp_TONE];
    const float g1 = pi_svf_g(220.f, m->sr), g2 = pi_svf_g(900.f, m->sr), bk = pi_svf_k(0.55f);
    float loud = 0.f;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) { /* a note let go: the palm comes down on it */
        int g = !pi_voice_idle(&m->poly.v[vi]) && m->poly.v[vi].gate;
        if (!g && m->gate_was[vi]) m->palm = fmaxf(m->palm, 0.6f);
        m->gate_was[vi] = g;
    }
    const float action = m->p[harp_ACTION];
    const float snap_g = pi_svf_g(900.f + 2800.f * m->p[harp_TONE], m->sr), snap_k = pi_svf_k(0.5f);
    const float palm_g = pi_svf_g(260.f, m->sr), palm_k = pi_svf_k(0.4f);
    const float snap_fall = expf(-1.f / ((0.006f - 0.003f * m->p[harp_TONE]) * m->sr));
    const float palm_fall = expf(-1.f / (0.012f * m->sr));
    /* the sympathetic strings follow the newest note: its fifth and two octaves */
    int newest = -1;
    uint32_t born = 0;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++)
        if (!pi_voice_idle(&m->poly.v[vi]) && m->poly.v[vi].born >= born) {
            born = m->poly.v[vi].born;
            newest = vi;
        }
    if (newest >= 0) {
        float base = (float)m->poly.v[newest].note;
        static const float iv[HP_SYM] = {7.f, 12.f, 19.f};
        for (int k = 0; k < HP_SYM; k++) {
            float hz = pi_note_hz(base + iv[k]);
            m->sym[k].len = clampf(m->sr / hz - 0.5f, 4.f, (float)HP_LEN - 4.f);
            m->sym[k].loss = powf(10.f, -3.f / (2.5f * hz));
        }
    }
    for (int i = 0; i < frames; i++) {
        float mix = 0.f;
        for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
            pi_voice *v = &m->poly.v[vi];
            if (pi_voice_idle(v)) continue;
            for (int j = 0; j < m->nrun[vi]; j++) { /* the glissando's strings, each on time */
                hp_pending *r = &m->run[vi][j];
                if (r->left > 0 && --r->left == 0) {
                    hp_pluck(m, &m->s[vi], pi_note_hz((float)r->note), r->vel);
                    m->show[0] = (float)r->note;
                }
            }
            hp_string *s = &m->s[vi];
            if (s->len < 4.f) continue;
            float e = pi_voice_adsr(v, &env);
            float rp = (float)s->w - s->len;
            if (rp < 0.f) rp += HP_LEN;
            int i0 = (int)rp;
            float fr = rp - (float)i0;
            float back = s->line[i0 & (HP_LEN - 1)] * (1.f - fr) + s->line[(i0 + 1) & (HP_LEN - 1)] * fr;
            s->lp += (back - s->lp) * bright; /* the string loses its top first */
            float y = s->lp * s->loss;
            s->line[s->w] = y;
            s->w = (s->w + 1) & (HP_LEN - 1);
            mix += y * e;
        }
        float sy = 0.f;
        if (shimmer > 0.f)
            for (int k = 0; k < HP_SYM; k++) {
                hp_string *s = &m->sym[k];
                if (s->len < 4.f) continue;
                float rp = (float)s->w - s->len;
                if (rp < 0.f) rp += HP_LEN;
                int i0 = (int)rp;
                float fr = rp - (float)i0;
                float back = s->line[i0 & (HP_LEN - 1)] * (1.f - fr) + s->line[(i0 + 1) & (HP_LEN - 1)] * fr;
                s->lp += (back - s->lp) * 0.5f;
                float y = s->lp * s->loss + mix * 0.04f * shimmer; /* it hears the plucked strings */
                s->line[s->w] = y;
                s->w = (s->w + 1) & (HP_LEN - 1);
                sy += y;
            }
        float x = mix + sy * shimmer;
        if (m->snap + m->palm > 1e-5f) { /* the hands */
            float a, b;
            pi_svf_run(&m->snap_f, pi_noise(&m->rng) * m->snap, snap_g, snap_k, &a, NULL);
            pi_svf_run(&m->palm_f, pi_noise(&m->rng) * m->palm, palm_g, palm_k, &b, NULL);
            x += action * (0.35f * a + 1.2f * b);
            m->snap *= snap_fall;
            m->palm *= palm_fall;
            if (m->snap + m->palm <= 1e-5f) m->snap = m->palm = 0.f;
        }
        float b1, b2;
        pi_svf_run(&m->body[0], x, g1, bk, &b1, NULL);
        pi_svf_run(&m->body[1], x, g2, bk, &b2, NULL);
        float out = (x + bodyamt * (0.8f * b1 + 0.5f * b2)) * amp;
        io[2 * i] += out;
        io[2 * i + 1] += out;
        if (fabsf(out) > loud) loud = fabsf(out);
    }
    m->show[1] = fminf(1.f, loud * 3.f);
}
static float harp_readout(void *self, int what) {
    harp *m = (harp *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(harp, "harp", "Harp")
