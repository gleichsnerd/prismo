/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* test_prismo_instruments.c -- the public API, and every instrument through it. Run by `make test`. */
#include "prismo_instruments.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0, checks = 0;
#define CHECK(cond, who)                                                                                 \
    do {                                                                                                 \
        checks++;                                                                                        \
        if (!(cond)) failures++, fprintf(stderr, "%s:%d: %s: %s\n", __FILE__, __LINE__, who, #cond); \
    } while (0)

#define RATE 48000
#define BLOCK 256
#define SECOND (RATE / BLOCK * BLOCK)
static float a[2 * 4 * SECOND], b[2 * 4 * SECOND];

/* something for the vocoder to listen to; silence for the rest */
static void under(const char *id, float *io, int frames) {
    memset(io, 0, sizeof(float) * 2 * (size_t)frames);
    if (strcmp(id, "vocoder")) return;
    for (int i = 0; i < frames; i++) io[2 * i] = io[2 * i + 1] = 0.3f * (float)(i % 300) / 300.f - 0.15f;
}
static double rms(const float *x, int from, int frames) {
    double s = 0;
    for (int i = 2 * from; i < 2 * (from + frames); i++) s += (double)x[i] * x[i];
    return sqrt(s / (2.0 * frames));
}
static int sane(const float *x, int frames, float most) {
    for (int i = 0; i < 2 * frames; i++)
        if (!isfinite(x[i]) || fabsf(x[i]) > most) return 0;
    return 1;
}
static void play(prismo_instrument *p, float *out, int frames, int block) {
    for (int at = 0; at < frames; at += block)
        prismo_instrument_render_add(p, out + 2 * at, frames - at < block ? frames - at : block);
}

static void test_list(void) {
    CHECK(prismo_instruments_count() == 22, "list");
    CHECK(!strcmp(prismo_instruments_version(), PRISMO_INSTRUMENTS_VERSION), "list");
    CHECK(prismo_instruments_find("kazoo") == -1 && prismo_instruments_find(NULL) == -1, "list");
    CHECK(!prismo_instruments_id(-1) && !prismo_instruments_params(999), "list");
    CHECK(!prismo_instrument_new("kazoo", RATE, BLOCK) && !prismo_instrument_new("harp", 0.f, BLOCK), "list");
    CHECK(!prismo_instrument_new("harp", NAN, BLOCK) && !prismo_instrument_new("harp", RATE, 0), "list");
    for (int i = 0; i < prismo_instruments_count(); i++) {
        const char *id = prismo_instruments_id(i);
        CHECK(prismo_instruments_find(id) == i, id);
        const prismo_instrument_param *q = prismo_instruments_params(i);
        for (int n = 0; n < prismo_instruments_param_count(i); n++) {
            CHECK(q[n].min < q[n].max && q[n].def >= q[n].min && q[n].def <= q[n].max, q[n].id);
            CHECK(!(q[n].flags & PRISMO_INSTRUMENT_LOG) || q[n].min > 0.f, q[n].id);
            for (int m = 0; m < n; m++) CHECK(strcmp(q[n].id, q[m].id), q[n].id);
        }
    }
}

static void test_every_instrument(void) {
    for (int i = 0; i < prismo_instruments_count(); i++) {
        const char *id = prismo_instruments_id(i);
        prismo_instrument *p = prismo_instrument_new(id, RATE, BLOCK);
        CHECK(p && prismo_instrument_index(p) == i, id);
        if (!p) continue;

        under(id, a, SECOND);
        const double before = rms(a, 0, SECOND);
        play(p, a, SECOND, BLOCK);
        if (before == 0.0) CHECK(rms(a, 0, SECOND) < 1e-6, id); /* silent until it's played */

        under(id, a, 2 * SECOND);
        prismo_instrument_note_on(p, 57, 0.9f);
        play(p, a, 2 * SECOND, BLOCK);
        CHECK(sane(a, 2 * SECOND, 4.f), id);
        CHECK(rms(a, 0, 2 * SECOND) > 0.002, id);

        prismo_instrument_reset(p);
        under(id, b, SECOND);
        play(p, b, SECOND, BLOCK);
        if (before == 0.0) CHECK(rms(b, 0, SECOND) < 1e-6, id); /* and after a reset */
        prismo_instrument_free(p);

        /* a new one plays the same notes the same way, sample for sample */
        prismo_instrument *q = prismo_instrument_new(id, RATE, BLOCK);
        under(id, a, SECOND), under(id, b, SECOND);
        prismo_instrument *r = prismo_instrument_new(id, RATE, BLOCK);
        prismo_instrument_note_on(q, 50, 0.7f), prismo_instrument_note_on(r, 50, 0.7f);
        play(q, a, SECOND, BLOCK), play(r, b, SECOND, BLOCK);
        CHECK(!memcmp(a, b, sizeof(float) * 2 * SECOND), id);
        prismo_instrument_free(q), prismo_instrument_free(r);
    }
}

/* every control at both ends, a crowd of notes, and every kind of event: loud, since
 * twelve low notes at full tilt are, but nothing runs away */
static void test_extremes(void) {
    for (int i = 0; i < prismo_instruments_count(); i++) {
        const char *id = prismo_instruments_id(i);
        const prismo_instrument_param *q = prismo_instruments_params(i);
        for (int n = 0; n < prismo_instruments_param_count(i); n++)
            for (int end = 0; end < 2; end++) {
                prismo_instrument *p = prismo_instrument_new(id, RATE, BLOCK);
                prismo_instrument_set(p, n, end ? 1e9f : -1e9f);
                CHECK(prismo_instrument_get(p, n) == (end ? q[n].max : q[n].min), q[n].id);
                under(id, a, SECOND / 4);
                for (int k = 0; k < 12; k++) prismo_instrument_note_on(p, 24 + 7 * k, 1.f);
                play(p, a, SECOND / 8, BLOCK);
                prismo_instrument_bend(p, 2.f), prismo_instrument_note_bend(p, 24, -1.f);
                prismo_instrument_pressure(p, -1, 1.f), prismo_instrument_slide(p, 31, 1.f);
                prismo_instrument_tune(p, 24, 0.5f), prismo_instrument_tune(p, -1, 0.f), prismo_instrument_polyphony(p, 2);
                prismo_instrument_all_off(p);
                play(p, a + 2 * (SECOND / 8), SECOND / 8, BLOCK);
                CHECK(sane(a, SECOND / 4, 100.f), q[n].id);
                prismo_instrument_free(p);
            }
    }
}

static void test_notes(void) {
    prismo_instrument *p = prismo_instrument_new("organ", RATE, BLOCK);
    CHECK(prismo_instrument_set_by_id(p, "env_release", 50.f) == 0 && prismo_instrument_set_by_id(p, "nothing", 1.f) == -1, "organ");
    prismo_instrument_set(p, 0, NAN); /* ignored */
    CHECK(isfinite(prismo_instrument_get(p, 0)), "organ");
    prismo_instrument_note_on(p, 60, 0.8f);
    prismo_instrument_note_on(p, 200, 0.8f); /* no such key */
    prismo_instrument_render(p, a, SECOND);  /* longer than a block */
    prismo_instrument_note_off(p, 60);
    prismo_instrument_render(p, b, SECOND);
    CHECK(rms(a, SECOND / 2, SECOND / 2) > 0.01 && rms(b, SECOND / 2, SECOND / 2) < 1e-4, "organ");
    prismo_instrument_free(p);
}

static float tone[1024 * 200];
static const float *stream_block(void *self, int stream, int block) {
    return (void)self, stream == 3 && block < 200 ? tone + 1024 * block : NULL;
}
static int stream_frames(void *self, int stream) { return (void)self, stream == 3 ? 1024 * 200 : 0; }

static void test_samples(void) {
    for (int i = 0; i < 1024 * 200; i++) tone[i] = 0.5f * sinf(6.2831853f * 220.f * (float)i / RATE);
    const prismo_instrument_streams streams = {NULL, 1024, stream_block, stream_frames};
    prismo_instrument *p = prismo_instrument_new("drone", RATE, BLOCK), *q = prismo_instrument_new("drone", RATE, BLOCK);
    CHECK(prismo_instruments_samples(prismo_instrument_index(p)) == 4 && prismo_instruments_samples(0) == 0, "drone");
    CHECK(prismo_instrument_load_sample(p, 4, tone, 9000, RATE, 57) < 0 && prismo_instrument_load_sample(p, 0, tone, 3, RATE, 57) < 0, "drone");
    CHECK(prismo_instrument_load_stream(q, 0, 3, RATE, 57) < 0, "drone"); /* no streams yet */
    prismo_instrument_set_streams(q, &streams);
    CHECK(prismo_instrument_load_stream(q, 0, 2, RATE, 57) < 0 && prismo_instrument_load_stream(q, 0, 3, RATE, 57) == 0, "drone");
    CHECK(prismo_instrument_load_sample(p, 0, tone, 1024 * 200, RATE, 57) == 0, "drone");
    prismo_instrument *both[2] = {p, q};
    float *out[2] = {a, b};
    for (int k = 0; k < 2; k++) {
        prismo_instrument_set_by_id(both[k], "s1_type", 7.f); /* SAMPLE 1 */
        prismo_instrument_note_on(both[k], 57, 0.8f);
        prismo_instrument_render(both[k], out[k], SECOND);
    }
    CHECK(rms(a, 0, SECOND) > 0.01 && !memcmp(a, b, sizeof(float) * 2 * SECOND), "drone"); /* memory or stream, the same */
    prismo_instrument_free(p), prismo_instrument_free(q);

    p = prismo_instrument_new("harp", RATE, BLOCK);
    CHECK(prismo_instrument_load_sample(p, 0, tone, 9000, RATE, 57) < 0, "harp");
    prismo_instrument_free(p);
}

int main(void) {
    test_list();
    test_every_instrument();
    test_extremes();
    test_notes();
    test_samples();
    printf("%d checks, %d failed\n", checks, failures);
    return failures != 0;
}
