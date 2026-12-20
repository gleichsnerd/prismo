/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* plugin.c -- Prismo as a CLAP instrument: the entry point, the factory, an instance's life, its
 * ports, and process, which plays the host's events at the frame they fall on. */
#include <stdlib.h>
#include <string.h>

#include "internal.h"

static const char *const features[] = {
    CLAP_PLUGIN_FEATURE_INSTRUMENT, CLAP_PLUGIN_FEATURE_SYNTHESIZER, CLAP_PLUGIN_FEATURE_STEREO, NULL,
};

static const clap_plugin_descriptor_t descriptor = {
    .clap_version = CLAP_VERSION_INIT,
    .id = PC_ID,
    .name = PC_NAME,
    .vendor = PC_VENDOR,
    .url = PC_URL,
    .manual_url = PC_URL "/tree/main/plugin",
    .support_url = PC_URL "/issues",
    .version = PC_VERSION,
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

static bool pc_init(const clap_plugin_t *plugin) {
    pc_plugin *pc = (pc_plugin *)plugin->plugin_data;
    pc->host_params = (const clap_host_params_t *)pc->host->get_extension(pc->host, CLAP_EXT_PARAMS);
    pc->host_state = (const clap_host_state_t *)pc->host->get_extension(pc->host, CLAP_EXT_STATE);
    pc->count = prismo_param_count();
    pc->ids = calloc((size_t)pc->count, sizeof *pc->ids);
    pc->values = calloc((size_t)pc->count, sizeof(float));
    pc->pending = calloc((size_t)pc->count, sizeof(float));
    if (!pc->ids || !pc->values || !pc->pending) return false;
    for (int i = 0; i < pc->count; i++) {
        pc->ids[i] = pc_param_id(i);
        pc->values[i] = prismo_param_info(i)->def;
    }
    for (int k = 0; k < 128; k++) {
        pc->note_ids[k] = -1;
        pc->key_channel[k] = -1;
    }
    return true;
}

static void pc_destroy(const clap_plugin_t *plugin) {
    pc_plugin *pc = (pc_plugin *)plugin->plugin_data;
    if (pc->engine) prismo_free(pc->engine);
    free(pc->scratch);
    free(pc->ids);
    free(pc->values);
    free(pc->pending);
    free(pc);
}

static bool pc_activate(const clap_plugin_t *plugin, double rate, uint32_t min_frames, uint32_t max_frames) {
    pc_plugin *pc = (pc_plugin *)plugin->plugin_data;
    if (max_frames == 0 || max_frames > (1u << 16)) max_frames = 4096;
    pc->engine = prismo_new((float)rate, (int)(max_frames < 512 ? max_frames : 512));
    pc->scratch = malloc(sizeof(float) * 2 * max_frames);
    if (!pc->engine || !pc->scratch) {
        if (pc->engine) prismo_free(pc->engine);
        free(pc->scratch);
        pc->engine = NULL;
        pc->scratch = NULL;
        return false;
    }
    pc->rate = rate;
    pc->max_frames = max_frames;
    pc->tempo = 120;
    pc_take_pending(pc);
    for (int i = 0; i < pc->count; i++) prismo_set_now(pc->engine, i, pc->values[i]);
    return true;
}

static void pc_deactivate(const clap_plugin_t *plugin) {
    pc_plugin *pc = (pc_plugin *)plugin->plugin_data;
    if (pc->engine) prismo_free(pc->engine);
    free(pc->scratch);
    pc->engine = NULL;
    pc->scratch = NULL;
}

static bool pc_start(const clap_plugin_t *plugin) { return true; }
static void pc_stop(const clap_plugin_t *plugin) {}

static void pc_reset(const clap_plugin_t *plugin) {
    pc_plugin *pc = (pc_plugin *)plugin->plugin_data;
    if (pc->engine) prismo_reset(pc->engine);
    for (int k = 0; k < 128; k++) pc->note_ids[k] = -1;
}

/* ---- process ------------------------------------------------------------------------------- */

static void render(pc_plugin *pc, const clap_process_t *proc, uint32_t from, uint32_t to) {
    if (to <= from) return;
    uint32_t n = to - from;
    prismo_render(pc->engine, pc->scratch, (int)n);
    const clap_audio_buffer_t *out = &proc->audio_outputs[0];
    for (uint32_t c = 0; c < 2 && c < out->channel_count; c++) {
        if (out->data32) {
            float *d = out->data32[c] + from;
            for (uint32_t i = 0; i < n; i++) d[i] = pc->scratch[2 * i + c];
        } else if (out->data64) {
            double *d = out->data64[c] + from;
            for (uint32_t i = 0; i < n; i++) d[i] = pc->scratch[2 * i + c];
        }
    }
}

static clap_process_status pc_process(const clap_plugin_t *plugin, const clap_process_t *proc) {
    pc_plugin *pc = (pc_plugin *)plugin->plugin_data;
    if (!pc->engine || proc->audio_outputs_count < 1) return CLAP_PROCESS_ERROR;
    pc_take_pending(pc);

    const clap_event_transport_t *t = proc->transport;
    if (t && (t->flags & CLAP_TRANSPORT_HAS_TEMPO) && t->tempo > 0 && t->tempo != pc->tempo) {
        pc->tempo = t->tempo;
        prismo_set_tempo(pc->engine, (float)t->tempo);
    }

    /* events at the frame they fall on: render up to each, apply it, carry on. The engine takes
     * events at the start of its next render, so cutting the block there is what places them. */
    const clap_input_events_t *in = proc->in_events;
    uint32_t count = in->size(in), frames = proc->frames_count, at = 0;
    if (frames > pc->max_frames) frames = pc->max_frames;
    for (uint32_t k = 0; k < count; k++) {
        const clap_event_header_t *ev = in->get(in, k);
        uint32_t when = ev->time < frames ? ev->time : frames;
        if (when > at) {
            render(pc, proc, at, when);
            at = when;
        }
        pc_handle_event(pc, ev);
    }
    render(pc, proc, at, frames);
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

static const void *pc_get_extension(const clap_plugin_t *plugin, const char *id) {
    if (!strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &audio_ports;
    if (!strcmp(id, CLAP_EXT_NOTE_PORTS)) return &note_ports;
    if (!strcmp(id, CLAP_EXT_PARAMS)) return &pc_params_ext;
    if (!strcmp(id, CLAP_EXT_STATE)) return &pc_state_ext;
    return NULL;
}

static void pc_on_main_thread(const clap_plugin_t *plugin) {}

/* ---- the factory and the entry point ------------------------------------------------------- */

static const clap_plugin_t *create(const clap_host_t *host) {
    pc_plugin *pc = calloc(1, sizeof *pc);
    if (!pc) return NULL;
    pc->host = host;
    atomic_flag_clear(&pc->lock);
    atomic_init(&pc->dirty, false);
    pc->plugin.desc = &descriptor;
    pc->plugin.plugin_data = pc;
    pc->plugin.init = pc_init;
    pc->plugin.destroy = pc_destroy;
    pc->plugin.activate = pc_activate;
    pc->plugin.deactivate = pc_deactivate;
    pc->plugin.start_processing = pc_start;
    pc->plugin.stop_processing = pc_stop;
    pc->plugin.reset = pc_reset;
    pc->plugin.process = pc_process;
    pc->plugin.get_extension = pc_get_extension;
    pc->plugin.on_main_thread = pc_on_main_thread;
    return &pc->plugin;
}

static uint32_t factory_count(const clap_plugin_factory_t *f) { return 1; }

static const clap_plugin_descriptor_t *factory_descriptor(const clap_plugin_factory_t *f, uint32_t index) {
    return index == 0 ? &descriptor : NULL;
}

static const clap_plugin_t *factory_create(const clap_plugin_factory_t *f, const clap_host_t *host,
                                           const char *id) {
    if (!clap_version_is_compatible(host->clap_version) || strcmp(id, PC_ID)) return NULL;
    return create(host);
}

static const clap_plugin_factory_t factory = {factory_count, factory_descriptor, factory_create};

static bool entry_init(const char *path) { return true; }
static void entry_deinit(void) {}

static const void *entry_get_factory(const char *id) {
    return strcmp(id, CLAP_PLUGIN_FACTORY_ID) ? NULL : &factory;
}

CLAP_EXPORT const clap_plugin_entry_t clap_entry = {
    CLAP_VERSION_INIT, entry_init, entry_deinit, entry_get_factory,
};
