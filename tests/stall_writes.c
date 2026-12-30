// Preloaded into a server by test_standby_link.py and rust/tests/standby.rs: while the file STALL exists, the disk
// stands still.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <unistd.h>

static void* next(const char* name) {
  while (access(getenv("STALL"), F_OK) == 0) usleep(5000);
  return dlsym(RTLD_NEXT, name);
}

ssize_t pwrite64(int fd, const void* p, size_t n, off64_t at) {  // Rust
  return ((ssize_t (*)(int, const void*, size_t, off64_t))next("pwrite64"))(fd, p, n, at);
}

int io_uring_submit(void* ring) {  // C++, whose shard then stands still too
  return ((int (*)(void*))next("io_uring_submit"))(ring);
}
