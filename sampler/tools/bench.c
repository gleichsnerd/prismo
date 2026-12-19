/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* bench.c -- how long 64 voices of a stereo sample take, at high and draft quality, with
 * and without the filter. Prints the share of one core that real time would need. */
#define _POSIX_C_SOURCE 199309L
#include "prismo_sampler.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

#define RATE 48000.f
#define BLOCK 256

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}

static double run(int quality, int filter, int voices) {
    prismo_sampler *s = prismo_sampler_new(RATE, BLOCK);
    int frames = 10 * 48000;
    float *audio = malloc(sizeof(float) * 2 * frames);
    for (int i = 0; i < frames; i++) {
        audio[2 * i] = 0.3f * sinf(i * 0.031f) + 0.1f * sinf(i * 0.77f);
        audio[2 * i + 1] = 0.3f * sinf(i * 0.029f) + 0.1f * sinf(i * 0.81f);
    }
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, prismo_sampler_add_sample(s, audio, frames, 2, 44100.f));
    z.loop_mode = PRISMO_SAMPLER_LOOP_FORWARD;
    z.loop_start = 48000, z.loop_end = 400000, z.loop_fade = 4800;
    prismo_sampler_add_zone(s, &z);
    prismo_sampler_set_by_id(s, "polyphony", (float)voices);
    prismo_sampler_set_by_id(s, "quality", (float)quality);
    prismo_sampler_set_by_id(s, "filter", filter ? 2.f : 0.f);
    prismo_sampler_set_by_id(s, "cutoff", 2000.f);
    for (int v = 0; v < voices; v++) prismo_sampler_note_on(s, 36 + v % 48, 0.8f); /* down to +2 octaves */
    float out[2 * BLOCK];
    int seconds = 5, blocks = (int)(seconds * RATE / BLOCK);
    double t0 = now();
    for (int b = 0; b < blocks; b++) prismo_sampler_render(s, out, BLOCK);
    double took = now() - t0;
    prismo_sampler_free(s);
    free(audio);
    return took / seconds;
}

int main(void) {
    printf("64 voices, stereo, looping, share of one core:\n");
    printf("  high quality           %5.1f%%\n", 100 * run(1, 0, 64));
    printf("  high quality + LP 24   %5.1f%%\n", 100 * run(1, 1, 64));
    printf("  draft                  %5.1f%%\n", 100 * run(0, 0, 64));
    return 0;
}
