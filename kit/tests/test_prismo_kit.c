/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* test_prismo_kit.c -- the public API, end to end. Run by `make test`. */
#include "prismo_kit.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0, checks = 0;
#define CHECK(cond)                                                                         \
    do {                                                                                    \
        checks++;                                                                           \
        if (!(cond)) failures++, fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #cond); \
    } while (0)
#define NEAR(a, b, tol) CHECK(fabs((double)(a) - (double)(b)) <= (tol))

#define RATE 48000.f
#define BLOCK 256
#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

static float *play(prismo_kit *k, int frames, int block) {
    float *out = calloc((size_t)frames * 2, sizeof(float));
    for (int at = 0; at < frames; at += block) prismo_kit_render(k, out + 2 * at, frames - at < block ? frames - at : block);
    return out;
}
static double rms(const float *x, int from, int frames) {
    double s = 0;
    for (int i = from; i < from + frames; i++) s += (double)x[2 * i] * x[2 * i] + (double)x[2 * i + 1] * x[2 * i + 1];
    return sqrt(s / (2.0 * frames));
}
static int finite_all(const float *x, int frames) {
    for (int i = 0; i < 2 * frames; i++)
        if (!isfinite(x[i])) return 0;
    return 1;
}
static int voices(prismo_kit *k) { return (int)prismo_kit_readout(k, PRISMO_KIT_READ_VOICES); }
static float *dc(float v, int frames) {
    float *x = malloc(sizeof(float) * frames);
    for (int i = 0; i < frames; i++) x[i] = v;
    return x;
}
/* the frames at which the left channel goes from silence to sound */
static int onsets(const float *x, int frames, int *at, int cap) {
    int n = 0, was = 0;
    for (int i = 0; i < frames && n < cap; i++) {
        int on = fabsf(x[2 * i]) > 1e-6f;
        if (on && !was) at[n++] = i;
        was = on;
    }
    return n;
}
/* a kit whose pad 0 plays a short square of DC, 100 frames long: each hit is easy to find */
static prismo_kit *dc_kit(void) {
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    float *a = dc(0.5f, 100);
    prismo_kit_pad_add_layer(k, 0, a, 100, 1, 0, 0.f, 1.f, 0);
    prismo_kit_pad_set_by_id(k, 0, "vel_amp", 0.f);
    prismo_kit_pad_set_by_id(k, 0, "voices", 8.f);
    free(a);
    return k;
}
static const prismo_kit_step HIT = {1.f, 1.f, 0, 1, 0.f};

/* ---- tests ---- */

static void test_lifetime_and_params(void) {
    CHECK(prismo_kit_new(0.f, 256) == NULL);
    CHECK(prismo_kit_new(RATE, 0) == NULL);
    { /* any rate a host might ask for, up to 4 MHz (plugin validators try 1.23 MHz) */
        prismo_kit *hi = prismo_kit_new(1234567.8f, 256);
        CHECK(hi != NULL);
        float buf[512];
        prismo_kit_trigger(hi, 0, 1.f);
        prismo_kit_render(hi, buf, 256);
        int finite = 1;
        for (int i = 0; i < 512; i++) finite &= buf[i] == buf[i] && buf[i] < 100.f && buf[i] > -100.f;
        CHECK(finite);
        prismo_kit_free(hi);
        CHECK(prismo_kit_new(5e6f, 256) == NULL);
    }
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    CHECK(k != NULL);
    CHECK(strcmp(prismo_kit_version(), "0.2.0") == 0);
    for (int i = 0; i < prismo_kit_pad_param_count(); i++) {
        const prismo_kit_param *p = prismo_kit_pad_param_info(i);
        CHECK(p && p->id && p->label && p->unit && p->min <= p->def && p->def <= p->max);
        CHECK(prismo_kit_pad_param_find(p->id) == i);
        if (p->choices) CHECK(p->choice_names && p->max == p->choices - 1);
    }
    for (int i = 0; i < prismo_kit_param_count(); i++) {
        const prismo_kit_param *p = prismo_kit_param_info(i);
        CHECK(p && prismo_kit_param_find(p->id) == i && prismo_kit_get(k, i) == p->def);
    }
    CHECK(prismo_kit_pad_param_info(-1) == NULL && prismo_kit_param_info(99) == NULL);
    CHECK(prismo_kit_pad_set_by_id(k, 0, "nope", 1.f) == -1 && prismo_kit_set_by_id(k, "nope", 1.f) == -1);
    int lvl = prismo_kit_pad_param_find("level");
    prismo_kit_pad_set(k, 3, lvl, 99.f);
    CHECK(prismo_kit_pad_get(k, 3, lvl) == 12.f);
    prismo_kit_pad_set(k, 3, lvl, NAN);
    CHECK(prismo_kit_pad_get(k, 3, lvl) == 12.f);
    prismo_kit_pad_set(k, 99, lvl, 0.f); /* no such pad: ignored */
    prismo_kit_set_by_id(k, "tempo", 1000.f);
    CHECK(prismo_kit_get(k, prismo_kit_param_find("tempo")) == 300.f);

    /* the starter kit */
    CHECK(strcmp(prismo_kit_pad_name(k, 0), "Kick") == 0 && prismo_kit_pad_model(k, 0) == PRISMO_KIT_MODEL_KICK);
    CHECK(strcmp(prismo_kit_model_name(PRISMO_KIT_MODEL_HAT), "Hat") == 0 && prismo_kit_model_name(99) == NULL);
    CHECK(prismo_kit_pad_note(k, 0) == 36 && prismo_kit_pad_note(k, 15) == 51);
    CHECK(prismo_kit_pad_set_name(k, 2, "A very long name for a snare drum, longer than fits") == 0);
    CHECK(strlen(prismo_kit_pad_name(k, 2)) == 31);
    CHECK(prismo_kit_pad_set_note(k, 2, 200) == -1 && prismo_kit_pad_set_model(k, 2, 99) == -1);
    float *out = play(k, 1024, BLOCK);
    CHECK(rms(out, 0, 1024) == 0.0 && voices(k) == 0);
    free(out);
    prismo_kit_free(k);
    prismo_kit_free(NULL);
}

static void test_every_pad_sounds_and_ends(void) {
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    for (int p = 0; p < PRISMO_KIT_PADS; p++) {
        prismo_kit_reset(k);
        prismo_kit_trigger(k, p, 1.f);
        float *out = play(k, 4800, BLOCK);
        CHECK(rms(out, 0, 4800) > 0.005);
        CHECK(finite_all(out, 4800));
        float peak = 0;
        for (int i = 0; i < 2 * 4800; i++) peak = fmaxf(peak, fabsf(out[i]));
        CHECK(peak < 1.5f);
        free(out);
        out = play(k, 6 * 48000, 4096); /* the crash is the longest: 2.5 s */
        CHECK(voices(k) == 0);
        free(out);
    }
    /* every model, at the ends of its controls, stays finite */
    for (int m = 1; m < PRISMO_KIT_MODELS; m++) {
        prismo_kit_pad_set_model(k, 7, m);
        for (int e = 0; e < 2; e++) {
            const char *ids[] = {"tune", "decay", "tone", "snap", "drive", "resonance"};
            for (int i = 0; i < 6; i++) {
                const prismo_kit_param *p = prismo_kit_pad_param_info(prismo_kit_pad_param_find(ids[i]));
                prismo_kit_pad_set_by_id(k, 7, ids[i], e ? p->max : p->min);
            }
            prismo_kit_pad_set_by_id(k, 7, "filter", 1.f);
            prismo_kit_trigger(k, 7, 1.f);
            float *out = play(k, 9600, BLOCK);
            CHECK(finite_all(out, 9600));
            free(out);
            prismo_kit_cut(k);
        }
    }
    prismo_kit_free(k);
}

/* frequency from upward zero crossings */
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

static void test_tuning(void) {
    /* a kick with no sweep sits at 50 Hz, an octave up at 100 */
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    prismo_kit_pad_set_by_id(k, 0, "tone", 0.f);
    prismo_kit_pad_set_by_id(k, 0, "snap", 0.f);
    prismo_kit_pad_set_by_id(k, 0, "decay", 5.f);
    prismo_kit_trigger(k, 0, 1.f);
    float *out = play(k, 24000, BLOCK);
    NEAR(freq_of(out, 2400, 19200), 50.0, 0.5);
    free(out);
    prismo_kit_pad_set_by_id(k, 0, "tune", 12.f);
    prismo_kit_trigger(k, 0, 1.f);
    out = play(k, 24000, BLOCK);
    NEAR(freq_of(out, 2400, 19200), 100.0, 1.0);
    free(out);
    prismo_kit_free(k);
}

/* a kick or a tom is struck with a thud, not a click: next to nothing of it is high, and less with less snap */
static double edge(int pad, float snap) {
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    prismo_kit_pad_set_by_id(k, pad, "snap", snap);
    prismo_kit_trigger(k, pad, 0.85f);
    float *out = play(k, 4800, BLOCK);
    /* what's left of the left channel after three one-pole high passes at 3 kHz, against the whole */
    const float a = expf(-2.f * (float)M_PI * 3000.f / RATE);
    float was[3] = {0}, y[3] = {0}, high = 0.f, all = 0.f;
    for (int i = 0; i < 4800; i++) {
        float x = out[2 * i];
        if (fabsf(x) > all) all = fabsf(x);
        for (int p = 0; p < 3; p++) {
            y[p] = a * (y[p] + x - was[p]);
            was[p] = x;
            x = y[p];
        }
        if (fabsf(x) > high) high = fabsf(x);
    }
    free(out);
    prismo_kit_free(k);
    CHECK(all > 0.1f);
    return high / all;
}
static void test_drums_dont_click(void) {
    const int pads[] = {0, 6, 7, 8, 13}; /* the kick, the toms and the boom */
    for (int i = 0; i < 5; i++) {
        CHECK(edge(pads[i], 0.4f) < 0.02);
        CHECK(edge(pads[i], 1.f) < 0.15);
        CHECK(edge(pads[i], 0.f) < edge(pads[i], 0.4f) && edge(pads[i], 0.4f) < edge(pads[i], 1.f));
    }
}

static void test_samples_layers_and_round_robin(void) {
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    float *soft = dc(0.1f, 4800), *hard = dc(0.4f, 4800), *hard2 = dc(0.3f, 4800);
    CHECK(prismo_kit_pad_add_layer(k, 99, soft, 4800, 1, 0, 0, 1, 0) == -1);
    CHECK(prismo_kit_pad_add_layer(k, 5, soft, 4800, 1, 0, 0.f, 0.5f, 0) == 0);
    CHECK(prismo_kit_pad_model(k, 5) == PRISMO_KIT_MODEL_SAMPLE);
    CHECK(prismo_kit_pad_add_layer(k, 5, hard, 4800, 1, 0, 0.51f, 1.f, 1) == 1);
    CHECK(prismo_kit_pad_add_layer(k, 5, hard2, 4800, 1, 0, 0.51f, 1.f, 2) == 2);
    CHECK(prismo_kit_pad_layer_count(k, 5) == 3);
    prismo_kit_pad_set_by_id(k, 5, "vel_amp", 0.f);
    prismo_kit_pad_set_by_id(k, 5, "pan", 0.f);
    prismo_kit_pad_set_by_id(k, 5, "choke", 0.f);
    prismo_kit_reset(k);
    prismo_kit_trigger(k, 5, 0.3f);
    float *out = play(k, 5120, BLOCK);
    NEAR(out[2 * 400], 0.1f, 1e-4);
    free(out);
    float want[4] = {0.4f, 0.3f, 0.4f, 0.3f};
    for (int i = 0; i < 4; i++) {
        prismo_kit_trigger(k, 5, 0.9f);
        out = play(k, 5120, BLOCK);
        NEAR(out[2 * 400], want[i], 1e-4); /* the two hard takes take turns */
        free(out);
    }
    /* decay shorter than the sample cuts it short; the longest lets it play out */
    prismo_kit_reset(k);
    prismo_kit_pad_set_by_id(k, 5, "decay", 0.02f);
    prismo_kit_trigger(k, 5, 0.3f);
    out = play(k, 4000, BLOCK);
    CHECK(fabsf(out[2 * 3000]) < 1e-3f);
    free(out);
    prismo_kit_pad_set_by_id(k, 5, "decay", 10.f);
    prismo_kit_trigger(k, 5, 0.3f);
    out = play(k, 4000, BLOCK);
    NEAR(out[2 * 3000], 0.1f, 1e-4);
    free(out);
    /* gate mode: letting go stops it; one-shot ignores note off */
    prismo_kit_reset(k);
    prismo_kit_note_on(k, prismo_kit_pad_note(k, 5), 0.3f);
    prismo_kit_note_off(k, prismo_kit_pad_note(k, 5));
    out = play(k, 2400, BLOCK);
    NEAR(out[2 * 2000], 0.1f, 1e-4);
    free(out);
    prismo_kit_pad_set_by_id(k, 5, "mode", 1.f);
    prismo_kit_reset(k);
    prismo_kit_note_on(k, prismo_kit_pad_note(k, 5), 0.3f);
    out = play(k, 480, BLOCK);
    free(out);
    prismo_kit_note_off(k, prismo_kit_pad_note(k, 5));
    out = play(k, 9600, BLOCK);
    CHECK(fabsf(out[2 * 9000]) < 1e-4f);
    free(out);
    /* clearing the layers silences the pad */
    prismo_kit_pad_clear_layers(k, 5);
    CHECK(prismo_kit_pad_layer_count(k, 5) == 0);
    prismo_kit_trigger(k, 5, 1.f);
    out = play(k, 512, BLOCK);
    CHECK(rms(out, 0, 512) == 0.0);
    free(out);
    /* and a synth model again */
    CHECK(prismo_kit_pad_set_model(k, 5, PRISMO_KIT_MODEL_HAT) == 0);
    prismo_kit_trigger(k, 5, 1.f);
    out = play(k, 512, BLOCK);
    CHECK(rms(out, 0, 512) > 0.001);
    free(out);
    free(soft), free(hard), free(hard2);
    prismo_kit_free(k);
}

static void test_choke_mute_solo_strip(void) {
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    /* pads 4 (closed) and 5 (open) share choke group 1 */
    prismo_kit_trigger(k, 5, 1.f);
    float *out = play(k, 4800, BLOCK);
    CHECK(voices(k) == 1);
    free(out);
    prismo_kit_trigger(k, 4, 1.f);
    out = play(k, 480, BLOCK);
    CHECK(voices(k) == 1); /* the open hat is gone, faded */
    free(out);
    prismo_kit_cut(k);
    out = play(k, 480, BLOCK);
    CHECK(voices(k) == 0);
    free(out);
    prismo_kit_free(k);

    /* level, pan, sends, mute, solo and stems on a DC pad */
    k = dc_kit();
    float *stems[PRISMO_KIT_PADS] = {0};
    float *main = calloc(2 * 512, sizeof(float)), *sa = calloc(2 * 512, sizeof(float)), *sb = calloc(2 * 512, sizeof(float));
    stems[0] = calloc(2 * 512, sizeof(float));
    stems[3] = calloc(2 * 512, sizeof(float));
    prismo_kit_outputs o = {main, {sa, sb}, {0}};
    o.pads[0] = stems[0], o.pads[3] = stems[3];
    float *long_dc = dc(0.5f, 48000);
    prismo_kit_pad_clear_layers(k, 0);
    prismo_kit_pad_add_layer(k, 0, long_dc, 48000, 1, 0, 0, 1, 0);
    prismo_kit_pad_set_by_id(k, 0, "level", -6.0206f);
    prismo_kit_pad_set_by_id(k, 0, "pan", 0.5f);
    prismo_kit_pad_set_by_id(k, 0, "send_a", 0.5f);
    prismo_kit_reset(k);
    prismo_kit_trigger(k, 0, 1.f);
    prismo_kit_trigger(k, 3, 1.f); /* a clap alongside, for the stems */
    prismo_kit_render_outputs(k, &o, 512);
    NEAR(main[2 * 300], 0.125f + stems[3][2 * 300], 1e-4);
    NEAR(stems[0][2 * 300], 0.125f, 1e-4);    /* panned half right: the left side down 6 dB */
    NEAR(stems[0][2 * 300 + 1], 0.25f, 1e-4);
    NEAR(sa[2 * 300], 0.125f, 1e-4); /* post-fader, before the pan; the clap sends nothing */
    CHECK(fabsf(sb[2 * 300]) < 1e-6f);
    int ok = 1; /* the stems add up to the main mix */
    for (int i = 0; i < 2 * 512; i++) ok &= fabsf(main[i] - stems[0][i] - stems[3][i]) < 1e-5f;
    CHECK(ok);
    /* mute glides to silence */
    prismo_kit_pad_set_by_id(k, 3, "mute", 1.f);
    prismo_kit_pad_set_by_id(k, 0, "mute", 1.f);
    prismo_kit_render_outputs(k, &o, 512);
    CHECK(fabsf(main[2 * 500]) < 1e-6f && fabsf(main[2 * 10]) > 0.01f);
    /* solo: only soloed pads */
    prismo_kit_pad_set_by_id(k, 0, "mute", 0.f);
    prismo_kit_pad_set_by_id(k, 3, "mute", 0.f);
    prismo_kit_pad_set_by_id(k, 0, "solo", 1.f);
    prismo_kit_render_outputs(k, &o, 512);
    prismo_kit_render_outputs(k, &o, 512);
    NEAR(main[2 * 500 + 1], 0.25f, 1e-4);
    CHECK(fabsf(stems[3][2 * 500]) < 1e-6f);
    /* drive and the filter keep it finite and change it */
    prismo_kit_pad_set_by_id(k, 0, "drive", 24.f);
    prismo_kit_render_outputs(k, &o, 512);
    prismo_kit_render_outputs(k, &o, 512);
    CHECK(main[2 * 500 + 1] > 0.25f && main[2 * 500 + 1] <= 0.5f + 1e-4f); /* pushed up, never past the level */
    free(main), free(sa), free(sb), free(stems[0]), free(stems[3]), free(long_dc);
    prismo_kit_free(k);
}

static void test_sequencer_timing(void) {
    /* 120 BPM, sixteenths: a step every 6000 frames; the hits land on the frame, at any block size */
    int blocks[3] = {64, 1000, 4096};
    float *first = NULL;
    for (int b = 0; b < 3; b++) {
        prismo_kit *k = dc_kit();
        for (int s = 0; s < 16; s += 2) prismo_kit_set_step(k, 0, 0, s, &HIT);
        prismo_kit_play(k, 1);
        CHECK(prismo_kit_playing(k));
        float *out = play(k, 96000 + 6000 * 4, blocks[b]);
        int at[64], n = onsets(out, 96000 + 24000, at, 64);
        CHECK(n == 10);
        int ok = 1;
        for (int i = 0; i < n; i++) ok &= at[i] == i * 12000;
        CHECK(ok);
        if (!first) first = out;
        else {
            CHECK(memcmp(first, out, sizeof(float) * 2 * 120000) == 0);
            free(out);
        }
        prismo_kit_free(k);
    }
    free(first);

    /* swing pushes the odd steps late; nudge moves one step; ratchet splits it; flam adds a grace hit */
    prismo_kit *k = dc_kit();
    prismo_kit_set_by_id(k, "swing", 0.625f);
    prismo_kit_step st = HIT;
    prismo_kit_set_step(k, 0, 0, 0, &st);
    prismo_kit_set_step(k, 0, 0, 1, &st);            /* odd: swung a quarter of a step late = 1500 frames */
    st.nudge = 0.25f;
    prismo_kit_set_step(k, 0, 0, 4, &st);            /* a quarter step late = 1500 frames */
    st.nudge = 0.f, st.ratchet = 3;
    prismo_kit_set_step(k, 0, 0, 8, &st);            /* three hits, 2000 frames apart */
    st.ratchet = 1, st.flam = 1;
    prismo_kit_set_step(k, 0, 0, 12, &st);           /* a grace hit 18 ms (864 frames) before */
    prismo_kit_play(k, 1);
    float *out = play(k, 96000, 333);
    int at[64], n = onsets(out, 96000, at, 64);
    int want[] = {0, 7500, 25500, 48000, 50000, 52000, 72000 - 864, 72000};
    CHECK(n == 8);
    int ok = n == 8;
    for (int i = 0; i < n && i < 8; i++) ok &= at[i] == want[i];
    CHECK(ok);
    NEAR(out[2 * (72000 - 864 + 10)], 0.5f, 1e-3); /* vel_amp is 0 here, so the flam's half velocity still reads 0.5 */
    free(out);
    prismo_kit_free(k);
}

static void test_sequencer_patterns_and_chance(void) {
    prismo_kit *k = dc_kit();
    /* pattern 0: step 0 only; pattern 1, eight steps long: steps 0 and 4 */
    prismo_kit_set_step(k, 0, 0, 0, &HIT);
    prismo_kit_set_step(k, 1, 0, 0, &HIT);
    prismo_kit_set_step(k, 1, 0, 4, &HIT);
    CHECK(prismo_kit_set_length(k, 1, 8) == 0 && prismo_kit_length(k, 1) == 8);
    CHECK(prismo_kit_set_length(k, 1, 65) == -1);
    prismo_kit_play(k, 1);
    float *out = play(k, 48000, BLOCK);
    free(out);
    CHECK(prismo_kit_readout(k, PRISMO_KIT_READ_STEP) == 8.f);
    prismo_kit_queue_pattern(k, 1);
    CHECK(prismo_kit_readout(k, PRISMO_KIT_READ_PATTERN) == 0.f); /* not yet: at the end of this one */
    out = play(k, 96000 + 48000, BLOCK);                          /* to the end of pattern 0, then pattern 1 twice */
    int at[64], n = onsets(out, 144000, at, 64);
    CHECK(prismo_kit_readout(k, PRISMO_KIT_READ_PATTERN) == 1.f);
    int want[] = {48000, 72000, 96000, 120000};
    CHECK(n == 4);
    int ok = n == 4;
    for (int i = 0; i < 4 && i < n; i++) ok &= at[i] == want[i];
    CHECK(ok);
    free(out);

    /* locate: jump to step 4 of pattern 1 and hear it at once */
    prismo_kit_locate(k, 1.0);
    out = play(k, 100, BLOCK);
    CHECK(out[2 * 0] > 0.4f);
    free(out);
    NEAR(prismo_kit_position(k), 1.0 + 100.0 / 24000.0, 1e-9);

    /* stopped: no hits; queue switches at once */
    prismo_kit_play(k, 0);
    CHECK(prismo_kit_readout(k, PRISMO_KIT_READ_STEP) == -1.f);
    prismo_kit_queue_pattern(k, 0);
    CHECK(prismo_kit_readout(k, PRISMO_KIT_READ_PATTERN) == 0.f);
    prismo_kit_free(k);

    /* chance: about half the time, the same each run, and not at all at 0 */
    int counts[2];
    for (int run = 0; run < 2; run++) {
        k = dc_kit();
        prismo_kit_step st = HIT;
        st.chance = 0.5f;
        for (int s = 0; s < 16; s++) prismo_kit_set_step(k, 0, 0, s, &st);
        st.chance = 0.f;
        prismo_kit_set_step(k, 0, 1, 0, &st);
        prismo_kit_pad_set_by_id(k, 1, "level", -60.f); /* pad 1 must stay silent anyway */
        prismo_kit_play(k, 1);
        out = play(k, 48000 * 25, 4096); /* 200 steps */
        int hits = 0, was = 0;
        for (int i = 0; i < 48000 * 25; i++) {
            int on = fabsf(out[2 * i]) > 1e-6f;
            hits += on && !was;
            was = on;
        }
        counts[run] = hits;
        free(out);
        prismo_kit_free(k);
    }
    CHECK(counts[0] > 80 && counts[0] < 120);
    CHECK(counts[0] == counts[1]);
}

static void test_tempo_wrap_and_long_run(void) {
    /* 64 steps at 300 BPM, thirty-seconds, ratchets of 8 on every pad: busy, still finite and on time */
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    prismo_kit_set_by_id(k, "tempo", 300.f);
    prismo_kit_set_by_id(k, "steps_per_beat", 4.f);
    prismo_kit_set_length(k, 0, 64);
    prismo_kit_step st = HIT;
    st.ratchet = 8;
    st.velocity = 0.3f;
    for (int p = 0; p < PRISMO_KIT_PADS; p++)
        for (int s = p % 3; s < 64; s += 3) prismo_kit_set_step(k, 0, p, s, &st);
    prismo_kit_set_by_id(k, "volume", -24.f);
    prismo_kit_play(k, 1);
    float *out = play(k, 48000 * 4, 512);
    CHECK(finite_all(out, 48000 * 4));
    CHECK(rms(out, 0, 48000 * 4) > 0.001);
    free(out);
    prismo_kit_free(k);
}

int main(void) {
    test_lifetime_and_params();
    test_every_pad_sounds_and_ends();
    test_tuning();
    test_drums_dont_click();
    test_samples_layers_and_round_robin();
    test_choke_mute_solo_strip();
    test_sequencer_timing();
    test_sequencer_patterns_and_chance();
    test_tempo_wrap_and_long_run();
    printf("%d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
