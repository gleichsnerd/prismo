/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* json.h -- just enough JSON for patches: a reader that builds a small tree, and a writer.
 * Strings keep their UTF-8; \uXXXX escapes are decoded. Depth is capped at 64. */
#ifndef PU_JSON_H
#define PU_JSON_H

#include <stdbool.h>
#include <stddef.h>

typedef enum { JS_NULL, JS_BOOL, JS_NUM, JS_STR, JS_ARR, JS_OBJ } js_type;

typedef struct js {
    js_type type;
    double num;         /* JS_NUM, JS_BOOL (0 or 1) */
    char *str;          /* JS_STR */
    char *key;          /* this value's key, inside an object */
    struct js *kids;    /* JS_ARR, JS_OBJ: `count` children */
    int count;
} js;

/* The tree for `text`, or NULL if it isn't JSON (or is nested too deep). */
js *js_parse(const char *text, size_t len);
void js_free(js *v);

/* A member of an object, or NULL. */
const js *js_get(const js *obj, const char *key);
/* An array's (or object's) nth child, or NULL. */
const js *js_at(const js *v, int i);
/* A number (or bool) as a double, else `def`. */
double js_num(const js *v, double def);
/* A string, else NULL. */
const char *js_str(const js *v);

/* ---- writing ---- */

typedef struct jw {
    char *s;
    size_t len, cap;
    bool failed;
} jw;

void jw_init(jw *w);
/* The text, handed over (free it); NULL if writing ran out of memory. */
char *jw_take(jw *w);
void jw_raw(jw *w, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
void jw_string(jw *w, const char *s);
/* `"key": ` with a comma before it unless `first` */
void jw_key(jw *w, const char *key, bool first, int indent);

#endif
