// Preloaded into a server by differential.rs: the time of day is as many seconds ahead as the file STEP is long.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>

static time_t ahead(void) {
  struct stat s;
  return stat(getenv("STEP"), &s) ? 0 : s.st_size;
}

int clock_gettime(clockid_t clock, struct timespec* t) {
  const int r = ((int (*)(clockid_t, struct timespec*))dlsym(RTLD_NEXT, "clock_gettime"))(clock, t);
  if (clock == CLOCK_REALTIME) t->tv_sec += ahead();
  return r;
}

time_t time(time_t* out) {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  if (out) *out = t.tv_sec;
  return t.tv_sec;
}
