// Ends the process at one system call, as a crash there would: CUT=unlink right after it has removed a WAL segment,
// CUT=part just before it creates its first checkpoint part.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int cut(const char *at) {
  const char *want = getenv("CUT");
  return want && strcmp(want, at) == 0;
}

int unlink(const char *path) {
  int (*real)(const char *) = dlsym(RTLD_NEXT, "unlink");
  int r = real(path);
  size_t n = strlen(path);
  if (r == 0 && cut("unlink") && n > 4 && strcmp(path + n - 4, ".wal") == 0) _exit(99);
  return r;
}

int open(const char *path, int flags, ...) {
  int (*real)(const char *, int, ...) = dlsym(RTLD_NEXT, "open");
  va_list a;
  va_start(a, flags);
  int mode = va_arg(a, int);
  va_end(a);
  if (cut("part") && (flags & O_CREAT) && strstr(path, "/part-")) _exit(99);
  return real(path, flags, mode);
}

int open64(const char *path, int flags, ...) __attribute__((alias("open")));
