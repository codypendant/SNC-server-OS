// Duet #799 probe: LD_PRELOAD shim. fsync/fdatasync on a file or directory whose path starts with $SLOW_DIR sleeps
// the number of ms written in the file $SLOW_FLAG (absent or empty: no delay), then does the real call.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
static long delay_for(int fd) {
  const char* dir = getenv("SLOW_DIR");
  const char* flag = getenv("SLOW_FLAG");
  if (!dir || !flag) return 0;
  char link[64], path[4096];
  snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
  ssize_t n = readlink(link, path, sizeof path - 1);
  if (n <= 0) return 0;
  path[n] = 0;
  if (strncmp(path, dir, strlen(dir)) != 0) return 0;
  FILE* f = fopen(flag, "r");
  if (!f) return 0;
  long ms = 0;
  if (fscanf(f, "%ld", &ms) != 1) ms = 0;
  fclose(f);
  return ms;
}
static void nap(long ms) {
  if (ms <= 0) return;
  struct timespec t = {ms / 1000, (ms % 1000) * 1000000L};
  while (nanosleep(&t, &t) != 0) {}
}
int fsync(int fd) {
  static int (*real)(int);
  if (!real) real = (int (*)(int))dlsym(RTLD_NEXT, "fsync");
  nap(delay_for(fd));
  return real(fd);
}
int fdatasync(int fd) {
  static int (*real)(int);
  if (!real) real = (int (*)(int))dlsym(RTLD_NEXT, "fdatasync");
  nap(delay_for(fd));
  return real(fd);
}
