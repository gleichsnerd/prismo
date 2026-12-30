/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* engine.c -- the Prismo synth engine: making one, its events, its settings, its readouts.
 * The public API is include/prismo_engine.h, over this in src/prismo_engine.c.
 *
 * Three oscillators (A, B, C), each a wavetable or a sample (one sample,
 * or a multisample: zones across the keys, played from memory or streamed
 * from disk), with unison up to 16, two warps and its own route into the
 * filters; a sub and a noise source (white, or a sample of its own); two
 * filters of sixteen kinds; four envelopes (ENV 1 is the amp); ten LFOs
 * (drawn shapes and two chaotic ones among them); eight macros; a matrix of
 * sixty-four routes, each scaled by an AUX source and bent by a curve; and,
 * after the voices, a rack of twelve effects (fx/fx.h). The kind of patch
 * a big software synth makes: on a desktop as it is, on a handheld within
 * the limits its device sets (pe_set_limits).
 *
 *   A, B, C: LEVEL (0 = off), OCTAVE, SEMI, FINE, POSITION, WARP (-1..1) with
 *     WARP MODE, WARP 2 with WARP 2 MODE (OFF, BEND, SYNC, PWM, ASYM,
 *     MIRROR, FLIP, QUANTIZE, PHASE DIST, SELF FM, FM, AM, RING, FOLD,
 *     DRIVE, LOW-PASS, HIGH-PASS, EVEN/ODD, DEEP FM: FM eight times as
 *     far, to four cycles), WARP SOURCE (what FM, AM and RING take:
 *     A, B, C, SUB or NOISE), UNISON (1-16), DETUNE, BLEND (the outer
 *     copies' share), WIDTH, PAN, PHASE and RANDOM (where each note starts;
 *     for a sample, how far its start may wander), TYPE (WAVETABLE or
 *     SAMPLE), ROUTE (F1, F2, FILTERS: both as ROUTE has them, DIRECT),
 *     and for a sample START, LOOP (OFF, ON, BOUNCE), LOOP START, LOOP END
 *     and KEYTRACK.
 *   SUB: LEVEL, OCTAVE (-2 to +2 from A's pitch, or the key's), SHAPE, ROUTE,
 *     FOLLOW (OSC A: its octave and semitone move the sub too; KEY: the note).
 *   NOISE: LEVEL, COLOR, TYPE (WHITE, SAMPLE), PITCH (the sample follows the
 *     key), ROUTE, PHASE, RANDOM.
 *   F1, F2: TYPE (OFF, LOW 12/24, HIGH 12/24, BAND, NOTCH, COMB, LOW 6,
 *     LOW 18, BAND 24, PEAK, ALLPASS, FORMANT, LADDER, COMB-, DIFFUSE, RING),
 *     CUTOFF, RESO, DRIVE, KEY, MIX, VAR (what each kind does with it: PEAK
 *     its gain, FORMANT the vowel, ALLPASS its stages, COMB its damping,
 *     LADDER its bass), SPREAD (left and right cutoffs apart). ROUTE:
 *     SERIAL or PARALLEL.
 *   ENV 2-4: ATTACK, HOLD, DECAY, SUSTAIN, RELEASE and a CURVE for attack,
 *     decay and release (0 = the old shapes: linear up, exponential down).
 *   LFO 1-10: RATE, SYNC, SHAPE (SINE, TRIANGLE, SAW UP, SAW DOWN, SQUARE,
 *     RANDOM, SMOOTH, DRAWN, LORENZ, ROSSLER), MODE (FREE: one for all;
 *     NOTE: each note's own; ONCE: one cycle a note, then held), PHASE,
 *     RISE (a fade in, ms), SMOOTH and FAST (RATE 25 times higher, to 1000 Hz).
 *   MACRO 1-8.
 *   MOD 1-64: SOURCE, DEST, AMOUNT, AUX (a second source the route is
 *     multiplied by), CURVE (bends the source), BIPOLAR (a 0..1 source made
 *     -1..1). An amount of 1 moves a control across its whole range
 *     (logarithmically where it is LOG); pitch, 48 semitones; FINE, 100
 *     cents; AMP and PAN, their whole swing; an effect's knob, its range.
 *     Routes to the effects follow the newest note's sources. OSC A-C, SUB,
 *     NOISE and FILTER 1-2 are what the voice itself is playing: with one of
 *     those or a FAST LFO in use, voices are worked out CR_FAST samples at a
 *     time and not CR, so what's moved moves as fast as sound.
 *   FX 1-12: TYPE, MIX, A-F (fx/fx.h says what each does).
 *   then LEVEL, the amp envelope, GLIDE and PLAY MODE.
 *
 * Sound data (data/): a wavetable for each oscillator (the built-in one to begin with), loaded
 * at once or built on a thread of its own and swapped in at a commit; a sample map for each, in
 * memory or streamed (prismo_streams), with its side for one recorded in stereo; the noise's
 * sample; drawn LFO shapes (modulation.c); impulse responses for CONVOLVE (below).
 *
 * TYPE: WAVETABLE; SAMPLE; GRANULAR (grains of the sample: POSITION where, WARP the size,
 * WARP 2 the density, BLEND the spray, DETUNE and WIDTH the spread, PHASE how far under way the
 * grains are when a note starts: 0 fading in from nothing, 1 whole at once); SPECTRAL (a table made of
 * the sample's spectrum at the harmonics of its root, scanned by POSITION; readouts 26-28 its
 * frames, 0 when the sample is streamed).
 *
 * readouts: 0, 4, 6: A's, B's and C's POSITION as heard; 1 the loudest
 * voice's level; 2, 3, 5: their frame counts; 7, 8, 9: their sample zones;
 * 10 + n: LFO n+1's value (the newest voice's); 20 + n: ENV n's level
 * (n = 1..4); 30 + s: effect slot s's loudest; 100 + 64 f + i: point i of
 * 64 along A's frame f, 20100 + 64 f + i: B's, 40100 + 64 f + i: C's.
 */
#include "internal.h"

float pe_readout(engine *m, int what) {
    if (what == 0 || what == 1 || what == 4 || what == 6) return SEEN(m->show[what]);
    if (what == 2 || what == 3) return (float)m->frames[what - 2];
    if (what >= 26 && what <= 28) return (float)m->spec_frames[what - 26];
    if (what == 25) return (float)pe_tables_pending(m);
    if (what == 5) return (float)m->frames[2];
    if (what >= 7 && what <= 9) return (float)m->smp[what - 7].nz;
    if (what >= 10 && what < 10 + NLFO) return SEEN(m->show_lfo[what - 10]);
    if (what >= 21 && what <= 24) return SEEN(m->show_env[what - 21]);
    if (what >= 30 && what < 30 + FX_SLOTS) return SEEN(m->fx[what - 30].pk);
    if (what >= 100 && what < 100 + 3 * 20000) { /* 64 points of each frame: A from 100, B from 20100, C from 40100 */
        int w = (what - 100) / 20000, k = (what - 100) % 20000, f = k / 64, i = k % 64;
        if (m->mip[w] && f < m->frames[w]) return m->mip[w][(size_t)f * 2 * WT_N + i * (WT_N / 64)];
    }
    return 0.f;
}
void pe_destroy(engine *m) {
    if (!m) return;
    pe_workers_stop(m);
    for (int w = 0; w < 2 * NOSC; w++) pe_table_drop(&m->bld[w]);
    for (int w = 0; w < NOSC; w++) pe_free_table(m->spec[w]);
    pe_cond_free(&m->go);
    pe_mutex_free(&m->mu);
    for (int w = 0; w < NOSC; w++) pe_free_table(m->mip[w]), pe_free_table(m->mip2[w]), free(m->smp[w].audio), free(m->smp[w].side);
    free(m->nz_audio), free(m->nz_side);
    free(m->combs);
    free(m->between);
    for (int s = 0; s < FX_SLOTS; s++) pe_fx_free(&m->fx[s]);
    free(m);
}
engine *pe_create(float sample_rate, int max_block) {
    engine *m = (engine *)calloc(1, sizeof(engine));
    if (!m) return NULL;
    m->sr = sample_rate;
    m->bpm = 120.f;
    m->max_block = max_block;
    pe_mutex_init(&m->mu);
    pe_cond_init(&m->go);
    for (int i = 0; i < P_COUNT; i++) m->p[i] = pe_params[i].def;
    m->rng = 0x9e3779b9u;
    m->lfo_rng = 0x6a09e667u;
    m->max_uni = UNI;
    m->max_ir = 12.f; /* (long ones are taken in two stages: see CV_T) */
    m->nz_stream = -1, m->nz_side_stream = -1;
    m->combs = (float *)calloc((size_t)POLY_VOICES * 2 * 2 * COMB_MAX, sizeof(float));
    int ok = m->combs != NULL;
    int bf = -1;
    const float *bt = pe_builtin_table(&bf);
    for (int w = 0; w < NOSC; w++) {
        m->mip[w] = (float *)bt; /* never written: a table of its own replaces it */
        m->frames[w] = bt ? bf : -1;
        ok &= m->frames[w] >= 0;
        m->smp[w].stream = m->smp[w].side_stream = -1;
    }
    for (int s = 0; s < FX_SLOTS; s++) ok &= pe_fx_init(&m->fx[s], m->sr) == 0;
    if (!ok) {
        pe_destroy(m);
        return NULL;
    }
    for (int l = 0; l < NLFO; l++) /* a drawn LFO starts as a triangle */
        for (int i = 0; i < LFO_TAB; i++) {
            float ph = (float)i / (LFO_TAB - 1);
            m->lfo_tab[l][i] = ph < 0.5f ? 4.f * ph - 1.f : 3.f - 4.f * ph;
        }
    for (int i = 0; i < POLY_VOICES; i++) {
        for (int w = 0; w < 2; w++) m->v[i].comb[w] = m->combs + ((size_t)i * 2 + w) * 2 * COMB_MAX;
        for (int w = 0; w < NOSC; w++) m->v[i].zone[w] = -1;
        for (int e = 0; e < NENV; e++) m->v[i].e[e].stage = E_IDLE;
        m->v[i].rng = 0x2545F491u * (uint32_t)(i + 1);
        for (int w = 0; w < NOSC; w++) m->v[i].lut_mode[w][0] = m->v[i].lut_mode[w][1] = -1;
    }
    poly_init(&m->poly, m->sr);
    return m;
}
void pe_reset(engine *m) {
    poly_reset(&m->poly);
    for (int i = 0; i < POLY_VOICES; i++) {
        pvoice *v = &m->v[i];
        memset(v->sv, 0, sizeof(v->sv));
        memset(v->st, 0, sizeof(v->st));
        for (int w = 0; w < 2; w++) memset(v->comb[w], 0, sizeof(float) * 2 * COMB_MAX);
        for (int e = 0; e < NENV; e++) v->e[e].stage = E_IDLE, v->e[e].level = 0.f;
    }
    for (int s = 0; s < FX_SLOTS; s++) pe_fx_clear(&m->fx[s]);
    memset(m->cut, 0, sizeof(m->cut));
    m->hush = 0;
    memset(m->show, 0, sizeof(m->show));
}
/* a host's per-note offset, already in the matrix's units (see prismo_note_mod) */
static void note_mod(engine *m, const pe_event *ev) {
    int d = pe_note_dest(ev->param);
    if (d < 0) return;
    float amt = ev->value;
    for (int i = 0; i < POLY_VOICES; i++)
        if (ev->note < 0 || (m->poly.v[i].note == ev->note && m->poly.v[i].gate)) {
            m->v[i].note_mod[d] = amt;
            m->v[i].has_note_mod = 1;
        }
}

void pe_apply_event(engine *m, const pe_event *ev) {
    if (ev->type == EV_NOTE_MOD) {
        note_mod(m, ev);
        return;
    }
    if (ev->type == EV_PRESSURE || ev->type == EV_SLIDE) {
        int press = ev->type == EV_PRESSURE;
        if (ev->note < 0) {
            if (press) m->press = ev->value;
            else m->slide = ev->value;
            return;
        }
        for (int i = 0; i < POLY_VOICES; i++)
            if (m->poly.v[i].note == ev->note && m->poly.v[i].gate) {
                if (press) m->v[i].press = ev->value;
                else m->v[i].slide = ev->value;
            }
        return;
    }
    int fresh = 0;
    int i = poly_event(&m->poly, ev, POLY_GLIDE(m), POLY_MODE(m), &fresh);
    if (i >= 0) {
        m->v[i].press = m->v[i].slide = 0.f;
        pe_voice_start(m, i, fresh);
    }
    if (ev->type == EV_NOTE_ON) m->hush = 0;
}

/* ---- settings ---------------------------------------------------------------------------------- */
void pe_set_limits(engine *m, int max_unison, float max_ir, int workers) {
    m->max_uni = max_unison < 1 ? 1 : (max_unison > UNI ? UNI : max_unison);
    if (max_ir > 0.f) m->max_ir = max_ir;
    if (workers != m->nworkers) pe_workers_start(m, workers < 0 ? 0 : workers);
}

int pe_set_streams(engine *m, const prismo_streams *s) {
    if (s && (!s->block || !s->frames || s->block_frames < 1)) return -1;
    if (s) m->streams = *s;
    else memset(&m->streams, 0, sizeof(m->streams));
    return 0;
}

/* CONVOLVE's impulse response for an effect slot (channels 0: none) */
int pe_load_impulse(engine *m, int slot, const float *audio, int frames, int channels, float rate) {
    if (slot < 0 || slot >= FX_SLOTS) return -1;
    fx_conv *c = NULL;
    if (channels > 0) {
        c = pe_fx_conv_make(audio, frames, channels, rate > 0.f ? rate : m->sr, m->sr, m->max_ir);
        if (!c) return -1;
    }
    pe_fx_conv_free(m->fx[slot].cv);
    m->fx[slot].cv = c;
    m->fx[slot].type = -1; /* starts clean */
    return 0;
}
