/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.c -- the parameter table: every control's id, name, range and default */
#include "internal.h"

const prismo_param pe_params[P_COUNT] = {
    OSC_PARAMS("a", "A", 0.8f, 1.f),
    OSC_PARAMS("b", "B", 0.f, 0.f), /* B and C start silent */
    OSC_PARAMS("c", "C", 0.f, 0.f),
    {"sub_level", "SUB LEVEL", "", 0.f, 1.f, 0.f, 0},
    {"sub_octave", "SUB OCTAVE", "-2|-1|0|+1|+2", 0.f, 4.f, 1.f, PRISMO_PARAM_STEPPED},
    {"sub_shape", "SUB SHAPE", "SINE|TRIANGLE|SAW|SQUARE", 0.f, 3.f, 0.f, PRISMO_PARAM_STEPPED},
    {"sub_route", "SUB ROUTE", ROUTES, 0.f, 4.f, R_BOTH, PRISMO_PARAM_STEPPED},
    {"sub_balance", "SUB BALANCE", "", 0.f, 1.f, 0.5f, 0},
    {"sub_follow", "SUB FOLLOW", "OSC A|KEY", 0.f, 1.f, 0.f, PRISMO_PARAM_STEPPED},
    {"noise_level", "NOISE LEVEL", "", 0.f, 1.f, 0.f, 0},
    {"noise_color", "NOISE COLOR", "", -1.f, 1.f, 0.f, 0},
    {"noise_type", "NOISE TYPE", "WHITE|SAMPLE", 0.f, 1.f, 0.f, PRISMO_PARAM_STEPPED},
    {"noise_pitch", "NOISE PITCH", "OFF|ON", 0.f, 1.f, 0.f, PRISMO_PARAM_STEPPED},
    {"noise_route", "NOISE ROUTE", ROUTES, 0.f, 4.f, R_BOTH, PRISMO_PARAM_STEPPED},
    {"noise_phase", "NOISE PHASE", "", 0.f, 1.f, 0.f, 0},
    {"noise_random", "NOISE RANDOM", "", 0.f, 1.f, 1.f, 0},
    {"noise_balance", "NOISE BALANCE", "", 0.f, 1.f, 0.5f, 0},
    FILTER_PARAMS("f1", "F1", 2.f),
    FILTER_PARAMS("f2", "F2", 0.f),
    {"route", "ROUTE", "SERIAL|PARALLEL", 0.f, 1.f, 0.f, PRISMO_PARAM_STEPPED},
    ENV_PARAMS("env2", "ENV 2", 5.f, 600.f, 0.3f, 400.f),
    ENV_PARAMS("env3", "ENV 3", 5.f, 1500.f, 0.f, 400.f),
    ENV_PARAMS("env4", "ENV 4", 5.f, 800.f, 0.f, 400.f),
    LFO_PARAMS("lfo1", "LFO 1", 2.f), LFO_PARAMS("lfo2", "LFO 2", 0.5f), LFO_PARAMS("lfo3", "LFO 3", 5.f),
    LFO_PARAMS("lfo4", "LFO 4", 0.1f), LFO_PARAMS("lfo5", "LFO 5", 1.f), LFO_PARAMS("lfo6", "LFO 6", 3.f),
    LFO_PARAMS("lfo7", "LFO 7", 0.25f), LFO_PARAMS("lfo8", "LFO 8", 7.f), LFO_PARAMS("lfo9", "LFO 9", 0.7f),
    LFO_PARAMS("lfo10", "LFO 10", 4.f),
    {"macro1", "MACRO 1", "", 0.f, 1.f, 0.f, 0}, {"macro2", "MACRO 2", "", 0.f, 1.f, 0.f, 0},
    {"macro3", "MACRO 3", "", 0.f, 1.f, 0.f, 0}, {"macro4", "MACRO 4", "", 0.f, 1.f, 0.f, 0},
    {"macro5", "MACRO 5", "", 0.f, 1.f, 0.f, 0}, {"macro6", "MACRO 6", "", 0.f, 1.f, 0.f, 0},
    {"macro7", "MACRO 7", "", 0.f, 1.f, 0.f, 0}, {"macro8", "MACRO 8", "", 0.f, 1.f, 0.f, 0},
    MOD_PARAMS(1), MOD_PARAMS(2), MOD_PARAMS(3), MOD_PARAMS(4), MOD_PARAMS(5), MOD_PARAMS(6), MOD_PARAMS(7),
    MOD_PARAMS(8), MOD_PARAMS(9), MOD_PARAMS(10), MOD_PARAMS(11), MOD_PARAMS(12), MOD_PARAMS(13), MOD_PARAMS(14),
    MOD_PARAMS(15), MOD_PARAMS(16), MOD_PARAMS(17), MOD_PARAMS(18), MOD_PARAMS(19), MOD_PARAMS(20), MOD_PARAMS(21),
    MOD_PARAMS(22), MOD_PARAMS(23), MOD_PARAMS(24), MOD_PARAMS(25), MOD_PARAMS(26), MOD_PARAMS(27), MOD_PARAMS(28),
    MOD_PARAMS(29), MOD_PARAMS(30), MOD_PARAMS(31), MOD_PARAMS(32), MOD_PARAMS(33), MOD_PARAMS(34), MOD_PARAMS(35),
    MOD_PARAMS(36), MOD_PARAMS(37), MOD_PARAMS(38), MOD_PARAMS(39), MOD_PARAMS(40), MOD_PARAMS(41), MOD_PARAMS(42),
    MOD_PARAMS(43), MOD_PARAMS(44), MOD_PARAMS(45), MOD_PARAMS(46), MOD_PARAMS(47), MOD_PARAMS(48), MOD_PARAMS(49),
    MOD_PARAMS(50), MOD_PARAMS(51), MOD_PARAMS(52), MOD_PARAMS(53), MOD_PARAMS(54), MOD_PARAMS(55), MOD_PARAMS(56),
    MOD_PARAMS(57), MOD_PARAMS(58), MOD_PARAMS(59), MOD_PARAMS(60), MOD_PARAMS(61), MOD_PARAMS(62), MOD_PARAMS(63),
    MOD_PARAMS(64),
    FX_PARAMS(1), FX_PARAMS(2), FX_PARAMS(3), FX_PARAMS(4), FX_PARAMS(5), FX_PARAMS(6), FX_PARAMS(7), FX_PARAMS(8),
    FX_PARAMS(9), FX_PARAMS(10), FX_PARAMS(11), FX_PARAMS(12),
    {"bus1_send", "BUS 1 SEND", "", 0.f, 1.f, 0.f, 0},
    {"bus2_send", "BUS 2 SEND", "", 0.f, 1.f, 0.f, 0},
    {"split_low", "SPLIT LOW", "Hz", 40.f, 2000.f, 200.f, PRISMO_PARAM_LOG},
    {"split_high", "SPLIT HIGH", "Hz", 500.f, 16000.f, 3000.f, PRISMO_PARAM_LOG},
    {"rack_drive", "RACK DRIVE", "dB", 0.f, 36.f, 0.f, 0},
    {"bus_return", "BUS RETURN", "AFTER|INTO", 0.f, 1.f, 0.f, PRISMO_PARAM_STEPPED},
    {"mod_wheel", "MOD WHEEL", "", 0.f, 1.f, 0.f, 0}, /* where the wheel sits: the MOD WHEEL source */
    {"split_slope", "SPLIT SLOPE", "12 dB|24 dB", 0.f, 1.f, 0.f, PRISMO_PARAM_STEPPED},
    {"out_gain", "OUTPUT", "dB", -12.f, 24.f, 0.f, 0}, /* after the rack: makeup past LEVEL at full */
    {"main_send", "MAIN", "", 0.f, 1.f, 1.f, 0}, /* how much of the voices goes straight to the main rack */
    {"drift", "DRIFT", "ct", 0.f, 30.f, 0.f, 0}, /* how far each unison copy wanders in pitch on its own */
    /* a source's own send to a bus, beside BUS 1 and 2 SEND (which send everything): the source as
     * the voice plays it, before the filters; a filter's is what comes out of it */
    {"a_bus1", "A > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"a_bus2", "A > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"b_bus1", "B > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"b_bus2", "B > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"c_bus1", "C > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"c_bus2", "C > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"sub_bus1", "SUB > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"sub_bus2", "SUB > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"noise_bus1", "NOISE > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"noise_bus2", "NOISE > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"f1_bus1", "F1 > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"f1_bus2", "F1 > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"f2_bus1", "F2 > BUS 1", "", 0.f, 1.f, 0.f, 0},
    {"f2_bus2", "F2 > BUS 2", "", 0.f, 1.f, 0.f, 0},
    {"f1_out", "F1 > MAIN", "", 0.f, 4.f, 1.f, 0}, /* at nothing a filter is heard only through its sends; past 1 louder */
    {"f2_out", "F2 > MAIN", "", 0.f, 4.f, 1.f, 0},
    {"amp_hold", "HOLD", "ms", 0.f, 5000.f, 0.f, 0},
    {"amp_curve_a", "CURVE A", "", -1.f, 1.f, 0.f, 0},
    {"amp_curve_d", "CURVE D", "", -1.f, 1.f, 0.f, 0},
    {"amp_curve_r", "CURVE R", "", -1.f, 1.f, 0.f, 0},
    {"rise_time", "RISE TIME", "ms", 10.f, 120000.f, 4000.f, PRISMO_PARAM_LOG},
    {"rise_sync", "RISE SYNC", "OFF|1 BEAT|2 BEATS|1 BAR|2 BARS|4 BARS|8 BARS|16 BARS|32 BARS", 0.f, 8.f, 0.f, PRISMO_PARAM_STEPPED},
    {"fall_time", "FALL TIME", "ms", 10.f, 30000.f, 500.f, PRISMO_PARAM_LOG},
    /* an LFO's RATE times 25, up to 1000 Hz: fast enough to be heard as a tone (not when it's in time) */
#define FAST_PARAM(n) {"lfo" #n "_fast", "LFO " #n " FAST", "OFF|ON", 0.f, 1.f, 0.f, PRISMO_PARAM_STEPPED}
    FAST_PARAM(1), FAST_PARAM(2), FAST_PARAM(3), FAST_PARAM(4), FAST_PARAM(5), FAST_PARAM(6), FAST_PARAM(7),
    FAST_PARAM(8), FAST_PARAM(9), FAST_PARAM(10),
    /* from an oscillator's own wavetable to its second one (prismo_load_morph), at the same POSITION */
    {"a_morph", "A MORPH", "", 0.f, 1.f, 0.f, 0},
    {"b_morph", "B MORPH", "", 0.f, 1.f, 0.f, 0},
    {"c_morph", "C MORPH", "", 0.f, 1.f, 0.f, 0},
    POLY_PARAMS(2.f, 400.f, 0.8f, 300.f),
};

/* ---- which parameters the host can move per note ------------------------------------------------
 * A matrix destination moves one voice's copy of a parameter; the ones named as a parameter is
 * labelled ("F1 CUTOFF", "ENV 2 ATTACK") are the parameters a host may move note by note. The
 * rack's destinations are the whole synth's, not a voice's, so they're left out. */
static signed short note_dest[P_COUNT];
static atomic_int note_dest_made;

static void make_note_dests(void) {
    static const char names[] = DESTS;
    for (int i = 0; i < P_COUNT; i++) note_dest[i] = -1;
    const char *s = names;
    for (int d = 0; d < D_COUNT && *s; d++) {
        const char *e = strchr(s, '|');
        size_t len = e ? (size_t)(e - s) : strlen(s);
        int found = -1, count = 0;
        for (int i = 0; i < P_COUNT && d > 0 && !dest_is_fx(d); i++)
            if (strlen(pe_params[i].label) == len && !strncmp(pe_params[i].label, s, len)) found = i, count++;
        if (count == 1) note_dest[found] = (signed short)d; /* a label two parameters share: neither */
        s = e ? e + 1 : s + len;
    }
}

int pe_note_dest(int param) {
    if (param < 0 || param >= P_COUNT) return -1;
    if (atomic_load_explicit(&note_dest_made, memory_order_acquire) != 2) {
        int expect = 0;
        if (atomic_compare_exchange_strong(&note_dest_made, &expect, 1)) {
            make_note_dests();
            atomic_store_explicit(&note_dest_made, 2, memory_order_release);
        } else {
            while (atomic_load_explicit(&note_dest_made, memory_order_acquire) != 2) {
            }
        }
    }
    return note_dest[param];
}
