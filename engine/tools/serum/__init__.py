# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Serum 2 presets as Prism ones: read, understood, and written with the files they play.

    reading      the file itself
    meaning      what its controls are, and Prism's for the same
    measured     levels, times and curves, as Serum was heard to have them
    library      the tables, samples and impulses it names
    preset       the whole of it: oscillators, voice, rack and routes are a file each, and effects one effect
    files        what's written beside it
    loudness     how loud it plays
    batch        many at once

../serum_convert.py is the command.
"""
import sys
from pathlib import Path

TOOLS = Path(__file__).resolve().parent.parent
sys.path[:0] = [str(TOOLS), str(TOOLS.parent / "python")]     # sounds.py, and the engine

from .batch import convert_all
from .effects import DIST_FIT, fx_knobs
from .files import safe, sfz_note, sfz_regions, shape_ir, stand_in, write_ir, write_table
from .library import Library
from .loudness import LOUDNESS, loudness, prism_defaults
from .meaning import (
    CHORUS_FILT, CUT_MOD, DIVISION_BEATS, FILTER_TYPES, FX_TYPES, MS_GAIN_DB, NOISE_ROUTE, NOISE_WARP, PLACES,
    P_DESTS, P_SOURCES, ROUTES, ROUTE_DEFAULT, SELF_PD, SRC_MACRO, SRC_RANDOM, SUB_GAIN, WARPS, clamp,
    comb_gain_db, cutoff_hz, cutoff_scale, detune_wid, filter_type, norm_log,
)
from .measured import (
    ENV_LEVEL_CURVE, GR_RANDOM_DB, GR_RANDOM_W, HALL_MIXED, HALL_SIZE_RT, MB_OFFSET, MB_UP, chorus_mix,
    delay_mix, delay_ms, flanger_mix, fx_level_db, hall_mix, hall_out, reverb_rt, reverb_wet_db, route_bend,
    space_mix,
)
from .preset import Convert
from .reading import NotSerum, read, unpack_cbor
