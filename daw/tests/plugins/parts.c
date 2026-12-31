// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//
// A plugin for the tests, with what few have: several outputs, notes of its own, and the time.
// A key held is a steady level on one of its four outputs (key % 4: stereo, stereo, mono and
// six channels), and makes the note an octave up. Key 127 makes the main output say the tempo
// and the beat instead, a thousandth of each. Key 126 turns its one control, as its window would.
#include <clap/clap.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    clap_plugin_t p;
    bool held[128];
} parts;

static const char *features[] = {CLAP_PLUGIN_FEATURE_INSTRUMENT, NULL};
static const clap_plugin_descriptor_t desc = {
    .clap_version = CLAP_VERSION_INIT, .id = "test.parts", .name = "Parts", .vendor = "Prismo",
    .url = "", .manual_url = "", .support_url = "", .version = "1", .description = "",
    .features = features,
};
static const uint32_t width[4] = {2, 2, 1, 6};
static const char *names[4] = {"Main", "Snare", "", "Room"};

static uint32_t out_count(const clap_plugin_t *p, bool in) { return in ? 0 : 4; }
static bool out_get(const clap_plugin_t *p, uint32_t i, bool in, clap_audio_port_info_t *o) {
    if (in || i >= 4) return false;
    memset(o, 0, sizeof *o);
    o->id = i;
    strcpy(o->name, names[i]);
    o->channel_count = width[i];
    o->flags = i ? 0 : CLAP_AUDIO_PORT_IS_MAIN;
    o->in_place_pair = CLAP_INVALID_ID;
    return true;
}
static const clap_plugin_audio_ports_t audio = {out_count, out_get};

static uint32_t note_count(const clap_plugin_t *p, bool in) { return 1; }
static bool note_get(const clap_plugin_t *p, uint32_t i, bool in, clap_note_port_info_t *o) {
    if (i) return false;
    memset(o, 0, sizeof *o);
    o->supported_dialects = o->preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
    return true;
}
static const clap_plugin_note_ports_t notes = {note_count, note_get};

static uint32_t control_count(const clap_plugin_t *p) { return 1; }
static bool control_get(const clap_plugin_t *p, uint32_t i, clap_param_info_t *o) {
    if (i) return false;
    memset(o, 0, sizeof *o);
    o->id = 7;
    strcpy(o->name, "Bite");
    o->max_value = 1;
    o->default_value = 0.5;
    return true;
}
static bool control_value(const clap_plugin_t *p, clap_id id, double *v) { *v = 0.5; return id == 7; }
static bool control_text(const clap_plugin_t *p, clap_id id, double v, char *to, uint32_t n) { return false; }
static bool control_read(const clap_plugin_t *p, clap_id id, const char *from, double *v) { return false; }
static void control_flush(const clap_plugin_t *p, const clap_input_events_t *in, const clap_output_events_t *out) {}
static const clap_plugin_params_t controls = {control_count, control_get, control_value, control_text, control_read, control_flush};

static bool yes(const clap_plugin_t *p) { return true; }
static void nothing(const clap_plugin_t *p) {}
static void destroy(const clap_plugin_t *p) { free(p->plugin_data); }
static bool activate(const clap_plugin_t *p, double rate, uint32_t lo, uint32_t hi) { return true; }

static clap_process_status process(const clap_plugin_t *p, const clap_process_t *t) {
    parts *x = p->plugin_data;
    // (a host that leaves any of them out is wrong)
    if (t->audio_outputs_count != 4) abort();
    uint32_t n = t->in_events->size(t->in_events);
    for (uint32_t i = 0; i < n; i++) {
        const clap_event_header_t *h = t->in_events->get(t->in_events, i);
        if (h->type != CLAP_EVENT_NOTE_ON && h->type != CLAP_EVENT_NOTE_OFF) continue;
        clap_event_note_t e = *(const clap_event_note_t *)h;
        if (e.key < 0 || e.key > 127) continue;
        if (e.key == 126) {
            if (h->type == CLAP_EVENT_NOTE_ON) {
                clap_event_param_value_t v = {.param_id = 7, .note_id = -1, .port_index = -1, .channel = -1, .key = -1, .value = 0.75};
                v.header = (clap_event_header_t){sizeof v, e.header.time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, 0};
                t->out_events->try_push(t->out_events, &v.header);
            }
            continue;
        }
        x->held[e.key] = h->type == CLAP_EVENT_NOTE_ON;
        if (e.key + 12 < 127) {
            e.key += 12;
            t->out_events->try_push(t->out_events, &e.header);
        }
    }
    for (uint32_t o = 0; o < 4; o++) {
        if (t->audio_outputs[o].channel_count != width[o]) abort();
        float level = 0;
        for (int k = 0; k < 127; k++)
            if (x->held[k] && k % 4 == (int)o) level = 0.25f;
        for (uint32_t c = 0; c < width[o]; c++)
            for (uint32_t i = 0; i < t->frames_count; i++) t->audio_outputs[o].data32[c][i] = level;
    }
    if (x->held[127] && t->transport)
        for (uint32_t i = 0; i < t->frames_count; i++) {
            t->audio_outputs[0].data32[0][i] = (float)(t->transport->tempo / 1000);
            t->audio_outputs[0].data32[1][i] =
                (float)((double)t->transport->song_pos_beats / CLAP_BEATTIME_FACTOR / 1000);
        }
    return CLAP_PROCESS_CONTINUE;
}
static const void *extension(const clap_plugin_t *p, const char *id) {
    if (!strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &audio;
    if (!strcmp(id, CLAP_EXT_NOTE_PORTS)) return &notes;
    if (!strcmp(id, CLAP_EXT_PARAMS)) return &controls;
    return NULL;
}

static uint32_t count(const clap_plugin_factory_t *f) { return 1; }
static const clap_plugin_descriptor_t *describe(const clap_plugin_factory_t *f, uint32_t i) { return &desc; }
static const clap_plugin_t *create(const clap_plugin_factory_t *f, const clap_host_t *h, const char *id) {
    if (strcmp(id, desc.id)) return NULL;
    parts *x = calloc(1, sizeof *x);
    x->p = (clap_plugin_t){&desc, x, yes, destroy, activate, nothing, yes, nothing, nothing, process, extension, nothing};
    return &x->p;
}
static const clap_plugin_factory_t factory = {count, describe, create};
// (Some do say things, and where they say them is where Prismo's own answers go.)
static bool init(const char *path)
{
    printf("parts: loaded from %s\n", path);
    fflush(stdout);
    return true;
}
static void deinit(void) {}
static const void *get(const char *id) { return strcmp(id, CLAP_PLUGIN_FACTORY_ID) ? NULL : &factory; }
CLAP_EXPORT const clap_plugin_entry_t clap_entry = {CLAP_VERSION_INIT, init, deinit, get};
