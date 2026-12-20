/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* plugin.c -- Prismo Sampler as a CLAP instrument: multisampled instruments (zones by key and
 * velocity, round robin, loops, release triggers), played by notes, MIDI, the sustain pedal and
 * pitch bend; the factory Keys and Choir; samples added from WAV files in its editor. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

uint32_t sy_hash_id(const char *id);

static const char *const features[] = {
    CLAP_PLUGIN_FEATURE_INSTRUMENT, CLAP_PLUGIN_FEATURE_SAMPLER, CLAP_PLUGIN_FEATURE_STEREO, NULL,
};

const clap_plugin_descriptor_t sm_descriptor = {
    .clap_version = CLAP_VERSION_INIT,
    .id = SM_ID,
    .name = "Prismo Sampler",
    .vendor = PRISMO_VENDOR,
    .url = PRISMO_URL,
    .manual_url = PRISMO_URL "/tree/main/plugin",
    .support_url = PRISMO_URL "/issues",
    .version = PRISMO_PLUGIN_VERSION,
    .description = "A multisampler: zones by key and velocity, round robin, loops, release triggers "
                   "and a filter. GPL-3.0-or-later.",
    .features = features,
};

static uint32_t audio_count(const clap_plugin_t *plugin, bool is_input) { return is_input ? 0 : 1; }
static bool audio_get(const clap_plugin_t *plugin, uint32_t i, bool is_input, clap_audio_port_info_t *info) {
    if (is_input || i) return false;
    memset(info, 0, sizeof *info);
    snprintf(info->name, sizeof info->name, "Out");
    info->flags = CLAP_AUDIO_PORT_IS_MAIN;
    info->channel_count = 2;
    info->port_type = CLAP_PORT_STEREO;
    info->in_place_pair = CLAP_INVALID_ID;
    return true;
}
static const clap_plugin_audio_ports_t audio_ports = {audio_count, audio_get};

static uint32_t note_count(const clap_plugin_t *plugin, bool is_input) { return is_input ? 1 : 0; }
static bool note_get(const clap_plugin_t *plugin, uint32_t i, bool is_input, clap_note_port_info_t *info) {
    if (!is_input || i) return false;
    memset(info, 0, sizeof *info);
    info->supported_dialects = CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI;
    info->preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
    snprintf(info->name, sizeof info->name, "Notes");
    return true;
}
static const clap_plugin_note_ports_t note_ports = {note_count, note_get};

static bool voice_get(const clap_plugin_t *plugin, clap_voice_info_t *info) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    int poly = prismo_sampler_param_find("polyphony");
    sm_lock(s);
    info->voice_count = poly >= 0 ? (uint32_t)s->shown[poly] : 32;
    sm_unlock(s);
    info->voice_capacity = PRISMO_SAMPLER_MAX_VOICES;
    info->flags = CLAP_VOICE_INFO_SUPPORTS_OVERLAPPING_NOTES;
    return true;
}
static const clap_plugin_voice_info_t voice_info = {voice_get};

/* ---- life ----------------------------------------------------------------------------------------- */

static bool sm_init(const clap_plugin_t *plugin) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    s->gui = &s->gui_store;
    pg_gui_init(s->gui, s->host, s, sm_make_editor);
    s->host_params = (const clap_host_params_t *)s->host->get_extension(s->host, CLAP_EXT_PARAMS);
    s->host_preset = (const clap_host_preset_load_t *)s->host->get_extension(s->host, CLAP_EXT_PRESET_LOAD);
    s->host_state = (const clap_host_state_t *)s->host->get_extension(s->host, CLAP_EXT_STATE);
    s->count = prismo_sampler_param_count();
    s->from_gui = calloc(1, sizeof *s->from_gui);
    s->ids = calloc((size_t)s->count, sizeof *s->ids);
    s->values = calloc((size_t)s->count, sizeof(float));
    s->shown = calloc((size_t)s->count, sizeof(float));
    s->pending = calloc((size_t)s->count, sizeof(float));
    s->mods = calloc((size_t)s->count, sizeof(float));
    s->inst = sm_inst_copy(NULL);
    if (!s->from_gui || !s->ids || !s->values || !s->shown || !s->pending || !s->mods || !s->inst) return false;
    for (int i = 0; i < s->count; i++) {
        const prismo_sampler_param *p = prismo_sampler_param_info(i);
        s->ids[i] = sy_hash_id(p->id);
        s->values[i] = s->shown[i] = p->def;
    }
    for (int k = 0; k < 128; k++) s->note_ids[k] = -1;
    s->preset = -1;
    sm_load_factory(s, 0); /* a new instance plays Keys */
    s->ready = true;
    return true;
}

static void sm_destroy(const clap_plugin_t *plugin) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    if (s->gui) pg_gui_free(s->gui);
    sm_empty_trash(s);
    if (s->engine) prismo_sampler_free(s->engine);
    if (s->pending_engine) prismo_sampler_free(s->pending_engine);
    sm_inst_free(s->inst);
    sm_inst_free(s->pending_inst);
    free(s->from_gui), free(s->ids), free(s->values), free(s->shown), free(s->pending), free(s->mods), free(s->scratch);
    free(s);
}

static bool sm_activate(const clap_plugin_t *plugin, double rate, uint32_t min_frames, uint32_t max_frames) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    if (max_frames == 0 || max_frames > (1u << 16)) max_frames = 4096;
    sm_empty_trash(s);
    sm_take_pending(s);
    sm_empty_trash(s);
    if (s->engine) prismo_sampler_free(s->engine);
    s->rate = rate, s->max_frames = max_frames;
    s->engine = sm_build(s->inst, s->values, rate, max_frames);
    s->scratch = malloc(sizeof(float) * 2 * max_frames);
    if (!s->engine || !s->scratch) {
        if (s->engine) prismo_sampler_free(s->engine);
        free(s->scratch);
        s->engine = NULL, s->scratch = NULL;
        return false;
    }
    s->active = true;
    return true;
}

static void sm_deactivate(const clap_plugin_t *plugin) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    s->active = false;
    sm_empty_trash(s);
    sm_take_pending(s);
    sm_empty_trash(s);
    if (s->engine) prismo_sampler_free(s->engine);
    free(s->scratch);
    s->engine = NULL, s->scratch = NULL;
}

static bool sm_start(const clap_plugin_t *plugin) { return ((sm_plugin *)plugin->plugin_data)->processing = true; }
static void sm_stop(const clap_plugin_t *plugin) { ((sm_plugin *)plugin->plugin_data)->processing = false; }
static void sm_reset(const clap_plugin_t *plugin) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    if (s->engine) prismo_sampler_reset(s->engine);
}

/* ---- process ---------------------------------------------------------------------------------- */

static void note_end(sm_plugin *s, const clap_output_events_t *out, int key, uint32_t time) {
    if (!s->started[key]) return;
    s->started[key] = false;
    if (out) {
        clap_event_note_t e = {{sizeof e, time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_NOTE_END, 0}, s->note_ids[key], 0, -1,
                               (int16_t)key, 0};
        out->try_push(out, &e.header);
    }
    s->note_ids[key] = -1;
}

static void handle(sm_plugin *s, const clap_event_header_t *ev, const clap_output_events_t *out) {
    if (ev->space_id != CLAP_CORE_EVENT_SPACE_ID) return;
    switch (ev->type) {
    case CLAP_EVENT_NOTE_ON: {
        const clap_event_note_t *e = (const clap_event_note_t *)ev;
        if (e->key < 0 || e->key > 127) break;
        if (s->started[e->key] && s->note_ids[e->key] != e->note_id) note_end(s, out, e->key, ev->time);
        s->started[e->key] = true, s->note_ids[e->key] = e->note_id;
        prismo_sampler_note_on(s->engine, e->key, (float)e->velocity);
        break;
    }
    case CLAP_EVENT_NOTE_OFF:
    case CLAP_EVENT_NOTE_CHOKE: {
        const clap_event_note_t *e = (const clap_event_note_t *)ev;
        if (e->key >= 0 && e->key <= 127) prismo_sampler_note_off(s->engine, e->key);
        else if (ev->type == CLAP_EVENT_NOTE_CHOKE) prismo_sampler_cut(s->engine);
        else prismo_sampler_all_notes_off(s->engine);
        break;
    }
    case CLAP_EVENT_MIDI: {
        const uint8_t *d = ((const clap_event_midi_t *)ev)->data;
        int st = d[0] & 0xf0;
        if (st == 0x90 && d[2]) {
            s->started[d[1] & 0x7f] = true;
            prismo_sampler_note_on(s->engine, d[1] & 0x7f, (d[2] & 0x7f) / 127.f);
        } else if (st == 0x80 || (st == 0x90 && !d[2])) {
            prismo_sampler_note_off(s->engine, d[1] & 0x7f);
        } else if (st == 0xb0 && d[1] == 64) {
            prismo_sampler_sustain(s->engine, d[2] >= 64);
        } else if (st == 0xb0 && (d[1] == 120 || d[1] == 123)) {
            d[1] == 120 ? prismo_sampler_all_sound_off(s->engine) : prismo_sampler_all_notes_off(s->engine);
        } else if (st == 0xe0) {
            float b = (float)(((d[2] & 0x7f) << 7 | (d[1] & 0x7f)) - 8192) / 8192.f;
            prismo_sampler_pitch_bend(s->engine, 2.f * b);
        }
        break;
    }
    case CLAP_EVENT_PARAM_VALUE: {
        const clap_event_param_value_t *e = (const clap_event_param_value_t *)ev;
        sm_param_set(s, sm_param_index(s, e->param_id), (float)e->value);
        break;
    }
    case CLAP_EVENT_PARAM_MOD: {
        const clap_event_param_mod_t *e = (const clap_event_param_mod_t *)ev;
        int i = sm_param_index(s, e->param_id);
        if (i >= 0 && e->note_id < 0 && e->key < 0) {
            s->mods[i] = (float)e->amount;
            sm_param_set(s, i, s->values[i]);
        }
        break;
    }
    default:
        break;
    }
}

static void render(sm_plugin *s, const clap_process_t *proc, uint32_t from, uint32_t to) {
    if (to <= from) return;
    uint32_t n = to - from;
    prismo_sampler_render(s->engine, s->scratch, (int)n);
    const clap_audio_buffer_t *out = &proc->audio_outputs[0];
    for (uint32_t i = 0; i < 2 * n; i++) s->block_peak = fmaxf(s->block_peak, fabsf(s->scratch[i]));
    for (uint32_t c = 0; c < 2 && c < out->channel_count; c++) {
        if (out->data32)
            for (uint32_t i = 0; i < n; i++) out->data32[c][from + i] = s->scratch[2 * i + c];
        else if (out->data64)
            for (uint32_t i = 0; i < n; i++) out->data64[c][from + i] = s->scratch[2 * i + c];
    }
}

static clap_process_status sm_process(const clap_plugin_t *plugin, const clap_process_t *proc) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    if (!s->engine || proc->audio_outputs_count < 1) return CLAP_PROCESS_ERROR;
    sm_take_pending(s);
    sm_drain_gui(s, proc->out_events);
    s->block_peak = 0;
    const clap_input_events_t *in = proc->in_events;
    uint32_t count = in->size(in), frames = proc->frames_count, at = 0;
    if (frames > s->max_frames) frames = s->max_frames;
    for (uint32_t k = 0; k < count; k++) {
        const clap_event_header_t *ev = in->get(in, k);
        uint32_t when = ev->time < frames ? ev->time : frames;
        if (when > at) render(s, proc, at, when), at = when;
        handle(s, ev, proc->out_events);
    }
    render(s, proc, at, frames);
    /* notes whose voices have all gone: tell the host */
    if (prismo_sampler_readout(s->engine, PRISMO_SAMPLER_READ_VOICES) == 0)
        for (int k = 0; k < 128; k++)
            if (s->started[k]) note_end(s, proc->out_events, k, frames ? frames - 1 : 0);
    const clap_audio_buffer_t *out = &proc->audio_outputs[0];
    for (uint32_t c = 0; c < out->channel_count; c++) {
        uint32_t f = c < 2 ? frames : 0;
        if (f >= proc->frames_count) continue;
        if (out->data32) memset(out->data32[c] + f, 0, sizeof(float) * (proc->frames_count - f));
        else if (out->data64) memset(out->data64[c] + f, 0, sizeof(double) * (proc->frames_count - f));
    }
    sm_publish(s);
    sm_update_display(s, frames);
    return CLAP_PROCESS_CONTINUE;
}

static const void *sm_get_extension(const clap_plugin_t *plugin, const char *id) {
    if (!strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &audio_ports;
    if (!strcmp(id, CLAP_EXT_NOTE_PORTS)) return &note_ports;
    if (!strcmp(id, CLAP_EXT_PARAMS)) return &sm_params_ext;
    if (!strcmp(id, CLAP_EXT_STATE)) return &sm_state_ext;
    if (!strcmp(id, CLAP_EXT_PRESET_LOAD)) return &sm_preset_ext;
    if (!strcmp(id, CLAP_EXT_VOICE_INFO)) return &voice_info;
    if (!strcmp(id, CLAP_EXT_GUI)) return &pg_gui_ext;
    if (!strcmp(id, CLAP_EXT_TIMER_SUPPORT)) return &pg_timer_ext;
    if (!strcmp(id, CLAP_EXT_POSIX_FD_SUPPORT)) return &pg_fd_ext;
    return NULL;
}

static void sm_on_main_thread(const clap_plugin_t *plugin) { sm_empty_trash((sm_plugin *)plugin->plugin_data); }

const clap_plugin_t *sm_create(const clap_host_t *host) {
    sm_plugin *s = calloc(1, sizeof *s);
    if (!s) return NULL;
    s->host = host;
    atomic_flag_clear(&s->lock);
    atomic_init(&s->dirty, false);
    s->plugin.desc = &sm_descriptor;
    s->plugin.plugin_data = s;
    s->plugin.init = sm_init;
    s->plugin.destroy = sm_destroy;
    s->plugin.activate = sm_activate;
    s->plugin.deactivate = sm_deactivate;
    s->plugin.start_processing = sm_start;
    s->plugin.stop_processing = sm_stop;
    s->plugin.reset = sm_reset;
    s->plugin.process = sm_process;
    s->plugin.get_extension = sm_get_extension;
    s->plugin.on_main_thread = sm_on_main_thread;
    return &s->plugin;
}
