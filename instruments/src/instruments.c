/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* instruments.c -- the list of instruments, and the public API over any of them. */
#include "instrument.h"

#include <math.h>

#define INSTRUMENTS(X)                                                                           \
    X(harp) X(string) X(bowed) X(gurdy)                              /* strings */               \
    X(brass) X(carnyx) X(shawm) X(pipes) X(tube)                     /* wind */                  \
    X(positive) X(organ)                                             /* organs */                \
    X(struck) X(field) X(forge)                                      /* struck things */         \
    X(moo) X(goose) X(frogs)                                         /* animals */               \
    X(drone) X(vocoder) X(fm) X(chip) X(digital)                     /* electronics */
#define DECLARE(T) extern const pi_desc pi_##T;
#define LIST(T) &pi_##T,
INSTRUMENTS(DECLARE)
static const pi_desc *const all[] = {INSTRUMENTS(LIST)};
#define COUNT (int)(sizeof(all) / sizeof(all[0]))

struct prismo_instrument {
    pi_ctx ctx;
    const pi_desc *d;
    int index;
    void *self;
    float value[]; /* what each control was last set to */
};

static const pi_desc *at(int index) { return index >= 0 && index < COUNT ? all[index] : NULL; }

const char *prismo_instruments_version(void) { return PRISMO_INSTRUMENTS_VERSION; }
int prismo_instruments_count(void) { return COUNT; }
const char *prismo_instruments_id(int index) { return at(index) ? all[index]->id : NULL; }
const char *prismo_instruments_name(int index) { return at(index) ? all[index]->name : NULL; }
int prismo_instruments_param_count(int index) { return at(index) ? all[index]->num_params : 0; }
const prismo_instrument_param *prismo_instruments_params(int index) { return at(index) ? all[index]->params : NULL; }
int prismo_instruments_samples(int index) { return at(index) ? all[index]->samples : 0; }
int prismo_instruments_find(const char *id) {
    for (int i = 0; id && i < COUNT; i++)
        if (!strcmp(all[i]->id, id)) return i;
    return -1;
}

prismo_instrument *prismo_instrument_new(const char *id, float sample_rate, int max_block) {
    const int index = prismo_instruments_find(id);
    if (index < 0 || !(sample_rate >= 8000.f && sample_rate <= 4e6f) || max_block < 1) return NULL;
    const pi_desc *d = all[index];
    prismo_instrument *p = calloc(1, sizeof(*p) + sizeof(float) * (size_t)d->num_params);
    if (!p) return NULL;
    p->ctx = (pi_ctx){sample_rate, max_block, 120.f, NULL};
    p->d = d;
    p->index = index;
    for (int i = 0; i < d->num_params; i++) p->value[i] = d->params[i].def;
    p->self = d->create(&p->ctx);
    if (!p->self) {
        free(p);
        return NULL;
    }
    return p;
}
void prismo_instrument_free(prismo_instrument *p) {
    if (!p) return;
    p->d->destroy(p->self);
    free(p);
}
void prismo_instrument_reset(prismo_instrument *p) { p->d->reset(p->self); }
int prismo_instrument_index(const prismo_instrument *p) { return p->index; }

void prismo_instrument_set(prismo_instrument *p, int param, float value) {
    if (param < 0 || param >= p->d->num_params || isnan(value)) return;
    const pi_param_info *q = &p->d->params[param];
    value = value < q->min ? q->min : (value > q->max ? q->max : value);
    p->value[param] = value;
    p->d->set_param(p->self, param, value);
}
int prismo_instrument_set_by_id(prismo_instrument *p, const char *id, float value) {
    for (int i = 0; i < p->d->num_params; i++)
        if (!strcmp(p->d->params[i].id, id)) {
            prismo_instrument_set(p, i, value);
            return 0;
        }
    return -1;
}
float prismo_instrument_get(const prismo_instrument *p, int param) {
    return param >= 0 && param < p->d->num_params ? p->value[param] : 0.f;
}
static float within(float v, float lo, float hi) { return v < lo ? lo : v > hi ? hi : v; } /* NaN stays NaN */
#define BEND_MOST 96.f /* semitones, either way */

void prismo_instrument_set_tempo(prismo_instrument *p, float bpm) {
    if (bpm > 0.f) p->ctx.bpm = within(bpm, 1.f, 9999.f);
}

static void send(prismo_instrument *p, int type, int note, float value) {
    if (isfinite(value)) p->d->event(p->self, &(pi_event){type, note, value});
}
static int is_note(int note) { return note >= 0 && note < 128; }
void prismo_instrument_note_on(prismo_instrument *p, int note, float velocity) {
    if (is_note(note)) send(p, PI_EV_NOTE_ON, note, within(velocity, 0.f, 1.f));
}
void prismo_instrument_note_off(prismo_instrument *p, int note) {
    if (is_note(note)) send(p, PI_EV_NOTE_OFF, note, 0.f);
}
void prismo_instrument_all_off(prismo_instrument *p) { send(p, PI_EV_ALL_OFF, -1, 0.f); }
void prismo_instrument_bend(prismo_instrument *p, float semitones) { send(p, PI_EV_BEND, -1, within(semitones, -BEND_MOST, BEND_MOST)); }
void prismo_instrument_note_bend(prismo_instrument *p, int note, float semitones) { send(p, PI_EV_NOTE_BEND, note, within(semitones, -BEND_MOST, BEND_MOST)); }
void prismo_instrument_pressure(prismo_instrument *p, int note, float amount) { send(p, PI_EV_PRESSURE, note, within(amount, 0.f, 1.f)); }
void prismo_instrument_slide(prismo_instrument *p, int note, float amount) { send(p, PI_EV_SLIDE, note, within(amount, 0.f, 1.f)); }
void prismo_instrument_tune(prismo_instrument *p, int note, float semitones) { send(p, PI_EV_TUNE, note, within(semitones, -BEND_MOST, BEND_MOST)); }
void prismo_instrument_polyphony(prismo_instrument *p, int voices) { send(p, PI_EV_POLYPHONY, -1, (float)voices); }

void prismo_instrument_render_add(prismo_instrument *p, float *io, int frames) {
    for (int n; frames > 0; io += 2 * n, frames -= n) {
        n = frames < p->ctx.max_block ? frames : p->ctx.max_block;
        p->d->process(p->self, io, n);
    }
}
void prismo_instrument_render(prismo_instrument *p, float *out, int frames) {
    if (frames <= 0) return;
    memset(out, 0, sizeof(float) * 2 * (size_t)frames);
    prismo_instrument_render_add(p, out, frames);
}
float prismo_instrument_readout(prismo_instrument *p, int what) { return p->d->readout ? p->d->readout(p->self, what) : 0.f; }

int prismo_instrument_load_sample(prismo_instrument *p, int which, const float *mono, int frames, float sample_rate, int root) {
    if (which < 0 || which >= p->d->samples || !mono) return -1;
    return p->d->load(p->self, which, mono, -1, frames, sample_rate, root);
}
void prismo_instrument_set_streams(prismo_instrument *p, const prismo_instrument_streams *s) { p->ctx.streams = s; }
int prismo_instrument_load_stream(prismo_instrument *p, int which, int stream, float sample_rate, int root) {
    const prismo_instrument_streams *s = p->ctx.streams;
    if (which < 0 || which >= p->d->samples || !s || stream < 0) return -1;
    return p->d->load(p->self, which, NULL, stream, s->frames(s->self, stream), sample_rate, root);
}
