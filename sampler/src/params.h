/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.h -- the sampler's parameters, by index. The smoothed ones come first. */
#ifndef PRISMO_SAMPLER_PARAMS_H
#define PRISMO_SAMPLER_PARAMS_H

enum {
    /* smoothed: glide to a new value over a few milliseconds */
    P_VOLUME, P_PAN, P_TUNE, P_FINE, P_CUTOFF, P_RESONANCE,
    P_SMOOTHED,
    /* the rest take effect at once (envelopes and the like at the next note) */
    P_POLYPHONY = P_SMOOTHED, P_QUALITY, P_GLIDE, P_RR_MODE,
    P_VEL_AMP, P_START, P_VEL_START,
    P_AMP_A, P_AMP_H, P_AMP_D, P_AMP_S, P_AMP_R,
    P_FILTER, P_KEY_TRACK, P_VEL_CUTOFF, P_FENV_AMOUNT,
    P_FENV_A, P_FENV_D, P_FENV_S, P_FENV_R,
    P_COUNT
};

enum { QUALITY_DRAFT, QUALITY_HIGH };
enum { RR_CYCLE, RR_RANDOM, RR_RANDOM_NEW };
enum { FILTER_OFF, FILTER_LP12, FILTER_LP24, FILTER_HP12, FILTER_BP12, FILTER_NOTCH };

#endif
