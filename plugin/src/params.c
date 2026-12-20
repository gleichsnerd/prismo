/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.c -- every engine parameter as a CLAP parameter.
 *
 * A CLAP id is a hash of the engine's id string ("f1_cutoff"), not its position, so a parameter
 * added or moved in a later engine keeps every saved automation lane pointing at the right knob.
 * The test checks that no two ids collide. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

/* FNV-1a, folded to 31 bits so it never reaches CLAP_INVALID_ID */
static uint32_t hash_id(const char *s) {
    uint32_t h = 2166136261u;
    for (; *s; s++) h = (h ^ (uint8_t)*s) * 16777619u;
    return h & 0x7fffffffu;
}

uint32_t pc_param_id(int index) {
    const prismo_param *p = prismo_param_info(index);
    return p ? hash_id(p->id) : CLAP_INVALID_ID;
}

int pc_param_index(const pc_plugin *pc, clap_id id) {
    /* a few hundred parameters: a linear scan beats keeping a table in step */
    for (int i = 0; i < pc->count; i++)
        if (pc->ids[i] == id) return i;
    return -1;
}

void pc_param_set(pc_plugin *pc, int index, float value, bool now) {
    const prismo_param *p = prismo_param_info(index);
    if (!p) return;
    if (value < p->min) value = p->min;
    if (value > p->max) value = p->max;
    pc->values[index] = value;
    if (!pc->engine) return;
    if (now) prismo_set_now(pc->engine, index, value);
    else prismo_set(pc->engine, index, value);
}

static uint32_t params_count(const clap_plugin_t *plugin) {
    return (uint32_t)((const pc_plugin *)plugin->plugin_data)->count;
}

static bool params_info(const clap_plugin_t *plugin, uint32_t index, clap_param_info_t *info) {
    const pc_plugin *pc = (const pc_plugin *)plugin->plugin_data;
    const prismo_param *p = prismo_param_info((int)index);
    if (!p || (int)index >= pc->count) return false;
    memset(info, 0, sizeof *info);
    info->id = pc->ids[index];
    info->flags = CLAP_PARAM_IS_AUTOMATABLE;
    if (p->flags & (PRISMO_PARAM_STEPPED | PRISMO_PARAM_TOGGLE))
        info->flags |= CLAP_PARAM_IS_STEPPED;
    info->min_value = p->min;
    info->max_value = p->max;
    info->default_value = p->def;
    snprintf(info->name, sizeof info->name, "%s", p->label);
    /* group by the id's prefix: "f1_cutoff" -> "f1", "lfo3_rate" -> "lfo3" */
    const char *us = strchr(p->id, '_');
    if (us) snprintf(info->module, sizeof info->module, "%.*s", (int)(us - p->id), p->id);
    return true;
}

static bool params_value(const clap_plugin_t *plugin, clap_id id, double *value) {
    const pc_plugin *pc = (const pc_plugin *)plugin->plugin_data;
    int i = pc_param_index(pc, id);
    if (i < 0) return false;
    /* a patch loaded but not taken in by the audio thread yet already counts */
    *value = atomic_load_explicit(&pc->dirty, memory_order_acquire) ? pc->pending[i] : pc->values[i];
    return true;
}

/* The nth choice of a stepped parameter's unit ("SINE|TRIANGLE|SAW"), or NULL. */
static const char *choice_name(const char *unit, int n, int *len) {
    const char *s = unit;
    for (int k = 0; k < n; k++) {
        s = strchr(s, '|');
        if (!s) return NULL;
        s++;
    }
    const char *e = strchr(s, '|');
    *len = e ? (int)(e - s) : (int)strlen(s);
    return s;
}

static bool params_value_to_text(const clap_plugin_t *plugin, clap_id id, double value, char *out,
                                 uint32_t size) {
    const pc_plugin *pc = (const pc_plugin *)plugin->plugin_data;
    int i = pc_param_index(pc, id);
    if (i < 0 || size == 0) return false;
    const prismo_param *p = prismo_param_info(i);
    if (p->flags & PRISMO_PARAM_TOGGLE) {
        snprintf(out, size, "%s", value >= 0.5 ? "On" : "Off");
    } else if ((p->flags & PRISMO_PARAM_STEPPED) && strchr(p->unit, '|')) {
        int len;
        const char *c = choice_name(p->unit, (int)lround(value), &len);
        if (c) snprintf(out, size, "%.*s", len, c);
        else snprintf(out, size, "%d", (int)lround(value));
    } else if (p->flags & PRISMO_PARAM_STEPPED) {
        snprintf(out, size, "%d%s%s", (int)lround(value), *p->unit ? " " : "", p->unit);
    } else {
        double a = value < 0 ? -value : value;
        const char *fmt = a >= 1000 ? "%.0f%s%s" : a >= 100 ? "%.1f%s%s" : a >= 10 ? "%.2f%s%s" : "%.3f%s%s";
        snprintf(out, size, fmt, value, *p->unit ? " " : "", p->unit);
    }
    return true;
}

static bool params_text_to_value(const clap_plugin_t *plugin, clap_id id, const char *text, double *value) {
    const pc_plugin *pc = (const pc_plugin *)plugin->plugin_data;
    int i = pc_param_index(pc, id);
    if (i < 0) return false;
    const prismo_param *p = prismo_param_info(i);
    if (p->flags & PRISMO_PARAM_TOGGLE) {
        if (!strcmp(text, "On") || !strcmp(text, "on")) { *value = 1; return true; }
        if (!strcmp(text, "Off") || !strcmp(text, "off")) { *value = 0; return true; }
    }
    if (p->flags & PRISMO_PARAM_STEPPED) {
        int c = prismo_param_choice(i, text);
        if (c >= 0) { *value = c; return true; }
    }
    char *end;
    double v = strtod(text, &end);
    if (end == text) return false;
    *value = v;
    return true;
}

static void params_flush(const clap_plugin_t *plugin, const clap_input_events_t *in,
                         const clap_output_events_t *out) {
    pc_plugin *pc = (pc_plugin *)plugin->plugin_data;
    pc_take_pending(pc);
    uint32_t n = in->size(in);
    for (uint32_t k = 0; k < n; k++) {
        const clap_event_header_t *ev = in->get(in, k);
        if (ev->space_id == CLAP_CORE_EVENT_SPACE_ID && ev->type == CLAP_EVENT_PARAM_VALUE)
            pc_handle_event(pc, ev);
    }
}

const clap_plugin_params_t pc_params_ext = {
    params_count, params_info, params_value, params_value_to_text, params_text_to_value, params_flush,
};
