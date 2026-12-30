/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* prismo_engine.c -- Prismo Engine's public API (include/prismo_engine.h) over the engine.
 *
 * It keeps each parameter's target and glides continuous ones toward it every 64 frames,
 * queues note events for the start of the next render, checks what it is handed, and calls the
 * engine (internal.h). */
#include "internal.h"

#include <ctype.h>
#include <stdio.h>

#define PRISMO_CHUNK 64        /* frames between parameter updates */
#define PRISMO_GLIDE_SECONDS 0.02f
#define PRISMO_QUEUE 256       /* events between two renders */

struct prismo {
    engine *eng;
    int max_block;
    float target[P_COUNT], cur[P_COUNT];
    unsigned char moving[P_COUNT];
    int any_moving;
    float coef;
    pe_event queue[PRISMO_QUEUE];
    int queued;
};

/* ---- lifetime -------------------------------------------------------------- */

prismo *prismo_new(float sample_rate, int max_block) {
    if (!(sample_rate > 0.f) || max_block < 1) return NULL;
    prismo *p = (prismo *)calloc(1, sizeof(prismo));
    if (!p) return NULL;
    p->max_block = max_block;
    p->eng = pe_create(sample_rate, max_block);
    if (!p->eng) {
        free(p);
        return NULL;
    }
    p->coef = 1.f - expf(-(float)PRISMO_CHUNK / (PRISMO_GLIDE_SECONDS * sample_rate));
    prismo_defaults(p);
    return p;
}

void prismo_free(prismo *p) {
    if (!p) return;
    pe_destroy(p->eng);
    free(p);
}

void prismo_reset(prismo *p) {
    if (!p) return;
    p->queued = 0;
    pe_reset(p->eng);
}

const char *prismo_version(void) {
    static char v[24];
    if (!v[0]) snprintf(v, sizeof v, "%d.%d.%d", PRISMO_VERSION_MAJOR, PRISMO_VERSION_MINOR, PRISMO_VERSION_PATCH);
    return v;
}

/* ---- parameters ------------------------------------------------------------ */

int prismo_param_count(void) { return P_COUNT; }

const prismo_param *prismo_param_info(int index) {
    if (index < 0 || index >= P_COUNT) return NULL;
    return &pe_params[index];
}

int prismo_param_find(const char *id) {
    if (!id) return -1;
    for (int i = 0; i < P_COUNT; i++)
        if (strcmp(pe_params[i].id, id) == 0) return i;
    return -1;
}

int prismo_param_choice(int index, const char *name) {
    const prismo_param *in = prismo_param_info(index);
    if (!in || !name || !(in->flags & PRISMO_PARAM_STEPPED) || !strchr(in->unit, '|')) return -1;
    size_t len = strlen(name);
    int k = 0;
    for (const char *s = in->unit; *s; k++) {
        const char *e = strchr(s, '|');
        size_t n = e ? (size_t)(e - s) : strlen(s);
        if (n == len) {
            size_t i = 0;
            while (i < n && tolower((unsigned char)s[i]) == tolower((unsigned char)name[i])) i++;
            if (i == n) return (int)in->min + k;
        }
        if (!e) break;
        s = e + 1;
    }
    return -1;
}

int prismo_set_choice(prismo *p, const char *id, const char *choice) {
    int i = prismo_param_find(id), v = prismo_param_choice(i, choice);
    if (v < 0) return -1;
    prismo_set(p, i, (float)v);
    return 0;
}

static float clamp_to(const prismo_param *in, float v) {
    if (!(v == v)) v = in->def; /* NaN */
    if (v < in->min) v = in->min;
    if (v > in->max) v = in->max;
    if (in->flags & (PRISMO_PARAM_STEPPED | PRISMO_PARAM_TOGGLE)) v = floorf(v + 0.5f);
    return v;
}

void prismo_set(prismo *p, int index, float value) {
    if (!p || index < 0 || index >= P_COUNT) return;
    const prismo_param *in = &pe_params[index];
    float v = clamp_to(in, value);
    p->target[index] = v;
    if (in->flags & (PRISMO_PARAM_STEPPED | PRISMO_PARAM_TOGGLE)) {
        p->cur[index] = v;
        pe_set_param(p->eng, index, v);
    } else if (p->cur[index] != v) {
        p->moving[index] = 1, p->any_moving = 1;
    }
}

int prismo_set_by_id(prismo *p, const char *id, float value) {
    int i = prismo_param_find(id);
    if (i < 0) return -1;
    prismo_set(p, i, value);
    return 0;
}

void prismo_set_now(prismo *p, int index, float value) {
    if (!p || index < 0 || index >= P_COUNT) return;
    float v = clamp_to(&pe_params[index], value);
    p->target[index] = p->cur[index] = v;
    p->moving[index] = 0;
    pe_set_param(p->eng, index, v);
}

float prismo_get(const prismo *p, int index) {
    if (!p || index < 0 || index >= P_COUNT) return 0.f;
    return p->target[index];
}

void prismo_defaults(prismo *p) {
    if (!p) return;
    for (int i = 0; i < P_COUNT; i++) prismo_set_now(p, i, pe_params[i].def);
    p->any_moving = 0;
}

/* bring gliding parameters a chunk closer to where they're headed */
static void glide(prismo *p) {
    if (!p->any_moving) return;
    int still = 0;
    for (int i = 0; i < P_COUNT; i++) {
        if (!p->moving[i]) continue;
        const prismo_param *in = &pe_params[i];
        float diff = p->target[i] - p->cur[i];
        if (fabsf(diff) < 1e-4f * (in->max - in->min)) {
            p->cur[i] = p->target[i], p->moving[i] = 0;
        } else {
            p->cur[i] += diff * p->coef;
            still = 1;
        }
        pe_set_param(p->eng, i, p->cur[i]);
    }
    p->any_moving = still;
}

/* ---- playing --------------------------------------------------------------- */

static float within(float v, float lo, float hi) { return v < lo ? lo : v > hi ? hi : v; } /* NaN stays NaN */
#define BEND_MOST 96.f /* semitones, either way: the sampler's limit too */

static void queue_event(prismo *p, int type, int note, float value) {
    if (!p || !isfinite(value)) return;
    pe_event ev = {type, note, value, 0};
    if (p->queued < PRISMO_QUEUE) p->queue[p->queued++] = ev;
}

void prismo_note_on(prismo *p, int note, float velocity) {
    if (note < 0 || note > 127) return;
    queue_event(p, velocity > 0.f ? EV_NOTE_ON : EV_NOTE_OFF, note, velocity > 1.f ? 1.f : velocity);
}
void prismo_note_off(prismo *p, int note) {
    if (note >= 0 && note <= 127) queue_event(p, EV_NOTE_OFF, note, 0.f);
}
void prismo_all_notes_off(prismo *p) { queue_event(p, EV_ALL_OFF, 0, 0.f); }
void prismo_pitch_bend(prismo *p, float semitones) { queue_event(p, EV_BEND, 0, within(semitones, -BEND_MOST, BEND_MOST)); }
void prismo_note_bend(prismo *p, int note, float semitones) { queue_event(p, EV_NOTE_BEND, note, within(semitones, -BEND_MOST, BEND_MOST)); }
void prismo_pressure(prismo *p, int note, float amount) { queue_event(p, EV_PRESSURE, note, within(amount, 0.f, 1.f)); }
void prismo_slide(prismo *p, int note, float amount) { queue_event(p, EV_SLIDE, note, within(amount, 0.f, 1.f)); }
void prismo_tune(prismo *p, int note, float semitones) { queue_event(p, EV_TUNE, note, within(semitones, -BEND_MOST, BEND_MOST)); }
void prismo_note_mod(prismo *p, int note, int index, float amount) {
    if (!p || note > 127 || pe_note_dest(index) < 0 || !isfinite(amount)) return;
    /* into the matrix's units, from the value as set (not where a glide has got to): a share of
     * the range, or for a LOG parameter a share of its octaves */
    const prismo_param *in = &pe_params[index];
    float amt;
    if (in->flags & PRISMO_PARAM_LOG) {
        float base = prismo_get(p, index), to = base + amount;
        to = to < in->min ? in->min : to > in->max ? in->max : to;
        amt = logf(to / base) / logf(in->max / in->min);
    } else {
        amt = amount / (in->max - in->min);
    }
    if (p->queued < PRISMO_QUEUE) p->queue[p->queued++] = (pe_event){EV_NOTE_MOD, note < 0 ? -1 : note, amt, index};
}
int prismo_note_sounding(const prismo *p, int note) {
    if (!p) return 0;
    int n = 0;
    for (int i = 0; i < POLY_VOICES; i++)
        if (!poly_voice_idle(&p->eng->poly.v[i]) && (note < 0 || p->eng->poly.v[i].note == note)) n++;
    return n;
}
int prismo_param_per_note(int index) { return pe_note_dest(index) >= 0; }
void prismo_set_polyphony(prismo *p, int voices) { queue_event(p, EV_POLYPHONY, 0, (float)(voices < 0 ? 0 : voices)); }
void prismo_set_tempo(prismo *p, float bpm) {
    if (p && bpm > 0.f) p->eng->bpm = within(bpm, 1.f, 9999.f);
}

void prismo_render_add(prismo *p, float *out, int frames) {
    if (!p || !out) return;
    for (int i = 0; i < p->queued; i++) pe_apply_event(p->eng, &p->queue[i]);
    p->queued = 0;
    int step = p->max_block < PRISMO_CHUNK ? p->max_block : PRISMO_CHUNK;
    for (int off = 0; off < frames; off += step) {
        int n = frames - off < step ? frames - off : step;
        glide(p);
        pe_process(p->eng, out + 2 * off, n);
    }
}

void prismo_render(prismo *p, float *out, int frames) {
    if (!out || frames <= 0) return;
    memset(out, 0, sizeof(float) * 2 * (size_t)frames);
    prismo_render_add(p, out, frames);
}

/* ---- sound data ------------------------------------------------------------ */

static int table_ok(int osc, const float *frames, int frame_len, int frame_count) {
    return osc >= 0 && osc < PRISMO_OSCS && frames && frame_count >= 1 && frame_len >= 64 && frame_len <= 4096 &&
           !(frame_len & (frame_len - 1));
}

int prismo_load_wavetable(prismo *p, int osc, const float *frames, int frame_len, int frame_count) {
    if (!p || !table_ok(osc, frames, frame_len, frame_count)) return -1;
    return pe_load_table(p->eng, osc, frames, frame_len, frame_count) < 0 ? -1 : 0;
}

int prismo_load_morph(prismo *p, int osc, const float *frames, int frame_len, int frame_count) {
    if (!p || (frames && !table_ok(osc, frames, frame_len, frame_count))) return -1;
    return pe_load_morph(p->eng, osc, frames, frame_len, frame_count) < 0 ? -1 : 0;
}

int prismo_load_wavetable_later(prismo *p, int osc, const float *frames, int frame_len, int frame_count) {
    if (!p || !table_ok(osc, frames, frame_len, frame_count)) return -1;
    return pe_load_table_later(p->eng, osc, frames, frame_len, frame_count) < 0 ? -1 : 0;
}

int prismo_load_morph_later(prismo *p, int osc, const float *frames, int frame_len, int frame_count) {
    if (!p || !table_ok(osc, frames, frame_len, frame_count)) return -1;
    return pe_load_table_later(p->eng, NOSC + osc, frames, frame_len, frame_count) < 0 ? -1 : 0;
}

int prismo_builtin_wavetable(prismo *p, int osc) { return p && pe_builtin_back(p->eng, osc) == 0 ? 0 : -1; }

int prismo_commit_wavetables(prismo *p) { return p && pe_commit_tables(p->eng) == 0 ? 0 : -1; }

int prismo_wavetables_pending(const prismo *p) { return p ? pe_tables_pending(p->eng) : 0; }

static int zones_ok(int osc, const prismo_zone *zones, int zone_count) {
    return osc >= 0 && osc < PRISMO_OSCS && zone_count >= 0 && zone_count <= PRISMO_MAX_ZONES && (!zone_count || zones);
}

int prismo_load_sample(prismo *p, int osc, const prismo_zone *zones, int zone_count, const float *audio, int frames) {
    if (!p || !zones_ok(osc, zones, zone_count) || (zone_count && !audio) || frames < 0) return -1;
    return pe_load_sample(p->eng, osc, zones, zone_count, audio, frames, -1) < 0 ? -1 : 0;
}

int prismo_load_sample_side(prismo *p, int osc, const float *side, int frames) {
    if (!p || osc < 0 || osc >= PRISMO_OSCS || (frames > 0 && !side)) return -1;
    return pe_load_side(p->eng, osc, side, frames > 0 ? frames : 0, -1) < 0 ? -1 : 0;
}

int prismo_load_sample_simple(prismo *p, int osc, const float *audio, int frames, int channels, float sample_rate,
                             float root) {
    if (!audio || frames < 2 || (channels != 1 && channels != 2)) return -1;
    prismo_zone z = {root, 0.f, 127.f, 0.f, 1.f, 0, frames, sample_rate};
    if (channels == 1) return prismo_load_sample(p, osc, &z, 1, audio, frames);
    float *mid = (float *)malloc(sizeof(float) * 2 * (size_t)frames);
    if (!mid) return -1;
    float *side = mid + frames;
    for (int i = 0; i < frames; i++) {
        float l = audio[2 * i], r = audio[2 * i + 1];
        mid[i] = 0.5f * (l + r), side[i] = 0.5f * (l - r);
    }
    int res = prismo_load_sample(p, osc, &z, 1, mid, frames);
    if (res == 0) res = prismo_load_sample_side(p, osc, side, frames);
    free(mid);
    return res;
}

int prismo_load_noise(prismo *p, const float *audio, int frames, float sample_rate) {
    if (!p || frames < 0 || (frames > 0 && !audio)) return -1;
    return pe_load_noise(p->eng, audio, frames, sample_rate, -1) < 0 ? -1 : 0;
}

int prismo_load_noise_side(prismo *p, const float *side, int frames) {
    if (!p || frames < 0 || (frames > 0 && !side)) return -1;
    return pe_load_noise_side(p->eng, side, frames, -1) < 0 ? -1 : 0;
}

int prismo_draw_lfo(prismo *p, int lfo, const float *points, int count) {
    if (!p || lfo < 0 || lfo >= PRISMO_LFOS || !points || count < 1) return -1;
    return pe_draw_lfo(p->eng, lfo, points, count) < 0 ? -1 : 0;
}

int prismo_load_impulse(prismo *p, int slot, const float *audio, int frames, int channels, float sample_rate) {
    if (!p || slot < 0 || slot >= PRISMO_FX_SLOTS) return -1;
    if (!audio || frames <= 0) return pe_load_impulse(p->eng, slot, NULL, 0, 0, 0.f) < 0 ? -1 : 0;
    if (channels != 1 && channels != 2) return -1;
    return pe_load_impulse(p->eng, slot, audio, frames, channels, sample_rate) < 0 ? -1 : 0;
}

int prismo_set_limits(prismo *p, int max_unison, float max_impulse_seconds, int worker_threads) {
    if (!p) return -1;
    pe_set_limits(p->eng, max_unison, max_impulse_seconds, worker_threads);
    return 0;
}

/* ---- streaming ------------------------------------------------------------- */

int prismo_set_streams(prismo *p, const prismo_streams *streams) {
    return p && pe_set_streams(p->eng, streams) == 0 ? 0 : -1;
}

int prismo_load_sample_stream(prismo *p, int osc, const prismo_zone *zones, int zone_count, int stream) {
    if (!p || !zones_ok(osc, zones, zone_count) || stream < 0) return -1;
    return pe_load_sample(p->eng, osc, zones, zone_count, NULL, 0, stream) < 0 ? -1 : 0;
}

int prismo_load_sample_side_stream(prismo *p, int osc, int stream) {
    if (!p || osc < 0 || osc >= PRISMO_OSCS || stream < 0) return -1;
    return pe_load_side(p->eng, osc, NULL, 0, stream) < 0 ? -1 : 0;
}

int prismo_load_noise_stream(prismo *p, int stream, float sample_rate) {
    if (!p || stream < 0) return -1;
    return pe_load_noise(p->eng, NULL, 0, sample_rate, stream) < 0 ? -1 : 0;
}

int prismo_load_noise_side_stream(prismo *p, int stream) {
    if (!p || stream < 0) return -1;
    return pe_load_noise_side(p->eng, NULL, 0, stream) < 0 ? -1 : 0;
}

/* ---- looking in ------------------------------------------------------------ */

float prismo_readout(const prismo *p, int what) { return p ? pe_readout(p->eng, what) : 0.f; }
