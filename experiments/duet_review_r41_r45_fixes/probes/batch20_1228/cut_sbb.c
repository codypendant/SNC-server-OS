/* Duet probe: exit the process just before the N-th open of superblock.b for writing (CUT_SBB=N), as a crash there. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int seen;
int open(const char *path, int flags, ...) {
  int (*real)(const char *, int, ...) = dlsym(RTLD_NEXT, "open");
  va_list a; va_start(a, flags); int mode = va_arg(a, int); va_end(a);
  const char *n = getenv("CUT_SBB"); size_t L = strlen(path);
  if (n && (flags & (O_WRONLY | O_RDWR)) && L >= 12 && strcmp(path + L - 12, "superblock.b") == 0 && ++seen == atoi(n)) _exit(99);
  return real(path, flags, mode);
}
int open64(const char *path, int flags, ...) __attribute__((alias("open")));
