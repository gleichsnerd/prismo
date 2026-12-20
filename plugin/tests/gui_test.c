/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* gui_test.c -- the editors, opened the way a Linux DAW opens them: a parent X window, the gui
 * extension, the host's timer and file-descriptor support. It clicks and drags with synthetic X
 * events, checks the host hears about it (gesture, value, gesture end), and saves a screenshot
 * of every page. Run under a display (make gui-test uses Xvfb).
 *
 *     build/gui_test build/prismo.clap build/shots */
#define _GNU_SOURCE
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <clap/clap.h>
#include <dlfcn.h>
#include <math.h>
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

/* ---- the host: timers, file descriptors, flush requests ------------------------------------------ */

static const clap_plugin_t *plug;
static int timer_count, fd_registered = -1, flush_requests;
static bool reg_timer(const clap_host_t *h, uint32_t ms, clap_id *id) {
    *id = (clap_id)++timer_count;
    return true;
}
static bool unreg_timer(const clap_host_t *h, clap_id id) { return true; }
static const clap_host_timer_support_t timers = {reg_timer, unreg_timer};
static bool reg_fd(const clap_host_t *h, int fd, clap_posix_fd_flags_t f) {
    fd_registered = fd;
    return true;
}
static bool mod_fd(const clap_host_t *h, int fd, clap_posix_fd_flags_t f) { return true; }
static bool unreg_fd(const clap_host_t *h, int fd) {
    fd_registered = -1;
    return true;
}
static const clap_host_posix_fd_support_t fds = {reg_fd, mod_fd, unreg_fd};
static void rescan(const clap_host_t *h, clap_param_rescan_flags f) {}
static void clear(const clap_host_t *h, clap_id id, clap_param_clear_flags f) {}
static void request_flush(const clap_host_t *h) { flush_requests++; }
static const clap_host_params_t params = {rescan, clear, request_flush};
static const void *host_ext(const clap_host_t *h, const char *id) {
    if (!strcmp(id, CLAP_EXT_TIMER_SUPPORT)) return &timers;
    if (!strcmp(id, CLAP_EXT_POSIX_FD_SUPPORT)) return &fds;
    if (!strcmp(id, CLAP_EXT_PARAMS)) return &params;
    return NULL;
}
static void noop(const clap_host_t *h) {}
static const clap_host_t host = {CLAP_VERSION_INIT, NULL, "gui test", "Prismo", "", "0", host_ext, noop, noop, noop};

/* what the plugin tells the host */
static int begins, values, ends, last_type;
static clap_id last_id;
static double last_value;
static uint32_t ev_size(const clap_input_events_t *l) { return 0; }
static const clap_event_header_t *ev_get(const clap_input_events_t *l, uint32_t i) { return NULL; }
static bool ev_push(const clap_output_events_t *l, const clap_event_header_t *e) {
    if (e->type == CLAP_EVENT_PARAM_GESTURE_BEGIN) begins++;
    if (e->type == CLAP_EVENT_PARAM_GESTURE_END) ends++;
    if (e->type == CLAP_EVENT_PARAM_VALUE) {
        values++;
        last_id = ((const clap_event_param_value_t *)e)->param_id;
        last_value = ((const clap_event_param_value_t *)e)->value;
    }
    last_type = e->type;
    return true;
}

/* ---- X ------------------------------------------------------------------------------------------- */

static Display *dpy;
static Window parent;
static double scale = 1;
static const clap_plugin_gui_t *gui;
static const clap_plugin_timer_support_t *ptimer;
static const clap_plugin_posix_fd_support_t *pfd;

static Window child(void) {
    Window root, par, *kids = NULL;
    unsigned n = 0;
    XQueryTree(dpy, parent, &root, &par, &kids, &n);
    Window c = n ? kids[0] : 0;
    if (kids) XFree(kids);
    return c;
}

/* one block of audio, as a playing host would run it */
static bool playing;
static void process(void) {
    static float buf[19][2][256];
    static float *chans[19][2];
    clap_audio_buffer_t outs[19];
    const clap_plugin_audio_ports_t *ap = plug->get_extension(plug, CLAP_EXT_AUDIO_PORTS);
    uint32_t n = ap->count(plug, false);
    for (uint32_t p = 0; p < n && p < 19; p++) {
        chans[p][0] = buf[p][0], chans[p][1] = buf[p][1];
        outs[p] = (clap_audio_buffer_t){chans[p], NULL, 2, 0, 0};
    }
    clap_input_events_t in = {NULL, ev_size, ev_get};
    clap_output_events_t out = {NULL, ev_push};
    clap_event_transport_t tr;
    memset(&tr, 0, sizeof tr);
    tr.header = (clap_event_header_t){sizeof tr, 0, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_TRANSPORT, 0};
    tr.flags = CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE | CLAP_TRANSPORT_IS_PLAYING;
    tr.tempo = 120;
    static double beat;
    tr.song_pos_beats = (clap_beattime)(beat * CLAP_BEATTIME_FACTOR);
    beat += 256 / 24000.0;
    clap_process_t proc = {-1, 256, &tr, NULL, outs, 0, n, &in, &out};
    plug->process(plug, &proc);
}

/* what a host's loop does: the plugin's descriptor and timer, and a flush if it asked */
static void pump(int times) {
    for (int i = 0; i < times; i++) {
        if (playing) process();
        if (fd_registered >= 0) pfd->on_fd(plug, fd_registered, CLAP_POSIX_FD_READ);
        ptimer->on_timer(plug, 1);
        if (flush_requests) {
            flush_requests = 0;
            const clap_plugin_params_t *pp = plug->get_extension(plug, CLAP_EXT_PARAMS);
            clap_input_events_t in = {NULL, ev_size, ev_get};
            clap_output_events_t out = {NULL, ev_push};
            if (!playing) pp->flush(plug, &in, &out);
        }
        XSync(dpy, False);
        usleep(2000);
    }
}

static void send_mouse(int type, float x, float y, int button) {
    Window c = child();
    XEvent ev;
    memset(&ev, 0, sizeof ev);
    ev.type = type;
    if (type == MotionNotify) {
        ev.xmotion.window = c, ev.xmotion.x = (int)lroundf(x * (float)scale), ev.xmotion.y = (int)lroundf(y * (float)scale);
        ev.xmotion.state = button ? Button1Mask : 0;
    } else {
        ev.xbutton.window = c, ev.xbutton.x = (int)lroundf(x * (float)scale), ev.xbutton.y = (int)lroundf(y * (float)scale);
        ev.xbutton.button = (unsigned)button;
    }
    XSendEvent(dpy, c, False, 0, &ev);
    XFlush(dpy);
    pump(3);
}

static void click(float x, float y) {
    send_mouse(MotionNotify, x, y, 0);
    send_mouse(ButtonPress, x, y, Button1);
    send_mouse(ButtonRelease, x, y, Button1);
}

static void drag(float x, float y, float dy) {
    send_mouse(MotionNotify, x, y, 0);
    send_mouse(ButtonPress, x, y, Button1);
    for (int k = 1; k <= 8; k++) send_mouse(MotionNotify, x, y + dy * (float)k / 8, Button1);
    send_mouse(ButtonRelease, x, y + dy, Button1);
}

/* the parent window's pixels as a PNG, through the canvas code's writer (linked in) */
static void be32(unsigned char *b, unsigned v) { b[0] = (unsigned char)(v >> 24), b[1] = (unsigned char)(v >> 16), b[2] = (unsigned char)(v >> 8), b[3] = (unsigned char)v; }
static unsigned crc_t[256];
static unsigned crc(unsigned c, const unsigned char *b, size_t n) {
    if (!crc_t[1])
        for (unsigned k = 0; k < 256; k++) {
            unsigned v = k;
            for (int j = 0; j < 8; j++) v = v & 1 ? 0xedb88320u ^ (v >> 1) : v >> 1;
            crc_t[k] = v;
        }
    for (size_t i = 0; i < n; i++) c = crc_t[(c ^ b[i]) & 255] ^ (c >> 8);
    return c;
}
static void chunk(FILE *f, const char *t, const unsigned char *d, unsigned n) {
    unsigned char h[8];
    be32(h, n), memcpy(h + 4, t, 4);
    fwrite(h, 1, 8, f);
    if (n) fwrite(d, 1, n, f);
    be32(h, crc(crc(0xffffffffu, (const unsigned char *)t, 4), d, n) ^ 0xffffffffu);
    fwrite(h, 1, 4, f);
}
static double shot(const char *path, int w, int h) {
    XImage *img = XGetImage(dpy, parent, 0, 0, (unsigned)w, (unsigned)h, AllPlanes, ZPixmap);
    if (!img) return -1;
    size_t row = (size_t)w * 3 + 1, raw_len = row * (size_t)h;
    unsigned char *raw = malloc(raw_len);
    double lit = 0;
    for (int y = 0; y < h; y++) {
        raw[row * (size_t)y] = 0;
        for (int x = 0; x < w; x++) {
            unsigned long p = XGetPixel(img, x, y);
            unsigned char *q = raw + row * (size_t)y + 1 + 3 * x;
            q[0] = (unsigned char)(p >> 16), q[1] = (unsigned char)(p >> 8), q[2] = (unsigned char)p;
            lit += (q[0] + q[1] + q[2]) > 120;
        }
    }
    XDestroyImage(img);
    size_t blocks = (raw_len + 65534) / 65535;
    unsigned char *z = malloc(raw_len + blocks * 5 + 6), *q = z;
    *q++ = 0x78, *q++ = 1;
    unsigned a = 1, b = 0;
    for (size_t o = 0; o < raw_len;) {
        size_t n = raw_len - o > 65535 ? 65535 : raw_len - o;
        *q++ = o + n == raw_len, *q++ = (unsigned char)n, *q++ = (unsigned char)(n >> 8), *q++ = (unsigned char)~n,
        *q++ = (unsigned char)(~n >> 8);
        memcpy(q, raw + o, n);
        for (size_t i = 0; i < n; i++) a = (a + raw[o + i]) % 65521, b = (b + a) % 65521;
        q += n, o += n;
    }
    be32(q, b << 16 | a), q += 4;
    FILE *f = fopen(path, "wb");
    fwrite("\x89PNG\r\n\x1a\n", 1, 8, f);
    unsigned char ih[13];
    be32(ih, (unsigned)w), be32(ih + 4, (unsigned)h), ih[8] = 8, ih[9] = 2, ih[10] = ih[11] = ih[12] = 0;
    chunk(f, "IHDR", ih, 13), chunk(f, "IDAT", z, (unsigned)(q - z)), chunk(f, "IEND", NULL, 0);
    fclose(f);
    free(raw), free(z);
    return lit / ((double)w * h);
}

static double param_value(const char *name, clap_id *id_out) {
    const clap_plugin_params_t *pp = plug->get_extension(plug, CLAP_EXT_PARAMS);
    for (uint32_t i = 0; i < pp->count(plug); i++) {
        clap_param_info_t info;
        pp->get_info(plug, i, &info);
        if (!strcmp(info.name, name)) {
            double v;
            pp->get_value(plug, info.id, &v);
            if (id_out) *id_out = info.id;
            return v;
        }
    }
    return NAN;
}

static bool open_editor(const char *id, uint32_t *w, uint32_t *h) {
    const clap_plugin_entry_t *e = NULL;
    (void)e;
    gui = plug->get_extension(plug, CLAP_EXT_GUI);
    ptimer = plug->get_extension(plug, CLAP_EXT_TIMER_SUPPORT);
    pfd = plug->get_extension(plug, CLAP_EXT_POSIX_FD_SUPPORT);
    CHECK(gui && ptimer && pfd, "%s: gui, timer and fd extensions", id);
    if (!gui || !ptimer || !pfd) return false;
    const char *api;
    bool floating;
    CHECK(gui->get_preferred_api(plug, &api, &floating) && !strcmp(api, CLAP_WINDOW_API_X11) && !floating, "X11, embedded");
    CHECK(!gui->is_api_supported(plug, CLAP_WINDOW_API_X11, true), "no floating windows");
    CHECK(gui->create(plug, CLAP_WINDOW_API_X11, false), "create");
    CHECK(gui->set_scale(plug, scale), "scale %g", scale);
    CHECK(gui->get_size(plug, w, h) && *w > 600 && *h > 400, "a size (%ux%u)", *w, *h);
    parent = XCreateSimpleWindow(dpy, DefaultRootWindow(dpy), 0, 0, *w, *h, 0, 0, 0);
    XMapWindow(dpy, parent);
    XSync(dpy, False);
    clap_window_t win = {CLAP_WINDOW_API_X11, {.x11 = parent}};
    CHECK(gui->set_parent(plug, &win), "set_parent");
    CHECK(timer_count > 0 && fd_registered >= 0, "the host runs it (timer, fd)");
    CHECK(gui->show(plug), "show");
    pump(10);
    return true;
}

static void close_editor(void) {
    gui->hide(plug);
    gui->destroy(plug);
    CHECK(fd_registered == -1, "destroy gives the descriptor back");
    XDestroyWindow(dpy, parent);
    XSync(dpy, False);
}

static void synth(const clap_plugin_factory_t *f, const char *dir) {
    printf("-- Prismo's editor (scale %g)\n", scale);
    plug = f->create_plugin(f, &host, "tech.normalvector.prismo");
    plug->init(plug);
    plug->activate(plug, 48000, 1, 512);
    plug->start_processing(plug);
    playing = true;
    uint32_t w, h;
    if (!open_editor("prismo", &w, &h)) return;
    char path[512];
    static const char *const pages[] = {"osc", "filter", "mod", "fx"};
    static const float tabs[] = {463, 549, 634, 708}; /* the tabs' centres */
    for (int p = 0; p < 4; p++) {
        click(tabs[p], 25);
        snprintf(path, sizeof path, "%s/prismo-%s%s.png", dir, pages[p], scale > 1 ? "@2x" : "");
        double lit = shot(path, (int)w, (int)h);
        CHECK(lit > 0.02, "page %s draws (%.3f lit)", pages[p], lit);
    }
    /* drag A's level down: the host hears a gesture, values and its end, and the value moves */
    click(tabs[0], 25);
    clap_id level;
    double before = param_value("A LEVEL", &level);
    begins = values = ends = 0;
    drag(16 + 8 + 51.f / 2, 108 + 56 + 17, 60);
    double after = param_value("A LEVEL", NULL);
    CHECK(after < before - 0.1, "dragging A LEVEL down moves it (%g -> %g)", before, after);
    CHECK(begins == 1 && values >= 1 && ends == 1 && last_id == level && fabs(last_value - after) < 1e-6,
          "the host hears it: %d begin, %d values, %d end", begins, values, ends);
    /* double-click: back to its default */
    click(16 + 8 + 51.f / 2, 108 + 56 + 17);
    click(16 + 8 + 51.f / 2, 108 + 56 + 17);
    CHECK(fabs(param_value("A LEVEL", NULL) - 0.8) < 1e-6, "double-click resets (%g)", param_value("A LEVEL", NULL));
    /* a choice: open B's TYPE list and pick SAMPLE (the second) */
    double type0 = param_value("B TYPE", NULL);
    click(338 + 96 + 49, 56 + 16);
    snprintf(path, sizeof path, "%s/prismo-menu%s.png", dir, scale > 1 ? "@2x" : "");
    shot(path, (int)w, (int)h);
    click(338 + 96 + 30, 56 + 6 + 20 + 2 + 4 + 20 + 10);
    CHECK(type0 == 0 && param_value("B TYPE", NULL) == 1, "pick from a list (%g -> %g)", type0, param_value("B TYPE", NULL));
    /* the preset arrows load the next factory patch */
    click(374, 23);
    snprintf(path, sizeof path, "%s/prismo-preset%s.png", dir, scale > 1 ? "@2x" : "");
    shot(path, (int)w, (int)h);
    CHECK(fabs(param_value("LEVEL", NULL) - 0.7) < 1e-3 || param_value("A UNISON", NULL) != 1, "a factory patch loaded");
    close_editor();
    playing = false;
    plug->stop_processing(plug);
    plug->deactivate(plug);
    plug->destroy(plug);
}

/* the plugin's state, as text */
static int64_t mw(const clap_ostream_t *o, const void *b, uint64_t n) {
    char **s = o->ctx;
    size_t len = *s ? strlen(*s) : 0;
    *s = realloc(*s, len + n + 1);
    memcpy(*s + len, b, n);
    (*s)[len + n] = 0;
    return (int64_t)n;
}
static char *state(void) {
    char *s = NULL;
    const clap_plugin_state_t *st = plug->get_extension(plug, CLAP_EXT_STATE);
    clap_ostream_t o = {&s, mw};
    st->save(plug, &o);
    return s;
}
static int count_of(const char *s, const char *what) {
    int n = 0;
    for (const char *p = s; (p = strstr(p, what)); p++) n++;
    return n;
}

static void kit(const clap_plugin_factory_t *f, const char *dir) {
    printf("-- Prismo Kit's editor (scale %g)\n", scale);
    plug = f->create_plugin(f, &host, "tech.normalvector.prismo.kit");
    plug->init(plug);
    plug->activate(plug, 48000, 1, 512);
    plug->start_processing(plug);
    playing = true;
    uint32_t w, h;
    if (!open_editor("kit", &w, &h)) {
        plug->deactivate(plug), plug->destroy(plug);
        return;
    }
    char path[512];
    snprintf(path, sizeof path, "%s/kit%s.png", dir, scale > 1 ? "@2x" : "");
    double lit = shot(path, (int)w, (int)h);
    CHECK(lit > 0.02, "the kit draws (%.3f lit)", lit);
    /* a step: Rim (pad 2) on step 2 of pattern A, which is empty there */
    char *before = state();
    click(104 + 53.25f + 26, 428 + 12.6f + 6);
    char *after = state();
    CHECK(!strstr(before, "[1, 1, ") && strstr(after, "[1, 1, 0.85"), "clicking the grid sets a step");
    click(104 + 53.25f + 26, 428 + 12.6f + 6);
    char *again = state();
    CHECK(!strstr(again, "[1, 1, "), "and clicking again clears it");
    free(before), free(after), free(again);
    /* pattern B */
    click(232 + 25 + 11, 411);
    CHECK(param_value("Pattern", NULL) == 2, "pattern B picked (%g)", param_value("Pattern", NULL));
    /* a pad: Snare picks it (and plays it) */
    click(28 + 2 * 78 + 35, 84 + 3 * 74 + 33);
    snprintf(path, sizeof path, "%s/kit-snare%s.png", dir, scale > 1 ? "@2x" : "");
    shot(path, (int)w, (int)h);
    close_editor();
    playing = false;
    plug->stop_processing(plug);
    plug->deactivate(plug);
    plug->destroy(plug);
}

/* a pretend zenity that answers with one file, put first on the PATH */
static void fake_dialog(const char *dir, const char *wav) {
    char path[512];
    snprintf(path, sizeof path, "%s/zenity", dir);
    FILE *fp = fopen(path, "w");
    fprintf(fp, "#!/bin/sh\necho '%s'\n", wav);
    fclose(fp);
    chmod(path, 0755);
    char *old = getenv("PATH"), env[4096];
    snprintf(env, sizeof env, "%s:%s", dir, old ? old : "/usr/bin:/bin");
    setenv("PATH", env, 1);
    /* the WAV: a second of a C3 sine, 16-bit mono */
    FILE *w = fopen(wav, "wb");
    int frames = 48000;
    unsigned dlen = (unsigned)frames * 2, riff = 36 + dlen, sixteen = 16, rate = 48000, br = 96000;
    unsigned short fmt = 1, ch = 1, align = 2, bits = 16;
    fwrite("RIFF", 1, 4, w), fwrite(&riff, 4, 1, w), fwrite("WAVEfmt ", 1, 8, w), fwrite(&sixteen, 4, 1, w);
    fwrite(&fmt, 2, 1, w), fwrite(&ch, 2, 1, w), fwrite(&rate, 4, 1, w), fwrite(&br, 4, 1, w), fwrite(&align, 2, 1, w),
        fwrite(&bits, 2, 1, w), fwrite("data", 1, 4, w), fwrite(&dlen, 4, 1, w);
    for (int i = 0; i < frames; i++) {
        short v = (short)(12000 * sin(2 * 3.14159265 * 130.81 * i / 48000));
        fwrite(&v, 2, 1, w);
    }
    fclose(w);
}

static void sampler(const clap_plugin_factory_t *f, const char *dir) {
    printf("-- Prismo Sampler's editor (scale %g)\n", scale);
    plug = f->create_plugin(f, &host, "tech.normalvector.prismo.sampler");
    plug->init(plug);
    plug->activate(plug, 48000, 1, 512);
    plug->start_processing(plug);
    playing = true;
    uint32_t w, h;
    if (!open_editor("sampler", &w, &h)) return;
    char path[512];
    snprintf(path, sizeof path, "%s/sampler%s.png", dir, scale > 1 ? "@2x" : "");
    CHECK(shot(path, (int)w, (int)h) > 0.02, "the sampler draws");
    /* a zone's gain, dragged down: the instrument (and so the state) has it */
    char *before = state();
    drag(24 + 6 * 65.6f + 32.8f, 424 + 17, 50);
    char *after = state();
    CHECK(count_of(before, "\"gain_db\": 0") > count_of(after, "\"gain_db\": 0"), "dragging a zone's gain changes it");
    free(before), free(after);
    /* add a sample from a file (the dialog answers with a C3 sine) */
    char wav[512];
    snprintf(wav, sizeof wav, "%s/sine C3.wav", dir);
    fake_dialog(dir, wav);
    before = state();
    click(486 + 58, 23);
    pump(5);
    after = state();
    CHECK(count_of(after, "\"sample\":") == count_of(before, "\"sample\":") + 1, "Add sample adds a zone");
    CHECK(strstr(after, "\"name\": \"sine C3\"") && strstr(after, "\"root\": 48"), "named, with its root from its name (C3)");
    snprintf(path, sizeof path, "%s/sampler-added%s.png", dir, scale > 1 ? "@2x" : "");
    shot(path, (int)w, (int)h);
    /* and remove it again */
    click(608 + 55, 23);
    pump(5);
    char *removed = state();
    CHECK(count_of(removed, "\"sample\":") == count_of(before, "\"sample\":"), "Remove zone removes it");
    free(before), free(after), free(removed);
    close_editor();
    playing = false;
    plug->stop_processing(plug);
    plug->deactivate(plug);
    plug->destroy(plug);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    const char *path = argc > 1 ? argv[1] : "build/prismo.clap", *dir = argc > 2 ? argv[2] : "build/shots";
    mkdir(dir, 0755);
    dpy = XOpenDisplay(NULL);
    if (!dpy) {
        printf("no X display (run under xvfb-run)\n");
        return 1;
    }
    void *lib = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        printf("can't load %s: %s\n", path, dlerror());
        return 1;
    }
    const clap_plugin_entry_t *entry = dlsym(lib, "clap_entry");
    entry->init(path);
    const clap_plugin_factory_t *f = entry->get_factory(CLAP_PLUGIN_FACTORY_ID);
    for (int s = 1; s <= 2; s++) {
        scale = s;
        synth(f, dir);
        kit(f, dir);
        sampler(f, dir);
    }
    entry->deinit();
    dlclose(lib);
    XCloseDisplay(dpy);
    printf("%d checks, %d failed\n", checks, failures);
    return failures != 0;
}
