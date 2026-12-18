// usage: late_write_after_reap DIR MODE TRIALS
// MODE 0: target preallocated with fallocate (unwritten extents), as WAL segments are.
// MODE 1: target fully written with zeros first (written extents).
// MODE 2: as 0, plus the flock barrier: the child flocks its write fd LOCK_EX; after waitpid the parent
//   opens its own fd and blocks in flock(LOCK_EX) before the first read (the lock goes with the last
//   reference to the child's open file, which in-flight requests hold).
// MODE 3: as 0, plus a directory lock registered in the ring: the child flocks DIR LOCK_EX and registers
//   that fd as a fixed file of its ring, then closes it; the parent blocks in flock(DIR) after waitpid.
// A child overwrites the file in 256 KiB io_uring writev2 O_DIRECT+RWF_DSYNC writes and is
// SIGKILLed; after waitpid the file is read twice, 300 ms apart. A change = a write after reap.
#define _GNU_SOURCE
#include <liburing.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#define SZ (64u << 20)
#define CH (256u << 10)
#define DIE(m) do { perror(m); exit(2); } while (0)
static unsigned char b[1 << 20] __attribute__((aligned(4096)));
static unsigned long long written_blocks(const char* p) {
  int fd = open(p, O_RDONLY | O_DIRECT); if (fd < 0) DIE("open read");
  unsigned long long n = 0;
  for (off_t o = 0; o < SZ;) {
    ssize_t r = pread(fd, b, sizeof b, o); if (r <= 0) DIE("read");
    for (ssize_t i = 0; i < r; i += 4096) n += b[i] != 0;
    o += r;
  }
  close(fd); return n;
}
static void child(const char* p, int lock, const char* dir) {
  struct io_uring r; if (io_uring_queue_init(64, &r, 0)) _exit(3);
  if (lock == 3) {
    int dl = open(dir, O_RDONLY | O_DIRECTORY);
    if (dl < 0 || flock(dl, LOCK_EX) || io_uring_register_files(&r, &dl, 1)) _exit(9);
    close(dl);
  }
  int fd = open(p, O_RDWR | O_DIRECT); if (fd < 0) _exit(4);
  if (lock == 2 && flock(fd, LOCK_EX)) _exit(8);
  char* buf = aligned_alloc(4096, CH); memset(buf, 0xab, CH);
  struct iovec iov = {buf, CH};
  for (off_t off = 0; off < SZ; off += CH) {
    io_uring_prep_writev2(io_uring_get_sqe(&r), fd, &iov, 1, off, RWF_DSYNC);
    if (io_uring_submit(&r) != 1) _exit(5);
    struct io_uring_cqe* c; if (io_uring_wait_cqe(&r, &c) || c->res != (int)CH) _exit(6);
    io_uring_cqe_seen(&r, c);
  }
  for (;;) pause();
}
int main(int argc, char** argv) {
  if (argc != 4) { fprintf(stderr, "usage: late_write_after_reap DIR MODE TRIALS\n"); return 2; }
  const int mode = atoi(argv[2]), trials = atoi(argv[3]);
  char p[4096]; snprintf(p, sizeof p, "%s/f.bin", argv[1]);
  char* z = aligned_alloc(4096, CH); memset(z, 0, CH);
  int hits = 0, waited = 0;
  for (int t = 0; t < trials; ++t) {
    unlink(p);
    int f0 = open(p, O_RDWR | O_CREAT | O_EXCL | O_DIRECT, 0644); if (f0 < 0) DIE("create");
    if (mode != 1 && fallocate(f0, 0, 0, SZ)) DIE("fallocate");
    if (mode == 1) for (off_t o = 0; o < SZ; o += CH) if (pwrite(f0, z, CH, o) != (ssize_t)CH) DIE("prewrite");
    if (fsync(f0)) DIE("fsync");
    close(f0);
    pid_t pid = fork();
    if (pid < 0) DIE("fork");
    if (pid == 0) child(p, mode, argv[1]);
    struct timespec ts = {0, (2 + t % 30) * 1000000L}; nanosleep(&ts, 0);
    if (kill(pid, SIGKILL)) DIE("kill");
    int st; if (waitpid(pid, &st, 0) != pid) DIE("waitpid");
    if (!WIFSIGNALED(st) || WTERMSIG(st) != SIGKILL) { fprintf(stderr, "trial %d: child ended %#x before the kill\n", t, st); return 2; }
    if (mode >= 2) {
      struct timespec l0, l1; clock_gettime(CLOCK_MONOTONIC, &l0);
      int lf = mode == 2 ? open(p, O_RDONLY) : open(argv[1], O_RDONLY | O_DIRECTORY); if (lf < 0 || flock(lf, LOCK_EX)) DIE("barrier flock");
      clock_gettime(CLOCK_MONOTONIC, &l1); close(lf);
      long us = (l1.tv_sec - l0.tv_sec) * 1000000L + (l1.tv_nsec - l0.tv_nsec) / 1000;
      if (us > 1000) { ++waited; printf("trial %d: barrier waited %ld us\n", t, us); }
    }
    unsigned long long a = written_blocks(p);
    struct timespec w = {0, 300000000L}; nanosleep(&w, 0);
    unsigned long long c = written_blocks(p);
    if (a != c) { ++hits; printf("trial %d: %llu -> %llu written blocks after reap\n", t, a, c); }
  }
  static const char* names[] = {"fallocated", "written extents", "fallocated + flock barrier", "fallocated + dir lock registered in the ring"};
  printf("mode %d (%s): %d of %d trials changed after reap", mode, names[mode], hits, trials);
  if (mode >= 2) printf("; barrier waited > 1 ms in %d", waited);
  printf("\n");
  unlink(p); return 0;
}
