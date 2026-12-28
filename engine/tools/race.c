// SPDX-License-Identifier: GPL-3.0-or-later
// race: the engine under ThreadSanitizer. Voices are shared with three worker threads while another
// thread reads the readouts, as a screen does, and wavetables are built off to the side and swapped
// in between blocks.
//
//   make race
//
// Prints "clean" and exits 0 when ThreadSanitizer found nothing; it prints its own report otherwise.
#include "prismo_engine.h"

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>

#define BLOCK 256
#define TABLE_LEN 2048
#define TABLES 32

static atomic_int stop;
static prismo *synth;

// The readouts the render writes; the ones a load sets are read on the thread that loads.
static void *screen(void *arg)
{
    static const int what[] = {0, 1, 4, 6, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 23, 24, 25,
                               30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41};
    volatile float seen = 0.f;
    while (!atomic_load(&stop))
        for (size_t k = 0; k < sizeof(what) / sizeof(what[0]); k++)
            seen = prismo_readout(synth, what[k]);
    (void)seen;
    return arg;
}

int main(void)
{
    static const struct {
        const char *id;
        float v;
    } patch[] = {{"a_unison", 16}, {"b_level", 0.5f}, {"b_unison", 16}, {"c_level", 0.5f}, {"c_unison", 8},
                 {"a_warp_mode", 10}, {"a_warp", 0.5f}, {"f2_type", 14}, {"fx1_type", 1}, {"fx2_type", 2},
                 {"fx2_place", 1}, {"bus1_send", 0.5f}, {"fx3_type", 13}, {"fx3_place", 3}, {"amp_curve_a", 0.5f},
                 {"mod1_source", 4}, {"mod1_dest", 17}, {"mod1_amount", 0.4f}};
    static float out[2 * BLOCK], table[TABLE_LEN * TABLES];
    synth = prismo_new(48000.f, BLOCK);
    if (!synth)
        return 1;
    prismo_set_limits(synth, 16, 4.f, 3);
    for (size_t k = 0; k < sizeof(patch) / sizeof(patch[0]); k++)
        prismo_set(synth, prismo_param_find(patch[k].id), patch[k].v);
    for (int i = 0; i < TABLE_LEN * TABLES; i++)
        table[i] = sinf(6.2831853f * (float)(i % TABLE_LEN) / TABLE_LEN * (float)(1 + i / TABLE_LEN % 7));

    pthread_t reader;
    pthread_create(&reader, NULL, screen, NULL);
    for (int round = 0; round < 40; round++) {
        for (int n = 0; n < 8; n++)
            prismo_note_on(synth, 48 + n * 3 + round % 5, 0.8f);
        if (round % 10 == 3)
            prismo_load_wavetable_later(synth, PRISMO_OSC_B, table, TABLE_LEN, TABLES);
        for (int b = 0; b < 40; b++)
            prismo_render(synth, out, BLOCK);
        if (round % 10 == 7)
            prismo_commit_wavetables(synth);
        for (int n = 0; n < 8; n++)
            prismo_note_off(synth, 48 + n * 3 + round % 5);
    }
    atomic_store(&stop, 1);
    pthread_join(reader, NULL);
    prismo_free(synth);
    puts("clean");
    return 0;
}
