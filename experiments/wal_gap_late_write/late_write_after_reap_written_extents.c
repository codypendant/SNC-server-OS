#define _GNU_SOURCE
#include <liburing.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#define SZ (64u << 20)
static unsigned long long nz(const char* p) {
  int fd = open(p, O_RDONLY | O_DIRECT); static unsigned char b[1 << 20] __attribute__((aligned(4096))); unsigned long long n = 0; off_t o = 0; ssize_t r;
  while ((r = pread(fd, b, sizeof b, o)) > 0) { for (ssize_t i = 0; i < r; i += 4096) n += b[i] != 0; o += r; }
  close(fd); return n;
}
int main(int argc, char** argv) {
  int trials = argc > 1 ? atoi(argv[1]) : 50, hits = 0;
  const char* p = "/tmp/snc-late/f.bin";
  for (int t = 0; t < trials; ++t) {
    unlink(p);
    int f0 = open(p, O_RDWR | O_CREAT, 0644); close(f0); system("dd if=/dev/zero of=/tmp/snc-late/f.bin bs=1M count=64 oflag=direct conv=fsync status=none");
    pid_t pid = fork();
    if (pid == 0) {
      struct io_uring r; io_uring_queue_init(64, &r, 0);
      int fd = open(p, O_RDWR | O_DIRECT);
      char* buf = aligned_alloc(4096, 256 << 10); memset(buf, 0xab, 256 << 10);
      struct iovec iov = {buf, 256 << 10};
      for (off_t off = 0; off < SZ; off += 256 << 10) {
        struct io_uring_sqe* s = io_uring_get_sqe(&r);
        io_uring_prep_writev2(s, fd, &iov, 1, off, RWF_DSYNC);
        io_uring_submit(&r);
        struct io_uring_cqe* c; io_uring_wait_cqe(&r, &c); io_uring_cqe_seen(&r, c);
      }
      for (;;) pause();
    }
    struct timespec ts = {0, (2 + t % 30) * 1000000L}; nanosleep(&ts, 0);
    kill(pid, SIGKILL); int st; waitpid(pid, &st, 0);
    unsigned long long a = nz(p);
    struct timespec w = {0, 300000000L}; nanosleep(&w, 0);
    unsigned long long b = nz(p);
    if (a != b) { ++hits; printf("trial %d: %llu -> %llu written blocks after reap\n", t, a, b); }
  }
  printf("%d of %d trials changed after reap\n", hits, trials);
  unlink(p); return 0;
}
