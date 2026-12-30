// hs DIR CLUSTER N: N handshakes with both certificates over loopback; prints CPU per handshake (both ends).
#include "snc/tls.h"
#include <arpa/inet.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <unistd.h>
#include <cstdio>
#include <cstdlib>
#include <thread>
#include <array>
#include <vector>
using namespace snc;
int main(int, char** a) {
  std::string e = tls::init(a[1], a[2], 7);
  if (!e.empty()) { puts(e.c_str()); return 1; }
  std::vector<std::array<int, 2>> pairs(atoi(a[3]));
  for (auto& p : pairs) if (socketpair(AF_UNIX, SOCK_STREAM, 0, p.data())) { perror("socketpair"); return 1; }
  const int N = atoi(a[3]); int bad = 0;
  rusage u0, u1, t0, t1, ts{}; getrusage(RUSAGE_SELF, &u0);
  auto cpu = [](const rusage& r) { return (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1e6 + r.ru_utime.tv_usec + r.ru_stime.tv_usec; };
  double srv = 0;
  std::thread t([&] {
    rusage x, y; getrusage(RUSAGE_THREAD, &x);
    for (int i = 0; i < N; ++i) { int f = pairs[i][0]; std::string w; char c;
      if (!tls::handshake(f, true, tls::Chan::REPL, 7, "", 5000, nullptr, &w)) { if (!bad++) printf("server: %s\n", w.c_str()); close(f); continue; }
      if (tls::recv(f, &c, 1) != 1 && !bad++) puts("server: recv"); tls::send(f, &c, 1); tls::recv(f, &c, 1); tls::close(f); }
    getrusage(RUSAGE_THREAD, &y); srv = cpu(y) - cpu(x);
  });
  for (int i = 0; i < N; ++i) { int f = pairs[i][1]; std::string w; char c = 'x'; tls::Peer p;
    if (!tls::handshake(f, false, tls::Chan::REPL, 0, "", 5000, &p, &w)) { if (!bad++) printf("client: %s\n", w.c_str()); close(f); continue; }
    if (i == 0) printf("peer %u %s\n", p.role, p.name.c_str());
    if (tls::send(f, &c, 1) != 1) puts("send"); if (tls::recv(f, &c, 1) != 1 && !bad++) puts("client: recv"); tls::close(f); }
  t.join(); getrusage(RUSAGE_SELF, &u1);
  printf("%s: %d handshakes, %d bad, CPU %.0f us both, %.0f us server\n", tls::library().substr(0, 26).c_str(), N, bad, (cpu(u1) - cpu(u0)) / N, srv / N);
}
