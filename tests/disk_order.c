// Preloaded into a server by test_disk_order.py: one line in $ORDER for each change of a file's name and each sync,
// once it is done.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <limits.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define REAL(name) ((__typeof__(&name))dlsym(RTLD_NEXT, #name))

static int said(int r, const char* what, const char* path) {
  char line[PATH_MAX + 16];
  static int to = 0;
  if (r < 0) return r;
  if (to == 0) to = REAL(open)(getenv("ORDER"), O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
  int n = snprintf(line, sizeof line, "%s %s\n", what, path);
  if (write(to, line, n) != n) abort();
  return r;
}

static int synced(int r, int fd) {
  char link[32], path[PATH_MAX];
  snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
  ssize_t n = readlink(link, path, sizeof path - 1);
  path[n < 0 ? 0 : n] = 0;
  return said(r, "sync", path);
}

int mkdir(const char* p, mode_t m) { return said(REAL(mkdir)(p, m), "mkdir", p); }
int unlink(const char* p) { return said(REAL(unlink)(p), "unlink", p); }
int rename(const char* a, const char* b) { return said(REAL(rename)(a, b), "rename", b); }
int fsync(int fd) { return synced(REAL(fsync)(fd), fd); }
int fdatasync(int fd) { return synced(REAL(fdatasync)(fd), fd); }

#define OPEN(name)                                        \
  int name(const char* p, int flags, ...) {               \
    va_list a;                                            \
    va_start(a, flags);                                   \
    int mode = flags & O_CREAT ? va_arg(a, int) : 0;      \
    va_end(a);                                            \
    int fd = REAL(name)(p, flags, mode);                  \
    return flags & O_CREAT ? said(fd, "create", p) : fd;  \
  }
OPEN(open)
OPEN(open64)
