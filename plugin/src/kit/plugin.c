/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* plugin.c -- Prismo Kit as a CLAP instrument: sixteen pads played by notes, a step sequencer
 * that follows the host's transport, and outputs for the main mix, the two sends and every pad. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

uint32_t sy_hash_id(const char *id);

#define OUTPUTS (1 + PRISMO_KIT_SENDS + PRISMO_KIT_PADS)

static const char *const features[] = {
    CLAP_PLUGIN_FEATURE_INSTRUMENT, CLAP_PLUGIN_FEATURE_DRUM_MACHINE, CLAP_PLUGIN_FEATURE_DRUM,
    CLAP_PLUGIN_FEATURE_SAMPLER, CLAP_PLUGIN_FEATURE_STEREO, NULL,
};

const clap_plugin_descriptor_t kit_descriptor = {
    .clap_version = CLAP_VERSION_INIT,
    .id = KIT_ID,
    .name = "Prismo Kit",
    .vendor = PRISMO_VENDOR,
    .url = PRISMO_URL,
    .manual_url = PRISMO_URL "/tree/main/plugin",
    .support_url = PRISMO_URL "/issues",
    .version = PRISMO_PLUGIN_VERSION,
    .description = "A drum machine: sixteen synthesized or sampled pads, a step sequencer with "
                   "chance, flams and ratchets, and a stem for every pad. GPL-3.0-or-later.",
    .features = features,
};

/* ---- ports ----------------------------------------------------------------------------------- */

static uint32_t audio_count(const clap_plugin_t *plugin, bool is_input) { return is_input ? 0 : OUTPUTS; }

static bool audio_get(const clap_plugin_t *plugin, uint32_t i, bool is_input, clap_audio_port_info_t *info) {
    if (is_input || i >= OUTPUTS) return false;
    memset(info, 0, sizeof *info);
    info->id = i;
    if (i == 0) snprintf(info->name, sizeof info->name, "Main");
    else if (i <= PRISMO_KIT_SENDS) snprintf(info->name, sizeof info->name, "Send %c", 'A' + i - 1);
    else snprintf(info->name, sizeof info->name, "Pad %u", i - PRISMO_KIT_SENDS);
    info->flags = i == 0 ? CLAP_AUDIO_PORT_IS_MAIN : 0;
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
    snprintf(info->name, sizeof info->name, "Pads");
    return true;
}

static const clap_plugin_note_ports_t note_ports = {note_count, note_get};

/* the pads' names at their notes, for a host's drum editor */
static uint32_t names_count(const clap_plugin_t *plugin) { return PRISMO_KIT_PADS; }

static bool names_get(const clap_plugin_t *plugin, uint32_t i, clap_note_name_t *n) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    if (i >= PRISMO_KIT_PADS) return false;
    kt_lock(k); /* the kit only changes under the lock, and is only freed on this thread */
    const kt_kit *kit = atomic_load_explicit(&k->dirty, memory_order_relaxed) && k->pending_kit ? k->pending_kit : k->kit;
    snprintf(n->name, sizeof n->name, "%s", kit->names[i]);
    n->port = -1, n->channel = -1, n->key = (int16_t)kit->notes[i];
    kt_unlock(k);
    return true;
}

static const clap_plugin_note_name_t note_names = {names_count, names_get};

/* ---- an instance's life ------------------------------------------------------------------------- */

/* the values a fresh kit has: each pad's model and its model's own tune, decay, tone and snap */
static void read_defaults(float *values) {
    prismo_kit *e = prismo_kit_new(48000.f, 64);
    char id[64], label[64];
    float lo = 0, hi = 0;
    bool st = false;
    for (int i = 0; i < kt_param_count(); i++) {
        kt_param_describe(i, id, sizeof id, label, sizeof label, &lo, &hi, &st);
        float v = lo;
        if (i == kt_seq_index()) v = KT_SEQ_OFF;
        else if (i == kt_pattern_index()) v = 1;
        else if (i < kt_pad_base(0)) v = prismo_kit_get(e, prismo_kit_param_find(id));
        else {
            int pad = atoi(id + 1) - 1;
            const char *pid = strchr(id, '_') + 1;
            v = !strcmp(pid, "model") ? (float)prismo_kit_pad_model(e, pad)
                                      : prismo_kit_pad_get(e, pad, prismo_kit_pad_param_find(pid));
        }
        values[i] = v;
    }
    prismo_kit_free(e);
}

static bool kt_init(const clap_plugin_t *plugin) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    k->host_params = (const clap_host_params_t *)k->host->get_extension(k->host, CLAP_EXT_PARAMS);
    k->host_preset = (const clap_host_preset_load_t *)k->host->get_extension(k->host, CLAP_EXT_PRESET_LOAD);
    k->gui = &k->gui_store;
    pg_gui_init(k->gui, k->host, k, kt_make_editor);
    k->from_gui = calloc(1, sizeof *k->from_gui);
    k->host_state = (const clap_host_state_t *)k->host->get_extension(k->host, CLAP_EXT_STATE);
    k->kit_index = -1;
    k->count = kt_param_count();
    k->idstr = calloc((size_t)k->count, sizeof *k->idstr);
    k->ids = calloc((size_t)k->count, sizeof *k->ids);
    k->values = calloc((size_t)k->count, sizeof(float));
    k->shown = calloc((size_t)k->count, sizeof(float));
    k->mods = calloc((size_t)k->count, sizeof(float));
    k->pending = calloc((size_t)k->count, sizeof(float));
    k->defaults = calloc((size_t)k->count, sizeof(float));
    k->kit = calloc(1, sizeof *k->kit);
    if (!k->ids || !k->idstr || !k->from_gui || !k->values || !k->shown || !k->mods || !k->pending || !k->defaults || !k->kit) return false;
    char id[64], label[64];
    float lo = 0, hi = 0;
    bool st = false;
    for (int i = 0; i < k->count; i++) {
        kt_param_describe(i, id, sizeof id, label, sizeof label, &lo, &hi, &st);
        k->ids[i] = sy_hash_id(id);
        snprintf(k->idstr[i], sizeof k->idstr[i], "%.31s", id);
    }
    read_defaults(k->defaults);
    memcpy(k->values, k->defaults, sizeof(float) * (size_t)k->count);
    kt_kit_defaults(k->kit);
    k->tempo = 120;
    k->pattern_playing = -1;
    kt_load_factory(k, "Starter"); /* its grooves in the patterns... */
    k->values[kt_seq_index()] = k->shown[kt_seq_index()] = KT_SEQ_OFF; /* ...but quiet until asked */
    k->ready = true;
    return true;
}

static void kt_destroy(const clap_plugin_t *plugin) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    if (k->gui) pg_gui_free(k->gui);
    free(k->from_gui);
    free(k->idstr);
    kt_empty_trash(k);
    if (k->engine) prismo_kit_free(k->engine);
    if (k->pending_engine) prismo_kit_free(k->pending_engine);
    kt_kit_free(k->kit);
    kt_kit_free(k->pending_kit);
    free(k->scratch);
    free(k->ids);
    free(k->values);
    free(k->shown);
    free(k->mods);
    free(k->pending);
    free(k->defaults);
    free(k);
}

static bool kt_activate(const clap_plugin_t *plugin, double rate, uint32_t min_frames, uint32_t max_frames) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    if (max_frames == 0 || max_frames > (1u << 16)) max_frames = 4096;
    kt_empty_trash(k);
    kt_take_pending(k); /* a kit loaded while inactive: the kit now (any engine with it is rebuilt) */
    kt_empty_trash(k);
    if (k->engine) prismo_kit_free(k->engine);
    k->rate = rate;
    k->max_frames = max_frames;
    k->engine = kt_build(k->kit, k->values, rate, max_frames);
    k->scratch = malloc(sizeof(float) * 2 * max_frames * OUTPUTS);
    if (!k->engine || !k->scratch) {
        if (k->engine) prismo_kit_free(k->engine);
        free(k->scratch);
        k->engine = NULL, k->scratch = NULL;
        return false;
    }
    kt_apply_values(k->engine, k->values, k->mods);
    prismo_kit_set_by_id(k->engine, "tempo", (float)k->tempo);
    k->pattern_playing = -1;
    k->active = true;
    return true;
}

static void kt_deactivate(const clap_plugin_t *plugin) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    k->active = false;
    kt_empty_trash(k);
    kt_take_pending(k); /* a kit loaded but never played: it's the kit now */
    kt_empty_trash(k);
    if (k->engine) prismo_kit_free(k->engine);
    free(k->scratch);
    k->engine = NULL, k->scratch = NULL;
}

static bool kt_start(const clap_plugin_t *plugin) {
    ((kt_plugin *)plugin->plugin_data)->processing = true;
    return true;
}
static void kt_stop(const clap_plugin_t *plugin) { ((kt_plugin *)plugin->plugin_data)->processing = false; }

static void kt_reset(const clap_plugin_t *plugin) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    if (k->engine) prismo_kit_reset(k->engine);
    if (k->engine) kt_apply_values(k->engine, k->values, k->mods);
    k->pattern_playing = -1;
}

/* ---- process ---------------------------------------------------------------------------------- */

static void handle(kt_plugin *k, const clap_event_header_t *ev) {
    if (ev->space_id != CLAP_CORE_EVENT_SPACE_ID) return;
    switch (ev->type) {
    case CLAP_EVENT_NOTE_ON: {
        const clap_event_note_t *e = (const clap_event_note_t *)ev;
        if (e->key >= 0 && e->key <= 127) prismo_kit_note_on(k->engine, e->key, (float)e->velocity);
        break;
    }
    case CLAP_EVENT_NOTE_OFF:
    case CLAP_EVENT_NOTE_CHOKE: {
        const clap_event_note_t *e = (const clap_event_note_t *)ev;
        if (e->key >= 0 && e->key <= 127) prismo_kit_note_off(k->engine, e->key);
        else if (ev->type == CLAP_EVENT_NOTE_CHOKE) prismo_kit_cut(k->engine);
        break;
    }
    case CLAP_EVENT_MIDI: {
        const uint8_t *d = ((const clap_event_midi_t *)ev)->data;
        int st = d[0] & 0xf0;
        if (st == 0x90 && d[2]) prismo_kit_note_on(k->engine, d[1] & 0x7f, (d[2] & 0x7f) / 127.f);
        else if (st == 0x80 || (st == 0x90 && !d[2])) prismo_kit_note_off(k->engine, d[1] & 0x7f);
        else if (st == 0xb0 && (d[1] == 120 || d[1] == 123)) prismo_kit_cut(k->engine);
        break;
    }
    case CLAP_EVENT_PARAM_VALUE: {
        const clap_event_param_value_t *e = (const clap_event_param_value_t *)ev;
        kt_param_set(k, kt_param_index(k, e->param_id), (float)e->value);
        break;
    }
    case CLAP_EVENT_PARAM_MOD: {
        const clap_event_param_mod_t *e = (const clap_event_param_mod_t *)ev;
        if (e->note_id < 0 && e->key < 0) kt_param_mod(k, kt_param_index(k, e->param_id), (float)e->amount);
        break;
    }
    default:
        break;
    }
}

/* the sequencer: off, following the host's transport (position and all), or running on its own */
static void sequencer(kt_plugin *k, const clap_event_transport_t *t) {
    int mode = (int)k->values[kt_seq_index()];
    int pattern = (int)k->values[kt_pattern_index()] - 1;
    if (t && (t->flags & CLAP_TRANSPORT_HAS_TEMPO) && t->tempo > 0 && t->tempo != k->tempo) {
        k->tempo = t->tempo;
        prismo_kit_set_by_id(k->engine, "tempo", (float)t->tempo);
    }
    if (pattern != k->pattern_playing) {
        prismo_kit_queue_pattern(k->engine, pattern);
        k->pattern_playing = pattern;
    }
    bool host_playing = t && (t->flags & CLAP_TRANSPORT_IS_PLAYING);
    bool play = mode == KT_SEQ_FREE || (mode == KT_SEQ_FOLLOW && host_playing);
    if (play != (prismo_kit_playing(k->engine) != 0)) prismo_kit_play(k->engine, play);
    if (mode == KT_SEQ_FOLLOW && play && (t->flags & CLAP_TRANSPORT_HAS_BEATS_TIMELINE)) {
        double beat = (double)t->song_pos_beats / CLAP_BEATTIME_FACTOR;
        /* follow the host where it jumps (a loop, a click on the timeline), not every block */
        if (fabs(prismo_kit_position(k->engine) - beat) > 1e-3) prismo_kit_locate(k->engine, beat);
    }
}

static void render(kt_plugin *k, const clap_process_t *proc, uint32_t from, uint32_t to) {
    if (to <= from) return;
    uint32_t n = to - from, ports = proc->audio_outputs_count < OUTPUTS ? proc->audio_outputs_count : OUTPUTS;
    prismo_kit_outputs o = {0};
    float *buf[OUTPUTS];
    for (uint32_t p = 0; p < OUTPUTS; p++) buf[p] = p < ports ? k->scratch + (size_t)p * 2 * k->max_frames : NULL;
    o.main = buf[0];
    for (int s = 0; s < PRISMO_KIT_SENDS; s++) o.sends[s] = buf[1 + s];
    for (int p = 0; p < PRISMO_KIT_PADS; p++) o.pads[p] = buf[1 + PRISMO_KIT_SENDS + p];
    float *main_only = buf[0];
    if (!main_only) return;
    prismo_kit_render_outputs(k->engine, &o, (int)n);
    for (uint32_t i = 0; i < 2 * n; i++) k->block_peak = fmaxf(k->block_peak, fabsf(buf[0][i]));
    for (uint32_t p = 0; p < ports; p++) {
        const clap_audio_buffer_t *out = &proc->audio_outputs[p];
        for (uint32_t c = 0; c < 2 && c < out->channel_count; c++) {
            if (out->data32)
                for (uint32_t i = 0; i < n; i++) out->data32[c][from + i] = buf[p][2 * i + c];
            else if (out->data64)
                for (uint32_t i = 0; i < n; i++) out->data64[c][from + i] = buf[p][2 * i + c];
        }
    }
}

static void silence(const clap_process_t *proc, uint32_t from) {
    for (uint32_t p = 0; p < proc->audio_outputs_count; p++) {
        const clap_audio_buffer_t *out = &proc->audio_outputs[p];
        for (uint32_t c = 0; c < out->channel_count; c++) {
            uint32_t f = p < OUTPUTS && c < 2 ? from : 0; /* channels past stereo are always silent */
            if (out->data32) memset(out->data32[c] + f, 0, sizeof(float) * (proc->frames_count - f));
            else if (out->data64) memset(out->data64[c] + f, 0, sizeof(double) * (proc->frames_count - f));
        }
        proc->audio_outputs[p].constant_mask = 0;
    }
}

static clap_process_status kt_process(const clap_plugin_t *plugin, const clap_process_t *proc) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    if (!k->engine || proc->audio_outputs_count < 1) return CLAP_PROCESS_ERROR;
    kt_take_pending(k);
    kt_drain_gui(k, proc->out_events);
    sequencer(k, proc->transport);
    k->block_peak = 0;
    const clap_input_events_t *in = proc->in_events;
    uint32_t count = in->size(in), frames = proc->frames_count, at = 0;
    if (frames > k->max_frames) frames = k->max_frames;
    for (uint32_t e = 0; e < count; e++) {
        const clap_event_header_t *ev = in->get(in, e);
        uint32_t when = ev->time < frames ? ev->time : frames;
        if (when > at) {
            render(k, proc, at, when);
            at = when;
        }
        handle(k, ev);
    }
    render(k, proc, at, frames);
    silence(proc, frames);
    kt_publish(k);
    kt_update_display(k, frames);
    return CLAP_PROCESS_CONTINUE;
}

static const void *kt_get_extension(const clap_plugin_t *plugin, const char *id) {
    if (!strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &audio_ports;
    if (!strcmp(id, CLAP_EXT_NOTE_PORTS)) return &note_ports;
    if (!strcmp(id, CLAP_EXT_NOTE_NAME)) return &note_names;
    if (!strcmp(id, CLAP_EXT_PARAMS)) return &kt_params_ext;
    if (!strcmp(id, CLAP_EXT_STATE)) return &kt_state_ext;
    if (!strcmp(id, CLAP_EXT_PRESET_LOAD)) return &kt_preset_ext;
    if (!strcmp(id, CLAP_EXT_GUI)) return &pg_gui_ext;
    if (!strcmp(id, CLAP_EXT_TIMER_SUPPORT)) return &pg_timer_ext;
    if (!strcmp(id, CLAP_EXT_POSIX_FD_SUPPORT)) return &pg_fd_ext;
    return NULL;
}

static void kt_on_main_thread(const clap_plugin_t *plugin) { kt_empty_trash((kt_plugin *)plugin->plugin_data); }

const clap_plugin_t *kit_create(const clap_host_t *host) {
    kt_plugin *k = calloc(1, sizeof *k);
    if (!k) return NULL;
    k->host = host;
    atomic_flag_clear(&k->lock);
    atomic_init(&k->dirty, false);
    k->plugin.desc = &kit_descriptor;
    k->plugin.plugin_data = k;
    k->plugin.init = kt_init;
    k->plugin.destroy = kt_destroy;
    k->plugin.activate = kt_activate;
    k->plugin.deactivate = kt_deactivate;
    k->plugin.start_processing = kt_start;
    k->plugin.stop_processing = kt_stop;
    k->plugin.reset = kt_reset;
    k->plugin.process = kt_process;
    k->plugin.get_extension = kt_get_extension;
    k->plugin.on_main_thread = kt_on_main_thread;
    return &k->plugin;
}
