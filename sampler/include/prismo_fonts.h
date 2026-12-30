/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* prismo_fonts.h -- instruments other programs made, for Prismo Sampler: SoundFonts (.sf2, .sf3), and .sfz
 * files with the recordings beside them. Either is read as places on the keyboard, each with a recording, an
 * envelope, a filter, and what moves it.
 *
 *     char why[200];
 *     prismo_font *f = prismo_font_open("Piano.sf2", why, sizeof why);
 *     for (int i = 0; i < prismo_font_count(f); i++) puts(prismo_font_name(f, i));
 *     prismo_font_sound *x = prismo_font_read(f, prismo_font_id(f, 0), why, sizeof why);
 *     // read each of its recordings (prismo_font_source_at), and add it to a sampler
 *     prismo_font_give(x, sampler, samples, rates);
 *     // and set the sampler's parameters: prismo_font_value_id, prismo_font_value
 *     prismo_font_sound_free(x);
 *     prismo_font_close(f);
 *
 * What a recording's packed with (FLAC, MP3, Ogg Vorbis) is for the host to undo: this only says where it is.
 *
 * Not read: an .sfz's effects, its equalizer and the curves it draws itself.
 *
 * Paths and names are UTF-8. A font is for one thread at a time; a sound that's been read is never changed,
 * so any number may use it. Nothing here is for the audio thread. */
#ifndef PRISMO_FONTS_H
#define PRISMO_FONTS_H

#include "prismo_sampler.h"

#ifdef __cplusplus
extern "C" {
#endif

/* ---- a file -------------------------------------------------------------- */

typedef struct prismo_font prismo_font;
/* Quick: no recording is read. NULL if it can't be, and `why` (of `size` bytes) says so in plain words. */
PRISMO_SAMPLER_API prismo_font *prismo_font_open(const char *path, char *why, int size);
PRISMO_SAMPLER_API void prismo_font_close(prismo_font *f);
/* The sounds in it. An id is "bank:program" in a SoundFont, and in an .sfz with several ways of playing the
 * key that switches to it; no two have the same name. */
PRISMO_SAMPLER_API int prismo_font_count(const prismo_font *f);
PRISMO_SAMPLER_API const char *prismo_font_id(const prismo_font *f, int i);
PRISMO_SAMPLER_API const char *prismo_font_name(const prismo_font *f, int i);
/* Every file it needs: itself, and for an .sfz those it names that are there. */
PRISMO_SAMPLER_API int prismo_font_file_count(prismo_font *f);
PRISMO_SAMPLER_API const char *prismo_font_file(const prismo_font *f, int i);

/* ---- one of its sounds --------------------------------------------------- */

typedef struct prismo_font_sound prismo_font_sound;
/* It has all it needs of the font, which can be closed. */
PRISMO_SAMPLER_API prismo_font_sound *prismo_font_read(prismo_font *f, const char *id, char *why, int size);
PRISMO_SAMPLER_API void prismo_font_sound_free(prismo_font_sound *x);

/* A recording. */
typedef struct prismo_font_source {
    const char *path;  /* a file of its own; or NULL: it's inside the SoundFont, and the rest says how */
    int packed;        /* nonzero: that many bytes of Ogg Vorbis (prismo_font_packed); 0: prismo_font_audio */
    int channels;
    int frames;
    float rate;
} prismo_font_source;
PRISMO_SAMPLER_API int prismo_font_source_count(const prismo_font_sound *x);
PRISMO_SAMPLER_API const prismo_font_source *prismo_font_source_at(const prismo_font_sound *x, int i);
/* One that's inside, as `frames` frames of `channels`, interleaved. Returns 0, or -1 if it can't be read. */
PRISMO_SAMPLER_API int prismo_font_audio(const prismo_font_sound *x, int i, float *out);
/* One that's packed, as it lies. */
PRISMO_SAMPLER_API int prismo_font_packed(const prismo_font_sound *x, int i, void *out);

/* Where a recording is on the keyboard, and how it's played. */
typedef struct prismo_font_place {
    int source;
    int rests;                        /* a key plays it with every controller where it begins */
    float loop_fade;                  /* seconds; the zone's own loop_fade is left at 0 */
    prismo_sampler_zone zone;         /* its `sample` is for the host */
    prismo_sampler_shape shape;       /* against the values below */
    prismo_sampler_motion motion;
    const prismo_sampler_route *routes;
    int route_count;
} prismo_font_place;
PRISMO_SAMPLER_API int prismo_font_place_count(const prismo_font_sound *x);
PRISMO_SAMPLER_API const prismo_font_place *prismo_font_place_at(const prismo_font_sound *x, int i);
/* How many are left out: their recording isn't there, or there's no room. */
PRISMO_SAMPLER_API int prismo_font_missing(const prismo_font_sound *x);

/* Where it has the sampler's parameters: those of the place nearest the middle of the keyboard. */
PRISMO_SAMPLER_API int prismo_font_value_count(const prismo_font_sound *x);
PRISMO_SAMPLER_API const char *prismo_font_value_id(const prismo_font_sound *x, int i);
PRISMO_SAMPLER_API float prismo_font_value(const prismo_font_sound *x, int i);
/* Where a controller is before it's moved, 0..1. */
PRISMO_SAMPLER_API float prismo_font_begins(const prismo_font_sound *x, int controller);
/* Whether a controller does anything of the sound's own. */
PRISMO_SAMPLER_API int prismo_font_listens(const prismo_font_sound *x, int controller);

/* Put its places in a sampler, and the controllers where they begin. samples[i] is what source i is there (-1:
 * it couldn't be read) and rates[i] how fast it was recorded. Returns how many places went in. */
PRISMO_SAMPLER_API int prismo_font_give(const prismo_font_sound *x, prismo_sampler *s, const int *samples, const float *rates);

/* ---- for other languages -------------------------------------------------- */

/* The sound as JSON, so that nobody has to know how the structures above are laid out:
 * {"missing": 0, "values": {ID: VALUE}, "sources": [{"path", "packed", "channels", "frames", "rate"}],
 *  "places": [{"source", "rests", "root", "tune", "key_track", "key_lo", "key_hi", "vel_lo", "vel_hi", "gain_db", "pan",
 *              "key_fade_lo", "key_fade_hi", "vel_fade_lo", "vel_fade_hi", "start", "end", "loop_mode", "loop_start", "loop_end", "loop_fade", "trigger", "one_shot",
 *              "rr_group", "rr_slot", "choke_group"}]}
 * It's the sound's, and gone with it. NULL if memory runs out. */
PRISMO_SAMPLER_API const char *prismo_font_json(prismo_font_sound *x);
/* The rest of a place, as numbers to be handed to prismo_font_dress and nobody else: what they are may change.
 * Returns how many; with `out` NULL, or too small for them (`most`), it only counts. */
PRISMO_SAMPLER_API int prismo_font_numbers(const prismo_font_sound *x, int place, float *out, int most);
/* Give a zone that rest, from those numbers. Returns 0, or -1 if they aren't such. */
PRISMO_SAMPLER_API int prismo_font_dress(prismo_sampler *s, int zone, const float *numbers, int count);

#ifdef __cplusplus
}
#endif
#endif
