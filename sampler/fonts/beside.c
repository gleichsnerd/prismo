/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* beside.c -- finding an .sfz's recordings, whatever case or slashes they were written with. */
#include "internal.h"

struct folder {
    table names;  /* in small letters, to which it is */
    char **paths;
    int count, room;
};

/* Small letters, as far as what most languages of Europe are written with. */
static char *small(job *j, const char *s, size_t len) {
    char *to = take_text(j, s, len);
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)to[i], last = i ? (unsigned char)to[i - 1] : 0;
        if (c >= 'A' && c <= 'Z') to[i] = (char)(c + 32);
        if (last == 0xc3 && c >= 0x80 && c <= 0x9e && c != 0x97) to[i] = (char)(c + 32);
    }
    return to;
}

void beside_init(beside *b, job *j, const char *path) {
    memset(b, 0, sizeof *b);
    b->j = j;
    size_t n = strlen(path);
#ifdef _WIN32
    while (n && path[n - 1] != '/' && path[n - 1] != '\\' && path[n - 1] != ':') n--;
#else
    while (n && path[n - 1] != '/') n--;
#endif
    b->home = take_text(j, path, n); /* with its slash */
}

struct listing {
    job *j;
    struct folder *f;
    const char *at;
};
static void list_one(void *with, const char *name) {
    struct listing *l = with;
    struct folder *f = l->f;
    if (!strcmp(name, ".") || !strcmp(name, "..")) return;
    const size_t n = strlen(name);
    f->paths = grown(l->j, f->paths, f->count, &f->room, sizeof *f->paths);
    f->paths[f->count] = joined(l->j, l->at, name);
    table_put(l->j, &f->names, small(l->j, name, n), n, f->count++);
}

/* `at` is a folder with its slash, or nothing for the one we're in. */
static const char *in_folder(beside *b, const char *at, const char *part, size_t len) {
    int *which = table_put(b->j, &b->folders, at, strlen(at), -1);
    if (*which < 0) {
        b->all = grown(b->j, b->all, b->count, &b->room, sizeof *b->all);
        struct folder *f = &b->all[b->count];
        memset(f, 0, sizeof *f);
        *which = b->count++;
        struct listing l = {b->j, f, at};
        disk_list(*at ? at : ".", list_one, &l);
    }
    const struct folder *f = &b->all[*which];
    const int *i = table_find(&f->names, small(b->j, part, len), len);
    return i ? f->paths[*i] : NULL;
}

char *beside_find(beside *b, const char *name) {
    /* As it's written, without the steps that go nowhere, so that one file always has one name. */
    char *n = take_text(b->j, name, strlen(name)), *to = n;
    for (char *c = n; *c; c++)
        if (*c == '\\') *c = '/';
    for (const char *c = n; *c;) {
        const char *end = strchr(c, '/');
        const size_t len = end ? (size_t)(end - c) : strlen(c);
        const int nothing = (!len && c != n) || (len == 1 && *c == '.');
        const char *next = c + len + (end != NULL);
        if (!nothing) memmove(to, c, (size_t)(next - c)), to += next - c;
        c = next;
    }
    *to = 0;
    int alone = *n == '/';
#ifdef _WIN32
    alone |= *n && n[1] == ':';
#endif
    char *straight = alone ? n : joined(b->j, b->home, n);
    if (disk_is_file(straight)) return straight;

    const char *at = b->home;
    for (const char *c = n; *c;) {
        const char *end = strchr(c, '/');
        const size_t len = end ? (size_t)(end - c) : strlen(c);
        if (len == 2 && !memcmp(c, "..", 2))
            at = joined(b->j, at, "../");
        else if (len) {
            const char *found = in_folder(b, at, c, len);
            if (!found) return NULL;
            at = end && end[1] ? joined(b->j, found, "/") : found;
        }
        if (!end) break;
        c = end + 1;
    }
    return disk_is_file(at) ? (char *)at : NULL;
}
