/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* data/zones.c -- a sample oscillator's zones (multisamples) and their audio */
#include "osc/osc.h"

int pe_load_zones(prism *m, const float *data, int frames) {
    int w = (int)data[1], n = (int)data[2];
    if (w < 0 || w >= NOSC || n < 0 || n > MAX_ZONES) return -1;
    int head = 3 + n * 8;
    if (frames < head) return -1;
    int audio_frames = frames - head, stream = -1;
    if (audio_frames == 2 && data[head] == PK_STREAM_MARK) { /* the audio is a stream of the host's */
        stream = (int)data[head + 1];
        audio_frames = m->ctx->host && stream >= 0 ? m->ctx->host->frames(m->ctx->host->self, stream) : 0;
        if (audio_frames < 2) return -1;
    }
    pzone z[MAX_ZONES];
    for (int k = 0; k < n; k++) {
        const float *r = data + 3 + k * 8;
        z[k] = (pzone){r[0], r[1], r[2], r[3], r[4], r[7] > 0.f ? r[7] : m->sr, (int)r[5], (int)r[6]};
        if (z[k].start < 0 || z[k].len < 2 || z[k].start + z[k].len > audio_frames) return -1;
    }
    float *copy = NULL;
    if (stream < 0 && n > 0) {
        copy = (float *)malloc(sizeof(float) * (size_t)audio_frames);
        if (!copy) return -1;
        memcpy(copy, data + head, sizeof(float) * (size_t)audio_frames);
    }
    psample *s = &m->smp[w];
    free(s->audio), free(s->side);
    s->audio = copy, s->side = NULL;
    s->stream = stream, s->side_stream = -1;
    s->frames = audio_frames;
    s->nz = n;
    memcpy(s->z, z, sizeof(pzone) * (size_t)n);
    for (int i = 0; i < PK_POLY_VOICES; i++) m->v[i].zone[w] = -1; /* nothing plays from the old zones */
    pk_poly_reset(&m->poly);
    pe_free_table(m->spec[w]), m->spec[w] = NULL, m->spec_frames[w] = 0;
    if (copy && n > 0) m->spec[w] = pe_spectral_table(copy + z[0].start, z[0].len, z[0].sr, z[0].root, &m->spec_frames[w]);
    m->spec_secs[w] = copy && n > 0 && z[0].sr > 0.f ? (float)z[0].len / z[0].sr : 0.f;
    return 0;
}
