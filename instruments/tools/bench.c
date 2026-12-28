/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* bench.c -- what a chord on each instrument costs, as a share of one core (make bench). */
#include "prismo_instruments.h"

#include <stdio.h>
#include <string.h>
#include <time.h>

int main(void) {
    enum { RATE = 48000, BLOCK = 256, SECONDS = 4 };
    static float io[2 * BLOCK];
    for (int i = 0; i < prismo_instruments_count(); i++) {
        prismo_instrument *p = prismo_instrument_new(prismo_instruments_id(i), RATE, BLOCK);
        if (!p) return 1;
        static const int chord[4] = {48, 55, 60, 64};
        for (int k = 0; k < 4; k++) prismo_instrument_note_on(p, chord[k], 0.8f);
        const clock_t from = clock();
        for (int n = 0; n < RATE * SECONDS / BLOCK; n++) prismo_instrument_render(p, io, BLOCK);
        printf("%-16s %5.2f%%\n", prismo_instruments_name(i), 100.0 * (double)(clock() - from) / CLOCKS_PER_SEC / SECONDS);
        prismo_instrument_free(p);
    }
    return 0;
}
