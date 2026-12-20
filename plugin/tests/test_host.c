/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* test_host.c -- a small CLAP host that loads the built plugin the way a DAW would and checks
 * what it does: its descriptor and ports, every parameter, notes placed to the frame, note
 * expressions, MIDI, state as a patch, and loading state while it plays.
 *
 *     build/test_host build/prismo.clap */
#define _GNU_SOURCE
#include <clap/clap.h>
#ifdef _WIN32 /* the same tests on Windows (or under Wine) */
#include <direct.h>
#include <io.h>
#include <windows.h>
#define dlopen(path, flags) (void *)LoadLibraryA(path)
#define dlsym(lib, name) (void *)GetProcAddress((HMODULE)(lib), name)
#define dlclose(lib) FreeLibrary((HMODULE)(lib))
static const char *dlerror(void) { return "LoadLibrary failed"; }
#define mkdir(path, mode) _mkdir(path)
static char *mkdtemp(char *t) { return _mktemp(t) && _mkdir(t) == 0 ? t : NULL; }
#else
#include <dlfcn.h>
#endif
#include <math.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int checks, failures;
#define CHECK(c, ...)                                                   \
    do {                                                                \
        checks++;                                                       \
        if (!(c)) {                                                     \
            failures++;                                                 \
            printf("FAIL %s:%d: ", __FILE__, __LINE__);                 \
            printf(__VA_ARGS__);                                        \
            printf("\n");                                               \
        }                                                               \
    } while (0)

/* ---- the host ------------------------------------------------------------------------------- */

static int rescans;
static void hp_rescan(const clap_host_t *h, clap_param_rescan_flags f) { rescans++; }
static void hp_clear(const clap_host_t *h, clap_id id, clap_param_clear_flags f) {}
static void hp_flush(const clap_host_t *h) {}
static const clap_host_params_t host_params = {hp_rescan, hp_clear, hp_flush};

static int preset_loaded, preset_errors;
static void hpl_error(const clap_host_t *h, uint32_t kind, const char *loc, const char *key, int32_t e, const char *msg) {
    preset_errors++;
}
static void hpl_loaded(const clap_host_t *h, uint32_t kind, const char *loc, const char *key) { preset_loaded++; }
static const clap_host_preset_load_t host_preset = {hpl_error, hpl_loaded};

static const void *host_ext(const clap_host_t *h, const char *id) {
    if (!strcmp(id, CLAP_EXT_PARAMS)) return &host_params;
    if (!strcmp(id, CLAP_EXT_PRESET_LOAD)) return &host_preset;
    return NULL;
}
static void host_noop(const clap_host_t *h) {}
static const clap_host_t host = {
    CLAP_VERSION_INIT, NULL, "prismo test host", "Prismo", "", "0", host_ext, host_noop, host_noop, host_noop,
};

/* a list of events */
typedef struct evlist {
    union {
        clap_event_header_t h;
        clap_event_note_t note;
        clap_event_note_expression_t expr;
        clap_event_param_value_t param;
        clap_event_param_mod_t mod;
        clap_event_midi_t midi;
    } ev[64];
    uint32_t n;
} evlist;
static uint32_t ev_size(const clap_input_events_t *l) { return ((const evlist *)l->ctx)->n; }
static const clap_event_header_t *ev_get(const clap_input_events_t *l, uint32_t i) {
    return &((const evlist *)l->ctx)->ev[i].h;
}
/* what the plugin sends back: NOTE_END, for now */
static struct {
    uint16_t type;
    uint32_t time;
    int32_t note_id;
    int16_t key;
} sent[256];
static int nsent;
static bool ev_push(const clap_output_events_t *l, const clap_event_header_t *e) {
    if (nsent < 256) {
        sent[nsent].type = e->type, sent[nsent].time = e->time, sent[nsent].note_id = -1, sent[nsent].key = -1;
        if (e->type == CLAP_EVENT_NOTE_END) {
            const clap_event_note_t *n = (const clap_event_note_t *)e;
            sent[nsent].note_id = n->note_id, sent[nsent].key = n->key;
        }
        nsent++;
    }
    return true;
}

static void note(evlist *l, uint16_t type, uint32_t time, int key, int32_t id, double vel) {
    clap_event_note_t *e = &l->ev[l->n++].note;
    memset(e, 0, sizeof *e);
    e->header = (clap_event_header_t){sizeof *e, time, CLAP_CORE_EVENT_SPACE_ID, type, 0};
    e->note_id = id;
    e->port_index = 0;
    e->channel = 0;
    e->key = (int16_t)key;
    e->velocity = vel;
}
static void expr(evlist *l, uint32_t time, int id_kind, int key, int32_t note_id, double v) {
    clap_event_note_expression_t *e = &l->ev[l->n++].expr;
    memset(e, 0, sizeof *e);
    e->header = (clap_event_header_t){sizeof *e, time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_NOTE_EXPRESSION, 0};
    e->expression_id = id_kind;
    e->note_id = note_id;
    e->key = (int16_t)key;
    e->channel = -1;
    e->port_index = -1;
    e->value = v;
}
static void param(evlist *l, uint32_t time, clap_id id, double v) {
    clap_event_param_value_t *e = &l->ev[l->n++].param;
    memset(e, 0, sizeof *e);
    e->header = (clap_event_header_t){sizeof *e, time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, 0};
    e->param_id = id;
    e->note_id = -1;
    e->key = e->channel = e->port_index = -1;
    e->value = v;
}
static void midi(evlist *l, uint32_t time, uint8_t a, uint8_t b, uint8_t c) {
    clap_event_midi_t *e = &l->ev[l->n++].midi;
    e->header = (clap_event_header_t){sizeof *e, time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_MIDI, 0};
    e->port_index = 0;
    e->data[0] = a;
    e->data[1] = b;
    e->data[2] = c;
}

#define BLOCK 256
static float outL[BLOCK], outR[BLOCK];

/* one block: `frames` frames with the events in `l` (which is emptied) */
static clap_process_status run(const clap_plugin_t *p, evlist *l, uint32_t frames, double tempo) {
    static evlist empty;
    if (!l) l = &empty;
    float *chans[2] = {outL, outR};
    for (int i = 0; i < BLOCK; i++) outL[i] = outR[i] = 12345.f; /* catch frames never written */
    clap_audio_buffer_t out = {chans, NULL, 2, 0, 0};
    clap_input_events_t in = {l, ev_size, ev_get};
    clap_output_events_t oe = {NULL, ev_push};
    clap_event_transport_t tr;
    memset(&tr, 0, sizeof tr);
    tr.header = (clap_event_header_t){sizeof tr, 0, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_TRANSPORT, 0};
    tr.flags = CLAP_TRANSPORT_HAS_TEMPO;
    tr.tempo = tempo;
    clap_process_t proc = {-1, frames, &tr, NULL, &out, 0, 1, &in, &oe};
    clap_process_status s = p->process(p, &proc);
    l->n = 0;
    return s;
}

static double block_energy(uint32_t from, uint32_t to) {
    double e = 0;
    for (uint32_t i = from; i < to; i++) e += (double)outL[i] * outL[i] + (double)outR[i] * outR[i];
    return e;
}

/* ---- streams --------------------------------------------------------------------------------- */

typedef struct mem {
    char *s;
    size_t len, cap, pos;
} mem;
static int64_t mem_write(const clap_ostream_t *o, const void *b, uint64_t n) {
    mem *m = o->ctx;
    if (m->len + n > m->cap) {
        m->cap = (m->len + n) * 2;
        m->s = realloc(m->s, m->cap);
    }
    memcpy(m->s + m->len, b, n);
    m->len += n;
    return (int64_t)n;
}
static int64_t mem_read(const clap_istream_t *i, void *b, uint64_t n) {
    mem *m = i->ctx;
    uint64_t left = m->len - m->pos;
    if (n > left) n = left;
    if (n > 7) n = 7; /* a host may hand state over in small pieces */
    memcpy(b, m->s + m->pos, n);
    m->pos += n;
    return (int64_t)n;
}
static bool load_text(const clap_plugin_state_t *st, const clap_plugin_t *p, const char *text) {
    mem m = {(char *)text, strlen(text), 0, 0};
    clap_istream_t in = {&m, mem_read};
    return st->load(p, &in);
}

/* ---- the checks -------------------------------------------------------------------------------- */

static clap_id find_param(const clap_plugin_params_t *pp, const clap_plugin_t *p, const char *name) {
    clap_param_info_t info;
    for (uint32_t i = 0; i < pp->count(p); i++)
        if (pp->get_info(p, i, &info) && !strcmp(info.name, name)) return info.id;
    return CLAP_INVALID_ID;
}

static double value(const clap_plugin_params_t *pp, const clap_plugin_t *p, clap_id id) {
    double v = NAN;
    pp->get_value(p, id, &v);
    return v;
}

/* render a held note for a while and return the left channel's zero crossings */
static int crossings(const clap_plugin_t *p, evlist *l, int blocks) {
    int n = 0;
    float last = 0;
    for (int b = 0; b < blocks; b++) {
        run(p, l, BLOCK, 120);
        for (int i = 0; i < BLOCK; i++) {
            if ((last < 0) != (outL[i] < 0) && b > 4) n++;
            last = outL[i];
        }
    }
    return n;
}

static const clap_plugin_t *make(const clap_plugin_factory_t *f) {
    const clap_plugin_t *p = f->create_plugin(f, &host, "tech.normalvector.prismo");
    if (p && !p->init(p)) return NULL;
    return p;
}

#include "more_tests.inc"

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    const char *path = argc > 1 ? argv[1] : "build/prismo.clap";
    void *lib = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        printf("can't load %s: %s\n", path, dlerror());
        return 1;
    }
    const clap_plugin_entry_t *entry = dlsym(lib, "clap_entry");
    CHECK(entry, "no clap_entry");
    CHECK(clap_version_is_compatible(entry->clap_version), "incompatible clap version");
    CHECK(dlsym(lib, "prismo_new") == NULL, "the engine's symbols leak out of the plugin");
    CHECK(entry->init(path), "entry init");
    const clap_plugin_factory_t *f = entry->get_factory(CLAP_PLUGIN_FACTORY_ID);
    CHECK(f && f->get_plugin_count(f) == 3, "three plugins");
    const clap_plugin_descriptor_t *d = f->get_plugin_descriptor(f, 0);
    CHECK(d && !strcmp(d->id, "tech.normalvector.prismo") && !strcmp(d->name, "Prismo"), "descriptor");
    CHECK(d->features && !strcmp(d->features[0], CLAP_PLUGIN_FEATURE_INSTRUMENT), "an instrument");
    CHECK(f->create_plugin(f, &host, "someone.else") == NULL, "refuses an unknown id");

    const clap_plugin_t *p = make(f);
    CHECK(p, "create + init");

    /* ports */
    const clap_plugin_audio_ports_t *ap = p->get_extension(p, CLAP_EXT_AUDIO_PORTS);
    const clap_plugin_note_ports_t *np = p->get_extension(p, CLAP_EXT_NOTE_PORTS);
    CHECK(ap && ap->count(p, true) == 0 && ap->count(p, false) == 1, "audio ports: one out");
    clap_audio_port_info_t api;
    CHECK(ap->get(p, 0, false, &api) && api.channel_count == 2 && !strcmp(api.port_type, CLAP_PORT_STEREO),
          "stereo out");
    clap_note_port_info_t npi;
    CHECK(np && np->count(p, true) == 1 && np->get(p, 0, true, &npi), "one note port in");
    CHECK((npi.supported_dialects & CLAP_NOTE_DIALECT_MIDI_MPE) && npi.preferred_dialect == CLAP_NOTE_DIALECT_CLAP,
          "note dialects");
    CHECK(p->get_extension(p, "clap.nothing") == NULL, "unknown extension");

    /* parameters */
    const clap_plugin_params_t *pp = p->get_extension(p, CLAP_EXT_PARAMS);
    const clap_plugin_state_t *st = p->get_extension(p, CLAP_EXT_STATE);
    CHECK(pp && st, "params and state");
    uint32_t pc = pp->count(p);
    CHECK(pc > 300, "every engine parameter (%u)", pc);
    clap_id *ids = calloc(pc, sizeof *ids);
    int bad_info = 0, dup = 0, bad_default = 0, bad_text = 0;
    for (uint32_t i = 0; i < pc; i++) {
        clap_param_info_t info;
        if (!pp->get_info(p, i, &info) || info.id == CLAP_INVALID_ID || !info.name[0] ||
            info.min_value > info.max_value || info.default_value < info.min_value ||
            info.default_value > info.max_value) {
            bad_info++;
            continue;
        }
        ids[i] = info.id;
        for (uint32_t j = 0; j < i; j++) dup += ids[j] == info.id;
        if (value(pp, p, info.id) != info.default_value) bad_default++;
        /* text and back, for every parameter at its default and at its ends */
        double probes[3] = {info.default_value, info.min_value, info.max_value};
        for (int k = 0; k < 3; k++) {
            char text[64];
            double back;
            if (!pp->value_to_text(p, info.id, probes[k], text, sizeof text) ||
                !pp->text_to_value(p, info.id, text, &back) ||
                fabs(back - probes[k]) > 1e-3 * (fabs(probes[k]) + 1) + ((info.flags & CLAP_PARAM_IS_STEPPED) ? 0 : 0.06 * fabs(probes[k]) + 0.001)) {
                if (bad_text++ < 5) printf("  text round trip: %s %g -> '%s' -> %g\n", info.name, probes[k], text, back);
            }
        }
    }
    CHECK(!bad_info, "%d parameters with bad info", bad_info);
    CHECK(!dup, "%d colliding ids", dup);
    CHECK(!bad_default, "%d parameters not at their default", bad_default);
    CHECK(!bad_text, "%d text round trips off", bad_text);
    clap_param_info_t info;
    CHECK(!pp->get_info(p, pc, &info), "no parameter past the end");
    CHECK(!pp->get_value(p, 12345, &(double){0}), "no value for an unknown id");

    clap_id f1_type = find_param(pp, p, "F1 TYPE"), level = find_param(pp, p, "LEVEL");
    CHECK(f1_type != CLAP_INVALID_ID && level != CLAP_INVALID_ID, "find F1 TYPE and LEVEL");
    char text[64];
    double v;
    CHECK(pp->text_to_value(p, f1_type, "LADDER", &v) && pp->value_to_text(p, f1_type, v, text, sizeof text) &&
              !strcmp(text, "LADDER"),
          "a choice by name (%s)", text);

    /* ids are hashes of the engine's names: pinned, so saved automation never moves */
    clap_param_info_t first;
    pp->get_info(p, 0, &first);
    printf("  first parameter %s -> id %u\n", first.name, first.id);

    /* a parameter set before activation sticks */
    evlist l = {0};
    param(&l, 0, level, 0.5);
    clap_input_events_t in = {&l, ev_size, ev_get};
    clap_output_events_t oe = {NULL, ev_push};
    pp->flush(p, &in, &oe);
    l.n = 0;
    CHECK(fabs(value(pp, p, level) - 0.5) < 1e-6, "flush before activation");

    /* play */
    CHECK(p->activate(p, 48000, 1, BLOCK), "activate");
    CHECK(p->start_processing(p), "start");
    CHECK(run(p, NULL, BLOCK, 120) == CLAP_PROCESS_CONTINUE, "process");
    CHECK(block_energy(0, BLOCK) == 0, "silence before a note");

    note(&l, CLAP_EVENT_NOTE_ON, 37, 60, 1, 1.0);
    run(p, &l, BLOCK, 120);
    CHECK(block_energy(0, 37) == 0, "nothing before the note's frame");
    CHECK(block_energy(37, BLOCK) > 0, "sound from the note's frame");
    int first_sound = -1;
    for (int i = 0; i < BLOCK && first_sound < 0; i++)
        if (outL[i] != 0 || outR[i] != 0) first_sound = i;
    CHECK(first_sound >= 37 && first_sound < 40, "the note starts at frame 37 (%d)", first_sound);
    int unwritten = 0;
    for (int i = 0; i < BLOCK; i++) unwritten += outL[i] == 12345.f || outR[i] == 12345.f;
    CHECK(!unwritten, "every frame written");

    for (int b = 0; b < 4; b++) run(p, NULL, BLOCK, 140);
    double held = block_energy(0, BLOCK);
    CHECK(held > 0, "the note holds");
    note(&l, CLAP_EVENT_NOTE_OFF, 0, 60, 1, 0);
    run(p, &l, BLOCK, 140);
    for (int b = 0; b < 400; b++) run(p, NULL, BLOCK, 140);
    CHECK(block_energy(0, BLOCK) < 1e-9, "the note releases");

    /* odd block sizes, including one past what we were promised */
    note(&l, CLAP_EVENT_NOTE_ON, 0, 64, 2, 0.8);
    CHECK(run(p, &l, 1, 120) == CLAP_PROCESS_CONTINUE, "a one-frame block");
    CHECK(run(p, NULL, 77, 120) == CLAP_PROCESS_CONTINUE, "a 77-frame block");
    note(&l, CLAP_EVENT_NOTE_OFF, 0, 64, 2, 0);
    run(p, &l, BLOCK, 120);
    p->reset(p);
    run(p, NULL, BLOCK, 120);
    CHECK(block_energy(0, BLOCK) == 0, "reset is silent");

    /* note expression: a +12 tuning doubles the pitch of its note only */
    note(&l, CLAP_EVENT_NOTE_ON, 0, 57, 7, 1.0);
    int base = crossings(p, &l, 24);
    expr(&l, 0, CLAP_NOTE_EXPRESSION_TUNING, -1, 7, 12.0); /* by note id */
    run(p, &l, BLOCK, 120);
    int up = crossings(p, NULL, 24);
    CHECK(up > base * 1.8 && up < base * 2.2, "tuning +12 doubles the pitch (%d -> %d)", base, up);
    expr(&l, 0, CLAP_NOTE_EXPRESSION_TUNING, 58, -1, -12.0); /* a key that isn't playing */
    run(p, &l, BLOCK, 120);
    int same = crossings(p, NULL, 24);
    CHECK(abs(same - up) <= up / 20, "another key's expression leaves it alone (%d, %d)", up, same);
    expr(&l, 0, CLAP_NOTE_EXPRESSION_PRESSURE, -1, -1, 0.7);
    expr(&l, 0, CLAP_NOTE_EXPRESSION_BRIGHTNESS, 57, -1, 0.3);
    CHECK(run(p, &l, BLOCK, 120) == CLAP_PROCESS_CONTINUE, "pressure and brightness");
    note(&l, CLAP_EVENT_NOTE_CHOKE, 0, -1, -1, 0);
    run(p, &l, BLOCK, 120);
    p->reset(p);

    /* MIDI, and MPE bend on a member channel */
    midi(&l, 10, 0x91, 57, 100);
    int mbase = crossings(p, &l, 24);
    CHECK(mbase > 0, "a MIDI note plays");
    midi(&l, 0, 0xe1, 0x7f, 0x7f); /* channel 2, bend almost all the way up: about +48 */
    run(p, &l, BLOCK, 120);
    int mup = crossings(p, NULL, 24);
    CHECK(mup > mbase * 4, "an MPE member bend moves its note (%d -> %d)", mbase, mup);
    midi(&l, 0, 0xb0, 123, 0);
    run(p, &l, BLOCK, 120);
    p->reset(p);

    /* a parameter in the middle of a block */
    param(&l, 100, level, 0.25);
    run(p, &l, BLOCK, 120);
    CHECK(fabs(value(pp, p, level) - 0.25) < 1e-6, "a parameter event");

    /* state: save, change, load; and a patch from the factory loads */
    mem m = {0};
    clap_ostream_t os = {&m, mem_write};
    CHECK(st->save(p, &os), "save");
    m.s = realloc(m.s, m.len + 1);
    m.s[m.len] = 0;
    CHECK(strstr(m.s, "\"module\": \"prism\"") && strstr(m.s, "\"level\": 0.25"), "the state is a patch");
    param(&l, 0, level, 0.9);
    param(&l, 0, f1_type, 3);
    run(p, &l, BLOCK, 120);
    rescans = 0;
    CHECK(load_text(st, p, m.s), "load");
    CHECK(fabs(value(pp, p, level) - 0.25) < 1e-6, "load brings the value back (%g)", value(pp, p, level));
    clap_param_info_t f1info;
    for (uint32_t i = 0; i < pc; i++)
        if (pp->get_info(p, i, &f1info) && f1info.id == f1_type) break;
    CHECK(value(pp, p, f1_type) == f1info.default_value, "and the rest");
    CHECK(rescans == 1, "the host is told to rescan");
    run(p, NULL, BLOCK, 120); /* taken in by the audio thread */
    CHECK(fabs(value(pp, p, level) - 0.25) < 1e-6, "after the audio thread takes it");

    CHECK(!load_text(st, p, "not json"), "refuses junk");
    CHECK(!load_text(st, p, "{\"version\":1,\"module\":\"kit\",\"values\":{}}"), "refuses another module's patch");
    CHECK(!load_text(st, p, "{\"values\":{\"level\":0.3"), "refuses a cut-off patch");
    CHECK(load_text(st, p,
                    "{\"version\": 2, \"future\": [1, {\"a\": null}], \"values\": {\"level\": 0.3, "
                    "\"not_a_param\": {\"x\": [true]}, \"f1_type\": 99}, \"wavetables\": {\"a\": \"Formant\"}}"),
          "skips keys it doesn't know");
    run(p, NULL, BLOCK, 120);
    CHECK(fabs(value(pp, p, level) - 0.3) < 1e-6, "level from the patch");
    CHECK(value(pp, p, f1_type) > 0 && value(pp, p, f1_type) < 99, "an out-of-range value is clamped");

    FILE *fp = fopen("../engine/presets/Glass pad.json", "rb");
    if (fp) {
        char *buf = calloc(1, 1 << 16);
        size_t n = fread(buf, 1, (1 << 16) - 1, fp);
        fclose(fp);
        buf[n] = 0;
        CHECK(load_text(st, p, buf), "a factory patch loads as state");
        CHECK(fabs(value(pp, p, level) - 0.7) < 1e-6, "with its values (%g)", value(pp, p, level));
        free(buf);
    }

    /* load while inactive, then activate: the engine starts with it */
    p->stop_processing(p);
    p->deactivate(p);
    CHECK(load_text(st, p, "{\"values\":{\"level\":0.42}}"), "load while inactive");
    CHECK(fabs(value(pp, p, level) - 0.42) < 1e-6, "taken at once");
    CHECK(p->activate(p, 44100, 1, BLOCK) && p->start_processing(p), "activate again at 44.1k");
    note(&l, CLAP_EVENT_NOTE_ON, 0, 60, 1, 1.0);
    run(p, &l, BLOCK, 120);
    CHECK(block_energy(0, BLOCK) > 0, "plays after reactivating");
    p->stop_processing(p);
    p->deactivate(p);
    p->destroy(p);

    /* two instances given the same events agree */
    const clap_plugin_t *a = make(f), *b = make(f);
    a->activate(a, 48000, 1, BLOCK);
    b->activate(b, 48000, 1, BLOCK);
    float ra[BLOCK * 8], rb[BLOCK * 8];
    for (int blk = 0; blk < 8; blk++) {
        if (!blk) note(&l, CLAP_EVENT_NOTE_ON, 3, 48, 1, 0.9);
        run(a, &l, BLOCK, 120);
        memcpy(ra + blk * BLOCK, outL, sizeof outL);
        if (!blk) note(&l, CLAP_EVENT_NOTE_ON, 3, 48, 1, 0.9);
        run(b, &l, BLOCK, 120);
        memcpy(rb + blk * BLOCK, outL, sizeof outL);
    }
    CHECK(!memcmp(ra, rb, sizeof ra), "deterministic");
    a->deactivate(a);
    b->deactivate(b);
    a->destroy(a);
    b->destroy(b);

    free(ids);
    free(m.s);
    test_tables_and_samples(f);
    test_modulation(f);
    test_presets(entry, f);
    test_kit(f);
    test_threads(f);
    test_sampler(f);
    entry->deinit();
    dlclose(lib);
    printf("%d checks, %d failed\n", checks, failures);
    return failures != 0;
}
