// Primary lease on the wire (docs/AFR_PRIMARY_LEASE_DESIGN.md 5.2, 5.6),
// one Sender and one Receiver driven directly with their own clocks:
//   1. A standby refuses an SNCREPL4 Hello; a primary refuses an SNCREPL4
//      HelloAck and holds no lease.
//   2. The first frame on a live link is a ping; the standby grants
//      kLeaseNs from processing it and answers with its timestamp; the
//      primary's lease is that timestamp + 0.9 kLeaseNs.
//   3. An idle link with an unanswered ping times out.
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cstring>

#include "../src/core/replication.h"
#include "check.h"
#include "harness.h"

using namespace snc;
using namespace snc::repl;

namespace {

const Uuid kUuid = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
constexpr u64 kAuthority = 0xa1;
constexpr char kOld[8] = {'S', 'N', 'C', 'R', 'E', 'P', 'L', '4'};
u16 g_port = 0;

int dial() {
  int fd = ::socket(AF_INET, SOCK_STREAM, 0);
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(g_port);
  ::inet_pton(AF_INET, "127.0.0.1", &a.sin_addr);
  CHECK_EQ(::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)), 0);
  timeval tv{5, 0};
  ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
  return fd;
}

std::size_t read_n(int fd, void* p, std::size_t n) {
  std::size_t got = 0;
  while (got < n) {
    ssize_t r = ::recv(fd, static_cast<u8*>(p) + got, n - got, 0);
    if (r <= 0) break;
    got += static_cast<std::size_t>(r);
  }
  return got;
}

void send_all(int fd, const void* p, std::size_t n) {
  CHECK_EQ(::send(fd, p, n, MSG_NOSIGNAL), static_cast<ssize_t>(n));
}

struct Standby {
  NodeAuthority authority;
  u64 grant = 0;
  Receiver rx;
  Standby() : rx(cfg(authority, grant), [](void*, const u8*) { return true; }, nullptr) {}
  static Receiver::Config cfg(NodeAuthority& a, u64& grant) {
    a.id = kAuthority;
    a.establish = [] {};
    Receiver::Config c;
    c.port = g_port;
    c.uuid = kUuid;
    c.n_shards = 1;
    c.term = 1;
    c.authority = &a;
    c.grant_until = &grant;
    return c;
  }
  void poll(u64 now) {
    for (int i = 0; i < 3; ++i) rx.poll(1, 0, 0, now);
  }
};

Hello hello(const char* magic) {
  Hello h{};
  std::memcpy(h.magic, magic, 8);
  std::memcpy(h.space_uuid, kUuid.data(), 16);
  h.n_shards = 1;
  h.term = 1;
  h.lease_authority = kAuthority;
  return h;
}

void test_standby() {
  Standby s;
  int old = dial();
  Hello h = hello(kOld);
  send_all(old, &h, sizeof(h));
  s.poll(1);
  HelloAck a{};
  CHECK_EQ(read_n(old, &a, sizeof(a)), sizeof(a));
  CHECK(a.status != 0);
  CHECK(!s.rx.connected());
  ::close(old);

  int p = dial();
  h = hello(kMagic);
  send_all(p, &h, sizeof(h));
  s.poll(1);
  CHECK_EQ(read_n(p, &a, sizeof(a)), sizeof(a));
  CHECK_EQ(a.status, 0u);
  RecordsHeader ping{0, kFramePing, 777, 0};
  send_all(p, &ping, sizeof(ping));
  const u64 now = 5'000'000'000ull;
  s.poll(now);
  Ack k{};
  CHECK_EQ(read_n(p, &k, sizeof(k)), sizeof(k));
  CHECK_EQ(k.ping_ts, 777u);
  CHECK_EQ(s.grant, now + kLeaseNs);
  ::close(p);
}

// A standby by hand: accepts the Sender, reads its Hello, answers with `magic`.
struct Fake {
  int listen_fd, fd = -1;
  Fake() : listen_fd(listen_on("127.0.0.1", g_port)) { CHECK(listen_fd >= 0); }
  ~Fake() {
    if (fd >= 0) ::close(fd);
    ::close(listen_fd);
  }
  void greet(const char* magic) {
    fd = ::accept(listen_fd, nullptr, nullptr);
    CHECK(fd >= 0);
    timeval tv{5, 0};
    ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    Hello h;
    CHECK_EQ(read_n(fd, &h, sizeof(h)), sizeof(h));
    CHECK(std::memcmp(h.magic, kMagic, 8) == 0);
    HelloAck a{};
    std::memcpy(a.magic, magic, 8);
    a.next_lsn = 1;
    a.lease_authority = kAuthority;
    send_all(fd, &a, sizeof(a));
  }
};

Sender::Config sender_cfg() {
  Sender::Config c;
  c.host = "127.0.0.1";
  c.port = g_port;
  c.uuid = kUuid;
  c.n_shards = 1;
  c.term = 1;
  c.lease_authority = kAuthority;
  c.ack_timeout_ns = 100'000'000;
  return c;
}

void drive(Sender& s, u64& now, int n) {
  for (int i = 0; i < n; ++i) {
    s.poll(now);
    now += 1'000'000;
    ::usleep(1000);
  }
}

void test_sender() {
  {
    Fake f;
    Sender s(sender_cfg());
    u64 now = 1'000'000'000;
    drive(s, now, 5);
    f.greet(kOld);
    drive(s, now, 20);
    CHECK(!s.live());
    CHECK_EQ(s.auth_until_ns(), 0u);
  }
  Fake f;
  Sender s(sender_cfg());
  u64 now = 1'000'000'000;
  drive(s, now, 5);
  f.greet(kMagic);
  drive(s, now, 5);
  CHECK(s.live());
  RecordsHeader h;
  CHECK_EQ(read_n(f.fd, &h, sizeof(h)), sizeof(h));
  CHECK_EQ(h.kind, kFramePing);
  CHECK(h.first_lsn != 0 && h.first_lsn <= now);
  Ack k{0, 0, 0, h.first_lsn};
  send_all(f.fd, &k, sizeof(k));
  drive(s, now, 3);
  CHECK_EQ(s.auth_until_ns(), h.first_lsn + kLeaseNs / 10 * 9);
  // The next ping goes unanswered: an idle link times out.
  for (int i = 0; i < 400 && s.live(); ++i) drive(s, now, 1);
  CHECK(!s.live());
}

}  // namespace

int main() {
  g_port = snc::test::free_ports(20000, 32000, 1);
  test_standby();
  test_sender();
  std::printf("test_lease_wire: ok\n");
  return 0;
}
