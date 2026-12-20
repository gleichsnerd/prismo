/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* state.c -- the plugin's state is a Prismo patch (docs/patch-format.md), so a project's saved
 * synth opens in the engine, Wish or the DAW as it is, and a patch file pasted in loads here.
 *
 * Every value is written, not only the ones off their default: a later engine that changes a
 * default must not change how an old project sounds. Reading follows the format's rules: keys
 * it doesn't know are skipped, parameters left out go to their defaults. */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

#define MAX_STATE (4u << 20)

/* ---- writing ---------------------------------------------------------------------------------- */

typedef struct buf {
    char *s;
    size_t len, cap;
} buf;

static void put(buf *b, const char *fmt, ...) {
    if (!b->s) return;
    for (;;) {
        va_list ap;
        va_start(ap, fmt);
        int n = vsnprintf(b->s + b->len, b->cap - b->len, fmt, ap);
        va_end(ap);
        if (n < 0) return;
        if (b->len + (size_t)n < b->cap) {
            b->len += (size_t)n;
            return;
        }
        char *t = realloc(b->s, b->cap * 2 + (size_t)n);
        if (!t) {
            free(b->s);
            b->s = NULL;
            return;
        }
        b->s = t;
        b->cap = b->cap * 2 + (size_t)n;
    }
}

static void put_string(buf *b, const char *s) {
    put(b, "\"");
    for (; *s; s++) {
        unsigned char c = (unsigned char)*s;
        if (c == '"' || c == '\\') put(b, "\\%c", c);
        else if (c < 0x20) put(b, "\\u%04x", c);
        else put(b, "%c", c);
    }
    put(b, "\"");
}

char *pc_patch_write(const pc_plugin *pc, const char *name) {
    buf b = {malloc(8192), 0, 8192};
    put(&b, "{\n \"version\": 1,\n \"module\": \"prism\",\n \"name\": ");
    put_string(&b, name ? name : "Prismo");
    put(&b, ",\n \"values\": {");
    for (int i = 0; i < pc->count; i++) {
        put(&b, "%s\n  ", i ? "," : "");
        put_string(&b, prismo_param_info(i)->id);
        put(&b, ": %.9g", (double)pc->values[i]);
    }
    put(&b, "\n }\n}\n");
    return b.s;
}

/* ---- reading: a small JSON reader that keeps only what a patch needs ---------------------------- */

typedef struct reader {
    const char *p, *end;
    int depth;
} reader;

static void ws(reader *r) {
    while (r->p < r->end && (*r->p == ' ' || *r->p == '\n' || *r->p == '\r' || *r->p == '\t')) r->p++;
}

static bool lit(reader *r, char c) {
    ws(r);
    if (r->p < r->end && *r->p == c) {
        r->p++;
        return true;
    }
    return false;
}

/* a string into out (escapes other than \" and \\ kept as written: ids never use them) */
static bool string(reader *r, char *out, size_t size) {
    if (!lit(r, '"')) return false;
    size_t n = 0;
    while (r->p < r->end && *r->p != '"') {
        char c = *r->p++;
        if (c == '\\' && r->p < r->end) c = *r->p++;
        if (out && n + 1 < size) out[n++] = c;
    }
    if (out && size) out[n] = 0;
    return lit(r, '"');
}

static bool number(reader *r, double *v) {
    ws(r);
    char tmp[64];
    size_t n = 0;
    while (r->p < r->end && n + 1 < sizeof tmp && strchr("+-0123456789.eE", *r->p)) tmp[n++] = *r->p++;
    tmp[n] = 0;
    char *e;
    *v = strtod(tmp, &e);
    return n > 0 && *e == 0;
}

static bool skip(reader *r) {
    ws(r);
    if (r->p >= r->end || ++r->depth > 64) return false;
    bool ok = true;
    char c = *r->p;
    if (c == '"') {
        ok = string(r, NULL, 0);
    } else if (c == '{' || c == '[') {
        r->p++;
        char close = c == '{' ? '}' : ']';
        if (!lit(r, close)) {
            do {
                if (c == '{' && (!string(r, NULL, 0) || !lit(r, ':'))) return false;
                if (!skip(r)) return false;
            } while (lit(r, ','));
            ok = lit(r, close);
        }
    } else if (c == 't' || c == 'f' || c == 'n') {
        while (r->p < r->end && *r->p >= 'a' && *r->p <= 'z') r->p++;
    } else {
        double v;
        ok = number(r, &v);
    }
    r->depth--;
    return ok;
}

static bool values(reader *r, float *out, int count) {
    if (!lit(r, '{')) return false;
    if (lit(r, '}')) return true;
    do {
        char id[128];
        if (!string(r, id, sizeof id) || !lit(r, ':')) return false;
        ws(r);
        int i = prismo_param_find(id);
        if (i >= 0 && i < count && r->p < r->end && *r->p != '"' && *r->p != '{' && *r->p != '[') {
            double v;
            if (!number(r, &v)) return false;
            const prismo_param *p = prismo_param_info(i);
            out[i] = v < p->min ? p->min : v > p->max ? p->max : (float)v;
        } else if (!skip(r)) {
            return false;
        }
    } while (lit(r, ','));
    return lit(r, '}');
}

int pc_patch_read(const char *json, size_t len, float *out, int count) {
    reader r = {json, json + len, 0};
    for (int i = 0; i < count; i++) out[i] = prismo_param_info(i)->def;
    if (!lit(&r, '{')) return -1;
    bool seen = false;
    if (!lit(&r, '}')) {
        do {
            char key[32];
            if (!string(&r, key, sizeof key) || !lit(&r, ':')) return -1;
            if (!strcmp(key, "values")) {
                if (!values(&r, out, count)) return -1;
                seen = true;
            } else if (!strcmp(key, "module")) {
                char m[32];
                if (!string(&r, m, sizeof m) || strcmp(m, "prism")) return -1; /* someone else's patch */
            } else if (!skip(&r)) {
                return -1;
            }
        } while (lit(&r, ','));
        if (!lit(&r, '}')) return -1;
    }
    return seen ? 0 : -1;
}

/* ---- the CLAP state extension ----------------------------------------------------------------- */

static bool state_save(const clap_plugin_t *plugin, const clap_ostream_t *stream) {
    const pc_plugin *pc = (const pc_plugin *)plugin->plugin_data;
    char *s = pc_patch_write(pc, NULL);
    if (!s) return false;
    size_t len = strlen(s), done = 0;
    while (done < len) {
        int64_t n = stream->write(stream, s + done, len - done);
        if (n <= 0) break;
        done += (size_t)n;
    }
    free(s);
    return done == len;
}

static bool state_load(const clap_plugin_t *plugin, const clap_istream_t *stream) {
    pc_plugin *pc = (pc_plugin *)plugin->plugin_data;
    size_t cap = 65536, len = 0;
    char *s = malloc(cap);
    if (!s) return false;
    for (;;) {
        if (len == cap) {
            if (cap >= MAX_STATE) break;
            char *t = realloc(s, cap * 2);
            if (!t) break;
            s = t;
            cap *= 2;
        }
        int64_t n = stream->read(stream, s + len, cap - len);
        if (n <= 0) break;
        len += (size_t)n;
    }
    float *vals = malloc(sizeof(float) * (size_t)pc->count);
    bool ok = vals && pc_patch_read(s, len, vals, pc->count) == 0;
    free(s);
    if (ok) {
        while (atomic_flag_test_and_set_explicit(&pc->lock, memory_order_acquire)) {
        }
        memcpy(pc->pending, vals, sizeof(float) * (size_t)pc->count);
        atomic_store_explicit(&pc->dirty, true, memory_order_release);
        atomic_flag_clear_explicit(&pc->lock, memory_order_release);
        if (!pc->engine) pc_take_pending(pc); /* nothing is playing: take it now */
        if (pc->host_params) pc->host_params->rescan(pc->host, CLAP_PARAM_RESCAN_VALUES);
    }
    free(vals);
    return ok;
}

const clap_plugin_state_t pc_state_ext = {state_save, state_load};
