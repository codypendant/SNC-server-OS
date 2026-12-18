#define _GNU_SOURCE
#include <liburing.h>
#include <errno.h>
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
#define CH (256u << 10)
#define NEW (1u << 20)
#define DIE(m) do { perror(m); exit(2); } while (0)
static unsigned char rb[NEW] __attribute__((aligned(4096)));
static void must_read(const char* p) {
  int fd = open(p, O_RDONLY | O_DIRECT); if (fd < 0) DIE("open read");
  size_t got = 0; while (got < NEW) { ssize_t r = pread(fd, rb + got, NEW - got, got); if (r <= 0) DIE("read"); got += r; }
  close(fd);
}
static int bad(const char* p) {
  struct stat st; if (stat(p, &st)) DIE("stat");
  must_read(p);
  for (size_t i = 0; i < NEW; ++i) if (rb[i] != 0xcd) return 1;
  return 0;
}
static void child(const char* p, int direct) {
  struct io_uring r; if (io_uring_queue_init(256, &r, 0)) _exit(3);
  int fd = direct ? open(p, O_WRONLY | O_DIRECT) : open(p, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  if (fd < 0) _exit(4);
  char* buf = aligned_alloc(4096, CH); memset(buf, 0xab, CH);
  struct iovec iov = {buf, CH};
  for (;;) {
    struct io_uring_sqe* s = io_uring_get_sqe(&r);
    io_uring_prep_writev2(s, fd, &iov, 1, 0, RWF_DSYNC);
    if (io_uring_submit(&r) != 1) _exit(5);
    struct io_uring_cqe* c; if (io_uring_wait_cqe(&r, &c)) _exit(6);
    if (c->res != (int)CH) _exit(7);
    io_uring_cqe_seen(&r, c);
  }
}
int main(int argc, char** argv) {
  if (argc < 4) { fprintf(stderr, "usage: reuse_after_reap DIR MODE TRIALS\n"); return 2; }
  const int mode = atoi(argv[2]), trials = atoi(argv[3]);
  const int direct = (mode >= 1 && mode <= 4) || mode == 6;
  static const char* names[] = {"buffered child, parent O_TRUNC (checkpoint part)", "DIO child, parent O_TRUNC",
    "DIO child, parent overwrites (positive control)", "DIO child, ftruncate grow+shrink drain, overwrite",
    "DIO child, fallocate KEEP_SIZE drain, overwrite", "buffered child, parent overwrites", "DIO child, no rewrite: bytes change after reap (detector check)"};
  char p[4096]; snprintf(p, sizeof p, "%s/f", argv[1]);
  char* nb = aligned_alloc(4096, NEW); memset(nb, 0xcd, NEW);
  int hits = 0, early = 0;
  for (int t = 0; t < trials; ++t) {
    unlink(p);
    if (direct) { int f0 = open(p, O_RDWR | O_CREAT, 0644); if (f0 < 0 || fallocate(f0, 0, 0, SZ) || fsync(f0)) DIE("prealloc"); close(f0); }
    pid_t pid = fork();
    if (pid < 0) DIE("fork");
    if (pid == 0) child(p, direct);
    struct timespec ts = {0, (2 + t % 30) * 1000000L}; nanosleep(&ts, 0);
    if (kill(pid, SIGKILL)) DIE("kill");
    int st; if (waitpid(pid, &st, 0) != pid) DIE("waitpid");
    if (!WIFSIGNALED(st) || WTERMSIG(st) != SIGKILL) { fprintf(stderr, "child exited %d before kill\n", st); return 2; }
    if (mode == 6) {
      must_read(p); static unsigned char a[NEW]; memcpy(a, rb, NEW);
      struct timespec w = {0, 300000000L}; nanosleep(&w, 0); must_read(p);
      if (memcmp(a, rb, NEW)) { ++hits; printf("trial %d: bytes changed after reap\n", t); }
      continue;
    }
    int fd;
    if (mode == 0 || mode == 1) {
      fd = open(p, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
      if (fd < 0 || pwrite(fd, nb, NEW, 0) != NEW || fsync(fd)) DIE("rewrite trunc");
    } else {
      fd = open(p, O_WRONLY | O_DIRECT); if (fd < 0) DIE("open");
      struct stat s0; if (fstat(fd, &s0)) DIE("fstat");
      if (mode == 3 && (ftruncate(fd, s0.st_size + 4096) || ftruncate(fd, s0.st_size))) DIE("ftruncate");
      if (mode == 4 && fallocate(fd, FALLOC_FL_KEEP_SIZE, 0, 4096)) DIE("fallocate");
      if (pwrite(fd, nb, NEW, 0) != NEW || fdatasync(fd)) DIE("rewrite");
    }
    close(fd);
    early += bad(p);
    struct timespec w = {0, 300000000L}; nanosleep(&w, 0);
    if (bad(p)) { ++hits; printf("trial %d: rewritten bytes changed after reap\n", t); }
  }
  printf("mode %d (%s): %d of %d trials changed after rewrite (%d already bad right after)\n", mode, names[mode], hits, trials, early);
  unlink(p); return 0;
}
