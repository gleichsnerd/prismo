/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* entry.c -- the binary's front door: init, deinit and the factories (clap_entry itself is in
 * clap_entry.c, so clap-wrapper can build VST3 and AU around the same code). The plugin factory
 * makes Prismo and Prismo Kit; the preset-discovery factory shows the factory patches and kits
 * in a host's browser, with any patch files kept in ~/Documents/Prismo; and the AUv2 factory
 * info gives each plugin its Audio Unit codes. */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

#include "gui/canvas.h"
#include "plugins.h"
#include "util/audio.h"
#include "util/blob.h"
#include "util/json.h"

const pu_blob *pu_blob_find(const pu_blob *list, int count, const char *name) {
    for (int i = 0; i < count; i++) {
        const char *a = list[i].name, *b = name;
        while (*a && *b && (*a | 32) == (*b | 32)) a++, b++;
        if (!*a && !*b) return &list[i];
    }
    return NULL;
}

/* ---- plugins ------------------------------------------------------------------------------- */

static const clap_plugin_descriptor_t *const descriptors[] = {&sy_descriptor, &kit_descriptor, &sm_descriptor};
#define PLUGINS (sizeof descriptors / sizeof *descriptors)

static uint32_t plugin_count(const clap_plugin_factory_t *f) { return PLUGINS; }

static const clap_plugin_descriptor_t *plugin_descriptor(const clap_plugin_factory_t *f, uint32_t i) {
    return i < PLUGINS ? descriptors[i] : NULL;
}

static const clap_plugin_t *plugin_create(const clap_plugin_factory_t *f, const clap_host_t *host, const char *id) {
    if (!host || !id || !clap_version_is_compatible(host->clap_version)) return NULL;
    if (!strcmp(id, SY_ID)) return sy_create(host);
    if (!strcmp(id, KIT_ID)) return kit_create(host);
    if (!strcmp(id, SM_ID)) return sm_create(host);
    return NULL;
}

static const clap_plugin_factory_t plugin_factory = {plugin_count, plugin_descriptor, plugin_create};

/* ---- presets ------------------------------------------------------------------------------- */

static const clap_preset_discovery_provider_descriptor_t provider_desc = {
    CLAP_VERSION_INIT, "tech.normalvector.prismo.presets", "Prismo patches", PRISMO_VENDOR,
};

/* ~/Documents/Prismo, if there is one */
static char *user_folder(void) {
    const char *home = getenv("HOME");
#ifdef _WIN32
    if (!home) home = getenv("USERPROFILE");
#endif
    if (!home) return NULL;
    char *p = malloc(strlen(home) + 32);
    if (!p) return NULL;
    sprintf(p, "%s/Documents/Prismo", home);
    struct stat st;
    if (stat(p, &st) != 0 || !S_ISDIR(st.st_mode)) {
        free(p);
        return NULL;
    }
    return p;
}

static bool provider_init(const clap_preset_discovery_provider_t *p) {
    const clap_preset_discovery_indexer_t *ix = p->provider_data;
    clap_preset_discovery_filetype_t ft = {"Prismo patch", "A Prismo synth patch, kit or instrument (JSON)", "json"};
    ix->declare_filetype(ix, &ft);
    clap_preset_discovery_location_t factory = {
        CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT, "Prismo factory", CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, NULL,
    };
    ix->declare_location(ix, &factory);
    char *user = user_folder();
    if (user) {
        clap_preset_discovery_location_t mine = {CLAP_PRESET_DISCOVERY_IS_USER_CONTENT, "My Prismo patches",
                                                 CLAP_PRESET_DISCOVERY_LOCATION_FILE, user};
        ix->declare_location(ix, &mine);
        free(user);
    }
    return true;
}

static void provider_destroy(const clap_preset_discovery_provider_t *p) { free((void *)p); }

static void one(const clap_preset_discovery_metadata_receiver_t *r, const char *name, const char *key,
                const char *plugin_id, uint32_t flags) {
    if (!r->begin_preset(r, name, key)) return;
    clap_universal_plugin_id_t id = {"clap", plugin_id};
    r->add_plugin_id(r, &id);
    r->add_creator(r, PRISMO_VENDOR);
    r->set_flags(r, flags);
}

static bool provider_metadata(const clap_preset_discovery_provider_t *p, uint32_t kind, const char *location,
                              const clap_preset_discovery_metadata_receiver_t *r) {
    if (kind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN) {
        for (int i = 0; i < pu_factory_patches_count; i++)
            one(r, pu_factory_patches[i].name, pu_factory_patches[i].name, SY_ID, CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT);
        for (int i = 0; i < pu_factory_kits_count; i++)
            one(r, pu_factory_kits[i].name, pu_factory_kits[i].name, KIT_ID, CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT);
        for (int i = 0; i < sm_factory_count(); i++)
            one(r, sm_factory_name(i), sm_factory_name(i), SM_ID, CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT);
        return true;
    }
    if (kind != CLAP_PRESET_DISCOVERY_LOCATION_FILE || !location) return false;
    /* a patch file: which plugin plays it, and its name */
    size_t len;
    char *text = pu_read_file(location, (size_t)256 << 20, &len);
    js *doc = text ? js_parse(text, len) : NULL;
    free(text);
    const char *module = js_str(js_get(doc, "module")), *name = js_str(js_get(doc, "name"));
    bool ok = doc && js_get(doc, "values") &&
              (!module || !strcmp(module, "prism") || !strcmp(module, "kit") || !strcmp(module, "sampler"));
    if (ok) {
        const char *base = strrchr(location, '/');
        const char *id = !module || !strcmp(module, "prism") ? SY_ID : !strcmp(module, "kit") ? KIT_ID : SM_ID;
        one(r, name ? name : base ? base + 1 : location, NULL, id, CLAP_PRESET_DISCOVERY_IS_USER_CONTENT);
    }
    js_free(doc);
    return ok;
}

static const void *provider_extension(const clap_preset_discovery_provider_t *p, const char *id) { return NULL; }

static uint32_t preset_count(const clap_preset_discovery_factory_t *f) { return 1; }

static const clap_preset_discovery_provider_descriptor_t *preset_descriptor(const clap_preset_discovery_factory_t *f,
                                                                            uint32_t i) {
    return i == 0 ? &provider_desc : NULL;
}

static const clap_preset_discovery_provider_t *preset_create(const clap_preset_discovery_factory_t *f,
                                                             const clap_preset_discovery_indexer_t *ix,
                                                             const char *id) {
    if (!ix || !id || strcmp(id, provider_desc.id)) return NULL;
    clap_preset_discovery_provider_t *p = calloc(1, sizeof *p);
    if (!p) return NULL;
    p->desc = &provider_desc;
    p->provider_data = (void *)ix;
    p->init = provider_init;
    p->destroy = provider_destroy;
    p->get_metadata = provider_metadata;
    p->get_extension = provider_extension;
    return p;
}

static const clap_preset_discovery_factory_t preset_factory = {preset_count, preset_descriptor, preset_create};

/* ---- Audio Unit codes, read by clap-wrapper (clapwrapper/auv2.h, laid out the same in C) ---- */

typedef struct auv2_info {
    char au_type[5], au_subt[5];
} auv2_info;
typedef struct auv2_factory {
    const char *manufacturer_code, *manufacturer_name;
    bool (*get_auv2_info)(const struct auv2_factory *f, uint32_t index, auv2_info *info);
} auv2_factory;

static bool get_auv2(const auv2_factory *f, uint32_t i, auv2_info *info) {
    if (i >= PLUGINS) return false;
    memcpy(info->au_type, "aumu", 5);
    memcpy(info->au_subt, i == 0 ? "Prsm" : i == 1 ? "PKit" : "PSmp", 5);
    return true;
}

static const auv2_factory auv2 = {"NmVc", PRISMO_VENDOR, get_auv2};

/* ---- the entry point ------------------------------------------------------------------------- */

static int inits;

bool prismo_clap_init(const char *path) {
    if (inits++ == 0 && !sy_factory_init()) {
        inits = 0;
        return false;
    }
    return true;
}

void prismo_clap_deinit(void) {
    if (inits > 0 && --inits == 0) {
        sy_factory_deinit();
        sm_factory_free();
        pg_fonts_free();
    }
}

const void *prismo_clap_factory(const char *id) {
    if (!strcmp(id, CLAP_PLUGIN_FACTORY_ID)) return &plugin_factory;
    if (!strcmp(id, CLAP_PRESET_DISCOVERY_FACTORY_ID) || !strcmp(id, CLAP_PRESET_DISCOVERY_FACTORY_ID_COMPAT))
        return &preset_factory;
    if (!strcmp(id, "clap.plugin-factory-info-as-auv2.draft0")) return &auv2;
    return NULL;
}
