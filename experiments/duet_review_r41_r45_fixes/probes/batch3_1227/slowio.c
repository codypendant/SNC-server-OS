// LD_PRELOAD shim: SNC_SLOW_PWRITE_MS delays every pwrite/pwrite64 of >= 4096 bytes (WAL flushes) before it runs;
// SNC_SLOW_SYNC_MS delays every fdatasync before it runs.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>
#include <sys/types.h>
static void nap(const char* var) {
  const char* v = getenv(var);
  if (!v) return;
  long ms = atol(v);
  struct timespec ts = {ms / 1000, (ms % 1000) * 1000000L};
  nanosleep(&ts, 0);
}
ssize_t pwrite64(int fd, const void* b, size_t n, off_t o) {
  static ssize_t (*real)(int, const void*, size_t, off_t);
  if (!real) real = dlsym(RTLD_NEXT, "pwrite64");
  if (n >= 4096) nap("SNC_SLOW_PWRITE_MS");
  return real(fd, b, n, o);
}
ssize_t pwrite(int fd, const void* b, size_t n, off_t o) { return pwrite64(fd, b, n, o); }
int fdatasync(int fd) {
  static int (*real)(int);
  if (!real) real = dlsym(RTLD_NEXT, "fdatasync");
  nap("SNC_SLOW_SYNC_MS");
  return real(fd);
}
