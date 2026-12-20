/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* kit.c -- the public API's lifetime and rendering: the sequencer's hits placed to the
 * frame, every pad's voices and strip (filter, drive, level, pan, sends), and the outputs. */
#include "internal.h"

#include <stdlib.h>
#include <string.h>

#define STR2(x) #x
#define STR(x) STR2(x)
#define MAX_HITS 1024

const char *prismo_kit_version(void) {
    return STR(PRISMO_KIT_VERSION_MAJOR) "." STR(PRISMO_KIT_VERSION_MINOR) "." STR(PRISMO_KIT_VERSION_PATCH);
}

prismo_kit *prismo_kit_new(float sample_rate, int max_block) {
    if (!(sample_rate > 0.f) || sample_rate > 4e6f || max_block <= 0) return NULL;
    prismo_kit *k = (prismo_kit *)calloc(1, sizeof *k);
    if (!k) return NULL;
    k->rate = sample_rate;
    k->max_block = max_block;
    k->patterns = (pattern *)calloc(PRISMO_KIT_PATTERNS, sizeof(pattern));
    k->pad_buf = (float *)calloc((size_t)max_block * 2, sizeof(float));
    k->main_buf = (float *)calloc((size_t)max_block * 2, sizeof(float));
    for (int s = 0; s < PRISMO_KIT_SENDS; s++) k->send_buf[s] = (float *)calloc((size_t)max_block * 2, sizeof(float));
    if (!k->patterns || !k->pad_buf || !k->main_buf || !k->send_buf[0] || !k->send_buf[1]) {
        prismo_kit_free(k);
        return NULL;
    }
    params_kit_defaults(k->kp);
    for (int i = 0; i < PRISMO_KIT_PADS; i++) pad_init(k, i);
    k->seed = 0x13579BDFu;
    seq_init(k);
    prismo_kit_reset(k);
    return k;
}

void prismo_kit_free(prismo_kit *k) {
    if (!k) return;
    for (int i = 0; i < PRISMO_KIT_PADS; i++) pad_free(&k->pads[i]);
    free(k->patterns);
    free(k->pad_buf);
    free(k->main_buf);
    for (int s = 0; s < PRISMO_KIT_SENDS; s++) free(k->send_buf[s]);
    free(k);
}

/* where a pad's level, pan and sends are headed now */
static void strip_targets(const pad *p, int any_solo, float *gl, float *gr, float *ga, float *gb) {
    float g = db_to_gain(p->p[PP_LEVEL] <= -59.9f ? -200.f : p->p[PP_LEVEL]);
    if (p->p[PP_MUTE] >= 0.5f || (any_solo && p->p[PP_SOLO] < 0.5f)) g = 0.f;
    float pan = p->p[PP_PAN];
    *gl = g * (pan > 0.f ? 1.f - pan : 1.f);
    *gr = g * (pan < 0.f ? 1.f + pan : 1.f);
    *ga = g * p->p[PP_SEND_A];
    *gb = g * p->p[PP_SEND_B];
}

void prismo_kit_reset(prismo_kit *k) {
    if (!k) return;
    int any_solo = 0;
    for (int i = 0; i < PRISMO_KIT_PADS; i++) any_solo |= k->pads[i].p[PP_SOLO] >= 0.5f;
    for (int i = 0; i < PRISMO_KIT_PADS; i++) {
        pad *p = &k->pads[i];
        for (int v = 0; v < SYNTH_VOICES; v++) p->v[v].active = 0;
        if (p->smp) prismo_sampler_reset(p->smp);
        memset(p->z1, 0, sizeof p->z1);
        memset(p->z2, 0, sizeof p->z2);
        p->cut_s = p->p[PP_CUTOFF];
        strip_targets(p, any_solo, &p->gl, &p->gr, &p->ga, &p->gb);
        p->hit_vel = 0.f;
    }
    k->playing = 0;
    k->pos = 0.0;
    k->cycle = 0;
    k->prev_valid = 0;
    k->queued = -1;
    k->volume_g = db_to_gain(k->kp[KP_VOLUME] <= -59.9f ? -200.f : k->kp[KP_VOLUME]);
    k->peak = 0.f;
}

/* ---- one stretch of frames with no hit inside it ---- */

/* a soft clip: tanh, near enough (a Pade approximant, exact at 0 and flat past 3) */
static inline float soft(float x) {
    if (x > 3.f) return 1.f;
    if (x < -3.f) return -1.f;
    float x2 = x * x;
    return x * (27.f + x2) / (27.f + 9.f * x2);
}
static inline float drive(float x, float g, float norm) { return soft(x * g) * norm; }

/* render `n` frames of every pad into the chunk buffers at frame `at`, and the stems into
 * o->pads at `base + at` */
static void render_span(prismo_kit *k, const prismo_kit_outputs *o, int base, int at, int n) {
    int any_solo = 0;
    for (int i = 0; i < PRISMO_KIT_PADS; i++) any_solo |= k->pads[i].p[PP_SOLO] >= 0.5f;
    const float ks = 1.f - expf(-(float)CTRL / (0.01f * k->rate));
    for (int i = 0; i < PRISMO_KIT_PADS; i++) {
        pad *p = &k->pads[i];
        float *stem = o && o->pads[i] ? o->pads[i] + 2 * (size_t)(base + at) : NULL;
        float tl, tr, ta, tb;
        strip_targets(p, any_solo, &tl, &tr, &ta, &tb);
        if (pad_voices(k, i) == 0) { /* nothing sounding: skip the work, keep the strip current */
            if (stem) memset(stem, 0, sizeof(float) * 2 * (size_t)n);
            p->gl = tl, p->gr = tr, p->ga = ta, p->gb = tb;
            p->cut_s = p->p[PP_CUTOFF];
            memset(p->z1, 0, sizeof p->z1);
            memset(p->z2, 0, sizeof p->z2);
            continue;
        }
        float *buf = k->pad_buf;
        memset(buf, 0, sizeof(float) * 2 * (size_t)n);
        for (int v = 0; v < SYNTH_VOICES; v++)
            if (p->v[v].active) synth_render(&p->v[v], buf, n, k->rate);
        if (p->smp) prismo_sampler_render_add(p->smp, buf, n);

        int ftype = (int)p->p[PP_FILTER];
        float dg = p->p[PP_DRIVE] > 0.f ? db_to_gain(p->p[PP_DRIVE]) : 0.f, dn = dg > 0.f ? 1.f / soft(dg) : 0.f;
        for (int s = 0; s < n; s += CTRL) {
            int m = n - s < CTRL ? n - s : CTRL;
            p->cut_s += (p->p[PP_CUTOFF] - p->cut_s) * ks;
            svf_coef c;
            if (ftype != PF_OFF) c = svf_make(p->cut_s, k->rate, p->p[PP_RESONANCE]);
            float l0 = p->gl, r0 = p->gr, a0 = p->ga, b0 = p->gb;
            float dl = (tl - l0) / m, dr = (tr - r0) / m, da = (ta - a0) / m, db = (tb - b0) / m;
            for (int j = s; j < s + m; j++) {
                float x[2] = {buf[2 * j], buf[2 * j + 1]};
                for (int ch = 0; ch < 2; ch++) {
                    if (ftype != PF_OFF) {
                        float band, high, low = svf_run(&c, &p->z1[ch], &p->z2[ch], x[ch], &band, &high);
                        x[ch] = ftype == PF_LOW ? low : ftype == PF_HIGH ? high : band;
                    }
                    if (dg > 0.f) x[ch] = drive(x[ch], dg, dn);
                }
                int f = j - s + 1;
                float gl = l0 + dl * f, gr = r0 + dr * f, ga = a0 + da * f, gb = b0 + db * f;
                float yl = x[0] * gl, yr = x[1] * gr;
                float *mb = k->main_buf + 2 * (size_t)(at + j);
                mb[0] += yl, mb[1] += yr;
                float *sa = k->send_buf[0] + 2 * (size_t)(at + j), *sb = k->send_buf[1] + 2 * (size_t)(at + j);
                sa[0] += x[0] * ga, sa[1] += x[1] * ga;
                sb[0] += x[0] * gb, sb[1] += x[1] * gb;
                if (stem) stem[2 * j] = yl, stem[2 * j + 1] = yr;
            }
            p->gl = tl, p->gr = tr, p->ga = ta, p->gb = tb;
        }
    }
}

/* one chunk of at most max_block frames: the sequencer's hits placed to the frame */
static void render_chunk(prismo_kit *k, const prismo_kit_outputs *o, int base, int n) {
    memset(k->main_buf, 0, sizeof(float) * 2 * (size_t)n);
    for (int s = 0; s < PRISMO_KIT_SENDS; s++) memset(k->send_buf[s], 0, sizeof(float) * 2 * (size_t)n);
    int at = 0;
    while (at < n) {
        if (!k->playing) {
            render_span(k, o, base, at, n - at);
            k->clock += (uint64_t)(n - at);
            break;
        }
        double bpf = k->kp[KP_TEMPO] / 60.0 / k->rate; /* beats per frame */
        double len = seq_cycle_beats(k, k->cur);
        int to_end = (int)ceil((len - k->pos) / bpf - 1e-6);
        if (to_end < 1) to_end = 1;
        int m = n - at < to_end ? n - at : to_end;
        /* frame j sounds at pos + j * bpf; a hit lands on the first frame at or after it
         * (give or take a millionth of a frame, so rounding never moves a hit a whole frame).
         * The window holds exactly the hits that land on frames 0 .. m-1. */
        const double eps = 1e-6 * bpf;
        hit hits[MAX_HITS];
        int h = seq_hits(k, k->pos - bpf + eps, k->pos + (m - 1) * bpf + eps, hits, MAX_HITS);
        int done = 0;
        for (int i = 0; i < h; i++) {
            int j = (int)ceil((hits[i].at - k->pos) / bpf - 1e-6);
            j = clampi(j, 0, m - 1);
            if (j > done) {
                render_span(k, o, base, at + done, j - done);
                k->clock += (uint64_t)(j - done);
                done = j;
            }
            pad_hit(k, hits[i].pad, hits[i].vel);
        }
        if (m > done) {
            render_span(k, o, base, at + done, m - done);
            k->clock += (uint64_t)(m - done);
        }
        k->pos += m * bpf;
        at += m;
        if (m == to_end) seq_wrap(k);
    }
}

static void render(prismo_kit *k, const prismo_kit_outputs *o, float *main, int add, int frames) {
    if (!k || frames <= 0) return;
    k->peak = 0.f;
    for (int base = 0; base < frames; base += k->max_block) {
        int n = frames - base < k->max_block ? frames - base : k->max_block;
        render_chunk(k, o, base, n);
        float g1 = db_to_gain(k->kp[KP_VOLUME] <= -59.9f ? -200.f : k->kp[KP_VOLUME]), g0 = k->volume_g;
        float *out = main ? main + 2 * (size_t)base : NULL;
        for (int i = 0; i < n; i++) {
            float g = g0 + (g1 - g0) * (float)(i + 1) / (float)n;
            float l = k->main_buf[2 * i] * g, r = k->main_buf[2 * i + 1] * g;
            if (out) {
                if (add) out[2 * i] += l, out[2 * i + 1] += r;
                else out[2 * i] = l, out[2 * i + 1] = r;
            }
            float m = fabsf(l) > fabsf(r) ? fabsf(l) : fabsf(r);
            if (m > k->peak) k->peak = m;
        }
        k->volume_g = g1;
        if (o)
            for (int s = 0; s < PRISMO_KIT_SENDS; s++)
                if (o->sends[s]) memcpy(o->sends[s] + 2 * (size_t)base, k->send_buf[s], sizeof(float) * 2 * (size_t)n);
    }
}

void prismo_kit_render(prismo_kit *k, float *out, int frames) { render(k, NULL, out, 0, frames); }
void prismo_kit_render_add(prismo_kit *k, float *out, int frames) { render(k, NULL, out, 1, frames); }
void prismo_kit_render_outputs(prismo_kit *k, const prismo_kit_outputs *o, int frames) {
    render(k, o, o ? o->main : NULL, 0, frames);
}

float prismo_kit_readout(const prismo_kit *k, int what) {
    if (!k) return 0.f;
    switch (what) {
    case PRISMO_KIT_READ_VOICES: {
        int n = 0;
        for (int i = 0; i < PRISMO_KIT_PADS; i++) n += pad_voices(k, i);
        return (float)n;
    }
    case PRISMO_KIT_READ_STEP: {
        if (!k->playing) return -1.f;
        static const int spb_of[] = {2, 3, 4, 6, 8};
        int spb = spb_of[clampi((int)k->kp[KP_STEPS_PER_BEAT], 0, 4)];
        return (float)clampi((int)floor(k->pos * spb + 1e-6), 0, k->patterns[k->cur].length - 1);
    }
    case PRISMO_KIT_READ_PATTERN: return (float)k->cur;
    case PRISMO_KIT_READ_PEAK: return k->peak;
    default: return 0.f;
    }
}
