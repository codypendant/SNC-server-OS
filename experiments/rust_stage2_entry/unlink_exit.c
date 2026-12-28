// Ends the process right after it has removed a WAL segment (UNLINK_EXIT set): a crash between two system calls.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int unlink(const char *path) {
  int (*real)(const char *) = dlsym(RTLD_NEXT, "unlink");
  int r = real(path);
  size_t n = strlen(path);
  if (r == 0 && getenv("UNLINK_EXIT") && n > 4 && strcmp(path + n - 4, ".wal") == 0) _exit(99);
  return r;
}
