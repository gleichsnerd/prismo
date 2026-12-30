/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* give.c -- a sound handed to a sampler; or to another language, which hands it to a sampler itself. */
#include "internal.h"

int prismo_font_give(const prismo_font_sound *x, prismo_sampler *s, const int *samples, const float *rates) {
    if (!x || !s || !samples || !rates) return 0;
    int in = 0;
    for (int i = 0; i < x->place_count; i++) {
        const prismo_font_place *p = &x->places[i].p;
        prismo_sampler_zone z = p->zone;
        z.sample = samples[p->source];
        z.loop_fade = (int)(p->loop_fade * rates[p->source]);
        const int at = z.sample < 0 ? -1 : prismo_sampler_add_zone(s, &z);
        if (at < 0) continue;
        in++;
        prismo_sampler_shape_zone(s, at, &p->shape);
        prismo_sampler_move_zone(s, at, &p->motion);
        prismo_sampler_route_zone(s, at, p->routes, p->route_count);
    }
    for (int i = 0; i < x->knob_count; i++) prismo_sampler_control(s, x->knobs[i].cc, x->knobs[i].at);
    return in;
}

/* ---- as text ------------------------------------------------------------------------------------- */

typedef struct text {
    job *j;
    char *s;
    size_t len, room;
} text;

static void add(text *t, const char *s, size_t n) {
    if (t->len + n + 1 > t->room) {
        t->room = 2 * (t->len + n + 512);
        char *to = take(t->j, t->room);
        if (t->len) memcpy(to, t->s, t->len);
        t->s = to;
    }
    memcpy(t->s + t->len, s, n);
    t->s[t->len += n] = 0;
}
static void put(text *t, const char *s) { add(t, s, strlen(s)); }

static void put_text(text *t, const char *s) {
    put(t, "\"");
    for (; *s; s++) {
        char hex[8];
        if ((unsigned char)*s < 32)
            snprintf(hex, sizeof hex, "\\u%04x", *s), put(t, hex);
        else {
            if (*s == '"' || *s == '\\') put(t, "\\");
            add(t, s, 1);
        }
    }
    put(t, "\"");
}

static void put_number(text *t, const char *name, double v) {
    char b[40];
    snprintf(b, sizeof b, "%.9g", isfinite(v) ? v : 0.0);
    /* (In some countries it's written with a comma, but never here.) */
    for (char *c = b; *c; c++)
        if (*c == ',') *c = '.';
    put(t, "\"");
    put(t, name);
    put(t, "\":");
    put(t, b);
}

static void put_place(text *t, const prismo_font_place *p) {
    const prismo_sampler_zone *z = &p->zone;
    const struct {
        const char *name;
        double v;
    } all[] = {{"source", p->source}, {"rests", p->rests}, {"root", z->root}, {"tune", z->tune}, {"key_track", z->key_track},
               {"key_lo", z->key_lo}, {"key_hi", z->key_hi}, {"vel_lo", z->vel_lo}, {"vel_hi", z->vel_hi}, {"gain_db", z->gain_db},
               {"key_fade_lo", z->key_fade_lo}, {"key_fade_hi", z->key_fade_hi}, {"vel_fade_lo", z->vel_fade_lo}, {"vel_fade_hi", z->vel_fade_hi},
               {"pan", z->pan}, {"start", z->start}, {"end", z->end}, {"loop_mode", z->loop_mode}, {"loop_start", z->loop_start},
               {"loop_end", z->loop_end}, {"loop_fade", p->loop_fade}, {"trigger", z->trigger}, {"one_shot", z->one_shot},
               {"rr_group", z->rr_group}, {"rr_slot", z->rr_slot}, {"choke_group", z->choke_group}};
    for (size_t i = 0; i < sizeof all / sizeof *all; i++) {
        put(t, i ? "," : "{");
        put_number(t, all[i].name, all[i].v);
    }
    put(t, "}");
}

static void write_json(void *with) {
    prismo_font_sound *x = with;
    text t = {.j = &x->j};
    put(&t, "{");
    put_number(&t, "missing", x->missing);
    put(&t, ",\"values\":{");
    for (int i = 0; i < x->value_count; i++) {
        if (i) put(&t, ",");
        put_number(&t, x->values[i].id, x->values[i].value);
    }
    put(&t, "},\"sources\":[");
    for (int i = 0; i < x->source_count; i++) {
        const prismo_font_source *s = &x->sources[i].s;
        put(&t, i ? ",{\"path\":" : "{\"path\":");
        if (s->path)
            put_text(&t, s->path);
        else
            put(&t, "null");
        put(&t, ","), put_number(&t, "packed", s->packed);
        put(&t, ","), put_number(&t, "channels", s->channels);
        put(&t, ","), put_number(&t, "frames", s->frames);
        put(&t, ","), put_number(&t, "rate", s->rate);
        put(&t, "}");
    }
    put(&t, "],\"places\":[");
    for (int i = 0; i < x->place_count; i++) {
        if (i) put(&t, ",");
        put_place(&t, &x->places[i].p);
    }
    put(&t, "]}");
    x->json = t.s;
}

const char *prismo_font_json(prismo_font_sound *x) {
    if (x && !x->json) attempt(&x->j, write_json, x);
    return x ? x->json : NULL;
}

/* ---- as numbers ---------------------------------------------------------------------------------- */

/* The rest of a zone, its shape and its motion are structures of nothing but floats and small ints, so they're
 * gone through in one order both ways: `out` is written, or else `in` is read. */
typedef struct numbers {
    float *out;
    const float *in;
    int at, most;
} numbers;

static void real(numbers *n, float *x) {
    if (n->at < n->most) {
        if (n->out) n->out[n->at] = *x;
        if (n->in) *x = n->in[n->at];
    }
    n->at++;
}
static void whole(numbers *n, int *x) {
    float f = (float)*x;
    real(n, &f);
    if (n->in) *x = f > -1e6f && f < 1e6f ? (int)f : -1;
}

static void all_of(numbers *n, prismo_sampler_zone *z, prismo_sampler_shape *s, prismo_sampler_motion *m) {
    whole(n, &z->trigger), real(n, &z->release_decay_db);
    float *shape[] = {&s->delay, &s->amp_attack, &s->amp_hold, &s->amp_decay, &s->amp_release, &s->amp_sustain, &s->vel_amp, &s->cutoff,
                      &s->resonance, &s->fenv_amount, &s->fenv_attack, &s->fenv_decay, &s->fenv_release, &s->fenv_sustain};
    for (size_t i = 0; i < sizeof shape / sizeof *shape; i++) real(n, shape[i]);
    for (int i = 0; i < PRISMO_SAMPLER_LFOS; i++) {
        prismo_sampler_lfo *l = &m->lfo[i];
        whole(n, &l->wave), real(n, &l->delay), real(n, &l->fade), real(n, &l->rate);
        real(n, &l->pitch), real(n, &l->level), real(n, &l->cutoff);
    }
    real(n, &m->penv_amount), real(n, &m->penv_delay), real(n, &m->penv_attack), real(n, &m->penv_hold);
    real(n, &m->penv_decay), real(n, &m->penv_sustain), real(n, &m->penv_release);
}

static void one_route(numbers *n, prismo_sampler_route *r) {
    whole(n, &r->from), whole(n, &r->to), whole(n, &r->curve), real(n, &r->lo), real(n, &r->hi);
    whole(n, &r->both_ways), whole(n, &r->by), real(n, &r->amount);
}

int prismo_font_numbers(const prismo_font_sound *x, int i, float *out, int most) {
    const prismo_font_place *p = prismo_font_place_at(x, i);
    if (!p) return 0;
    numbers n = {.out = out, .most = out ? most : 0};
    prismo_font_place copy = *p;
    all_of(&n, &copy.zone, &copy.shape, &copy.motion);
    int routes = p->route_count, knobs = x->knob_count;
    whole(&n, &routes);
    for (int k = 0; k < routes; k++) {
        prismo_sampler_route r = p->routes[k];
        one_route(&n, &r);
    }
    /* (Where the controllers begin goes with every place, as any may be the only one that's kept.) */
    whole(&n, &knobs);
    for (int k = 0; k < knobs; k++) {
        knob b = x->knobs[k];
        whole(&n, &b.cc), real(&n, &b.at);
    }
    return n.at;
}

int prismo_font_dress(prismo_sampler *s, int zone, const float *in, int count) {
    prismo_sampler_zone z;
    prismo_sampler_shape shape;
    prismo_sampler_motion m;
    prismo_sampler_route all[PRISMO_SAMPLER_MAX_ROUTES];
    if (!in || prismo_sampler_get_zone(s, zone, &z)) return -1;
    numbers n = {.in = in, .most = count};
    int routes = 0, knobs = 0;
    prismo_sampler_shape_init(&shape);
    prismo_sampler_motion_init(&m);
    all_of(&n, &z, &shape, &m);
    whole(&n, &routes);
    if (n.at > count || routes < 0 || routes > PRISMO_SAMPLER_MAX_ROUTES) return -1;
    for (int k = 0; k < routes; k++) one_route(&n, &all[k]);
    whole(&n, &knobs);
    if (n.at > count || knobs < 0 || n.at + 2 * knobs != count) return -1;
    if (prismo_sampler_set_zone(s, zone, &z) || prismo_sampler_shape_zone(s, zone, &shape) || prismo_sampler_move_zone(s, zone, &m) ||
        prismo_sampler_route_zone(s, zone, all, routes))
        return -1;
    for (int k = 0; k < knobs; k++) {
        int cc = 0;
        float at = 0.f;
        whole(&n, &cc), real(&n, &at);
        prismo_sampler_control(s, cc, at);
    }
    return 0;
}
