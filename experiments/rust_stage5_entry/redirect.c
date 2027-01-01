// Connections to a port named in REDIRECT go to that port + 8 (missed_epoch.py's forwarders).
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dlfcn.h>
#include <netinet/in.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>

int connect(int fd, const struct sockaddr* a, socklen_t n) {
  int (*real)(int, const struct sockaddr*, socklen_t) = dlsym(RTLD_NEXT, "connect");
  struct sockaddr_in in;
  if (a->sa_family != AF_INET || n < sizeof(in)) return real(fd, a, n);
  memcpy(&in, a, sizeof(in));
  const char* p = getenv("REDIRECT");
  while (p && *p) {
    char* end;
    if (strtol(p, &end, 10) == ntohs(in.sin_port)) {
      in.sin_port = htons(ntohs(in.sin_port) + 8);
      break;
    }
    p = *end ? end + 1 : end;
  }
  return real(fd, (struct sockaddr*)&in, sizeof(in));
}
