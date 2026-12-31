# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""What the handheld and the DAW agree on about a set (a .prismo file, see docs/set-format.md):
the numbers and names in one that set_writer.py puts there and set_reader.py looks for.
"""
VERSION = 3                      # of the format: the newest it reads, and what it writes
ECHO, ROOM = 90, 91              # the returns' ids
SILENT = -60.0
DUCK_FROM, DUCK_BY = -18.0, .6    # a compressor's threshold, for a track that makes room for the kick by so many dB
SHELF = "Samples"                # where instruments go beside a set, as the DAW has them
RECORDINGS = "Recordings"        # and where recordings do
