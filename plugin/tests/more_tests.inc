/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* more_tests.inc -- part of test_host.c: wavetables and samples, host modulation, presets, and
 * Prismo Kit. Included by test_host.c, which has the host, the event lists and the helpers. */

static const clap_plugin_t *make_id(const clap_plugin_factory_t *f, const char *id) {
    const clap_plugin_t *p = f->create_plugin(f, &host, id);
    if (p && !p->init(p)) return NULL;
    return p;
}

static void param_mod(evlist *l, uint32_t time, clap_id id, double amount) {
    clap_event_param_mod_t *e = &l->ev[l->n++].mod;
    memset(e, 0, sizeof *e);
    e->header = (clap_event_header_t){sizeof *e, time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_MOD, 0};
    e->param_id = id;
    e->note_id = -1;
    e->key = e->channel = e->port_index = -1;
    e->amount = amount;
}

static char *save_text(const clap_plugin_state_t *st, const clap_plugin_t *p) {
    mem m = {0};
    clap_ostream_t os = {&m, mem_write};
    if (!st->save(p, &os)) {
        free(m.s);
        return NULL;
    }
    m.s = realloc(m.s, m.len + 1);
    m.s[m.len] = 0;
    return m.s;
}

/* a little WAV file: 16-bit PCM, or 32-bit float, with an optional clm chunk */
static void write_wav(const char *path, const float *data, int frames, int ch, int rate, int cycle, bool f32) {
    FILE *fp = fopen(path, "wb");
    int bytes = f32 ? 4 : 2;
    uint32_t dlen = (uint32_t)(frames * ch * bytes), clm = cycle ? 36 : 0;
    uint32_t riff = 4 + 24 + (clm ? 8 + clm : 0) + 8 + dlen;
    uint16_t fmt = f32 ? 3 : 1, chs = (uint16_t)ch, align = (uint16_t)(ch * bytes), bits = (uint16_t)(bytes * 8);
    uint32_t r = (uint32_t)rate, br = r * align, sixteen = 16;
    fwrite("RIFF", 1, 4, fp), fwrite(&riff, 4, 1, fp), fwrite("WAVEfmt ", 1, 8, fp), fwrite(&sixteen, 4, 1, fp);
    fwrite(&fmt, 2, 1, fp), fwrite(&chs, 2, 1, fp), fwrite(&r, 4, 1, fp), fwrite(&br, 4, 1, fp);
    fwrite(&align, 2, 1, fp), fwrite(&bits, 2, 1, fp);
    if (clm) {
        char c[36] = {0};
        snprintf(c, sizeof c, "<!>%d 00000000 wavetable", cycle);
        fwrite("clm ", 1, 4, fp), fwrite(&clm, 4, 1, fp), fwrite(c, 1, 36, fp);
    }
    fwrite("data", 1, 4, fp), fwrite(&dlen, 4, 1, fp);
    for (int i = 0; i < frames * ch; i++) {
        if (f32) fwrite(&data[i], 4, 1, fp);
        else {
            int16_t v = (int16_t)lrintf(data[i] * 32767.f);
            fwrite(&v, 2, 1, fp);
        }
    }
    fclose(fp);
}

static void write_text(const char *path, const char *text) {
    FILE *fp = fopen(path, "wb");
    fputs(text, fp);
    fclose(fp);
}

static char tmpdir[64];

static void make_files(void) {
    snprintf(tmpdir, sizeof tmpdir, "/tmp/prismo-test-XXXXXX");
    if (!mkdtemp(tmpdir)) return;
    char path[256];
    snprintf(path, sizeof path, "%s/tables", tmpdir);
    mkdir(path, 0755);
    /* a four-frame table, from a sine to something brighter */
    static float table[4 * 2048];
    for (int f = 0; f < 4; f++)
        for (int i = 0; i < 2048; i++) {
            float ph = (float)i / 2048.f;
            table[f * 2048 + i] = (1 - f / 3.f) * sinf(6.2831853f * ph) + f / 3.f * (2 * ph - 1);
        }
    snprintf(path, sizeof path, "%s/tables/ramp.wav", tmpdir);
    write_wav(path, table, 4 * 2048, 1, 44100, 2048, true);
    /* a stereo sample: half a second of A3 */
    static float sample[2 * 24000];
    for (int i = 0; i < 24000; i++) {
        sample[2 * i] = 0.5f * sinf(6.2831853f * 220.f * i / 48000.f);
        sample[2 * i + 1] = 0.4f * sinf(6.2831853f * 220.f * i / 48000.f + 0.3f);
    }
    snprintf(path, sizeof path, "%s/a3.wav", tmpdir);
    write_wav(path, sample, 24000, 2, 48000, 0, false);
    snprintf(path, sizeof path, "%s/patch.json", tmpdir);
    write_text(path, "{\"version\": 1, \"module\": \"prism\", \"name\": \"From files\",\n"
                     " \"values\": {\"b_type\": 1, \"b_level\": 0.8, \"a_position\": 0.5},\n"
                     " \"wavetables\": {\"a\": \"tables/ramp.wav\", \"c\": \"Bell\"},\n"
                     " \"samples\": {\"b\": {\"file\": \"a3.wav\", \"root\": 57}}}\n");
    snprintf(path, sizeof path, "%s/kit.json", tmpdir);
    write_text(path, "{\"version\": 1, \"module\": \"kit\", \"name\": \"Sampled\",\n"
                     " \"values\": {\"volume\": 0},\n"
                     " \"pads\": [{\"name\": \"Tone\", \"note\": 40, \"values\": {\"model\": 0, \"decay\": 0.2},\n"
                     "            \"layers\": [{\"file\": \"a3.wav\", \"vel_lo\": 0, \"vel_hi\": 1}]}],\n"
                     " \"patterns\": [{\"length\": 8, \"steps\": [[0, 0, 1, 1, 0, 1, 0], [0, 4, 0.5, 1, 0, 2, 0]]}]}\n");
}

static void remove_files(void) {
    const char *names[] = {"tables/ramp.wav", "tables", "a3.wav", "patch.json", "kit.json", ""};
    char path[256];
    for (int i = 0; i < 6; i++) {
        snprintf(path, sizeof path, "%s/%s", tmpdir, names[i]);
        if (i == 1 || i == 5) rmdir(path);
        else unlink(path);
    }
}

static double param_value_of(const clap_plugin_params_t *pp, const clap_plugin_t *p, const char *name) {
    return value(pp, p, find_param(pp, p, name));
}

/* render a note for a while into buf (BLOCK * blocks floats, left channel) */
static void play_into(const clap_plugin_t *p, float *buf, int blocks, int key) {
    evlist l = {0};
    note(&l, CLAP_EVENT_NOTE_ON, 0, key, 1, 1.0);
    for (int b = 0; b < blocks; b++) {
        run(p, b ? NULL : &l, BLOCK, 120);
        memcpy(buf + b * BLOCK, outL, sizeof outL);
    }
    note(&l, CLAP_EVENT_NOTE_OFF, 0, key, 1, 0);
    run(p, &l, BLOCK, 120);
    p->reset(p);
}

/* let tables being built on their own threads finish and go in */
static void settle(const clap_plugin_t *p) {
    for (int i = 0; i < 40; i++) {
        run(p, NULL, BLOCK, 120);
        usleep(2000);
    }
    p->reset(p);
}

static void test_tables_and_samples(const clap_plugin_factory_t *f) {
    printf("-- wavetables and samples\n");
    make_files();
    const clap_plugin_t *p = make_id(f, "tech.normalvector.prismo");
    const clap_plugin_params_t *pp = p->get_extension(p, CLAP_EXT_PARAMS);
    const clap_plugin_state_t *st = p->get_extension(p, CLAP_EXT_STATE);
    const clap_plugin_preset_load_t *pl = p->get_extension(p, CLAP_EXT_PRESET_LOAD);
    CHECK(pl, "preset load");
    clap_id a_table = find_param(pp, p, "A TABLE");
    CHECK(a_table != CLAP_INVALID_ID && find_param(pp, p, "C TABLE") != CLAP_INVALID_ID, "a table choice per oscillator");
    char text[64];
    double v;
    CHECK(pp->value_to_text(p, a_table, 0, text, sizeof text) && !strcmp(text, "BUILT-IN"), "built in first (%s)", text);
    CHECK(pp->text_to_value(p, a_table, "formant", &v) && v == 2, "a factory table by name (%g)", v);
    CHECK(pp->text_to_value(p, a_table, "PATCH", &v) && v == 6, "and the patch's own last (%g)", v);

    /* a note's random phases depend on the notes before it, so each sound is compared on an
     * instance that has played nothing else */
    static float base[BLOCK * 16], other[BLOCK * 16], again[BLOCK * 16];
    const clap_plugin_t *z = make_id(f, "tech.normalvector.prismo");
    z->activate(z, 48000, 1, BLOCK);
    z->start_processing(z);
    play_into(z, base, 16, 48);
    z->stop_processing(z), z->deactivate(z), z->destroy(z);

    p->activate(p, 48000, 1, BLOCK);
    p->start_processing(p);
    evlist l = {0};
    param(&l, 0, a_table, 2);
    run(p, &l, BLOCK, 120);
    settle(p);
    param(&l, 0, a_table, 0);
    run(p, &l, BLOCK, 120);
    settle(p);
    play_into(p, again, 16, 48);
    CHECK(memcmp(base, again, sizeof base) == 0, "BUILT-IN after another table is the built-in table exactly");

    z = make_id(f, "tech.normalvector.prismo");
    const clap_plugin_params_t *zp = z->get_extension(z, CLAP_EXT_PARAMS);
    l.n = 0;
    param(&l, 0, a_table, 2);
    zp->flush(z, &(clap_input_events_t){&l, ev_size, ev_get}, &(clap_output_events_t){NULL, ev_push});
    l.n = 0;
    z->activate(z, 48000, 1, BLOCK);
    z->start_processing(z);
    play_into(z, other, 16, 48);
    z->stop_processing(z), z->deactivate(z), z->destroy(z);
    CHECK(memcmp(base, other, sizeof base) != 0, "a factory table changes the sound");

    param(&l, 0, a_table, 2);
    run(p, &l, BLOCK, 120);
    char *s1 = save_text(st, p);
    CHECK(s1 && strstr(s1, "\"wavetables\": {\n  \"a\": \"Formant\""), "a factory table is saved by name");
    CHECK(s1 && !strstr(s1, "a_table"), "table choices stay out of the values (engine patches agree)");

    /* a patch file naming a WAV table, a factory table and a sample beside it */
    char path[256];
    snprintf(path, sizeof path, "%s/patch.json", tmpdir);
    preset_loaded = preset_errors = 0;
    CHECK(pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_FILE, path, NULL), "load a patch file");
    CHECK(preset_loaded == 1 && preset_errors == 0, "the host is told it loaded");
    run(p, NULL, BLOCK, 120);
    CHECK(value(pp, p, a_table) == 6, "A plays the patch's table (%g)", value(pp, p, a_table));
    CHECK(param_value_of(pp, p, "C TABLE") == 1, "C plays Bell");
    CHECK(param_value_of(pp, p, "B TABLE") == 0, "B is back to built in");
    CHECK(fabs(param_value_of(pp, p, "B LEVEL") - 0.8) < 1e-6, "with the patch's values");
    char *s2 = save_text(st, p);
    CHECK(s2 && strstr(s2, "\"frame_len\": 2048") && strstr(s2, "\"root\": 57") && strstr(s2, "\"f32\""),
          "the table and the sample are carried in the state");
    CHECK(s2 && strstr(s2, "\"c\": \"Bell\""), "a factory table still by name");
    const clap_plugin_t *r = make_id(f, "tech.normalvector.prismo");
    const clap_plugin_preset_load_t *rl = r->get_extension(r, CLAP_EXT_PRESET_LOAD);
    CHECK(rl->from_location(r, CLAP_PRESET_DISCOVERY_LOCATION_FILE, path, NULL), "the file into a fresh instance");
    r->activate(r, 48000, 1, BLOCK);
    r->start_processing(r);
    play_into(r, other, 16, 57);
    double e = 0;
    for (int i = 0; i < BLOCK * 16; i++) e += (double)other[i] * other[i];
    CHECK(e > 0 && memcmp(base, other, sizeof base) != 0, "and it plays");
    r->stop_processing(r), r->deactivate(r), r->destroy(r);

    /* that state, in a fresh instance with nowhere to look for files, is the same synth */
    const clap_plugin_t *q = make_id(f, "tech.normalvector.prismo");
    const clap_plugin_state_t *qs = q->get_extension(q, CLAP_EXT_STATE);
    const clap_plugin_params_t *qp = q->get_extension(q, CLAP_EXT_PARAMS);
    CHECK(load_text(qs, q, s2), "state with sound data loads");
    char *s3 = save_text(qs, q);
    CHECK(s3 && !strcmp(s2, s3), "and saves back byte for byte");
    q->activate(q, 48000, 1, BLOCK);
    q->start_processing(q);
    static float fresh[BLOCK * 16];
    play_into(q, fresh, 16, 57);
    CHECK(!memcmp(other, fresh, sizeof fresh), "and sounds the same");
    CHECK(value(qp, q, a_table) == 6, "the table choice too");
    q->stop_processing(q);
    q->deactivate(q);
    q->destroy(q);

    /* a file that isn't there: refused, nothing changed */
    preset_errors = 0;
    CHECK(!pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_FILE, "/nonexistent/x.json", NULL), "a missing file");
    CHECK(preset_errors == 1, "the host is told");
    CHECK(value(pp, p, a_table) == 6, "and nothing changed");
    /* a WAV named in state (no folder) is skipped, the rest loads */
    CHECK(load_text(st, p, "{\"values\": {}, \"wavetables\": {\"a\": \"gone.wav\"}}"), "a missing table");
    run(p, NULL, BLOCK, 120);
    CHECK(value(pp, p, a_table) == 0, "falls back to built in");

    p->stop_processing(p);
    p->deactivate(p);
    p->on_main_thread(p); /* frees what the audio thread let go of */
    p->destroy(p);
    free(s1), free(s2), free(s3);
}

static void test_modulation(const clap_plugin_factory_t *f) {
    printf("-- modulation\n");
    const clap_plugin_t *p = make_id(f, "tech.normalvector.prismo");
    const clap_plugin_params_t *pp = p->get_extension(p, CLAP_EXT_PARAMS);
    clap_param_info_t info;
    int stepped_mod = 0, cont_mod = 0, cont = 0;
    for (uint32_t i = 0; i < pp->count(p); i++) {
        pp->get_info(p, i, &info);
        bool stepped = info.flags & CLAP_PARAM_IS_STEPPED, mod = info.flags & CLAP_PARAM_IS_MODULATABLE;
        stepped_mod += stepped && mod;
        cont += !stepped;
        cont_mod += !stepped && mod;
    }
    CHECK(!stepped_mod && cont_mod == cont && cont > 100, "continuous parameters take modulation, choices don't");
    clap_id level = find_param(pp, p, "LEVEL");
    p->activate(p, 48000, 1, BLOCK);
    p->start_processing(p);
    evlist l = {0};
    note(&l, CLAP_EVENT_NOTE_ON, 0, 60, 1, 1.0);
    run(p, &l, BLOCK, 120);
    for (int b = 0; b < 40; b++) run(p, NULL, BLOCK, 120);
    double full = block_energy(0, BLOCK);
    param_mod(&l, 0, level, -0.6);
    run(p, &l, BLOCK, 120);
    for (int b = 0; b < 20; b++) run(p, NULL, BLOCK, 120);
    double down = block_energy(0, BLOCK);
    CHECK(down < full * 0.2, "modulation pulls the level down (%g -> %g)", full, down);
    CHECK(fabs(value(pp, p, level) - 0.7) < 1e-6, "without moving the knob");
    param_mod(&l, 0, level, 0);
    run(p, &l, BLOCK, 120);
    for (int b = 0; b < 20; b++) run(p, NULL, BLOCK, 120);
    CHECK(fabs(block_energy(0, BLOCK) / full - 1) < 0.2, "and back");
    p->stop_processing(p);
    p->deactivate(p);
    p->destroy(p);

    /* polyphonic: one note's own cutoff */
    printf("-- polyphonic modulation\n");
    const clap_plugin_t *a = make_id(f, "tech.normalvector.prismo"), *b = make_id(f, "tech.normalvector.prismo");
    const clap_plugin_params_t *ap = a->get_extension(a, CLAP_EXT_PARAMS);
    clap_id cutoff = find_param(ap, a, "F1 CUTOFF"), ftype = find_param(ap, a, "F1 TYPE");
    clap_param_info_t ci = {0}, fi = {0};
    for (uint32_t i = 0; i < ap->count(a); i++) {
        clap_param_info_t x;
        ap->get_info(a, i, &x);
        if (x.id == cutoff) ci = x;
        if (!strcmp(x.name, "FX 1 MIX")) fi = x;
    }
    CHECK((ci.flags & CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID) && (ci.flags & CLAP_PARAM_IS_MODULATABLE_PER_KEY),
          "a filter's cutoff takes per-note modulation");
    CHECK(!(fi.flags & CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID), "the rack's don't (they're the whole synth's)");
    const clap_plugin_t *both[2] = {a, b};
    static float ra[BLOCK * 20], rb[BLOCK * 20];
    for (int pass = 0; pass < 3; pass++) {
        for (int k = 0; k < 2; k++) {
            const clap_plugin_t *q = both[k];
            const clap_plugin_params_t *qp = q->get_extension(q, CLAP_EXT_PARAMS);
            evlist m = {0};
            double low;
            qp->text_to_value(q, ftype, "LOW 24", &low);
            param(&m, 0, ftype, low);
            param(&m, 0, cutoff, 600);
            qp->flush(q, &(clap_input_events_t){&m, ev_size, ev_get}, &(clap_output_events_t){NULL, ev_push});
            q->activate(q, 48000, 1, BLOCK);
            q->start_processing(q);
            m.n = 0;
            note(&m, CLAP_EVENT_NOTE_ON, 0, 57, 1, 1.0);
            note(&m, CLAP_EVENT_NOTE_ON, 0, 64, 2, 1.0);
            if (k == 1) { /* b: note 1 opened up (or, on pass 1, a note that isn't playing; pass 2 by key) */
                clap_event_param_mod_t *e = &m.ev[m.n++].mod;
                memset(e, 0, sizeof *e);
                e->header = (clap_event_header_t){sizeof *e, 0, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_MOD, 0};
                e->param_id = cutoff;
                e->note_id = pass == 1 ? 99 : pass == 2 ? -1 : 1;
                e->key = pass == 2 ? 57 : -1;
                e->channel = e->port_index = -1;
                e->amount = 4000;
            }
            for (int blk = 0; blk < 20; blk++) {
                run(q, blk ? NULL : &m, BLOCK, 120);
                memcpy((k ? rb : ra) + blk * BLOCK, outL, sizeof outL);
            }
            q->stop_processing(q);
            q->deactivate(q);
        }
        bool same = !memcmp(ra, rb, sizeof ra);
        CHECK(pass == 1 ? same : !same, "per-note modulation: %s", pass == 0 ? "by note id moves its note" :
              pass == 1 ? "a note id that isn't playing moves nothing" : "by key moves its note");
    }
    a->destroy(a), b->destroy(b);

    /* NOTE_END: each note's end is reported once it has died away */
    const clap_plugin_t *q = make_id(f, "tech.normalvector.prismo");
    q->activate(q, 48000, 1, BLOCK);
    q->start_processing(q);
    evlist m = {0};
    nsent = 0;
    note(&m, CLAP_EVENT_NOTE_ON, 5, 60, 41, 1.0);
    note(&m, CLAP_EVENT_NOTE_ON, 5, 67, 42, 1.0);
    run(q, &m, BLOCK, 120);
    for (int blk = 0; blk < 10; blk++) run(q, NULL, BLOCK, 120);
    CHECK(nsent == 0, "no ends while notes hold");
    note(&m, CLAP_EVENT_NOTE_OFF, 0, 60, 41, 0);
    run(q, &m, BLOCK, 120);
    int blocks = 0;
    while (nsent == 0 && blocks++ < 2000) run(q, NULL, BLOCK, 120);
    CHECK(nsent == 1 && sent[0].type == CLAP_EVENT_NOTE_END && sent[0].note_id == 41 && sent[0].key == 60,
          "note 41 ends after its release (%d events)", nsent);
    for (int blk = 0; blk < 200; blk++) run(q, NULL, BLOCK, 120);
    CHECK(nsent == 1, "and only once; 42 still holds");
    note(&m, CLAP_EVENT_NOTE_ON, 7, 67, 43, 1.0); /* the key again: the old note is over */
    run(q, &m, BLOCK, 120);
    CHECK(nsent == 2 && sent[1].note_id == 42 && sent[1].time == 7, "a retriggered key ends its old note at once");
    q->stop_processing(q), q->deactivate(q), q->destroy(q);
}

/* ---- presets ------------------------------------------------------------------------------------ */

static int locations, filetypes, presets_seen, kit_presets, synth_presets, sampler_presets, factory_flags;
static bool ix_filetype(const clap_preset_discovery_indexer_t *ix, const clap_preset_discovery_filetype_t *t) {
    filetypes += !strcmp(t->file_extension, "json");
    return true;
}
static bool ix_location(const clap_preset_discovery_indexer_t *ix, const clap_preset_discovery_location_t *l) {
    locations += l->kind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN && !l->location;
    return true;
}
static bool ix_soundpack(const clap_preset_discovery_indexer_t *ix, const clap_preset_discovery_soundpack_t *s) {
    return true;
}
static const void *ix_ext(const clap_preset_discovery_indexer_t *ix, const char *id) { return NULL; }
static const char *last_id;
static void rc_error(const clap_preset_discovery_metadata_receiver_t *r, int32_t e, const char *m) {}
static bool rc_begin(const clap_preset_discovery_metadata_receiver_t *r, const char *name, const char *key) {
    presets_seen++;
    return true;
}
static void rc_id(const clap_preset_discovery_metadata_receiver_t *r, const clap_universal_plugin_id_t *id) {
    last_id = id->id;
    kit_presets += !strcmp(id->id, "tech.normalvector.prismo.kit");
    synth_presets += !strcmp(id->id, "tech.normalvector.prismo");
    sampler_presets += !strcmp(id->id, "tech.normalvector.prismo.sampler");
}
static void rc_pack(const clap_preset_discovery_metadata_receiver_t *r, const char *id) {}
static void rc_flags(const clap_preset_discovery_metadata_receiver_t *r, uint32_t f) {
    factory_flags += (f & CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT) != 0;
}
static void rc_str(const clap_preset_discovery_metadata_receiver_t *r, const char *s) {}
static void rc_times(const clap_preset_discovery_metadata_receiver_t *r, clap_timestamp a, clap_timestamp b) {}
static void rc_extra(const clap_preset_discovery_metadata_receiver_t *r, const char *k, const char *v) {}

static void test_presets(const clap_plugin_entry_t *entry, const clap_plugin_factory_t *f) {
    printf("-- presets\n");
    const clap_preset_discovery_factory_t *pf = entry->get_factory(CLAP_PRESET_DISCOVERY_FACTORY_ID);
    CHECK(pf && pf->count(pf) == 1, "a preset provider");
    const clap_preset_discovery_provider_descriptor_t *d = pf->get_descriptor(pf, 0);
    clap_preset_discovery_indexer_t ix = {CLAP_VERSION_INIT, "test", "", "", "", NULL, ix_filetype, ix_location,
                                          ix_soundpack, ix_ext};
    const clap_preset_discovery_provider_t *prov = pf->create(pf, &ix, d->id);
    CHECK(prov && prov->init(prov), "provider init");
    CHECK(filetypes == 1 && locations == 1, "declares .json and the factory location");
    clap_preset_discovery_metadata_receiver_t rc = {NULL, rc_error, rc_begin, rc_id, rc_pack, rc_flags,
                                                    rc_str, rc_str, rc_times, rc_str, rc_extra};
    CHECK(prov->get_metadata(prov, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, NULL, &rc), "factory metadata");
    CHECK(synth_presets == 16 && kit_presets == 1 && sampler_presets == 2 && factory_flags == 19,
          "sixteen patches, a kit and two instruments (%d, %d, %d)", synth_presets, kit_presets, sampler_presets);
    char path[256];
    snprintf(path, sizeof path, "%s/kit.json", tmpdir);
    CHECK(prov->get_metadata(prov, CLAP_PRESET_DISCOVERY_LOCATION_FILE, path, &rc) &&
              !strcmp(last_id, "tech.normalvector.prismo.kit"),
          "a kit file is the kit's");
    snprintf(path, sizeof path, "%s/a3.wav", tmpdir);
    CHECK(!prov->get_metadata(prov, CLAP_PRESET_DISCOVERY_LOCATION_FILE, path, &rc), "a WAV is no preset");
    prov->destroy(prov);

    const clap_plugin_t *p = make_id(f, "tech.normalvector.prismo");
    const clap_plugin_params_t *pp = p->get_extension(p, CLAP_EXT_PARAMS);
    const clap_plugin_preset_load_t *pl = p->get_extension(p, CLAP_EXT_PRESET_LOAD);
    CHECK(pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, NULL, "Glass pad"), "a factory patch by name");
    CHECK(fabs(param_value_of(pp, p, "LEVEL") - 0.7) < 1e-6 && param_value_of(pp, p, "A UNISON") == 4, "its values");
    CHECK(!pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, NULL, "Starter"), "the kit's isn't the synth's");
    snprintf(path, sizeof path, "%s/kit.json", tmpdir);
    CHECK(!pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_FILE, path, NULL), "nor a kit file");
    /* every factory patch loads and plays */
    const char *names[] = {"Comb bell", "Glass pad", "Pluck", "Reese", "Wide saws", "Wobble"};
    p->activate(p, 48000, 1, BLOCK);
    p->start_processing(p);
    int quiet = 0;
    for (int i = 0; i < 6; i++) {
        pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, NULL, names[i]);
        evlist l = {0};
        note(&l, CLAP_EVENT_NOTE_ON, 0, 60, 1, 1.0);
        double e = 0;
        for (int b = 0; b < 60; b++) {
            run(p, b ? NULL : &l, BLOCK, 120);
            e += block_energy(0, BLOCK);
        }
        quiet += e <= 0;
        note(&l, CLAP_EVENT_NOTE_OFF, 0, 60, 1, 0);
        run(p, &l, BLOCK, 120);
        p->reset(p);
        p->on_main_thread(p);
    }
    CHECK(!quiet, "%d factory patches made no sound", quiet);
    p->stop_processing(p);
    p->deactivate(p);
    p->destroy(p);
}

/* ---- Prismo Kit ---------------------------------------------------------------------------------- */

#define KPORTS 19
static float kb[KPORTS][2][BLOCK * 4];

static void run_kit(const clap_plugin_t *p, evlist *l, uint32_t frames, bool playing, double beat, double tempo) {
    static evlist empty;
    if (!l) l = &empty;
    float *chans[KPORTS][2];
    clap_audio_buffer_t outs[KPORTS];
    for (int i = 0; i < KPORTS; i++) {
        chans[i][0] = kb[i][0], chans[i][1] = kb[i][1];
        outs[i] = (clap_audio_buffer_t){chans[i], NULL, 2, 0, 0};
    }
    clap_input_events_t in = {l, ev_size, ev_get};
    clap_output_events_t oe = {NULL, ev_push};
    clap_event_transport_t tr;
    memset(&tr, 0, sizeof tr);
    tr.header = (clap_event_header_t){sizeof tr, 0, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_TRANSPORT, 0};
    tr.flags = CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE | (playing ? CLAP_TRANSPORT_IS_PLAYING : 0);
    tr.tempo = tempo;
    tr.song_pos_beats = (clap_beattime)llround(beat * CLAP_BEATTIME_FACTOR);
    clap_process_t proc = {-1, frames, &tr, NULL, outs, 0, KPORTS, &in, &oe};
    p->process(p, &proc);
    l->n = 0;
}

static double port_energy(int port, uint32_t from, uint32_t to) {
    double e = 0;
    for (uint32_t i = from; i < to; i++) e += (double)kb[port][0][i] * kb[port][0][i] + (double)kb[port][1][i] * kb[port][1][i];
    return e;
}

static void test_kit(const clap_plugin_factory_t *f) {
    printf("-- Prismo Kit\n");
    CHECK(f->get_plugin_count(f) == 3, "three plugins");
    const clap_plugin_descriptor_t *d = f->get_plugin_descriptor(f, 1);
    CHECK(d && !strcmp(d->id, "tech.normalvector.prismo.kit") && !strcmp(d->name, "Prismo Kit"), "the kit's descriptor");
    const clap_plugin_t *p = make_id(f, "tech.normalvector.prismo.kit");
    CHECK(p, "create the kit");
    const clap_plugin_params_t *pp = p->get_extension(p, CLAP_EXT_PARAMS);
    const clap_plugin_state_t *st = p->get_extension(p, CLAP_EXT_STATE);
    const clap_plugin_audio_ports_t *ap = p->get_extension(p, CLAP_EXT_AUDIO_PORTS);
    const clap_plugin_note_name_t *nn = p->get_extension(p, CLAP_EXT_NOTE_NAME);
    const clap_plugin_preset_load_t *pl = p->get_extension(p, CLAP_EXT_PRESET_LOAD);
    CHECK(pp && st && ap && nn && pl, "kit extensions");
    CHECK(ap->count(p, false) == KPORTS && ap->count(p, true) == 0, "main, two sends, sixteen pads");
    clap_audio_port_info_t api;
    ap->get(p, 3, false, &api);
    CHECK(!strcmp(api.name, "Pad 1") && !(api.flags & CLAP_AUDIO_PORT_IS_MAIN), "pad stems (%s)", api.name);
    clap_note_name_t name;
    CHECK(nn->count(p) == 16 && nn->get(p, 0, &name) && !strcmp(name.name, "Kick") && name.key == 36, "note names (%s)",
          name.name);

    uint32_t n = pp->count(p);
    CHECK(n == 5 + 16 * 20, "every parameter (%u)", n);
    clap_id *ids = calloc(n, sizeof *ids);
    int dup = 0, bad = 0;
    for (uint32_t i = 0; i < n; i++) {
        clap_param_info_t info;
        if (!pp->get_info(p, i, &info) || info.default_value < info.min_value || info.default_value > info.max_value) bad++;
        ids[i] = info.id;
        for (uint32_t j = 0; j < i; j++) dup += ids[j] == ids[i];
    }
    CHECK(!bad && !dup, "kit params: %d bad, %d colliding", bad, dup);
    free(ids);
    clap_id seq = find_param(pp, p, "Sequencer"), pattern = find_param(pp, p, "Pattern"),
            volume = find_param(pp, p, "Volume"), p1_level = find_param(pp, p, "Pad 1 Level"),
            p1_model = find_param(pp, p, "Pad 1 Model");
    CHECK(seq != CLAP_INVALID_ID && pattern != CLAP_INVALID_ID && volume != CLAP_INVALID_ID &&
              p1_level != CLAP_INVALID_ID && p1_model != CLAP_INVALID_ID,
          "find the kit's parameters");
    char text[64];
    CHECK(pp->value_to_text(p, p1_model, value(pp, p, p1_model), text, sizeof text) && !strcmp(text, "Kick"),
          "pad 1 is a kick (%s)", text);
    CHECK(pp->value_to_text(p, seq, value(pp, p, seq), text, sizeof text) && !strcmp(text, "OFF"),
          "a new kit's sequencer is off (%s)", text);
    CHECK(pp->value_to_text(p, pattern, 3, text, sizeof text) && !strcmp(text, "C"), "patterns are lettered");
    CHECK(fabs(value(pp, p, volume) + 9) < 1e-6, "the starter kit's volume");

    CHECK(p->activate(p, 48000, 1, BLOCK) && p->start_processing(p), "activate the kit");
    evlist l = {0};
    run_kit(p, NULL, BLOCK, false, 0, 120);
    CHECK(port_energy(0, 0, BLOCK) == 0, "the kit is quiet until played");
    note(&l, CLAP_EVENT_NOTE_ON, 10, 36, 1, 1.0);
    run_kit(p, &l, BLOCK, false, 0, 120);
    CHECK(port_energy(0, 0, 10) == 0 && port_energy(0, 10, BLOCK) > 0, "a kick from its frame");
    CHECK(port_energy(3, 10, BLOCK) > 0 && port_energy(4, 0, BLOCK) == 0, "on pad 1's stem, not pad 2's");

    /* at 0 dB the stems add up to the main mix */
    param(&l, 0, volume, 0);
    run_kit(p, &l, BLOCK, false, 0, 120);
    for (int b = 0; b < 20; b++) run_kit(p, NULL, BLOCK, false, 0, 120);
    note(&l, CLAP_EVENT_NOTE_ON, 0, 38, 2, 0.8);
    run_kit(p, &l, BLOCK, false, 0, 120);
    double err = 0, tot = 0;
    for (int i = 0; i < BLOCK; i++)
        for (int c = 0; c < 2; c++) {
            float sum = 0;
            for (int pad = 0; pad < 16; pad++) sum += kb[3 + pad][c][i];
            err += fabs(sum - kb[0][c][i]);
            tot += fabs(kb[0][c][i]);
        }
    CHECK(tot > 0 && err < tot * 1e-4, "stems sum to the main mix (%g of %g)", err, tot);
    for (int b = 0; b < 400; b++) run_kit(p, NULL, BLOCK, false, 0, 120);

    /* the sequencer, following the host: pattern A's kicks fall on steps 0, 8 and 10 */
    param(&l, 0, seq, 1);
    run_kit(p, &l, BLOCK, false, 0, 120);
    for (int b = 0; b < 400; b++) run_kit(p, NULL, BLOCK, false, 0, 120);
    const int step = 6000; /* a sixteenth at 120 BPM and 48 kHz */
    static float kick[48000 * 2];
    int frames = 0;
    double beat = 0;
    while (frames < 48000 * 2) {
        run_kit(p, NULL, BLOCK, true, beat, 120);
        memcpy(kick + frames, kb[3][0], sizeof(float) * BLOCK);
        frames += BLOCK;
        beat += BLOCK / 24000.0;
    }
    int onsets = 0, where[8];
    for (int s = 0; s < 16; s++) {
        double before = 0, after = 0;
        for (int i = 1; i <= 64 && s; i++) before += (double)kick[s * step - i] * kick[s * step - i];
        for (int i = 0; i < 64; i++) after += (double)kick[s * step + i] * kick[s * step + i];
        if (after > 4 * before + 1e-9 && onsets < 8) where[onsets++] = s;
    }
    CHECK(onsets == 3 && where[0] == 0 && where[1] == 8 && where[2] == 10, "kicks on 0, 8 and 10 (%d onsets: %d %d %d)",
          onsets, where[0], onsets > 1 ? where[1] : -1, onsets > 2 ? where[2] : -1);
    /* stopped: no new hits */
    for (int b = 0; b < 600; b++) run_kit(p, NULL, BLOCK, false, beat, 120);
    run_kit(p, NULL, BLOCK, false, beat, 120);
    CHECK(port_energy(0, 0, BLOCK) < 1e-6, "stopping the host stops it");

    /* state round trip */
    param(&l, 0, p1_level, -6);
    run_kit(p, &l, BLOCK, false, 0, 120);
    char *s1 = save_text(st, p);
    CHECK(s1 && strstr(s1, "\"module\": \"kit\"") && strstr(s1, "\"patterns\"") && strstr(s1, "\"name\": \"Kick\""),
          "the kit's state is a kit patch");
    param(&l, 0, p1_level, 3);
    run_kit(p, &l, BLOCK, false, 0, 120);
    CHECK(load_text(st, p, s1), "load it back while playing");
    CHECK(fabs(value(pp, p, p1_level) + 6) < 1e-6, "pad 1's level is back");
    run_kit(p, NULL, BLOCK, false, 0, 120); /* the new engine goes in */
    p->on_main_thread(p);
    char *s2 = save_text(st, p);
    CHECK(s2 && !strcmp(s1, s2), "and saves the same");
    CHECK(!load_text(st, p, "{\"module\": \"prism\", \"values\": {}}"), "a synth patch isn't a kit");

    /* a kit file with a sampled pad, a note of its own and a pattern of its own */
    char path[256];
    snprintf(path, sizeof path, "%s/kit.json", tmpdir);
    CHECK(pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_FILE, path, NULL), "load a kit file");
    run_kit(p, NULL, BLOCK, false, 0, 120);
    p->on_main_thread(p);
    CHECK(nn->get(p, 0, &name) && !strcmp(name.name, "Tone") && name.key == 40, "its pad name and note (%s %d)",
          name.name, name.key);
    CHECK(value(pp, p, p1_model) == 0 && value(pp, p, seq) == 0, "a sampled pad; the sequencer as it says (off)");
    note(&l, CLAP_EVENT_NOTE_ON, 0, 40, 1, 1.0);
    run_kit(p, &l, BLOCK, false, 0, 120);
    CHECK(port_energy(3, 0, BLOCK) > 0, "the sample plays");
    char *s3 = save_text(st, p);
    CHECK(s3 && strstr(s3, "\"layers\"") && strstr(s3, "\"f32\"") && strstr(s3, "\"length\": 8"),
          "the layer's audio and the pattern are saved");
    const clap_plugin_t *q = make_id(f, "tech.normalvector.prismo.kit");
    const clap_plugin_state_t *qs = q->get_extension(q, CLAP_EXT_STATE);
    CHECK(load_text(qs, q, s3), "into a fresh kit");
    char *s4 = save_text(qs, q);
    CHECK(s4 && !strcmp(s3, s4), "byte for byte");
    q->destroy(q);

    /* the factory kit, by name */
    CHECK(pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, NULL, "Starter"), "the starter kit");
    run_kit(p, NULL, BLOCK, false, 0, 120);
    CHECK(value(pp, p, seq) == 1, "which follows the host");
    p->stop_processing(p);
    p->deactivate(p);
    p->destroy(p);
    free(s1), free(s2), free(s3), free(s4);
    remove_files();
}

/* ---- loading while the audio thread plays -------------------------------------------------------- */

#include <pthread.h>

typedef struct audio_job {
    const clap_plugin_t *p;
    bool kit;
    atomic_int stop;
    int blocks;
} audio_job;

static void *audio_thread(void *arg) {
    audio_job *j = arg;
    static float L[2][BLOCK], R[2][BLOCK];
    float *chans[KPORTS][2];
    clap_audio_buffer_t outs[KPORTS];
    for (int i = 0; i < KPORTS; i++) {
        chans[i][0] = L[j->kit], chans[i][1] = R[j->kit];
        outs[i] = (clap_audio_buffer_t){chans[i], NULL, 2, 0, 0};
    }
    evlist l = {0};
    clap_input_events_t in = {&l, ev_size, ev_get};
    clap_output_events_t oe = {NULL, ev_push};
    while (!atomic_load(&j->stop)) {
        l.n = 0;
        if (j->blocks % 50 == 0) note(&l, CLAP_EVENT_NOTE_ON, 0, j->kit ? 36 : 60, 1, 1.0);
        if (j->blocks % 50 == 25) note(&l, CLAP_EVENT_NOTE_OFF, 0, j->kit ? 36 : 60, 1, 0);
        clap_process_t proc = {-1, BLOCK, NULL, NULL, outs, 0, j->kit ? KPORTS : 1, &in, &oe};
        j->p->process(j->p, &proc);
        j->blocks++;
    }
    return NULL;
}

static void test_threads(const clap_plugin_factory_t *f) {
    printf("-- loading while playing\n");
    make_files();
    for (int kit = 0; kit < 2; kit++) {
        const clap_plugin_t *p = make_id(f, kit ? "tech.normalvector.prismo.kit" : "tech.normalvector.prismo");
        const clap_plugin_state_t *st = p->get_extension(p, CLAP_EXT_STATE);
        const clap_plugin_preset_load_t *pl = p->get_extension(p, CLAP_EXT_PRESET_LOAD);
        p->activate(p, 48000, 1, BLOCK);
        p->start_processing(p);
        audio_job j = {p, kit != 0, 0, 0};
        pthread_t th;
        pthread_create(&th, NULL, audio_thread, &j);
        char path[256];
        snprintf(path, sizeof path, "%s/%s", tmpdir, kit ? "kit.json" : "patch.json");
        int ok = 0;
        for (int i = 0; i < 40; i++) {
            ok += pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_FILE, path, NULL);
            char *s = save_text(st, p);
            ok += s && load_text(st, p, s);
            free(s);
            ok += pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, NULL, kit ? "Starter" : "Reese");
            p->on_main_thread(p);
            usleep(1000);
        }
        atomic_store(&j.stop, 1);
        pthread_join(th, NULL);
        CHECK(ok == 120 && j.blocks > 0, "%s: 120 loads while playing (%d, %d blocks)", kit ? "kit" : "synth", ok, j.blocks);
        p->stop_processing(p);
        p->deactivate(p);
        p->on_main_thread(p);
        p->destroy(p);
    }
    remove_files();
}

/* ---- Prismo Sampler --------------------------------------------------------------------------------- */

static void test_sampler(const clap_plugin_factory_t *f) {
    printf("-- Prismo Sampler\n");
    const clap_plugin_descriptor_t *d = f->get_plugin_descriptor(f, 2);
    CHECK(d && !strcmp(d->id, "tech.normalvector.prismo.sampler") && !strcmp(d->name, "Prismo Sampler"), "the descriptor");
    const clap_plugin_t *p = make_id(f, "tech.normalvector.prismo.sampler");
    CHECK(p, "create");
    const clap_plugin_params_t *pp = p->get_extension(p, CLAP_EXT_PARAMS);
    const clap_plugin_state_t *st = p->get_extension(p, CLAP_EXT_STATE);
    const clap_plugin_preset_load_t *pl = p->get_extension(p, CLAP_EXT_PRESET_LOAD);
    CHECK(pp && st && pl && p->get_extension(p, CLAP_EXT_GUI), "extensions");
    CHECK(pp->count(p) > 20, "its parameters (%u)", pp->count(p));
    clap_id vol = find_param(pp, p, "Volume");
    CHECK(fabs(value(pp, p, vol) + 4) < 1e-6, "a new instance plays Keys (volume %g)", value(pp, p, vol));
    char *s1 = save_text(st, p);
    CHECK(s1 && strstr(s1, "\"builtin\": \"Keys\"") && strlen(s1) < 20000, "Keys is saved by name, not audio (%zu bytes)",
          s1 ? strlen(s1) : 0);
    p->activate(p, 48000, 1, BLOCK);
    p->start_processing(p);
    evlist l = {0};
    note(&l, CLAP_EVENT_NOTE_ON, 0, 60, 7, 0.9);
    run(p, &l, BLOCK, 120);
    double e = 0;
    for (int b = 0; b < 20; b++) run(p, NULL, BLOCK, 120), e += block_energy(0, BLOCK);
    CHECK(e > 0, "Keys plays");
    note(&l, CLAP_EVENT_NOTE_OFF, 0, 60, 7, 0);
    run(p, &l, BLOCK, 120);
    nsent = 0;
    for (int b = 0; b < 400 && nsent == 0; b++) run(p, NULL, BLOCK, 120);
    CHECK(nsent >= 1 && sent[0].note_id == 7, "and ends its note for the host");
    /* the other factory instrument, then an instrument from a file with a WAV beside it */
    CHECK(pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, NULL, "Choir"), "Choir");
    run(p, NULL, BLOCK, 120);
    p->on_main_thread(p);
    make_files();
    char path[256];
    snprintf(path, sizeof path, "%s/inst.json", tmpdir);
    write_text(path, "{\"version\": 1, \"module\": \"sampler\", \"name\": \"Tone\", \"values\": {\"volume\": -6},\n"
                     " \"samples\": [{\"file\": \"a3.wav\", \"name\": \"a3\"}],\n"
                     " \"zones\": [{\"sample\": 0, \"root\": 57, \"key_lo\": 40, \"key_hi\": 80, \"loop_mode\": 1,"
                     " \"loop_start\": 4800, \"loop_end\": 20000}]}\n");
    CHECK(pl->from_location(p, CLAP_PRESET_DISCOVERY_LOCATION_FILE, path, NULL), "an instrument file");
    run(p, NULL, BLOCK, 120);
    p->on_main_thread(p);
    CHECK(fabs(value(pp, p, vol) + 6) < 1e-6, "its values");
    note(&l, CLAP_EVENT_NOTE_ON, 0, 57, 8, 1.0);
    run(p, &l, BLOCK, 120);
    e = 0;
    for (int b = 0; b < 200; b++) run(p, NULL, BLOCK, 120), e += block_energy(0, BLOCK);
    CHECK(e > 0 && block_energy(0, BLOCK) > 0, "its zone plays, and loops past the sample's end");
    note(&l, CLAP_EVENT_NOTE_ON, 0, 30, 9, 1.0); /* outside the zone */
    run(p, &l, BLOCK, 120);
    char *s2 = save_text(st, p);
    CHECK(s2 && strstr(s2, "\"f32\"") && strstr(s2, "\"loop_end\": 20000") && !strstr(s2, "builtin"),
          "its sample is carried in the state");
    const clap_plugin_t *q = make_id(f, "tech.normalvector.prismo.sampler");
    const clap_plugin_state_t *qs = q->get_extension(q, CLAP_EXT_STATE);
    CHECK(load_text(qs, q, s2), "into a fresh sampler");
    char *s3 = save_text(qs, q);
    CHECK(s3 && !strcmp(s2, s3), "byte for byte");
    CHECK(!load_text(qs, q, "{\"module\": \"kit\", \"values\": {}}"), "a kit isn't an instrument");
    q->destroy(q);
    p->stop_processing(p);
    p->deactivate(p);
    p->destroy(p);
    unlink(path);
    remove_files();
    free(s1), free(s2), free(s3);
}
