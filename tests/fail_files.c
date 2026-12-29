// Preloaded into a server by test_ckpt_errors.py. FAIL="CALL TEXT" fails, with EIO, each CALL (open for writing, write,
// sync, rename) in the data directory DATA whose path has TEXT, or ends with it if it is "TEXT$", once the file ARMED
// exists; "short" makes one write end half way. snc_server is told that there is no io_uring, whose calls cannot be met
// here, and makes the same ones itself.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/uio.h>
#include <unistd.h>

#define REAL(name) ((typeof(&name))dlsym(RTLD_NEXT, #name))

struct io_uring;
int io_uring_queue_init(unsigned entries, struct io_uring* ring, unsigned flags) {
  (void)entries, (void)ring, (void)flags;
  return -ENOSYS;
}

static int hit(const char* call, const char* path) {
  static atomic_flag said;
  const char *data = getenv("DATA"), *fail = getenv("FAIL");
  const size_t n = strlen(call);
  if (!data || !fail || strncmp(path, data, strlen(data)) || strncmp(fail, call, n) || fail[n] != ' ') return 0;
  const char *text = fail + n + 1, *end = strchr(text, '$'), *at = path + strlen(data);
  const size_t len = end ? (size_t)(end - text) : 0;
  if (end ? strlen(at) < len || strncmp(at + strlen(at) - len, text, len) : !strstr(at, text)) return 0;
  if (access(getenv("ARMED"), F_OK)) return 0;
  if (!atomic_flag_test_and_set(&said)) dprintf(2, "failed %s %s\n", call, path + strlen(data));
  else if (!strcmp(call, "short")) return 0;
  errno = EIO;
  return 1;
}

static int hit_fd(const char* call, int fd) {
  char link[32], path[PATH_MAX];
  snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
  const ssize_t n = readlink(link, path, sizeof path - 1);
  if (n < 0) return 0;
  path[n] = 0;
  return hit(call, path);
}

ssize_t write(int fd, const void* b, size_t n) {
  if (hit_fd("write", fd)) return -1;
  return REAL(write)(fd, b, hit_fd("short", fd) ? n / 2 : n);
}
ssize_t pwrite(int fd, const void* b, size_t n, off_t at) {
  return hit_fd("write", fd) ? -1 : REAL(pwrite)(fd, b, n, at);
}
ssize_t pwrite64(int fd, const void* b, size_t n, off64_t at) {
  return hit_fd("write", fd) ? -1 : REAL(pwrite64)(fd, b, n, at);
}
ssize_t pwritev2(int fd, const struct iovec* v, int n, off_t at, int flags) {
  if (hit_fd("write", fd)) return -1;
  struct iovec half = {v->iov_base, v->iov_len / 2};
  return REAL(pwritev2)(fd, hit_fd("short", fd) ? &half : v, n, at, flags);
}
ssize_t pwritev64v2(int fd, const struct iovec* v, int n, off64_t at, int flags) { return pwritev2(fd, v, n, at, flags); }
int fsync(int fd) { return hit_fd("sync", fd) ? -1 : REAL(fsync)(fd); }
int fdatasync(int fd) { return hit_fd("sync", fd) ? -1 : REAL(fdatasync)(fd); }
int rename(const char* from, const char* to) { return hit("rename", to) ? -1 : REAL(rename)(from, to); }
int renameat2(int a, const char* from, int b, const char* to, unsigned flags) {
  return hit("rename", to) ? -1 : REAL(renameat2)(a, from, b, to, flags);
}

#define OPEN(name)                                                                \
  int name(const char* path, int flags, ...) {                                    \
    va_list a;                                                                    \
    va_start(a, flags);                                                           \
    const int mode = flags & O_CREAT ? va_arg(a, int) : 0;                        \
    va_end(a);                                                                    \
    return (flags & O_ACCMODE) && hit("open", path) ? -1 : REAL(name)(path, flags, mode); \
  }
OPEN(open)
OPEN(open64)
