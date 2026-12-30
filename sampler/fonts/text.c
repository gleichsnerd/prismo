/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* text.c -- an .sfz's text. `<region>` is one recording on some keys; what's said under `<group>`, `<master>`
 * and `<global>` is so for all the regions after it, unless one says otherwise itself. */
#include "internal.h"

#include <stdlib.h>

/* Regions read before giving up, and how much text: it's a mistake, or meant badly. */
#define MOST 100000
#define MOST_TEXT ((size_t)64 << 20)
#define TOO_BIG "it's too big to be an instrument"

static int blank(char c) { return c == ' ' || (c >= '\t' && c <= '\r'); }
static const char *skip(const char *s) {
    while (blank(*s)) s++;
    return s;
}
int begins_with(const char *s, const char *start) { return !strncmp(s, start, strlen(start)); }

static void lower(char *s) {
    for (; *s; s++)
        if (*s >= 'A' && *s <= 'Z') *s = (char)(*s + 32);
}

/* A piece of text without the blanks at its ends. */
static char *trimmed(job *j, const char *s, const char *end) {
    while (s < end && blank(*s)) s++;
    while (end > s && blank(end[-1])) end--;
    return take_text(j, s, (size_t)(end - s));
}

/* ---- numbers ---- */

/* As far as it goes: how long that is, or 0. (Not strtof, which wants a comma in some countries.) */
static size_t digits(const char *s, double *to) {
    double x = 0, small = 1;
    size_t i = *s == '+' || *s == '-';
    int any = 0, dots = 0;
    for (; (s[i] >= '0' && s[i] <= '9') || s[i] == '.'; i++) {
        if (s[i] == '.')
            dots++;
        else {
            any = 1;
            x = x * 10 + (s[i] - '0');
            if (dots) small *= 10;
        }
    }
    if (!any || dots > 1) return 0;
    x /= small;
    *to = *s == '-' ? -x : x;
    return i;
}
int number(const char *s, float *to) {
    double x;
    if (!digits(skip(s), &x)) return 0;
    *to = isfinite(x) ? (float)clampf((float)x, -1e30f, 1e30f) : 0.f;
    return 1;
}
int whole_number(const char *s, double *to) {
    s = skip(s);
    const size_t n = digits(s, to);
    return n && !*skip(s + n) && isfinite(*to);
}

/* ---- remarks, #include and #define ---- */

typedef struct buffer {
    char *s;
    size_t len, room;
} buffer;
static void add(job *j, buffer *b, const char *s, size_t n) {
    if (b->len + n > MOST_TEXT) give_up(j, TOO_BIG);
    if (b->len + n + 1 > b->room) {
        const size_t room = 2 * (b->len + n + 256);
        char *to = take(j, room);
        if (b->len) memcpy(to, b->s, b->len);
        b->s = to, b->room = room;
    }
    memcpy(b->s + b->len, s, n);
    b->s[b->len += n] = 0;
}

typedef struct define {
    const char *name, *value;
} define;
typedef struct reader {
    job *j;
    sfz *s;
    buffer out, line, was; /* all of it as one text; and one line, before and after names are put in */
    define *names;
    int count, room;
} reader;

/* What's between slash and star, out. What's on either side of it are still two lines, if they were. */
static void without_blocks(char *s) {
    char *to = s;
    while (*s) {
        if (s[0] != '/' || s[1] != '*') {
            *to++ = *s++;
            continue;
        }
        char *end = strstr(s + 2, "*/");
        end = end ? end + 2 : s + strlen(s);
        *to++ = memchr(s, '\n', (size_t)(end - s)) ? '\n' : ' ';
        s = end;
    }
    *to = 0;
}

/* A line without its remark. (Two slashes in the middle of a path aren't one.) */
static void without_remark(char *line) {
    for (char *c = line; (c = strstr(c, "//")); c += 2)
        if (c == line || blank(c[-1])) {
            *c = 0;
            return;
        }
}

/* The names in it made what they stand for. Longer names come before those they begin with. */
static const char *put_in(reader *r, const char *s) {
    r->line.len = 0;
    add(r->j, &r->line, s, strlen(s));
    if (!strchr(s, '$')) return r->line.s;
    for (int i = 0; i < r->count; i++) {
        const define *d = &r->names[i];
        if (d->name[0] != '$' || !strstr(r->line.s, d->name)) continue;
        const buffer was = r->line;
        r->line = r->was, r->was = was;
        r->line.len = 0;
        const char *from = r->was.s;
        for (const char *at; (at = strstr(from, d->name)); from = at + strlen(d->name)) {
            add(r->j, &r->line, from, (size_t)(at - from));
            add(r->j, &r->line, d->value, strlen(d->value));
        }
        add(r->j, &r->line, from, strlen(from));
    }
    return r->line.s;
}

static void name_it(reader *r, const char *name, const char *value) {
    int n = 0;
    for (int i = 0; i < r->count; i++)
        if (strcmp(r->names[i].name, name)) r->names[n++] = r->names[i];
    r->count = n;
    r->names = grown(r->j, r->names, r->count, &r->room, sizeof *r->names);
    int at = r->count++;
    for (; at > 0 && strlen(r->names[at - 1].name) < strlen(name); at--) r->names[at] = r->names[at - 1];
    r->names[at] = (define){name, value};
}

/* Every #define in a line is heeded, and gone from it. */
static void defines(reader *r, char *line) {
    for (char *at; (at = strstr(line, "#define"));) {
        const char *name = skip(at + 7), *end = name;
        while (*end && !blank(*end)) end++;
        if (end == name) return;
        const char *value = skip(end), *after = value;
        while (*after && !blank(*after)) after++;
        char *its_name = take_text(r->j, name, (size_t)(end - name));
        const char *means = put_in(r, take_text(r->j, value, (size_t)(after - value)));
        name_it(r, its_name, take_text(r->j, means, strlen(means)));
        *at = ' ';
        memmove(at + 1, after, strlen(after) + 1);
    }
}

static void add_line(reader *r, const char *line) {
    const char *s = put_in(r, line);
    if (!*skip(s)) return;
    add(r->j, &r->out, s, strlen(s));
    add(r->j, &r->out, "\n", 1);
}

static char *whole_file(job *j, const char *path) {
    FILE *f = disk_open(path);
    if (!f) return NULL;
    j->file = f;
    const long long size = disk_size(f);
    if (size < 0 || (size_t)size > MOST_TEXT) give_up(j, TOO_BIG);
    char *s = take(j, (size_t)size + 1);
    const size_t n = disk_seek(f, 0) ? 0 : fread(s, 1, (size_t)size, f);
    s[n] = 0;
    /* (A nothing in the middle would end it.) */
    for (size_t i = 0; i < n; i++)
        if (!s[i]) s[i] = ' ';
    fclose(f);
    j->file = NULL;
    return s;
}

/* 0, or -1 if it can't be read. */
static int read_text(reader *r, const char *path, int deep) {
    sfz *f = r->s;
    char *s = whole_file(r->j, path);
    if (!s) return -1;
    if (begins_with(s, "\xef\xbb\xbf")) s += 3;
    without_blocks(s);
    f->texts = grown(r->j, f->texts, f->text_count, &f->text_room, sizeof *f->texts);
    f->texts[f->text_count++] = joined(r->j, path, "");
    while (s) {
        char *line = s;
        s = strchr(s, '\n');
        if (s) *s++ = 0;
        without_remark(line);
        defines(r, line);
        char *in = strstr(line, "#include");
        if (in) {
            char *name = strchr(in, '"'), *end = name ? strchr(name + 1, '"') : NULL;
            *in = 0;
            char *at = NULL;
            if (name) at = beside_find(&f->here, put_in(r, end ? take_text(r->j, name + 1, (size_t)(end - name - 1)) : name + 1));
            add_line(r, line);
            /* One that can't be read is left out, as one that isn't there is. */
            if (at && deep < 16 && f->text_count < 2000) read_text(r, at, deep + 1);
        } else
            add_line(r, line);
    }
    return 0;
}

/* ---- headings, and what's said under them ---- */

static void say(job *j, level *l, const char *name, const char *value) {
    for (int i = 0; i < l->count; i++)
        if (!strcmp(l->all[i].name, name)) {
            l->all[i].value = value;
            return;
        }
    l->all = grown(j, l->all, l->count, &l->room, sizeof *l->all);
    l->all[l->count++] = (said){name, value};
}
static const char *said_in(const level *l, const char *name) {
    for (int i = 0; i < l->count; i++)
        if (!strcmp(l->all[i].name, name)) return l->all[i].value;
    return NULL;
}

/* One name for what has several. */
static const char *plain(const char *name) {
    static const char *const twice[][2] = {{"loopmode", "loop_mode"}, {"loopstart", "loop_start"}, {"loopend", "loop_end"},
                                           {"pitch", "tune"}, {"polyphony_group", "group"}, {"gain", "volume"}, {"filtype", "fil_type"}};
    for (size_t i = 0; i < sizeof twice / sizeof *twice; i++)
        if (!strcmp(name, twice[i][0])) return twice[i][1];
    return name;
}

typedef struct parser {
    job *j;
    sfz *s;
    level *levels[LEVELS], *control;
    int at; /* one of the levels, LEVELS under <control>, or -1 under what isn't read */
} parser;

static int amount_in(const level *l, const char *name) {
    float x = 0.f;
    const char *s = said_in(l, name);
    return s && number(s, &x) ? (int)clampf(x, -1e6f, 1e6f) : 0;
}

static void finish(parser *p) {
    sfz *s = p->s;
    if (p->at != REGION) return;
    if (s->count >= MOST) give_up(p->j, TOO_BIG);
    s->regions = grown(p->j, s->regions, s->count, &s->room, sizeof *s->regions);
    region *r = &s->regions[s->count++];
    for (int i = 0; i < LEVELS; i++) r->levels[i] = p->levels[i];
    const char *folder = said_in(p->control, "default_path");
    r->folder = folder ? folder : "";
    r->up = clampi(amount_in(p->control, "note_offset"), -127, 127) + 12 * clampi(amount_in(p->control, "octave_offset"), -10, 10);
}

static void heading(parser *p, const char *name) {
    static const char *const names[LEVELS + 1] = {"global", "master", "group", "region", "control"};
    finish(p);
    p->at = -1;
    for (int i = 0; i <= LEVELS; i++)
        if (!strcmp(name, names[i])) p->at = i;
    /* (Regions have the old ones yet, so these are new.) */
    for (int i = p->at; i >= 0 && i < LEVELS; i++) p->levels[i] = take(p->j, sizeof(level));
}

static void set_knob(parser *p, const char *cc, const char *value, float most) {
    double n;
    float at = 0.f;
    sfz *s = p->s;
    if (!whole_number(cc, &n) || n < 0 || n >= PRISMO_SAMPLER_FROM_PRESSURE) return;
    number(value, &at);
    int i = 0;
    while (i < s->knob_count && s->knobs[i].cc != (int)n) i++;
    if (i == s->knob_count) {
        s->knobs = grown(p->j, s->knobs, s->knob_count, &s->knob_room, sizeof *s->knobs);
        s->knob_count++;
    }
    s->knobs[i] = (knob){(int)n, clampf(at / most, 0.f, 1.f)};
}

static void one(parser *p, const char *name, const char *value) {
    if (p->at >= 0 && p->at < LEVELS)
        say(p->j, p->levels[p->at], plain(name), value);
    else if (p->at == LEVELS) {
        if (begins_with(name, "set_cc"))
            set_knob(p, name + 6, value, 127.f);
        else if (begins_with(name, "set_hdcc"))
            set_knob(p, name + 8, value, 1.f);
        say(p->j, p->control, name, value);
    }
}

/* What's in a line, in order: a heading, or something said and what it is. */
static void parse_line(parser *p, const char *s, const char *end) {
    s = skip(s);
    while (s < end) {
        if (*s == '<') {
            const char *close = memchr(s, '>', (size_t)(end - s));
            char *name = take_text(p->j, s + 1, (size_t)((close ? close : end) - s - 1));
            lower(name);
            heading(p, name);
            s = close ? skip(close + 1) : end;
            continue;
        }
        const char *eq = memchr(s, '=', (size_t)(end - s));
        if (!eq) return;
        const char *last = eq;
        while (last > s && blank(last[-1])) last--;
        const char *first = last;
        while (first > s && !blank(first[-1])) first--;
        char *name = take_text(p->j, first, (size_t)(last - first));
        lower(name);
        /* It goes on till the next thing that's said (a file's name can have spaces), or a heading. */
        const char *value = eq + 1, *stop = end;
        const char *next = memchr(value, '=', (size_t)(end - value));
        for (const char *c = next; c && c-- > value;)
            if (blank(*c)) {
                stop = c;
                break;
            }
        for (const char *c = value; c < stop; c++)
            if (*c == '<' && (c == value || blank(c[-1])) && memchr(c, '>', (size_t)(end - c))) stop = c;
        one(p, name, trimmed(p->j, value, stop));
        s = skip(stop);
    }
}

void sfz_text(job *j, sfz *s, const char *path) {
    reader r = {.j = j, .s = s};
    if (read_text(&r, path, 0)) give_up(j, "it isn't there, or can't be opened");
    parser p = {.j = j, .s = s, .at = -1};
    for (int i = 0; i < LEVELS; i++) p.levels[i] = take(j, sizeof(level));
    p.control = take(j, sizeof(level));
    for (const char *line = r.out.s; line && *line;) {
        char *end = strchr(line, '\n');
        *end = 0;
        parse_line(&p, line, end);
        line = end + 1;
    }
    finish(&p);
}

/* ---- a region's words ---- */

static int by_name(const void *a, const void *b) { return strcmp(((const said *)a)->name, ((const said *)b)->name); }

void words_of(job *j, words *w, const region *r) {
    int n = 0;
    for (int i = 0; i < LEVELS; i++) n += r->levels[i]->count;
    if (n > w->room) w->room = 2 * n, w->all = take(j, (size_t)w->room * sizeof *w->all);
    w->count = 0;
    for (int i = LEVELS - 1; i >= 0; i--) {
        /* Each level is put in order by itself, once for all its regions, and then in among the nearer ones'. */
        const level *l = r->levels[i];
        int sorted = 1;
        for (int k = 1; k < l->count && sorted; k++) sorted = strcmp(l->all[k - 1].name, l->all[k].name) < 0;
        if (!sorted) qsort(l->all, (size_t)l->count, sizeof *l->all, by_name);
        int a = w->count - 1, b = l->count - 1, both = 0;
        for (int x = 0, y = 0; x < w->count && y < l->count;) {
            const int c = strcmp(w->all[x].name, l->all[y].name);
            both += !c;
            x += c <= 0, y += c >= 0;
        }
        w->count += l->count - both;
        for (int to = w->count - 1; b >= 0; to--) {
            const int c = a < 0 ? -1 : strcmp(w->all[a].name, l->all[b].name);
            if (c >= 0) {
                w->all[to] = w->all[a--];
                b -= !c;
            } else
                w->all[to] = l->all[b--];
        }
    }
}

int words_from(const words *w, const char *start) {
    int lo = 0, hi = w->count;
    while (lo < hi) {
        const int mid = (lo + hi) / 2;
        if (strcmp(w->all[mid].name, start) < 0)
            lo = mid + 1;
        else
            hi = mid;
    }
    return lo < w->count && begins_with(w->all[lo].name, start) ? lo : -1;
}

const char *word(const words *w, const char *name) {
    const int i = words_from(w, name);
    return i >= 0 && !strcmp(w->all[i].name, name) ? w->all[i].value : NULL;
}

float word_number(const words *w, const char *name, float plain) {
    const char *s = word(w, name);
    float x;
    return s && number(s, &x) ? x : plain;
}
