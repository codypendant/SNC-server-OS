// A standby takes on the term of the primary it follows, durably, before it
// answers (AFR-R-60, docs/AFR_STANDBY_TERM.md). The primary is this test,
// speaking the wire. The process scenarios are in tests/test_standby_term.py.
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <functional>
#include <stdexcept>
#include <string>
#include <thread>

#include "check.h"
#include "../src/core/replication.h"
#include "harness.h"
#include "snc/slot_map.h"
#include "snc/snc.h"
#include "snc/storage.h"
#include "snc/wal_format.h"

using namespace snc;
using namespace snc::repl;
using namespace snc::test;

namespace {

constexpr u64 kAuthority = 1;
const Uuid kHistory = {9, 9, 9};

u16 standby_port() { return static_cast<u16>(20000 + (::getpid() % 500) * 8); }

bool becomes(const std::function<bool()>& p, int ms = 30000) {
  for (int i = 0; i < ms && !p(); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
  return p();
}

struct Dir {
  std::string path;
  Dir() {
    char tmpl[] = "/tmp/snc-sbterm-XXXXXX";
    CHECK(::mkdtemp(tmpl) != nullptr);
    path = tmpl;
  }
  ~Dir() { std::filesystem::remove_all(path); }
};

Superblock disk(const std::string& dir) {
  std::optional<Superblock> sb = read_superblock(dir);
  CHECK(sb.has_value());
  return *sb;
}

struct Node {
  Dir own;
  std::string dir;
  u16 port = standby_port();
  u32 slot_crc = 0;
  Engine eng;
  explicit Node(const std::string& at = "") : dir(at.empty() ? own.path : at), eng(config()) {
    eng.start();
    std::atomic<u32> crc{0};
    eng.data_plane().run_on_all([&](u16) { crc = slot_map_crc(slot_map()); });
    slot_crc = crc;
  }
  Engine::Config config() const {
    static u64 next_block = kFirstBlockLease;
    Engine::Config c;
    c.runtime.n_shards = 2;
    c.runtime.pin = false;
    c.expected_objects = 4096;
    c.data_dir = dir;
    c.init = !read_superblock(dir);
    c.standby = true;
    c.standby_host = "127.0.0.1";
    c.replica_port = port;
    c.lease_authority = kAuthority;
    c.lease_blocks = [](u64, u64& lo, u64& hi, u64& authority) {
      authority = kAuthority;
      lo = next_block;
      hi = next_block += 4000;
      return true;
    };
    return c;
  }
  Hello hello(u16 shard, u64 term) const {
    Hello h{};
    std::memcpy(h.magic, kMagic, 8);
    std::memcpy(h.space_uuid, eng.space_uuid().data(), 16);
    h.shard = shard;
    h.n_shards = 2;
    h.slot_crc = slot_crc;
    h.term = term;
    std::memcpy(h.history, kHistory.data(), 16);
    h.lease_authority = kAuthority;
    return h;
  }
};

// One shard's link from the primary.
struct Link {
  int fd;
  Link(const Node& n, const Hello& h) : fd(::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0)) {
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    a.sin_port = htons(static_cast<u16>(n.port + h.shard));
    CHECK(::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0);
    CHECK_EQ(::send(fd, &h, sizeof(h), MSG_NOSIGNAL), static_cast<ssize_t>(sizeof(h)));
  }
  Link(const Node& n, u16 shard, u64 term) : Link(n, n.hello(shard, term)) {}
  Link(const Link&) = delete;
  ~Link() { ::close(fd); }
  bool silent() const {  // open, and nothing was sent
    char b;
    return ::recv(fd, &b, 1, MSG_DONTWAIT | MSG_PEEK) < 0 && errno == EAGAIN;
  }
  // The standby's answer; ~0 if it closed the link without one.
  u32 status() const {
    timeval tv{30, 0};
    ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    HelloAck a{};
    const ssize_t r = ::recv(fd, &a, sizeof(a), MSG_WAITALL);
    CHECK(r == 0 || r == static_cast<ssize_t>(sizeof(a)));
    return r == 0 ? ~u32{0} : a.status;
  }
  bool closed() const {
    return becomes([&] {
      char b[256];
      const ssize_t r = ::recv(fd, b, sizeof(b), MSG_DONTWAIT);
      return r == 0 || (r < 0 && errno != EAGAIN);
    });
  }
  void ping(u64 ts) const {
    RecordsHeader h{0, kFramePing, ts, 0};
    (void)::send(fd, &h, sizeof(h), MSG_NOSIGNAL);
  }
  // The ping the standby's next Ack names; 0 once the link has ended.
  u64 acked_ping() const {
    Ack k{};
    return ::recv(fd, &k, sizeof(k), MSG_WAITALL) == static_cast<ssize_t>(sizeof(k)) ? k.ping_ts : 0;
  }
  void prove(u64 term) const {
    RecordsHeader h{0, kFrameProven, 0, term};
    CHECK_EQ(::send(fd, &h, sizeof(h), MSG_NOSIGNAL), static_cast<ssize_t>(sizeof(h)));
  }
};

// The primary dials again until it is answered (a wait past the Hello's
// deadline closes the link).
u32 answer(const Node& n, u16 shard, u64 term) {
  for (;;) {
    const u32 s = Link(n, shard, term).status();
    if (s != ~u32{0}) return s;
  }
}

}  // namespace

namespace snc::repl {
extern std::atomic<int> g_duet_hold_poll;
extern std::atomic<bool> g_duet_poll_held;
}

static double now_ms() {
  return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

int main() {
  Node n;
  Link old1(n, 1, 0);
  CHECK_EQ(old1.status(), 0u);
  std::this_thread::sleep_for(std::chrono::milliseconds(200));
  { char b[4096]; while (::recv(old1.fd, b, sizeof(b), MSG_DONTWAIT) > 0) {} }
  g_duet_hold_poll = 1;
  CHECK(becomes([] { return g_duet_poll_held.load(); }));
  Link p(n, 0, 3);
  std::this_thread::sleep_for(std::chrono::milliseconds(300));
  const bool silent = p.silent();
  RecordsHeader ping{0, kFramePing, 777, 0};
  ::send(old1.fd, &ping, sizeof(ping), MSG_NOSIGNAL);
  std::this_thread::sleep_for(std::chrono::milliseconds(50));
  double t_ack = -1, t_eof = -1, t_answer = -1;
  u32 st = 0;
  std::thread reader([&] {
    timeval tv{5, 0};
    ::setsockopt(old1.fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    for (;;) {
      Ack a{};
      const ssize_t r = ::recv(old1.fd, &a, sizeof(a), MSG_WAITALL);
      if (r == static_cast<ssize_t>(sizeof(a))) { if (a.ping_ts == 777) t_ack = now_ms(); continue; }
      t_eof = now_ms();
      return;
    }
  });
  const double t0 = now_ms();
  g_duet_hold_poll = -1;
  st = p.status();
  t_answer = now_ms();
  reader.join();
  std::printf("PROBE2 b99: new Hello silent while shard 1 held=%d; disk term %llu\n", silent ? 1 : 0,
              (unsigned long long)disk(n.dir).term);
  std::printf("PROBE2 b99: after release: old-link ack of ping 777 at %+.1f ms, old link EOF at %+.1f ms, new answer status=%u at %+.1f ms\n",
              t_ack < 0 ? -1.0 : t_ack - t0, t_eof - t0, st, t_answer - t0);
  std::printf("PROBE2 b99: %s\n", (t_ack < 0 || t_ack <= t_answer) && t_eof <= t_answer + 1
              ? "ordered: anything the old link got came before the new-term answer"
              : "NOT ordered: old link answered after the new-term answer");
  n.eng.stop();
  return 0;
}
