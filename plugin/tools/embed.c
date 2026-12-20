/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* embed.c -- turn files into a C array the plugin carries inside it (factory tables, patches).
 *
 *     embed out.c name file...
 *
 * writes `const pu_blob name[]` and `const int name_count`, each blob named for its file without
 * the folder or the extension ("engine/presets/Glass pad.json" -> "Glass pad"), sorted by name. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int by_name(const void *a, const void *b) {
    const char *x = *(const char *const *)a, *y = *(const char *const *)b;
    const char *bx = strrchr(x, '/'), *by = strrchr(y, '/');
    return strcmp(bx ? bx + 1 : x, by ? by + 1 : y);
}

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: embed out.c name file...\n");
        return 2;
    }
    FILE *o = fopen(argv[1], "w");
    if (!o) return 1;
    qsort(argv + 3, (size_t)(argc - 3), sizeof *argv, by_name);
    fprintf(o, "/* made by tools/embed.c: do not edit */\n#include \"util/blob.h\"\n\n");
    for (int i = 3; i < argc; i++) {
        FILE *f = fopen(argv[i], "rb");
        if (!f) {
            fprintf(stderr, "embed: can't read %s\n", argv[i]);
            return 1;
        }
        fprintf(o, "static const unsigned char %s_%d[] = {", argv[2], i - 3);
        int c, n = 0;
        while ((c = fgetc(f)) != EOF) fprintf(o, "%s%d,", n++ % 24 ? "" : "\n", c);
        fprintf(o, "0};\n");
        fclose(f);
    }
    fprintf(o, "\nconst pu_blob %s[] = {\n", argv[2]);
    for (int i = 3; i < argc; i++) {
        const char *base = strrchr(argv[i], '/');
        base = base ? base + 1 : argv[i];
        const char *dot = strrchr(base, '.');
        int len = dot ? (int)(dot - base) : (int)strlen(base);
        fprintf(o, "    {\"");
        for (int k = 0; k < len; k++) fprintf(o, base[k] == '"' || base[k] == '\\' ? "\\%c" : "%c", base[k]);
        fprintf(o, "\", %s_%d, sizeof %s_%d - 1},\n", argv[2], i - 3, argv[2], i - 3);
    }
    fprintf(o, "    {0, 0, 0}};\nconst int %s_count = %d;\n", argv[2], argc - 3);
    return fclose(o) ? 1 : 0;
}
