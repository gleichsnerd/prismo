/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* clap_entry.c -- the one exported symbol. Kept apart from everything else so clap-wrapper can
 * compile it into each format it builds (CLAP, VST3, AU) around the same static library. */
#include "plugins.h"

static bool entry_init(const char *path) { return prismo_clap_init(path); }
static void entry_deinit(void) { prismo_clap_deinit(); }
static const void *entry_factory(const char *id) { return prismo_clap_factory(id); }

CLAP_EXPORT const clap_plugin_entry_t clap_entry = {CLAP_VERSION_INIT, entry_init, entry_deinit, entry_factory};
