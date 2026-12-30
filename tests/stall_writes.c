// Preloaded into a server by test_standby_link.py and rust/tests/standby.rs: while the file STALL exists, the disk
// stands still.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>

static int stalled(void) { return access(getenv("STALL"), F_OK) == 0; }

ssize_t pwrite64(int fd, const void* p, size_t n, off64_t at) {  // Rust
  while (stalled()) usleep(5000);
  return ((ssize_t (*)(int, const void*, size_t, off64_t))dlsym(RTLD_NEXT, "pwrite64"))(fd, p, n, at);
}

static __thread void* held;

int io_uring_submit(void* ring) {  // C++, whose shard goes on meanwhile
  held = stalled() ? ring : NULL;
  return held ? 0 : ((int (*)(void*))dlsym(RTLD_NEXT, "io_uring_submit"))(ring);
}

int accept(int fd, struct sockaddr* from, socklen_t* len) {  // a standby's shard calls this in every turn
  if (held && !stalled()) io_uring_submit(held);
  return ((int (*)(int, struct sockaddr*, socklen_t*))dlsym(RTLD_NEXT, "accept"))(fd, from, len);
}
