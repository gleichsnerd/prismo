/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* data/tables.c -- an oscillator's wavetable: the built-in one, one loaded now, or one built on a
 * thread of its own while the old one plays and swapped in at a commit */
#include "internal.h"

/* The built-in table, made once and shared by every oscillator of every engine until one is
 * given its own: a megabyte and an FFT pass saved each time (a fifth of a second on a handheld). */
static float *g_builtin;
static int g_builtin_frames = -1;
static atomic_flag g_builtin_lock = ATOMIC_FLAG_INIT;
const float *pe_builtin_table(int *frames) {
    while (atomic_flag_test_and_set_explicit(&g_builtin_lock, memory_order_acquire)) {
    }
    if (!g_builtin) {
        float *t = (float *)calloc((size_t)64 * 2 * WT_N, sizeof(float));
        if (t && (g_builtin_frames = pe_wt_builtin(t)) >= 0) g_builtin = t;
        else free(t);
    }
    atomic_flag_clear_explicit(&g_builtin_lock, memory_order_release);
    *frames = g_builtin_frames;
    return g_builtin;
}
/* Given back when the library is unloaded (a plugin host closing the plugin), not left behind. */
#if defined(__GNUC__)
__attribute__((destructor)) static void free_builtin(void) {
    free(g_builtin);
    g_builtin = NULL;
}
#endif
void pe_free_table(float *t) {
    if (t != g_builtin) free(t);
}
/* a table built off to the side: one thread each, started by pe_load_table_later */
static void *table_builder(void *arg) {
    struct tbuild *b = (struct tbuild *)arg;
    int count = 0;
    b->result = pe_wt_load(b->data, b->flen, b->n, &count);
    b->count = count;
    free(b->data);
    b->data = NULL;
    atomic_store_explicit(&b->state, b->result ? 2 : 3, memory_order_release);
    return NULL;
}
static void table_settle(struct tbuild *b) { /* the thread done with; what it made still kept */
    if (b->started) pe_thread_join(b->th), b->started = 0;
}
void pe_table_drop(struct tbuild *b) {
    table_settle(b);
    free(b->data), b->data = NULL;
    pe_free_table(b->result), b->result = NULL;
    atomic_store(&b->state, 0);
}
static void table_take(engine *m, int w, float *mip, int count) {
    pe_free_table(m->mip[w]);
    memset(m->mixed[w].made, 0, sizeof m->mixed[w].made);
    m->mip[w] = mip;
    m->frames[w] = count;
    for (int i = 0; i < POLY_VOICES; i++) memset(&m->v[i].mo[w], 0, sizeof m->v[i].mo[w]);
}

int pe_load_table(engine *m, int w, const float *frames, int flen, int count) {
    if (w < 0 || w >= NOSC) return -1;
    int made = 0;
    float *mip = pe_wt_load(frames, flen, count, &made);
    if (!mip) return -1;
    table_take(m, w, mip, made);
    return 0;
}

static void morph_take(engine *m, int w, float *mip, int count) {
    pe_free_table(m->mip2[w]);
    m->mip2[w] = mip, m->frames2[w] = count;
    for (int i = 0; i < POLY_VOICES; i++) memset(&m->v[i].mo[w], 0, sizeof m->v[i].mo[w]);
}
static int morph_room(engine *m) { /* where each voice's mixture goes */
    if (!m->between) m->between = (float *)calloc((size_t)POLY_VOICES * NOSC * (WT_N + 1), sizeof(float));
    return m->between ? 0 : -1;
}

/* the table MORPH goes to; NULL frames: none, and MORPH does nothing */
int pe_load_morph(engine *m, int w, const float *frames, int flen, int count) {
    if (w < 0 || w >= NOSC) return -1;
    int made = 0;
    float *mip = NULL;
    if (frames) {
        if (morph_room(m) || !(mip = pe_wt_load(frames, flen, count, &made))) return -1;
    }
    pe_table_drop(&m->bld[NOSC + w]);
    morph_take(m, w, mip, made);
    return 0;
}

/* the built-in table back, dropping one still being built */
int pe_builtin_back(engine *m, int w) {
    if (w < 0 || w >= NOSC) return -1;
    int frames;
    const float *bt = pe_builtin_table(&frames);
    if (!bt) return -1;
    pe_table_drop(&m->bld[w]);
    table_take(m, w, (float *)bt, frames);
    return 0;
}

/* what's been made for a place in bld put to use */
static void built_take(engine *m, int w) {
    struct tbuild *b = &m->bld[w];
    if (w < NOSC) table_take(m, w, b->result, b->count);
    else morph_take(m, w - NOSC, b->result, b->count);
    b->result = NULL;
    atomic_store(&b->state, 0);
}

/* w: an oscillator, for its own table; or NOSC on from it, for the one it morphs to */
int pe_load_table_later(engine *m, int w, const float *frames, int flen, int count) {
    if (w < 0 || w >= 2 * NOSC || count < 1 || (w >= NOSC && morph_room(m))) return -1;
    struct tbuild *b = &m->bld[w];
    pe_table_drop(b); /* one still being made for this oscillator: superseded */
    b->data = (float *)malloc(sizeof(float) * (size_t)flen * (size_t)count);
    if (!b->data) return -1;
    memcpy(b->data, frames, sizeof(float) * (size_t)flen * (size_t)count);
    b->flen = flen, b->n = count;
    atomic_store(&b->state, 1);
    if (pe_thread_start(&b->th, table_builder, b) == 0) {
        b->started = 1;
        return 0;
    }
    table_builder(b); /* no threads: made now, swapped in now */
    if (atomic_load(&b->state) != 2) return pe_table_drop(b), -1;
    built_take(m, w);
    return 0;
}

int pe_commit_tables(engine *m) {
    int bad = 0;
    for (int w = 0; w < 2 * NOSC; w++) {
        struct tbuild *b = &m->bld[w];
        int st = atomic_load_explicit(&b->state, memory_order_acquire);
        if (st == 2) {
            table_settle(b);
            built_take(m, w);
        } else if (st == 3) {
            pe_table_drop(b), bad = 1;
        }
    }
    return bad ? -1 : 0;
}

int pe_tables_pending(engine *m) {
    int k = 0;
    for (int w = 0; w < 2 * NOSC; w++) k += atomic_load_explicit(&m->bld[w].state, memory_order_acquire) == 1;
    return k;
}
