/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* disk.c -- files and folders. Paths are UTF-8, which Windows wants told. */
#define _FILE_OFFSET_BITS 64
#define _POSIX_C_SOURCE 200809L
#include "internal.h"

#include <sys/stat.h>
#include <sys/types.h>

#ifdef _WIN32
#include <windows.h>

#define LONGEST 4096
static int wide(const char *path, wchar_t *to) { return MultiByteToWideChar(CP_UTF8, 0, path, -1, to, LONGEST) > 0; }

FILE *disk_open(const char *path) {
    wchar_t w[LONGEST];
    return wide(path, w) ? _wfopen(w, L"rb") : NULL;
}
int disk_seek(FILE *f, long long at) { return _fseeki64(f, at, SEEK_SET); }
long long disk_size(FILE *f) { return _fseeki64(f, 0, SEEK_END) ? -1 : _ftelli64(f); }

int disk_is_file(const char *path) {
    wchar_t w[LONGEST];
    if (!wide(path, w)) return 0;
    const DWORD is = GetFileAttributesW(w);
    return is != INVALID_FILE_ATTRIBUTES && !(is & FILE_ATTRIBUTE_DIRECTORY);
}

void disk_list(const char *folder, void (*each)(void *with, const char *name), void *with) {
    wchar_t w[LONGEST];
    if (!wide(folder, w) || wcslen(w) + 3 > LONGEST) return;
    wcscat(w, L"\\*");
    WIN32_FIND_DATAW found;
    HANDLE h = FindFirstFileW(w, &found);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        char name[4 * MAX_PATH];
        if (WideCharToMultiByte(CP_UTF8, 0, found.cFileName, -1, name, sizeof name, NULL, NULL) > 0) each(with, name);
    } while (FindNextFileW(h, &found));
    FindClose(h);
}
#else
#include <dirent.h>

FILE *disk_open(const char *path) { return fopen(path, "rb"); }
int disk_seek(FILE *f, long long at) { return fseeko(f, (off_t)at, SEEK_SET); }
long long disk_size(FILE *f) { return fseeko(f, 0, SEEK_END) ? -1 : (long long)ftello(f); }

int disk_is_file(const char *path) {
    struct stat s;
    return !stat(path, &s) && S_ISREG(s.st_mode);
}

void disk_list(const char *folder, void (*each)(void *with, const char *name), void *with) {
    DIR *d = opendir(folder);
    if (!d) return;
    for (struct dirent *e; (e = readdir(d));) each(with, e->d_name);
    closedir(d);
}
#endif
