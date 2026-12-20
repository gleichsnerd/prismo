/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* blob.h -- files the plugin carries inside it (made by tools/embed.c at build time) */
#ifndef PU_BLOB_H
#define PU_BLOB_H

#include <stddef.h>

typedef struct pu_blob {
    const char *name; /* the file's name without its folder or extension */
    const unsigned char *data;
    size_t size;      /* data has a 0 after it, so text can be read as a string */
} pu_blob;

extern const pu_blob pu_factory_tables[];   /* engine/wavetables/ *.wav */
extern const int pu_factory_tables_count;
extern const pu_blob pu_factory_patches[];  /* engine/presets/ *.json */
extern const int pu_factory_patches_count;
extern const pu_blob pu_factory_kits[];     /* plugin/kits/ *.json */
extern const int pu_factory_kits_count;
extern const pu_blob pu_fonts[];            /* plugin/third_party/fonts/ *.ttf */
extern const int pu_fonts_count;

/* A blob by name (case-insensitive), or NULL. */
const pu_blob *pu_blob_find(const pu_blob *list, int count, const char *name);

#endif
