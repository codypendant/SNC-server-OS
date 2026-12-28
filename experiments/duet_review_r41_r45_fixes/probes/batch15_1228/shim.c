// Duet probe: LD_PRELOAD shim. FSYNC_FAIL=N fails the Nth and later fsync/fdatasync of kind FSYNC_KIND (file|dir)
// with EIO. CLOSE_FAIL=1 makes close() of a path ending ".tmp" return EIO (the fd is still closed).
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>
#include <stdatomic.h>
static atomic_int seen;
static int kind_ok(int fd) {
  const char* k = getenv("FSYNC_KIND");
  struct stat st;
  if (fstat(fd, &st) != 0) return 0;
  if (!k) return 1;
  if (!strcmp(k, "dir")) return S_ISDIR(st.st_mode);
  return S_ISREG(st.st_mode);
}
static int should(int fd) {
  const char* f = getenv("FSYNC_FAIL");
  if (!f || !kind_ok(fd)) return 0;
  return ++seen >= atoi(f);
}
int fsync(int fd) {
  static int (*real)(int);
  if (!real) real = dlsym(RTLD_NEXT, "fsync");
  if (should(fd)) { errno = EIO; return -1; }
  return real(fd);
}
int fdatasync(int fd) {
  static int (*real)(int);
  if (!real) real = dlsym(RTLD_NEXT, "fdatasync");
  if (should(fd)) { errno = EIO; return -1; }
  return real(fd);
}
int close(int fd) {
  static int (*real)(int);
  if (!real) real = dlsym(RTLD_NEXT, "close");
  int fail = 0;
  if (getenv("CLOSE_FAIL")) {
    char p[64], t[4096];
    snprintf(p, sizeof p, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(p, t, sizeof t - 1);
    if (n > 4) { t[n] = 0; fail = !strcmp(t + n - 4, ".tmp"); }
  }
  int r = real(fd);
  if (fail && r == 0) { errno = EIO; return -1; }
  return r;
}
// LINK_FAIL=E fails link/linkat with errno E (17 EEXIST: "appeared after"; 1 EPERM: "link to").
#include <fcntl.h>
static int link_fail(void) { const char* e = getenv("LINK_FAIL"); if (!e) return 0; errno = atoi(e); return 1; }
int link(const char* a, const char* b) {
  static int (*real)(const char*, const char*);
  if (!real) real = dlsym(RTLD_NEXT, "link");
  return link_fail() ? -1 : real(a, b);
}
int linkat(int fa, const char* a, int fb, const char* b, int fl) {
  static int (*real)(int, const char*, int, const char*, int);
  if (!real) real = dlsym(RTLD_NEXT, "linkat");
  return link_fail() ? -1 : real(fa, a, fb, b, fl);
}
