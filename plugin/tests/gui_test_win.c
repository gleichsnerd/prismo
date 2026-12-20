/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* gui_test_win.c -- the editors on Windows (window_win32.c): a parent window, the gui extension,
 * mouse messages to the editor's child window, and a screenshot of each plugin's editor. Built
 * with MinGW and run on Windows or under Wine:
 *
 *     gui_test_win.exe Prismo.clap shots */
#include <clap/clap.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static int checks, failures;
#define CHECK(c, ...)                                                                                                   \
    do {                                                                                                                \
        checks++;                                                                                                       \
        if (!(c)) {                                                                                                     \
            failures++;                                                                                                 \
            printf("FAIL %s:%d: ", __FILE__, __LINE__);                                                                 \
            printf(__VA_ARGS__);                                                                                        \
            printf("\n");                                                                                               \
        }                                                                                                               \
    } while (0)

static const clap_plugin_t *plug;
static int flush_requests, begins, ends, values;
static void rescan(const clap_host_t *h, clap_param_rescan_flags f) {}
static void clear(const clap_host_t *h, clap_id id, clap_param_clear_flags f) {}
static void request_flush(const clap_host_t *h) { flush_requests++; }
static const clap_host_params_t params = {rescan, clear, request_flush};
static const void *host_ext(const clap_host_t *h, const char *id) { return strcmp(id, CLAP_EXT_PARAMS) ? NULL : &params; }
static void noop(const clap_host_t *h) {}
static const clap_host_t host = {CLAP_VERSION_INIT, NULL, "win gui test", "Prismo", "", "0", host_ext, noop, noop, noop};
static uint32_t ev_size(const clap_input_events_t *l) { return 0; }
static const clap_event_header_t *ev_get(const clap_input_events_t *l, uint32_t i) { return NULL; }
static bool ev_push(const clap_output_events_t *l, const clap_event_header_t *e) {
    begins += e->type == CLAP_EVENT_PARAM_GESTURE_BEGIN;
    ends += e->type == CLAP_EVENT_PARAM_GESTURE_END;
    values += e->type == CLAP_EVENT_PARAM_VALUE;
    return true;
}

static void pump(int ms) {
    DWORD until = GetTickCount() + (DWORD)ms;
    while (GetTickCount() < until) {
        MSG m;
        while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) TranslateMessage(&m), DispatchMessageA(&m);
        if (flush_requests) {
            flush_requests = 0;
            const clap_plugin_params_t *pp = plug->get_extension(plug, CLAP_EXT_PARAMS);
            clap_input_events_t in = {NULL, ev_size, ev_get};
            clap_output_events_t out = {NULL, ev_push};
            pp->flush(plug, &in, &out);
        }
        Sleep(5);
    }
}

static HWND parent_hwnd, child;
static void mouse(UINT msg, int x, int y, WPARAM keys) {
    SendMessageA(child, msg, keys, MAKELPARAM(x, y));
    pump(40);
}

static double value_of(const char *name) {
    const clap_plugin_params_t *pp = plug->get_extension(plug, CLAP_EXT_PARAMS);
    for (uint32_t i = 0; i < pp->count(plug); i++) {
        clap_param_info_t info;
        pp->get_info(plug, i, &info);
        if (!strcmp(info.name, name)) {
            double v;
            pp->get_value(plug, info.id, &v);
            return v;
        }
    }
    return NAN;
}

/* the child window's pixels to a 24-bit BMP (simple, and every viewer opens it) */
static double shot(const char *path, int w, int h) {
    HDC src = GetDC(child), mem = CreateCompatibleDC(src);
    HBITMAP bm = CreateCompatibleBitmap(src, w, h);
    HGDIOBJ old = SelectObject(mem, bm);
    BitBlt(mem, 0, 0, w, h, src, 0, 0, SRCCOPY);
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader, bi.bmiHeader.biWidth = w, bi.bmiHeader.biHeight = h;
    bi.bmiHeader.biPlanes = 1, bi.bmiHeader.biBitCount = 24, bi.bmiHeader.biCompression = BI_RGB;
    int row = (w * 3 + 3) & ~3;
    unsigned char *px = malloc((size_t)row * (size_t)h);
    GetDIBits(mem, bm, 0, (UINT)h, px, &bi, DIB_RGB_COLORS);
    double lit = 0;
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) {
            unsigned char *p = px + (size_t)y * (size_t)row + 3 * x;
            lit += p[0] + p[1] + p[2] > 120;
        }
    FILE *f = fopen(path, "wb");
    BITMAPFILEHEADER fh = {0x4d42, (DWORD)(sizeof fh + sizeof bi.bmiHeader + (size_t)row * (size_t)h), 0, 0,
                           (DWORD)(sizeof fh + sizeof bi.bmiHeader)};
    fwrite(&fh, sizeof fh, 1, f), fwrite(&bi.bmiHeader, sizeof bi.bmiHeader, 1, f), fwrite(px, (size_t)row, (size_t)h, f);
    fclose(f);
    free(px);
    SelectObject(mem, old), DeleteObject(bm), DeleteDC(mem), ReleaseDC(child, src);
    return lit / ((double)w * h);
}

static void editor(const clap_plugin_factory_t *f, const char *id, const char *name, const char *dir) {
    printf("-- %s\n", name);
    plug = f->create_plugin(f, &host, id);
    CHECK(plug && plug->init(plug), "%s: create", name);
    plug->activate(plug, 48000, 1, 512);
    const clap_plugin_gui_t *gui = plug->get_extension(plug, CLAP_EXT_GUI);
    const char *api;
    bool floating;
    CHECK(gui && gui->get_preferred_api(plug, &api, &floating) && !strcmp(api, CLAP_WINDOW_API_WIN32), "win32");
    CHECK(gui->create(plug, CLAP_WINDOW_API_WIN32, false) && gui->set_scale(plug, 1), "create");
    uint32_t w = 0, h = 0;
    gui->get_size(plug, &w, &h);
    parent_hwnd = CreateWindowExA(0, "STATIC", "host", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, (int)w + 40, (int)h + 60, NULL,
                                  NULL, GetModuleHandleA(NULL), NULL);
    clap_window_t win = {CLAP_WINDOW_API_WIN32, {.win32 = parent_hwnd}};
    CHECK(gui->set_parent(plug, &win) && gui->show(plug), "set_parent and show");
    child = GetWindow(parent_hwnd, GW_CHILD);
    CHECK(child != NULL, "a child window");
    pump(400); /* the timer draws it */
    char path[512];
    snprintf(path, sizeof path, "%s/win-%s.bmp", dir, name);
    double lit = shot(path, (int)w, (int)h);
    CHECK(lit > 0.02, "%s draws (%.3f lit)", name, lit);
    if (!strcmp(name, "prismo")) { /* drag A LEVEL down; the host hears it */
        double before = value_of("A LEVEL");
        int x = 16 + 8 + 25, y = 108 + 56 + 17;
        mouse(WM_MOUSEMOVE, x, y, 0);
        mouse(WM_LBUTTONDOWN, x, y, MK_LBUTTON);
        for (int k = 1; k <= 6; k++) mouse(WM_MOUSEMOVE, x, y + 10 * k, MK_LBUTTON);
        mouse(WM_LBUTTONUP, x, y + 60, 0);
        double after = value_of("A LEVEL");
        CHECK(after < before - 0.1, "dragging a knob (%g -> %g)", before, after);
        CHECK(begins == 1 && ends == 1 && values >= 1, "the host hears it (%d, %d, %d)", begins, values, ends);
        mouse(WM_LBUTTONDOWN, 549, 25, MK_LBUTTON); /* the FILTER + AMP tab */
        mouse(WM_LBUTTONUP, 549, 25, 0);
        pump(100);
        snprintf(path, sizeof path, "%s/win-prismo-filter.bmp", dir);
        shot(path, (int)w, (int)h);
    }
    gui->destroy(plug);
    DestroyWindow(parent_hwnd);
    plug->deactivate(plug);
    plug->destroy(plug);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    const char *path = argc > 1 ? argv[1] : "Prismo.clap", *dir = argc > 2 ? argv[2] : ".";
    CreateDirectoryA(dir, NULL);
    HMODULE lib = LoadLibraryA(path);
    if (!lib) {
        printf("can't load %s\n", path);
        return 1;
    }
    const clap_plugin_entry_t *entry = (const clap_plugin_entry_t *)GetProcAddress(lib, "clap_entry");
    entry->init(path);
    const clap_plugin_factory_t *f = entry->get_factory(CLAP_PLUGIN_FACTORY_ID);
    editor(f, "tech.normalvector.prismo", "prismo", dir);
    editor(f, "tech.normalvector.prismo.kit", "kit", dir);
    editor(f, "tech.normalvector.prismo.sampler", "sampler", dir);
    entry->deinit();
    FreeLibrary(lib);
    printf("%d checks, %d failed\n", checks, failures);
    return failures != 0;
}
