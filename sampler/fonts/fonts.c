/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fonts.c -- the public calls, and what a file's places have in common: the sampler has one set of controls for
 * all of them, so they're put where one place has them and the rest are so much more or less. */
#include "internal.h"

#include <stdlib.h>

/* ---- a file ---------------------------------------------------------------------------------- */

static int is_sfz(const char *path) {
    const size_t n = strlen(path);
    if (n < 4 || path[n - 4] != '.') return 0;
    for (int i = 0; i < 3; i++)
        if ((path[n - 3 + (size_t)i] | 32) != "sfz"[i]) return 0;
    return 1;
}

void add_choice(prismo_font *f, const char *id, const char *name) {
    f->choices = grown(&f->j, f->choices, f->count, &f->room, sizeof *f->choices);
    f->choices[f->count++] = (choice){id, name};
}

void add_file(prismo_font *f, char *path) {
    f->files = grown(&f->j, f->files, f->file_count, &f->file_room, sizeof *f->files);
    f->files[f->file_count++] = path;
}

/* They're told apart by name, so no two have the same. */
static void tell_apart(prismo_font *f) {
    table names = {0};
    for (int i = 0; i < f->count; i++) ++*table_put(&f->j, &names, f->choices[i].name, strlen(f->choices[i].name), 0);
    for (int i = 0; i < f->count; i++) {
        choice *c = &f->choices[i];
        if (*table_find(&names, c->name, strlen(c->name)) > 1)
            c->name = joined(&f->j, joined(&f->j, joined(&f->j, c->name, " ("), c->id), ")");
    }
}

static void open_it(void *with) {
    prismo_font *f = with;
    if (is_sfz(f->path))
        sfz_open(f);
    else {
        if (!(f->j.file = disk_open(f->path))) give_up(&f->j, "it isn't there, or can't be opened");
        sf2_open(f);
        fclose(f->j.file);
        f->j.file = NULL;
    }
    if (!f->count) give_up(&f->j, "there are no sounds in it");
    tell_apart(f);
}

static void say(char *why, int size, const char *what) {
    if (why && size > 0) snprintf(why, (size_t)size, "%s", what);
}

prismo_font *prismo_font_open(const char *path, char *why, int size) {
    prismo_font *f = path ? calloc(1, sizeof *f) : NULL;
    const size_t n = path ? strlen(path) + 1 : 0;
    if (!f || !(f->path = malloc(n))) {
        free(f);
        say(why, size, "there isn't the memory for it");
        return NULL;
    }
    memcpy(f->path, path, n);
    if (attempt(&f->j, open_it, f)) {
        say(why, size, f->j.why);
        prismo_font_close(f);
        return NULL;
    }
    return f;
}

void prismo_font_close(prismo_font *f) {
    if (!f) return;
    job_free(&f->j);
    free(f->path);
    free(f);
}

int prismo_font_count(const prismo_font *f) { return f ? f->count : 0; }
const char *prismo_font_id(const prismo_font *f, int i) { return f && i >= 0 && i < f->count ? f->choices[i].id : NULL; }
const char *prismo_font_name(const prismo_font *f, int i) { return f && i >= 0 && i < f->count ? f->choices[i].name : NULL; }

static void list_files(void *with) {
    prismo_font *f = with;
    if (f->sfz)
        sfz_files(f);
    else
        add_file(f, f->path);
}
int prismo_font_file_count(prismo_font *f) {
    if (f && !f->file_count && attempt(&f->j, list_files, f)) return 0;
    return f ? f->file_count : 0;
}
const char *prismo_font_file(const prismo_font *f, int i) { return f && i >= 0 && i < f->file_count ? f->files[i] : NULL; }

/* ---- a sound being read ----------------------------------------------------------------------- */

place *add_place(prismo_font_sound *x) {
    x->places = grown(&x->j, x->places, x->place_count, &x->place_room, sizeof *x->places);
    return &x->places[x->place_count++];
}
source *add_source(prismo_font_sound *x) {
    x->sources = grown(&x->j, x->sources, x->source_count, &x->source_room, sizeof *x->sources);
    return &x->sources[x->source_count++];
}
void add_knob(prismo_font_sound *x, int cc, float at) {
    x->knobs = grown(&x->j, x->knobs, x->knob_count, &x->knob_room, sizeof *x->knobs);
    x->knobs[x->knob_count++] = (knob){cc, at};
}

void plain_zone(prismo_sampler_zone *z) { prismo_sampler_zone_init(z, 0); }

void strengths(int lo, int hi, float *soft, float *hard) {
    *soft = lo <= 1 ? 0.f : ((float)lo - 0.5f) / 127.f;
    *hard = hi >= 127 ? 1.f : ((float)hi + 0.4999f) / 127.f;
}

float resonance(float db) {
    /* Its filter has 1/Q = 2 - 1.96 r, and at none there's no lift: Q is the square root of a half. */
    const float q = powf(10.f, (clampf(db, 0.f, 40.f) - 3.01f) / 20.f);
    return clampf((2.f - 1.f / q) / 1.96f, 0.f, 0.99f);
}

void env_init(env *e) {
    *e = (env){.attack = 0.001f, .decay = 1.f, .sustain = 1.f, .release = 0.02f, .vel_amp = 1.f, .cutoff = OPEN,
               .resonance = 0.299f, /* neither lifts nor rounds the corner */
               .sweep_attack = 0.001f, .sweep_decay = 1.f, .sweep_release = 0.02f};
}

prismo_sampler_route *add_route(routes *r, int from, int to, float amount) {
    prismo_sampler_route *x = &r->all[r->count < PRISMO_SAMPLER_MAX_ROUTES ? r->count++ : PRISMO_SAMPLER_MAX_ROUTES - 1];
    *x = (prismo_sampler_route){from, to, PRISMO_SAMPLER_CURVE_LINEAR, 0.f, 1.f, 0, PRISMO_SAMPLER_FROM_NOTHING, amount};
    return x;
}

void keep_routes(job *j, place *p, const routes *r) {
    prismo_sampler_route *to = take(j, sizeof *to * (size_t)(r->count + 1));
    memcpy(to, r->all, sizeof *to * (size_t)r->count);
    p->p.routes = to, p->p.route_count = r->count;
}

int route_filters(const prismo_sampler_route *r) {
    return r->to == PRISMO_SAMPLER_TO_CUTOFF || r->to == PRISMO_SAMPLER_TO_FENV ||
           (r->to >= PRISMO_SAMPLER_TO_LFO_CUTOFF && r->to < PRISMO_SAMPLER_TO_LFO_CUTOFF + PRISMO_SAMPLER_LFOS);
}

/* ---- where controllers begin ------------------------------------------------------------------- */

static const knob *known(const prismo_font_sound *x, int cc) {
    for (int i = x->knob_count - 1; i >= 0; i--)
        if (x->knobs[i].cc == cc) return &x->knobs[i];
    return NULL;
}

float prismo_font_begins(const prismo_font_sound *x, int cc) {
    const knob *k = x ? known(x, cc) : NULL;
    return k ? k->at : cc == 7 || cc == 11 ? 1.f : cc == 8 || cc == 10 ? 0.5f : 0.f;
}

/* Controllers that nothing's heard without go all the way up: many a keyboard hasn't got a breath controller,
 * say. (One that only brings in a louder layer is let be.) Those the file puts somewhere are left there. */
static void open_up(prismo_font_sound *x) {
    for (int i = 0; i < x->place_count; i++)
        for (int k = 0; k < x->places[i].p.route_count; k++) {
            const prismo_sampler_route *r = &x->places[i].p.routes[k];
            const int up = r->lo < r->hi;
            const int silent = r->to == PRISMO_SAMPLER_TO_GAIN    ? r->lo <= 0.f && r->hi >= 1.f
                               : r->to == PRISMO_SAMPLER_TO_LEVEL ? (r->lo > r->hi && r->amount <= -40.f) || (up && r->amount >= 60.f)
                                                                  : 0;
            if (silent && r->from < PRISMO_SAMPLER_FROM_PRESSURE && r->from != 7 && r->from != 11 && !known(x, r->from))
                add_knob(x, r->from, 1.f);
        }
}

/* Whether a key plays it with every controller where it begins. */
static int rests(const prismo_font_sound *x, const prismo_font_place *p) {
    if (p->zone.trigger != PRISMO_SAMPLER_TRIGGER_ATTACK) return 0;
    for (int k = 0; k < p->route_count; k++) {
        const prismo_sampler_route *r = &p->routes[k];
        if (r->to != PRISMO_SAMPLER_TO_PLAYS || r->from >= PRISMO_SAMPLER_FROM_PRESSURE) continue;
        const float at = prismo_font_begins(x, r->from);
        if (at < r->lo || at > r->hi) return 0;
    }
    return 1;
}

/* ---- the controls ------------------------------------------------------------------------------- */

/* Where this filter lets everything through. */
static float wide_open(const env *e) { return e->filter == HIGH_PASS ? 20.f : OPEN; }

/* The controls' own place: as the zone nearest the middle of the keyboard has them. */
static env middle(const prismo_font_sound *x) {
    const place *nearest = NULL;
    float least = 0.f;
    for (int i = 0; i < x->place_count; i++) {
        const prismo_sampler_zone *z = &x->places[i].p.zone;
        if (!x->places[i].p.rests) continue;
        const float far = (z->key_lo <= 60.f && 60.f <= z->key_hi ? 0.f : 1000.f) + fabsf(z->key_lo + z->key_hi - 120.f) + (1.f - z->vel_hi);
        if (!nearest || far < least) nearest = &x->places[i], least = far;
    }
    env e;
    env_init(&e);
    if (nearest || x->place_count) e = (nearest ? nearest : x->places)->e;
    /* One filter does for all of them, so it's one that any of them has. */
    for (int i = 0; i < x->place_count && e.filter == NO_FILTER; i++)
        if (x->places[i].e.filter > 0.f) e.filter = x->places[i].e.filter, e.cutoff = wide_open(&x->places[i].e);
    if (e.filter == NO_FILTER) e.filter = LOW_PASS; /* open, it does nothing but wait to be turned */
    e.attack = clampf(e.attack, 0.f, 20.f);
    e.hold = clampf(e.hold, 0.f, 10.f);
    e.sweep_attack = clampf(e.sweep_attack, 0.f, 20.f);
    e.decay = clampf(e.decay, 0.001f, 30.f), e.release = clampf(e.release, 0.001f, 30.f);
    e.sweep_decay = clampf(e.sweep_decay, 0.001f, 30.f), e.sweep_release = clampf(e.sweep_release, 0.001f, 30.f);
    e.cutoff = clampf(e.cutoff, 20.f, OPEN);
    e.vel_cutoff = clampf(e.vel_cutoff, 0.f, 8.f);
    e.key_track = clampf(e.key_track, 0.f, 1.f);
    e.sweep = clampf(e.sweep, -8.f, 8.f);
    return e;
}

static void value(prismo_font_sound *x, const char *id, float v) {
    x->values[x->value_count].id = id;
    x->values[x->value_count++].value = (float)(round((double)v * 1e5) / 1e5);
}

static void set_values(prismo_font_sound *x, const env *e) {
    value(x, "amp_attack", e->attack);
    value(x, "amp_hold", e->hold);
    value(x, "amp_decay", e->decay);
    value(x, "amp_sustain", e->sustain);
    value(x, "amp_release", e->release);
    value(x, "vel_amp", e->vel_amp);
    value(x, "filter", e->filter);
    value(x, "cutoff", e->cutoff);
    value(x, "resonance", e->resonance);
    value(x, "polyphony", 96.f);
    int sweeps = 0;
    for (int i = 0; i < x->place_count; i++) sweeps |= x->places[i].e.sweep != 0.f;
    if (sweeps) {
        value(x, "fenv_amount", e->sweep);
        value(x, "fenv_attack", e->sweep_attack);
        value(x, "fenv_decay", e->sweep_decay);
        value(x, "fenv_sustain", e->sweep_sustain);
        value(x, "fenv_release", e->sweep_release);
    }
    if (e->vel_cutoff != 0.f) value(x, "vel_cutoff", e->vel_cutoff);
    if (e->key_track != 0.f) value(x, "key_track", e->key_track);
    if (x->by_chance) value(x, "round_robin", 1.f);
}

/* One place's envelopes as so much more or less than the controls'. */
static prismo_sampler_shape shape(const env *p, const env *e) {
    /* (Another kind of filter than the one there is can't be had: it's left open.) */
    const float cutoff = p->filter == e->filter ? p->cutoff : wide_open(e);
    const float sweep = p->filter == e->filter ? p->sweep : 0.f;
    return (prismo_sampler_shape){
        .delay = p->delay,
        .amp_attack = p->attack - e->attack,
        .amp_hold = p->hold - e->hold,
        .amp_decay = p->decay / e->decay,
        .amp_release = p->release / e->release,
        .amp_sustain = p->sustain - e->sustain,
        .vel_amp = p->vel_amp - e->vel_amp,
        .cutoff = log2f(fmaxf(cutoff, 1.f) / e->cutoff),
        .resonance = p->resonance - e->resonance,
        .fenv_amount = sweep - e->sweep,
        .fenv_attack = p->sweep_attack - e->sweep_attack,
        .fenv_decay = p->sweep_decay / e->sweep_decay,
        .fenv_release = p->sweep_release / e->sweep_release,
        .fenv_sustain = p->sweep_sustain - e->sweep_sustain,
    };
}

struct reading {
    prismo_font *f;
    prismo_font_sound *x;
    const char *id;
};
static void read_it(void *with) {
    const struct reading *r = with;
    prismo_font_sound *x = r->x;
    x->path = joined(&x->j, r->f->path, "");
    if (r->f->sfz)
        sfz_read(r->f, x, r->id);
    else
        sf2_read(r->f, x, r->id);
    /* What the sampler has room for. */
    int n = 0;
    for (int i = 0; i < x->place_count; i++) {
        if (n < PRISMO_SAMPLER_MAX_ZONES && x->places[i].p.source < PRISMO_SAMPLER_MAX_SAMPLES)
            x->places[n++] = x->places[i];
        else
            x->missing++;
    }
    x->place_count = n;
    x->source_count = mini(x->source_count, PRISMO_SAMPLER_MAX_SAMPLES);
    open_up(x);
    for (int i = 0; i < n; i++) x->places[i].p.rests = rests(x, &x->places[i].p);
    const env e = middle(x);
    set_values(x, &e);
    for (int i = 0; i < n; i++) x->places[i].p.shape = shape(&x->places[i].e, &e);
}

prismo_font_sound *prismo_font_read(prismo_font *f, const char *id, char *why, int size) {
    if (!f || !id) return NULL;
    prismo_font_sound *x = calloc(1, sizeof *x);
    if (!x) {
        say(why, size, "there isn't the memory for it");
        return NULL;
    }
    struct reading r = {f, x, id};
    if (attempt(&x->j, read_it, &r)) {
        say(why, size, x->j.why);
        prismo_font_sound_free(x);
        return NULL;
    }
    return x;
}

void prismo_font_sound_free(prismo_font_sound *x) {
    if (!x) return;
    job_free(&x->j);
    free(x);
}

/* ---- what was read ------------------------------------------------------------------------------- */

int prismo_font_source_count(const prismo_font_sound *x) { return x ? x->source_count : 0; }
const prismo_font_source *prismo_font_source_at(const prismo_font_sound *x, int i) {
    return x && i >= 0 && i < x->source_count ? &x->sources[i].s : NULL;
}
int prismo_font_place_count(const prismo_font_sound *x) { return x ? x->place_count : 0; }
const prismo_font_place *prismo_font_place_at(const prismo_font_sound *x, int i) {
    return x && i >= 0 && i < x->place_count ? &x->places[i].p : NULL;
}
int prismo_font_missing(const prismo_font_sound *x) { return x ? x->missing : 0; }
int prismo_font_value_count(const prismo_font_sound *x) { return x ? x->value_count : 0; }
const char *prismo_font_value_id(const prismo_font_sound *x, int i) { return x && i >= 0 && i < x->value_count ? x->values[i].id : NULL; }
float prismo_font_value(const prismo_font_sound *x, int i) { return x && i >= 0 && i < x->value_count ? x->values[i].value : 0.f; }

int prismo_font_listens(const prismo_font_sound *x, int cc) {
    for (int i = 0; x && i < x->place_count; i++)
        for (int k = 0; k < x->places[i].p.route_count; k++)
            if (x->places[i].p.routes[k].from == cc || x->places[i].p.routes[k].by == cc) return 1;
    return 0;
}

/* One side of a recording, a piece at a time. */
static int one_side(FILE *f, const source *s, int side, float *out) {
    unsigned char b[2 * 2048], low[2048];
    const int channels = s->s.channels;
    for (int at = 0; at < s->s.frames;) {
        const int n = mini(2048, s->s.frames - at);
        if (disk_seek(f, s->at[side] + 2LL * at) || fread(b, 2, (size_t)n, f) != (size_t)n) return -1;
        const int fine = s->low[side] >= 0;
        if (fine && (disk_seek(f, s->low[side] + at) || fread(low, 1, (size_t)n, f) != (size_t)n)) return -1;
        for (int i = 0; i < n; i++) {
            const int x = (b[2 * i] | b[2 * i + 1] << 8) - (b[2 * i + 1] & 0x80 ? 65536 : 0);
            out[(size_t)(at + i) * (size_t)channels + (size_t)side] =
                fine ? (float)(x * 256 + low[i]) / 8388608.f : (float)x / 32768.f;
        }
        at += n;
    }
    return 0;
}

int prismo_font_audio(const prismo_font_sound *x, int i, float *out) {
    const prismo_font_source *s = prismo_font_source_at(x, i);
    if (!s || s->path || s->packed || s->frames < 1 || !out) return -1;
    FILE *f = disk_open(x->path);
    int bad = !f;
    for (int side = 0; side < s->channels && !bad; side++) bad = one_side(f, &x->sources[i], side, out);
    if (f) fclose(f);
    return bad ? -1 : 0;
}

int prismo_font_packed(const prismo_font_sound *x, int i, void *out) {
    const prismo_font_source *s = prismo_font_source_at(x, i);
    if (!s || s->path || s->packed < 1 || !out) return -1;
    FILE *f = disk_open(x->path);
    const int good = f && !disk_seek(f, x->sources[i].at[0]) && fread(out, 1, (size_t)s->packed, f) == (size_t)s->packed;
    if (f) fclose(f);
    return good ? 0 : -1;
}
