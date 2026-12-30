/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* test_prismo_sampler.c -- the public API, end to end. Run by `make test`. */
#include "prismo_sampler.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0, checks = 0;
#define CHECK(cond)                                                                           \
    do {                                                                                      \
        checks++;                                                                             \
        if (!(cond)) failures++, fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #cond);   \
    } while (0)
#define NEAR(a, b, tol) CHECK(fabs((double)(a) - (double)(b)) <= (tol))

#define RATE 48000.f
#define BLOCK 256
#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

/* ---- helpers ---- */

static float *make_sine(double hz, float rate, int frames) {
    float *x = malloc(sizeof(float) * frames);
    for (int i = 0; i < frames; i++) x[i] = (float)(0.5 * sin(2 * M_PI * hz * i / rate));
    return x;
}
static float *make_dc(float v, int frames) {
    float *x = malloc(sizeof(float) * frames);
    for (int i = 0; i < frames; i++) x[i] = v;
    return x;
}
/* a sampler with plain settings: no attack, no velocity scaling, so levels are easy to read */
static prismo_sampler *plain(void) {
    prismo_sampler *s = prismo_sampler_new(RATE, BLOCK);
    prismo_sampler_set_by_id(s, "amp_attack", 0.f);
    prismo_sampler_set_by_id(s, "vel_amp", 0.f);
    return s;
}
static float *play(prismo_sampler *s, int frames) {
    float *out = calloc((size_t)frames * 2, sizeof(float));
    for (int at = 0; at < frames; at += BLOCK)
        prismo_sampler_render(s, out + 2 * at, frames - at < BLOCK ? frames - at : BLOCK);
    return out;
}
static double rms(const float *x, int frames, int ch) {
    double sum = 0;
    for (int i = 0; i < frames; i++) sum += (double)x[2 * i + ch] * x[2 * i + ch];
    return sqrt(sum / frames);
}
/* frequency of the left channel from its upward zero crossings, interpolated */
static double freq_of(const float *x, int from, int frames) {
    double first = -1, last = -1;
    int count = 0;
    for (int i = from + 1; i < from + frames; i++) {
        float a = x[2 * (i - 1)], b = x[2 * i];
        if (a < 0 && b >= 0) {
            double t = (i - 1) + a / (a - b);
            if (first < 0) first = t;
            else count++;
            last = t;
        }
    }
    return count ? count * RATE / (last - first) : 0;
}
static int finite_all(const float *x, int frames) {
    for (int i = 0; i < 2 * frames; i++)
        if (!isfinite(x[i])) return 0;
    return 1;
}
static int voices(prismo_sampler *s) { return (int)prismo_sampler_readout(s, PRISMO_SAMPLER_READ_VOICES); }
static int last_zone(prismo_sampler *s) { return (int)prismo_sampler_readout(s, PRISMO_SAMPLER_READ_LAST_ZONE); }

/* a whole-keyboard zone for sample `smp` at `root` */
static int add_zone(prismo_sampler *s, int smp, float root) {
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, smp);
    z.root = root;
    return prismo_sampler_add_zone(s, &z);
}

/* ---- tests ---- */

static void test_lifetime_and_params(void) {
    CHECK(prismo_sampler_new(0.f, 256) == NULL);
    CHECK(prismo_sampler_new(RATE, 0) == NULL);
    { /* up to 4 MHz */
        prismo_sampler *hi = prismo_sampler_new(1234567.8f, 256);
        CHECK(hi != NULL);
        prismo_sampler_free(hi);
        CHECK(prismo_sampler_new(5e6f, 256) == NULL);
    }
    prismo_sampler *s = prismo_sampler_new(RATE, 256);
    CHECK(s != NULL);
    CHECK(strcmp(prismo_sampler_version(), "0.3.0") == 0);
    int n = prismo_sampler_param_count();
    CHECK(n >= 25);
    CHECK(prismo_sampler_param_info(-1) == NULL && prismo_sampler_param_info(n) == NULL);
    for (int i = 0; i < n; i++) {
        const prismo_sampler_param *p = prismo_sampler_param_info(i);
        CHECK(p && p->id && p->label && p->unit);
        CHECK(p->min <= p->def && p->def <= p->max);
        CHECK(prismo_sampler_param_find(p->id) == i);
        CHECK(prismo_sampler_get(s, i) == p->def);
        if (p->choices) CHECK(p->choice_names && p->max == p->choices - 1);
    }
    CHECK(prismo_sampler_param_find("nope") == -1);
    CHECK(prismo_sampler_set_by_id(s, "nope", 1.f) == -1);
    int cut = prismo_sampler_param_find("cutoff");
    prismo_sampler_set(s, cut, 1e9f);
    CHECK(prismo_sampler_get(s, cut) == 20000.f);
    prismo_sampler_set(s, cut, NAN);
    CHECK(prismo_sampler_get(s, cut) == 20000.f);
    prismo_sampler_set_by_id(s, "polyphony", 7.4f);
    CHECK(prismo_sampler_get(s, prismo_sampler_param_find("polyphony")) == 7.f);
    prismo_sampler_defaults(s);
    CHECK(prismo_sampler_get(s, prismo_sampler_param_find("polyphony")) == 32.f);

    /* silence with nothing loaded, and notes that find no zone */
    prismo_sampler_note_on(s, 60, 1.f);
    float *out = play(s, 1024);
    CHECK(rms(out, 1024, 0) == 0.0 && rms(out, 1024, 1) == 0.0);
    CHECK(voices(s) == 0 && last_zone(s) == -1);
    free(out);
    prismo_sampler_free(s);
    prismo_sampler_free(NULL);
}

static void test_samples_and_zones(void) {
    prismo_sampler *s = plain();
    float *a = make_dc(0.25f, 1000);
    CHECK(prismo_sampler_add_sample(s, NULL, 10, 1, 0) == -1);
    CHECK(prismo_sampler_add_sample(s, a, 0, 1, 0) == -1);
    CHECK(prismo_sampler_add_sample(s, a, 10, 3, 0) == -1);
    CHECK(prismo_sampler_add_sample(s, a, 1000, 1, 0) == 0);
    CHECK(prismo_sampler_add_sample(s, a, 500, 2, 0) == 1);
    CHECK(prismo_sampler_sample_count(s) == 2);
    CHECK(prismo_sampler_sample_frames(s, 0) == 1000 && prismo_sampler_sample_frames(s, 1) == 500);
    CHECK(prismo_sampler_sample_frames(s, 2) == 0);

    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, 5);
    CHECK(prismo_sampler_add_zone(s, &z) == -1); /* no such sample */
    prismo_sampler_zone_init(&z, 0);
    z.key_lo = 70, z.key_hi = 60;
    CHECK(prismo_sampler_add_zone(s, &z) == -1); /* backwards range */
    prismo_sampler_zone_init(&z, 0);
    z.start = 900, z.end = 100;
    CHECK(prismo_sampler_add_zone(s, &z) == -1); /* nothing to play */
    prismo_sampler_zone_init(&z, 0);
    z.loop_mode = 9;
    CHECK(prismo_sampler_add_zone(s, &z) == -1);
    prismo_sampler_zone_init(&z, 0);
    CHECK(prismo_sampler_add_zone(s, &z) == 0);
    CHECK(prismo_sampler_zone_count(s) == 1);
    prismo_sampler_zone got;
    CHECK(prismo_sampler_get_zone(s, 0, &got) == 0 && got.sample == 0 && got.key_hi == 127.f);
    CHECK(prismo_sampler_get_zone(s, 1, &got) == -1);

    /* NaN and infinity in audio come in as silence and a clamp */
    float bad[4] = {NAN, INFINITY, -INFINITY, 0.5f};
    int b = prismo_sampler_add_sample(s, bad, 4, 1, 0);
    prismo_sampler_zone_init(&z, b);
    z.key_lo = z.key_hi = 10;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_note_on(s, 10, 1.f);
    float *out = play(s, 64);
    CHECK(finite_all(out, 64));
    free(out);

    prismo_sampler_clear(s);
    CHECK(prismo_sampler_zone_count(s) == 0 && prismo_sampler_sample_count(s) == 0 && voices(s) == 0);
    free(a);
    prismo_sampler_free(s);
}

static void test_pitch(void) {
    prismo_sampler *s = plain();
    float *a = make_sine(440.0, RATE, 48000);
    add_zone(s, prismo_sampler_add_sample(s, a, 48000, 1, 0), 69);
    struct { int note; double hz; } cases[] = {{69, 440}, {81, 880}, {57, 220}, {76, 440 * pow(2, 7 / 12.0)}};
    for (int c = 0; c < 4; c++) {
        prismo_sampler_reset(s);
        prismo_sampler_note_on(s, cases[c].note, 1.f);
        float *out = play(s, 9600);
        NEAR(freq_of(out, 480, 9000), cases[c].hz, cases[c].hz * 0.002);
        free(out);
    }
    /* tune, fine and bend */
    prismo_sampler_reset(s);
    prismo_sampler_set_by_id(s, "tune", 12.f);
    prismo_sampler_set_by_id(s, "fine", -100.f);
    prismo_sampler_pitch_bend(s, 2.f);
    prismo_sampler_reset(s); /* settle the smoothed controls at once */
    prismo_sampler_pitch_bend(s, 2.f);
    prismo_sampler_note_on(s, 69, 1.f);
    float *out = play(s, 9600);
    NEAR(freq_of(out, 480, 9000), 440 * pow(2, 13 / 12.0), 440 * pow(2, 13 / 12.0) * 0.002);
    free(out);
    /* one key a quarter tone flat, and only that one; then none */
    prismo_sampler_set_by_id(s, "tune", 0.f);
    prismo_sampler_set_by_id(s, "fine", 0.f);
    prismo_sampler_tune(s, 69, -0.5f);
    for (int i = 0; i < 3; i++) {
        prismo_sampler_reset(s);
        if (i == 2) prismo_sampler_tune(s, -1, 0.f);
        prismo_sampler_note_on(s, i == 1 ? 57 : 69, 1.f);
        out = play(s, 9600);
        const double hz = i == 0 ? 440 * pow(2, -0.5 / 12.0) : i == 1 ? 220 : 440;
        NEAR(freq_of(out, 480, 9000), hz, hz * 0.002);
        free(out);
    }
    prismo_sampler_free(s);
    free(a);

    /* a sample at its own rate: 441 Hz at 44.1 kHz stays 441 Hz at 48 kHz */
    s = plain();
    float *b = make_sine(441.0, 44100.f, 44100);
    add_zone(s, prismo_sampler_add_sample(s, b, 44100, 1, 44100.f), 60);
    prismo_sampler_note_on(s, 60, 1.f);
    out = play(s, 9600);
    NEAR(freq_of(out, 480, 9000), 441.0, 441 * 0.002);
    free(out);
    free(b);

    /* key tracking off: every key at the root */
    prismo_sampler_clear(s);
    float *c = make_sine(500.0, RATE, 48000);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, prismo_sampler_add_sample(s, c, 48000, 1, 0));
    z.key_track = 0.f;
    z.tune = 12.f;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_note_on(s, 30, 1.f);
    out = play(s, 9600);
    NEAR(freq_of(out, 480, 9000), 1000.0, 2.0);
    free(out);
    free(c);
    prismo_sampler_free(s);
}

static void test_ranges_and_crossfades(void) {
    prismo_sampler *s = plain();
    float *lo = make_dc(0.1f, 48000), *hi = make_dc(0.2f, 48000);
    int a = prismo_sampler_add_sample(s, lo, 48000, 1, 0), b = prismo_sampler_add_sample(s, hi, 48000, 1, 0);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, a);
    z.key_hi = 59;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_zone_init(&z, b);
    z.key_lo = 60;
    z.vel_hi = 0.5f;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_zone_init(&z, a);
    z.key_lo = 60;
    z.vel_lo = 0.51f;
    z.gain_db = 6.0206f;
    prismo_sampler_add_zone(s, &z);

    prismo_sampler_note_on(s, 59, 1.f);
    CHECK(last_zone(s) == 0);
    float *out = play(s, 1024);
    NEAR(out[2 * 1000], 0.1f, 1e-4);
    free(out);
    prismo_sampler_reset(s);
    prismo_sampler_note_on(s, 60, 0.3f);
    CHECK(last_zone(s) == 1);
    out = play(s, 1024);
    NEAR(out[2 * 1000], 0.2f, 1e-4);
    free(out);
    prismo_sampler_reset(s);
    prismo_sampler_note_on(s, 60, 0.9f);
    CHECK(last_zone(s) == 2);
    out = play(s, 1024);
    NEAR(out[2 * 1000], 0.2f, 1e-4); /* 0.1 at +6 dB */
    free(out);

    /* a velocity crossfade: equal power halfway, one side alone at each end */
    prismo_sampler_clear(s);
    a = prismo_sampler_add_sample(s, lo, 48000, 1, 0);
    prismo_sampler_zone_init(&z, a);
    z.vel_hi = 0.6f, z.vel_fade_hi = 0.2f, z.pan = -1.f; /* soft layer, left only */
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_zone_init(&z, a);
    z.vel_lo = 0.4f, z.vel_fade_lo = 0.2f, z.pan = 1.f; /* hard layer, right only */
    prismo_sampler_add_zone(s, &z);
    float v[3] = {0.3f, 0.5f, 0.7f}, want_l[3] = {0.1f, 0.1f * 0.70711f, 0.f}, want_r[3] = {0.f, 0.1f * 0.70711f, 0.1f};
    for (int i = 0; i < 3; i++) {
        prismo_sampler_reset(s);
        prismo_sampler_note_on(s, 60, v[i]);
        out = play(s, 512);
        NEAR(out[2 * 400], want_l[i], 1e-4);
        NEAR(out[2 * 400 + 1], want_r[i], 1e-4);
        free(out);
    }
    /* a key crossfade */
    prismo_sampler_clear(s);
    a = prismo_sampler_add_sample(s, lo, 48000, 1, 0);
    prismo_sampler_zone_init(&z, a);
    z.key_hi = 64, z.key_fade_hi = 4, z.pan = -1.f;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_zone_init(&z, a);
    z.key_lo = 60, z.key_fade_lo = 4, z.pan = 1.f;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_note_on(s, 62, 1.f);
    out = play(s, 512);
    NEAR(out[2 * 400], 0.1f * 0.70711f, 1e-4);
    NEAR(out[2 * 400 + 1], 0.1f * 0.70711f, 1e-4);
    free(out);
    free(lo);
    free(hi);
    prismo_sampler_free(s);
}

static void test_round_robin(void) {
    prismo_sampler *s = plain();
    float *a = make_dc(0.1f, 4800);
    int smp = prismo_sampler_add_sample(s, a, 4800, 1, 0);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, smp);
    prismo_sampler_add_zone(s, &z); /* zone 0: always plays, a layer under the group */
    for (int slot = 1; slot <= 3; slot++) {
        prismo_sampler_zone_init(&z, smp);
        z.rr_group = 7;
        z.rr_slot = slot;
        prismo_sampler_add_zone(s, &z); /* zones 1, 2, 3 */
    }
    int want[7] = {1, 2, 3, 1, 2, 3, 1};
    for (int i = 0; i < 7; i++) {
        prismo_sampler_note_on(s, 60, 1.f);
        CHECK(last_zone(s) == want[i]);
        prismo_sampler_note_off(s, 60);
    }
    CHECK(voices(s) == 14); /* the layer and one of the group, every time */
    int zs[32], nz = prismo_sampler_voice_zones(s, zs, 32), layer = 0, slot1 = 0;
    for (int i = 0; i < nz; i++) layer += zs[i] == 0, slot1 += zs[i] == 1;
    CHECK(nz == 14 && layer == 7 && slot1 == 3);
    CHECK(prismo_sampler_voice_zones(s, zs, 5) == 5 && prismo_sampler_voice_zones(NULL, zs, 5) == 0);

    /* random, never twice: no repeats, every slot turns up */
    prismo_sampler_all_sound_off(s);
    prismo_sampler_set_by_id(s, "round_robin", 2.f);
    int prev = -1, seen[4] = {0}, repeats = 0;
    for (int i = 0; i < 60; i++) {
        prismo_sampler_note_on(s, 60, 1.f);
        int zl = last_zone(s);
        repeats += zl == prev;
        seen[zl]++;
        prev = zl;
        prismo_sampler_all_sound_off(s);
    }
    CHECK(repeats == 0 && seen[1] && seen[2] && seen[3]);
    free(a);
    prismo_sampler_free(s);
}

static float *ramp(int frames) {
    float *x = malloc(sizeof(float) * frames);
    for (int i = 0; i < frames; i++) x[i] = (float)i / frames;
    return x;
}

static void test_loops(void) {
    prismo_sampler *s = plain();
    float *r = ramp(1000);
    int smp = prismo_sampler_add_sample(s, r, 1000, 1, 0);
    prismo_sampler_zone z;

    /* no loop: plays once and stops */
    prismo_sampler_zone_init(&z, smp);
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_note_on(s, 60, 1.f);
    float *out = play(s, 2000);
    NEAR(out[2 * 500], 0.5f, 1e-6);
    CHECK(out[2 * 1500] == 0.f && voices(s) == 0);
    free(out);

    /* forward */
    z.loop_mode = PRISMO_SAMPLER_LOOP_FORWARD, z.loop_start = 200, z.loop_end = 800;
    prismo_sampler_set_zone(s, 0, &z);
    prismo_sampler_note_on(s, 60, 1.f);
    out = play(s, 48000);
    NEAR(out[2 * 799], 0.799f, 1e-6);
    NEAR(out[2 * 800], 0.2f, 1e-6);
    NEAR(out[2 * 900], 0.3f, 1e-6);
    NEAR(out[2 * (800 + 600 * 50 + 10)], 0.21f, 1e-6);
    CHECK(voices(s) == 1);
    free(out);

    /* ping-pong */
    prismo_sampler_all_sound_off(s);
    z.loop_mode = PRISMO_SAMPLER_LOOP_PINGPONG;
    prismo_sampler_set_zone(s, 0, &z);
    prismo_sampler_note_on(s, 60, 1.f);
    out = play(s, 3000);
    NEAR(out[2 * 790], 0.79f, 1e-6);
    NEAR(out[2 * 800], 0.798f, 1e-6); /* turning at the last frame, without repeating it */
    NEAR(out[2 * 900], 0.698f, 1e-6); /* on the way back */
    NEAR(out[2 * 1398], 0.2f, 1e-6);  /* the loop start */
    NEAR(out[2 * 1500], 0.302f, 1e-6); /* and forward again */
    free(out);

    /* sustain loop: loops while held, plays to the end once let go */
    prismo_sampler_all_sound_off(s);
    prismo_sampler_set_by_id(s, "amp_release", 30.f);
    z.loop_mode = PRISMO_SAMPLER_LOOP_SUSTAIN;
    prismo_sampler_set_zone(s, 0, &z);
    prismo_sampler_note_on(s, 60, 1.f);
    out = play(s, 4000);
    CHECK(voices(s) == 1);
    free(out);
    prismo_sampler_note_off(s, 60);
    out = play(s, 1000);
    CHECK(voices(s) == 0);
    CHECK(rms(out, 300, 0) > 0.1);
    free(out);

    /* a loop starting beyond the zone's loop end (start offset) plays through without looping */
    prismo_sampler_all_sound_off(s);
    z.loop_mode = PRISMO_SAMPLER_LOOP_FORWARD;
    z.start = 900;
    prismo_sampler_set_zone(s, 0, &z);
    prismo_sampler_note_on(s, 60, 1.f);
    out = play(s, 400);
    NEAR(out[0], 0.9f, 1e-6);
    CHECK(voices(s) == 0);
    free(out);

    /* the loop changed under a held note: turned off it plays out, turned on it's taken up */
    prismo_sampler_all_sound_off(s);
    z.start = 0;
    for (int mode = PRISMO_SAMPLER_LOOP_FORWARD; mode <= PRISMO_SAMPLER_LOOP_SUSTAIN; mode++) {
        z.loop_mode = mode;
        prismo_sampler_set_zone(s, 0, &z);
        prismo_sampler_note_on(s, 60, 1.f);
        free(play(s, 1000));
        CHECK(voices(s) == 1);
        z.loop_mode = PRISMO_SAMPLER_LOOP_OFF;
        prismo_sampler_set_zone(s, 0, &z);
        out = play(s, 1000);
        CHECK(finite_all(out, 1000) && voices(s) == 0);
        free(out);
    }
    prismo_sampler_note_on(s, 60, 1.f);
    free(play(s, 300));
    z.loop_mode = PRISMO_SAMPLER_LOOP_FORWARD;
    prismo_sampler_set_zone(s, 0, &z);
    out = play(s, 2000);
    NEAR(out[2 * 500], 0.2f, 1e-6);
    CHECK(voices(s) == 1);
    free(out);

    /* numbers that aren't are turned away */
    z.root = INFINITY;
    CHECK(prismo_sampler_set_zone(s, 0, &z) == -1);
    free(r);
    prismo_sampler_free(s);
}

/* the largest step between neighbouring output frames, as a share of what the sine itself takes */
static double worst_step(const float *x, int from, int to) {
    double w = 0;
    for (int i = from + 1; i < to; i++) w = fmax(w, fabs(x[2 * i] - x[2 * (i - 1)]));
    return w;
}

static void test_loop_fade(void) {
    /* a 1 kHz sine looped at points that don't line up: without a fade the seam jumps */
    float *a = make_sine(1000.0, RATE, 48000);
    double smooth_step = 0.5 * 2 * M_PI * 1000 / RATE; /* the most a clean sine moves per frame */
    double step[2];
    for (int k = 0; k < 2; k++) {
        prismo_sampler *s = plain();
        prismo_sampler_zone z;
        prismo_sampler_zone_init(&z, prismo_sampler_add_sample(s, a, 48000, 1, 0));
        z.loop_mode = PRISMO_SAMPLER_LOOP_FORWARD;
        z.loop_start = 10000;
        z.loop_end = 20011;
        z.loop_fade = k ? 2000 : 0;
        prismo_sampler_add_zone(s, &z);
        prismo_sampler_note_on(s, 60, 1.f);
        float *out = play(s, 40000);
        step[k] = worst_step(out, 100, 40000);
        free(out);
        prismo_sampler_free(s);
    }
    CHECK(step[0] > 3 * smooth_step);
    CHECK(step[1] < 1.1 * smooth_step);
    free(a);
}

static void test_one_shot_and_choke(void) {
    prismo_sampler *s = plain();
    float *a = make_dc(0.2f, 9600);
    int smp = prismo_sampler_add_sample(s, a, 9600, 1, 0);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, smp);
    z.key_lo = z.key_hi = z.root = 46, z.one_shot = 1, z.choke_group = 1; /* open hat */
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_zone_init(&z, smp);
    z.key_lo = z.key_hi = z.root = 42, z.one_shot = 1, z.choke_group = 1; /* closed hat */
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_zone_init(&z, smp);
    z.key_lo = z.key_hi = z.root = 36, z.one_shot = 1; /* kick: no group */
    prismo_sampler_add_zone(s, &z);

    prismo_sampler_note_on(s, 46, 1.f);
    prismo_sampler_note_off(s, 46); /* ignored: one-shot */
    float *out = play(s, 4800);
    NEAR(out[2 * 4000], 0.2f, 1e-5);
    CHECK(voices(s) == 1);
    free(out);
    prismo_sampler_note_on(s, 36, 1.f);
    prismo_sampler_note_on(s, 42, 1.f); /* chokes the open hat, not the kick */
    out = play(s, 480);
    CHECK(voices(s) == 2);
    NEAR(out[2 * 479], 0.4f, 1e-5); /* the kick and the closed hat */
    /* the choke is a short fade, not a click: the open hat is still on its way out at 2 ms */
    NEAR(out[2 * 100], 0.4f + 0.2f * (1.f - 101.f / (0.005f * RATE)), 2e-3);
    free(out);
    out = play(s, 9600);
    CHECK(voices(s) == 0); /* both played to their end */
    free(out);
    /* a cut from outside fades everything in 5 ms */
    prismo_sampler_note_on(s, 46, 1.f);
    out = play(s, 100);
    free(out);
    prismo_sampler_cut(s);
    out = play(s, 480);
    NEAR(out[2 * 100], 0.2f * (1.f - 101.f / (0.005f * RATE)), 2e-3);
    CHECK(voices(s) == 0 && out[2 * 479] == 0.f);
    free(out);
    free(a);
    prismo_sampler_free(s);
}

static void test_polyphony(void) {
    prismo_sampler *s = plain();
    float *a = make_dc(0.05f, 48000);
    add_zone(s, prismo_sampler_add_sample(s, a, 48000, 1, 0), 60);
    prismo_sampler_set_by_id(s, "polyphony", 4.f);
    for (int n = 60; n < 66; n++) prismo_sampler_note_on(s, n, 1.f);
    float *out = play(s, 960);
    CHECK(voices(s) == 4);
    NEAR(out[2 * 900], 0.2f, 1e-5);
    CHECK(worst_step(out, 1, 960) < 0.06); /* stolen voices fade, they don't click */
    free(out);
    /* released voices go first */
    prismo_sampler_note_off(s, 64);
    prismo_sampler_set_by_id(s, "amp_release", 10.f);
    prismo_sampler_note_on(s, 70, 1.f);
    out = play(s, 960);
    CHECK(voices(s) == 4);
    free(out);
    /* a long render with every voice in use stays finite */
    prismo_sampler_set_by_id(s, "polyphony", 256.f);
    for (int i = 0; i < 300; i++) prismo_sampler_note_on(s, i % 128, 1.f);
    out = play(s, 4800);
    CHECK(voices(s) <= PRISMO_SAMPLER_MAX_VOICES && finite_all(out, 4800));
    free(out);
    free(a);
    prismo_sampler_free(s);
}

static void test_release_trigger_and_pedal(void) {
    prismo_sampler *s = plain();
    float *a = make_dc(0.2f, 48000);
    int smp = prismo_sampler_add_sample(s, a, 48000, 1, 0);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, smp);
    z.trigger = PRISMO_SAMPLER_TRIGGER_RELEASE;
    z.release_decay_db = 6.0206f; /* half as loud for each second held */
    z.end = 4800;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_note_on(s, 60, 1.f);
    float *out = play(s, 48000);
    CHECK(rms(out, 48000, 0) == 0.0 && voices(s) == 0);
    free(out);
    prismo_sampler_note_off(s, 60);
    out = play(s, 2400);
    NEAR(out[2 * 1000], 0.1f, 1e-4);
    free(out);
    prismo_sampler_note_off(s, 60); /* the key is already up: no second release voice */
    CHECK(voices(s) == 1);

    /* the pedal holds released notes until it comes up */
    prismo_sampler_clear(s);
    smp = prismo_sampler_add_sample(s, a, 48000, 1, 0);
    add_zone(s, smp, 60);
    prismo_sampler_set_by_id(s, "amp_release", 0.01f);
    prismo_sampler_sustain(s, 1);
    prismo_sampler_note_on(s, 60, 1.f);
    prismo_sampler_note_off(s, 60);
    out = play(s, 4800);
    CHECK(voices(s) == 1);
    free(out);
    prismo_sampler_sustain(s, 0);
    out = play(s, 4800);
    CHECK(voices(s) == 0);
    free(out);
    free(a);
    prismo_sampler_free(s);
}

typedef struct host { float *audio[2]; int frames; int missing; } host;
static const float *host_block(void *user, int stream, int block) {
    host *h = user;
    if (h->missing) return NULL;
    return h->audio[stream] + block * 512;
}
static int host_frames(void *user, int stream) { return ((host *)user)->frames; }

static void test_streams(void) {
    /* the same stereo sample from memory and from streams renders the same */
    int frames = 48000;
    float *l = make_sine(300.0, RATE, frames), *r = make_sine(450.0, RATE, frames);
    float *inter = malloc(sizeof(float) * 2 * frames);
    /* padded so the last block is whole */
    host h = {{calloc(frames + 512, sizeof(float)), calloc(frames + 512, sizeof(float))}, frames, 0};
    for (int i = 0; i < frames; i++) inter[2 * i] = l[i], inter[2 * i + 1] = r[i], h.audio[0][i] = l[i], h.audio[1][i] = r[i];

    prismo_sampler *mem = plain(), *str = plain();
    add_zone(mem, prismo_sampler_add_sample(mem, inter, frames, 2, 0), 60);
    CHECK(prismo_sampler_add_sample_stream(str, 0, 1, 0) == -1); /* no streams yet */
    prismo_sampler_streams st = {512, &h, host_block, host_frames};
    CHECK(prismo_sampler_set_streams(str, &st) == 0);
    int smp = prismo_sampler_add_sample_stream(str, 0, 1, 0);
    CHECK(smp == 0 && prismo_sampler_sample_frames(str, 0) == frames);
    add_zone(str, smp, 60);
    prismo_sampler_note_on(mem, 61, 0.8f); /* a little up, so interpolation runs */
    prismo_sampler_note_on(str, 61, 0.8f);
    float *a = play(mem, 20000), *b = play(str, 20000);
    CHECK(memcmp(a, b, sizeof(float) * 2 * 20000) == 0);
    CHECK(rms(a, 20000, 0) > 0.1 && rms(a, 20000, 1) > 0.1);
    CHECK(prismo_sampler_readout(str, PRISMO_SAMPLER_READ_STARVED) == 0.f);
    free(a);
    free(b);
    /* blocks that aren't in yet play as silence and are counted */
    h.missing = 1;
    b = play(str, 2048);
    CHECK(rms(b, 2048, 0) == 0.0 && finite_all(b, 2048));
    CHECK(prismo_sampler_readout(str, PRISMO_SAMPLER_READ_STARVED) > 0.f);
    free(b);
    prismo_sampler_free(mem);
    prismo_sampler_free(str);
    free(l), free(r), free(inter), free(h.audio[0]), free(h.audio[1]);
}

static void test_antialiasing(void) {
    /* 15 kHz up an octave is 30 kHz: above Nyquist, so it should all but vanish, not fold back to 18 kHz */
    float *a = make_sine(15000.0, RATE, 48000);
    double level[2];
    for (int q = 0; q < 2; q++) {
        prismo_sampler *s = plain();
        prismo_sampler_set_by_id(s, "quality", (float)q);
        add_zone(s, prismo_sampler_add_sample(s, a, 48000, 1, 0), 60);
        prismo_sampler_note_on(s, 72, 1.f);
        float *out = play(s, 12000);
        level[q] = rms(out + 2 * 2000, 8000, 0);
        free(out);
        prismo_sampler_free(s);
    }
    CHECK(level[0] > 0.1);   /* draft: folds back */
    CHECK(level[1] < 0.003); /* high: gone (input rms 0.35) */

    /* and a tone that does fit still comes through at high quality, two octaves up */
    float *b = make_sine(2000.0, RATE, 48000);
    prismo_sampler *s = plain();
    add_zone(s, prismo_sampler_add_sample(s, b, 48000, 1, 0), 60);
    prismo_sampler_note_on(s, 84, 1.f);
    float *out = play(s, 6000);
    NEAR(rms(out + 2 * 1000, 4000, 0), 0.5 / sqrt(2), 0.01);
    NEAR(freq_of(out, 1000, 4000), 8000.0, 16.0);
    free(out);
    prismo_sampler_free(s);
    free(a);
    free(b);
}

static void test_glide_and_envelopes(void) {
    prismo_sampler *s = plain();
    float *a = make_sine(440.0, RATE, 96000);
    add_zone(s, prismo_sampler_add_sample(s, a, 96000, 1, 0), 69);
    prismo_sampler_set_by_id(s, "glide", 0.2f);
    prismo_sampler_note_on(s, 69, 1.f);
    prismo_sampler_note_off(s, 69);
    float *out = play(s, 480);
    free(out);
    prismo_sampler_all_sound_off(s);
    prismo_sampler_note_on(s, 81, 1.f); /* glides up from 69 */
    out = play(s, 24000);
    double early = freq_of(out, 0, 960), late = freq_of(out, 14400, 9600);
    CHECK(early < 500.0);
    NEAR(late, 880.0, 2.0);
    free(out);
    prismo_sampler_set_by_id(s, "glide", 0.f);

    /* attack, then release: -60 dB over the release time */
    prismo_sampler_all_sound_off(s);
    prismo_sampler_set_by_id(s, "amp_attack", 0.1f);
    prismo_sampler_set_by_id(s, "amp_release", 0.5f);
    prismo_sampler_note_on(s, 69, 1.f);
    out = play(s, 9600);
    double rise = rms(out, 960, 0), full = rms(out + 2 * 4800, 4800, 0);
    CHECK(rise < 0.2 * full);
    NEAR(full, 0.5 / sqrt(2), 0.01);
    free(out);
    prismo_sampler_note_off(s, 69);
    out = play(s, 24000);
    double tail = rms(out + 2 * 23000, 960, 0);
    NEAR(20 * log10(tail / full), -60.0, 2.0);
    free(out);
    out = play(s, 24000);
    CHECK(voices(s) == 0);
    free(out);

    /* decay to a sustain level */
    prismo_sampler_set_by_id(s, "amp_attack", 0.f);
    prismo_sampler_set_by_id(s, "amp_decay", 0.1f);
    prismo_sampler_set_by_id(s, "amp_sustain", 0.25f);
    prismo_sampler_note_on(s, 69, 1.f);
    out = play(s, 24000);
    NEAR(rms(out + 2 * 19200, 4800, 0), 0.25 * 0.5 / sqrt(2), 0.005);
    free(out);
    prismo_sampler_free(s);
    free(a);
}

static void test_filter(void) {
    float *hi = make_sine(6000.0, RATE, 48000), *lo = make_sine(100.0, RATE, 48000);
    struct { float *src; int type; float cutoff; double most; } cases[] = {
        {hi, 1, 500.f, 0.02}, {hi, 2, 500.f, 0.002}, {lo, 3, 2000.f, 0.01}, {hi, 4, 500.f, 0.1}};
    for (int c = 0; c < 4; c++) {
        prismo_sampler *s = plain();
        prismo_sampler_set_by_id(s, "filter", (float)cases[c].type);
        prismo_sampler_set_by_id(s, "cutoff", cases[c].cutoff);
        prismo_sampler_reset(s);
        add_zone(s, prismo_sampler_add_sample(s, cases[c].src, 48000, 1, 0), 60);
        prismo_sampler_note_on(s, 60, 1.f);
        float *out = play(s, 9600);
        double r = rms(out + 2 * 4800, 4800, 0) / (0.5 / sqrt(2));
        CHECK(r < cases[c].most);
        CHECK(finite_all(out, 9600));
        free(out);
        prismo_sampler_free(s);
    }
    /* the filter envelope opens it */
    prismo_sampler *s = plain();
    prismo_sampler_set_by_id(s, "filter", 1.f);
    prismo_sampler_set_by_id(s, "cutoff", 300.f);
    prismo_sampler_set_by_id(s, "fenv_amount", 6.f);
    prismo_sampler_set_by_id(s, "fenv_sustain", 1.f);
    prismo_sampler_reset(s);
    add_zone(s, prismo_sampler_add_sample(s, hi, 48000, 1, 0), 60);
    prismo_sampler_note_on(s, 60, 1.f);
    float *out = play(s, 9600);
    CHECK(rms(out + 2 * 4800, 4800, 0) / (0.5 / sqrt(2)) > 0.5);
    free(out);
    prismo_sampler_free(s);
    free(hi);
    free(lo);
}

static void test_levels_offsets_and_render(void) {
    prismo_sampler *s = plain();
    float *r = ramp(48000);
    float *a = make_dc(0.4f, 48000);
    int dc = prismo_sampler_add_sample(s, a, 48000, 1, 0);
    add_zone(s, dc, 60);
    /* volume and pan */
    prismo_sampler_set_by_id(s, "volume", -6.0206f);
    prismo_sampler_set_by_id(s, "pan", 0.5f);
    prismo_sampler_reset(s);
    prismo_sampler_note_on(s, 60, 1.f);
    float *out = play(s, 512);
    NEAR(out[2 * 500], 0.1f, 1e-4);
    NEAR(out[2 * 500 + 1], 0.2f, 1e-4);
    free(out);
    /* a change of volume glides, it doesn't jump */
    prismo_sampler_set_by_id(s, "volume", 0.f);
    out = play(s, 4800);
    CHECK(worst_step(out, 1, 4800) < 0.01);
    NEAR(out[2 * 4799 + 1], 0.4f, 1e-3);
    free(out);
    prismo_sampler_set_by_id(s, "pan", 0.f);

    /* velocity to level */
    prismo_sampler_all_sound_off(s);
    prismo_sampler_set_by_id(s, "vel_amp", 1.f);
    prismo_sampler_note_on(s, 60, 0.5f);
    out = play(s, 4800);
    NEAR(out[2 * 4700], 0.4f * 0.25f, 1e-4);
    free(out);
    prismo_sampler_set_by_id(s, "vel_amp", 0.f);

    /* start offset, and velocity on top of it */
    prismo_sampler_clear(s);
    add_zone(s, prismo_sampler_add_sample(s, r, 48000, 1, 0), 60);
    prismo_sampler_set_by_id(s, "start", 0.25f);
    prismo_sampler_set_by_id(s, "vel_start", 0.25f);
    prismo_sampler_note_on(s, 60, 0.4f);
    out = play(s, 16);
    NEAR(out[0], 0.35f, 1e-4);
    free(out);

    /* one long render equals many short ones; render_add adds; two samplers agree */
    prismo_sampler *t = plain(), *u = plain();
    prismo_sampler *both[2] = {t, u};
    float *sn = make_sine(330.0, RATE, 48000);
    for (int i = 0; i < 2; i++) {
        add_zone(both[i], prismo_sampler_add_sample(both[i], sn, 48000, 1, 0), 57);
        prismo_sampler_note_on(both[i], 60, 0.7f);
        prismo_sampler_note_on(both[i], 64, 0.7f);
    }
    float *one = calloc(2 * 20000, sizeof(float));
    prismo_sampler_render(t, one, 20000);
    float *many = play(u, 20000);
    CHECK(memcmp(one, many, sizeof(float) * 2 * 20000) == 0);
    for (int i = 0; i < 2 * 20000; i++) many[i] = 1.f;
    prismo_sampler_render_add(t, many, 1000);
    prismo_sampler_render(u, one, 1000);
    int ok = 1;
    for (int i = 0; i < 2000; i++) ok &= fabsf(many[i] - 1.f - one[i]) < 1e-6f;
    CHECK(ok);
    CHECK(prismo_sampler_readout(t, PRISMO_SAMPLER_READ_PEAK) > 0.3f);
    free(one), free(many), free(sn);
    prismo_sampler_free(t);
    prismo_sampler_free(u);

    /* changing a zone while it plays: the level follows */
    prismo_sampler_clear(s);
    prismo_sampler_set_by_id(s, "start", 0.f);
    prismo_sampler_set_by_id(s, "vel_start", 0.f);
    dc = prismo_sampler_add_sample(s, a, 48000, 1, 0);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, dc);
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_note_on(s, 60, 1.f);
    out = play(s, 256);
    free(out);
    z.gain_db = -6.0206f;
    CHECK(prismo_sampler_set_zone(s, 0, &z) == 0);
    out = play(s, 256);
    NEAR(out[2 * 100], 0.2f, 1e-4);
    free(out);
    free(a);
    free(r);
    prismo_sampler_free(s);
}

static void test_sharing(void) {
    float *a = make_sine(440.0, RATE, 24000), *b = make_sine(1000.0, RATE, 24000);
    prismo_sampler *from = plain(), *s = plain(), *own = plain();
    CHECK(prismo_sampler_add_sample(from, a, 24000, 1, 0) == 0);
    CHECK(prismo_sampler_add_sample(from, b, 24000, 1, 0) == 1);
    /* after its own, and the same to the bit as a copy */
    CHECK(prismo_sampler_add_sample(s, a, 24000, 1, 0) == 0);
    CHECK(prismo_sampler_share_samples(s, from) == 1);
    CHECK(prismo_sampler_sample_count(s) == 3 && prismo_sampler_sample_frames(s, 2) == 24000);
    add_zone(s, 2, 60);
    add_zone(own, prismo_sampler_add_sample(own, b, 24000, 1, 0), 60);
    prismo_sampler_note_on(s, 75, 1.f);
    prismo_sampler_note_on(own, 75, 1.f);
    float *x = play(s, 6000), *y = play(own, 6000);
    CHECK(rms(x, 6000, 0) > 0.1 && memcmp(x, y, sizeof(float) * 12000) == 0);
    free(x);
    free(y);
    /* gone from the one, they're still the other's */
    prismo_sampler_clear(s);
    CHECK(prismo_sampler_sample_count(s) == 0);
    prismo_sampler_free(s);
    add_zone(from, 1, 60);
    prismo_sampler_note_on(from, 60, 1.f);
    x = play(from, 6000);
    CHECK(rms(x, 6000, 0) > 0.1);
    free(x);
    CHECK(prismo_sampler_share_samples(from, from) == -1);
    CHECK(prismo_sampler_share_samples(NULL, from) == -1);
    prismo_sampler_free(from);
    prismo_sampler_free(own);
    free(a);
    free(b);
}

/* zones with envelopes and filters of their own */
static void test_shapes(void) {
    prismo_sampler *s = plain();
    float *dc = make_dc(0.5f, 48000);
    int smp = prismo_sampler_add_sample(s, dc, 48000, 1, RATE);
    prismo_sampler_zone z;
    prismo_sampler_shape p;
    prismo_sampler_zone_init(&z, smp);
    z.key_track = 0.f;
    z.key_hi = 59;
    CHECK(prismo_sampler_add_zone(s, &z) == 0); /* one as the instrument has it */
    z.key_lo = 60, z.key_hi = 127;
    CHECK(prismo_sampler_add_zone(s, &z) == 1);
    prismo_sampler_shape_init(&p);
    CHECK(p.amp_decay == 1.f && p.cutoff == 0.f);
    p.delay = 0.1f;
    p.amp_attack = 0.2f;
    p.amp_sustain = -0.5f;
    p.amp_decay = 0.1f;
    p.amp_release = 4.f;
    CHECK(prismo_sampler_shape_zone(s, 1, &p) == 0);
    CHECK(prismo_sampler_shape_zone(s, 2, &p) == -1);
    p.cutoff = NAN;
    CHECK(prismo_sampler_shape_zone(s, 1, &p) == -1);
    /* a zone that's changed keeps its shape */
    CHECK(prismo_sampler_set_zone(s, 1, &z) == 0);
    prismo_sampler_set_by_id(s, "amp_decay", 1.f);
    prismo_sampler_set_by_id(s, "amp_release", 0.1f);

    prismo_sampler_note_on(s, 40, 1.f);
    float *x = play(s, 9600);
    NEAR(x[2 * 100], 0.5, 0.01);
    NEAR(x[2 * 9000], 0.5, 0.01);
    prismo_sampler_all_sound_off(s);
    free(x);

    prismo_sampler_note_on(s, 80, 1.f);
    x = play(s, 24000);
    CHECK(x[2 * 4799] == 0.f && x[2 * 4900] > 0.f);  /* it waits a tenth of a second */
    NEAR(x[2 * (4800 + 4800)], 0.25, 0.01);          /* half way up */
    NEAR(x[2 * 23000], 0.25, 0.01);                  /* down to a half, ten times as fast */
    free(x);
    prismo_sampler_note_off(s, 80);
    x = play(s, 9600);
    NEAR(20 * log10(x[2 * 9599] / 0.25), -30, 1);    /* 60 dB takes 0.4 s, not 0.1 */
    free(x);
    prismo_sampler_all_sound_off(s);

    /* let go of before it began, it's never heard */
    prismo_sampler_note_on(s, 80, 1.f);
    prismo_sampler_note_off(s, 80);
    x = play(s, 9600);
    CHECK(rms(x, 9600, 0) == 0 && voices(s) == 0);
    free(x);
    prismo_sampler_free(s);

    /* a filter three octaves lower, turned along with the rest */
    s = plain();
    float *hi = make_sine(8000, RATE, 48000);
    smp = prismo_sampler_add_sample(s, hi, 48000, 1, RATE);
    prismo_sampler_zone_init(&z, smp);
    z.key_track = 0.f;
    z.key_hi = 59;
    prismo_sampler_add_zone(s, &z);
    z.key_lo = 60, z.key_hi = 127;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_shape_init(&p);
    p.cutoff = -3.f;
    prismo_sampler_shape_zone(s, 1, &p);
    prismo_sampler_set_by_id(s, "filter", 1.f);
    prismo_sampler_set_by_id(s, "cutoff", 16000.f);
    free(play(s, 4800));
    double level[2];
    for (int i = 0; i < 2; i++) {
        prismo_sampler_note_on(s, i ? 80 : 40, 1.f);
        x = play(s, 9600);
        level[i] = rms(x + 2 * 4800, 4800, 0);
        free(x);
        prismo_sampler_all_sound_off(s);
    }
    CHECK(level[0] > 0.25 && level[1] < level[0] * 0.15);
    prismo_sampler_free(s);
    free(dc);
    free(hi);
}

/* how far the pitch goes to either side of `hz`, in semitones, over windows of 20 ms */
static void swing(const float *x, int frames, double hz, double *lo, double *hi) {
    *lo = 99, *hi = -99;
    for (int at = 0; at + 960 <= frames; at += 240) {
        double st = 12 * log2(freq_of(x, at, 960) / hz);
        if (st < *lo) *lo = st;
        if (st > *hi) *hi = st;
    }
}

static void test_motion(void) {
    prismo_sampler *s = plain();
    float *sine = make_sine(1000, RATE, 48000 * 4), *dc = make_dc(0.5f, 48000 * 4);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, prismo_sampler_add_sample(s, sine, 48000 * 4, 1, RATE));
    z.key_track = 0, z.key_hi = 59;
    CHECK(prismo_sampler_add_zone(s, &z) == 0);
    z.sample = prismo_sampler_add_sample(s, dc, 48000 * 4, 1, RATE);
    z.key_lo = 60, z.key_hi = 127;
    CHECK(prismo_sampler_add_zone(s, &z) == 1);

    /* vibrato: nothing, then half a semitone each way, five times a second */
    prismo_sampler_motion m;
    prismo_sampler_motion_init(&m);
    m.lfo[0].delay = 0.5f, m.lfo[0].rate = 5.f, m.lfo[0].pitch = 0.5f;
    CHECK(prismo_sampler_move_zone(s, 0, &m) == 0);
    CHECK(prismo_sampler_move_zone(s, 2, &m) == -1);
    double lo, hi;
    prismo_sampler_note_on(s, 40, 1.f);
    float *x = play(s, 48000);
    swing(x, 23000, 1000, &lo, &hi);
    NEAR(lo, 0, 0.03);
    NEAR(hi, 0, 0.03);
    swing(x + 2 * 25000, 22000, 1000, &lo, &hi);
    NEAR(lo, -0.5, 0.06);
    NEAR(hi, 0.5, 0.06);
    free(x);
    prismo_sampler_all_sound_off(s);

    /* the wheel brings more in, and the notes that are down go with it */
    prismo_sampler_route r = {.from = 1, .to = PRISMO_SAMPLER_TO_LFO_PITCH + 1, .hi = 1.f, .by = PRISMO_SAMPLER_FROM_NOTHING, .amount = 1.f};
    prismo_sampler_motion_init(&m);
    m.lfo[1].wave = PRISMO_SAMPLER_WAVE_TRIANGLE, m.lfo[1].rate = 5.f;
    prismo_sampler_move_zone(s, 0, &m);
    CHECK(prismo_sampler_route_zone(s, 0, &r, 1) == 0);
    prismo_sampler_note_on(s, 40, 1.f);
    x = play(s, 24000);
    swing(x, 23000, 1000, &lo, &hi);
    NEAR(hi - lo, 0, 0.05);
    free(x);
    prismo_sampler_control(s, 1, 1.f);
    x = play(s, 48000);
    swing(x + 2 * 4800, 40000, 1000, &lo, &hi);
    NEAR(lo, -1, 0.12);
    NEAR(hi, 1, 0.12);
    free(x);
    prismo_sampler_all_sound_off(s);

    /* tremolo, and a pitch envelope that falls an octave */
    prismo_sampler_motion_init(&m);
    m.lfo[2].wave = PRISMO_SAMPLER_WAVE_SQUARE, m.lfo[2].rate = 2.f, m.lfo[2].level = 6.f;
    prismo_sampler_move_zone(s, 1, &m);
    prismo_sampler_note_on(s, 80, 1.f);
    x = play(s, 24000);
    NEAR(x[2 * 6000], 0.5 * 1.9953, 0.01);
    NEAR(x[2 * 18000], 0.5 / 1.9953, 0.01);
    free(x);
    prismo_sampler_all_sound_off(s);
    prismo_sampler_motion_init(&m);
    m.penv_amount = 12.f, m.penv_decay = 0.1f;
    prismo_sampler_move_zone(s, 0, &m);
    prismo_sampler_control(s, 1, 0.f);
    prismo_sampler_note_on(s, 40, 1.f);
    x = play(s, 24000);
    CHECK(freq_of(x, 0, 300) > 1700);
    NEAR(freq_of(x, 12000, 9600), 1000, 2);
    free(x);
    prismo_sampler_all_sound_off(s);

    /* an expression pedal in dB, a crossfade, a time that goes by how hard it's hit */
    prismo_sampler_motion_init(&m);
    prismo_sampler_move_zone(s, 1, &m);
    const int none = PRISMO_SAMPLER_FROM_NOTHING;
    prismo_sampler_route rs[3] = {
        {.from = 11, .to = PRISMO_SAMPLER_TO_LEVEL, .curve = PRISMO_SAMPLER_CURVE_CONCAVE, .lo = 1.f, .hi = 0.f, .by = none, .amount = -96.f},
        {.from = 20, .to = PRISMO_SAMPLER_TO_GAIN, .curve = PRISMO_SAMPLER_CURVE_POWER, .lo = 0.5f, .hi = 0.f, .by = none, .amount = 1.f},
        {.from = PRISMO_SAMPLER_FROM_VELOCITY, .to = PRISMO_SAMPLER_TO_ATTACK, .lo = 1.f, .hi = 0.f, .by = none, .amount = 4.f},
    };
    CHECK(prismo_sampler_route_zone(s, 1, rs, 3) == 0);
    prismo_sampler_set_by_id(s, "amp_attack", 0.01f);
    prismo_sampler_note_on(s, 80, 0.5f);
    x = play(s, 9600);
    NEAR(x[2 * 960], 0.25, 0.02); /* four times as long at half the strength */
    NEAR(x[2 * 9000], 0.5, 0.001);
    free(x);
    prismo_sampler_control(s, 11, 0.5f);
    x = play(s, 9600);
    NEAR(20 * log10(x[2 * 9000] / 0.5), -12.04, 0.1);
    double jump = 0;
    for (int i = 1; i < 9600; i++) jump = fmax(jump, fabs(x[2 * i] - x[2 * i - 2]));
    CHECK(jump < 0.002); /* it slides there */
    free(x);
    prismo_sampler_control(s, 20, 0.25f);
    x = play(s, 9600);
    NEAR(20 * log10(x[2 * 9000] / 0.5), -12.04 - 3.01, 0.1);
    free(x);
    prismo_sampler_control(s, 20, 1.f);
    x = play(s, 9600);
    NEAR(x[2 * 9000], 0, 1e-4);
    free(x);
    prismo_sampler_all_sound_off(s);

    /* a zone that's for the pedal, and one that's the pedal's own noise */
    prismo_sampler_route on = {.from = 64, .to = PRISMO_SAMPLER_TO_PLAYS, .lo = 0.5f, .hi = 1.f, .by = none};
    CHECK(prismo_sampler_route_zone(s, 0, &on, 1) == 0);
    prismo_sampler_note_on(s, 40, 1.f);
    CHECK(prismo_sampler_readout(s, PRISMO_SAMPLER_READ_VOICES) == 0);
    prismo_sampler_control(s, 64, 1.f);
    CHECK(prismo_sampler_readout(s, PRISMO_SAMPLER_READ_VOICES) == 0);
    prismo_sampler_note_on(s, 40, 1.f);
    CHECK(prismo_sampler_readout(s, PRISMO_SAMPLER_READ_VOICES) == 1);
    prismo_sampler_all_sound_off(s);
    prismo_sampler_get_zone(s, 0, &z);
    z.trigger = PRISMO_SAMPLER_TRIGGER_CONTROL;
    CHECK(prismo_sampler_set_zone(s, 0, &z) == 0); /* it keeps its routes */
    prismo_sampler_control(s, 64, 0.f);
    CHECK(prismo_sampler_readout(s, PRISMO_SAMPLER_READ_VOICES) == 0);
    prismo_sampler_control(s, 64, 0.8f);
    prismo_sampler_control(s, 64, 0.9f);
    CHECK(prismo_sampler_readout(s, PRISMO_SAMPLER_READ_VOICES) == 1);

    /* what isn't a route isn't taken */
    r.to = PRISMO_SAMPLER_TOS;
    CHECK(prismo_sampler_route_zone(s, 0, &r, 1) == -1);
    r.to = 0, r.amount = NAN;
    CHECK(prismo_sampler_route_zone(s, 0, &r, 1) == -1);
    m.lfo[0].rate = INFINITY;
    CHECK(prismo_sampler_move_zone(s, 0, &m) == -1);
    prismo_sampler_control(s, 500, 1.f);
    prismo_sampler_control(s, 1, NAN);
    prismo_sampler_free(s);
    free(sine), free(dc);
}

int main(void) {
    test_shapes();
    test_motion();
    test_lifetime_and_params();
    test_samples_and_zones();
    test_pitch();
    test_ranges_and_crossfades();
    test_round_robin();
    test_loops();
    test_loop_fade();
    test_one_shot_and_choke();
    test_polyphony();
    test_release_trigger_and_pedal();
    test_streams();
    test_sharing();
    test_antialiasing();
    test_glide_and_envelopes();
    test_filter();
    test_levels_offsets_and_render();
    printf("%d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
