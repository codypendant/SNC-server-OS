// One caller of the project's own net::Client, a new 1 cent deposit every 200 ms whether or not the earlier ones are
// answered. A plain E_OVERLOADED is sent again as a
// new request, as docs/RETRIES.md says. Runs until stdin closes and the last deposit is answered.
#include <poll.h>
#include <unistd.h>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>
#include <utility>
#include <vector>
#include "snc/net.h"
#include "snc/tls.h"
#include "snc/wire.h"
using namespace snc;
struct St {
  u64 made = 0, open = 0, applied = 0, refused = 0, other = 0;
  std::vector<u64> again;
};
int main(int, char** a) {
  if (std::string(a[1]) == "--tls-dir") {  // tests/tls_suite.sh
    if (const std::string why = tls::init(a[2], a[4], tls::CLIENT); !why.empty()) return std::fprintf(stderr, "%s\n", why.c_str()), 1;
    a += 4;
  }
  net::Client c;
  c.enable_session(60000);
  c.add_endpoint("127.0.0.1", static_cast<u16>(std::atoi(a[1])));
  c.add_endpoint("127.0.0.1", static_cast<u16>(std::atoi(a[2])));
  if (!c.connect("127.0.0.1", static_cast<u16>(std::atoi(a[1])))) return std::fprintf(stderr, "%s\n", c.error().c_str()), 1;
  ObjectID ids[2]{};  // the accounts, used in turn
  for (int i = 0; i < 2; ++i) {
    ids[i].hi = std::strtoull(std::string(a[3 + i], 16).c_str(), nullptr, 16);
    ids[i].lo = std::strtoull(a[3 + i] + 16, nullptr, 16);
  }
  St s;
  u64 rid = 0;
  auto deposit = [&](u64 account) {
    struct { i64 cents; u64 memo; } arg{1, 0};
    wire::ReqHeader h{};
    h.kind = wire::Kind::EXEC;
    h.op = static_cast<u32>(std::atoi(a[5]));
    h.req_id = ++rid * 2 + account;
    h.target = ids[account];
    c.send(c.owner_of(h.target), h, ByteView(reinterpret_cast<const u8*>(&arg), sizeof(arg)));
  };
  auto on = [](void* x, const wire::RespHeader& r, ByteView) {
    St& t = *static_cast<St*>(x);
    if (r.status == static_cast<u16>(Status::E_OVERLOADED)) return ++t.refused, t.again.push_back(r.req_id % 2);
    --t.open;
    r.status == 0 || r.status == static_cast<u16>(Status::E_REPLAYED_OLD) ? ++t.applied : ++t.other;
  };
  auto next = std::chrono::steady_clock::now();
  for (bool stop = false; !stop || s.open;) {
    const auto now = std::chrono::steady_clock::now();
    if (!stop && now >= next) {
      deposit(s.made % 2);
      ++s.made, ++s.open;
      next = now + std::chrono::milliseconds(200);
    }
    if (c.poll(on, &s, 20) < 0) return std::printf("client gave up: %s\n", c.error().c_str()), 1;
    if (!s.again.empty()) std::this_thread::sleep_for(std::chrono::milliseconds(5));
    for (const u64 account : std::exchange(s.again, {})) deposit(account);
    pollfd p{0, POLLIN, 0};
    stop = stop || ::poll(&p, 1, 0) > 0;
  }
  std::printf("made=%llu applied=%llu refused=%llu other=%llu failovers=%llu timeouts=%llu resends=%llu\n",
              (unsigned long long)s.made, (unsigned long long)s.applied, (unsigned long long)s.refused, (unsigned long long)s.other,
              (unsigned long long)c.failovers(), (unsigned long long)c.timeouts(), (unsigned long long)c.resends());
}
