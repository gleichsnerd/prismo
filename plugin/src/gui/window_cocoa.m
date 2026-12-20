/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* window_cocoa.m -- the editor on a Mac: an NSView in the host's view, drawing the editor's
 * pixels at the screen's backing scale (2 on Retina), with a timer of its own. Manual
 * reference counting (no ARC), so it builds with any clang. */
#import <Cocoa/Cocoa.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "gui.h"

struct pg_window {
    pg_gui *g;
    NSView *view;
    NSTimer *timer;
    pg_canvas c;
    pg_input in;
    bool drawn;
};

/* a class name of our own, versioned: two Prismo builds loaded at once must not share one */
#define VIEW_CLASS PrismoEditorView_0_3_0

@interface VIEW_CLASS : NSView {
  @public
    struct pg_window *win;
    NSTrackingArea *area;
}
@end

static void render(struct pg_window *w, float scale) {
    pg_editor *ed = w->g->ed;
    if (!w->c.px || fabsf(w->c.scale - scale) > 0.01f) {
        pg_canvas_free(&w->c);
        if (!pg_canvas_init(&w->c, ed->w, ed->h, scale)) return;
    }
    w->in.time = pg_now();
    ed->frame(ed->self, &w->c, &w->in);
    w->in.wheel = 0;
    w->drawn = true;
}

@implementation VIEW_CLASS

- (BOOL)isFlipped {
    return YES;
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}

- (float)backing {
    NSWindow *window = [self window];
    return window ? (float)[window backingScaleFactor] : (float)[[NSScreen mainScreen] backingScaleFactor];
}

- (void)drawRect:(NSRect)dirty {
    if (!win) return;
    float scale = [self backing];
    if (!win->drawn || fabsf(win->c.scale - scale) > 0.01f) render(win, scale);
    if (!win->c.px) return;
    unsigned char *planes[1] = {(unsigned char *)win->c.px};
    /* the canvas is 0xAARRGGBB words: little-endian, alpha first */
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc]
        initWithBitmapDataPlanes:planes
                      pixelsWide:win->c.w
                      pixelsHigh:win->c.h
                   bitsPerSample:8
                 samplesPerPixel:4
                        hasAlpha:YES
                        isPlanar:NO
                  colorSpaceName:NSDeviceRGBColorSpace
                    bitmapFormat:(NSBitmapFormat)(NSBitmapFormatAlphaFirst | NSBitmapFormatThirtyTwoBitLittleEndian)
                     bytesPerRow:win->c.w * 4
                    bitsPerPixel:32];
    [rep drawInRect:[self bounds]
           fromRect:NSZeroRect
          operation:NSCompositingOperationCopy
           fraction:1.0
     respectFlipped:YES
              hints:nil];
    [rep release];
}

- (void)updateTrackingAreas {
    if (area) {
        [self removeTrackingArea:area];
        [area release];
    }
    area = [[NSTrackingArea alloc]
        initWithRect:[self bounds]
             options:(NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveAlways | NSTrackingInVisibleRect)
               owner:self
            userInfo:nil];
    [self addTrackingArea:area];
    [super updateTrackingAreas];
}

- (void)take:(NSEvent *)e {
    NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil];
    win->in.x = (float)p.x, win->in.y = (float)p.y; /* points: the editor's own units */
    win->in.inside = true;
    win->in.shift = ([e modifierFlags] & NSEventModifierFlagShift) != 0;
}

- (void)again {
    render(win, [self backing]);
    [self setNeedsDisplay:YES];
}

- (void)mouseDown:(NSEvent *)e {
    [self take:e];
    win->in.down = true;
    win->in.right = ([e modifierFlags] & NSEventModifierFlagControl) != 0;
    [self again];
}
- (void)mouseUp:(NSEvent *)e {
    [self take:e];
    win->in.down = false;
    [self again];
}
- (void)mouseDragged:(NSEvent *)e {
    [self take:e];
    [self again];
}
- (void)mouseMoved:(NSEvent *)e {
    [self take:e];
    [self again];
}
- (void)rightMouseDown:(NSEvent *)e {
    [self take:e];
    win->in.down = true;
    win->in.right = true;
    [self again];
}
- (void)rightMouseUp:(NSEvent *)e {
    [self take:e];
    win->in.down = false;
    [self again];
}
- (void)mouseEntered:(NSEvent *)e {
    [self take:e];
    [self again];
}
- (void)mouseExited:(NSEvent *)e {
    if (!win->in.down) win->in.inside = false;
    [self again];
}
- (void)scrollWheel:(NSEvent *)e {
    [self take:e];
    float dy = (float)[e scrollingDeltaY];
    if ([e hasPreciseScrollingDeltas]) dy /= 8.f;
    win->in.wheel += dy;
    [self again];
}

- (void)tick:(NSTimer *)t {
    if (!win) return;
    pg_editor *ed = win->g->ed;
    if (ed->tick(ed->self)) [self again];
}

- (void)dealloc {
    if (area) [area release];
    [super dealloc];
}

@end

const char *pg_window_api(void) { return CLAP_WINDOW_API_COCOA; }

double pg_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec * 1e-9;
}

void pg_window_size(pg_gui *g, uint32_t *w, uint32_t *h) {
    *w = (uint32_t)g->ed->w; /* points */
    *h = (uint32_t)g->ed->h;
}

pg_window *pg_window_open(pg_gui *g, const clap_window_t *parent) {
    struct pg_window *w = calloc(1, sizeof *w);
    if (!w) return NULL;
    w->g = g;
    w->in.x = w->in.y = -100;
    VIEW_CLASS *view = [[VIEW_CLASS alloc] initWithFrame:NSMakeRect(0, 0, g->ed->w, g->ed->h)];
    view->win = w;
    w->view = view;
    [(NSView *)parent->cocoa addSubview:view];
    w->timer = [NSTimer timerWithTimeInterval:1.0 / 30.0 target:view selector:@selector(tick:) userInfo:nil repeats:YES];
    [[NSRunLoop currentRunLoop] addTimer:w->timer forMode:NSRunLoopCommonModes];
    [view setNeedsDisplay:YES];
    return w;
}

void pg_window_close(pg_window *w) {
    if (!w) return;
    [w->timer invalidate];
    VIEW_CLASS *view = (VIEW_CLASS *)w->view;
    view->win = NULL;
    [view removeFromSuperview];
    [view release];
    pg_canvas_free(&w->c);
    free(w);
}

void pg_window_show(pg_window *w, bool show) { [w->view setHidden:!show]; }

char *pg_open_file(pg_gui *g, const char *title) {
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    [panel setTitle:[NSString stringWithUTF8String:title]];
    [panel setCanChooseFiles:YES];
    [panel setCanChooseDirectories:NO];
    [panel setAllowsMultipleSelection:NO];
    [panel setAllowedFileTypes:@[ @"wav", @"WAV" ]];
    if ([panel runModal] != NSModalResponseOK) return NULL;
    const char *path = [[[panel URL] path] UTF8String];
    if (!path) return NULL;
    char *out = malloc(strlen(path) + 1);
    if (out) strcpy(out, path);
    return out;
}

void pg_window_tick(pg_window *w) { [(VIEW_CLASS *)w->view tick:nil]; }
void pg_window_events(pg_window *w) {}
int pg_window_fd(pg_window *w) { return -1; }
