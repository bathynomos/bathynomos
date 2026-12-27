/*
 * Tells on the standard error what the program that loads it makes durable, in
 * its order: `synced <file>` once a file or a directory is synced, and
 * `renamed <from> <to>` once a file takes a name.
 */

#define _GNU_SOURCE

#include <dlfcn.h>
#include <limits.h>
#include <stdio.h>
#include <unistd.h>

int fsync(int file)
{
    int (*next)(int) = (int (*)(int))dlsym(RTLD_NEXT, "fsync");
    int result = next(file);
    char entry[64], path[PATH_MAX];
    snprintf(entry, sizeof(entry), "/proc/self/fd/%d", file);
    ssize_t length = readlink(entry, path, sizeof(path));
    if (result == 0 && length > 0)
        dprintf(STDERR_FILENO, "synced %.*s\n", (int)length, path);
    return result;
}

int rename(const char *from, const char *to)
{
    int (*next)(const char *, const char *) =
        (int (*)(const char *, const char *))dlsym(RTLD_NEXT, "rename");
    int result = next(from, to);
    if (result == 0)
        dprintf(STDERR_FILENO, "renamed %s %s\n", from, to);
    return result;
}
