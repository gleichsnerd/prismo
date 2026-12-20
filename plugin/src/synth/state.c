/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* state.c -- the synth's state is a Prismo patch (docs/patch-format.md), so a project's synth
 * opens in the engine, Wish or the DAW as it is, and a patch file loads here as a preset.
 *
 * Every value is written, not only those off their default: a later engine that changes a
 * default must not change how an old project sounds. A wavetable or sample the patch brought is
 * written into the state itself, so a project never depends on a file staying where it was.
 * Reading follows the format's rules: unknown keys are skipped, missing parameters default. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../util/blob.h"
#include "internal.h"

#define MAX_STATE ((size_t)256 << 20)
static const char *const osc_keys[PRISMO_OSCS] = {"a", "b", "c"};

/* ---- the factory tables, decoded once ------------------------------------------------------ */

static pu_audio *factory;

bool sy_factory_init(void) {
    if (factory) return true;
    factory = calloc((size_t)pu_factory_tables_count + 1, sizeof *factory);
    if (!factory) return false;
    for (int i = 0; i < pu_factory_tables_count; i++) {
        pu_audio a;
        if (pu_wav_decode(pu_factory_tables[i].data, pu_factory_tables[i].size, &a) != 0) continue;
        factory[i].data = pu_mono(&a);
        factory[i].frames = a.frames, factory[i].channels = 1, factory[i].rate = a.rate;
        factory[i].cycle = a.cycle > 0 ? a.cycle : 2048;
        pu_audio_free(&a);
    }
    return true;
}

void sy_factory_deinit(void) {
    for (int i = 0; factory && i < pu_factory_tables_count; i++) pu_audio_free(&factory[i]);
    free(factory);
    factory = NULL;
}

const pu_audio *sy_factory_table(int n) {
    return factory && n >= 0 && n < pu_factory_tables_count && factory[n].data ? &factory[n] : NULL;
}

void sy_sources_free(sy_sources *src) {
    if (!src) return;
    for (int w = 0; w < PRISMO_OSCS; w++) {
        pu_audio_free(&src->table[w]);
        pu_audio_free(&src->sample[w]);
    }
    free(src);
}

/* ---- writing ---------------------------------------------------------------------------------- */

char *sy_patch_write(const float *values, const sy_sources *src, int engine_count, const char *name) {
    jw w;
    jw_init(&w);
    jw_raw(&w, "{\n \"version\": 1,\n \"module\": \"prism\",\n \"name\": ");
    jw_string(&w, name ? name : "Prismo");
    jw_raw(&w, ",\n \"values\": {");
    for (int i = 0; i < engine_count; i++) {
        jw_key(&w, prismo_param_info(i)->id, i == 0, 2);
        jw_raw(&w, "%.9g", (double)values[i]);
    }
    jw_raw(&w, "\n }");

    /* a factory table by name; the patch's own table carried whole */
    bool any = false;
    for (int o = 0; o < PRISMO_OSCS; o++) {
        int c = (int)values[engine_count + o];
        const pu_audio *own = src && src->table[o].data ? &src->table[o] : NULL;
        bool patch = c == sy_table_choices() - 1;
        if (c == SY_TABLE_BUILTIN || (patch && !own)) continue;
        jw_raw(&w, "%s", any ? "" : ",\n \"wavetables\": {");
        jw_key(&w, osc_keys[o], !any, 2);
        any = true;
        if (!patch) {
            jw_string(&w, sy_table_choice_name(c));
            continue;
        }
        jw_raw(&w, "{\"frame_len\": %d", own->cycle);
        pu_audio_write(&w, own, 3);
        jw_raw(&w, "}");
    }
    if (any) jw_raw(&w, "\n }");

    any = false;
    for (int o = 0; o < PRISMO_OSCS && src; o++) {
        const pu_audio *a = &src->sample[o];
        if (!a->data) continue;
        jw_raw(&w, "%s", any ? "" : ",\n \"samples\": {");
        jw_key(&w, osc_keys[o], !any, 2);
        any = true;
        jw_raw(&w, "{\"root\": %.9g", (double)src->root[o]);
        pu_audio_write(&w, a, 3);
        jw_raw(&w, "}");
    }
    if (any) jw_raw(&w, "\n }");
    jw_raw(&w, "\n}\n");
    return jw_take(&w);
}

/* ---- reading ---------------------------------------------------------------------------------- */

static int osc_of(const char *key) {
    for (int o = 0; o < PRISMO_OSCS; o++)
        if (!strcmp(key, osc_keys[o])) return o;
    return -1;
}

/* a file named in a patch, beside the patch */
static int read_wav(const char *dir, const char *file, pu_audio *out) {
    if (!dir) return -1; /* a project's state has no folder to look in */
    char *path = pu_path_join(dir, file);
    int r = path ? pu_wav_read(path, out) : -1;
    free(path);
    return r;
}

static int read_table(const js *v, const char *dir, float *choice, pu_audio *table) {
    const char *name = js_str(v);
    if (name) { /* a factory table by name, or a WAV file */
        for (int c = 1; c < sy_table_choices() - 1; c++) {
            const char *n = sy_table_choice_name(c);
            size_t len = strlen(n);
            if (!strncmp(name, n, len) && (!name[len] || !strcmp(name + len, ".wav"))) {
                *choice = (float)c;
                return 0;
            }
        }
    }
    pu_audio a;
    const char *file = name ? name : js_str(js_get(v, "file"));
    if (file ? read_wav(dir, file, &a) : pu_audio_read(v, &a)) return -1;
    int cycle = (int)js_num(js_get(v, "frame_len"), a.cycle > 0 ? a.cycle : 2048);
    if (cycle < 64 || cycle > 4096 || (cycle & (cycle - 1))) cycle = 2048;
    if (a.frames < cycle && (a.frames & (a.frames - 1)) == 0 && a.frames >= 64) cycle = a.frames;
    table->data = a.channels == 1 ? a.data : pu_mono(&a);
    if (a.channels != 1) free(a.data);
    if (!table->data || a.frames < cycle) {
        pu_audio_free(table);
        return -1;
    }
    table->frames = a.frames / cycle * cycle, table->channels = 1, table->rate = a.rate, table->cycle = cycle;
    *choice = (float)(sy_table_choices() - 1);
    return 0;
}

static int read_sample(const js *v, const char *dir, pu_audio *sample, float *root) {
    const char *file = js_str(v) ? js_str(v) : js_str(js_get(v, "file"));
    pu_audio a;
    if (file ? read_wav(dir, file, &a) : pu_audio_read(v, &a)) return -1;
    if (a.channels > 2) { /* the engine plays mono or stereo */
        float *m = pu_mono(&a);
        free(a.data);
        a.data = m, a.channels = 1;
        if (!m) return -1;
    }
    *sample = a;
    *root = (float)js_num(js_get(v, "root"), 60);
    return 0;
}

int sy_patch_read(const js *patch, const char *dir, float *values, int count, sy_sources *src) {
    if (!patch || patch->type != JS_OBJ) return -1;
    const js *module = js_get(patch, "module"), *vals = js_get(patch, "values");
    if (module && (!js_str(module) || strcmp(js_str(module), "prism"))) return -1; /* someone else's */
    if (!vals || vals->type != JS_OBJ) return -1;
    for (int i = 0; i < count; i++) {
        const char *id, *label;
        float lo = 0, hi = 0, def = 0;
        bool stepped = false;
        sy_param_describe(i, &id, &label, &lo, &hi, &def, &stepped);
        values[i] = def;
    }
    int ec = prismo_param_count();
    for (int k = 0; k < vals->count; k++) {
        const js *v = &vals->kids[k];
        int i = prismo_param_find(v->key);
        if (i < 0 || i >= ec || (v->type != JS_NUM && v->type != JS_BOOL)) continue; /* not ours: skipped */
        const prismo_param *p = prismo_param_info(i);
        float x = (float)v->num;
        values[i] = x < p->min ? p->min : x > p->max ? p->max : x;
    }
    memset(src, 0, sizeof *src);
    const js *tables = js_get(patch, "wavetables"), *samples = js_get(patch, "samples");
    for (int k = 0; tables && tables->type == JS_OBJ && k < tables->count; k++) {
        int o = osc_of(tables->kids[k].key);
        if (o >= 0) read_table(&tables->kids[k], dir, &values[ec + o], &src->table[o]); /* one missing: built in */
    }
    for (int k = 0; samples && samples->type == JS_OBJ && k < samples->count; k++) {
        int o = osc_of(samples->kids[k].key);
        if (o >= 0) read_sample(&samples->kids[k], dir, &src->sample[o], &src->root[o]);
    }
    return 0;
}

void sy_empty_trash(sy_plugin *s) {
    while (atomic_flag_test_and_set_explicit(&s->lock, memory_order_acquire)) {
    }
    sy_sources *old = s->trash;
    s->trash = NULL;
    atomic_flag_clear_explicit(&s->lock, memory_order_release);
    sy_sources_free(old);
}

void sy_patch_hand_over(sy_plugin *s, float *values, sy_sources *src) {
    while (atomic_flag_test_and_set_explicit(&s->lock, memory_order_acquire)) {
    }
    sy_sources *superseded = s->pending_src; /* one loaded before the audio thread got to it */
    sy_sources *old = s->trash;              /* one the audio thread let go of */
    s->trash = NULL;
    memcpy(s->pending, values, sizeof(float) * (size_t)s->count);
    s->pending_src = src;
    atomic_store_explicit(&s->dirty, true, memory_order_release);
    atomic_flag_clear_explicit(&s->lock, memory_order_release);
    sy_sources_free(superseded);
    sy_sources_free(old);
    if (!s->engine) sy_take_pending(s); /* nothing is playing: take it now */
}

/* a patch from text: parsed, read and handed over */
static bool load_text(sy_plugin *s, const char *text, size_t len, const char *dir) {
    js *doc = js_parse(text, len);
    float *vals = malloc(sizeof(float) * (size_t)s->count);
    sy_sources *src = calloc(1, sizeof *src);
    bool ok = doc && vals && src && sy_patch_read(doc, dir, vals, s->count, src) == 0;
    if (ok) {
        const char *name = js_str(js_get(doc, "name"));
        snprintf(s->name, sizeof s->name, "%s", name ? name : "Untitled");
        s->preset = -1;
    }
    js_free(doc);
    if (ok) {
        sy_patch_hand_over(s, vals, src);
        if (s->host_params) s->host_params->rescan(s->host, CLAP_PARAM_RESCAN_VALUES);
    } else {
        sy_sources_free(src);
    }
    free(vals);
    return ok;
}

/* ---- the CLAP state and preset-load extensions ------------------------------------------------ */

static bool state_save(const clap_plugin_t *plugin, const clap_ostream_t *stream) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    /* a snapshot under the lock: the values as shown, and the sources that go with them (the
     * audio thread only swaps sources under the lock, and only the main thread frees them) */
    float *vals = malloc(sizeof(float) * (size_t)s->count);
    if (!vals) return false;
    sy_lock(s);
    bool dirty = atomic_load_explicit(&s->dirty, memory_order_relaxed);
    memcpy(vals, dirty ? s->pending : s->shown, sizeof(float) * (size_t)s->count);
    const sy_sources *src = dirty && s->pending_src ? s->pending_src : s->src;
    sy_unlock(s);
    char *text = sy_patch_write(vals, src, s->engine_count, s->name[0] ? s->name : NULL);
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
    bool ok = load_text((sy_plugin *)plugin->plugin_data, text, len, NULL);
    free(text);
    return ok;
}

const clap_plugin_state_t sy_state_ext = {state_save, state_load};

bool sy_load_factory(sy_plugin *s, int n) {
    if (n < 0 || n >= pu_factory_patches_count) return false;
    const pu_blob *b = &pu_factory_patches[n];
    if (!load_text(s, (const char *)b->data, b->size, NULL)) return false;
    s->preset = n;
    return true;
}

static bool preset_load(const clap_plugin_t *plugin, uint32_t kind, const char *location, const char *load_key) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    bool ok = false;
    if (kind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN) { /* a factory patch, by name */
        const pu_blob *b = load_key ? pu_blob_find(pu_factory_patches, pu_factory_patches_count, load_key) : NULL;
        ok = b && sy_load_factory(s, (int)(b - pu_factory_patches));
    } else if (kind == CLAP_PRESET_DISCOVERY_LOCATION_FILE && location) {
        size_t len;
        char *text = pu_read_file(location, MAX_STATE, &len), *dir = pu_dirname(location);
        ok = text && dir && load_text(s, text, len, dir);
        if (ok) s->preset = -1;
        free(text);
        free(dir);
    }
    if (s->host_preset) {
        if (ok) s->host_preset->loaded(s->host, kind, location, load_key);
        else s->host_preset->on_error(s->host, kind, location, load_key, 0, "not a Prismo patch Prismo can read");
    }
    return ok;
}

const clap_plugin_preset_load_t sy_preset_ext = {preset_load};
