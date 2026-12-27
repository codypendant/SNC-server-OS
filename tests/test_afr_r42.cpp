// AFR-R-42 (docs/AFR_R41_R45_DUET_FINDINGS.md): a connection to a standby's
// replication port replaces the live link only once its Hello is admitted.
// Drives one Receiver directly with its own clock, so every case is exact.
//
//   1. A bare connect, a partial Hello, a refused Hello and another
//      protocol's magic leave the live link in place and acking.
//   2. Unfinished connections: at most kMaxPending, the oldest closed first;
//      when several addresses wait, the oldest of the address holding the
//      most, so a primary is not pushed out by strays from another host.
//   3. An unfinished connection is closed at kHelloNs, not before.
//   4. An admitted Hello still replaces the link (a primary reconnecting),
//      also behind a full set of stray connections.
//   5. A fenced receiver refuses an older term on a new connection.
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cstring>
#include <vector>

#include "../src/core/replication.h"
#include "check.h"
#include "harness.h"

using namespace snc;
using namespace snc::repl;

namespace {

const Uuid kUuid = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
constexpr u64 kAuthority = 0xa1;
u16 g_port = 0;

int dial(const char* from = nullptr) {
  int fd = ::socket(AF_INET, SOCK_STREAM, 0);
  if (from) {
    sockaddr_in b{};
    b.sin_family = AF_INET;
    ::inet_pton(AF_INET, from, &b.sin_addr);
    CHECK_EQ(::bind(fd, reinterpret_cast<sockaddr*>(&b), sizeof(b)), 0);
  }
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(g_port);
  ::inet_pton(AF_INET, "127.0.0.1", &a.sin_addr);
  CHECK_EQ(::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)), 0);
  timeval tv{5, 0};
  ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
  return fd;
}

Hello hello(u64 term = 1) {
  Hello h{};
  std::memcpy(h.magic, kMagic, 8);
  std::memcpy(h.space_uuid, kUuid.data(), 16);
  h.n_shards = 1;
  h.term = term;
  h.lease_authority = kAuthority;
  return h;
}

void send_all(int fd, const void* p, std::size_t n) {
  CHECK_EQ(::send(fd, p, n, MSG_NOSIGNAL), static_cast<ssize_t>(n));
}

// Blocks until `n` bytes or EOF; returns what arrived.
std::size_t read_n(int fd, void* p, std::size_t n) {
  std::size_t got = 0;
  while (got < n) {
    ssize_t r = ::recv(fd, static_cast<u8*>(p) + got, n - got, 0);
    if (r <= 0) break;
    got += static_cast<std::size_t>(r);
  }
  return got;
}

bool closed(int fd) {
  u8 b;
  return ::recv(fd, &b, 1, 0) == 0;
}

bool open_now(int fd) {
  u8 b;
  return ::recv(fd, &b, 1, MSG_DONTWAIT) < 0 && errno == EAGAIN;
}

struct Rig {
  NodeAuthority authority;
  NodeTerm term{1};
  Receiver rx;
  u64 now = 1'000'000;
  u64 durable = 0;
  Rig() : rx(cfg(authority, term), [](void*, const u8*) { return true; }, nullptr) {}
  static Receiver::Config cfg(NodeAuthority& a, NodeTerm& t) {
    a.id = kAuthority;
    a.establish = [] {};
    Receiver::Config c;
    c.port = g_port;
    c.uuid = kUuid;
    c.n_shards = 1;
    c.term = 1;
    c.node_term = &t;
    c.authority = &a;
    return c;
  }
  void poll(int times = 3) {
    for (int i = 0; i < times; ++i) {
      rx.poll(1, durable, 0, now);
      if (term.wanted.load() > term.now.load()) {  // the engine's part
        rx.adopt(term.wanted.load());
        term.now = term.wanted.load();
      }
    }
  }
  // A primary that connects and is answered.
  int primary(u64 term = 1) {
    int fd = dial();
    Hello h = hello(term);
    send_all(fd, &h, sizeof(h));
    poll();
    HelloAck a;
    CHECK_EQ(read_n(fd, &a, sizeof(a)), sizeof(a));
    CHECK_EQ(a.status, 0u);
    return fd;
  }
  // The link on `fd` is live: the next durable LSN reaches it as an Ack
  // (after any Ack a new link already owed).
  void acks(int fd) {
    ++durable;
    poll(1);
    Ack k{};
    for (int i = 0; i < 4 && k.durable_lsn != durable; ++i) CHECK_EQ(read_n(fd, &k, sizeof(k)), sizeof(k));
    CHECK_EQ(k.durable_lsn, durable);
    CHECK(rx.connected());
  }
};

void test_link_kept() {
  Rig r;
  int p = r.primary();
  const int link = r.rx.conn_fd();
  r.acks(p);

  int bare = dial();
  r.poll();
  CHECK_EQ(r.rx.conn_fd(), link);
  r.acks(p);

  int part = dial();
  Hello h = hello();
  send_all(part, &h, sizeof(h) / 2);
  r.poll();
  CHECK_EQ(r.rx.conn_fd(), link);
  r.acks(p);

  int wrong = dial();
  Hello w = hello();
  w.space_uuid[0] ^= 1;
  send_all(wrong, &w, sizeof(w));
  r.poll();
  HelloAck a;
  CHECK_EQ(read_n(wrong, &a, sizeof(a)), sizeof(a));
  CHECK_EQ(a.status, kRefusedSpace);
  CHECK(closed(wrong));
  CHECK_EQ(r.rx.conn_fd(), link);
  r.acks(p);

  int foreign = dial();
  send_all(foreign, "SNCREPL2", 8);
  r.poll();
  CHECK_EQ(read_n(foreign, &a, sizeof(a)), sizeof(a));
  CHECK_EQ(a.status, kRefusedSpace);
  CHECK(closed(foreign));
  CHECK_EQ(r.rx.conn_fd(), link);
  r.acks(p);
  CHECK_EQ(r.rx.stats().connects, 1u);
  for (int fd : {p, bare, part, wrong, foreign}) ::close(fd);
  std::printf("link kept: bare, partial, refused and foreign connects leave the link acking\n");
}

void test_count_bound() {
  Rig r;
  int p = r.primary();
  const std::size_t extra = 3;
  std::vector<int> strays;
  for (std::size_t i = 0; i < Receiver::kMaxPending + extra; ++i) {
    strays.push_back(dial());
    r.poll(1);
  }
  for (std::size_t i = 0; i < extra; ++i) CHECK(closed(strays[i]));
  for (std::size_t i = extra; i < strays.size(); ++i) CHECK(open_now(strays[i]));
  r.acks(p);
  for (int fd : strays) ::close(fd);
  ::close(p);
  std::printf("count bound: %zu unfinished connections kept, the %zu oldest closed\n", Receiver::kMaxPending,
              extra);
}

void test_per_source() {
  Rig r;
  int p = r.primary();
  int q = dial();
  r.poll(1);
  std::vector<int> strays;
  for (std::size_t i = 0; i < Receiver::kMaxPending + 2; ++i) {
    strays.push_back(dial("127.0.0.2"));
    r.poll(1);
  }
  Hello h = hello();
  send_all(q, &h, sizeof(h));
  r.poll();
  HelloAck a;
  CHECK_EQ(read_n(q, &a, sizeof(a)), sizeof(a));
  CHECK_EQ(a.status, 0u);
  CHECK(closed(p));
  r.acks(q);
  CHECK(closed(strays[0]));
  CHECK(open_now(strays.back()));
  for (int fd : strays) ::close(fd);
  ::close(p);
  ::close(q);
  std::printf("per source: a primary's pending connection outlasts %zu strays from another address\n",
              strays.size());
}

void test_deadline() {
  Rig r;
  int p = r.primary();
  const u64 t0 = r.now;
  int s = dial();
  r.poll(1);
  r.now = t0 + Receiver::kHelloNs - 1;
  r.poll();
  CHECK(open_now(s));
  r.now = t0 + Receiver::kHelloNs;
  r.poll(1);
  CHECK(closed(s));
  r.acks(p);
  ::close(s);
  ::close(p);
  std::printf("deadline: an unfinished connection is closed at %llu ms\n",
              (unsigned long long)(Receiver::kHelloNs / 1'000'000));
}

void test_reconnect() {
  Rig r;
  int old = r.primary();
  int p = r.primary();
  CHECK(closed(old));
  r.acks(p);

  std::vector<int> strays;
  for (std::size_t i = 0; i < Receiver::kMaxPending; ++i) {
    strays.push_back(dial());
    r.poll(1);
  }
  int q = r.primary(2);
  CHECK(closed(p));
  r.acks(q);
  CHECK_EQ(r.rx.stats().connects, 3u);
  for (int fd : strays) ::close(fd);
  for (int fd : {old, p, q}) ::close(fd);
  std::printf("reconnect: an admitted Hello replaces the link, also behind %zu strays\n", Receiver::kMaxPending);
}

void test_fenced() {
  Rig r;
  int p = r.primary();
  r.rx.fence(2);
  CHECK(closed(p));
  int q = dial();
  Hello h = hello(1);
  send_all(q, &h, sizeof(h));
  r.poll();
  HelloAck a;
  CHECK_EQ(read_n(q, &a, sizeof(a)), sizeof(a));
  CHECK_EQ(a.status, kRefusedTerm);
  CHECK(closed(q));
  CHECK(!r.rx.connected());
  ::close(p);
  ::close(q);
  std::printf("fenced: an older term is refused on a new connection\n");
}

}  // namespace

int main() {
  g_port = snc::test::free_ports(20000, 32000, 1);
  test_link_kept();
  test_count_bound();
  test_per_source();
  test_deadline();
  test_reconnect();
  test_fenced();
  std::printf("test_afr_r42: ok\n");
  return 0;
}
