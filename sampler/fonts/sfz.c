/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* sfz.c -- an .sfz's regions as places on the keyboard. */
#include "internal.h"

#include <stdlib.h>

static int to_int(float x) { return (int)clampf(x, -2e9f, 2e9f); }

/* A key, as a number or by name (c4 is 60). 0 if it's neither. */
static int key(const char *s, int *to) {
    static const char *const steps = "c d ef g a b";
    float n;
    if (number(s, &n)) return *to = to_int(n), 1;
    const char c = (char)(*s | 32), *step = *s && *s != ' ' ? strchr(steps, c) : NULL;
    double octave;
    if (!step || c == ' ') return 0;
    s++;
    int bend = 0;
    if (*s == '#') bend = 1, s++;
    else if (*s == 'b') bend = -1, s++;
    else if (begins_with(s, "\xe2\x99\xaf")) bend = 1, s += 3;
    else if (begins_with(s, "\xe2\x99\xad")) bend = -1, s += 3;
    if (!whole_number(s, &octave) || strchr(s, '.')) return 0;
    return *to = ((int)fmin(fmax(octave, -10), 20) + 1) * 12 + (int)(step - steps) + bend, 1;
}
static int word_key(const words *w, const char *name, int plain) {
    const char *s = word(w, name);
    int k;
    return s && key(s, &k) ? k : plain;
}

/* ---- what the file is ---------------------------------------------------------------------- */

/* Whether it's played at all: when a key's pressed or let go of, or a pedal is. */
static int is_played(const words *w) {
    const char *trigger = word(w, "trigger"), *end = word(w, "end");
    if (trigger && strcmp(trigger, "attack") && strcmp(trigger, "first") && strcmp(trigger, "release") && strcmp(trigger, "release_key"))
        return 0;
    return !(end && !strcmp(end, "-1")) && words_from(w, "sw_down") < 0 && words_from(w, "sw_previous") < 0;
}

/* Its ways of being played, each behind a key that switches to it: the one it begins with first. */
typedef struct way {
    int key, first;
    const char *label;
} way;
static int by_key(const void *a, const void *b) {
    const way *x = a, *y = b;
    return x->first != y->first ? y->first - x->first : (x->key > y->key) - (x->key < y->key);
}
static int ways_of(job *j, const sfz *s, way **all) {
    words w = {0};
    table known = {0};
    int n = 0, room = 0, first = 0, begins = 0;
    *all = NULL;
    for (int i = 0; i < s->count; i++) {
        words_of(j, &w, &s->regions[i]);
        if (!is_played(&w)) continue;
        const char *def = word(&w, "sw_default"), *last = word(&w, "sw_last");
        int k;
        if (!begins && def) begins = key(def, &first);
        if (!last || !key(last, &k)) continue;
        int *at = table_put(j, &known, &k, sizeof k, -1);
        if (*at < 0) {
            *all = grown(j, *all, n, &room, sizeof **all);
            (*all)[n] = (way){k, 0, NULL};
            *at = n++;
        }
        if (!(*all)[*at].label) (*all)[*at].label = word(&w, "sw_label");
    }
    for (int i = 0; i < n; i++) (*all)[i].first = begins && (*all)[i].key == first;
    if (n) qsort(*all, (size_t)n, sizeof **all, by_key);
    return n;
}

/* A dot in the middle is what parts of a name are told apart by elsewhere. */
static char *no_dots(job *j, const char *s) {
    char *to = take_text(j, s, strlen(s)), *end = to;
    for (; *s; s++) {
        const int dot = begins_with(s, "\xc2\xb7");
        *end++ = dot ? '-' : *s;
        s += dot;
    }
    *end = 0;
    return to;
}

static char *stem(job *j, const char *path) {
    const char *name = path, *dot = NULL;
    for (const char *c = path; *c; c++) {
        if (*c == '/' || *c == '\\') name = c + 1, dot = NULL;
        if (*c == '.' && c != name) dot = c;
    }
    return no_dots(j, take_text(j, name, dot ? (size_t)(dot - name) : strlen(name)));
}

void sfz_open(prismo_font *f) {
    job *j = &f->j;
    sfz *s = f->sfz = take(j, sizeof *s);
    beside_init(&s->here, j, f->path);
    sfz_text(j, s, f->path);
    if (!s->count) give_up(j, "it isn't an SFZ instrument, or there's nothing in it");
    const char *name = stem(j, f->path);
    way *all;
    const int n = ways_of(j, s, &all);
    if (n < 2) add_choice(f, "", name);
    for (int i = 0; i < n && n > 1; i++) {
        char id[16], called[24];
        const int len = snprintf(id, sizeof id, "%d", all[i].key);
        snprintf(called, sizeof called, "switch %d", all[i].key);
        const char *label = all[i].label ? no_dots(j, all[i].label) : called;
        add_choice(f, take_text(j, id, (size_t)len), joined(j, joined(j, joined(j, name, " ("), label), ")"));
    }
}

/* ---- its recordings --------------------------------------------------------------------------- */

/* What a WAV says of itself: the note it is, and the first and last frames of its loop. */
typedef struct own {
    int has_root, goes_round;
    float root;
    int first, last;
} own;

static unsigned long u32_at(const unsigned char *b) { return b[0] | (unsigned long)b[1] << 8 | (unsigned long)b[2] << 16 | (unsigned long)b[3] << 24; }

static own own_of(const char *path) {
    own o = {0};
    unsigned char b[60] = {0};
    FILE *f = disk_open(path);
    if (f && fread(b, 1, 12, f) == 12 && !memcmp(b, "RIFF", 4) && !memcmp(b + 8, "WAVE", 4)) {
        for (long long at = 12; !disk_seek(f, at) && fread(b, 1, 8, f) == 8;) {
            const long long len = (long long)u32_at(b + 4);
            if (memcmp(b, "smpl", 4)) {
                at += 8 + len + (len & 1);
                continue;
            }
            const size_t want = len < 60 ? (size_t)len : 60;
            memset(b, 0, sizeof b);
            if (fread(b, 1, want, f) != want) break;
            if (want >= 20 && u32_at(b + 12) >= 1 && u32_at(b + 12) <= 127)
                o.has_root = 1, o.root = (float)u32_at(b + 12) + (float)u32_at(b + 16) / 4294967296.f;
            const unsigned long first = u32_at(b + 44), last = u32_at(b + 48);
            if (want >= 52 && u32_at(b + 28) >= 1 && last > first && last <= 0x7fffffff)
                o.goes_round = 1, o.first = (int)first, o.last = (int)last;
            break;
        }
    }
    if (f) fclose(f);
    return o;
}

/* A region's recording, by all of its name; NULL if it isn't there. */
typedef struct found {
    const char *path;
    own own;
    int source; /* which of the sound's it is, or -1 till it's one */
} found;
typedef struct finder {
    beside here;
    table names, paths;
    found *all;
    int count, room;
} finder;

static found *find(job *j, finder *f, const region *r, const char *name) {
    const char *whole = joined(j, r->folder, name);
    int *at = table_put(j, &f->names, whole, strlen(whole), -2);
    if (*at == -2) {
        /* (One that begins with a star is a tone it asks the player to make.) */
        const char *path = *name == '*' ? NULL : beside_find(&f->here, whole);
        *at = -1;
        if (path) {
            int *same = table_put(j, &f->paths, path, strlen(path), -1);
            if (*same < 0) {
                f->all = grown(j, f->all, f->count, &f->room, sizeof *f->all);
                f->all[f->count] = (found){path, own_of(path), -1};
                *same = f->count++;
            }
            *at = *same;
        }
    }
    return *at < 0 ? NULL : &f->all[*at];
}

void sfz_files(prismo_font *f) {
    job *j = &f->j;
    sfz *s = f->sfz;
    table seen = {0};
    words w = {0};
    for (int i = 0; i < s->text_count; i++)
        if (!(*table_put(j, &seen, s->texts[i], strlen(s->texts[i]), 0))++) add_file(f, s->texts[i]);
    table names = {0};
    for (int i = 0; i < s->count; i++) {
        words_of(j, &w, &s->regions[i]);
        const char *name = word(&w, "sample");
        if (!name) continue;
        const char *whole = joined(j, s->regions[i].folder, name);
        if ((*table_put(j, &names, whole, strlen(whole), 0))++) continue;
        char *path = beside_find(&s->here, whole);
        if (path && !(*table_put(j, &seen, path, strlen(path), 0))++) add_file(f, path);
    }
}

/* ---- groups that cut each other off ------------------------------------------------------------- */

/* The sampler has them cut each other both ways, so any that has to do with another is one with it. */
typedef struct groups {
    table same;
    table cut; /* those that something's cut off by: the rest are only ways of naming regions */
} groups;

static int group_of(const groups *g, int x) {
    for (const int *next; (next = table_find(&g->same, &x, sizeof x)) && *next != x;) x = *next;
    return x;
}
static int join(job *j, groups *g, int a, int b) {
    a = group_of(g, a), b = group_of(g, b);
    if (a != b) *table_put(j, &g->same, &a, sizeof a, b) = b;
    return b;
}

/* ---- a region as a place ------------------------------------------------------------------------- */

/* A side that fades in from one place to another begins at the first and takes till the second. */
typedef struct edge {
    int is;
    float at;
} edge;
static void fade(edge in_a, edge in_b, edge out_a, edge out_b, float *lo, float *hi, float *over_lo, float *over_hi) {
    if (in_a.is && in_b.is && in_b.at > in_a.at && in_b.at > *lo) *lo = fmaxf(*lo, in_a.at), *over_lo = in_b.at - *lo;
    if (out_a.is && out_b.is && out_b.at > out_a.at && out_a.at < *hi) *hi = fminf(*hi, out_b.at), *over_hi = *hi - out_a.at;
}
static edge key_edge(const words *w, const char *name, int up) {
    const char *s = word(w, name);
    int k = 0;
    const int is = s && key(s, &k);
    return (edge){is, (float)(k + up)};
}
static edge hit_edge(const words *w, const char *name) {
    const char *s = word(w, name);
    float v = 0.f;
    const int is = s && number(s, &v);
    return (edge){is, v / 127.f};
}

/* The keys and the strengths it's on. 0 if it's on none. */
/* (`first` is its lowest key, whatever it fades in over.) */
static int span(const words *w, prismo_sampler_zone *z, int up, int by_pedal, int *first) {
    int one = 0;
    const int has_one = word(w, "key") && key(word(w, "key"), &one);
    int lo = word_key(w, "lokey", has_one ? one : 0), hi = word_key(w, "hikey", has_one ? one : 127);
    if (by_pedal) lo = 0, hi = 127; /* (a pedal's noise is often put on no key at all) */
    if (hi < 0 || lo > hi) return 0;
    lo = maxi(clampi(lo, -1000, 1000) + up, 0), hi = mini(clampi(hi, -1000, 1000) + up, 127);
    const int soft = to_int(word_number(w, "lovel", 0.f)), hard = to_int(word_number(w, "hivel", 127.f));
    if (lo > hi || soft > hard) return 0;
    *first = lo;
    z->key_lo = (float)lo, z->key_hi = (float)hi;
    strengths(soft, hard, &z->vel_lo, &z->vel_hi);
    fade(key_edge(w, "xfin_lokey", up), key_edge(w, "xfin_hikey", up), key_edge(w, "xfout_lokey", up), key_edge(w, "xfout_hikey", up),
         &z->key_lo, &z->key_hi, &z->key_fade_lo, &z->key_fade_hi);
    fade(hit_edge(w, "xfin_lovel"), hit_edge(w, "xfin_hivel"), hit_edge(w, "xfout_lovel"), hit_edge(w, "xfout_hivel"), &z->vel_lo,
         &z->vel_hi, &z->vel_fade_lo, &z->vel_fade_hi);
    return z->key_lo <= z->key_hi && z->vel_lo <= z->vel_hi;
}

static void pitch_and_level(const words *w, prismo_sampler_zone *z, int up, const own *o) {
    const char *centre = word(w, "pitch_keycenter");
    int k;
    float root = 60.f;
    if (centre && !strcmp(centre, "sample"))
        root = o->has_root ? o->root : 60.f;
    else if (centre)
        root = key(centre, &k) ? (float)k : 60.f;
    else
        root = (float)word_key(w, "key", 60);
    z->root = root + (float)up;
    z->key_track = word_number(w, "pitch_keytrack", 100.f) / 100.f;
    z->tune = word_number(w, "transpose", 0.f) + word_number(w, "tune", 0.f) / 100.f;
    z->gain_db = word_number(w, "volume", 0.f) + word_number(w, "group_volume", 0.f) + word_number(w, "master_volume", 0.f) +
                 word_number(w, "global_volume", 0.f);
    const float times = fmaxf(word_number(w, "amplitude", 100.f), 0.f) / 100.f;
    z->gain_db = clampf(z->gain_db + 20.f * log10f(fmaxf(times, 1e-6f)), -96.f, 24.f);
    z->pan = clampf(word_number(w, "pan", 0.f) / 100.f, -1.f, 1.f);
}

static int frame(const words *w, const char *name, int plain) {
    const char *s = word(w, name);
    double x;
    return s && whole_number(s, &x) ? (int)fmin(fmax(x, 0), 2e9) : plain;
}

static void part_played(const words *w, prismo_sampler_zone *z, const own *o, int by_pedal) {
    const char *trigger = word(w, "trigger"), *mode = word(w, "loop_mode"), *type = word(w, "loop_type");
    const int let_go = !by_pedal && trigger && begins_with(trigger, "release");
    z->start = frame(w, "offset", 0);
    z->end = frame(w, "end", -1) + 1;
    z->loop_start = frame(w, "loop_start", o->first);
    z->loop_end = frame(w, "loop_end", o->goes_round ? o->last : -1) + 1;
    if (!mode) mode = o->goes_round ? "loop_continuous" : "no_loop";
    z->loop_mode = PRISMO_SAMPLER_LOOP_OFF;
    if (let_go || by_pedal) {
        /* Nothing would ever stop it. */
    } else if (!strcmp(mode, "loop_continuous"))
        z->loop_mode = type && !strcmp(type, "alternate") ? PRISMO_SAMPLER_LOOP_PINGPONG : PRISMO_SAMPLER_LOOP_FORWARD;
    else if (!strcmp(mode, "loop_sustain"))
        z->loop_mode = PRISMO_SAMPLER_LOOP_SUSTAIN;
    z->one_shot = by_pedal || !strcmp(mode, "one_shot");
    if (by_pedal) z->trigger = PRISMO_SAMPLER_TRIGGER_CONTROL;
    if (let_go) z->trigger = PRISMO_SAMPLER_TRIGGER_RELEASE, z->release_decay_db = fmaxf(word_number(w, "rt_decay", 0.f), 0.f);
}

static int group_word(const words *w, const char *name) { return to_int(word_number(w, name, 0.f)); }

static void turns_and_groups(job *j, const words *w, prismo_sampler_zone *z, int first, groups *g) {
    /* Turns: each key's are its own, or two held together would always get the same ones. */
    const int turns = to_int(word_number(w, "seq_length", 1.f));
    if (turns > 1) {
        z->rr_group = 1 + first % 127 + 127 * (turns % 2);
        z->rr_slot = clampi(to_int(word_number(w, "seq_position", 1.f)), 1, turns);
    } else if (word(w, "lorand") || word(w, "hirand")) {
        z->rr_group = 1 + first % 127;
        z->rr_slot = 1 + (int)(clampf(word_number(w, "lorand", 0.f), 0.f, 1.f) * 1000.f);
    }
    const int by = group_word(w, "off_by"), group = group_word(w, "group");
    if (by) *table_put(j, &g->cut, &by, sizeof by, 1) = 1;
    z->choke_group = by && group ? join(j, g, group, by) : by ? by : group;
}

static env read_env(const words *w) {
    env e, plain;
    env_init(&plain);
#define SECONDS(name) clampf(word_number(w, name, 0.f), 0.f, 100.f)
#define PART(name) clampf(word_number(w, name, 100.f) / 100.f, 0.f, 1.f)
    const char *type = word(w, "fil_type");
    const float filter = !type || begins_with(type, "lpf") ? LOW_PASS
                         : begins_with(type, "hpf")        ? HIGH_PASS
                         : begins_with(type, "bpf")        ? BAND_PASS
                         : begins_with(type, "brf")        ? NOTCH
                                                           : NO_FILTER;
    /* How hard a key's hit adds to it from the bottom, where the sampler takes away from the top. */
    const float by_hit = word_number(w, "fil_veltrack", 0.f) / 1200.f;
    const float cutoff = word_number(w, "cutoff", OPEN) * exp2f(clampf(by_hit, 0.f, 10.f));
    e = plain;
    e.delay = SECONDS("delay") + SECONDS("ampeg_delay");
    e.attack = fmaxf(SECONDS("ampeg_attack"), 0.001f);
    e.hold = SECONDS("ampeg_hold");
    e.decay = fmaxf(SECONDS("ampeg_decay"), 0.001f);
    e.sustain = PART("ampeg_sustain");
    e.release = fmaxf(SECONDS("ampeg_release"), plain.release);
    e.vel_amp = PART("amp_veltrack");
    e.resonance = resonance(word_number(w, "resonance", 0.f));
    e.sweep_attack = fmaxf(SECONDS("fileg_delay") + SECONDS("fileg_attack"), 0.001f);
    e.sweep_decay = fmaxf(SECONDS("fileg_hold") + SECONDS("fileg_decay"), 0.001f);
    e.sweep_sustain = PART("fileg_sustain");
    e.sweep_release = fmaxf(SECONDS("fileg_release"), plain.sweep_release);
    if (filter > 0.f && word_number(w, "cutoff", 0.f) > 0.f) {
        e.filter = filter;
        e.cutoff = clampf(cutoff, 20.f, OPEN);
        e.vel_cutoff = fmaxf(by_hit, 0.f);
        e.key_track = clampf(word_number(w, "fil_keytrack", 0.f) / 100.f, 0.f, 1.f);
        e.sweep = clampf(word_number(w, "fileg_depth", 0.f) / 1200.f, -8.f, 8.f);
    }
#undef SECONDS
#undef PART
    return e;
}

static int sfz_place(job *j, const words *w, int up, const own *o, groups *g, place *to) {
    prismo_sampler_zone *z = &to->p.zone;
    const int by_pedal = is_by_pedal(w);
    plain_zone(z);
    int first;
    if (!span(w, z, up, by_pedal, &first)) return 0;
    pitch_and_level(w, z, up, o);
    part_played(w, z, o, by_pedal);
    turns_and_groups(j, w, z, first, g);
    to->p.loop_fade = fmaxf(word_number(w, "loop_crossfade", 0.f), 0.f);
    to->e = read_env(w);
    routes r = {.count = 0};
    moves_of(w, &to->e, &to->p.motion, &r);
    const float by_hit = word_number(w, "fil_veltrack", 0.f) / 1200.f;
    if (by_hit < 0.f) add_route(&r, PRISMO_SAMPLER_FROM_VELOCITY, PRISMO_SAMPLER_TO_CUTOFF, fmaxf(by_hit, -10.f));
    if (to->e.filter == NO_FILTER) {
        int n = 0;
        for (int i = 0; i < r.count; i++)
            if (!route_filters(&r.all[i])) r.all[n++] = r.all[i];
        r.count = n;
    }
    keep_routes(j, to, &r);
    return 1;
}

void sfz_read(prismo_font *f, prismo_font_sound *x, const char *id) {
    job *j = &x->j;
    const sfz *s = f->sfz;
    double asked;
    int switched = whole_number(id, &asked), at = switched ? (int)clampf((float)asked, -1e6f, 1e6f) : 0;
    if (!switched) {
        way *all;
        if (ways_of(j, s, &all)) switched = 1, at = all[0].key;
    }
    finder here = {0};
    beside_init(&here.here, j, f->path);
    groups g = {{0}, {0}};
    words w = {0};
    for (int i = 0; i < s->count; i++) {
        const region *r = &s->regions[i];
        words_of(j, &w, r);
        int k;
        const char *last = word(&w, "sw_last"), *name = word(&w, "sample");
        if (!is_played(&w) || (last && key(last, &k) && !(switched && k == at))) continue;
        if (!name || !*name || !strcmp(name, "*silence")) continue;
        found *there = find(j, &here, r, name);
        if (!there) {
            x->missing++;
            continue;
        }
        place p = {0};
        if (!sfz_place(j, &w, r->up, &there->own, &g, &p)) continue;
        if (there->source < 0) {
            source *to = add_source(x);
            there->source = x->source_count - 1;
            to->s.path = there->path;
        }
        p.p.source = there->source;
        x->by_chance |= word(&w, "lorand") || word(&w, "hirand");
        *add_place(x) = p;
    }
    /* Once all have been read: the group to cut, or none. */
    table cut = {0};
    for (int i = 0; i < g.cut.room; i++) {
        /* (Every group that's one with one of these.) */
        const int *which = table_key(&g.cut, i);
        if (!which) continue;
        const int root = group_of(&g, *which);
        table_put(j, &cut, &root, sizeof root, 1);
    }
    for (int i = 0; i < x->place_count; i++) {
        int *group = &x->places[i].p.zone.choke_group;
        *group = group_of(&g, *group);
        if (!table_find(&cut, group, sizeof *group)) *group = 0;
    }
    for (int i = 0; i < s->knob_count; i++) add_knob(x, s->knobs[i].cc, s->knobs[i].at);
}
