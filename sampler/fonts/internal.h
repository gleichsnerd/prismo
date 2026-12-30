/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- shared by the reader's own files; never include it from a host.
 *
 *   fonts.c     the public calls, and what a file's places have in common
 *   give.c      a sound handed to a sampler, or to another language
 *   sf2.c       SoundFonts: their tables, and a sound's places
 *   modulators.c  what a SoundFont's wheels, pedals and velocity do
 *   text.c      an .sfz's text: remarks, #include, #define, headings
 *   sfz.c       an .sfz's regions as places
 *   moves.c     an .sfz's LFOs, and what controllers do in it
 *   beside.c    finding an .sfz's recordings
 *   memory.c    memory that's freed all at once, and tables
 *   disk.c      files and folders, on any system
 */
#ifndef PRISMO_FONTS_INTERNAL_H
#define PRISMO_FONTS_INTERNAL_H

#include "prismo_fonts.h"

#include <math.h>
#include <setjmp.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

static inline int clampi(int x, int lo, int hi) { return x < lo ? lo : x > hi ? hi : x; }
static inline float clampf(float x, float lo, float hi) { return x < lo ? lo : x > hi ? hi : x; }
static inline int mini(int a, int b) { return a < b ? a : b; }
static inline int maxi(int a, int b) { return a > b ? a : b; }

/* ---- memory.c ---- */

/* Memory for one job. Running out of it, or anything else that's wrong, goes straight back to where the job
 * was begun (attempt), so nobody on the way has to ask. */
typedef struct job {
    struct block *blocks;
    jmp_buf back;
    char why[200];
    FILE *file; /* one that's open while something's read from it */
} job;
#if defined(__GNUC__)
#define NEVER_RETURNS __attribute__((noreturn))
#else
#define NEVER_RETURNS
#endif
/* Do it. 0, or -1 if it gave up: then j->why says why. */
int attempt(job *j, void (*what)(void *), void *with);
NEVER_RETURNS void give_up(job *j, const char *why);
void job_free(job *j);
void *take(job *j, size_t size); /* zeroed */
char *take_text(job *j, const char *s, size_t len);
/* Two texts, one after the other. */
char *joined(job *j, const char *a, const char *b);
/* Room for one more in a list of `size`-byte things. */
void *grown(job *j, void *all, int count, int *room, size_t size);

/* Bytes to a number. */
typedef struct table {
    struct entry *all;
    int count, room;
} table;
int *table_find(const table *t, const void *key, size_t len);
/* The number for a key, which is `plain` if it's new. */
int *table_put(job *j, table *t, const void *key, size_t len, int plain);

/* The key in one of its `room` places, or NULL. */
const void *table_key(const table *t, int i);

/* ---- disk.c ---- */
FILE *disk_open(const char *path);
int disk_seek(FILE *f, long long at);
long long disk_size(FILE *f);
int disk_is_file(const char *path);
/* The names in a folder, by `each`. */
void disk_list(const char *folder, void (*each)(void *with, const char *name), void *with);

/* ---- a sound being read ---- */

/* A place's envelopes and filter, in the sampler's own terms. */
typedef struct env {
    float delay, attack, hold, decay, sustain, release;
    float vel_amp;
    float filter; /* as the sampler's "filter" has them; 0 for none */
    float cutoff, resonance, vel_cutoff, key_track;
    float sweep; /* octaves the filter's envelope moves it, and that envelope */
    float sweep_attack, sweep_decay, sweep_sustain, sweep_release;
} env;
enum { NO_FILTER = 0, LOW_PASS = 1, HIGH_PASS = 3, BAND_PASS = 4, NOTCH = 5 };
#define OPEN 20000.f /* where a low pass lets everything through, in Hz */
void env_init(env *e);
/* The sampler's resonance for so many decibels at the corner. */
float resonance(float db);

typedef struct place {
    prismo_font_place p;
    env e;
} place;

typedef struct source {
    prismo_font_source s;
    long long at[2]; /* where its left and its right begin in the file, in bytes */
    long long low[2]; /* and the last eight bits of each, if they're there: else -1 */
} source;

typedef struct knob {
    int cc;
    float at;
} knob;

struct prismo_font_sound {
    job j;
    char *path;
    place *places;
    int place_count, place_room;
    source *sources;
    int source_count, source_room;
    knob *knobs; /* where controllers are to begin with */
    int knob_count, knob_room;
    int by_chance; /* turns are taken by chance */
    int missing;
    struct value {
        const char *id;
        float value;
    } values[24];
    int value_count;
    const char *json;
};
place *add_place(prismo_font_sound *x);
source *add_source(prismo_font_sound *x);
void add_knob(prismo_font_sound *x, int cc, float at);

/* A plain zone, on every key. */
void plain_zone(prismo_sampler_zone *z);
/* MIDI strengths as the sampler's 0..1, meeting half way between two of them. */
void strengths(int lo, int hi, float *soft, float *hard);

/* Routes as a place is being given them. */
typedef struct routes {
    prismo_sampler_route all[PRISMO_SAMPLER_MAX_ROUTES];
    int count;
} routes;
/* All the way from 0 to 1, by so much. (With no room for more, it's one that goes nowhere.) */
prismo_sampler_route *add_route(routes *r, int from, int to, float amount);
void keep_routes(job *j, place *p, const routes *r);
/* Whether it reaches the filter. */
int route_filters(const prismo_sampler_route *r);

/* ---- a file ---- */

typedef struct choice {
    const char *id, *name;
} choice;

struct prismo_font {
    job j;
    char *path;
    choice *choices;
    int count, room;
    char **files;
    int file_count, file_room;
    struct sf2 *sf2; /* one of these */
    struct sfz *sfz;
};
void add_choice(prismo_font *f, const char *id, const char *name);
void add_file(prismo_font *f, char *path);

/* Each gives up on the job it's handed. */
void sf2_open(prismo_font *f);
void sf2_read(prismo_font *f, prismo_font_sound *x, const char *id);
void sfz_open(prismo_font *f);
void sfz_read(prismo_font *f, prismo_font_sound *x, const char *id);
void sfz_files(prismo_font *f);

/* ---- modulators.c ---- */

/* A SoundFont's modulator: what it's from, where it goes, how much, and a second one it's multiplied by. */
typedef struct modulator {
    unsigned from, to;
    int amount;
    unsigned by, bent;
} modulator;
#define MOST_MODULATORS 64
typedef struct modulators {
    modulator all[2 * MOST_MODULATORS + 8];
    int count;
} modulators;
/* One more, in place of its like. */
void modulators_add(modulators *m, modulator x);
/* What an instrument's and its preset's do. `rings` is the filter's resonance in dB, `rates` the LFOs'. Returns
 * nonzero if being hit harder makes it louder the way it plainly does, which is left to the sampler's vel_amp. */
int modulators_route(const modulators *instrument, const modulators *preset, float rings, const float rates[2], routes *to);

/* ---- beside.c ---- */

/* Finds an instrument's recordings, whatever case or slashes they were written with. */
typedef struct beside {
    job *j;
    const char *home;
    table folders;
    struct folder *all;
    int count, room;
} beside;
void beside_init(beside *b, job *j, const char *path);
/* NULL if it isn't there. */
char *beside_find(beside *b, const char *name);

/* ---- text.c ---- */

typedef struct said {
    const char *name, *value;
} said;
typedef struct level {
    said *all;
    int count, room;
} level;
enum { GLOBAL, MASTER, GROUP, REGION, LEVELS };
/* One region: all that's said of it, by whom, and where its recordings are said to be from. */
typedef struct region {
    const level *levels[LEVELS];
    const char *folder;
    int up;
} region;
typedef struct sfz {
    beside here;
    region *regions;
    int count, room;
    knob *knobs;
    int knob_count, knob_room;
    char **texts; /* the files it's written in */
    int text_count, text_room;
} sfz;
void sfz_text(job *j, sfz *s, const char *path);
/* A number at the start of a text. 0 if there's none. */
int number(const char *s, float *to);
int whole_number(const char *s, double *to);

/* What's said of a region, the nearest level's word for each, in order. */
typedef struct words {
    said *all;
    int count, room;
} words;
void words_of(job *j, words *w, const region *r);
const char *word(const words *w, const char *name);
/* The first whose name starts with this, or -1. The rest follow it. */
int words_from(const words *w, const char *start);
float word_number(const words *w, const char *name, float plain);
int begins_with(const char *s, const char *start);

/* ---- moves.c ---- */
int is_by_pedal(const words *w);
void moves_of(const words *w, const env *e, prismo_sampler_motion *m, routes *to);

#endif
