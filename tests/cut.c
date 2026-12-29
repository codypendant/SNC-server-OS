// Preloaded into a server by test_missing_log.py. CUT=N ends the process, as a crash there would, right after its Nth
// call that changes a name in, or syncs, the data directory DATA; CUT_AT=TEXT counts only those whose path has TEXT.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <limits.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define REAL(name) ((typeof(&name))dlsym(RTLD_NEXT, #name))

static void did(const char* call, const char* path) {
  static atomic_int calls;
  const char *data = getenv("DATA"), *at = getenv("CUT_AT"), *cut = getenv("CUT");
  if (!data || !cut || strncmp(path, data, strlen(data)) || (at && !strstr(path, at))) return;
  if (++calls != atoi(cut)) return;
  dprintf(2, "cut after %s %s\n", call, path[strlen(data)] ? path + strlen(data) : "/");
  _exit(99);
}

static void did_fd(const char* call, int fd) {
  char link[32], path[PATH_MAX];
  snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
  const ssize_t n = readlink(link, path, sizeof path - 1);
  if (n < 0) return;
  path[n] = 0;
  did(call, path);
}

int unlink(const char* path) {
  const int r = REAL(unlink)(path);
  if (r == 0) did("unlink", path);
  return r;
}

int rmdir(const char* path) {
  const int r = REAL(rmdir)(path);
  if (r == 0) did("rmdir", path);
  return r;
}

int mkdir(const char* path, mode_t mode) {
  const int r = REAL(mkdir)(path, mode);
  if (r == 0) did("mkdir", path);
  return r;
}

int rename(const char* from, const char* to) {
  const int r = REAL(rename)(from, to);
  if (r == 0) did("rename", to);
  return r;
}

int fsync(int fd) {
  const int r = REAL(fsync)(fd);
  if (r == 0) did_fd("fsync", fd);
  return r;
}

int fdatasync(int fd) {
  const int r = REAL(fdatasync)(fd);
  if (r == 0) did_fd("fdatasync", fd);
  return r;
}

static int opened(const char* path, int flags, int fd) {
  if (fd >= 0 && (flags & O_CREAT)) did("open", path);
  return fd;
}

int open(const char* path, int flags, ...) {
  va_list a;
  va_start(a, flags);
  const int mode = flags & O_CREAT ? va_arg(a, int) : 0;
  va_end(a);
  return opened(path, flags, REAL(open)(path, flags, mode));
}

int open64(const char* path, int flags, ...) {
  va_list a;
  va_start(a, flags);
  const int mode = flags & O_CREAT ? va_arg(a, int) : 0;
  va_end(a);
  return opened(path, flags, REAL(open64)(path, flags, mode));
}
