/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* data/tables.c -- wavetables: the built-in one, and tables built off the audio thread */
#include "internal.h"

/* The built-in table, made once and shared by every oscillator of every Prism until one is
 * given its own: a megabyte and an FFT pass saved each time (a fifth of a second on a handheld). */
static float *g_builtin;
static int g_builtin_frames = -1;
static atomic_flag g_builtin_lock = ATOMIC_FLAG_INIT;
const float *pe_builtin_table(int *frames) {
    while (atomic_flag_test_and_set_explicit(&g_builtin_lock, memory_order_acquire)) {
    }
    if (!g_builtin) {
        float *t = (float *)calloc((size_t)64 * 2 * WT_N, sizeof(float));
        if (t && (g_builtin_frames = wt_builtin(t)) >= 0) g_builtin = t;
        else free(t);
    }
    atomic_flag_clear_explicit(&g_builtin_lock, memory_order_release);
    *frames = g_builtin_frames;
    return g_builtin;
}
void pe_free_table(float *t) {
    if (t != g_builtin) free(t);
}
void *pe_table_builder(void *arg) {
    struct tbuild *b = (struct tbuild *)arg;
    int count = 0;
    b->result = wt_load_table(b->data, b->frames, &count);
    b->count = count;
    free(b->data);
    b->data = NULL;
    atomic_store_explicit(&b->state, b->result ? 2 : 3, memory_order_release);
    return NULL;
}
void pe_table_settle(struct tbuild *b) { /* the thread done with; what it made still kept */
    if (b->started) pk_thread_join(b->th), b->started = 0;
}
void pe_table_drop(struct tbuild *b) {
    pe_table_settle(b);
    free(b->data), b->data = NULL;
    pe_free_table(b->result), b->result = NULL;
    atomic_store(&b->state, 0);
}
