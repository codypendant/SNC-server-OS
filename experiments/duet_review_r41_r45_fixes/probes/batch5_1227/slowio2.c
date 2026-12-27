// LD_PRELOAD shim (Duet, PR 749 recheck): slowio.c plus, for the C++ server,
// SNC_NO_URING=1 makes io_uring_queue_init fail (the C++ runtime then falls back to synchronous pwritev2), and
// SNC_SLOW_PWRITEV2_MS delays every pwritev2 of >= 4096 bytes. SNC_SLOW_SYNC_MS delays every fdatasync.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/uio.h>
static void nap(const char* var) {
  const char* v = getenv(var);
  if (!v) return;
  long ms = atol(v);
  struct timespec ts = {ms / 1000, (ms % 1000) * 1000000L};
  nanosleep(&ts, 0);
}
int fdatasync(int fd) {
  static int (*real)(int);
  if (!real) real = dlsym(RTLD_NEXT, "fdatasync");
  nap("SNC_SLOW_SYNC_MS");
  return real(fd);
}
ssize_t pwritev2(int fd, const struct iovec* iov, int cnt, off_t off, int flags) {
  static ssize_t (*real)(int, const struct iovec*, int, off_t, int);
  if (!real) real = dlsym(RTLD_NEXT, "pwritev2");
  size_t n = 0;
  for (int i = 0; i < cnt; i++) n += iov[i].iov_len;
  if (n >= 4096) nap("SNC_SLOW_PWRITEV2_MS");
  return real(fd, iov, cnt, off, flags);
}
struct io_uring;
int io_uring_queue_init(unsigned entries, struct io_uring* ring, unsigned flags) {
  static int (*real)(unsigned, struct io_uring*, unsigned);
  if (getenv("SNC_NO_URING")) return -ENOSYS;
  if (!real) real = dlsym(RTLD_NEXT, "io_uring_queue_init");
  return real(entries, ring, flags);
}
