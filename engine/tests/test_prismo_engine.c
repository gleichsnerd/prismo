/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* test_prism.c -- the public API, end to end. Run by `make test` or ctest. */
#define _POSIX_C_SOURCE 200809L
#include "prismo_engine.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static int failures = 0, checks = 0;
#define CHECK(cond)                                                              \
    do {                                                                         \
        checks++;                                                                \
        if (!(cond)) failures++, fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #cond); \
    } while (0)

#define RATE 48000.f
#define BLOCK 256

static double rms(const float *x, int frames) {
    double s = 0;
    for (int i = 0; i < 2 * frames; i++) s += (double)x[i] * x[i];
    return sqrt(s / (2.0 * frames));
}
static int finite_all(const float *x, int frames) {
    for (int i = 0; i < 2 * frames; i++)
        if (!isfinite(x[i])) return 0;
    return 1;
}
/* render `frames` frames, in blocks, into a fresh buffer the caller frees */
static float *play(prismo *p, int frames) {
    float *out = (float *)calloc((size_t)frames * 2, sizeof(float));
    for (int at = 0; at < frames; at += BLOCK) prismo_render(p, out + 2 * at, frames - at < BLOCK ? frames - at : BLOCK);
    return out;
}

static void test_lifetime_and_params(void) {
    CHECK(prismo_new(0.f, 512) == NULL);
    CHECK(prismo_new(RATE, 0) == NULL);
    prismo *p = prismo_new(RATE, 512);
    CHECK(p != NULL);
    CHECK(strcmp(prismo_version(), "1.3.0") == 0);

    int n = prismo_param_count();
    CHECK(n > 800);
    CHECK(prismo_param_info(-1) == NULL && prismo_param_info(n) == NULL);
    for (int i = 0; i < n; i++) {
        const prismo_param *in = prismo_param_info(i);
        CHECK(in && in->id && in->label && in->unit);
        CHECK(in->min <= in->def && in->def <= in->max);
        CHECK(prismo_param_find(in->id) == i); /* ids are unique */
        CHECK(prismo_get(p, i) == in->def);
    }
    CHECK(prismo_param_find("no_such_thing") == -1);

    int cut = prismo_param_find("f1_cutoff");
    prismo_set(p, cut, 1e9f);
    CHECK(prismo_get(p, cut) == prismo_param_info(cut)->max);   /* clamped */
    prismo_set(p, cut, NAN);
    CHECK(prismo_get(p, cut) == prismo_param_info(cut)->def);   /* NaN is refused */
    CHECK(prismo_set_by_id(p, "f1_reso", 0.5f) == 0 && prismo_get(p, prismo_param_find("f1_reso")) == 0.5f);
    CHECK(prismo_set_by_id(p, "nope", 1.f) == -1);

    int ty = prismo_param_find("f1_type");
    CHECK(prismo_param_choice(ty, "LADDER") == 14);
    CHECK(prismo_param_choice(ty, "ladder") == 14);
    CHECK(prismo_param_choice(ty, "LADDE") == -1);
    CHECK(prismo_param_choice(cut, "LADDER") == -1);           /* not a choice */
    CHECK(prismo_set_choice(p, "fx1_type", "HALL") == 0 && prismo_get(p, prismo_param_find("fx1_type")) == 15.f);
    prismo_set(p, prismo_param_find("a_unison"), 3.4f);
    CHECK(prismo_get(p, prismo_param_find("a_unison")) == 3.f);  /* stepped: whole steps */

    prismo_defaults(p);
    CHECK(prismo_get(p, cut) == prismo_param_info(cut)->def);
    prismo_free(p);
    prismo_free(NULL); /* harmless */
}

static void test_playing(void) {
    prismo *p = prismo_new(RATE, 512);
    float *quiet = play(p, 4800);
    CHECK(rms(quiet, 4800) == 0.0); /* nothing played, nothing heard */
    free(quiet);

    prismo_note_on(p, 60, 0.9f);
    float *on = play(p, 24000);
    CHECK(finite_all(on, 24000));
    CHECK(rms(on + 2 * 12000, 12000) > 0.01);
    free(on);

    prismo_note_off(p, 60);
    float *off = play(p, 96000);
    CHECK(rms(off + 2 * 72000, 24000) < 1e-4); /* the release ends */
    free(off);

    /* render_add adds; render replaces */
    prismo_note_on(p, 64, 1.f);
    float buf[2 * BLOCK];
    for (int i = 0; i < 2 * BLOCK; i++) buf[i] = 1.f;
    prismo_render(p, buf, BLOCK);
    int replaced = 0;
    for (int i = 0; i < 2 * BLOCK; i++) replaced |= buf[i] != 1.f;
    CHECK(replaced);
    prismo_all_notes_off(p);
    prismo_reset(p);
    float *after = play(p, 4800);
    CHECK(rms(after, 4800) < 1e-6);
    free(after);
    prismo_free(p);
}

static void test_glide(void) {
    /* a continuous parameter glides, so a jump in LEVEL doesn't click */
    prismo *p = prismo_new(RATE, 512);
    prismo_set_now(p, prismo_param_find("level"), 0.f);
    prismo_note_on(p, 57, 1.f);
    float *a = play(p, 9600);
    prismo_set(p, prismo_param_find("level"), 1.f);
    float b[2 * 64];
    prismo_render(p, b, 64);
    float *c = play(p, 9600);
    CHECK(rms(a + 2 * 4800, 4800) < 1e-6);
    CHECK(rms(b, 64) < rms(c + 2 * 4800, 4800) * 0.5); /* the first chunk is still on its way up */
    free(a), free(c);
    prismo_free(p);
}

static void test_data(void) {
    prismo *p = prismo_new(RATE, 512);
    /* a two-frame wavetable: a sine and a square */
    float table[2 * 2048];
    for (int i = 0; i < 2048; i++) {
        table[i] = sinf(6.2831853f * (float)i / 2048.f);
        table[2048 + i] = i < 1024 ? 0.8f : -0.8f;
    }
    CHECK(prismo_load_wavetable(p, PRISMO_OSC_A, table, 2048, 2) == 0);
    CHECK(prismo_readout(p, PRISMO_READ_A_FRAMES) == 2.f);
    CHECK(prismo_load_wavetable(p, PRISMO_OSC_A, table, 1000, 2) == -1); /* not a power of two */
    CHECK(prismo_load_wavetable(p, 3, table, 2048, 1) == -1);

    /* a one-second sample, played across the keys */
    int n = 48000;
    float *smp = (float *)malloc(sizeof(float) * (size_t)n * 2);
    for (int i = 0; i < n; i++) smp[2 * i] = smp[2 * i + 1] = 0.5f * sinf(6.2831853f * 220.f * (float)i / RATE);
    CHECK(prismo_load_sample_simple(p, PRISMO_OSC_B, smp, n, 2, RATE, 57.f) == 0);
    CHECK(prismo_load_sample_simple(p, PRISMO_OSC_B, smp, n, 1, RATE, 57.f) == 0);
    prismo_zone z = {57.f, 0.f, 127.f, 0.f, 1.f, 0, n + 1, RATE}; /* runs past the audio */
    CHECK(prismo_load_sample(p, PRISMO_OSC_B, &z, 1, smp, n) == -1);
    prismo_set_choice(p, "b_type", "SAMPLE");
    prismo_set_by_id(p, "b_level", 0.8f);
    prismo_set_by_id(p, "a_level", 0.f);
    prismo_note_on(p, 57, 1.f);
    float *out = play(p, 9600);
    CHECK(rms(out + 2 * 4800, 4800) > 0.01);
    free(out);

    CHECK(prismo_load_noise(p, smp, n, RATE) == 0);
    float pts[4] = {0.f, 1.f, 0.2f, -1.f};
    CHECK(prismo_draw_lfo(p, 3, pts, 4) == 0);
    CHECK(prismo_draw_lfo(p, 10, pts, 4) == -1);
    CHECK(prismo_load_impulse(p, 2, smp, 4800, 2, RATE) == 0);
    CHECK(prismo_load_impulse(p, 2, NULL, 0, 0, 0.f) == 0);
    CHECK(prismo_load_impulse(p, 12, smp, 4800, 2, RATE) == -1);
    CHECK(prismo_set_limits(p, 8, 2.f, 0) == 0);
    free(smp);
    prismo_free(p);
}

/* streams: a sound held by the "host" in blocks, one block missing at first */
#define SBLOCK 1024
typedef struct {
    const float *audio;
    int frames, asked, hide;
} host_t;
static const float *host_block(void *user, int stream, int block) {
    host_t *h = (host_t *)user;
    h->asked++;
    if (stream != 7 || block == h->hide || (long)block * SBLOCK >= h->frames) return NULL;
    return h->audio + (size_t)block * SBLOCK;
}
static int host_frames(void *user, int stream) { return stream == 7 ? ((host_t *)user)->frames : 0; }

static float *sample_note(prismo *p, int frames) {
    prismo_set_choice(p, "b_type", "SAMPLE");
    prismo_set_by_id(p, "b_level", 0.8f);
    prismo_set_by_id(p, "a_level", 0.f);
    prismo_note_on(p, 57, 1.f);
    return play(p, frames);
}

static void test_streams(void) {
    int n = 48000 + SBLOCK; /* whole blocks, so the stream's last block is all there */
    float *smp = (float *)malloc(sizeof(float) * (size_t)n);
    for (int i = 0; i < n; i++) smp[i] = 0.5f * sinf(6.2831853f * 220.f * (float)i / RATE);
    prismo_zone z = {57.f, 0.f, 127.f, 0.f, 1.f, 0, n, RATE};

    prismo *mem = prismo_new(RATE, 512), *str = prismo_new(RATE, 512);
    host_t h = {smp, n, 0, -1};
    prismo_streams s = {SBLOCK, &h, host_block, host_frames};
    CHECK(prismo_load_sample_stream(str, PRISMO_OSC_B, &z, 1, 7) == -1); /* no streams yet */
    prismo_streams bad = {0, &h, host_block, host_frames};
    CHECK(prismo_set_streams(str, &bad) == -1);
    CHECK(prismo_set_streams(str, &s) == 0);
    CHECK(prismo_load_sample_stream(str, PRISMO_OSC_B, &z, 1, 8) == -1); /* no such stream */
    CHECK(prismo_load_sample_stream(str, PRISMO_OSC_B, &z, 1, 7) == 0);
    CHECK(prismo_load_sample(mem, PRISMO_OSC_B, &z, 1, smp, n) == 0);
    CHECK(prismo_readout(str, PRISMO_READ_A_ZONES + 1) == 1.f);
    float *a = sample_note(mem, 9600), *b = sample_note(str, 9600);
    CHECK(h.asked > 0);
    CHECK(memcmp(a, b, sizeof(float) * 2 * 9600) == 0); /* the same sound, from memory or the stream */
    free(a), free(b);

    /* a side the same length is taken, another refused; a missing block plays silence, not garbage */
    CHECK(prismo_load_sample_side_stream(str, PRISMO_OSC_B, 7) == 0);
    CHECK(prismo_load_noise_stream(str, 7, RATE) == 0);
    CHECK(prismo_load_noise_side_stream(str, 7) == 0);
    CHECK(prismo_load_noise_side_stream(str, 8) == -1);
    h.hide = 3;
    prismo_note_on(str, 60, 1.f);
    float *c = play(str, 9600);
    CHECK(finite_all(c, 9600));
    free(c);
    CHECK(prismo_set_streams(str, NULL) == 0);
    prismo_free(mem), prismo_free(str);
    free(smp);
}

/* a table built off to the side plays the same as one loaded at once, once committed */
static void test_tables_later(void) {
    float table[4 * 1024];
    for (int i = 0; i < 4 * 1024; i++) table[i] = sinf(6.2831853f * (float)(i % 1024) / 1024.f * (float)(1 + i / 1024));
    prismo *now = prismo_new(RATE, 512), *later = prismo_new(RATE, 512);
    CHECK(prismo_load_wavetable(now, PRISMO_OSC_A, table, 1024, 4) == 0);
    CHECK(prismo_load_wavetable_later(later, PRISMO_OSC_A, table, 1000, 4) == -1);
    CHECK(prismo_load_wavetable_later(later, PRISMO_OSC_A, table, 1024, 4) == 0);
    /* the old table plays meanwhile; wait on the clock, not a count of renders, so a busy
     * machine (a parallel build) can't run out the tries before the thread is done */
    for (int tries = 0; prismo_wavetables_pending(later) > 0 && tries < 10000; tries++) {
        float idle[2 * 64];
        prismo_render(later, idle, 64);
        nanosleep(&(struct timespec){0, 1000000}, NULL);
    }
    CHECK(prismo_wavetables_pending(later) == 0);
    CHECK(prismo_commit_wavetables(later) == 0);
    CHECK(prismo_readout(later, PRISMO_READ_A_FRAMES) == 4.f);
    prismo_reset(later);
    CHECK(prismo_set_by_id(now, "a_position", 0.6f) == 0);
    prismo_set_by_id(later, "a_position", 0.6f);
    prismo_note_on(now, 48, 1.f), prismo_note_on(later, 48, 1.f);
    float *a = play(now, 4800), *b = play(later, 4800);
    CHECK(memcmp(a, b, sizeof(float) * 2 * 4800) == 0);
    free(a), free(b);
    prismo_free(now), prismo_free(later);

    /* the built-in table back: plays exactly as a synth that never had another */
    prismo *fresh = prismo_new(48000.f, 512), *back = prismo_new(48000.f, 512);
    float builtin = prismo_readout(fresh, PRISMO_READ_A_FRAMES);
    CHECK(prismo_load_wavetable(back, PRISMO_OSC_A, table, 1024, 4) == 0);
    CHECK(prismo_readout(back, PRISMO_READ_A_FRAMES) == 4.f);
    CHECK(prismo_load_wavetable_later(back, PRISMO_OSC_A, table, 1024, 4) == 0); /* superseded */
    CHECK(prismo_builtin_wavetable(back, PRISMO_OSC_A) == 0);
    CHECK(prismo_wavetables_pending(back) == 0);
    CHECK(prismo_readout(back, PRISMO_READ_A_FRAMES) == builtin);
    CHECK(prismo_builtin_wavetable(back, 3) == -1 && prismo_builtin_wavetable(NULL, 0) == -1);
    prismo_note_on(fresh, 48, 1.f), prismo_note_on(back, 48, 1.f);
    a = play(fresh, 4800), b = play(back, 4800);
    CHECK(memcmp(a, b, sizeof(float) * 2 * 4800) == 0);
    free(a), free(b);
    prismo_free(fresh), prismo_free(back);
}

static void test_every_effect(void) {
    /* each effect in slot 1, fully wet, on a held note: no NaN, no runaway */
    int ty = prismo_param_find("fx1_type");
    const prismo_param *in = prismo_param_info(ty);
    for (int t = (int)in->min + 1; t <= (int)in->max; t++) {
        prismo *p = prismo_new(RATE, 512);
        prismo_set_now(p, ty, (float)t);
        prismo_set_now(p, prismo_param_find("fx1_mix"), 1.f);
        prismo_note_on(p, 48, 1.f);
        float *out = play(p, 24000);
        CHECK(finite_all(out, 24000));
        float peak = 0.f;
        for (int i = 0; i < 2 * 24000; i++) peak = fmaxf(peak, fabsf(out[i]));
        CHECK(peak < 8.f);
        free(out);
        prismo_free(p);
    }
}

/* the rack's effects on their own: every type stays finite and bounded on a loud
 * signal; OFF and MIX 0 leave it alone; a delay echoes; changing type starts clean */
static void test_standalone_effects(void) {
    const int n = 48000;
    float *src = malloc(sizeof(float) * 2 * n), *io = malloc(sizeof(float) * 2 * n);
    for (int i = 0; i < n; i++) src[2 * i] = src[2 * i + 1] = i < 4800 ? 0.8f * sinf(0.05f * (float)i) : 0.f;
    float knobs[PRISMO_FX_KNOBS] = {0.5f, 0.5f, 0.5f, 0.5f, 0.5f, 0.5f, 0.5f, 0.5f};
    CHECK(prismo_fx_new(0.f, 64) == NULL);
    prismo_fx *f = prismo_fx_new(RATE, 333);
    CHECK(f != NULL);
    for (int t = 0; t < PRISMO_FX_TYPES; t++) {
        CHECK(prismo_fx_type_name(t) != NULL);
        memcpy(io, src, sizeof(float) * 2 * n);
        prismo_fx_process(f, t, io, n, knobs, 1.f, 120.f, 20.f, 20000.f);
        CHECK(finite_all(io, n));
        float peak = 0.f;
        for (int i = 0; i < 2 * n; i++) peak = fmaxf(peak, fabsf(io[i]));
        CHECK(peak < 8.f);
        if (t == PRISMO_FX_OFF) CHECK(memcmp(io, src, sizeof(float) * 2 * n) == 0);
        if (t == PRISMO_FX_DELAY) {
            float tail = 0.f; /* the echo comes after the sound has stopped */
            for (int i = 2 * 9600; i < 2 * n; i++) tail = fmaxf(tail, fabsf(io[i]));
            CHECK(tail > 0.05f);
            CHECK(prismo_fx_peak(f) > 0.f);
        }
    }
    CHECK(prismo_fx_type_name(PRISMO_FX_TYPES) == NULL);
    memcpy(io, src, sizeof(float) * 2 * n);
    prismo_fx_process(f, PRISMO_FX_REVERB, io, n, knobs, 0.f, 120.f, 20.f, 20000.f);
    CHECK(memcmp(io, src, sizeof(float) * 2 * n) == 0);
    float ir[2 * 4800];
    for (int i = 0; i < 4800; i++) ir[2 * i] = ir[2 * i + 1] = expf(-(float)i / 600.f) * ((i * 7919) % 13 - 6) / 6.f;
    CHECK(prismo_fx_load_impulse(f, ir, 4800, 2, RATE, 2.f) == 0);
    memcpy(io, src, sizeof(float) * 2 * n);
    prismo_fx_process(f, PRISMO_FX_CONVOLVE, io, n, knobs, 1.f, 120.f, 20.f, 20000.f);
    CHECK(finite_all(io, n));
    CHECK(prismo_fx_load_impulse(f, NULL, 0, 0, 0.f, 0.f) == 0);
    prismo_fx_free(f);
    prismo_fx_free(NULL);
    free(src);
    free(io);
}

/* the host's per-note modulation lands as a matrix route of the same size would */
static float max_diff(const float *a, const float *b, int n) {
    float d = 0.f;
    for (int i = 0; i < n; i++) d = fmaxf(d, fabsf(a[i] - b[i]));
    return d;
}

static void test_note_mod(void) {
    int cutoff = prismo_param_find("f1_cutoff"), level = prismo_param_find("a_level");
    CHECK(prismo_param_per_note(cutoff) && prismo_param_per_note(level));
    CHECK(prismo_param_per_note(prismo_param_find("env2_attack")));
    CHECK(!prismo_param_per_note(prismo_param_find("fx1_mix")) && !prismo_param_per_note(prismo_param_find("f1_type")));
    CHECK(!prismo_param_per_note(-1) && !prismo_param_per_note(prismo_param_count()));
    int one = prismo_param_choice(prismo_param_find("mod1_source"), "ONE");
    int dest_cut = prismo_param_choice(prismo_param_find("mod1_dest"), "F1 CUTOFF");
    int dest_lvl = prismo_param_choice(prismo_param_find("mod1_dest"), "A LEVEL");
    CHECK(one > 0 && dest_cut > 0 && dest_lvl > 0);
    for (int log_param = 0; log_param < 2; log_param++) {
        prismo *route = prismo_new(48000.f, 512), *host = prismo_new(48000.f, 512), *plain = prismo_new(48000.f, 512);
        prismo *all[3] = {route, host, plain};
        for (int k = 0; k < 3; k++) {
            CHECK(prismo_set_choice(all[k], "f1_type", "LOW 24") == 0);
            prismo_set_by_id(all[k], "f1_cutoff", 800.f);
        }
        /* the route: ONE, -0.3 of the way down; the host: the same, in the parameter's own units */
        prismo_set_by_id(route, "mod1_source", (float)one);
        prismo_set_by_id(route, "mod1_dest", (float)(log_param ? dest_cut : dest_lvl));
        prismo_set_now(route, prismo_param_find("mod1_amount"), log_param ? 0.3f : -0.3f); /* no glide */
        for (int k = 0; k < 3; k++) prismo_note_on(all[k], 57, 1.f);
        if (log_param) /* LOG: 0.3 of the octaves from 20 Hz to 20 kHz above 800 Hz */
            prismo_note_mod(host, 57, cutoff, 800.f * powf(20000.f / 20.f, 0.3f) - 800.f);
        else
            prismo_note_mod(host, 57, level, -0.3f * 1.f);
        prismo_note_mod(plain, 58, cutoff, 5000.f); /* a key not playing: nothing */
        float *a = play(route, 9600), *b = play(host, 9600), *c = play(plain, 9600);
        float *d = NULL;
        CHECK(max_diff(a, b, 2 * 9600) < 1e-4f);
        if (max_diff(a, b, 2 * 9600) >= 1e-4f) printf("  note mod vs route: %g\n", max_diff(a, b, 2 * 9600));
        prismo *fresh = prismo_new(48000.f, 512);
        prismo_set_choice(fresh, "f1_type", "LOW 24");
        prismo_set_by_id(fresh, "f1_cutoff", 800.f);
        prismo_note_on(fresh, 57, 1.f);
        d = play(fresh, 9600);
        CHECK(max_diff(c, d, 2 * 9600) == 0.f);
        CHECK(max_diff(a, d, 2 * 9600) > 1e-3f);
        free(a), free(b), free(c), free(d);
        prismo_free(fresh);
        /* the offset ends with its note: the next note starts plain */
        CHECK(prismo_note_sounding(host, 57) == 1 && prismo_note_sounding(host, 58) == 0 && prismo_note_sounding(host, -1) == 1);
        prismo_note_off(host, 57);
        free(play(host, 4800));
        CHECK(prismo_note_sounding(host, 57) == 1); /* ringing out */
        free(play(host, 48000 * 3));
        CHECK(prismo_note_sounding(host, 57) == 0 && prismo_note_sounding(host, -1) == 0);
        prismo_reset(host), prismo_reset(plain);
        prismo_note_on(host, 57, 1.f), prismo_note_on(plain, 57, 1.f);
        prismo_note_mod(plain, 58, cutoff, 1.f);
        a = play(host, 4800), b = play(plain, 4800);
        float e = 0.f;
        for (int i = 0; i < 2 * 4800; i++) e += a[i] * a[i];
        CHECK(e > 0.f);
        free(a), free(b);
        for (int k = 0; k < 3; k++) prismo_free(all[k]);
    }
}

static void test_limiter(void) {
    enum { N = 9600 };
    static float io[2 * N], quiet[2 * N];
    CHECK(prismo_limiter_new(0.f) == NULL);
    prismo_limiter *l = prismo_limiter_new(RATE);
    CHECK(l != NULL);
    const int late = prismo_limiter_latency(l);
    CHECK(late == 72);
    for (int i = 0; i < N; i++) io[2 * i] = quiet[2 * i] = 0.2f * sinf(0.05f * i), io[2 * i + 1] = quiet[2 * i + 1] = -io[2 * i];
    prismo_limiter_process(l, io, N, 0.f, -1.f, 100.f);
    float off = 0.f;
    for (int i = 0; i < 2 * (N - late); i++) off = fmaxf(off, fabsf(io[i + 2 * late] - quiet[i]));
    CHECK(off < 1e-6f); /* under the ceiling: only later */
    CHECK(prismo_limiter_reduction(l) == 0.f);
    prismo_limiter_reset(l);
    /* loud, with lone peaks, a block at a time */
    for (int i = 0; i < N; i++) io[2 * i] = 1.5f * sinf(0.02f * i) + (i % 997 == 0 ? 3.f : 0.f), io[2 * i + 1] = 0.5f * io[2 * i];
    float most = 0.f, peak = 0.f;
    for (int at = 0; at < N; at += 100) {
        prismo_limiter_process(l, io + 2 * at, 100, 6.f, -1.f, 100.f);
        most = fmaxf(most, prismo_limiter_reduction(l));
    }
    for (int i = 0; i < 2 * N; i++) peak = fmaxf(peak, fabsf(io[i]));
    CHECK(peak <= powf(10.f, -1.f / 20.f) + 1e-6f && peak > 0.85f);
    CHECK(most > 9.f);
    prismo_limiter_free(l);
    prismo_limiter_free(NULL);
}

/* what a host can send by mistake: nothing crashes, and nothing sticks once it has passed */
static void test_bad_numbers(void) {
    const float bad[] = {NAN, INFINITY, -INFINITY, 1e30f, -1e30f};
    static float out[2 * 512], tone[4096], knobs[PRISMO_FX_KNOBS];
    for (int i = 0; i < 4096; i++) tone[i] = 0.5f * sinf(0.05f * (float)i);
    tone[100] = NAN;
    int fine = 1;
    for (int b = 0; b < 5; b++) {
        prismo *p = prismo_new(48000.f, 512);
        prismo_zone z = {60.f, 0.f, 127.f, 0.f, 1.f, 100, 0x7fffffff, 48000.f};
        CHECK(prismo_load_sample(p, 0, &z, 1, tone, 4096) == -1);
        prismo_load_sample_simple(p, 0, tone, 4096, 1, 48000.f, bad[b]);
        prismo_load_sample_simple(p, 1, tone, 4096, 1, bad[b], 60.f);
        prismo_note_on(p, 60, 0.8f);
        prismo_pitch_bend(p, bad[b]), prismo_note_bend(p, 60, bad[b]), prismo_tune(p, 60, bad[b]);
        prismo_pressure(p, 60, bad[b]), prismo_slide(p, -1, bad[b]), prismo_set_tempo(p, bad[b]);
        for (int k = 0; k < 20; k++) {
            prismo_render(p, out, 512);
            for (int i = 0; i < 1024; i++) fine &= isfinite(out[i]) != 0;
        }
        prismo_free(p);

        for (int t = 0; t < PRISMO_FX_TYPES; t++) {
            prismo_fx *f = prismo_fx_new(48000.f, 512);
            for (int i = 0; i < PRISMO_FX_KNOBS; i++) knobs[i] = bad[b];
            for (int k = 0; k < 4; k++) {
                for (int i = 0; i < 512; i++) out[2 * i] = out[2 * i + 1] = 0.3f * sinf(0.05f * (float)i);
                prismo_fx_process(f, t, out, 512, knobs, bad[b], bad[b], 20.f, 20000.f);
                for (int i = 0; i < 1024; i++) fine &= isfinite(out[i]) != 0;
            }
            prismo_fx_free(f);
        }
        prismo_limiter *l = prismo_limiter_new(48000.f);
        for (int k = 0; k < 4; k++) {
            for (int i = 0; i < 1024; i++) out[i] = 0.3f;
            prismo_limiter_process(l, out, 512, k ? 0.f : bad[b], k ? 0.f : bad[b], k ? 100.f : bad[b]);
            for (int i = 0; i < 1024; i++) fine &= isfinite(out[i]) != 0;
        }
        prismo_limiter_free(l);
    }
    CHECK(fine);
}

/* leaves the stack full of a number, for the next call to find in anything it doesn't fill itself */
static __attribute__((noinline)) void litter(float with) {
    volatile float mess[16384];
    for (int i = 0; i < 16384; i++) mess[i] = with;
    (void)mess[0];
}

/* an effect hears its input and its past, never what was lying about in memory (a small hall did) */
static void test_effects_fill_what_they_read(void) {
    static float out[2][2 * 512];
    float knobs[PRISMO_FX_KNOBS];
    for (int t = 1; t < PRISMO_FX_TYPES; t++)
        for (int size = 0; size < 3; size++) {
            prismo_fx *f[2] = {prismo_fx_new(48000.f, 512), prismo_fx_new(48000.f, 512)};
            for (int i = 0; i < PRISMO_FX_KNOBS; i++) knobs[i] = 0.5f;
            knobs[0] = 0.5f * (float)size;
            int same = 1;
            for (int k = 0; k < 60; k++)
                for (int w = 0; w < 2; w++) {
                    for (int i = 0; i < 1024; i++) out[w][i] = k < 20 ? 0.3f * sinf(0.05f * (float)(k * 512 + i / 2)) : 0.f;
                    litter(w ? 1e6f : 0.f);
                    prismo_fx_process(f[w], t, out[w], 512, knobs, 1.f, 120.f, 20.f, 20000.f);
                    if (w) same &= memcmp(out[0], out[1], sizeof out[0]) == 0;
                }
            CHECK(same);
            prismo_fx_free(f[0]), prismo_fx_free(f[1]);
        }
}

#define TURN 6.283185307179586
/* how much of one frequency there is on the left */
static double tone(const float *io, int n, double hz) {
    double re = 0., im = 0.;
    for (int i = 0; i < n; i++) {
        const double w = 0.5 - 0.5 * cos(TURN * i / n);
        re += w * io[2 * i] * cos(TURN * hz * i / RATE), im += w * io[2 * i] * sin(TURN * hz * i / RATE);
    }
    return 4. / n * sqrt(re * re + im * im);
}

/* modulation as fast as sound: an LFO at 1000 Hz, and an oscillator or a filter as a source */
static prismo *one_sine(void) {
    prismo *p = prismo_new(RATE, 256);
    prismo_set_by_id(p, "a_position", 0.f);
    prismo_set_by_id(p, "a_random", 0.f);
    prismo_set_choice(p, "f1_type", "OFF");
    return p;
}
static void test_audio_speed(void) {
    const int n = 24000;
    for (int mode = 0; mode < 2; mode++) {
        prismo *p = one_sine();
        prismo_set_by_id(p, "lfo1_mode", (float)mode);
        prismo_set_choice(p, "mod1_source", "LFO 1");
        prismo_set_choice(p, "mod1_dest", "AMP");
        prismo_set_by_id(p, "mod1_amount", 0.5f);
        prismo_set_by_id(p, "lfo1_rate", 40.f);
        prismo_set_by_id(p, "lfo1_fast", 1.f);
        prismo_note_on(p, 69, 1.f);
        free(play(p, 4800));
        float *out = play(p, n);
        const double at = tone(out, n, 440.);
        CHECK(at > 0.05);
        CHECK(fabs(tone(out, n, 1440.) / at - 0.25) < 0.02); /* the sidebands, a quarter as loud each */
        CHECK(fabs(tone(out, n, 560.) / at - 0.25) < 0.02);
        CHECK(tone(out, n, 12000. - 440.) / at < 0.01); /* and next to nothing from going in steps */
        free(out);
        prismo_free(p);
    }
    /* B, heard by nobody (ROUTE NONE), moves how loud A is; then the filter A goes through is moved by itself */
    for (int k = 0; k < 2; k++) {
        prismo *p = one_sine();
        prismo_set_by_id(p, "b_level", 0.5f);
        prismo_set_by_id(p, "b_position", 0.f);
        prismo_set_by_id(p, "b_octave", 1.f);
        prismo_set_choice(p, "b_route", "NONE");
        if (k) prismo_set_choice(p, "f1_type", "LOW 12");
        prismo_set_by_id(p, "f1_cutoff", 600.f);
        prismo_set_choice(p, "mod1_source", k ? "FILTER 1" : "OSC B");
        prismo_set_choice(p, "mod1_dest", k ? "F1 CUTOFF" : "A LEVEL");
        prismo_set_by_id(p, "mod1_amount", 0.f);
        prismo_note_on(p, 69, 1.f);
        free(play(p, 4800));
        float *out = play(p, n);
        const double plain = tone(out, n, 1320.) + tone(out, n, 880.);
        free(out);
        prismo_set_now(p, prismo_param_find("mod1_amount"), k ? 0.5f : 1.f);
        free(play(p, 4800));
        out = play(p, n);
        CHECK(tone(out, n, 1320.) + tone(out, n, 880.) > 10. * plain + 0.002);
        if (!k) { /* B out of tune with it now: A's silent for part of each cycle, and keeps its own pitch */
            prismo_set_by_id(p, "b_semi", 6.f);
            free(play(p, 24000));
            free(out);
            out = play(p, n);
            CHECK(tone(out, n, 440.) > 0.05 && tone(out, n, 880. * sqrt(2.) - 440.) > 0.02);
        }
        free(out);
        prismo_free(p);
    }
}

/* MORPH: from an oscillator's table to its second one */
static void test_morph(void) {
    enum { LEN = 2048 };
    static float saw[LEN], two[2 * LEN];
    for (int i = 0; i < LEN; i++) {
        saw[i] = 1.f - 2.f * (float)i / LEN;
        two[i] = sinf((float)TURN * 2.f * (float)i / LEN), two[LEN + i] = sinf((float)TURN * 3.f * (float)i / LEN);
    }
    const int n = 9600;
    float *got[4];
    for (int k = 0; k < 4; k++) { /* the second one alone; morphed all the way; not at all; half way */
        prismo *p = one_sine();
        CHECK(prismo_load_wavetable(p, PRISMO_OSC_A, k ? saw : two, LEN, k ? 1 : 2) == 0);
        if (k) CHECK(prismo_load_morph(p, PRISMO_OSC_A, two, LEN, 2) == 0);
        prismo_set_by_id(p, "a_position", 0.3f);
        prismo_set_by_id(p, "a_morph", k == 1 ? 1.f : k == 3 ? 0.5f : 0.f);
        prismo_note_on(p, 45, 1.f);
        free(play(p, 24000)); /* (its controls glide to where they're set) */
        got[k] = play(p, n);
        if (k == 3) { /* taken away, it's its own table again */
            CHECK(prismo_load_morph(p, PRISMO_OSC_A, NULL, 0, 0) == 0);
            float *out = play(p, n);
            CHECK(fabs(tone(out, n, 110.) / tone(got[2], n, 110.) - 1.) < 0.02);
            free(out);
        }
        CHECK(prismo_load_morph(p, 3, two, LEN, 2) == -1);
        CHECK(prismo_load_morph_later(p, 3, two, LEN, 2) == -1);
        if (k == 1) { /* made beside the sound: nothing changes till it's taken in, and then it's the same one */
            CHECK(prismo_load_morph(p, PRISMO_OSC_A, NULL, 0, 0) == 0);
            CHECK(prismo_load_morph_later(p, PRISMO_OSC_A, two, LEN, 2) == 0);
            for (int spins = 0; prismo_wavetables_pending(p) && spins < 5000; spins++) nanosleep(&(struct timespec){0, 1000000}, NULL);
            CHECK(prismo_wavetables_pending(p) == 0);
            float *before = play(p, n);
            CHECK(prismo_commit_wavetables(p) == 0);
            float *after = play(p, n);
            CHECK(tone(before, n, 110.) > 0.05 && tone(after, n, 110.) < 0.001);
            free(before), free(after);
            CHECK(prismo_load_morph_later(p, PRISMO_OSC_B, two, LEN, 2) == 0); /* freed while it's being made */
        }
        prismo_free(p);
    }
    float worst = 0.f;
    for (int i = 0; i < 2 * n; i++) worst = fmaxf(worst, fabsf(got[0][i] - got[1][i]));
    CHECK(worst < 1e-4f);
    CHECK(tone(got[1], n, 110.) < 0.001 && tone(got[2], n, 110.) > 0.05);
    CHECK(fabs(tone(got[3], n, 110.) / tone(got[2], n, 110.) - 0.5) < 0.02);
    for (int k = 0; k < 4; k++) free(got[k]);
}

int main(void) {
    test_audio_speed();
    test_morph();
    test_lifetime_and_params();
    test_playing();
    test_glide();
    test_data();
    test_streams();
    test_tables_later();
    test_every_effect();
    test_note_mod();
    test_standalone_effects();
    test_limiter();
    test_bad_numbers();
    test_effects_fill_what_they_read();
    printf("%d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
