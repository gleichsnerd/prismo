/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* gui.c -- Prismo Kit's editor, wired to the plugin: parameters as the synth's are (through the
 * queue to the audio thread, and on to the host as automation); the patterns' steps, which are
 * the kit's and not parameters, changed in the kit kept for saving and, through the queue, in
 * the engine playing; pads played from the editor; and the pads' lights and the playhead. */
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "../util/blob.h"
#include "internal.h"

/* ---- parameters --------------------------------------------------------------------------------- */

static int p_count(void *ctx) { return ((kt_plugin *)ctx)->count; }

static bool p_info(void *ctx, int i, pg_param *out) {
    kt_plugin *k = ctx;
    char id[64];
    float lo = 0, hi = 0;
    bool st = false;
    memset(out, 0, sizeof *out);
    if (!kt_param_describe(i, id, sizeof id, out->label, sizeof out->label, &lo, &hi, &st)) return false;
    out->id = k->idstr[i];
    /* "Pad 3 Decay" -> "Decay": the panel says which pad */
    if (!strncmp(out->label, "Pad ", 4)) {
        const char *sp = strchr(out->label + 4, ' ');
        if (sp) memmove(out->label, sp + 1, strlen(sp + 1) + 1);
    }
    if (!strcmp(out->label, "Velocity to level")) snprintf(out->label, sizeof out->label, "VEL > LEVEL");
    if (!strcmp(out->label, "Steps per beat")) snprintf(out->label, sizeof out->label, "STEPS");
    for (char *c = out->label; *c; c++) *c = (char)(*c >= 'a' && *c <= 'z' ? *c - 32 : *c);
    out->min = lo, out->max = hi, out->def = k->defaults[i], out->stepped = st;
    out->log = !st && lo > 0 && hi / lo >= 100; /* cutoff, decay: by octaves */
    char t[64];
    const clap_plugin_params_t *pp = &kt_params_ext;
    if (st && pp->value_to_text(&k->plugin, k->ids[i], lo, t, sizeof t) && !(t[0] >= '0' && t[0] <= '9') && t[0] != '-')
        out->choices = (int)(hi - lo) + 1;
    return true;
}

static float p_get(void *ctx, int i) {
    kt_plugin *k = ctx;
    kt_lock(k);
    float v = atomic_load_explicit(&k->dirty, memory_order_relaxed) ? k->pending[i] : k->shown[i];
    kt_unlock(k);
    return v;
}

static void send(kt_plugin *k, const pu_msg *m) {
    pu_ring_push(k->from_gui, m);
    if (!k->processing && k->host_params) k->host_params->request_flush(k->host);
}

static void p_begin(void *ctx, int i) { send(ctx, &(pu_msg){PU_MSG_BEGIN, i, 0, 0, 0}); }
static void p_end(void *ctx, int i) { send(ctx, &(pu_msg){PU_MSG_END, i, 0, 0, 0}); }
static void p_set(void *ctx, int i, float v) {
    kt_plugin *k = ctx;
    kt_lock(k);
    k->shown[i] = v;
    kt_unlock(k);
    send(k, &(pu_msg){PU_MSG_SET, i, 0, 0, v});
}

static void p_text(void *ctx, int i, float v, char *buf, int size) {
    kt_plugin *k = ctx;
    if (!kt_params_ext.value_to_text(&k->plugin, k->ids[i], v, buf, (uint32_t)size)) snprintf(buf, (size_t)size, "%g", v);
}

/* ---- the kit itself --------------------------------------------------------------------------------- */

/* the kit as the editor should see it: a loaded one not yet playing already counts (under the lock) */
static kt_kit *seen(kt_plugin *k) {
    return atomic_load_explicit(&k->dirty, memory_order_relaxed) && k->pending_kit ? k->pending_kit : k->kit;
}

static const char *e_pad_name(void *ctx, int pad) {
    kt_plugin *k = ctx;
    static char name[PRISMO_KIT_PADS][32]; /* the editor reads it at once, on this thread */
    kt_lock(k);
    snprintf(name[pad & 15], sizeof name[0], "%s", seen(k)->names[pad & 15]);
    kt_unlock(k);
    return name[pad & 15];
}

static int e_pad_note(void *ctx, int pad) {
    kt_plugin *k = ctx;
    kt_lock(k);
    int n = seen(k)->notes[pad & 15];
    kt_unlock(k);
    return n;
}

static float e_step(void *ctx, int pattern, int pad, int step) {
    kt_plugin *k = ctx;
    if (pattern < 0 || pattern >= PRISMO_KIT_PATTERNS || pad < 0 || pad >= 16 || step < 0 || step >= PRISMO_KIT_MAX_STEPS) return 0;
    kt_lock(k);
    float v = seen(k)->steps[pattern][pad][step].velocity;
    kt_unlock(k);
    return v;
}

static void dirty(kt_plugin *k) {
    if (k->host_state) k->host_state->mark_dirty(k->host); /* the project has changed */
}

static void e_set_step(void *ctx, int pattern, int pad, int step, float velocity) {
    kt_plugin *k = ctx;
    if (pattern < 0 || pattern >= PRISMO_KIT_PATTERNS || pad < 0 || pad >= 16 || step < 0 || step >= PRISMO_KIT_MAX_STEPS) return;
    kt_lock(k);
    prismo_kit_step *s = &seen(k)->steps[pattern][pad][step];
    *s = (prismo_kit_step){velocity, s->chance > 0 ? s->chance : 1, velocity > 0 ? s->flam : 0, s->ratchet > 0 ? s->ratchet : 1,
                           velocity > 0 ? s->nudge : 0};
    if (velocity <= 0) s->chance = 1, s->ratchet = 1;
    kt_unlock(k);
    send(k, &(pu_msg){PU_MSG_STEP, pattern, pad, step, velocity});
    dirty(k);
}

static int e_length(void *ctx, int pattern) {
    kt_plugin *k = ctx;
    kt_lock(k);
    int n = seen(k)->length[pattern & 15];
    kt_unlock(k);
    return n;
}

static void e_set_length(void *ctx, int pattern, int steps) {
    kt_plugin *k = ctx;
    if (steps < 1 || steps > PRISMO_KIT_MAX_STEPS) return;
    kt_lock(k);
    seen(k)->length[pattern & 15] = steps;
    kt_unlock(k);
    send(k, &(pu_msg){PU_MSG_LENGTH, pattern & 15, 0, 0, (float)steps});
    dirty(k);
}

static void e_hit(void *ctx, int pad, float velocity) { send(ctx, &(pu_msg){PU_MSG_NOTE, pad, 0, 0, velocity}); }

static void e_display(void *ctx, kt_display *out) {
    kt_plugin *k = ctx;
    kt_lock(k);
    *out = k->disp;
    kt_unlock(k);
}

static int e_kits(void *ctx) { return pu_factory_kits_count; }
static const char *e_kit_name(void *ctx, int i) {
    kt_plugin *k = ctx;
    return i >= 0 && i < pu_factory_kits_count ? pu_factory_kits[i].name : k->name[0] ? k->name : "Kit";
}
static int e_kit_current(void *ctx) { return ((kt_plugin *)ctx)->kit_index; }
static void e_kit_load(void *ctx, int i) {
    if (i >= 0 && i < pu_factory_kits_count) kt_load_factory(ctx, pu_factory_kits[i].name);
}

pg_editor *kt_make_editor(void *plugin) {
    kt_plugin *k = plugin;
    kt_editor_api api = {
        k,
        {k, p_count, p_info, p_get, p_begin, p_set, p_end, p_text, NULL},
        e_display, e_pad_name, e_pad_note, e_step, e_set_step, e_length, e_set_length, e_hit,
        e_kits, e_kit_name, e_kit_current, e_kit_load,
    };
    return kt_editor_new(&api);
}

/* ---- the audio thread's side ------------------------------------------------------------------------ */

static void out_param(const clap_output_events_t *out, uint16_t type, clap_id id, double v) {
    if (!out) return;
    if (type == CLAP_EVENT_PARAM_VALUE) {
        clap_event_param_value_t e = {{sizeof e, 0, CLAP_CORE_EVENT_SPACE_ID, type, 0}, id, NULL, -1, -1, -1, -1, v};
        out->try_push(out, &e.header);
    } else {
        clap_event_param_gesture_t e = {{sizeof e, 0, CLAP_CORE_EVENT_SPACE_ID, type, 0}, id};
        out->try_push(out, &e.header);
    }
}

void kt_drain_gui(kt_plugin *k, const clap_output_events_t *out) {
    pu_msg m;
    while (pu_ring_pop(k->from_gui, &m)) {
        switch (m.kind) {
        case PU_MSG_NOTE:
            if (!k->engine || m.a < 0 || m.a >= PRISMO_KIT_PADS) break;
            if (m.value > 0) prismo_kit_trigger(k->engine, m.a, m.value);
            else prismo_kit_note_off(k->engine, prismo_kit_pad_note(k->engine, m.a));
            break;
        case PU_MSG_STEP:
            if (k->engine) {
                prismo_kit_step s = {m.value, 1, 0, 1, 0};
                prismo_kit_step old;
                if (prismo_kit_get_step(k->engine, m.a, m.b, m.c, &old) == 0 && m.value > 0 && old.velocity > 0)
                    s = old, s.velocity = m.value; /* a change of velocity keeps the rest */
                prismo_kit_set_step(k->engine, m.a, m.b, m.c, &s);
            }
            break;
        case PU_MSG_LENGTH:
            if (k->engine) prismo_kit_set_length(k->engine, m.a, (int)m.value);
            break;
        default:
            if (m.a < 0 || m.a >= k->count) break;
            if (m.kind == PU_MSG_BEGIN) out_param(out, CLAP_EVENT_PARAM_GESTURE_BEGIN, k->ids[m.a], 0);
            else if (m.kind == PU_MSG_END) out_param(out, CLAP_EVENT_PARAM_GESTURE_END, k->ids[m.a], 0);
            else {
                kt_param_set(k, m.a, m.value);
                out_param(out, CLAP_EVENT_PARAM_VALUE, k->ids[m.a], k->values[m.a]);
            }
            break;
        }
    }
}

void kt_update_display(kt_plugin *k, uint32_t frames) {
    k->disp_frames += frames;
    if (k->disp_frames < (uint32_t)(k->rate / 30) || !kt_try_lock(k)) return;
    k->disp_frames = 0;
    kt_display *d = &k->disp;
    for (int p = 0; p < PRISMO_KIT_PADS; p++) d->activity[p] = prismo_kit_pad_activity(k->engine, p);
    d->step = prismo_kit_playing(k->engine) ? (int)prismo_kit_readout(k->engine, PRISMO_KIT_READ_STEP) : -1;
    d->pattern = (int)prismo_kit_readout(k->engine, PRISMO_KIT_READ_PATTERN);
    d->peak = fmaxf(k->block_peak, d->peak * 0.7f);
    d->version++;
    kt_unlock(k);
}
