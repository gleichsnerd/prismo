/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* plugins.h -- the plugins in this one binary, for the entry point and the preset browser */
#ifndef PRISMO_PLUGINS_H
#define PRISMO_PLUGINS_H

#include <clap/clap.h>

#define PRISMO_VENDOR "Normal Vector"
#define PRISMO_URL "https://github.com/gleichsnerd/prismo"
#define PRISMO_PLUGIN_VERSION "0.3.0"

#define SY_ID "tech.normalvector.prismo"
#define KIT_ID "tech.normalvector.prismo.kit"
#define SM_ID "tech.normalvector.prismo.sampler"

extern const clap_plugin_descriptor_t sy_descriptor, kit_descriptor, sm_descriptor;
const clap_plugin_t *sy_create(const clap_host_t *host);
const clap_plugin_t *kit_create(const clap_host_t *host);
const clap_plugin_t *sm_create(const clap_host_t *host);
int sm_factory_count(void);
const char *sm_factory_name(int i);
void sm_factory_free(void);

/* the entry point's three functions (clap_entry.c wraps them) */
bool prismo_clap_init(const char *path);
void prismo_clap_deinit(void);
const void *prismo_clap_factory(const char *id);

/* once, from the entry point: decode the factory wavetables */
bool sy_factory_init(void);
void sy_factory_deinit(void);

#endif
