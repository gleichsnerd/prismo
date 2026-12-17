/* pocketry.h -- module ABI and engine API for handheld audio apps.
 *
 * Audio format everywhere: 32-bit float, stereo, interleaved (L R L R ...).
 * A module is either a SOURCE (adds its output into the buffer) or an
 * EFFECT (processes the buffer in place). Modules never allocate, lock or
 * make system calls inside process().
 */
#ifndef POCKETRY_H
#define POCKETRY_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define PK_ABI_VERSION 3

/* The most controls a module may have (a kit of 16 pads needs over 100). */
#define PK_MAX_PARAMS 1024

#ifndef PK_EXPORT /* a host building a module into itself may define it away */
#if defined(_WIN32)
#define PK_EXPORT __declspec(dllexport)
#else
#define PK_EXPORT __attribute__((visibility("default")))
#endif
#endif

/* ---- module ABI ------------------------------------------------------ */

enum { PK_SOURCE = 0, PK_EFFECT = 1 };

enum {
    PK_PARAM_LOG = 1,     /* UI should move through the range logarithmically */
    PK_PARAM_STEPPED = 2, /* integer steps, never smoothed by the engine */
    PK_PARAM_TOGGLE = 4   /* 0 or 1 */
};

typedef struct pk_param_info {
    const char *id;    /* stable machine name, e.g. "density" */
    const char *label; /* short UI label, e.g. "DENSITY" */
    const char *unit;  /* "ms", "Hz", "st", "" ...; a stepped control may name its steps
                        * ("OFF|ON|AUTO"), and "note" shows a note number as its name */
    float min, max, def;
    int flags;
} pk_param_info;

/* Things that happen at a moment rather than continuously: notes, mostly.
 * `note` identifies the voice as well as its pitch, so a note-off and any
 * per-note change name the note they belong to. */
enum {
    PK_EV_NOTE_ON = 1,  /* value = velocity, 0..1 */
    PK_EV_NOTE_OFF = 2, /* value = release velocity, 0..1 */
    PK_EV_ALL_OFF = 3,  /* release everything; note and value unused */
    PK_EV_BEND = 4,     /* value = semitones, applies to every voice */
    PK_EV_PRESSURE = 5, /* value = 0..1; note < 0 means every voice */
    PK_EV_NOTE_BEND = 6, /* value = semitones for the voice playing `note` only
                          * (MPE): on top of BEND; a new note starts at 0 */
    PK_EV_TUNE = 7,      /* value = how far `note` sits from equal temperament,
                          * in semitones (a tuning); note < 0 puts every key back */
    PK_EV_SLIDE = 8,     /* value = 0..1, the third MPE dimension (CC74) for
                          * `note`; modules may ignore it, the mod matrix reads it */
    PK_EV_POLYPHONY = 9  /* value = how many voices a module may use (0: all
                          * it has); voices past it are let go */
};

typedef struct pk_event {
    int type;
    int note;    /* 0..127, middle C = 60; fractional tuning: TUNE, NOTE_BEND, BEND */
    int channel; /* 0..15, for modules that care */
    float value;
} pk_event;

/* Streamed samples: long sounds kept on disk, a few blocks of them in
 * memory at a time (the host's pool, shared by every stream). A module is
 * handed a stream by load_sample (see PK_STREAM_MARK) and reads it a block
 * at a time on the audio thread with pk_reader (below): `block` never
 * waits; it returns NULL when that block isn't in yet (play silence) and
 * asks for it, and asks for the next ones whenever a reader moves on, so
 * a sound played forward is always in ahead of the head. A pointer it
 * returns is good until the end of that process() call. */
typedef struct pk_host {
    int version;      /* 1 */
    int block_frames; /* frames per block */
    void *self;
    const float *(*block)(void *self, int stream, int block);
    int (*frames)(void *self, int stream); /* a stream's length, 0 if it is gone */
} pk_host;
#define PK_STREAM_MARK -7301.f /* a load_sample buffer whose [4] is this carries no sound: [5] is a stream */

typedef struct pk_ctx {
    float sample_rate;
    int max_block; /* process() is never called with more frames than this */
    float bpm;     /* the current tempo (pk_engine_set_tempo). Keep the ctx
                    * pointer from create() and read this in process(). */
    const pk_host *host; /* NULL where there are no streams (the web) */
} pk_ctx;

/* Reading a stream one sample at a time. Call pk_reader_begin on every
 * reader at the start of each process() (it forgets the block it held:
 * the host may reuse it between calls), then pk_reader_at for each frame.
 * Missing blocks read as silence. */
typedef struct pk_reader {
    int stream, block;
    const float *p;
} pk_reader;
static inline void pk_reader_begin(pk_reader *r) { r->block = -1, r->p = 0; }
static inline float pk_reader_at(pk_reader *r, const pk_ctx *ctx, long frame) {
    if (frame < 0 || !ctx->host) return 0.f;
    const int bf = ctx->host->block_frames;
    int b = (int)(frame / bf);
    if (b != r->block) {
        r->block = b;
        r->p = ctx->host->block(ctx->host->self, r->stream, b);
    }
    return r->p ? r->p[frame - (long)b * bf] : 0.f;
}

/* Note values for anything that follows the tempo, as a stepped
 * parameter's step names (put PK_DIVISIONS in its unit) and their length
 * in beats. Step 0 is OFF: free, not synced. T = triplet, D = dotted. */
#define PK_DIVISIONS "OFF|1/32|1/16T|1/16|1/8T|1/16D|1/8|1/4T|1/8D|1/4|1/2T|1/4D|1/2|1 BAR|2 BAR|4 BAR"
#define PK_DIVISION_COUNT 16
static const float pk_division_beats[PK_DIVISION_COUNT] = {
    0.f, 0.125f, 1.f / 6.f, 0.25f, 1.f / 3.f, 0.375f, 0.5f, 2.f / 3.f,
    0.75f, 1.f, 4.f / 3.f, 1.5f, 2.f, 4.f, 8.f, 16.f};

typedef struct pk_module_desc {
    int abi;          /* must equal PK_ABI_VERSION */
    const char *id;   /* stable machine name, e.g. "grain" */
    const char *name; /* display name */
    int kind;         /* PK_SOURCE or PK_EFFECT */
    int num_params;
    const pk_param_info *params;

    void *(*create)(const pk_ctx *ctx);
    void (*destroy)(void *self);
    void (*reset)(void *self);
    /* Called from the audio thread with an already clamped, smoothed value. */
    void (*set_param)(void *self, int index, float value);
    void (*process)(void *self, float *io, int frames);

    /* Optional (may be NULL). Never called concurrently with process().
     * The module must copy the data; the caller frees it afterwards. (One
     * exception, documented in it: the tape keeps and writes the memory it
     * is given, which its owner keeps alive.) */
    int (*load_sample)(void *self, const float *mono, int frames, float sample_rate);
    /* Optional (may be NULL). Cheap read-only values for the UI, such as a
     * playhead position. May be called while process() runs. */
    float (*readout)(void *self, int what);
    /* Optional (may be NULL). Called from the audio thread between process()
     * calls, so an event lands on a 64-frame boundary (1.3 ms at 48 kHz). */
    void (*event)(void *self, const pk_event *ev);
} pk_module_desc;

/* Every module library exports this. Return NULL once index is past the end. */
PK_EXPORT const pk_module_desc *pk_module_entry(int index);

/* ---- engine API ------------------------------------------------------ */

typedef struct pk_engine pk_engine;

#define PK_SLOT_MASTER (-1) /* param 0 = output gain, 0..4 (1 = unity) */
#define PK_SLOT_ALL (-2)    /* events only: every module that takes events */

/* ---- the mixer ---------------------------------------------------------
 * Every slot belongs somewhere: one of PK_CHANNELS channels, one of
 * PK_BUSES send buses, or the master chain (pk_engine_add_to). A channel's
 * modules run in the order added, on the channel's own buffer.
 *
 * A channel or bus may have a strip (pk_engine_add_strip): a built-in
 * module, last in its chain, with the parameters below. Being a module, it
 * takes LFOs, timed changes and everything else parameters do. Its sends
 * go to the buses (post-fader); its output goes to the main mix, or to an
 * output pair of a multichannel render (pk_engine_render_multi) for an
 * external mixer. A channel without a strip goes to the main mix at unity,
 * which is how an engine with no mixer set up behaves.
 *
 * Buses run their modules (usually a delay or reverb) and their strip, then
 * go to the main mix or an output pair. The master chain processes the main
 * mix, then the master gain applies. Output pairs other than main get no
 * master gain (an external mixer sets its own levels), only the same
 * protection against overload. */
#define PK_CHANNELS 8
#define PK_BUSES 2
#define PK_WHERE_BUS(i) (16 + (i))
#define PK_WHERE_MASTER 32
#define PK_MAX_OUTPUTS 16 /* channels of a multichannel render */

enum { PK_STRIP_LEVEL, PK_STRIP_PAN, PK_STRIP_MUTE, PK_STRIP_SOLO, PK_STRIP_SEND_A, PK_STRIP_SEND_B,
       PK_STRIP_OUTPUT, PK_STRIP_EQ_LOW, PK_STRIP_EQ_MID, PK_STRIP_EQ_FREQ, PK_STRIP_EQ_HIGH,
       PK_STRIP_DUCK_FROM, PK_STRIP_DUCK, PK_STRIP_DUCK_RELEASE, PK_STRIP_PARAMS };
/* DUCK FROM: a channel (1-8, 0 off) whose sound pulls this strip down by up
 * to DUCK dB (sidechain ducking: the kick making room in the bass), coming
 * back over DUCK RELEASE ms (fully down from a key at -18 dBFS). The key is
 * that channel after its modules,
 * before its own strip. */
/* The strip's EQ, before the fader: a low shelf at 120 Hz, a bell at
 * EQ FREQ, a high shelf at 8 kHz, each +-15 dB. All at 0 dB: no EQ at all. */
/* readouts of a strip: 0, 1 = meter level left/right after the fader (peak, falling ~20 dB/s) */

/* ---- LFOs -------------------------------------------------------------
 * The engine has PK_MAX_LFOS low-frequency oscillators. Each can move one
 * parameter of one slot, or the pitch of a slot that plays notes. They are
 * set like parameters, on slot PK_SLOT_LFO(i), and are applied every 64
 * frames on top of the parameter's own (smoothed) value, which stays what
 * the user set. Depth is in the parameter's own terms: a share of its range,
 * measured logarithmically for PK_PARAM_LOG parameters, so a filter sweep
 * sounds even. For pitch, depth 1 is an octave either way. */
/* ---- the mod matrix --------------------------------------------------
 * PK_MAX_ROUTES routes, each moving one parameter (or a slot's pitch) by
 * a source times AMOUNT, on top of the LFOs, in the same terms as an LFO's
 * depth. Set like parameters on slot PK_SLOT_ROUTE(i). Sources per slot
 * (VELOCITY, KEY, PRESSURE, RANDOM, BEND: of the notes that slot was sent)
 * or the whole engine (WHEEL and the controls, the LFOs, NOTES, INPUT, MIX).
 * VELOCITY, PRESSURE, WHEEL, NOTES, INPUT, MIX and the controls go 0..1;
 * KEY, RANDOM, BEND and the LFOs -1..1 (KEY: -1 at C0, 0 at C4, 1 at C8;
 * BEND: a full 2 semitones either way). pk_engine_set_control sets the
 * controls (0: the mod wheel) from MIDI or the screen. */
#define PK_MAX_ROUTES 16
#define PK_SLOT_ROUTE(i) (-30 - (i))
#define PK_CONTROLS 8
enum { PK_ROUTE_SOURCE, PK_ROUTE_SLOT, PK_ROUTE_PARAM, PK_ROUTE_AMOUNT, PK_ROUTE_FIELDS };
enum { PK_MOD_OFF, PK_MOD_VELOCITY, PK_MOD_KEY, PK_MOD_PRESSURE, PK_MOD_RANDOM, PK_MOD_BEND, PK_MOD_WHEEL,
       PK_MOD_LFO1, PK_MOD_LFO2, PK_MOD_LFO3, PK_MOD_LFO4, PK_MOD_NOTES, PK_MOD_INPUT, PK_MOD_MIX,
       PK_MOD_CONTROL2, PK_MOD_CONTROL3, PK_MOD_CONTROL4, PK_MOD_SLIDE, PK_MOD_SOURCES };
PK_EXPORT void pk_engine_set_control(pk_engine *e, int control, float value); /* 0..1 */
PK_EXPORT float pk_engine_mod_source(pk_engine *e, int slot, int source);    /* what a route reads now */
/* CPU: the share of real time spent making sound, smoothed over about half
 * a second (1.0 = all of it: the audio would break up). A slot's own
 * process(), or with PK_LOAD_ALL the whole render, or PK_LOAD_PEAK the
 * worst whole block of the last few seconds. */
#define PK_LOAD_ALL (-1)
#define PK_LOAD_PEAK (-2)
PK_EXPORT float pk_engine_load(pk_engine *e, int slot);
/* A tuning for a slot: 128 offsets from equal temperament in semitones,
 * one per key (NULL: back to equal temperament). It reaches the module as
 * PK_EV_TUNE events at the start of the next block. Control thread. */
PK_EXPORT int pk_engine_set_tuning(pk_engine *e, int slot, const float *offsets);

#define PK_MAX_LFOS 4
#define PK_SLOT_LFO(i) (-10 - (i))
#define PK_TARGET_PITCH (-1) /* as the target parameter: the slot's pitch */

enum {
    PK_LFO_SHAPE,        /* PK_SHAPE_*, stepped */
    PK_LFO_RATE,         /* Hz, 0.01 .. 50 */
    PK_LFO_DEPTH,        /* -1 .. 1 */
    PK_LFO_TARGET_SLOT,  /* -1 (off) .. PK slot index */
    PK_LFO_TARGET_PARAM, /* PK_TARGET_PITCH or a parameter index */
    PK_LFO_RETRIG,       /* 1: restart the cycle on every note-on */
    PK_LFO_SYNC,         /* 0: free at RATE; else a PK_DIVISIONS step, locked to the beat */
    PK_LFO_SOURCE,       /* PK_SOURCE_*: the shape, or something heard or played */
    PK_LFO_FADE,         /* ms: after each note-on the depth rises from 0 over this long (0: no fade) */
    PK_LFO_TARGET2_SLOT, /* a second destination, moved by the same value: -1 (off) .. slot */
    PK_LFO_TARGET2_PARAM,
    PK_LFO_DEPTH2,       /* -1 .. 1, its own depth */
    PK_LFO_FIELDS
};
enum { PK_SHAPE_SINE, PK_SHAPE_TRIANGLE, PK_SHAPE_SAW, PK_SHAPE_SQUARE, PK_SHAPE_RANDOM, PK_SHAPE_DRIFT,
       PK_SHAPE_RAMP, PK_SHAPE_EXP, PK_SHAPE_BLIP, PK_SHAPE_COUNT };
/* Where an LFO's value comes from. WAVE: its SHAPE at RATE. The others give
 * 0..1 and use RATE as how quickly they follow: INPUT and MIX the level of
 * the device input and of the main mix, NOTES an envelope that opens while
 * any note is held, VELOCITY the last note-on's velocity. */
enum { PK_SOURCE_WAVE, PK_SOURCE_INPUT, PK_SOURCE_MIX, PK_SOURCE_NOTES, PK_SOURCE_VELOCITY, PK_SOURCE_ENVELOPE, PK_SOURCE_COUNT };

PK_EXPORT int pk_abi_version(void);
PK_EXPORT pk_engine *pk_engine_create(float sample_rate, int max_block);
PK_EXPORT void pk_engine_destroy(pk_engine *e);

/* Control-side calls. Not real-time safe; they briefly take the engine lock
 * (the audio thread outputs one silent block if it collides). */
PK_EXPORT int pk_engine_add(pk_engine *e, const pk_module_desc *desc); /* slot or <0 */
/* Streams (see pk_host): a file of raw 32-bit floats, mono, `frames` long.
 * Its first `pinned` frames stay in memory; the rest come through the pool
 * (pk_engine_stream_pool sets its size in blocks, before the first stream;
 * 512 blocks of 16384 frames, 32 MB, otherwise). Returns the stream's
 * number, or < 0. pk_engine_stream_service does the reading the audio thread
 * asked for, at most `budget` blocks; call it from a thread of your own,
 * often (it returns how many it read). Removing a stream waits until no
 * render can be reading it. */
PK_EXPORT int pk_engine_stream_pool(pk_engine *e, int blocks);
PK_EXPORT int pk_engine_stream_add(pk_engine *e, const char *path, int frames, int pinned);
PK_EXPORT void pk_engine_stream_remove(pk_engine *e, int stream);
/* Keep frames [first, first + frames) of a stream in memory too, as its start
 * is (a multisample's every zone starts at once). Returns the blocks pinned. */
PK_EXPORT int pk_engine_stream_pin(pk_engine *e, int stream, int first, int frames);
PK_EXPORT int pk_engine_stream_unpin(pk_engine *e, int stream, int first, int frames); /* not the start */
PK_EXPORT int pk_engine_stream_service(pk_engine *e, int budget);
/* [0] blocks in the pool, [1] in use, [2] reads asked for that weren't in, [3] blocks read */
PK_EXPORT void pk_engine_stream_stats(pk_engine *e, int *out4);
PK_EXPORT int pk_engine_load_sample(pk_engine *e, int slot, const float *mono,
                                    int frames, float sample_rate);
PK_EXPORT void pk_engine_reset(pk_engine *e);
/* Audition: play a mono buffer once, straight to main (after the master
 * chain, at the master volume), replacing whatever was auditioning with a
 * short fade; NULL stops. Returns a request number. The buffer must stay
 * valid until pk_engine_audition_done() reaches a later request number. */
PK_EXPORT unsigned pk_engine_audition(pk_engine *e, const float *mono, int frames, float sample_rate, float gain);
PK_EXPORT unsigned pk_engine_audition_done(pk_engine *e);
PK_EXPORT float pk_engine_audition_where(pk_engine *e); /* 0..1, or -1 when silent */

/* Lock-free, single producer: call from one control thread at a time. */
PK_EXPORT int pk_engine_set_param(pk_engine *e, int slot, int param, float value);
PK_EXPORT float pk_engine_get_param(pk_engine *e, int slot, int param);
PK_EXPORT void pk_engine_set_bypass(pk_engine *e, int slot, int bypass);
/* Queue an event for a slot (or PK_SLOT_ALL). `when` is a position on the
 * engine's frame clock; 0, or any time already past, means "as soon as
 * possible". Shares the single-producer rule with pk_engine_set_param.
 * Returns 0, or <0 if the slot takes no events or the queue is full. */
PK_EXPORT int pk_engine_send_event(pk_engine *e, int slot, const pk_event *ev, uint64_t when);
/* Change a parameter (or an LFO field, on PK_SLOT_LFO(i)) at a set frame,
 * through the same queue as events, so it lands in order with the notes
 * around it. `glide` 0 jumps straight to the value; 1 glides there as an
 * ordinary change would. It is a performance change: pk_engine_get_param
 * still reports the value last given to pk_engine_set_param, and the next
 * such call replaces it. Returns 0, or <0 if the slot or parameter does not
 * exist or the queue is full. */
PK_EXPORT int pk_engine_set_param_at(pk_engine *e, int slot, int param, float value, uint64_t when, int glide);
/* Drop every queued event and timed change for a slot that has not happened
 * yet (PK_SLOT_ALL: for every slot). Events sent to PK_SLOT_ALL are only
 * dropped by clearing PK_SLOT_ALL. Notes already sounding keep sounding:
 * follow with an all-off event. Shares the single-producer rule. */
PK_EXPORT int pk_engine_clear_events(pk_engine *e, int slot);

/* Audio-thread calls. `frames` may exceed max_block; it is split internally. */
PK_EXPORT void pk_engine_render_f32(pk_engine *e, float *out, int frames);
PK_EXPORT void pk_engine_render_s16(pk_engine *e, int16_t *out, int frames);

/* Safe from any thread. */
PK_EXPORT float pk_engine_peak(pk_engine *e, int channel); /* last block, 0..1 */
PK_EXPORT unsigned pk_engine_dropped(pk_engine *e);        /* silent blocks so far */
PK_EXPORT float pk_engine_readout(pk_engine *e, int slot, int what);
/* Add a module to a channel (0..PK_CHANNELS-1), a bus (PK_WHERE_BUS(i)) or
 * the master chain (PK_WHERE_MASTER). pk_engine_add puts it on channel 0. */
PK_EXPORT int pk_engine_add_to(pk_engine *e, const pk_module_desc *d, int where);
/* Give a channel or bus its strip. Returns the strip's slot, or <0 if the
 * place is invalid or already has one. */
PK_EXPORT int pk_engine_add_strip(pk_engine *e, int where);
PK_EXPORT const pk_module_desc *pk_strip_desc(void);
PK_EXPORT int pk_engine_slot_where(pk_engine *e, int slot);
/* Render `channels` interleaved outputs (2..PK_MAX_OUTPUTS, even): main on
 * the first two, output pairs after. A strip sent to a pair the render does
 * not have goes to main instead, so nothing is ever lost. */
PK_EXPORT void pk_engine_render_multi(pk_engine *e, float *out, int frames, int channels);

/* ---- audio input ------------------------------------------------------
 * An input module (pk_engine_add_input) plays what comes in on the audio
 * device: a microphone, a line in, a USB interface. Put it on a mixer
 * channel, give the channel a strip, and it is monitored, sent to effects
 * and routed like anything else. Parameters: gain (dB) and source (which
 * input channels: both summed to mono, left, right, or stereo as it is).
 * Readouts 0, 1: input level left/right before the gain. */
enum { PK_INPUT_GAIN, PK_INPUT_SOURCE, PK_INPUT_PARAMS };
PK_EXPORT int pk_engine_add_input(pk_engine *e, int where);
PK_EXPORT const pk_module_desc *pk_input_desc(void);
/* pk_engine_render_multi with the device's input for the same frames
 * (interleaved, `in_channels` of them, 1 or 2; NULL for none). */
PK_EXPORT void pk_engine_render_duplex(pk_engine *e, float *out, int frames, int channels, const float *in,
                                       int in_channels);
PK_EXPORT uint64_t pk_engine_frames(pk_engine *e);         /* frames rendered so far */
/* Tempo, and where the beat is: `anchor_beat` falls on frame `anchor_frame`
 * (any frame, past or future; a change waits for its frame, in order with
 * events). Synced LFOs and modules follow it. Starts at 120, beat 0 at 0. */
PK_EXPORT int pk_engine_set_tempo(pk_engine *e, float bpm, uint64_t anchor_frame, double anchor_beat);
PK_EXPORT double pk_engine_beat(pk_engine *e);    /* the beat at the last frame rendered */
PK_EXPORT float pk_engine_bpm(pk_engine *e);
PK_EXPORT float pk_engine_lfo_value(pk_engine *e, int lfo);  /* latest output, -1..1 */
PK_EXPORT float pk_engine_lfo_phase(pk_engine *e, int lfo);  /* where in its cycle, 0..1 */
/* The value a parameter last had on the audio thread: smoothed and
 * modulated. What the module is hearing, as opposed to what was set. */
PK_EXPORT float pk_engine_param_live(pk_engine *e, int slot, int param);

/* ---- helpers --------------------------------------------------------- */

/* Interleaved 16-bit PCM with `channels` channels -> mono float. */
PK_EXPORT void pk_s16_to_mono_f32(const int16_t *in, int frames, int channels, float *out);
/* Min/max pairs for drawing a waveform: out holds 2*bins floats. */
PK_EXPORT void pk_f32_to_s16(const float *in, int count, int16_t *out);

/* The MIX law for effects: the effect rises with MIX while the dry signal
 * stays whole up to halfway, then falls to nothing at 1. Low settings are
 * an insert's "add a little", 1 is fully wet for a send bus. */
static inline float pk_dry_gain(float mix) { return mix <= 0.5f ? 1.f : 2.f * (1.f - mix); }
PK_EXPORT void pk_pair_to_s16(const float *in, int frames, int channels, int pair, int16_t *out);
PK_EXPORT void pk_f32_to_mono_f32(const float *in, int frames, int channels, float *out);
PK_EXPORT void pk_f32_to_side_f32(const float *in, int frames, float *out);
PK_EXPORT void pk_peaks(const float *mono, int frames, float *out, int bins);
PK_EXPORT float pk_yin(const float *x, int n, float sr, float lo, float hi, float *aperiodicity);
PK_EXPORT void pk_gain_ramp(float *x, int n, float g0, float g1);
PK_EXPORT void pk_reverse(float *x, int n);
PK_EXPORT void pk_resample(const float *in, int frames, double ratio, float *out, int out_frames);

#ifdef __cplusplus
}
#endif
#endif /* POCKETRY_H */
