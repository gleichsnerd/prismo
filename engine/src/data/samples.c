/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* data/samples.c -- the sounds the oscillators and the noise play: a sample map (zones over one
 * buffer or stream), its side for one recorded in stereo, and the noise's own sample */
#include "osc/osc.h"

/* a stream's length, 0 with no such stream */
static int stream_frames(const engine *m, int stream) {
    return m->streams.block && stream >= 0 ? m->streams.frames(m->streams.user, stream) : 0;
}
static float *copy_of(const float *x, int n) {
    float *c = (float *)malloc(sizeof(float) * (size_t)n);
    for (int i = 0; c && i < n; i++) c[i] = isfinite(x[i]) ? x[i] : 0.f; /* one bad frame would ring on in a filter for ever */
    return c;
}

int pe_load_sample(engine *m, int w, const prismo_zone *zones, int n, const float *audio, int frames, int stream) {
    if (w < 0 || w >= NOSC || n < 0 || n > MAX_ZONES) return -1;
    int audio_frames = n > 0 ? frames : 0;
    if (stream >= 0) { /* the audio is a stream of the host's */
        audio_frames = stream_frames(m, stream);
        if (audio_frames < 2) return -1;
    }
    pzone z[MAX_ZONES];
    for (int k = 0; k < n; k++) {
        const prismo_zone *r = &zones[k];
        z[k] = (pzone){r->root, r->key_lo, r->key_hi, r->vel_lo, r->vel_hi, r->sample_rate > 0.f ? r->sample_rate : m->sr,
                       r->start, r->length};
        if (z[k].start < 0 || z[k].len < 2 || z[k].start > audio_frames - z[k].len) return -1;
        if (!isfinite(z[k].root) || !(z[k].sr <= 4e6f)) return -1;
        z[k].root = fminf(fmaxf(z[k].root, -128.f), 256.f);
    }
    float *copy = NULL;
    if (stream < 0 && n > 0) {
        copy = copy_of(audio, audio_frames);
        if (!copy) return -1;
    }
    psample *s = &m->smp[w];
    free(s->audio), free(s->side);
    s->audio = copy, s->side = NULL;
    s->stream = stream, s->side_stream = -1;
    s->frames = audio_frames;
    s->nz = n;
    memcpy(s->z, z, sizeof(pzone) * (size_t)n);
    for (int i = 0; i < POLY_VOICES; i++) m->v[i].zone[w] = -1; /* nothing plays from the old zones */
    poly_reset(&m->poly);
    memset(m->mixed[w].made, 0, sizeof m->mixed[w].made);
    pe_free_table(m->spec[w]), m->spec[w] = NULL, m->spec_frames[w] = 0;
    if (copy && n > 0) m->spec[w] = pe_spectral_table(copy + z[0].start, z[0].len, z[0].sr, z[0].root, &m->spec_frames[w]);
    m->spec_secs[w] = copy && n > 0 && z[0].sr > 0.f ? (float)z[0].len / z[0].sr : 0.f;
    return 0;
}

/* the side of the sample an oscillator has: the same frames, or it's refused; none clears it */
int pe_load_side(engine *m, int w, const float *side, int frames, int stream) {
    if (w < 0 || w >= NOSC || m->smp[w].nz <= 0) return -1;
    psample *s = &m->smp[w];
    float *copy = NULL;
    if (stream >= 0) {
        if (stream_frames(m, stream) != s->frames) return -1;
    } else if (frames == s->frames) {
        if (!(copy = copy_of(side, s->frames))) return -1;
    } else if (frames != 0) {
        return -1;
    }
    float *old = s->side;
    s->side = copy, s->side_stream = stream;
    free(old);
    return 0;
}

int pe_load_noise(engine *m, const float *audio, int frames, float rate, int stream) {
    int n = stream >= 0 ? stream_frames(m, stream) : frames;
    float *copy = NULL;
    if (n >= 2 && stream < 0 && !(copy = copy_of(audio, n))) return -1;
    free(m->nz_audio), free(m->nz_side);
    m->nz_audio = copy, m->nz_side = NULL, m->nz_side_stream = -1;
    m->nz_stream = stream;
    m->nz_frames = n >= 2 ? n : 0;
    m->nz_rate = rate > 0.f && rate <= 4e6f ? rate : m->sr;
    poly_reset(&m->poly);
    return 0;
}

/* the same frames as the noise's sample, or it's refused; none clears it */
int pe_load_noise_side(engine *m, const float *side, int frames, int stream) {
    float *copy = NULL;
    if (stream >= 0) {
        if (stream_frames(m, stream) != m->nz_frames) return -1;
    } else if (m->nz_frames >= 2 && frames == m->nz_frames) {
        if (!(copy = copy_of(side, m->nz_frames))) return -1;
    } else if (frames != 0) {
        return -1;
    }
    free(m->nz_side);
    m->nz_side = copy, m->nz_side_stream = stream;
    return 0;
}
