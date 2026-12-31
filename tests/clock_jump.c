// LD_PRELOAD: at the N-th reading of CLOCK_BOOTTIME that clock jumps 10 s ahead, for good. N is the first word of the
// file $JUMP (0: never); the test writes it.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <time.h>

static _Atomic int64_t* left;
static _Atomic int64_t ahead;

__attribute__((constructor)) static void init(void) {
  int fd = open(getenv("JUMP"), O_RDWR);
  void* p = mmap(0, 8, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
  if (p == MAP_FAILED) abort();
  left = p;
}

int clock_gettime(clockid_t clock, struct timespec* t) {
  static int (*real)(clockid_t, struct timespec*);
  if (!real) real = dlsym(RTLD_NEXT, "clock_gettime");
  int r = real(clock, t);
  if (clock != CLOCK_BOOTTIME || !left) return r;
  if (*left > 0 && atomic_fetch_sub(left, 1) == 1) ahead += 10;
  t->tv_sec += ahead;
  return r;
}
