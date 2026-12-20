/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* ring.h -- a one-writer, one-reader queue of small messages: the editor (main thread) to the
 * audio thread, without locks or allocation. */
#ifndef PU_RING_H
#define PU_RING_H

#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>

enum { PU_MSG_BEGIN, PU_MSG_SET, PU_MSG_END, PU_MSG_NOTE, PU_MSG_STEP, PU_MSG_LENGTH, PU_MSG_ZONE };

typedef struct pu_msg {
    int kind;
    int a, b, c; /* a parameter, or a note; a pattern, pad and step */
    float value;
} pu_msg;

#define PU_RING_SIZE 2048 /* a power of two */

typedef struct pu_ring {
    pu_msg m[PU_RING_SIZE];
    atomic_uint head, tail; /* written by the writer, by the reader */
} pu_ring;

static inline bool pu_ring_push(pu_ring *r, const pu_msg *m) {
    unsigned h = atomic_load_explicit(&r->head, memory_order_relaxed);
    unsigned t = atomic_load_explicit(&r->tail, memory_order_acquire);
    if (h - t >= PU_RING_SIZE) return false; /* full: dropped */
    r->m[h & (PU_RING_SIZE - 1)] = *m;
    atomic_store_explicit(&r->head, h + 1, memory_order_release);
    return true;
}

static inline bool pu_ring_pop(pu_ring *r, pu_msg *m) {
    unsigned t = atomic_load_explicit(&r->tail, memory_order_relaxed);
    unsigned h = atomic_load_explicit(&r->head, memory_order_acquire);
    if (t == h) return false;
    *m = r->m[t & (PU_RING_SIZE - 1)];
    atomic_store_explicit(&r->tail, t + 1, memory_order_release);
    return true;
}

#endif
