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
    int f0 = open(p, O_RDWR | O_CREAT, 0644); fallocate(f0, 0, 0, SZ); fsync(f0); close(f0);
    pid_t pid = fork();
    if (pid == 0) {
      
      int fd = open(p, O_RDWR | O_DIRECT | O_DSYNC);
      char* buf = aligned_alloc(4096, 256 << 10); memset(buf, 0xab, 256 << 10);
      
      for (off_t off = 0; off < SZ; off += 256 << 10) {
        if (pwrite(fd, buf, 256 << 10, off) < 0) _exit(3);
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

