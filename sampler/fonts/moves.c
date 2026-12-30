/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* moves.c -- an .sfz's LFOs and pitch envelope, and what controllers and how hard a key's hit do in it. */
#include "internal.h"

#define TO(what) PRISMO_SAMPLER_TO_##what
#define LFOS PRISMO_SAMPLER_LFOS

typedef struct piece {
    const char *s;
    size_t len;
} piece;
static int is(piece p, const char *s) { return strlen(s) == p.len && !memcmp(p.s, s, p.len); }
static int ends_with(piece p, const char *s) {
    const size_t n = strlen(s);
    return p.len >= n && !memcmp(p.s + p.len - n, s, n);
}

/* Which of the sampler's sources a controller's number is, or -1. Those over 127 are .sfz's own. */
static int controller(const char *n) {
    int x = 0;
    if (!*n) return -1;
    for (; *n; n++) {
        if (*n < '0' || *n > '9' || x > 1000) return -1;
        x = 10 * x + (*n - '0');
    }
    switch (x) {
    case 129:
    case 130: return PRISMO_SAMPLER_FROM_PRESSURE;
    case 131: return PRISMO_SAMPLER_FROM_VELOCITY;
    case 133: return PRISMO_SAMPLER_FROM_KEY;
    default: return x < PRISMO_SAMPLER_FROM_PRESSURE ? x : -1;
    }
}

/* What a controller moves, and which one: "cutoff_oncc74", "pitchlfo_depthcc1", "cutoff_chanaft". */
static int moved(const char *name, piece *what, const char **digits) {
    *what = (piece){name, strlen(name)};
    *digits = "";
    if (ends_with(*what, "chanaft")) {
        what->len -= 7;
        while (what->len && name[what->len - 1] == '_') what->len--;
        return PRISMO_SAMPLER_FROM_PRESSURE;
    }
    while (what->len && name[what->len - 1] >= '0' && name[what->len - 1] <= '9') what->len--;
    *digits = name + what->len;
    if (!ends_with(*what, "cc")) return -1;
    what->len -= ends_with(*what, "_oncc") ? 5 : ends_with(*what, "_cc") ? 3 : 2;
    return controller(*digits);
}

/* So many percent more, in decibels. */
static float in_db(float percent) { return 20.f * log10f(fmaxf(1.f + percent / 100.f, 0.01f)); }

/* ---- the LFOs ---- */

/* An LFO that's said anything of, by the start of its name. */
static int is_lfo(piece p) {
    if (is(p, "pitchlfo") || is(p, "amplfo") || is(p, "fillfo")) return 1;
    if (p.len < 4 || memcmp(p.s, "lfo", 3)) return 0;
    for (size_t i = 3; i < p.len; i++)
        if (p.s[i] < '0' || p.s[i] > '9') return 0;
    return 1;
}

static int find_lfos(const words *w, piece lfos[LFOS]) {
    int n = 0;
    for (int i = 0; i < w->count && n < LFOS; i++) {
        const char *name = w->all[i].name, *end = strchr(name, '_');
        const piece p = {name, end ? (size_t)(end - name) : 0};
        if (!end || !is_lfo(p)) continue;
        int k = 0;
        while (k < n && !(lfos[k].len == p.len && !memcmp(lfos[k].s, p.s, p.len))) k++;
        if (k == n) lfos[n++] = p;
    }
    return n;
}

static float lfo_number(const words *w, piece lfo, const char *what) {
    char name[64];
    const int n = snprintf(name, sizeof name, "%.*s_%s", (int)lfo.len, lfo.s, what);
    return n > 0 && n < (int)sizeof name ? word_number(w, name, 0.f) : 0.f;
}
static float lfo_wave(const words *w, piece lfo) {
    char name[64];
    snprintf(name, sizeof name, "%.*s_wave", (int)mini((int)lfo.len, 40), lfo.s);
    return word_number(w, name, 1.f);
}

static prismo_sampler_lfo read_lfo(const words *w, piece lfo) {
    const float depth = lfo_number(w, lfo, "depth"), wave = lfo_wave(w, lfo);
    return (prismo_sampler_lfo){
        .wave = wave >= 8.f || wave <= -1.f || (int)wave == 1 ? PRISMO_SAMPLER_WAVE_SINE
                : (int)wave == 0                              ? PRISMO_SAMPLER_WAVE_TRIANGLE
                : (int)wave <= 5                              ? PRISMO_SAMPLER_WAVE_SQUARE
                                                              : PRISMO_SAMPLER_WAVE_SAW,
        .delay = clampf(lfo_number(w, lfo, "delay"), 0.f, 100.f),
        .fade = clampf(lfo_number(w, lfo, "fade"), 0.f, 100.f),
        .rate = clampf(lfo_number(w, lfo, "freq"), 0.f, 200.f),
        .pitch = (is(lfo, "pitchlfo") ? depth : lfo_number(w, lfo, "pitch")) / 100.f,
        .level = is(lfo, "amplfo") ? depth : lfo_number(w, lfo, "volume") + in_db(lfo_number(w, lfo, "amplitude")),
        .cutoff = (is(lfo, "fillfo") ? depth : lfo_number(w, lfo, "cutoff")) / 1200.f,
    };
}

/* ---- what's added to ---- */

/* Times are added to in seconds here, and doubled in the sampler. */
static float longer(float t, float by) { return log2f(fmaxf(t + by, 0.001f) / t); }

/* Where something that's added to goes in the sampler, and how far. 0 if it isn't read. */
static int reaches(const words *w, piece what, float v, const env *e, const piece *lfos, int lfo_count, int *to, float *amount) {
    const struct {
        const char *name;
        int to;
        float amount;
    } plain[] = {{"tune", TO(PITCH), v / 100.f}, {"pitch", TO(PITCH), v / 100.f}, {"volume", TO(LEVEL), v},
                 {"gain", TO(LEVEL), v}, {"amplitude", TO(GAIN), v / 100.f}, {"pan", TO(PAN), v / 100.f},
                 {"cutoff", TO(CUTOFF), v / 1200.f}, {"fileg_depth", TO(FENV), v / 1200.f}, {"pitcheg_depth", TO(PENV), v / 100.f}};
    for (size_t i = 0; i < sizeof plain / sizeof *plain; i++)
        if (is(what, plain[i].name)) return *to = plain[i].to, *amount = plain[i].amount, 1;
    const struct {
        const char *name;
        int to;
        float t;
    } times[] = {{"ampeg_attack", TO(ATTACK), e->attack}, {"ampeg_hold", TO(HOLD), e->hold}, {"ampeg_decay", TO(DECAY), e->decay},
                 {"ampeg_release", TO(RELEASE), e->release}, {"fileg_attack", TO(FENV_ATTACK), e->sweep_attack},
                 {"fileg_decay", TO(FENV_DECAY), e->sweep_decay}, {"fileg_release", TO(FENV_RELEASE), e->sweep_release}};
    for (size_t i = 0; i < sizeof times / sizeof *times; i++)
        if (is(what, times[i].name) && times[i].t > 0.f) return *to = times[i].to, *amount = longer(times[i].t, v), 1;
    if (is(what, "resonance")) {
        const float from = word_number(w, "resonance", 0.f);
        return *to = TO(RESONANCE), *amount = resonance(from + v) - resonance(from), 1;
    }
    for (int n = 0; n < lfo_count; n++) {
        const piece lfo = lfos[n];
        if (what.len <= lfo.len || memcmp(what.s, lfo.s, lfo.len) || what.s[lfo.len] != '_') continue;
        const piece part = {what.s + lfo.len + 1, what.len - lfo.len - 1};
        const int depth = is(part, "depth");
        if (is(part, "freq")) return *to = TO(LFO_RATE) + n, *amount = v, 1;
        if (is(part, "pitch") || (depth && is(lfo, "pitchlfo"))) return *to = TO(LFO_PITCH) + n, *amount = v / 100.f, 1;
        if (is(part, "volume") || (depth && is(lfo, "amplfo"))) return *to = TO(LFO_LEVEL) + n, *amount = v, 1;
        if (is(part, "amplitude")) return *to = TO(LFO_LEVEL) + n, *amount = in_db(v), 1;
        if (is(part, "cutoff") || (depth && is(lfo, "fillfo"))) return *to = TO(LFO_CUTOFF) + n, *amount = v / 1200.f, 1;
    }
    return 0;
}

/* The curves that come with the format; those a file draws aren't read. */
static void bend(const words *w, piece what, const char *digits, prismo_sampler_route *r) {
    char name[80];
    float curve;
    const int n = snprintf(name, sizeof name, "%.*s_curvecc%s", (int)what.len, what.s, digits);
    if (n < 0 || n >= (int)sizeof name || (curve = word_number(w, name, 0.f)) < 1.f || curve >= 7.f) return;
    const int c = (int)curve;
    r->both_ways = c == 1 || c == 3;
    if (c == 2 || c == 3 || c == 6) r->lo = 1.f, r->hi = 0.f;
    if (c == 4) r->curve = PRISMO_SAMPLER_CURVE_SQUARE;
    if (c == 5 || c == 6) r->curve = PRISMO_SAMPLER_CURVE_POWER;
}

/* ---- when it's played ---- */

/* Every controller that something's said of by either of two names, and both numbers. */
static void ranges(const words *w, const char *low, const char *high, float whole,
                   void (*each)(routes *to, int from, float lo, float hi, int kind), int kind, routes *to) {
    char name[64];
    for (int side = 0; side < 2; side++) {
        const char *mine = side ? high : low, *other = side ? low : high;
        for (int i = words_from(w, mine); i >= 0 && i < w->count && begins_with(w->all[i].name, mine); i++) {
            const char *digits = w->all[i].name + strlen(mine);
            const int from = controller(digits);
            if (from < 0 || snprintf(name, sizeof name, "%s%s", other, digits) >= (int)sizeof name) continue;
            if (side && word(w, name)) continue; /* it's been done */
            const float a = word_number(w, w->all[i].name, side ? whole : 0.f), b = word_number(w, name, side ? 0.f : whole);
            each(to, from, side ? b : a, side ? a : b, kind);
        }
    }
}

static void plays(routes *to, int from, float lo, float hi, int fine) {
    /* Halfway to the next of the 128 there are, so that it's the same whoever rounds it. */
    const float whole = fine ? 1.f : 127.f, over = fine ? 1e-5f : 0.5f;
    prismo_sampler_route *r = add_route(to, from, TO(PLAYS), 1.f);
    r->lo = (lo - over) / whole, r->hi = (hi + over) / whole;
}

enum { FADE_OUT = 1, FADE_EVEN = 2 };
static void fades(routes *to, int from, float lo, float hi, int kind) {
    if (hi <= lo) return;
    prismo_sampler_route *r = add_route(to, from, TO(GAIN), 1.f);
    r->lo = (kind & FADE_OUT ? hi : lo) / 127.f, r->hi = (kind & FADE_OUT ? lo : hi) / 127.f;
    r->curve = kind & FADE_EVEN ? PRISMO_SAMPLER_CURVE_LINEAR : PRISMO_SAMPLER_CURVE_POWER;
}

/* Where controllers have to be for it to be played, and where they fade it in and out. */
static void when(const words *w, routes *to) {
    static const char *const ends[][2] = {{"locc", "hicc"}, {"on_locc", "on_hicc"}, {"start_locc", "start_hicc"},
                                          {"lohdcc", "hihdcc"}, {"on_lohdcc", "on_hihdcc"}, {"start_lohdcc", "start_hihdcc"}};
    for (int i = 0; i < 6; i++) ranges(w, ends[i][0], ends[i][1], i < 3 ? 127.f : 1.f, plays, i >= 3, to);
    const char *curve = word(w, "xf_cccurve");
    const int even = curve && !strcmp(curve, "gain") ? FADE_EVEN : 0;
    ranges(w, "xfin_locc", "xfin_hicc", 127.f, fades, even, to);
    ranges(w, "xfout_locc", "xfout_hicc", 127.f, fades, even | FADE_OUT, to);
}

/* Whether it's a controller that plays it, not a key. */
int is_by_pedal(const words *w) { return words_from(w, "on_") >= 0 || words_from(w, "start_") >= 0; }

/* ---- all of it ---- */

void moves_of(const words *w, const env *e, prismo_sampler_motion *m, routes *to) {
    piece lfos[LFOS];
    const int n = find_lfos(w, lfos);
    prismo_sampler_motion_init(m);
    for (int i = 0; i < n; i++) m->lfo[i] = read_lfo(w, lfos[i]);
#define SECONDS(name) clampf(word_number(w, name, 0.f), 0.f, 100.f)
    m->penv_amount = word_number(w, "pitcheg_depth", 0.f) / 100.f;
    m->penv_delay = SECONDS("pitcheg_delay"), m->penv_attack = SECONDS("pitcheg_attack");
    m->penv_hold = SECONDS("pitcheg_hold"), m->penv_decay = SECONDS("pitcheg_decay");
    m->penv_sustain = clampf(word_number(w, "pitcheg_sustain", 100.f) / 100.f, 0.f, 1.f);
    m->penv_release = SECONDS("pitcheg_release");
#undef SECONDS

    /* (First, as they're what matters most if there are more than the sampler has room for.) */
    when(w, to);
    for (int i = 0; i < w->count; i++) {
        const char *name = w->all[i].name, *digits, *hit = strstr(name, "_vel2");
        const float v = word_number(w, name, 0.f);
        piece what;
        int where;
        float amount;
        const int from = moved(name, &what, &digits);
        if (from >= 0) {
            if (reaches(w, what, v, e, lfos, n, &where, &amount)) bend(w, what, digits, add_route(to, from, where, amount));
        } else if (hit) {
            char plain[64];
            const int len = snprintf(plain, sizeof plain, "%.*s_%s", (int)(hit - name), name, hit + 5);
            if (len > 0 && len < (int)sizeof plain && reaches(w, (piece){plain, (size_t)len}, v, e, lfos, n, &where, &amount))
                add_route(to, PRISMO_SAMPLER_FROM_VELOCITY, where, amount);
        }
    }
    const char *by_hit = word(w, "pitch_veltrack");
    float v;
    if (by_hit && number(by_hit, &v)) add_route(to, PRISMO_SAMPLER_FROM_VELOCITY, TO(PITCH), v / 100.f);
    /* The volume and expression pedals do what they do everywhere, unless they've another job here. */
    for (int cc = 7; cc <= 11; cc += 4) {
        int busy = 0;
        for (int i = 0; i < to->count; i++) busy |= to->all[i].from == cc;
        if (!busy) add_route(to, cc, TO(GAIN), 1.f)->curve = PRISMO_SAMPLER_CURVE_SQUARE;
    }
}
