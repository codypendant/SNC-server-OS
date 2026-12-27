// One caller of net::Client that makes deposits one at a time. A plain E_OVERLOADED is sent again as a new request after
// BACKOFF ms, as docs/RETRIES.md said before AFR-R-62. Prints "answered" per deposit; stops at the end of stdin.
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <thread>
#include "snc/net.h"
#include "snc/tls.h"
#include "snc/wire.h"
using namespace snc;
int main(int, char** a) {
  if (std::string(a[1]) == "--tls-dir") {  // tests/tls_suite.sh
    if (const std::string why = tls::init(a[2], a[4], tls::CLIENT); !why.empty()) return std::fprintf(stderr, "%s\n", why.c_str()), 1;
    a += 4;
  }
  const u16 port = static_cast<u16>(std::atoi(a[1]));
  net::Client c;
  c.enable_session(60000);
  c.add_endpoint("127.0.0.1", port);
  c.add_endpoint("127.0.0.1", port);
  if (!c.connect("127.0.0.1", port)) return std::fprintf(stderr, "%s\n", c.error().c_str()), 1;
  const ObjectID id{std::strtoull(std::string(a[2], 16).c_str(), nullptr, 16), std::strtoull(a[2] + 16, nullptr, 16)};
  u64 rid = 0;
  for (int k; (k = std::getchar()) != EOF;) {
    if (k != 'd') continue;
    for (int status = 9, refused = 0; status == 9;) {
      struct { i64 cents; u64 memo; } arg{1, 0};
      wire::ReqHeader h{};
      h.kind = wire::Kind::EXEC;
      h.op = static_cast<u32>(std::atoi(a[3]));
      h.req_id = ++rid;
      h.target = id;
      c.send(c.owner_of(id), h, ByteView(reinterpret_cast<const u8*>(&arg), sizeof(arg)));
      status = -1;
      auto on = [](void* x, const wire::RespHeader& r, ByteView) { *static_cast<int*>(x) = r.status; };
      while (status < 0)
        if (c.poll(on, &status, 20) < 0) return std::printf("client gave up: %s\n", c.error().c_str()), 1;
      if (status == 9 && ++refused == 1) std::printf("refused after %llu resends\n", (unsigned long long)c.resends()), std::fflush(stdout);
      if (status == 9) std::this_thread::sleep_for(std::chrono::milliseconds(std::atoi(a[4])));
      else std::printf("answered %d, refused %d times\n", status, refused), std::fflush(stdout);
    }
  }
}
