/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* plugin.c -- Prismo, the synth, as a CLAP instrument: its descriptor, an instance's life, its
 * ports, and process, which plays the host's events at the frame they fall on. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

static const char *const features[] = {
    CLAP_PLUGIN_FEATURE_INSTRUMENT, CLAP_PLUGIN_FEATURE_SYNTHESIZER, CLAP_PLUGIN_FEATURE_STEREO, NULL,
};

const clap_plugin_descriptor_t sy_descriptor = {
    .clap_version = CLAP_VERSION_INIT,
    .id = SY_ID,
    .name = "Prismo",
    .vendor = PRISMO_VENDOR,
    .url = PRISMO_URL,
    .manual_url = PRISMO_URL "/tree/main/plugin",
    .support_url = PRISMO_URL "/issues",
    .version = PRISMO_PLUGIN_VERSION,
    .description = "A deep polyphonic wavetable synthesizer: three oscillators, two filters, "
                   "a 64-route mod matrix and a twelve-slot effects rack. GPL-3.0-or-later.",
    .features = features,
};

/* ---- ports --------------------------------------------------------------------------------- */

static uint32_t audio_count(const clap_plugin_t *plugin, bool is_input) { return is_input ? 0 : 1; }

static bool audio_get(const clap_plugin_t *plugin, uint32_t index, bool is_input, clap_audio_port_info_t *info) {
    if (is_input || index) return false;
    memset(info, 0, sizeof *info);
    info->id = 0;
    strcpy(info->name, "Out");
    info->flags = CLAP_AUDIO_PORT_IS_MAIN;
    info->channel_count = 2;
    info->port_type = CLAP_PORT_STEREO;
    info->in_place_pair = CLAP_INVALID_ID;
    return true;
}

static const clap_plugin_audio_ports_t audio_ports = {audio_count, audio_get};

static uint32_t note_count(const clap_plugin_t *plugin, bool is_input) { return is_input ? 1 : 0; }

static bool note_get(const clap_plugin_t *plugin, uint32_t index, bool is_input, clap_note_port_info_t *info) {
    if (!is_input || index) return false;
    memset(info, 0, sizeof *info);
    info->id = 0;
    info->supported_dialects = CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI | CLAP_NOTE_DIALECT_MIDI_MPE;
    info->preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
    strcpy(info->name, "Notes");
    return true;
}

static const clap_plugin_note_ports_t note_ports = {note_count, note_get};

/* ---- an instance's life ---------------------------------------------------------------------- */

static bool sy_init(const clap_plugin_t *plugin) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    s->host_params = (const clap_host_params_t *)s->host->get_extension(s->host, CLAP_EXT_PARAMS);
    s->host_preset = (const clap_host_preset_load_t *)s->host->get_extension(s->host, CLAP_EXT_PRESET_LOAD);
    s->gui = &s->gui_store;
    pg_gui_init(s->gui, s->host, s, sy_make_editor);
    s->from_gui = calloc(1, sizeof *s->from_gui);
    s->preset = -1;
    snprintf(s->name, sizeof s->name, "Init");
    s->engine_count = prismo_param_count();
    s->count = s->engine_count + SY_TABLE_PARAMS;
    s->ids = calloc((size_t)s->count, sizeof *s->ids);
    s->values = calloc((size_t)s->count, sizeof(float));
    s->mods = calloc((size_t)s->count, sizeof(float));
    s->pending = calloc((size_t)s->count, sizeof(float));
    s->shown = calloc((size_t)s->count, sizeof(float));
    s->src = calloc(1, sizeof *s->src);
    if (!s->ids || !s->values || !s->mods || !s->pending || !s->shown || !s->src || !s->from_gui) return false;
    for (int i = 0; i < s->count; i++) {
        const char *id, *label;
        float lo = 0, hi = 0, def = 0;
        bool stepped = false;
        sy_param_describe(i, &id, &label, &lo, &hi, &def, &stepped);
        s->ids[i] = sy_hash_id(id);
        s->values[i] = s->shown[i] = def;
    }
    for (int k = 0; k < 128; k++) {
        s->note_ids[k] = -1;
        s->key_channel[k] = -1;
    }
    return true;
}

static void sy_destroy(const clap_plugin_t *plugin) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    if (s->gui) pg_gui_free(s->gui);
    free(s->from_gui);
    if (s->engine) prismo_free(s->engine);
    free(s->scratch);
    free(s->ids);
    free(s->values);
    free(s->mods);
    free(s->pending);
    free(s->shown);
    sy_sources_free(s->src);
    sy_sources_free(s->pending_src);
    sy_sources_free(s->trash);
    free(s);
}

static bool sy_activate(const clap_plugin_t *plugin, double rate, uint32_t min_frames, uint32_t max_frames) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    if (max_frames == 0 || max_frames > (1u << 16)) max_frames = 4096;
    s->engine = prismo_new((float)rate, (int)(max_frames < 512 ? max_frames : 512));
    s->scratch = malloc(sizeof(float) * 2 * max_frames);
    if (!s->engine || !s->scratch) {
        if (s->engine) prismo_free(s->engine);
        free(s->scratch);
        s->engine = NULL;
        s->scratch = NULL;
        return false;
    }
    s->rate = rate;
    s->max_frames = max_frames;
    s->tempo = 120;
    sy_take_pending(s);
    for (int i = 0; i < s->engine_count; i++) prismo_set_now(s->engine, i, s->values[i] + s->mods[i]);
    sy_apply_samples(s);
    for (int w = 0; w < PRISMO_OSCS; w++) s->tables_dirty[w] = true;
    sy_apply_tables(s, false);
    return true;
}

static void sy_deactivate(const clap_plugin_t *plugin) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    if (s->engine) prismo_free(s->engine);
    free(s->scratch);
    s->engine = NULL;
    s->scratch = NULL;
}

static bool sy_start(const clap_plugin_t *plugin) {
    ((sy_plugin *)plugin->plugin_data)->processing = true;
    return true;
}
static void sy_stop(const clap_plugin_t *plugin) { ((sy_plugin *)plugin->plugin_data)->processing = false; }

static void sy_reset(const clap_plugin_t *plugin) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    if (s->engine) prismo_reset(s->engine);
    for (int k = 0; k < 128; k++) s->note_ids[k] = -1, s->key_channel[k] = -1, s->started[k] = false;
}

/* ---- process ------------------------------------------------------------------------------- */

static void render(sy_plugin *s, const clap_process_t *proc, uint32_t from, uint32_t to) {
    if (to <= from) return;
    uint32_t n = to - from;
    prismo_render(s->engine, s->scratch, (int)n);
    for (uint32_t i = 0; i < 2 * n; i++) s->block_peak = fmaxf(s->block_peak, fabsf(s->scratch[i]));
    const clap_audio_buffer_t *out = &proc->audio_outputs[0];
    for (uint32_t c = 0; c < 2 && c < out->channel_count; c++) {
        if (out->data32) {
            float *d = out->data32[c] + from;
            for (uint32_t i = 0; i < n; i++) d[i] = s->scratch[2 * i + c];
        } else if (out->data64) {
            double *d = out->data64[c] + from;
            for (uint32_t i = 0; i < n; i++) d[i] = s->scratch[2 * i + c];
        }
    }
}

static clap_process_status sy_process(const clap_plugin_t *plugin, const clap_process_t *proc) {
    sy_plugin *s = (sy_plugin *)plugin->plugin_data;
    if (!s->engine || proc->audio_outputs_count < 1) return CLAP_PROCESS_ERROR;
    sy_take_pending(s);
    sy_drain_gui(s, proc->out_events); /* the editor's changes, told to the host */
    prismo_commit_wavetables(s->engine); /* tables built since the last block go in */
    s->block_peak = 0;

    const clap_event_transport_t *t = proc->transport;
    if (t && (t->flags & CLAP_TRANSPORT_HAS_TEMPO) && t->tempo > 0 && t->tempo != s->tempo) {
        s->tempo = t->tempo;
        prismo_set_tempo(s->engine, (float)t->tempo);
    }

    /* events at the frame they fall on: render up to each, apply it, carry on. The engine takes
     * events at the start of its next render, so cutting the block there is what places them. */
    const clap_input_events_t *in = proc->in_events;
    uint32_t count = in->size(in), frames = proc->frames_count, at = 0;
    if (frames > s->max_frames) frames = s->max_frames;
    for (uint32_t k = 0; k < count; k++) {
        const clap_event_header_t *ev = in->get(in, k);
        uint32_t when = ev->time < frames ? ev->time : frames;
        if (when > at) {
            render(s, proc, at, when);
            at = when;
        }
        s->out = proc->out_events, s->out_time = when;
        sy_handle_event(s, ev);
        s->out = NULL;
    }
    render(s, proc, at, frames);
    s->out = proc->out_events, s->out_time = frames ? frames - 1 : 0;
    sy_notes_ending(s);
    s->out = NULL;
    sy_apply_tables(s, true); /* a table choice changed in this block: start building it */
    sy_publish(s);
    sy_update_display(s, s->block_peak, frames);
    for (uint32_t c = 0; c < proc->audio_outputs[0].channel_count; c++) {
        if (c < 2 && frames == proc->frames_count) continue;
        /* channels past stereo, and anything past max_frames, are silence */
        uint32_t from = c < 2 ? frames : 0;
        if (proc->audio_outputs[0].data32)
            memset(proc->audio_outputs[0].data32[c] + from, 0, sizeof(float) * (proc->frames_count - from));
        else if (proc->audio_outputs[0].data64)
            memset(proc->audio_outputs[0].data64[c] + from, 0, sizeof(double) * (proc->frames_count - from));
    }
    proc->audio_outputs[0].constant_mask = 0;
    return CLAP_PROCESS_CONTINUE;
}

/* how many voices the engine plays, for hosts laying out per-voice modulation */
static bool voice_get(const clap_plugin_t *plugin, clap_voice_info_t *info) {
    info->voice_count = info->voice_capacity = 8;
    info->flags = 0;
    return true;
}
static const clap_plugin_voice_info_t voice_info = {voice_get};

static const void *sy_get_extension(const clap_plugin_t *plugin, const char *id) {
    if (!strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &audio_ports;
    if (!strcmp(id, CLAP_EXT_NOTE_PORTS)) return &note_ports;
    if (!strcmp(id, CLAP_EXT_PARAMS)) return &sy_params_ext;
    if (!strcmp(id, CLAP_EXT_STATE)) return &sy_state_ext;
    if (!strcmp(id, CLAP_EXT_PRESET_LOAD)) return &sy_preset_ext;
    if (!strcmp(id, CLAP_EXT_VOICE_INFO)) return &voice_info;
    if (!strcmp(id, CLAP_EXT_GUI)) return &pg_gui_ext;
    if (!strcmp(id, CLAP_EXT_TIMER_SUPPORT)) return &pg_timer_ext;
    if (!strcmp(id, CLAP_EXT_POSIX_FD_SUPPORT)) return &pg_fd_ext;
    return NULL;
}

static void sy_on_main_thread(const clap_plugin_t *plugin) { sy_empty_trash((sy_plugin *)plugin->plugin_data); }


const clap_plugin_t *sy_create(const clap_host_t *host) {
    sy_plugin *s = calloc(1, sizeof *s);
    if (!s) return NULL;
    s->host = host;
    atomic_flag_clear(&s->lock);
    atomic_init(&s->dirty, false);
    s->plugin.desc = &sy_descriptor;
    s->plugin.plugin_data = s;
    s->plugin.init = sy_init;
    s->plugin.destroy = sy_destroy;
    s->plugin.activate = sy_activate;
    s->plugin.deactivate = sy_deactivate;
    s->plugin.start_processing = sy_start;
    s->plugin.stop_processing = sy_stop;
    s->plugin.reset = sy_reset;
    s->plugin.process = sy_process;
    s->plugin.get_extension = sy_get_extension;
    s->plugin.on_main_thread = sy_on_main_thread;
    return &s->plugin;
}
