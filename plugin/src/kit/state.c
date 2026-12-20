/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* state.c -- a kit as a patch ("module": "kit", docs/patch-format.md): the kit's values, each
 * pad's name, note, values and sample layers, and the sixteen patterns. Saved state carries
 * the layers' audio inside it; a kit file may instead name WAV files beside it.
 *
 * A kit loaded while one plays becomes a whole new engine, built here on the main thread and
 * swapped in by the audio thread at the start of a block, so the audio thread never allocates. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../util/blob.h"
#include "internal.h"

#define MAX_STATE ((size_t)512 << 20)

void kt_kit_free(kt_kit *kit) {
    if (!kit) return;
    for (int p = 0; p < PRISMO_KIT_PADS; p++) {
        for (int l = 0; l < kit->layer_count[p]; l++) pu_audio_free(&kit->layers[p][l].audio);
        free(kit->layers[p]);
    }
    free(kit);
}

void kt_kit_defaults(kt_kit *kit) {
    prismo_kit *e = prismo_kit_new(48000.f, 64);
    for (int p = 0; p < PRISMO_KIT_PADS; p++) {
        snprintf(kit->names[p], sizeof kit->names[p], "%s", e ? prismo_kit_pad_name(e, p) : "");
        kit->notes[p] = e ? prismo_kit_pad_note(e, p) : 36 + p;
    }
    for (int t = 0; t < PRISMO_KIT_PATTERNS; t++) kit->length[t] = 16;
    if (e) prismo_kit_free(e);
}

/* ---- writing ---------------------------------------------------------------------------------- */

static void write_values(jw *w, const float *values, int from, int to, int indent, bool strip_pad) {
    char id[64], label[64];
    float lo = 0, hi = 0;
    bool st = false, first = true;
    for (int i = from; i < to; i++) {
        kt_param_describe(i, id, sizeof id, label, sizeof label, &lo, &hi, &st);
        const char *key = id;
        if (strip_pad) key = strchr(id, '_') + 1; /* "p3_decay" -> "decay" */
        jw_key(w, key, first, indent);
        jw_raw(w, "%.9g", (double)values[i]);
        first = false;
    }
}

char *kt_patch_write(const float *values, const kt_kit *kit, const char *name) {
    jw w;
    jw_init(&w);
    jw_raw(&w, "{\n \"version\": 1,\n \"module\": \"kit\",\n \"name\": ");
    jw_string(&w, name ? name : "Prismo Kit");
    jw_raw(&w, ",\n \"values\": {");
    write_values(&w, values, 0, kt_pad_base(0), 2, false);
    jw_raw(&w, "\n },\n \"pads\": [");
    for (int p = 0; p < PRISMO_KIT_PADS; p++) {
        jw_raw(&w, "%s\n  {\"name\": ", p ? "," : "");
        jw_string(&w, kit->names[p]);
        jw_raw(&w, ", \"note\": %d, \"values\": {", kit->notes[p]);
        write_values(&w, values, kt_pad_base(p), kt_pad_base(p + 1), 4, true);
        jw_raw(&w, "\n   }");
        if (kit->layer_count[p]) {
            jw_raw(&w, ",\n   \"layers\": [");
            for (int l = 0; l < kit->layer_count[p]; l++) {
                const kt_layer *L = &kit->layers[p][l];
                jw_raw(&w, "%s\n    {\"vel_lo\": %.9g, \"vel_hi\": %.9g, \"take\": %d", l ? "," : "", (double)L->vel_lo,
                       (double)L->vel_hi, L->take);
                pu_audio_write(&w, &L->audio, 5);
                jw_raw(&w, "}");
            }
            jw_raw(&w, "\n   ]");
        }
        jw_raw(&w, "}");
    }
    jw_raw(&w, "\n ],\n \"patterns\": [");
    for (int t = 0; t < PRISMO_KIT_PATTERNS; t++) {
        jw_raw(&w, "%s\n  {\"length\": %d, \"steps\": [", t ? "," : "", kit->length[t]);
        bool first = true;
        for (int p = 0; p < PRISMO_KIT_PADS; p++)
            for (int s = 0; s < PRISMO_KIT_MAX_STEPS; s++) {
                const prismo_kit_step *st = &kit->steps[t][p][s];
                if (st->velocity <= 0) continue;
                jw_raw(&w, "%s[%d, %d, %.6g, %.6g, %d, %d, %.6g]", first ? "" : ", ", p, s, (double)st->velocity,
                       (double)st->chance, st->flam, st->ratchet, (double)st->nudge);
                first = false;
            }
        jw_raw(&w, "]}");
    }
    jw_raw(&w, "\n ]\n}\n");
    return jw_take(&w);
}

/* ---- reading ---------------------------------------------------------------------------------- */

static void read_values(const js *obj, float *values, int pad) {
    char id[64], label[64];
    float lo = 0, hi = 0;
    bool st = false;
    for (int n = 0; obj && obj->type == JS_OBJ && n < obj->count; n++) {
        const js *v = &obj->kids[n];
        if (v->type != JS_NUM && v->type != JS_BOOL) continue;
        int i;
        if (pad < 0) {
            i = kt_param_find(v->key);
            if (i >= kt_pad_base(0)) continue; /* pad values belong under their pad */
        } else {
            char full[80];
            snprintf(full, sizeof full, "p%d_%s", pad + 1, v->key);
            i = kt_param_find(full);
        }
        if (i < 0) continue;
        kt_param_describe(i, id, sizeof id, label, sizeof label, &lo, &hi, &st);
        float x = (float)v->num;
        if (st) x = roundf(x);
        values[i] = x < lo ? lo : x > hi ? hi : x;
    }
}

static void read_layers(const js *list, const char *dir, kt_kit *kit, int pad) {
    if (!list || list->type != JS_ARR || !list->count) return;
    kit->layers[pad] = calloc((size_t)list->count, sizeof(kt_layer));
    if (!kit->layers[pad]) return;
    for (int l = 0; l < list->count; l++) {
        const js *o = &list->kids[l];
        kt_layer *L = &kit->layers[pad][kit->layer_count[pad]];
        const char *file = js_str(o) ? js_str(o) : js_str(js_get(o, "file"));
        int ok;
        if (file) {
            char *path = dir ? pu_path_join(dir, file) : NULL;
            ok = path && pu_wav_read(path, &L->audio) == 0;
            free(path);
        } else {
            ok = pu_audio_read(o, &L->audio) == 0;
        }
        if (!ok) continue; /* a layer that's gone: the rest still play */
        if (L->audio.channels > 2) {
            float *m = pu_mono(&L->audio);
            free(L->audio.data);
            L->audio.data = m, L->audio.channels = 1;
            if (!m) continue;
        }
        L->vel_lo = (float)js_num(js_get(o, "vel_lo"), 0);
        L->vel_hi = (float)js_num(js_get(o, "vel_hi"), 1);
        L->take = (int)js_num(js_get(o, "take"), 0);
        kit->layer_count[pad]++;
    }
}

static float clamp01(double v) { return v < 0 ? 0 : v > 1 ? 1 : (float)v; }

int kt_patch_read(const js *patch, const char *dir, float *values, kt_kit *kit) {
    if (!patch || patch->type != JS_OBJ) return -1;
    const char *module = js_str(js_get(patch, "module"));
    if (!module || strcmp(module, "kit")) return -1;
    read_values(js_get(patch, "values"), values, -1);
    const js *pads = js_get(patch, "pads");
    for (int p = 0; p < PRISMO_KIT_PADS; p++) {
        const js *o = js_at(pads, p);
        if (!o || o->type != JS_OBJ) continue;
        const char *name = js_str(js_get(o, "name"));
        if (name) snprintf(kit->names[p], sizeof kit->names[p], "%s", name);
        int note = (int)js_num(js_get(o, "note"), kit->notes[p]);
        if (note >= 0 && note <= 127) kit->notes[p] = note;
        read_values(js_get(o, "values"), values, p);
        read_layers(js_get(o, "layers"), dir, kit, p);
    }
    const js *pats = js_get(patch, "patterns");
    for (int t = 0; t < PRISMO_KIT_PATTERNS; t++) {
        const js *o = js_at(pats, t);
        if (!o) continue;
        int len = (int)js_num(js_get(o, "length"), 16);
        kit->length[t] = len < 1 ? 1 : len > PRISMO_KIT_MAX_STEPS ? PRISMO_KIT_MAX_STEPS : len;
        const js *steps = js_get(o, "steps");
        for (int n = 0; steps && n < steps->count; n++) {
            const js *s = &steps->kids[n];
            int pad = (int)js_num(js_at(s, 0), -1), step = (int)js_num(js_at(s, 1), -1);
            if (pad < 0 || pad >= PRISMO_KIT_PADS || step < 0 || step >= PRISMO_KIT_MAX_STEPS) continue;
            int ratchet = (int)js_num(js_at(s, 5), 1);
            double nudge = js_num(js_at(s, 6), 0);
            kit->steps[t][pad][step] = (prismo_kit_step){
                clamp01(js_num(js_at(s, 2), 0)), clamp01(js_num(js_at(s, 3), 1)), js_num(js_at(s, 4), 0) != 0,
                ratchet < 1 ? 1 : ratchet > 8 ? 8 : ratchet, (float)(nudge < -0.5 ? -0.5 : nudge > 0.5 ? 0.5 : nudge),
            };
        }
    }
    return 0;
}

prismo_kit *kt_build(const kt_kit *kit, const float *values, double rate, uint32_t max_frames) {
    prismo_kit *e = prismo_kit_new((float)rate, (int)(max_frames < 512 ? max_frames : 512));
    if (!e) return NULL;
    for (int p = 0; p < PRISMO_KIT_PADS; p++) {
        prismo_kit_pad_set_name(e, p, kit->names[p]);
        prismo_kit_pad_set_note(e, p, kit->notes[p]);
        for (int l = 0; l < kit->layer_count[p]; l++) {
            const kt_layer *L = &kit->layers[p][l];
            prismo_kit_pad_add_layer(e, p, L->audio.data, L->audio.frames, L->audio.channels, L->audio.rate, L->vel_lo,
                                     L->vel_hi, L->take);
        }
    }
    for (int t = 0; t < PRISMO_KIT_PATTERNS; t++) {
        prismo_kit_set_length(e, t, kit->length[t]);
        for (int p = 0; p < PRISMO_KIT_PADS; p++)
            for (int s = 0; s < PRISMO_KIT_MAX_STEPS; s++)
                if (kit->steps[t][p][s].velocity > 0) prismo_kit_set_step(e, t, p, s, &kit->steps[t][p][s]);
    }
    kt_apply_values(e, values, NULL); /* after the layers, which would make every pad a sampler */
    return e;
}

/* ---- handing a kit to the audio thread ------------------------------------------------------- */


void kt_take_pending(kt_plugin *k) {
    if (!atomic_load_explicit(&k->dirty, memory_order_acquire)) return;
    if (atomic_flag_test_and_set_explicit(&k->lock, memory_order_acquire)) return; /* next block */
    if (k->trash_kit || k->trash_engine) { /* the last swap isn't freed yet */
        kt_unlock(k);
        return;
    }
    memcpy(k->values, k->pending, sizeof(float) * (size_t)k->count);
    memcpy(k->shown, k->pending, sizeof(float) * (size_t)k->count);
    k->changed = false;
    memset(k->mods, 0, sizeof(float) * (size_t)k->count);
    k->trash_kit = k->kit;
    k->kit = k->pending_kit;
    k->pending_kit = NULL;
    if (k->pending_engine) {
        k->trash_engine = k->engine;
        k->engine = k->pending_engine;
        k->pending_engine = NULL;
        prismo_kit_set_by_id(k->engine, "tempo", (float)k->tempo);
    }
    k->pattern_playing = -1;
    atomic_store_explicit(&k->dirty, false, memory_order_relaxed);
    kt_unlock(k);
    k->host->request_callback(k->host); /* on_main_thread empties the trash */
}

void kt_empty_trash(kt_plugin *k) {
    kt_lock(k);
    kt_kit *kit = k->trash_kit;
    prismo_kit *e = k->trash_engine;
    k->trash_kit = NULL, k->trash_engine = NULL;
    kt_unlock(k);
    kt_kit_free(kit);
    if (e) prismo_kit_free(e);
}

static bool load_text(kt_plugin *k, const char *text, size_t len, const char *dir) {
    js *doc = js_parse(text, len);
    float *vals = malloc(sizeof(float) * (size_t)k->count);
    kt_kit *kit = calloc(1, sizeof *kit);
    bool ok = doc && vals && kit;
    if (ok) {
        memcpy(vals, k->defaults, sizeof(float) * (size_t)k->count);
        kt_kit_defaults(kit);
        ok = kt_patch_read(doc, dir, vals, kit) == 0;
    }
    if (ok) {
        const char *name = js_str(js_get(doc, "name"));
        snprintf(k->name, sizeof k->name, "%s", name ? name : "Untitled");
        k->kit_index = -1;
    }
    js_free(doc);
    prismo_kit *e = ok && k->active ? kt_build(kit, vals, k->rate, k->max_frames) : NULL;
    if (ok && k->active && !e) ok = false;
    if (!ok) {
        kt_kit_free(kit);
        free(vals);
        return false;
    }
    kt_empty_trash(k);
    kt_lock(k);
    kt_kit *old_kit = k->pending_kit; /* loaded before the audio thread took the last one */
    prismo_kit *old_engine = k->pending_engine;
    memcpy(k->pending, vals, sizeof(float) * (size_t)k->count);
    k->pending_kit = kit;
    k->pending_engine = e;
    atomic_store_explicit(&k->dirty, true, memory_order_release);
    kt_unlock(k);
    kt_kit_free(old_kit);
    if (old_engine) prismo_kit_free(old_engine);
    free(vals);
    if (!k->active) { /* nothing playing: take it now */
        kt_take_pending(k);
        kt_empty_trash(k);
    }
    if (k->ready && k->host_params) k->host_params->rescan(k->host, CLAP_PARAM_RESCAN_VALUES);
    return true;
}

bool kt_load_factory(kt_plugin *k, const char *name) {
    const pu_blob *b = pu_blob_find(pu_factory_kits, pu_factory_kits_count, name);
    if (!b || !load_text(k, (const char *)b->data, b->size, NULL)) return false;
    k->kit_index = (int)(b - pu_factory_kits);
    return true;
}

/* ---- the CLAP extensions ----------------------------------------------------------------------- */

static bool state_save(const clap_plugin_t *plugin, const clap_ostream_t *stream) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    float *vals = malloc(sizeof(float) * (size_t)k->count);
    if (!vals) return false;
    kt_lock(k); /* a snapshot: the values as shown and the kit they go with */
    bool dirty = atomic_load_explicit(&k->dirty, memory_order_relaxed);
    memcpy(vals, dirty ? k->pending : k->shown, sizeof(float) * (size_t)k->count);
    const kt_kit *kit = dirty && k->pending_kit ? k->pending_kit : k->kit;
    kt_unlock(k);
    char *text = kt_patch_write(vals, kit, k->name[0] ? k->name : NULL);
    free(vals);
    if (!text) return false;
    size_t len = strlen(text), done = 0;
    while (done < len) {
        int64_t n = stream->write(stream, text + done, len - done);
        if (n <= 0) break;
        done += (size_t)n;
    }
    free(text);
    return done == len;
}

static bool state_load(const clap_plugin_t *plugin, const clap_istream_t *stream) {
    size_t cap = 65536, len = 0;
    char *text = malloc(cap + 1);
    while (text) {
        if (len == cap) {
            char *t = cap < MAX_STATE ? realloc(text, cap * 2 + 1) : NULL;
            if (!t) break;
            text = t;
            cap *= 2;
        }
        int64_t n = stream->read(stream, text + len, cap - len);
        if (n <= 0) break;
        len += (size_t)n;
    }
    if (!text) return false;
    bool ok = load_text((kt_plugin *)plugin->plugin_data, text, len, NULL);
    free(text);
    return ok;
}

const clap_plugin_state_t kt_state_ext = {state_save, state_load};

static bool preset_load(const clap_plugin_t *plugin, uint32_t kind, const char *location, const char *key) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    bool ok = false;
    if (kind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN) {
        ok = key && kt_load_factory(k, key);
    } else if (kind == CLAP_PRESET_DISCOVERY_LOCATION_FILE && location) {
        size_t len;
        char *text = pu_read_file(location, MAX_STATE, &len), *dir = pu_dirname(location);
        ok = text && dir && load_text(k, text, len, dir);
        free(text);
        free(dir);
    }
    if (k->host_preset) {
        if (ok) k->host_preset->loaded(k->host, kind, location, key);
        else k->host_preset->on_error(k->host, kind, location, key, 0, "not a Prismo kit Prismo Kit can read");
    }
    return ok;
}

const clap_plugin_preset_load_t kt_preset_ext = {preset_load};
