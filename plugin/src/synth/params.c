/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.c -- the synth's parameters: every engine parameter, then a wavetable choice for each
 * oscillator (built in, one of the factory tables, or the one the loaded patch brought).
 *
 * A CLAP id is a hash of the parameter's id string ("f1_cutoff"), not its position, so a
 * parameter added or moved in a later engine keeps every saved automation lane pointing at the
 * right knob. The tests check that no two ids collide. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../util/blob.h"
#include "internal.h"

static int nocase(const char *a, const char *b) {
    for (;; a++, b++) {
        int x = (*a >= 'A' && *a <= 'Z') ? *a + 32 : *a, y = (*b >= 'A' && *b <= 'Z') ? *b + 32 : *b;
        if (x != y || !x) return x - y;
    }
}

static const char *const table_ids[] = {"a_table", "b_table", "c_table"};
static const char *const table_labels[] = {"A TABLE", "B TABLE", "C TABLE"};

uint32_t sy_hash_id(const char *s) { /* FNV-1a, kept to 31 bits so it never reaches CLAP_INVALID_ID */
    uint32_t h = 2166136261u;
    for (; *s; s++) h = (h ^ (uint8_t)*s) * 16777619u;
    return h & 0x7fffffffu;
}

int sy_table_choices(void) { return pu_factory_tables_count + 2; }

const char *sy_table_choice_name(int c) {
    if (c == 0) return "BUILT-IN";
    if (c > 0 && c <= pu_factory_tables_count) return pu_factory_tables[c - 1].name;
    if (c == pu_factory_tables_count + 1) return "PATCH";
    return NULL;
}

bool sy_param_describe(int i, const char **id, const char **label, float *min, float *max, float *def,
                       bool *stepped) {
    int ec = prismo_param_count();
    if (i < 0 || i >= ec + SY_TABLE_PARAMS) return false;
    if (i < ec) {
        const prismo_param *p = prismo_param_info(i);
        *id = p->id, *label = p->label, *min = p->min, *max = p->max, *def = p->def;
        *stepped = (p->flags & (PRISMO_PARAM_STEPPED | PRISMO_PARAM_TOGGLE)) != 0;
    } else {
        *id = table_ids[i - ec], *label = table_labels[i - ec];
        *min = 0, *max = (float)(sy_table_choices() - 1), *def = SY_TABLE_BUILTIN, *stepped = true;
    }
    return true;
}

int sy_param_index(const sy_plugin *s, clap_id id) {
    for (int i = 0; i < s->count; i++) /* a few hundred: a scan beats keeping a table in step */
        if (s->ids[i] == id) return i;
    return -1;
}

static float clamp_to(int i, float v) {
    const char *id, *label;
    float lo = 0, hi = 0, def = 0;
    bool stepped = false;
    sy_param_describe(i, &id, &label, &lo, &hi, &def, &stepped);
    if (stepped) v = roundf(v);
    return v < lo ? lo : v > hi ? hi : v;
}

static void to_engine(sy_plugin *s, int i, bool now) {
    if (!s->engine || i >= s->engine_count) return;
    float v = s->values[i] + s->mods[i];
    if (now) prismo_set_now(s->engine, i, v); /* the engine clamps */
    else prismo_set(s->engine, i, v);
}

void sy_param_set(sy_plugin *s, int i, float value, bool now) {
    if (i < 0 || i >= s->count) return;
    s->values[i] = clamp_to(i, value);
    s->changed = true;
    if (i >= s->engine_count) s->tables_dirty[i - s->engine_count] = true;
    else to_engine(s, i, now);
}

void sy_publish(sy_plugin *s) {
    if (!s->changed || !sy_try_lock(s)) return; /* never wait on the audio thread: next block */
    memcpy(s->shown, s->values, sizeof(float) * (size_t)s->count);
    s->changed = false;
    sy_unlock(s);
}

void sy_param_mod(sy_plugin *s, int i, float amount) {
    if (i < 0 || i >= s->engine_count) return;
    s->mods[i] = amount;
    to_engine(s, i, false);
}

/* ---- the CLAP extension ------------------------------------------------------------------------ */

static uint32_t params_count(const clap_plugin_t *plugin) {
    return (uint32_t)((const sy_plugin *)plugin->plugin_data)->count;
}

static bool params_info(const clap_plugin_t *plugin, uint32_t index, clap_param_info_t *info) {
    const sy_plugin *s = (const sy_plugin *)plugin->plugin_data;
    const char *id, *label;
    float lo = 0, hi = 0, def = 0;
    bool stepped = false;
    if ((int)index >= s->count || !sy_param_describe((int)index, &id, &label, &lo, &hi, &def, &stepped)) return false;
    memset(info, 0, sizeof *info);
    info->id = s->ids[index];
    info->flags = CLAP_PARAM_IS_AUTOMATABLE;
    if (stepped) info->flags |= CLAP_PARAM_IS_STEPPED;
    else info->flags |= CLAP_PARAM_IS_MODULATABLE;
    if ((int)index < s->engine_count && prismo_param_per_note((int)index)) /* the voice's own copy */
        info->flags |= CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID | CLAP_PARAM_IS_MODULATABLE_PER_KEY;
    info->min_value = lo;
    info->max_value = hi;
    info->default_value = def;
    snprintf(info->name, sizeof info->name, "%s", label);
    const char *us = strchr(id, '_'); /* group by prefix: "f1_cutoff" -> "f1" */
    if (us) snprintf(info->module, sizeof info->module, "%.*s", (int)(us - id), id);
    return true;
}

static bool params_value(const clap_plugin_t *plugin, clap_id id, double *value) {
    const sy_plugin *s = (const sy_plugin *)plugin->plugin_data;
    int i = sy_param_index(s, id);
    if (i < 0) return false;
    /* a patch loaded but not yet taken in by the audio thread already counts */
    *value = atomic_load_explicit(&s->dirty, memory_order_acquire) ? s->pending[i] : s->values[i];
    return true;
}

/* the nth choice in a stepped engine parameter's unit ("SINE|TRIANGLE|SAW") */
static const char *nth_choice(const char *unit, int n, int *len) {
    const char *c = unit;
    for (int k = 0; k < n; k++) {
        c = strchr(c, '|');
        if (!c) return NULL;
        c++;
    }
    const char *e = strchr(c, '|');
    *len = e ? (int)(e - c) : (int)strlen(c);
    return c;
}

static bool params_value_to_text(const clap_plugin_t *plugin, clap_id id, double value, char *out, uint32_t size) {
    const sy_plugin *s = (const sy_plugin *)plugin->plugin_data;
    int i = sy_param_index(s, id);
    if (i < 0 || size == 0) return false;
    if (i >= s->engine_count) {
        const char *n = sy_table_choice_name((int)lround(value));
        snprintf(out, size, "%s", n ? n : "?");
        return true;
    }
    const prismo_param *p = prismo_param_info(i);
    if (p->flags & PRISMO_PARAM_TOGGLE) {
        snprintf(out, size, "%s", value >= 0.5 ? "On" : "Off");
    } else if ((p->flags & PRISMO_PARAM_STEPPED) && strchr(p->unit, '|')) {
        int len;
        const char *c = nth_choice(p->unit, (int)lround(value), &len);
        if (c) snprintf(out, size, "%.*s", len, c);
        else snprintf(out, size, "%d", (int)lround(value));
    } else if (p->flags & PRISMO_PARAM_STEPPED) {
        snprintf(out, size, "%d%s%s", (int)lround(value), *p->unit ? " " : "", p->unit);
    } else {
        double a = fabs(value);
        const char *fmt = a >= 1000 ? "%.0f%s%s" : a >= 100 ? "%.1f%s%s" : a >= 10 ? "%.2f%s%s" : "%.3f%s%s";
        snprintf(out, size, fmt, value, *p->unit ? " " : "", p->unit);
    }
    return true;
}

static bool params_text_to_value(const clap_plugin_t *plugin, clap_id id, const char *text, double *value) {
    const sy_plugin *s = (const sy_plugin *)plugin->plugin_data;
    int i = sy_param_index(s, id);
    if (i < 0) return false;
    if (i >= s->engine_count) {
        for (int c = 0; c < sy_table_choices(); c++)
            if (!nocase(text, sy_table_choice_name(c))) {
                *value = c;
                return true;
            }
    } else {
        const prismo_param *p = prismo_param_info(i);
        if (p->flags & PRISMO_PARAM_TOGGLE) {
            if (!nocase(text, "on")) return *value = 1, true;
            if (!nocase(text, "off")) return *value = 0, true;
        }
        if (p->flags & PRISMO_PARAM_STEPPED) {
            int c = prismo_param_choice(i, text);
            if (c >= 0) return *value = c, true;
        }
    }
    char *end;
    double v = strtod(text, &end);
    if (end == text) return false;
    *value = v;
    return true;
}

static void params_flush(const clap_plugin_t *plugin, const clap_input_events_t *in, const clap_output_events_t *out) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    sy_take_pending(s);
    sy_drain_gui(s, out);
    uint32_t n = in->size(in);
    for (uint32_t k = 0; k < n; k++) {
        const clap_event_header_t *ev = in->get(in, k);
        if (ev->space_id == CLAP_CORE_EVENT_SPACE_ID &&
            (ev->type == CLAP_EVENT_PARAM_VALUE || ev->type == CLAP_EVENT_PARAM_MOD))
            sy_handle_event(s, ev);
    }
    if (s->engine) sy_apply_tables(s, s->processing);
    sy_publish(s);
}

const clap_plugin_params_t sy_params_ext = {
    params_count, params_info, params_value, params_value_to_text, params_text_to_value, params_flush,
};
