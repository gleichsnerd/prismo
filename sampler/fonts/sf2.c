/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* sf2.c -- SoundFonts: many sounds in one file, their recordings among them. A preset is some instruments, an
 * instrument some samples, and each step says more of how they're played (the SoundFont 2.04 specification; the
 * numbers below are its generators). An .sf3 is the same with its recordings packed as Ogg Vorbis. */
#include "internal.h"

#include <stdlib.h>

enum {
    START = 0,
    END,
    LOOP,
    LOOP_END,
    START_COARSE,
    WOBBLE,      /* how far the first LFO moves the pitch, */
    VIBRATO,     /* the second does, */
    PITCH_SWEEP, /* and the filter's envelope does */
    CUTOFF,
    RESONANCE,
    WOBBLE_CUTOFF,
    SWEEP,
    END_COARSE,
    TREMOLO,
    PAN = 17,
    LFOS = 21,      /* the first LFO's delay and rate, and then the second's */
    SWEEP_ENV = 25, /* the filter's envelope: delay, attack, hold, decay, sustain, release from here; */
    ENV = 33,       /* and the loudness's */
    HOLD_BY_KEY = 39,
    DECAY_BY_KEY,
    INSTRUMENT,
    KEYS = 43,
    STRENGTHS,
    LOOP_COARSE,
    KEY_IS,
    QUIETER = 48,
    LOOP_END_COARSE = 50,
    COARSE,
    FINE,
    SAMPLE,
    MODE,
    SCALE = 56,
    CHOKE,
    ROOT,
    MANY = 61
};
/* What a preset can't say: it's for the instrument alone. */
static int not_in_a_preset(int g) {
    switch (g) {
    case START: case END: case LOOP: case LOOP_END: case START_COARSE: case END_COARSE: case LOOP_COARSE:
    case LOOP_END_COARSE: case KEY_IS: case 47: case MODE: case CHOKE: case ROOT: return 1;
    default: return 0;
    }
}

#define DAMAGED "the SoundFont is damaged"
#define MOST_TABLE (256 << 20) /* bytes in a table, and how many rows are looked at: it's damaged, or meant badly */
#define MOST_STEPS 20000000

typedef struct chunk {
    long long at;
    size_t len;
    unsigned char *b;
} chunk;
enum { PHDR, PBAG, PMOD, PGEN, INST, IBAG, IMOD, IGEN, SHDR, SMPL, SM24, CHUNKS };
static const char names[CHUNKS][5] = {"phdr", "pbag", "pmod", "pgen", "inst", "ibag", "imod", "igen", "shdr", "smpl", "sm24"};

struct sf2 {
    chunk c[CHUNKS];
};

static unsigned u16_at(const unsigned char *b) { return b[0] | (unsigned)b[1] << 8; }
static long long u32_at(const unsigned char *b) { return (long long)u16_at(b) | (long long)u16_at(b + 2) << 16; }
static int s16_at(const unsigned char *b) { return (int)u16_at(b) - (b[1] & 0x80 ? 65536 : 0); }

/* ---- the tables ---------------------------------------------------------------------------- */

static int read_at(FILE *f, long long at, void *to, size_t n) { return disk_seek(f, at) || fread(to, 1, n, f) != n ? -1 : 0; }

/* The tables are one list deep. */
static void walk(struct sf2 *s, FILE *f, long long at, long long end, long long size, int lists) {
    unsigned char h[8];
    while (at + 8 <= end && !read_at(f, at, h, 8)) {
        const long long len = u32_at(h + 4);
        if (lists && !memcmp(h, "LIST", 4)) walk(s, f, at + 12, at + 8 + len < end ? at + 8 + len : end, size, 0);
        for (int i = 0; i < CHUNKS; i++)
            if (!memcmp(h, names[i], 4)) s->c[i] = (chunk){at + 8, (size_t)(len < size - at - 8 ? len : size - at - 8), NULL};
        at += 8 + len;
        if (len & 1) {
            /* An odd one has a byte after it to make it even, but some programs leave it out. */
            unsigned char next[4];
            at += !(lists && !read_at(f, at, next, 4) && !memcmp(next, "LIST", 4));
        }
    }
}

/* A row of one of the tables. */
static const unsigned char *row(job *j, const chunk *c, size_t size, unsigned i) {
    if (((size_t)i + 1) * size > c->len) give_up(j, DAMAGED);
    return c->b + (size_t)i * size;
}

/* How many presets there are. (The last row is a full stop.) */
static int presets(const struct sf2 *s) { return (int)(s->c[PHDR].len / 38) - 1; }

/* A name of 20 letters. Most are plain; some are written as Windows has it. */
static char *name_of(job *j, const unsigned char *b) {
    char *to = take(j, 41), *end = to;
    int n = 0, utf8 = 1;
    while (n < 20 && b[n]) n++;
    for (int i = 0; i < n && utf8;) {
        const int more = b[i] < 0x80 ? 0 : b[i] >= 0xc2 && b[i] < 0xe0 ? 1 : (b[i] & 0xf0) == 0xe0 ? 2 : b[i] >= 0xf0 && b[i] < 0xf5 ? 3 : -1;
        if (more < 0 || i + more >= n) utf8 = 0;
        for (int k = 1; k <= more && utf8; k++) utf8 = (b[i + k] & 0xc0) == 0x80;
        i += more + 1;
    }
    for (int i = 0; i < n; i++) {
        const unsigned c = b[i], next = i + 1 < n ? b[i + 1] : 0;
        /* A dot in the middle is what parts of a name are told apart by elsewhere. */
        const int two = utf8 && c == 0xc2 && (next < 0xa0 || next == 0xb7);
        if (c < 32 || c == 127 || two || (!utf8 && ((c >= 0x80 && c < 0xa0) || c == 0xb7)))
            *end++ = ' ', i += two;
        else if (utf8 || c < 0x80)
            *end++ = (char)c;
        else
            *end++ = (char)(0xc0 | c >> 6), *end++ = (char)(0x80 | (c & 0x3f));
    }
    while (end > to && end[-1] == ' ') *--end = 0;
    while (*to == ' ') to++;
    return to;
}

static char *id_of(job *j, const unsigned char *preset) {
    char id[24];
    return take_text(j, id, (size_t)snprintf(id, sizeof id, "%u:%u", u16_at(preset + 22), u16_at(preset + 20)));
}

static int by_number(const void *a, const void *b) {
    const unsigned char *x = *(const unsigned char *const *)a, *y = *(const unsigned char *const *)b;
    const int bank = (int)u16_at(x + 22) - (int)u16_at(y + 22), program = (int)u16_at(x + 20) - (int)u16_at(y + 20);
    return bank ? bank : program ? program : x < y ? -1 : x > y;
}

void sf2_open(prismo_font *f) {
    job *j = &f->j;
    struct sf2 *s = f->sf2 = take(j, sizeof *s);
    unsigned char head[12];
    const long long size = disk_size(j->file);
    if (size < 12 || read_at(j->file, 0, head, 12) || memcmp(head, "RIFF", 4) || memcmp(head + 8, "sfbk", 4))
        give_up(j, "it isn't a SoundFont");
    walk(s, j->file, 12, size, size, 1);
    for (int i = 0; i < CHUNKS; i++) {
        if (i != PMOD && i != IMOD && i != SM24 && !s->c[i].len) give_up(j, "the SoundFont is incomplete");
        if (i == SMPL || i == SM24) continue;
        if (s->c[i].len > MOST_TABLE) give_up(j, DAMAGED);
        s->c[i].b = take(j, s->c[i].len);
        if (s->c[i].len && read_at(j->file, s->c[i].at, s->c[i].b, s->c[i].len)) give_up(j, DAMAGED);
    }

    const int n = presets(s);
    if (n < 1) return;
    const unsigned char **all = take(j, (size_t)n * sizeof *all);
    for (int i = 0; i < n; i++) all[i] = row(j, &s->c[PHDR], 38, (unsigned)i);
    qsort(all, (size_t)n, sizeof *all, by_number);
    for (int i = 0; i < n; i++) {
        /* One that's hidden behind another with its number can't be asked for. */
        if (i && !memcmp(all[i] + 20, all[i - 1] + 20, 4)) continue;
        const char *id = id_of(j, all[i]), *name = name_of(j, all[i]);
        add_choice(f, id, *name ? name : id);
    }
}

/* ---- a sound's zones ------------------------------------------------------------------------ */

/* What's said of a zone, by generator, and what moves it. */
typedef struct zone {
    int is[MANY];
    unsigned char said[MANY];
    modulators mods;
} zone;

/* The zones from one bag to another, with what's said for all of them put in. */
typedef struct zones {
    job *j;
    const chunk *bags, *gens, *mods;
    unsigned at, to, first;
    int last; /* the generator that ends a zone */
    int *steps;
    zone common, now;
} zones;

static void zones_begin(zones *z, job *j, const struct sf2 *s, int preset, unsigned from, unsigned to, int *steps) {
    memset(z, 0, sizeof *z);
    z->j = j;
    z->bags = &s->c[preset ? PBAG : IBAG], z->gens = &s->c[preset ? PGEN : IGEN], z->mods = &s->c[preset ? PMOD : IMOD];
    z->at = z->first = from, z->to = to;
    z->last = preset ? INSTRUMENT : SAMPLE;
    z->steps = steps;
}

static int zones_next(zones *z) {
    while (z->at < z->to) {
        const unsigned i = z->at++;
        const unsigned char *a = row(z->j, z->bags, 4, i), *b = row(z->j, z->bags, 4, i + 1);
        zone *now = &z->now;
        *now = z->common;
        now->said[z->last] = 0;
        for (unsigned g = u16_at(a); g < u16_at(b); g++) {
            const unsigned char *r = row(z->j, z->gens, 4, g);
            if (u16_at(r) < MANY) now->is[u16_at(r)] = s16_at(r + 2), now->said[u16_at(r)] = 1;
            ++*z->steps;
        }
        /* A font without these, or with some that are damaged, does without. */
        for (unsigned k = u16_at(a + 2), n = 0; k < u16_at(b + 2) && n < MOST_MODULATORS && (k + 1) * 10 <= z->mods->len; k++, n++) {
            const unsigned char *r = z->mods->b + k * 10;
            if (now->mods.count < MOST_MODULATORS)
                modulators_add(&now->mods, (modulator){u16_at(r), u16_at(r + 2), s16_at(r + 4), u16_at(r + 6), u16_at(r + 8)});
        }
        if (++*z->steps > MOST_STEPS) give_up(z->j, DAMAGED);
        if (now->said[z->last]) return 1;
        if (i == z->first) z->common = *now;
    }
    return 0;
}

/* ---- as places -------------------------------------------------------------------------------- */

typedef struct head {
    long long start, end, loop_start, loop_end, rate;
    int root, cents;
    unsigned link, kind;
} head;
enum { PACKED = 0x10, IN_ROM = 0x8000 };

static head head_of(job *j, const struct sf2 *s, unsigned i) {
    const unsigned char *r = row(j, &s->c[SHDR], 46, i);
    return (head){u32_at(r + 20), u32_at(r + 24), u32_at(r + 28), u32_at(r + 32), u32_at(r + 36), r[40],
                  r[41] < 128 ? r[41] : r[41] - 256, u16_at(r + 42), u16_at(r + 44)};
}

/* The time a number stands for, in seconds. */
static float seconds(float cents) { return cents <= -11950.f ? 0.f : exp2f(fminf(cents, 8000.f) / 1200.f); }

/* Where two ranges, each a low byte and a high one, meet. */
static int meet(const zone *a, const zone *b, int what, int *lo, int *hi) {
    const zone *both[2] = {a, b};
    *lo = 0, *hi = 127;
    for (int k = 0; k < 2; k++)
        if (both[k]->said[what]) *lo = maxi(*lo, both[k]->is[what] & 0xff), *hi = mini(*hi, both[k]->is[what] >> 8 & 0xff);
    return *lo <= *hi;
}

typedef struct both {
    const zone *p, *z;
} both;
/* The instrument's, or what it is if nobody says; and what the preset adds. */
static float get(const both *b, int g, int plain) {
    const int more = !not_in_a_preset(g) && b->p->said[g] ? b->p->is[g] : 0;
    return (float)((b->z->said[g] ? b->z->is[g] : plain) + more);
}
static long long own(const both *b, int g) { return b->z->said[g] ? b->z->is[g] : 0; }
static long long far_along(const both *b, int fine, int coarse) { return own(b, fine) + 32768 * own(b, coarse); }
static float seconds_of(const both *b, int g) { return seconds(get(b, g, -12000)); }
static int frame(long long x) { return x < 0 ? 0 : x > 0x7fffffff ? 0x7fffffff : (int)x; }

/* A place's level and balance. */
static void loudness(const both *b, prismo_sampler_zone *to) {
    /* It's said in hundredths of a bel, but what the first cards did, and so what every font is made for, is
     * four tenths of that. */
    to->gain_db = -0.04f * get(b, QUIETER, 0);
    /* A filter that rings is turned down for it, by half of what it adds at its corner. */
    to->gain_db -= clampf(get(b, RESONANCE, 0), 0.f, 960.f) / 20.f;
    /* As loud wherever it is between the two: the sampler turns one side down, so the rest is its level. */
    const float turn = (clampf(get(b, PAN, 0), -500.f, 500.f) / 1000.f + 0.5f) * 1.57079633f;
    const float l = cosf(turn), r = sinf(turn);
    to->pan = l > r ? r / l - 1.f : 1.f - l / r;
    to->gain_db += 20.f * log10f(fmaxf(l, r));
}

static float by_key(const both *b, int at, int by, float mid) {
    const float t = get(b, at, -12000);
    return t <= -11950.f ? 0.f : seconds(t + get(b, by, 0) * mid);
}

static void sf2_place(job *j, place *to, const head *h, const zone *p, const zone *z, const int keys[2], const int hits[2]) {
    const both b = {p, z};
    /* An .sf3's loop is counted from its own start, and how long it is is known once it's unpacked. */
    const int packed = h->kind & PACKED;
    const long long base = packed ? 0 : h->start;
    prismo_sampler_zone *o = &to->p.zone;
    plain_zone(o);
    o->start = frame(far_along(&b, START, START_COARSE));
    o->end = packed ? 0 : frame(h->end - h->start + far_along(&b, END, END_COARSE));
    o->loop_start = frame(h->loop_start - base + far_along(&b, LOOP, LOOP_COARSE));
    o->loop_end = frame(h->loop_end - base + far_along(&b, LOOP_END, LOOP_END_COARSE));
    const int mode = (int)(own(&b, MODE) & 3);
    o->loop_mode = o->loop_end - o->loop_start > 1 && (mode & 1) ? mode : 0;
    o->key_lo = (float)keys[0], o->key_hi = (float)keys[1];
    strengths(hits[0], hits[1], &o->vel_lo, &o->vel_hi);
    const long long root = z->said[ROOT] ? own(&b, ROOT) : -1;
    o->root = root >= 0 && root <= 127 ? (float)root : h->root <= 127 ? (float)h->root : 60.f;
    o->key_track = get(&b, SCALE, 100) / 100.f;
    o->tune = get(&b, COARSE, 0) + (get(&b, FINE, 0) + (float)h->cents) / 100.f;
    if (z->said[KEY_IS] && own(&b, KEY_IS) >= 0 && own(&b, KEY_IS) <= 127) {
        /* Every key plays it as if it were this one. */
        o->tune += ((float)own(&b, KEY_IS) - o->root) * o->key_track;
        o->key_track = 0.f;
    }
    loudness(&b, o);
    o->choke_group = maxi((int)own(&b, CHOKE), 0);

    const float rings = get(&b, RESONANCE, 0) / 10.f;
    float rates[2];
    for (int n = 0; n < 2; n++) rates[n] = 8.176f * exp2f(clampf(get(&b, LFOS + 2 * n + 1, 0), -16000.f, 4500.f) / 1200.f);
    routes r = {.count = 0};
    const int plainly = modulators_route(&z->mods, &p->mods, rings, rates, &r);
    keep_routes(j, to, &r);

    /* Theirs count to 100 dB down, the sampler's to 60. */
    const float to_60 = 0.6f;
    /* The filter's falls in a straight line, where the sampler's has most of its fall at first: as much time for
     * it as leaves it open for as long on the whole. */
    const float straight = 3.5f;
    /* And it rises most of the way at once, where the sampler's takes all of its time. */
    const float early = 0.36f;
    const float rest = 1.f - clampf(get(&b, SWEEP_ENV + 4, 0) / 1000.f, 0.f, 1.f);
    /* How long a note's held and dies away can go by its key: as it is in the middle of these. */
    const float mid = 60.f - (float)(keys[0] + keys[1]) / 2.f;
    const float cutoff = get(&b, CUTOFF, 13500), down = get(&b, ENV + 4, 0);
    env *e = &to->e;
    env_init(e);
    e->delay = seconds_of(&b, ENV);
    e->attack = fmaxf(seconds_of(&b, ENV + 1), 0.001f);
    e->hold = by_key(&b, ENV + 2, HOLD_BY_KEY, mid);
    e->decay = fmaxf(to_60 * by_key(&b, ENV + 3, DECAY_BY_KEY, mid), 0.001f);
    e->sustain = down >= 960.f ? 0.f : powf(10.f, -fmaxf(down, 0.f) / 200.f); /* (down there it's silence) */
    e->release = fmaxf(to_60 * seconds_of(&b, ENV + 5), 0.01f);
    e->vel_amp = plainly ? 1.f : 0.f;
    e->sweep = get(&b, SWEEP, 0) / 1200.f;
    int filtered = cutoff < 13500.f || e->sweep != 0.f || get(&b, WOBBLE_CUTOFF, 0) != 0.f;
    for (int i = 0; i < r.count; i++) filtered |= route_filters(&r.all[i]);
    if (filtered) {
        e->filter = LOW_PASS;
        e->cutoff = clampf(8.176f * exp2f(cutoff / 1200.f), 20.f, OPEN);
    }
    e->resonance = resonance(rings);
    e->sweep_attack = fmaxf(seconds_of(&b, SWEEP_ENV) + early * seconds_of(&b, SWEEP_ENV + 1), 0.001f);
    e->sweep_decay = fmaxf(seconds_of(&b, SWEEP_ENV + 2) + straight * (1.f - rest) * seconds_of(&b, SWEEP_ENV + 3), 0.001f);
    e->sweep_sustain = rest;
    e->sweep_release = fmaxf(straight * rest * seconds_of(&b, SWEEP_ENV + 5), 0.01f);

    prismo_sampler_motion *m = &to->p.motion;
    prismo_sampler_motion_init(m);
    for (int n = 0; n < 2; n++) {
        m->lfo[n].wave = PRISMO_SAMPLER_WAVE_TRIANGLE;
        m->lfo[n].delay = seconds_of(&b, LFOS + 2 * n);
        m->lfo[n].rate = rates[n];
        m->lfo[n].pitch = get(&b, n ? VIBRATO : WOBBLE, 0) / 100.f;
    }
    m->lfo[0].level = get(&b, TREMOLO, 0) / 10.f;
    m->lfo[0].cutoff = get(&b, WOBBLE_CUTOFF, 0) / 1200.f;
    m->penv_amount = get(&b, PITCH_SWEEP, 0) / 100.f;
    m->penv_delay = seconds_of(&b, SWEEP_ENV);
    m->penv_attack = early * seconds_of(&b, SWEEP_ENV + 1);
    m->penv_hold = seconds_of(&b, SWEEP_ENV + 2);
    m->penv_decay = fmaxf(straight * (1.f - rest) * seconds_of(&b, SWEEP_ENV + 3), 0.001f);
    m->penv_sustain = rest;
    m->penv_release = e->sweep_release;
}

/* Whether two places are the left and the right of one. (Everything in these structures is four bytes, with no
 * gaps between.) */
static int two_sides(const place *a, const place *b) {
    prismo_sampler_zone z = b->p.zone;
    if (z.pan != -a->p.zone.pan) return 0;
    z.pan = a->p.zone.pan;
    return !memcmp(&z, &a->p.zone, sizeof z) && !memcmp(&a->e, &b->e, sizeof a->e) &&
           !memcmp(&a->p.motion, &b->p.motion, sizeof a->p.motion) && a->p.route_count == b->p.route_count &&
           !memcmp(a->p.routes, b->p.routes, sizeof *a->p.routes * (size_t)a->p.route_count);
}

/* A left and a right that go together become one in stereo: half the work to play. `ids` are the samples each
 * place has: one, or a left and a right. */
static void pair(job *j, const struct sf2 *s, prismo_font_sound *x, int (*ids)[2]) {
    unsigned char *gone = take(j, (size_t)x->place_count + 1);
    for (int i = 0; i < x->place_count; i++) {
        place *a = &x->places[i];
        if (gone[i] || ids[i][1] >= 0 || fabsf(a->p.zone.pan) < 0.999f) continue;
        const head h = head_of(j, s, (unsigned)ids[i][0]);
        if (!(h.kind & 6) || h.kind & PACKED || ((size_t)h.link + 1) * 46 > s->c[SHDR].len) continue;
        const head o = head_of(j, s, h.link);
        if (o.rate != h.rate || o.end - o.start != h.end - h.start) continue;
        for (int k = i + 1; k < x->place_count; k++) {
            if (gone[k] || ids[k][1] >= 0 || ids[k][0] != (int)h.link || !two_sides(a, &x->places[k])) continue;
            const int here = ids[i][0], left = a->p.zone.pan < 0.f;
            ids[i][0] = left ? here : (int)h.link, ids[i][1] = left ? (int)h.link : here;
            a->p.zone.pan = 0.f;
            gone[k] = 1;
            break;
        }
    }
    int n = 0;
    for (int i = 0; i < x->place_count; i++)
        if (!gone[i]) {
            x->places[n] = x->places[i];
            ids[n][0] = ids[i][0], ids[n][1] = ids[i][1];
            n++;
        }
    x->place_count = n;
}

/* Which of the sound's recordings these samples are. */
static int source_for(const struct sf2 *s, prismo_font_sound *x, table *known, const int ids[2]) {
    int *which = table_put(&x->j, known, ids, 2 * sizeof *ids, -1);
    if (*which >= 0) return *which;
    source *to = add_source(x);
    *which = x->source_count - 1;
    const long long most = (long long)s->c[SMPL].len;
    long long frames = 0;
    for (int k = 0; k < 2; k++) {
        to->low[k] = -1;
        if (ids[k] < 0) continue;
        const head h = head_of(&x->j, s, (unsigned)ids[k]);
        const int packed = h.kind & PACKED;
        const long long end = packed ? most : most / 2, n = (h.end < end ? h.end : end) - h.start;
        if (!k || n < frames) frames = n > 0 ? n : 0;
        to->s.channels = k + 1;
        to->s.rate = (float)h.rate;
        to->at[k] = s->c[SMPL].at + (packed ? h.start : 2 * h.start);
        /* The last eight bits of each, if they're there, are in a table of their own. */
        if (!packed && (long long)s->c[SM24].len >= most / 2) to->low[k] = s->c[SM24].at + h.start;
        if (packed) to->s.packed = frame(frames);
    }
    if (!to->s.packed) to->s.frames = frame(frames);
    return *which;
}

void sf2_read(prismo_font *f, prismo_font_sound *x, const char *id) {
    job *j = &x->j;
    const struct sf2 *s = f->sf2;
    const unsigned char *r = NULL;
    for (int i = 0; i < presets(s) && !r; i++) {
        const unsigned char *is = row(j, &s->c[PHDR], 38, (unsigned)i);
        char its[24];
        snprintf(its, sizeof its, "%u:%u", u16_at(is + 22), u16_at(is + 20));
        if (!strcmp(its, id)) r = is;
    }
    if (!r) give_up(j, "that sound isn't in the SoundFont");
    int steps = 0, room = 0, (*ids)[2] = NULL;
    zones *ps = take(j, sizeof *ps), *is = take(j, sizeof *is);
    zones_begin(ps, j, s, 1, u16_at(r + 24), u16_at(r + 38 + 24), &steps);
    while (zones_next(ps)) {
        const unsigned n = (unsigned)ps->now.is[INSTRUMENT] & 0xffff;
        const unsigned char *a = row(j, &s->c[INST], 22, n), *b = row(j, &s->c[INST], 22, n + 1);
        zones_begin(is, j, s, 0, u16_at(a + 20), u16_at(b + 20), &steps);
        while (zones_next(is)) {
            int keys[2], hits[2];
            if (!meet(&ps->now, &is->now, KEYS, &keys[0], &keys[1]) || !meet(&ps->now, &is->now, STRENGTHS, &hits[0], &hits[1]))
                continue;
            if (x->place_count > 4 * PRISMO_SAMPLER_MAX_ZONES) give_up(j, DAMAGED);
            const int sample = is->now.is[SAMPLE] & 0xffff;
            const head h = head_of(j, s, (unsigned)sample);
            if (h.kind & IN_ROM || h.end <= h.start || !h.rate) {
                x->missing++;
                continue;
            }
            ids = grown(j, ids, x->place_count, &room, sizeof *ids);
            ids[x->place_count][0] = sample, ids[x->place_count][1] = -1;
            sf2_place(j, add_place(x), &h, &ps->now, &is->now, keys, hits);
        }
    }
    pair(j, s, x, ids);
    table known = {0};
    for (int i = 0; i < x->place_count; i++) x->places[i].p.source = source_for(s, x, &known, ids[i]);
}
