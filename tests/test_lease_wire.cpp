// Primary lease on the wire (docs/AFR_PRIMARY_LEASE_DESIGN.md 5.2, 5.6),
// one Sender and one Receiver driven directly with their own clocks:
//   1. A standby refuses an SNCREPL4 Hello; a primary refuses an SNCREPL4
//      HelloAck and holds no lease.
//   2. The first frame on a live link is a ping; the standby grants
//      kLeaseNs from processing it, even when its poll sampled the clock
//      before the ping arrived, and answers with its timestamp; the
//      primary's lease is that timestamp + 0.9 kLeaseNs.
//   3. An idle link with an unanswered ping times out; one whose pings are
//      answered slower than they are sent does not, unless a durable ack
//      is owed.
//   4. The read lease a sync primary holds for its standby runs from
//      processing the request, not from the poll's earlier clock sample.
//   5. Standby proof (docs/AFR_RESTART_YIELD_BUILD_PLAN.md S1): a standby
//      records a proof frame only at its own term and only up to its durable
//      LSN; a Sender sends one each time readiness starts to hold on a link.
#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cstring>
#include <string>
#include <vector>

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
  const int on = 1;  // as Sender's: a frame is not held back for the last one's ack
  ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &on, sizeof(on));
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
  NodeTerm term{1};
  u64 grant = 0, proven = 0;
  Receiver rx;
  Standby() : rx(cfg(authority, term, grant, proven), [](void*, const u8*) { return true; }, nullptr) {}
  static Receiver::Config cfg(NodeAuthority& a, NodeTerm& t, u64& grant, u64& proven) {
    a.id = kAuthority;
    a.establish = [] {};
    Receiver::Config c;
    c.port = g_port;
    c.uuid = kUuid;
    c.n_shards = 1;
    c.term = 1;
    c.node_term = &t;
    c.authority = &a;
    c.grant_until = &grant;
    c.proven = &proven;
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
  // The poll's clock sample predates the ping (a descheduled shard).
  const u64 polled = lease_now();
  ::usleep(250'000);
  const u64 sent = lease_now();
  RecordsHeader ping{0, kFramePing, sent, 0};
  send_all(p, &ping, sizeof(ping));
  ::usleep(10'000);
  s.poll(polled);
  Ack k{};
  CHECK_EQ(read_n(p, &k, sizeof(k)), sizeof(k));
  CHECK_EQ(k.ping_ts, sent);
  CHECK(s.grant >= sent + kLeaseNs);  // outlasts the primary's k.ping_ts + 0.9 kLeaseNs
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

// Pings every kLeaseNs / 4, each answered 300 ms later: one is always
// outstanding, yet the standby answers, so the link stays up. With a
// records frame sent and never acknowledged durable (frozen), answered
// pings do not hide it: the link times out.
void test_lagging(bool frozen) {
  Fake f;
  Sender::Config c = sender_cfg();
  c.ack_timeout_ns = 400'000'000;
  Sender s(c);
  u64 now = 1'000'000'000;
  drive(s, now, 5);
  f.greet(kMagic);
  drive(s, now, 5);
  CHECK(s.live());
  if (frozen) {
    std::vector<u8> rec(64, 0);
    s.on_flush(rec.data(), static_cast<u32>(rec.size()), 1, 1);
  }
  std::vector<u64> pings;
  std::vector<u8> in;
  u8 buf[4096];
  for (int i = 0; i < 2000 && s.live(); ++i) {
    drive(s, now, 1);
    ssize_t r;
    while ((r = ::recv(f.fd, buf, sizeof(buf), MSG_DONTWAIT)) > 0) in.insert(in.end(), buf, buf + r);
    RecordsHeader h;
    while (in.size() >= sizeof(h)) {
      std::memcpy(&h, in.data(), sizeof(h));
      if (in.size() < sizeof(h) + h.len) break;
      if (h.kind == kFramePing) pings.push_back(h.first_lsn);
      in.erase(in.begin(), in.begin() + static_cast<long>(sizeof(h) + h.len));
    }
    while (!pings.empty() && now >= pings.front() + 300'000'000) {
      Ack k{0, 0, 0, pings.front()};
      send_all(f.fd, &k, sizeof(k));
      pings.erase(pings.begin());
    }
  }
  CHECK_EQ(s.live(), !frozen);
}

void test_read_lease() {
  Fake f;
  Sender s(sender_cfg());
  u64 now = lease_now();
  drive(s, now, 5);
  f.greet(kMagic);
  drive(s, now, 5);
  CHECK(s.live());
  s.set_in_sync(true);
  const u64 polled = lease_now();
  ::usleep(250'000);
  const u64 sent = lease_now();
  Ack k{0, sent, kLeaseNs, 0};
  send_all(f.fd, &k, sizeof(k));
  ::usleep(10'000);
  s.poll(polled);
  CHECK(s.lease_until_ns() >= sent + kLeaseNs);
}

// 2^64 - 1 has no term after it: refused, not followed and not fenced.
void test_highest_term() {
  Standby s;
  for (const bool valid : {false, true}) {
    int p = dial();
    Hello h = hello(kMagic);
    h.term = valid ? kMaxTerm : kMaxTerm + 1;
    send_all(p, &h, sizeof(h));
    s.poll(1);
    CHECK_EQ(s.term.wanted.load(), valid ? kMaxTerm : 0u);
    if (valid) {
      s.rx.adopt(kMaxTerm);
      s.term.now = kMaxTerm;
    }
    s.poll(1);
    HelloAck a{};
    CHECK_EQ(read_n(p, &a, sizeof(a)), sizeof(a));
    CHECK_EQ(a.status, valid ? 0u : kRefusedSpace);
    CHECK_EQ(s.rx.connected(), valid);
    ::close(p);
  }
}

void test_proof_frames() {
  Standby s;
  HelloAck a{};
  auto prove = [&](int fd, u64 lsn, u64 term, u64 durable) {
    RecordsHeader f{0, kFrameProven, lsn, term};
    send_all(fd, &f, sizeof(f));
    ::usleep(10'000);
    for (int i = 0; i < 3; ++i) s.rx.poll(durable + 1, durable, 0, 1);
  };
  // A primary at a newer term is answered once that term is durable here,
  // and only then is its proof this standby's.
  int p = dial();
  Hello h = hello(kMagic);
  h.term = 2;
  send_all(p, &h, sizeof(h));
  s.poll(1);
  CHECK_EQ(s.term.wanted.load(), 2u);
  CHECK(!s.rx.connected());
  s.rx.adopt(2);
  s.poll(1);
  CHECK(!s.rx.connected());  // other shards may still serve the older primary
  s.term.now = 2;
  s.poll(1);
  CHECK_EQ(read_n(p, &a, sizeof(a)), sizeof(a));
  CHECK_EQ(a.status, 0u);
  prove(p, 0, 1, 0);  // the older term's
  CHECK_EQ(s.proven, 0u);
  prove(p, 0, 2, 0);
  CHECK_EQ(s.proven, 3u);  // term + 1
  ::close(p);
  s.proven = 0;
  p = dial();
  send_all(p, &h, sizeof(h));
  s.poll(1);
  CHECK_EQ(read_n(p, &a, sizeof(a)), sizeof(a));
  CHECK_EQ(a.status, 0u);
  prove(p, 5, 2, 4);  // ahead of what is durable here
  CHECK_EQ(s.proven, 0u);
  prove(p, 4, 2, 4);
  CHECK_EQ(s.proven, 3u);
  ::close(p);
  s.poll(1);
  CHECK_EQ(s.proven, 3u);  // kept across link loss
}

void test_proof_sender() {
  Fake f;
  Sender s(sender_cfg());
  u64 now = 1'000'000'000;
  drive(s, now, 5);
  f.greet(kMagic);
  drive(s, now, 5);
  CHECK(s.live());
  std::vector<RecordsHeader> proofs;
  std::string buf;  // headers may arrive split across reads
  auto collect = [&] {
    char tmp[4096];
    ssize_t n;
    while ((n = ::recv(f.fd, tmp, sizeof(tmp), MSG_DONTWAIT)) > 0) buf.append(tmp, static_cast<size_t>(n));
    RecordsHeader h;
    for (; buf.size() >= sizeof(h); buf.erase(0, sizeof(h))) {
      std::memcpy(&h, buf.data(), sizeof(h));
      if (h.kind == kFramePing) {
        Ack k{0, 0, 0, h.first_lsn};
        send_all(f.fd, &k, sizeof(k));
      }
      if (h.kind == kFrameProven) proofs.push_back(h);
    }
  };
  drive(s, now, 5);
  collect();
  CHECK(proofs.empty());
  s.set_proven(true, 0);  // an empty log is provable
  drive(s, now, 10);
  collect();
  CHECK_EQ(proofs.size(), 1u);
  CHECK_EQ(proofs[0].first_lsn, 0u);
  CHECK_EQ(proofs[0].last_lsn, 1u);  // the term
  s.set_proven(true, 0);
  drive(s, now, 10);
  collect();
  CHECK_EQ(proofs.size(), 1u);  // once while it holds
  s.set_proven(false, 0);
  drive(s, now, 2);
  s.set_proven(true, 7);
  drive(s, now, 10);
  collect();
  CHECK_EQ(proofs.size(), 2u);
  CHECK_EQ(proofs[1].first_lsn, 7u);
}

}  // namespace

// A changed shard count shows in the Hello's slot check, however often it
// changed; a map that never changed keeps the value older builds send.
void test_slot_check() {
  const SlotMap first = SlotMap::make_default(4, 1);
  CHECK_EQ(repl::slot_map_crc(first), crc32c(first.owner.data(), first.owner.size() * sizeof(first.owner[0]), 4));
  for (u32 epoch : {2u, 3u, 65537u, 1u << 31, UINT32_MAX}) {
    CHECK(repl::slot_map_crc(SlotMap::make_default(4, epoch)) != repl::slot_map_crc(first));
  }
}

int main() {
  g_port = snc::test::free_ports(20000, 32000, 1);
  test_slot_check();
  test_standby();
  test_sender();
  test_lagging(false);
  test_lagging(true);
  test_read_lease();
  test_highest_term();
  test_proof_frames();
  test_proof_sender();
  std::printf("test_lease_wire: ok\n");
  return 0;
}
