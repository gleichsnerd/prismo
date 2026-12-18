// SPDX-License-Identifier: GPL-3.0-or-later
// bench: times a heavy patch (8 voices, unison 8 on all three oscillators, a full FX rack)
// rendered on one thread, and prints the best of several runs as a multiple of real time.
//
//   cc -O2 tools/bench.c -Iinclude build/libprismo_engine.a -lm -lpthread -o build/bench
#define _POSIX_C_SOURCE 199309L
#include "prismo_engine.h"
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

#define RATE 48000
#define BLOCK 256
#define SECONDS 4

static void set(prismo *p, const char *name, float v)
{
    int i = prismo_param_find(name);
    if (i >= 0)
        prismo_set_now(p, i, v);
}

static double now(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}

int main(void)
{
    static float out[BLOCK * 2];
    double best = 1e9;
    for (int run = 0; run < 5; run++) {
        prismo *p = prismo_new(RATE, BLOCK);
        prismo_set_limits(p, 16, 4.0f, 0);
        set(p, "a_unison", 8);
        set(p, "b_level", 0.7f);
        set(p, "b_unison", 8);
        set(p, "c_level", 0.5f);
        set(p, "c_unison", 8);
        set(p, "f2_type", 5);
        // reverb, delay, chorus, phaser, compressor, distortion, EQ, hall
        static const int fx[] = { 1, 2, 3, 5, 6, 9, 8, 15 };
        for (int s = 0; s < 8; s++) {
            char name[32];
            snprintf(name, sizeof name, "fx%d_type", s + 1);
            set(p, name, fx[s]);
        }
        static const int notes[] = { 36, 48, 55, 60, 64, 67, 71, 74 };
        for (int n = 0; n < 8; n++)
            prismo_note_on(p, notes[n], 0.8f);
        double t0 = now();
        for (int f = 0; f < RATE * SECONDS; f += BLOCK)
            prismo_render(p, out, BLOCK);
        double t = now() - t0;
        if (t < best)
            best = t;
        prismo_free(p);
    }
    printf("%.3f s for %d s of audio: %.1fx real time\n", best, SECONDS, SECONDS / best);
    return 0;
}
