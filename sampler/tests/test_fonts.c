/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* test_fonts.c -- SoundFonts and .sfz files, small ones it writes itself. Run by `make test`. */
#include "prismo_fonts.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0, checks = 0;
#define CHECK(cond)                                                                           \
    do {                                                                                      \
        checks++;                                                                             \
        if (!(cond)) failures++, fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #cond);   \
    } while (0)
#define NEAR(a, b, tol) CHECK(fabs((double)(a) - (double)(b)) <= (tol))

#define RATE 48000.f
#define BLOCK 256
#define SF2 "build/test.sf2"
#define SFZ "build/test.sfz"

/* ---- writing files ---- */

typedef struct bytes {
    unsigned char at[65536];
    int n;
} bytes;

static void put(bytes *b, const void *x, int n) { memcpy(b->at + b->n, x, (size_t)n), b->n += n; }
static void put16(bytes *b, int v) { put(b, (unsigned char[]){v & 255, v >> 8 & 255}, 2); }
static void put32(bytes *b, int v) { put16(b, v & 65535), put16(b, v >> 16 & 65535); }
static void put_name(bytes *b, const char *s) {
    char x[20] = {0};
    memcpy(x, s, strlen(s));
    put(b, x, 20);
}
static int begin(bytes *b, const char *id) {
    put(b, id, 4), put32(b, 0);
    return b->n;
}
static void end(bytes *b, int from) {
    const int n = b->n - from;
    for (int i = 0; i < 4; i++) b->at[from - 4 + i] = (unsigned char)(n >> 8 * i);
}
static void save(const char *path, const void *x, int n) {
    FILE *f = fopen(path, "wb");
    CHECK(f && fwrite(x, 1, (size_t)n, f) == (size_t)n);
    if (f) fclose(f);
}
static void write_sfz(const char *text) { save(SFZ, text, (int)strlen(text)); }

static float wave(int i) { return 0.5f * sinf(6.2831853f * (float)(i % 100) / 100.f); }

static void write_wav(const char *path) {
    bytes b = {.n = 0};
    const int riff = begin(&b, "RIFF");
    put(&b, "WAVE", 4);
    const int format = begin(&b, "fmt ");
    put16(&b, 1), put16(&b, 1), put32(&b, 44100), put32(&b, 88200), put16(&b, 2), put16(&b, 16);
    end(&b, format);
    const int data = begin(&b, "data");
    for (int i = 0; i < 1000; i++) put16(&b, (int)(wave(i) * 32767.f));
    end(&b, data), end(&b, riff);
    save(path, b.at, b.n);
}

/* One recording that loops, in one instrument, in one preset: "Reed", at bank 0, program 7. */
static bytes soundfont(void) {
    bytes b = {.n = 0};
    const int riff = begin(&b, "RIFF");
    put(&b, "sfbk", 4);
    int list = begin(&b, "LIST"), part;
    put(&b, "INFO", 4);
    part = begin(&b, "ifil"), put16(&b, 2), put16(&b, 1), end(&b, part);
    end(&b, list);
    list = begin(&b, "LIST"), put(&b, "sdta", 4);
    part = begin(&b, "smpl");
    for (int i = 0; i < 1000; i++) put16(&b, (int)(wave(i) * 32767.f));
    for (int i = 0; i < 46; i++) put16(&b, 0);
    end(&b, part), end(&b, list);
    list = begin(&b, "LIST"), put(&b, "pdta", 4);
    part = begin(&b, "phdr");
    put_name(&b, "Reed"), put16(&b, 7), put16(&b, 0), put16(&b, 0), put32(&b, 0), put32(&b, 0), put32(&b, 0);
    put_name(&b, "EOP"), put16(&b, 0), put16(&b, 0), put16(&b, 1), put32(&b, 0), put32(&b, 0), put32(&b, 0);
    end(&b, part);
    part = begin(&b, "pbag"), put16(&b, 0), put16(&b, 0), put16(&b, 1), put16(&b, 0), end(&b, part);
    part = begin(&b, "pmod");
    for (int i = 0; i < 5; i++) put16(&b, 0);
    end(&b, part);
    part = begin(&b, "pgen"), put16(&b, 41), put16(&b, 0), put32(&b, 0), end(&b, part);
    part = begin(&b, "inst"), put_name(&b, "Reed"), put16(&b, 0), put_name(&b, "EOI"), put16(&b, 1), end(&b, part);
    part = begin(&b, "ibag"), put16(&b, 0), put16(&b, 0), put16(&b, 5), put16(&b, 0), end(&b, part);
    part = begin(&b, "imod");
    for (int i = 0; i < 5; i++) put16(&b, 0);
    end(&b, part);
    part = begin(&b, "igen");
    put16(&b, 43), put16(&b, 36 | 96 << 8); /* keys 36 to 96 */
    put16(&b, 6), put16(&b, 50);            /* vibrato, 50 cents of it */
    put16(&b, 48), put16(&b, 100);          /* 10 dB down, of which 4 are meant */
    put16(&b, 54), put16(&b, 1);            /* looping */
    put16(&b, 53), put16(&b, 0);            /* the recording */
    put32(&b, 0);
    end(&b, part);
    part = begin(&b, "shdr");
    put_name(&b, "Reed"), put32(&b, 0), put32(&b, 1000), put32(&b, 100), put32(&b, 900), put32(&b, 44100);
    put(&b, "\x45\0", 2), put16(&b, 0), put16(&b, 1); /* A4 */
    put_name(&b, "EOS");
    for (int i = 0; i < 26; i++) put(&b, "", 1);
    end(&b, part), end(&b, list), end(&b, riff);
    return b;
}

/* ---- reading them ---- */

static prismo_font_sound *read(const char *path, const char *id) {
    char why[200] = "";
    prismo_font *f = prismo_font_open(path, why, sizeof why);
    prismo_font_sound *x = f ? prismo_font_read(f, id, why, sizeof why) : NULL;
    if (!x) fprintf(stderr, "%s: %s\n", path, why);
    CHECK(x != NULL);
    prismo_font_close(f);
    if (!x) exit(1);
    return x;
}

static float value(const prismo_font_sound *x, const char *id) {
    for (int i = 0; i < prismo_font_value_count(x); i++)
        if (!strcmp(prismo_font_value_id(x, i), id)) return prismo_font_value(x, i);
    CHECK(!"no such value");
    return 0.f;
}

/* Half a second of a key, with the recording in place of whatever the sound asks for. */
static void render(prismo_sampler *s, int key, float *out, int frames) {
    memset(out, 0, sizeof(float) * 2 * (size_t)frames);
    prismo_sampler_note_on(s, key, 0.8f);
    for (int at = 0; at < frames; at += BLOCK) prismo_sampler_render(s, out + 2 * at, BLOCK);
}
static int add_wave(prismo_sampler *s) {
    float x[1000];
    for (int i = 0; i < 1000; i++) x[i] = wave(i);
    return prismo_sampler_add_sample(s, x, 1000, 1, 44100.f);
}
static void set_values(prismo_sampler *s, const prismo_font_sound *x) {
    for (int i = 0; i < prismo_font_value_count(x); i++)
        prismo_sampler_set_by_id(s, prismo_font_value_id(x, i), prismo_font_value(x, i));
}

static void test_soundfont(void) {
    const bytes b = soundfont();
    save(SF2, b.at, b.n);
    char why[200] = "";
    prismo_font *f = prismo_font_open(SF2, why, sizeof why);
    CHECK(f && prismo_font_count(f) == 1);
    if (!f) return;
    CHECK(!strcmp(prismo_font_id(f, 0), "0:7") && !strcmp(prismo_font_name(f, 0), "Reed"));
    CHECK(prismo_font_file_count(f) == 1 && !strcmp(prismo_font_file(f, 0), SF2));
    CHECK(!prismo_font_read(f, "0:8", why, sizeof why) && *why);
    prismo_font_close(f);

    prismo_font_sound *x = read(SF2, "0:7");
    CHECK(prismo_font_source_count(x) == 1 && prismo_font_place_count(x) == 1 && prismo_font_missing(x) == 0);
    const prismo_font_source *from = prismo_font_source_at(x, 0);
    CHECK(!from->path && !from->packed && from->channels == 1 && from->rate == 44100.f);
    float *audio = malloc(sizeof(float) * (size_t)from->frames);
    CHECK(prismo_font_audio(x, 0, audio) == 0);
    NEAR(audio[25], 0.5, 1e-3);
    free(audio);
    const prismo_font_place *p = prismo_font_place_at(x, 0);
    CHECK(p->rests && p->zone.key_lo == 36.f && p->zone.key_hi == 96.f && p->zone.root == 69.f);
    CHECK(p->zone.loop_mode != PRISMO_SAMPLER_LOOP_OFF && p->zone.loop_start == 100 && p->zone.loop_end == 900);
    NEAR(p->zone.gain_db, -7.01, 0.01); /* and 3 for being in the middle */
    CHECK(prismo_font_listens(x, 1) && !prismo_font_listens(x, 20));
    NEAR(prismo_font_begins(x, 7), 1.0, 0.3);
    prismo_font_sound_free(x);
}

/* A place handed over as numbers sounds as it does when it's given directly. */
static void test_numbers(void) {
    prismo_font_sound *x = read(SF2, "0:7");
    prismo_sampler *a = prismo_sampler_new(RATE, BLOCK), *b = prismo_sampler_new(RATE, BLOCK);
    const int in_a = add_wave(a), in_b = add_wave(b);
    CHECK(prismo_font_give(x, a, &in_a, (float[]){44100.f}) == 1);
    prismo_sampler_zone z = prismo_font_place_at(x, 0)->zone;
    z.sample = in_b;
    const int zone = prismo_sampler_add_zone(b, &z), n = prismo_font_numbers(x, 0, NULL, 0);
    float numbers[2048];
    CHECK(n > 0 && n <= 2048 && prismo_font_numbers(x, 0, numbers, 2048) == n);
    CHECK(prismo_font_dress(b, zone, numbers, n) == 0);
    CHECK(prismo_font_dress(b, zone, numbers, n - 1) == -1 && prismo_font_dress(b, zone, numbers, 0) == -1);
    set_values(a, x), set_values(b, x);
    for (int c = 0; c < 128; c++) prismo_sampler_control(b, c, prismo_font_begins(x, c));
    enum { FRAMES = 96 * BLOCK };
    static float one[2 * FRAMES], other[2 * FRAMES];
    render(a, 69, one, FRAMES), render(b, 69, other, FRAMES);
    double loud = 0, apart = 0;
    for (int i = 0; i < 2 * FRAMES; i++) loud = fmax(loud, fabs(one[i])), apart = fmax(apart, fabs(one[i] - other[i]));
    CHECK(loud > 0.05);
    NEAR(apart, 0, 1e-6);
    prismo_sampler_free(a), prismo_sampler_free(b);
    prismo_font_sound_free(x);
}

static void test_sfz(void) {
    write_wav("build/Test Low.wav"), write_wav("build/high.wav");
    write_sfz("<control> default_path=./\n#define $SOFT 20\n"
              "<global> ampeg_release=0.5 // all of it\n"
              "<group> lovel=1 hivel=64 volume=-6\n"
              "<region> sample=TEST LOW.wav lokey=c2 hikey=b3 pitch_keycenter=c3\n"
              "<region> sample=high.wav lokey=60 hikey=72 pitch_keycenter=66 cutoff=1000 ampeg_attack=0.25\n"
              "<region> sample=gone.wav key=80\n"
              "<region> sample=high.wav key=90 locc$SOFT=64\n");
    prismo_font_sound *x = read(SFZ, "");
    CHECK(prismo_font_source_count(x) == 2 && prismo_font_place_count(x) == 3 && prismo_font_missing(x) == 1);
    CHECK(strstr(prismo_font_source_at(x, 0)->path, "Test Low.wav"));
    const prismo_font_place *low = prismo_font_place_at(x, 0), *pedal = prismo_font_place_at(x, 2);
    CHECK(low->zone.key_lo == 36.f && low->zone.key_hi == 59.f && low->zone.root == 48.f);
    NEAR(low->zone.gain_db, -6, 1e-4);
    CHECK(low->rests && !pedal->rests && prismo_font_listens(x, 20));
    NEAR(value(x, "amp_release"), 0.5, 1e-4);
    prismo_font_sound_free(x);

    prismo_font *f = prismo_font_open(SFZ, NULL, 0);
    CHECK(f && prismo_font_file_count(f) == 3);
    prismo_font_close(f);
}

/* Two halves of the keyboard that take turns in one group would take each other's. */
static void test_turns(void) {
    write_sfz("<global> sample=high.wav seq_length=2\n"
              "<region> key=60 seq_position=1 <region> key=60 seq_position=2\n"
              "<region> lokey=62 hikey=70 xfin_lokey=62 xfin_hikey=66 seq_position=1\n");
    prismo_font_sound *x = read(SFZ, "");
    CHECK(prismo_font_place_count(x) == 3);
    const prismo_sampler_zone *a = &prismo_font_place_at(x, 0)->zone, *b = &prismo_font_place_at(x, 1)->zone,
                              *c = &prismo_font_place_at(x, 2)->zone;
    CHECK(a->rr_group == b->rr_group && a->rr_slot == 1 && b->rr_slot == 2);
    CHECK(c->rr_group == a->rr_group + 2); /* by its lowest key, not where it's faded in */
    prismo_font_sound_free(x);
}

static void test_ways(void) {
    write_sfz("<global> sample=high.wav sw_lokey=24 sw_hikey=25 sw_default=25\n"
              "<group> sw_last=24 sw_label=Bowed <region> key=60\n"
              "<group> sw_last=25 sw_label=Plucked <region> key=60 <region> key=61\n");
    prismo_font *f = prismo_font_open(SFZ, NULL, 0);
    CHECK(f && prismo_font_count(f) == 2);
    if (!f) return;
    CHECK(!strcmp(prismo_font_name(f, 0), "test (Plucked)") && !strcmp(prismo_font_name(f, 1), "test (Bowed)"));
    prismo_font_sound *x = prismo_font_read(f, "25", NULL, 0);
    CHECK(x && prismo_font_place_count(x) == 2);
    prismo_font_sound_free(x);
    prismo_font_close(f);
}

static void test_json(void) {
    write_sfz("<region> sample=Test Low.wav key=60\n");
    prismo_font_sound *x = read(SFZ, "");
    const char *json = prismo_font_json(x);
    CHECK(json && json[0] == '{' && json[strlen(json) - 1] == '}');
    CHECK(strstr(json, "\"missing\"") && strstr(json, "Test Low.wav") && strstr(json, "\"root\""));
    CHECK(!strstr(json, ":nan") && !strstr(json, ":-nan") && !strstr(json, "inf"));
    prismo_font_sound_free(x);
}

/* Whatever's in a file, it's read or refused. */
static void read_all(const char *path) {
    char why[200];
    prismo_font *f = prismo_font_open(path, why, sizeof why);
    if (!f) {
        CHECK(*why);
        return;
    }
    for (int i = 0; i < prismo_font_count(f) && i < 20; i++) {
        prismo_font_sound *x = prismo_font_read(f, prismo_font_id(f, i), why, sizeof why);
        if (!x) continue;
        for (int k = 0; k < prismo_font_source_count(x); k++) {
            const prismo_font_source *s = prismo_font_source_at(x, k);
            void *out = s->path ? NULL : malloc(s->packed ? (size_t)s->packed : sizeof(float) * (size_t)s->frames * (size_t)s->channels);
            if (out) s->packed ? prismo_font_packed(x, k, out) : prismo_font_audio(x, k, out);
            free(out);
        }
        prismo_font_json(x);
        prismo_sampler *to = prismo_sampler_new(RATE, BLOCK);
        const int sample = add_wave(to), many = prismo_font_source_count(x);
        int *samples = malloc(sizeof(int) * (size_t)(many + 1));
        float *rates = malloc(sizeof(float) * (size_t)(many + 1));
        for (int k = 0; k < many; k++) samples[k] = sample, rates[k] = 44100.f;
        prismo_font_give(x, to, samples, rates);
        free(samples), free(rates);
        prismo_sampler_free(to);
        prismo_font_sound_free(x);
    }
    prismo_font_close(f);
}

static void test_damaged(void) {
    char why[200] = "";
    CHECK(!prismo_font_open("build/nowhere.sf2", why, sizeof why) && *why);
    const bytes whole = soundfont();
    unsigned dice = 1;
    for (int i = 0; i < 1500; i++) {
        bytes b = whole;
        for (int k = 0; k < 1 + i % 4; k++) {
            dice = dice * 1103515245u + 12345u;
            /* (Mostly past the recording, where it's worth it.) */
            const int from = dice >> 16 & 3 ? 2100 : 0;
            b.at[from + (int)((dice >> 8) % (unsigned)(b.n - from))] = (unsigned char)(dice >> 24);
        }
        save(SF2, b.at, i % 5 ? b.n : (int)((dice >> 7) % (unsigned)b.n));
        read_all(SF2);
    }
    static const char *const bits[] = {"<region>", "<group>", "<control>", "sample=high.wav", "key=", "c#4", "-1", "1e99", "nan", "$A",
                                       "#define $A $A", "#include \"test.sfz\"", "=", "\n", " ", "/*", "*/", "//", "lfo1_pitch=", "9999999999",
                                       "loop_mode=loop_continuous", "seq_length=", "xfin_lokey=", "cutoff_oncc1=", "sw_last=", "\xff", "<", ">"};
    for (int i = 0; i < 1500; i++) {
        char text[1024] = "";
        for (int k = 0; k < 40; k++) {
            dice = dice * 1103515245u + 12345u;
            strcat(text, bits[(dice >> 16) % (sizeof bits / sizeof *bits)]);
        }
        write_sfz(text);
        read_all(SFZ);
    }
    remove(SF2), remove(SFZ), remove("build/high.wav"), remove("build/Test Low.wav");
}

int main(void) {
    test_soundfont();
    test_numbers();
    test_sfz();
    test_turns();
    test_ways();
    test_json();
    test_damaged();
    printf("%d checks, %d failures\n", checks, failures);
    return failures != 0;
}
