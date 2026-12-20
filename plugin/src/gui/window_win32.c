/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* window_win32.c -- the editor on Windows: a child window that blits the editor's pixels with
 * SetDIBitsToDevice and runs on a window timer. */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <windowsx.h>
#include <commdlg.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "gui.h"

struct pg_window {
    pg_gui *g;
    HWND hwnd;
    pg_canvas c;
    pg_input in;
    bool tracking;
};

static const char CLASS_NAME[] = "PrismoEditor_0_3_0";
static ATOM class_atom;
static HINSTANCE module(void) {
    HMODULE m = NULL;
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       (LPCSTR)&module, &m);
    return m;
}

const char *pg_window_api(void) { return CLAP_WINDOW_API_WIN32; }

double pg_now(void) {
    LARGE_INTEGER f, t;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&t);
    return (double)t.QuadPart / (double)f.QuadPart;
}

void pg_window_size(pg_gui *g, uint32_t *w, uint32_t *h) {
    *w = (uint32_t)ceil(g->ed->w * g->scale);
    *h = (uint32_t)ceil(g->ed->h * g->scale);
}

static void draw(pg_window *w) {
    pg_editor *ed = w->g->ed;
    w->in.time = pg_now();
    ed->frame(ed->self, &w->c, &w->in);
    w->in.wheel = 0;
    InvalidateRect(w->hwnd, NULL, FALSE);
}

static void take(pg_window *w, LPARAM lp, WPARAM wp) {
    float s = (float)w->g->scale;
    w->in.x = (float)GET_X_LPARAM(lp) / s, w->in.y = (float)GET_Y_LPARAM(lp) / s;
    w->in.inside = true;
    w->in.shift = (wp & MK_SHIFT) != 0;
    if (!w->tracking) {
        TRACKMOUSEEVENT t = {sizeof t, TME_LEAVE, w->hwnd, 0};
        TrackMouseEvent(&t);
        w->tracking = true;
    }
}

static LRESULT CALLBACK proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    pg_window *w = (pg_window *)GetWindowLongPtrA(hwnd, GWLP_USERDATA);
    if (!w) return DefWindowProcA(hwnd, msg, wp, lp);
    switch (msg) {
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        BITMAPINFO bi;
        memset(&bi, 0, sizeof bi);
        bi.bmiHeader.biSize = sizeof bi.bmiHeader;
        bi.bmiHeader.biWidth = w->c.w;
        bi.bmiHeader.biHeight = -w->c.h; /* top down */
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        SetDIBitsToDevice(dc, 0, 0, (DWORD)w->c.w, (DWORD)w->c.h, 0, 0, 0, (UINT)w->c.h, w->c.px, &bi, DIB_RGB_COLORS);
        EndPaint(hwnd, &ps);
        return 0;
    }
    case WM_ERASEBKGND:
        return 1;
    case WM_LBUTTONDOWN:
    case WM_RBUTTONDOWN:
        take(w, lp, wp);
        w->in.down = true;
        w->in.right = msg == WM_RBUTTONDOWN || (wp & MK_CONTROL);
        SetCapture(hwnd);
        draw(w);
        return 0;
    case WM_LBUTTONUP:
    case WM_RBUTTONUP:
        take(w, lp, wp);
        w->in.down = false;
        ReleaseCapture();
        draw(w);
        return 0;
    case WM_MOUSEMOVE:
        take(w, lp, wp);
        draw(w);
        return 0;
    case WM_MOUSELEAVE:
        w->tracking = false;
        if (!w->in.down) w->in.inside = false;
        draw(w);
        return 0;
    case WM_MOUSEWHEEL:
        w->in.wheel += (float)GET_WHEEL_DELTA_WPARAM(wp) / WHEEL_DELTA;
        draw(w);
        return 0;
    case WM_TIMER:
        pg_window_tick(w);
        return 0;
    default:
        return DefWindowProcA(hwnd, msg, wp, lp);
    }
}

pg_window *pg_window_open(pg_gui *g, const clap_window_t *parent) {
    pg_window *w = calloc(1, sizeof *w);
    if (!w) return NULL;
    w->g = g;
    w->in.x = w->in.y = -100;
    if (!class_atom) {
        WNDCLASSA wc;
        memset(&wc, 0, sizeof wc);
        wc.lpfnWndProc = proc;
        wc.hInstance = module();
        wc.hCursor = LoadCursor(NULL, IDC_ARROW);
        wc.lpszClassName = CLASS_NAME;
        class_atom = RegisterClassA(&wc);
    }
    if (!pg_canvas_init(&w->c, g->ed->w, g->ed->h, (float)g->scale)) goto fail;
    w->hwnd = CreateWindowExA(0, CLASS_NAME, "Prismo", WS_CHILD | WS_CLIPSIBLINGS, 0, 0, w->c.w, w->c.h,
                              (HWND)parent->win32, NULL, module(), NULL);
    if (!w->hwnd) goto fail;
    SetWindowLongPtrA(w->hwnd, GWLP_USERDATA, (LONG_PTR)w);
    SetTimer(w->hwnd, 1, 33, NULL);
    draw(w);
    return w;
fail:
    pg_canvas_free(&w->c);
    free(w);
    return NULL;
}

void pg_window_close(pg_window *w) {
    if (!w) return;
    if (w->hwnd) {
        KillTimer(w->hwnd, 1);
        SetWindowLongPtrA(w->hwnd, GWLP_USERDATA, 0);
        DestroyWindow(w->hwnd);
    }
    pg_canvas_free(&w->c);
    free(w);
}

void pg_window_show(pg_window *w, bool show) { ShowWindow(w->hwnd, show ? SW_SHOW : SW_HIDE); }

char *pg_open_file(pg_gui *g, const char *title) {
    char path[MAX_PATH] = {0};
    OPENFILENAMEA o;
    memset(&o, 0, sizeof o);
    o.lStructSize = sizeof o;
    o.lpstrFilter = "WAV files\0*.wav\0All files\0*.*\0";
    o.lpstrFile = path;
    o.nMaxFile = MAX_PATH;
    o.lpstrTitle = title;
    o.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if (!GetOpenFileNameA(&o)) return NULL;
    char *out = malloc(strlen(path) + 1);
    if (out) strcpy(out, path);
    return out;
}

void pg_window_tick(pg_window *w) {
    pg_editor *ed = w->g->ed;
    if (ed->tick(ed->self)) draw(w);
}

void pg_window_events(pg_window *w) {}
int pg_window_fd(pg_window *w) { return -1; }
