// After the reap, a new writer truncates the file and rewrites it (like a reused
// checkpoint part). Count 4 KiB blocks that later show the dead child's pattern.
// argv: trials, direct(0/1): the dead child's writes use O_DIRECT or buffered.
#define _GNU_SOURCE
#include <liburing.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#define SZ (64u << 20)
#define CH (256u << 10)
static unsigned long long dead_blocks(const char* p) {
  int fd = open(p, O_RDONLY); static unsigned char b[1 << 20]; unsigned long long n = 0; off_t o = 0; ssize_t r;
  while ((r = pread(fd, b, sizeof b, o)) > 0) { for (ssize_t i = 0; i < r; i += 4096) n += b[i] == 0xab; o += r; }
  close(fd); return n;
}
int main(int argc, char** argv) {
  int trials = atoi(argv[1]), direct = atoi(argv[2]), hits = 0;
  const char* p = "/tmp/snc-late/t.bin";
  static unsigned char nb[CH] __attribute__((aligned(4096)));
  memset(nb, 0xcd, CH);
  for (int t = 0; t < trials; ++t) {
    unlink(p);
    int f0 = open(p, O_RDWR | O_CREAT, 0644); close(f0);
    pid_t pid = fork();
    if (pid == 0) {
      struct io_uring r; io_uring_queue_init(64, &r, 0);
      int fd = open(p, O_RDWR | (direct ? O_DIRECT : 0));
      char* buf = aligned_alloc(4096, CH); memset(buf, 0xab, CH);
      struct iovec iov = {buf, CH};
      for (off_t off = 0; off < SZ; off += CH) {
        struct io_uring_sqe* s = io_uring_get_sqe(&r);
        io_uring_prep_writev2(s, fd, &iov, 1, off, RWF_DSYNC);
        io_uring_submit(&r);
        struct io_uring_cqe* c; io_uring_wait_cqe(&r, &c); io_uring_cqe_seen(&r, c);
      }
      for (;;) pause();
    }
    struct timespec ts = {0, (2 + t % 30) * 1000000L}; nanosleep(&ts, 0);
    kill(pid, SIGKILL); int st; waitpid(pid, &st, 0);
    int fd = open(p, O_WRONLY | O_TRUNC);  // same inode, as shard.cpp opens a reused part
    for (off_t off = 0; off < SZ; off += CH) pwrite(fd, nb, CH, off);
    fsync(fd); close(fd);
    struct timespec w = {0, 300000000L}; nanosleep(&w, 0);
    unsigned long long d = dead_blocks(p);
    if (d) { ++hits; printf("trial %d: %llu blocks of the dead writer over the new data\n", t, d); }
  }
  printf("%s: %d of %d trials\n", direct ? "dead writer O_DIRECT" : "dead writer buffered", hits, trials);
  unlink(p); return 0;
}
