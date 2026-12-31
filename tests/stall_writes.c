// Preloaded into a server by test_standby_link.py and rust/tests/standby.rs: while the file STALL exists, the disk
// stands still. If it holds a word, that is so only for files with it in their path.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static int stalled(int file) {
  char word[64] = {0}, link[64], path[4096] = "/wal/";  // where C++ writes by a ring
  const int fd = open(getenv("STALL"), O_RDONLY | O_CLOEXEC);
  if (fd < 0) return 0;
  if (read(fd, word, sizeof(word) - 1) < 0) abort();
  close(fd);
  if (file >= 0) {
    snprintf(link, sizeof(link), "/proc/self/fd/%d", file);
    const ssize_t n = readlink(link, path, sizeof(path));
    if (n < 0 || n == sizeof(path)) {
      fprintf(stderr, "stall_writes: which file is %d? %zd: %m\n", file, n);
      abort();
    }
    path[n] = 0;
  }
  return strstr(path, word) != NULL;
}

ssize_t pwrite64(int fd, const void* p, size_t n, off64_t at) {  // Rust, and what C++ writes without a ring
  while (stalled(fd)) usleep(5000);
  return ((ssize_t (*)(int, const void*, size_t, off64_t))dlsym(RTLD_NEXT, "pwrite64"))(fd, p, n, at);
}

ssize_t pwrite(int fd, const void* p, size_t n, off_t at) { return pwrite64(fd, p, n, at); }

static __thread void* held;

int io_uring_submit(void* ring) {  // C++, whose shard goes on meanwhile
  held = stalled(-1) ? ring : NULL;
  return held ? 0 : ((int (*)(void*))dlsym(RTLD_NEXT, "io_uring_submit"))(ring);
}

int accept(int fd, struct sockaddr* from, socklen_t* len) {  // a standby's shard calls this in every turn
  if (held && !stalled(-1)) io_uring_submit(held);
  return ((int (*)(int, struct sockaddr*, socklen_t*))dlsym(RTLD_NEXT, "accept"))(fd, from, len);
}
