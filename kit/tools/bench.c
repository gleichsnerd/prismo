/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* bench.c -- a busy kit: every pad on every other step at 174 BPM, four of them playing
 * stereo samples, filters and drive on. Prints the share of one core real time needs. */
#define _POSIX_C_SOURCE 199309L
#include "prismo_kit.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}

int main(void) {
    prismo_kit *k = prismo_kit_new(48000.f, 256);
    int frames = 24000;
    float *audio = malloc(sizeof(float) * 2 * frames);
    for (int i = 0; i < frames; i++) audio[2 * i] = audio[2 * i + 1] = 0.5f * sinf(i * 0.02f) * expf(-i / 8000.f);
    for (int p = 12; p < 16; p++) prismo_kit_pad_add_layer(k, p, audio, frames, 2, 44100.f, 0.f, 1.f, 0);
    prismo_kit_set_by_id(k, "tempo", 174.f);
    prismo_kit_step st = {0.8f, 1.f, 0, 1, 0.f};
    for (int p = 0; p < PRISMO_KIT_PADS; p++) {
        prismo_kit_pad_set_by_id(k, p, "filter", 1.f);
        prismo_kit_pad_set_by_id(k, p, "cutoff", 6000.f);
        prismo_kit_pad_set_by_id(k, p, "drive", 6.f);
        for (int s = p % 2; s < 16; s += 2) prismo_kit_set_step(k, 0, p, s, &st);
    }
    prismo_kit_play(k, 1);
    float out[512];
    int seconds = 10, blocks = seconds * 48000 / 256;
    double t0 = now();
    for (int b = 0; b < blocks; b++) prismo_kit_render(k, out, 256);
    printf("busy kit, 16 pads at 174 BPM: %.1f%% of one core\n", 100 * (now() - t0) / seconds);
    prismo_kit_free(k);
    free(audio);
    return 0;
}
