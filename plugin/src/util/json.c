/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* json.c -- a small JSON reader (a tree) and writer, for patches and plugin state */
#include "json.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- reading ---------------------------------------------------------------------------------- */

typedef struct rd {
    const char *p, *end;
    int depth;
} rd;

static void ws(rd *r) {
    while (r->p < r->end && (*r->p == ' ' || *r->p == '\n' || *r->p == '\r' || *r->p == '\t')) r->p++;
}

static bool eat(rd *r, char c) {
    ws(r);
    if (r->p < r->end && *r->p == c) {
        r->p++;
        return true;
    }
    return false;
}

static int hex4(const char *s) {
    int v = 0;
    for (int i = 0; i < 4; i++) {
        char c = s[i];
        v <<= 4;
        if (c >= '0' && c <= '9') v |= c - '0';
        else if (c >= 'a' && c <= 'f') v |= c - 'a' + 10;
        else if (c >= 'A' && c <= 'F') v |= c - 'A' + 10;
        else return -1;
    }
    return v;
}

static size_t utf8(char *o, unsigned cp) {
    if (cp < 0x80) return o[0] = (char)cp, 1;
    if (cp < 0x800) return o[0] = (char)(0xc0 | cp >> 6), o[1] = (char)(0x80 | (cp & 63)), 2;
    if (cp < 0x10000)
        return o[0] = (char)(0xe0 | cp >> 12), o[1] = (char)(0x80 | (cp >> 6 & 63)), o[2] = (char)(0x80 | (cp & 63)), 3;
    o[0] = (char)(0xf0 | cp >> 18), o[1] = (char)(0x80 | (cp >> 12 & 63));
    o[2] = (char)(0x80 | (cp >> 6 & 63)), o[3] = (char)(0x80 | (cp & 63));
    return 4;
}

static char *string(rd *r) {
    if (!eat(r, '"')) return NULL;
    const char *s = r->p;
    while (r->p < r->end && *r->p != '"') r->p += (*r->p == '\\' && r->p + 1 < r->end) ? 2 : 1;
    if (r->p >= r->end) return NULL;
    size_t n = (size_t)(r->p - s);
    char *out = malloc(n + 1), *o = out;
    if (!out) return NULL;
    for (const char *q = s; q < r->p; q++) {
        if (*q != '\\') {
            *o++ = *q;
            continue;
        }
        q++;
        switch (*q) {
        case 'n': *o++ = '\n'; break;
        case 't': *o++ = '\t'; break;
        case 'r': *o++ = '\r'; break;
        case 'b': *o++ = '\b'; break;
        case 'f': *o++ = '\f'; break;
        case 'u': {
            int cp = r->p - q >= 5 ? hex4(q + 1) : -1;
            if (cp < 0) {
                free(out);
                return NULL;
            }
            q += 4;
            if (cp >= 0xd800 && cp < 0xdc00 && r->p - q >= 7 && q[1] == '\\' && q[2] == 'u') {
                int lo = hex4(q + 3);
                if (lo >= 0xdc00 && lo < 0xe000) {
                    cp = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00);
                    q += 6;
                }
            }
            o += utf8(o, (unsigned)cp); /* never longer than the escape it replaces */
            break;
        }
        default: *o++ = *q; break; /* \" \\ \/ */
        }
    }
    *o = 0;
    r->p++;
    return out;
}

static bool value(rd *r, js *v);

static bool push(js *v, int *cap, js **slot) {
    if (v->count == *cap) {
        int nc = *cap ? *cap * 2 : 8;
        js *k = realloc(v->kids, sizeof(js) * (size_t)nc);
        if (!k) return false;
        v->kids = k;
        *cap = nc;
    }
    *slot = &v->kids[v->count];
    memset(*slot, 0, sizeof **slot);
    return true;
}

static bool container(rd *r, js *v, bool obj) {
    char close = obj ? '}' : ']';
    int cap = 0;
    v->type = obj ? JS_OBJ : JS_ARR;
    if (eat(r, close)) return true;
    do {
        js *k;
        if (!push(v, &cap, &k)) return false;
        v->count++;
        if (obj && (!(k->key = string(r)) || !eat(r, ':'))) return false;
        if (!value(r, k)) return false;
    } while (eat(r, ','));
    return eat(r, close);
}

static bool value(rd *r, js *v) {
    ws(r);
    if (r->p >= r->end || ++r->depth > 64) return false;
    bool ok = true;
    char c = *r->p;
    if (c == '{' || c == '[') {
        r->p++;
        ok = container(r, v, c == '{');
    } else if (c == '"') {
        v->type = JS_STR;
        ok = (v->str = string(r)) != NULL;
    } else if (r->end - r->p >= 4 && !memcmp(r->p, "true", 4)) {
        v->type = JS_BOOL, v->num = 1, r->p += 4;
    } else if (r->end - r->p >= 5 && !memcmp(r->p, "false", 5)) {
        v->type = JS_BOOL, v->num = 0, r->p += 5;
    } else if (r->end - r->p >= 4 && !memcmp(r->p, "null", 4)) {
        v->type = JS_NULL, r->p += 4;
    } else {
        char tmp[64];
        size_t n = 0;
        while (r->p < r->end && n + 1 < sizeof tmp && strchr("+-0123456789.eE", *r->p)) tmp[n++] = *r->p++;
        tmp[n] = 0;
        char *e;
        v->type = JS_NUM;
        v->num = strtod(tmp, &e);
        ok = n > 0 && *e == 0;
    }
    r->depth--;
    return ok;
}

static void release(js *v) {
    for (int i = 0; i < v->count; i++) release(&v->kids[i]);
    free(v->kids);
    free(v->str);
    free(v->key);
}

js *js_parse(const char *text, size_t len) {
    js *v = calloc(1, sizeof *v);
    if (!v) return NULL;
    rd r = {text, text + len, 0};
    if (!value(&r, v) || (ws(&r), r.p != r.end)) {
        js_free(v);
        return NULL;
    }
    return v;
}

void js_free(js *v) {
    if (!v) return;
    release(v);
    free(v);
}

const js *js_get(const js *obj, const char *key) {
    if (!obj || obj->type != JS_OBJ) return NULL;
    for (int i = obj->count - 1; i >= 0; i--) /* the last of a repeated key wins, as in most readers */
        if (!strcmp(obj->kids[i].key, key)) return &obj->kids[i];
    return NULL;
}

const js *js_at(const js *v, int i) {
    return v && (v->type == JS_ARR || v->type == JS_OBJ) && i >= 0 && i < v->count ? &v->kids[i] : NULL;
}

double js_num(const js *v, double def) { return v && (v->type == JS_NUM || v->type == JS_BOOL) ? v->num : def; }

const char *js_str(const js *v) { return v && v->type == JS_STR ? v->str : NULL; }

/* ---- writing ---------------------------------------------------------------------------------- */

void jw_init(jw *w) {
    w->cap = 8192;
    w->len = 0;
    w->s = malloc(w->cap);
    w->failed = !w->s;
    if (w->s) w->s[0] = 0;
}

char *jw_take(jw *w) {
    char *s = w->failed ? NULL : w->s;
    if (w->failed) free(w->s);
    w->s = NULL;
    return s;
}

static bool grow(jw *w, size_t need) {
    if (w->len + need < w->cap) return true;
    size_t nc = w->cap * 2 + need;
    char *t = realloc(w->s, nc);
    if (!t) {
        w->failed = true;
        return false;
    }
    w->s = t;
    w->cap = nc;
    return true;
}

void jw_raw(jw *w, const char *fmt, ...) {
    if (w->failed) return;
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(NULL, 0, fmt, ap);
    va_end(ap);
    if (n < 0 || !grow(w, (size_t)n + 1)) return;
    va_start(ap, fmt);
    vsnprintf(w->s + w->len, w->cap - w->len, fmt, ap);
    va_end(ap);
    w->len += (size_t)n;
}

void jw_string(jw *w, const char *s) {
    if (w->failed) return;
    size_t n = strlen(s);
    if (!grow(w, n * 6 + 3)) return;
    char *o = w->s + w->len;
    *o++ = '"';
    for (; *s; s++) {
        unsigned char c = (unsigned char)*s;
        if (c == '"' || c == '\\') *o++ = '\\', *o++ = (char)c;
        else if (c == '\n') *o++ = '\\', *o++ = 'n';
        else if (c < 0x20) o += sprintf(o, "\\u%04x", c);
        else *o++ = (char)c;
    }
    *o++ = '"';
    *o = 0;
    w->len = (size_t)(o - w->s);
}

void jw_key(jw *w, const char *key, bool first, int indent) {
    jw_raw(w, "%s\n%*s", first ? "" : ",", indent, "");
    jw_string(w, key);
    jw_raw(w, ": ");
}
