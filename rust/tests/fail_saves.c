// Preloaded into a witness by witness.rs. FAIL=fsync:N fails its Nth fsync, FAIL=close:N the Nth close of a
// file just synced, both with EIO; FAIL=link:E fails every link with errno E.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

static int number(const char* call) {
  const char* f = getenv("FAIL");
  const size_t n = strlen(call);
  return f && !strncmp(f, call, n) && f[n] == ':' ? atoi(f + n + 1) : 0;
}

static atomic_int fsyncs, closes, synced = -1;

int fsync(int fd) {
  if (++fsyncs == number("fsync")) return errno = EIO, -1;
  synced = fd;
  return ((int (*)(int))dlsym(RTLD_NEXT, "fsync"))(fd);
}

int close(int fd) {
  const int r = ((int (*)(int))dlsym(RTLD_NEXT, "close"))(fd);
  int was = fd;
  if (!atomic_compare_exchange_strong(&synced, &was, -1) || ++closes != number("close")) return r;
  return errno = EIO, -1;
}

int link(const char* from, const char* to) {
  if ((errno = number("link"))) return -1;
  return ((int (*)(const char*, const char*))dlsym(RTLD_NEXT, "link"))(from, to);
}

int linkat(int at, const char* from, int to_at, const char* to, int flags) {
  if ((errno = number("link"))) return -1;
  return ((int (*)(int, const char*, int, const char*, int))dlsym(RTLD_NEXT, "linkat"))(at, from, to_at, to, flags);
}
