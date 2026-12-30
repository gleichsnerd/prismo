/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* memory.c -- memory that's freed all at once, and tables in it. */
#include "internal.h"

#include <stdint.h>
#include <stdlib.h>

struct block {
    struct block *next;
    size_t used, size;
    max_align_t data[];
};
#define BLOCK 65536

int attempt(job *j, void (*what)(void *), void *with) {
    if (setjmp(j->back)) {
        if (j->file) fclose(j->file);
        j->file = NULL;
        return -1;
    }
    what(with);
    return 0;
}

void give_up(job *j, const char *why) {
    snprintf(j->why, sizeof j->why, "%s", why);
    longjmp(j->back, 1);
}

void job_free(job *j) {
    while (j->blocks) {
        struct block *next = j->blocks->next;
        free(j->blocks);
        j->blocks = next;
    }
}

void *take(job *j, size_t size) {
    const size_t one = sizeof(max_align_t);
    if (size > SIZE_MAX / 4) give_up(j, "there isn't the memory for it");
    size = (size + one - 1) / one * one;
    struct block *b = j->blocks;
    if (!b || b->size - b->used < size) {
        /* (A big one goes behind the block that's being filled, which has room yet.) */
        const size_t want = size > BLOCK / 4 ? size : BLOCK;
        struct block *new = calloc(1, sizeof *new + want);
        if (!new) give_up(j, "there isn't the memory for it");
        new->size = want;
        if (b && want == size)
            new->next = b->next, b->next = new;
        else
            new->next = b, j->blocks = new;
        b = new;
    }
    void *p = (char *)b->data + b->used;
    b->used += size;
    return p;
}

char *take_text(job *j, const char *s, size_t len) {
    char *to = take(j, len + 1);
    memcpy(to, s, len);
    return to;
}

char *joined(job *j, const char *a, const char *b) {
    const size_t n = strlen(a), m = strlen(b);
    char *to = take(j, n + m + 1);
    memcpy(to, a, n);
    memcpy(to + n, b, m);
    return to;
}

void *grown(job *j, void *all, int count, int *room, size_t size) {
    if (count < *room) return all;
    const int more = *room ? 2 * *room : 8;
    void *to = take(j, (size_t)more * size);
    if (count) memcpy(to, all, (size_t)count * size);
    *room = more;
    return to;
}

/* ---- tables ---- */

struct entry {
    const void *key;
    size_t len;
    int value;
};

static struct entry *slot(const table *t, const void *key, size_t len) {
    uint32_t h = 2166136261u;
    for (size_t i = 0; i < len; i++) h = (h ^ ((const unsigned char *)key)[i]) * 16777619u;
    for (uint32_t i = h ^ h >> 15;; i++) {
        struct entry *e = &t->all[i & (uint32_t)(t->room - 1)];
        if (!e->key || (e->len == len && !memcmp(e->key, key, len))) return e;
    }
}

int *table_find(const table *t, const void *key, size_t len) {
    struct entry *e = t->room ? slot(t, key, len) : NULL;
    return e && e->key ? &e->value : NULL;
}

int *table_put(job *j, table *t, const void *key, size_t len, int plain) {
    if (2 * (t->count + 1) > t->room) {
        table more = {take(j, (size_t)(t->room ? 2 * t->room : 64) * sizeof *more.all), t->count, t->room ? 2 * t->room : 64};
        for (int i = 0; i < t->room; i++)
            if (t->all[i].key) *slot(&more, t->all[i].key, t->all[i].len) = t->all[i];
        *t = more;
    }
    struct entry *e = slot(t, key, len);
    if (!e->key) {
        *e = (struct entry){take_text(j, key, len), len, plain};
        t->count++;
    }
    return &e->value;
}

const void *table_key(const table *t, int i) { return i >= 0 && i < t->room ? t->all[i].key : NULL; }
