// Preloaded into a server by test_server_cli.py: FAIL=CALL:N fails the Nth CALL with a fixed errno.
// socket counts IPv4 stream sockets, epoll_ctl counts ADD and MOD apart.
#include <dlfcn.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/vfs.h>
#include <unistd.h>

#include <atomic>
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>

namespace {
bool hit(const char* call, int err) {
  static std::atomic<int> seen{0};
  const char* f = std::getenv("FAIL");
  const std::size_t n = std::strlen(call);
  if (!f || std::strncmp(f, call, n) != 0 || f[n] != ':' || ++seen != std::atoi(f + n + 1)) return false;
  errno = err;
  return true;
}
template <class F>
F* next(F*, const char* name) {
  return reinterpret_cast<F*>(dlsym(RTLD_NEXT, name));
}
}  // namespace

extern "C" {
int socket(int domain, int type, int protocol) noexcept {
  if (domain == AF_INET && (type & 0xf) == SOCK_STREAM && hit("socket", EMFILE)) return -1;
  return next(&socket, "socket")(domain, type, protocol);
}
int listen(int fd, int backlog) noexcept {
  return hit("listen", EADDRINUSE) ? -1 : next(&listen, "listen")(fd, backlog);
}
int epoll_create1(int flags) noexcept {
  return hit("epoll_create1", EMFILE) ? -1 : next(&epoll_create1, "epoll_create1")(flags);
}
int epoll_ctl(int ep, int op, int fd, struct epoll_event* ev) noexcept {
  if ((op == EPOLL_CTL_ADD && hit("add", ENOSPC)) || (op == EPOLL_CTL_MOD && hit("mod", ENOMEM))) return -1;
  return next(&epoll_ctl, "epoll_ctl")(ep, op, fd, ev);
}
// "nodelay" fails nothing: it says on stderr when a socket is told to send small answers at once.
int setsockopt(int fd, int level, int name, const void* value, socklen_t size) noexcept {
  const char* f = std::getenv("FAIL");
  if (level == IPPROTO_TCP && name == TCP_NODELAY && f && !std::strcmp(f, "nodelay"))
    (void)!write(2, *static_cast<const int*>(value) ? "TCP_NODELAY 1\n" : "TCP_NODELAY 0\n", 14);
  return next(&setsockopt, "setsockopt")(fd, level, name, value, size);
}
// "slowwrite": a disk that takes 50 ms for each positioned write, as snc_rs_server writes its log.
ssize_t pwrite64(int fd, const void* data, size_t size, off64_t at) {
  const char* f = std::getenv("FAIL");
  if (f && !std::strcmp(f, "slowwrite")) usleep(50000);
  return next(&pwrite64, "pwrite64")(fd, data, size, at);
}
// "smallsend": a client's socket takes a few KiB of answers.
int accept4(int fd, struct sockaddr* addr, socklen_t* size, int flags) {
  const int r = next(&accept4, "accept4")(fd, addr, size, flags);
  const char* f = std::getenv("FAIL");
  const int least = 1;
  if (r >= 0 && f && !std::strcmp(f, "smallsend")) setsockopt(r, SOL_SOCKET, SO_SNDBUF, &least, sizeof(least));
  return r;
}
// "rename": AUDIT's own name for its file stays, the one asked for is refused.
int renameat(int from, const char* a, int to, const char* b) noexcept {
  if (std::strstr(a, ".audit-") && hit("rename", ENOSPC)) return -1;
  return next(&renameat, "renameat")(from, a, to, b);
}
int rename(const char* a, const char* b) noexcept {
  if (std::strstr(a, ".audit-") && hit("rename", ENOSPC)) return -1;
  return next(&rename, "rename")(a, b);
}
// LATER names a file: the wall clock and the clock since boot are ahead by its size in seconds.
static time_t ahead() {
  struct stat st;
  const char* f = std::getenv("LATER");
  return f && ::stat(f, &st) == 0 ? st.st_size : 0;
}
int clock_gettime(clockid_t clock, struct timespec* t) noexcept {
  const int r = next(&clock_gettime, "clock_gettime")(clock, t);
  if (r == 0 && (clock == CLOCK_REALTIME || clock == CLOCK_BOOTTIME)) t->tv_sec += ahead();
  return r;
}
time_t time(time_t* out) noexcept {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  if (out) *out = t.tv_sec;
  return t.tv_sec;
}
// "statfs:1" names a file system that is neither ext4 nor XFS, and does so for every call.
int statfs(const char* path, struct statfs* st) noexcept {
  const int r = next(&statfs, "statfs")(path, st);
  const char* f = std::getenv("FAIL");
  if (r == 0 && f && std::strcmp(f, "statfs:1") == 0) st->f_type = 0x9123683e;  // btrfs
  return r;
}
}
