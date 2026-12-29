// Duet probe for PR 843: SIGKILL the process at the K-th write or fsync of a file under a ".../ckpt/" path.
// DUET_SLOW_US=N sleeps before each such write. DUET_KILL_AT=K, DUET_KILL_WHEN=pre|post, DUET_KILL_KIND=write|sync|any. Build: cc -shared -fPIC -O2 -o killat.so killat.c -ldl
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <signal.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

#define MAXFD 65536
static _Atomic unsigned char ck[MAXFD];
static _Atomic long count;
static long kill_at = -1;
static int post, kind; // kind 0 any, 1 write, 2 sync
static long slow_us;

__attribute__((constructor)) static void init(void) {
    const char *k = getenv("DUET_KILL_AT");
    if (k) kill_at = atol(k);
    const char *w = getenv("DUET_KILL_WHEN");
    post = w && !strcmp(w, "post");
    const char *t = getenv("DUET_KILL_KIND");
    const char *sl = getenv("DUET_SLOW_US");
    if (sl) slow_us = atol(sl);
    kind = !t ? 0 : !strcmp(t, "write") ? 1 : !strcmp(t, "sync") ? 2 : 0;
}

static void mark(int fd, const char *path) {
    if (fd >= 0 && fd < MAXFD) ck[fd] = path && strstr(path, "/ckpt/") ? 1 : 0;
}

static void event(int fd, int k, int is_post) {
    if (slow_us && !is_post && k == 1 && fd >= 0 && fd < MAXFD && ck[fd]) usleep(slow_us);
    if (fd < 0 || fd >= MAXFD || !ck[fd] || kill_at < 0 || is_post != post) return;
    if (kind && kind != k) return;
    long n = atomic_fetch_add(&count, 1) + 1;
    if (n == kill_at) {
        char m[64];
        int l = snprintf(m, sizeof m, "DUETKILL %ld\n", n);
        ssize_t (*rw)(int, const void *, size_t) = dlsym(RTLD_NEXT, "write");
        rw(2, m, l);
        kill(getpid(), SIGKILL);
    }
}

#define OPENF(name)                                                     \
    int name(const char *p, int fl, ...) {                              \
        static int (*real)(const char *, int, ...);                     \
        if (!real) real = dlsym(RTLD_NEXT, #name);                      \
        va_list a; va_start(a, fl); int mode = va_arg(a, int); va_end(a); \
        int fd = real(p, fl, mode); mark(fd, p); return fd;             \
    }
OPENF(open)
OPENF(open64)
#define OPENATF(name)                                                   \
    int name(int d, const char *p, int fl, ...) {                       \
        static int (*real)(int, const char *, int, ...);                \
        if (!real) real = dlsym(RTLD_NEXT, #name);                      \
        va_list a; va_start(a, fl); int mode = va_arg(a, int); va_end(a); \
        int fd = real(d, p, fl, mode);                                  \
        if (fd >= 0 && fd < MAXFD) {                                    \
            char buf[4096]; char lp[64]; snprintf(lp, sizeof lp, "/proc/self/fd/%d", fd); \
            ssize_t n = readlink(lp, buf, sizeof buf - 1);              \
            if (n > 0) { buf[n] = 0; mark(fd, buf); } else mark(fd, p); \
        }                                                               \
        return fd;                                                      \
    }
OPENATF(openat)
OPENATF(openat64)

ssize_t write(int fd, const void *b, size_t n) {
    static ssize_t (*real)(int, const void *, size_t);
    if (!real) real = dlsym(RTLD_NEXT, "write");
    event(fd, 1, 0);
    ssize_t r = real(fd, b, n);
    event(fd, 1, 1);
    return r;
}
ssize_t pwrite64(int fd, const void *b, size_t n, off_t o) {
    static ssize_t (*real)(int, const void *, size_t, off_t);
    if (!real) real = dlsym(RTLD_NEXT, "pwrite64");
    event(fd, 1, 0);
    ssize_t r = real(fd, b, n, o);
    event(fd, 1, 1);
    return r;
}
int fsync(int fd) {
    static int (*real)(int);
    if (!real) real = dlsym(RTLD_NEXT, "fsync");
    event(fd, 2, 0);
    int r = real(fd);
    event(fd, 2, 1);
    return r;
}
int fdatasync(int fd) {
    static int (*real)(int);
    if (!real) real = dlsym(RTLD_NEXT, "fdatasync");
    event(fd, 2, 0);
    int r = real(fd);
    event(fd, 2, 1);
    return r;
}
int close(int fd) {
    static int (*real)(int);
    if (!real) real = dlsym(RTLD_NEXT, "close");
    if (fd >= 0 && fd < MAXFD) ck[fd] = 0;
    return real(fd);
}
