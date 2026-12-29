/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* fx/standalone.c -- the rack's effects on their own (prismo_fx_*): a slot and its scratch,
 * for a host that runs effects on its own tracks */
#include "fx/fx.h"

_Static_assert(PRISMO_FX_TYPES == FX_TYPES, "the public effect list matches the rack's");
_Static_assert(PRISMO_FX_KNOBS == FX_KNOBS, "the public knob count matches the rack's");

struct prismo_fx {
    pfx slot;
    float *wet;
    int block;
};

prismo_fx *prismo_fx_new(float sample_rate, int max_block) {
    if (!(sample_rate > 0.f) || max_block <= 0) return NULL;
    prismo_fx *f = (prismo_fx *)calloc(1, sizeof *f);
    if (!f) return NULL;
    f->block = max_block;
    f->wet = (float *)calloc((size_t)max_block * 2, sizeof(float));
    if (!f->wet || pe_fx_init(&f->slot, sample_rate) != 0) {
        prismo_fx_free(f);
        return NULL;
    }
    return f;
}

void prismo_fx_free(prismo_fx *f) {
    if (!f) return;
    pe_fx_free(&f->slot);
    free(f->wet);
    free(f);
}

const char *prismo_fx_type_name(int type) {
    static const char *const names[] = {"OFF", "REVERB", "DELAY", "CHORUS", "FLANGER", "PHASER", "COMP", "MULTIBAND",
                                        "EQ", "DISTORTION", "FILTER", "DIMENSION", "FREQ SHIFT", "UTILITY", "CONVOLVE",
                                        "HALL"};
    return type >= 0 && type < FX_TYPES ? names[type] : NULL;
}

void prismo_fx_reset(prismo_fx *f) {
    if (f) pe_fx_clear(&f->slot);
}

void prismo_fx_process(prismo_fx *f, int type, float *io, int frames, const float *knobs, float mix, float bpm,
                       float wet_lo, float wet_hi) {
    if (!f || !io || !knobs || frames <= 0) return;
    float k[FX_KNOBS];
    for (int i = 0; i < FX_KNOBS; i++) k[i] = knobs[i] > 0.f ? fminf(knobs[i], 1.f) : 0.f; /* and NaN is 0 */
    mix = mix > 0.f ? fminf(mix, 1.f) : 0.f;
    bpm = bpm > 0.f ? fminf(fmaxf(bpm, 1.f), 9999.f) : 120.f;
    for (int done = 0; done < frames;) {
        int n = frames - done < f->block ? frames - done : f->block;
        pe_fx_run(&f->slot, type, io + 2 * done, f->wet, n, k, mix, bpm, wet_lo, wet_hi);
        done += n;
    }
}

float prismo_fx_peak(const prismo_fx *f) { return f ? SEEN(((prismo_fx *)f)->slot.pk) : 0.f; }

int prismo_fx_load_impulse(prismo_fx *f, const float *audio, int frames, int channels, float sample_rate,
                           float max_seconds) {
    if (!f) return -1;
    fx_conv *c = NULL;
    if (audio && frames > 0) {
        if (channels != 1 && channels != 2) return -1;
        c = pe_fx_conv_make(audio, frames, channels, sample_rate > 0.f ? sample_rate : f->slot.sr, f->slot.sr,
                            max_seconds > 0.f ? max_seconds : 12.f);
        if (!c) return -1;
    }
    pe_fx_conv_free(f->slot.cv);
    f->slot.cv = c;
    f->slot.type = -1;
    return 0;
}
