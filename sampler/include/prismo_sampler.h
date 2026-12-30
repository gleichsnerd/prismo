/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* prismo_sampler.h -- Prismo Sampler, a multisampling instrument in portable C.
 *
 * Samples are mono or stereo audio. Zones place them on the keyboard: a key
 * range and a velocity range (with crossfades at the edges), a root pitch,
 * where to start and stop, how to loop, and which round robin or choke group
 * they belong to. One note can play several zones at once (layers).
 *
 *     prismo_sampler *s = prismo_sampler_new(48000.f, 512);
 *     int piano = prismo_sampler_add_sample(s, audio, frames, 2, 44100.f);
 *     prismo_sampler_zone z;
 *     prismo_sampler_zone_init(&z, piano);   // every key, every velocity
 *     z.root = 60;
 *     prismo_sampler_add_zone(s, &z);
 *     prismo_sampler_note_on(s, 64, 0.8f);
 *     prismo_sampler_render(s, buffer, 512);  // stereo, interleaved, float
 *     prismo_sampler_free(s);
 *
 * Threading: like Prismo Engine, call everything from one thread. The
 * functions that add samples allocate (and build the sample's band-limited
 * copies); call them between renders, not inside a real-time callback.
 * Rendering never allocates and never waits.
 *
 * Audio is 32-bit float, stereo, interleaved (L R L R ...).
 */
#ifndef PRISMO_SAMPLER_H
#define PRISMO_SAMPLER_H

#ifdef __cplusplus
extern "C" {
#endif

#define PRISMO_SAMPLER_VERSION_MAJOR 0
#define PRISMO_SAMPLER_VERSION_MINOR 3
#define PRISMO_SAMPLER_VERSION_PATCH 0

#if defined(_WIN32) && defined(PRISMO_SAMPLER_SHARED)
#define PRISMO_SAMPLER_API __declspec(dllexport)
#elif defined(__GNUC__) && defined(PRISMO_SAMPLER_SHARED)
#define PRISMO_SAMPLER_API __attribute__((visibility("default")))
#else
#define PRISMO_SAMPLER_API
#endif

typedef struct prismo_sampler prismo_sampler;

#define PRISMO_SAMPLER_MAX_SAMPLES 4096
#define PRISMO_SAMPLER_MAX_ZONES 4096
#define PRISMO_SAMPLER_MAX_VOICES 256

/* ---- lifetime -------------------------------------------------------------- */

/* A new sampler at `sample_rate`. `max_block` sizes its scratch buffers; render
 * calls may ask for any number of frames (longer ones are split internally).
 * NULL if either is not positive or memory runs out. */
PRISMO_SAMPLER_API prismo_sampler *prismo_sampler_new(float sample_rate, int max_block);
PRISMO_SAMPLER_API void prismo_sampler_free(prismo_sampler *s);
/* Silence every voice and clear filters, glide and round robin positions. Keeps
 * samples, zones and parameters. */
PRISMO_SAMPLER_API void prismo_sampler_reset(prismo_sampler *s);
PRISMO_SAMPLER_API const char *prismo_sampler_version(void);

/* ---- samples --------------------------------------------------------------- */

/* Copy `frames` frames of audio, mono (channels 1) or stereo interleaved
 * (channels 2), recorded at `sample_rate` (0: the sampler's). Returns the
 * sample's id (0, 1, 2 ...) or -1. */
PRISMO_SAMPLER_API int prismo_sampler_add_sample(prismo_sampler *s, const float *audio, int frames, int channels,
                                                 float sample_rate);

/* Play another sampler's samples (those in memory) without a copy of them: they're added after
 * this one's own, in order. Returns the id of the first, or -1. `from` has to outlast this one,
 * or this one's prismo_sampler_clear, with its samples as they are; neither changes them, so the
 * two may be on different threads. For many players of one big instrument. */
PRISMO_SAMPLER_API int prismo_sampler_share_samples(prismo_sampler *s, const prismo_sampler *from);

/* Long samples can stay on disk. The host keeps a few blocks of each stream in
 * memory and hands them over as asked, on the audio thread, so `block` must
 * never wait: return NULL for a block not in yet (it plays as silence) and
 * fetch it, and the ones after it, for next time. A pointer `block` returns
 * must stay good until the render call it was asked in returns. The same shape
 * as Prismo Engine's prismo_streams. */
typedef struct prismo_sampler_streams {
    int block_frames; /* frames in each block */
    void *user;       /* passed back to the functions below */
    const float *(*block)(void *user, int stream, int block);
    int (*frames)(void *user, int stream); /* a stream's length in frames; 0 if it is gone */
} prismo_sampler_streams;
/* Where streams are read from (copied); NULL for none. Set it before adding
 * any streamed sample, and never while rendering. */
PRISMO_SAMPLER_API int prismo_sampler_set_streams(prismo_sampler *s, const prismo_sampler_streams *streams);
/* A sample read from mono streams: `left`, and `right` for a stereo sample
 * (-1 for mono). Streamed samples have no band-limited copies, so pitching
 * them up more than an octave aliases more than samples held in memory. */
PRISMO_SAMPLER_API int prismo_sampler_add_sample_stream(prismo_sampler *s, int left, int right, float sample_rate);

PRISMO_SAMPLER_API int prismo_sampler_sample_count(const prismo_sampler *s);
/* A sample's length in frames, or 0 for an id that isn't one. */
PRISMO_SAMPLER_API int prismo_sampler_sample_frames(const prismo_sampler *s, int sample);

/* ---- zones ----------------------------------------------------------------- */

enum {
    PRISMO_SAMPLER_LOOP_OFF = 0,      /* play start to end once */
    PRISMO_SAMPLER_LOOP_FORWARD = 1,  /* loop start..end, for as long as the voice lasts */
    PRISMO_SAMPLER_LOOP_PINGPONG = 2, /* back and forth between the loop points */
    PRISMO_SAMPLER_LOOP_SUSTAIN = 3   /* loop forward while the key is held, then play on to the end */
};
enum {
    PRISMO_SAMPLER_TRIGGER_ATTACK = 0, /* plays on note on */
    PRISMO_SAMPLER_TRIGGER_RELEASE = 1, /* plays on note off: key-up noises, release tails */
    PRISMO_SAMPLER_TRIGGER_CONTROL = 2  /* plays as a controller comes to where the zone plays (see routes): a pedal's thump */
};

typedef struct prismo_sampler_zone {
    int sample;                 /* which sample it plays */
    float root;                 /* the MIDI note the sample sounds at its own speed */
    float tune;                 /* semitones added to its pitch (fractions for cents) */
    float key_track;            /* 1: pitch follows the key; 0: every key plays at the root */
    float key_lo, key_hi;       /* the keys it plays, inclusive */
    float vel_lo, vel_hi;       /* the velocities it plays, 0..1, inclusive */
    float key_fade_lo, key_fade_hi; /* keys over which it fades in at key_lo, out at key_hi (0: hard edge) */
    float vel_fade_lo, vel_fade_hi; /* velocity over which it fades in and out (equal power) */
    float gain_db;              /* its level */
    float pan;                  /* -1 left .. 1 right */
    int start, end;             /* frames of the sample it plays; end 0: to the end */
    int loop_mode;              /* PRISMO_SAMPLER_LOOP_* */
    int loop_start, loop_end;   /* loop points in frames (loop_end 0: the zone's end) */
    int loop_fade;              /* frames crossfaded into the loop start before the loop end */
    int trigger;                /* PRISMO_SAMPLER_TRIGGER_* */
    float release_decay_db;     /* release triggers: dB quieter for each second the key was held */
    int one_shot;               /* nonzero: note off doesn't release it; it plays to its end */
    int rr_group;               /* round robin group (0: none); zones sharing one take turns */
    int rr_slot;                /* this zone's turn in its group: 1, 2, 3 ... */
    int choke_group;            /* 0: none; a new voice cuts the others in its group (hi-hats) */
} prismo_sampler_zone;

/* Fill `z` with defaults for `sample`: every key and velocity, root 60, the
 * whole sample, no loop, attack trigger, full level, centre. */
PRISMO_SAMPLER_API void prismo_sampler_zone_init(prismo_sampler_zone *z, int sample);
/* Add a zone (copied). Returns its index, or -1 if it is invalid or there is no room. */
PRISMO_SAMPLER_API int prismo_sampler_add_zone(prismo_sampler *s, const prismo_sampler_zone *z);
/* Change a zone. Voices already playing it pick up the new loop points and level. */
PRISMO_SAMPLER_API int prismo_sampler_set_zone(prismo_sampler *s, int index, const prismo_sampler_zone *z);
PRISMO_SAMPLER_API int prismo_sampler_get_zone(const prismo_sampler *s, int index, prismo_sampler_zone *z);
PRISMO_SAMPLER_API int prismo_sampler_zone_count(const prismo_sampler *s);

/* How a zone's envelopes and filter differ from the instrument's own (the parameters below), for
 * instruments whose zones each have theirs: SoundFonts, SFZ. The parameters still turn all of them
 * together. */
typedef struct prismo_sampler_shape {
    float delay;                       /* seconds before it begins */
    float amp_attack, amp_hold;        /* seconds more than amp_attack and amp_hold (or less) */
    float amp_decay, amp_release;      /* times as long as amp_decay and amp_release */
    float amp_sustain;                 /* added to amp_sustain */
    float vel_amp;                     /* added to vel_amp */
    float cutoff;                      /* octaves over cutoff */
    float resonance;                   /* added to resonance */
    float fenv_amount;                 /* octaves added to fenv_amount */
    float fenv_attack;                 /* seconds more than fenv_attack */
    float fenv_decay, fenv_release;    /* times as long as fenv_decay and fenv_release */
    float fenv_sustain;                /* added to fenv_sustain */
} prismo_sampler_shape;
/* Fill `p` with no difference at all, which is what a zone has until it's given another. */
PRISMO_SAMPLER_API void prismo_sampler_shape_init(prismo_sampler_shape *p);
/* Give a zone its shape (copied), for the notes after this. It keeps it through
 * prismo_sampler_set_zone. Returns 0, or -1 if there's no such zone or a number isn't one. */
PRISMO_SAMPLER_API int prismo_sampler_shape_zone(prismo_sampler *s, int index, const prismo_sampler_shape *p);

/* ---- what moves by itself, and what a wheel or a pedal moves --------------- */

enum { PRISMO_SAMPLER_WAVE_SINE = 0, PRISMO_SAMPLER_WAVE_TRIANGLE, PRISMO_SAMPLER_WAVE_SQUARE, PRISMO_SAMPLER_WAVE_SAW };
#define PRISMO_SAMPLER_LFOS 3
/* A wave each note starts from the beginning of. */
typedef struct prismo_sampler_lfo {
    int wave;          /* PRISMO_SAMPLER_WAVE_* */
    float delay, fade; /* seconds before it begins, and that it takes to come in */
    float rate;        /* times a second */
    float pitch;       /* semitones each way: vibrato */
    float level;       /* dB each way: tremolo */
    float cutoff;      /* octaves each way */
} prismo_sampler_lfo;
typedef struct prismo_sampler_motion {
    prismo_sampler_lfo lfo[PRISMO_SAMPLER_LFOS];
    float penv_amount; /* semitones an envelope of its own moves the pitch, and that envelope */
    float penv_delay, penv_attack, penv_hold, penv_decay, penv_sustain, penv_release;
} prismo_sampler_motion;
/* Fill `m` with stillness, which is what a zone has until it's given some. */
PRISMO_SAMPLER_API void prismo_sampler_motion_init(prismo_sampler_motion *m);
/* Give a zone its motion (copied), for the notes after this. Returns 0, or -1. */
PRISMO_SAMPLER_API int prismo_sampler_move_zone(prismo_sampler *s, int index, const prismo_sampler_motion *m);

enum { /* what a route comes from: a MIDI controller by its number, 0 to 127, or one of these */
    PRISMO_SAMPLER_FROM_PRESSURE = 128,
    PRISMO_SAMPLER_FROM_VELOCITY, /* of the note */
    PRISMO_SAMPLER_FROM_KEY,      /* 0..1 from key 0 to key 127 */
    PRISMO_SAMPLER_FROM_NOTHING,  /* always 1 */
    PRISMO_SAMPLER_FROMS
};
enum { /* how it gets from 0 to 1 */
    PRISMO_SAMPLER_CURVE_LINEAR = 0,
    PRISMO_SAMPLER_CURVE_CONCAVE, /* slow, then fast: a loudness in dB, as SoundFont has it */
    PRISMO_SAMPLER_CURVE_CONVEX,  /* fast, then slow */
    PRISMO_SAMPLER_CURVE_SWITCH,  /* 0 below half way, 1 from there */
    PRISMO_SAMPLER_CURVE_POWER,   /* a square root: two that cross over stay as loud */
    PRISMO_SAMPLER_CURVE_SQUARE
};
enum { /* where a route goes */
    PRISMO_SAMPLER_TO_PITCH = 0, /* semitones */
    PRISMO_SAMPLER_TO_LEVEL,     /* dB */
    PRISMO_SAMPLER_TO_PAN,       /* -1..1 */
    PRISMO_SAMPLER_TO_CUTOFF,    /* octaves */
    PRISMO_SAMPLER_TO_RESONANCE,
    PRISMO_SAMPLER_TO_FENV,      /* octaves of fenv_amount */
    PRISMO_SAMPLER_TO_PENV,      /* semitones of penv_amount */
    PRISMO_SAMPLER_TO_LFO_PITCH, /* the first LFO's pitch; the second's and third's are the next two. And so on: */
    PRISMO_SAMPLER_TO_LFO_LEVEL = PRISMO_SAMPLER_TO_LFO_PITCH + PRISMO_SAMPLER_LFOS,
    PRISMO_SAMPLER_TO_LFO_CUTOFF = PRISMO_SAMPLER_TO_LFO_LEVEL + PRISMO_SAMPLER_LFOS,
    PRISMO_SAMPLER_TO_LFO_RATE = PRISMO_SAMPLER_TO_LFO_CUTOFF + PRISMO_SAMPLER_LFOS, /* added to it */
    /* doublings of a time, as it is when the note begins */
    PRISMO_SAMPLER_TO_ATTACK = PRISMO_SAMPLER_TO_LFO_RATE + PRISMO_SAMPLER_LFOS,
    PRISMO_SAMPLER_TO_HOLD,
    PRISMO_SAMPLER_TO_DECAY,
    PRISMO_SAMPLER_TO_RELEASE,
    PRISMO_SAMPLER_TO_FENV_ATTACK,
    PRISMO_SAMPLER_TO_FENV_DECAY,
    PRISMO_SAMPLER_TO_FENV_RELEASE,
    PRISMO_SAMPLER_TO_GAIN,      /* times the level, not added to it: 0 is silence */
    PRISMO_SAMPLER_TO_PLAYS,     /* the zone's only played while `from` is between lo and hi */
    PRISMO_SAMPLER_TOS
};
typedef struct prismo_sampler_route {
    int from, to, curve;
    float lo, hi;  /* where along `from`, 0..1, it's 0 and where it's 1; lo over hi turns it about */
    int both_ways; /* nonzero: -1..1 rather than 0..1 */
    int by;        /* another `from` its amount is multiplied by, or PRISMO_SAMPLER_FROM_NOTHING */
    float amount;  /* how far it goes */
} prismo_sampler_route;
#define PRISMO_SAMPLER_MAX_ROUTES 64
/* Give a zone its routes (copied), in place of any it had. Not while rendering. Returns 0, or -1. */
PRISMO_SAMPLER_API int prismo_sampler_route_zone(prismo_sampler *s, int index, const prismo_sampler_route *routes, int count);
/* Move a controller, 0..1: a MIDI one or PRISMO_SAMPLER_FROM_PRESSURE. The notes that are sounding go with it,
 * over a few milliseconds. The volume and expression pedals (7 and 11) begin at 1, the balance (8 and 10) in the middle, the
 * rest at 0; prismo_sampler_reset leaves them where they are. */
PRISMO_SAMPLER_API void prismo_sampler_control(prismo_sampler *s, int from, float value);

/* Remove every zone and sample and silence every voice. */
PRISMO_SAMPLER_API void prismo_sampler_clear(prismo_sampler *s);

/* ---- parameters ------------------------------------------------------------ */

typedef struct prismo_sampler_param {
    const char *id;       /* stable, for patches: "amp_attack" */
    const char *label;    /* for people: "Attack" */
    const char *unit;     /* "s", "Hz", "dB", "st", "%" or "" */
    float min, max, def;
    int choices;          /* >0: a list of named choices, value 0 .. choices-1 */
    const char *const *choice_names;
} prismo_sampler_param;

PRISMO_SAMPLER_API int prismo_sampler_param_count(void);
PRISMO_SAMPLER_API const prismo_sampler_param *prismo_sampler_param_info(int index);
PRISMO_SAMPLER_API int prismo_sampler_param_find(const char *id);
/* Set a value (clamped; NaN ignored). Level, pan, pitch and filter controls glide
 * to it over a few milliseconds. */
PRISMO_SAMPLER_API void prismo_sampler_set(prismo_sampler *s, int index, float value);
PRISMO_SAMPLER_API int prismo_sampler_set_by_id(prismo_sampler *s, const char *id, float value);
PRISMO_SAMPLER_API float prismo_sampler_get(const prismo_sampler *s, int index);
PRISMO_SAMPLER_API void prismo_sampler_defaults(prismo_sampler *s);

/* ---- playing --------------------------------------------------------------- */

PRISMO_SAMPLER_API void prismo_sampler_note_on(prismo_sampler *s, int note, float velocity);
PRISMO_SAMPLER_API void prismo_sampler_note_off(prismo_sampler *s, int note);
/* Release every voice (with its release), or cut them all at once. */
PRISMO_SAMPLER_API void prismo_sampler_all_notes_off(prismo_sampler *s);
PRISMO_SAMPLER_API void prismo_sampler_all_sound_off(prismo_sampler *s);
/* Fade every voice out over 5 ms: a choke from outside, or a stop without a click. */
PRISMO_SAMPLER_API void prismo_sampler_cut(prismo_sampler *s);
/* The sustain pedal: while down, released keys keep sounding. */
PRISMO_SAMPLER_API void prismo_sampler_sustain(prismo_sampler *s, int down);
/* Pitch bend in semitones (the host scales its bend range). */
PRISMO_SAMPLER_API void prismo_sampler_pitch_bend(prismo_sampler *s, float semitones);
/* Microtuning: how far `note` sits from equal temperament, in semitones
 * (note < 0 puts every key back). */
PRISMO_SAMPLER_API void prismo_sampler_tune(prismo_sampler *s, int note, float semitones);

/* Render `frames` frames, replacing what is in `out` / adding to it. */
PRISMO_SAMPLER_API void prismo_sampler_render(prismo_sampler *s, float *out, int frames);
PRISMO_SAMPLER_API void prismo_sampler_render_add(prismo_sampler *s, float *out, int frames);

enum {
    PRISMO_SAMPLER_READ_VOICES = 0,    /* voices sounding now */
    PRISMO_SAMPLER_READ_LAST_ZONE = 1, /* the zone the newest voice plays (-1: none yet) */
    PRISMO_SAMPLER_READ_PEAK = 2,      /* the loudest sample of the last render */
    PRISMO_SAMPLER_READ_STARVED = 3    /* stream blocks that were not in when asked, since the last reset */
};
PRISMO_SAMPLER_API float prismo_sampler_readout(const prismo_sampler *s, int what);
/* The zones sounding now, one entry per voice (a zone twice if two voices play it), for a
 * zone map that lights up. Writes at most `cap` and returns how many it wrote. */
PRISMO_SAMPLER_API int prismo_sampler_voice_zones(const prismo_sampler *s, int *zones, int cap);

#ifdef __cplusplus
}
#endif
#endif
