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

// Holds shard 1 until released.
struct ShardHold {
  std::atomic<bool> in{false}, go{false};
  void take(Engine& eng) {
    eng.data_plane().submit(1, [this] {
      in = true;
      while (!go) std::this_thread::sleep_for(std::chrono::milliseconds(1));
      in = false;
    });
    CHECK(becomes([&] { return in.load(); }));
  }
  void release() {
    go = true;
    CHECK(becomes([&] { return !in.load(); }));
  }
};

bool held(int at) {
  return becomes([&] { return Engine::debug_adoption_held() == at; });
}

// The term is on disk before the answer, links of the older term end, and a
// proof counts only at the term STATUS reports with it.
void durable_before_answer() {
  Node n;
  Link old0(n, 0, 0), old1(n, 1, 0);
  CHECK_EQ(old0.status(), 0u);
  CHECK_EQ(old1.status(), 0u);
  old0.prove(0);
  old1.prove(0);
  CHECK(becomes([&] { return n.eng.replication_status().proven == 2; }));
  const u64 gen = disk(n.dir).generation;

  Engine::debug_hold_adoption(1);
  Link p(n, 0, 3);
  CHECK(held(1));
  CHECK_EQ(disk(n.dir).term, 0u);
  CHECK(p.silent());
  Engine::debug_hold_adoption(2);
  CHECK(held(2));
  CHECK_EQ(disk(n.dir).term, 3u);
  CHECK(old1.closed());  // shard 1 saw no newer Hello
  CHECK(p.silent());
  CHECK_EQ(n.eng.replication_status().term, 0u);
  // A crash here: the copy starts at the new term.
  Dir copy;
  std::filesystem::copy(n.dir, copy.path, std::filesystem::copy_options::recursive);

  // STATUS asked shard 0 before the change and shard 1 after it.
  ShardHold hold;
  hold.take(n.eng);
  Engine::ReplStatus st;
  std::thread asks([&] { st = n.eng.replication_status(); });
  std::this_thread::sleep_for(std::chrono::milliseconds(100));
  Engine::debug_hold_adoption(0);
  CHECK(becomes([&] { return n.eng.term() == 3; }));
  hold.release();
  asks.join();
  CHECK_EQ(st.proven, 0u);
  st = n.eng.replication_status();
  CHECK_EQ(st.term, 3u);
  CHECK_EQ(st.proven, 0u);

  CHECK_EQ(answer(n, 0, 3), 0u);
  CHECK_EQ(answer(n, 1, 0), kRefusedTerm);
  Link q0(n, 0, 3), q1(n, 1, 3);
  CHECK_EQ(q0.status(), 0u);
  CHECK_EQ(q1.status(), 0u);
  CHECK_EQ(disk(n.dir).generation, gen + 1);  // one write for both shards
  q0.prove(3);
  q1.prove(3);
  CHECK(becomes([&] { return n.eng.replication_status().proven == 2; }));
  n.eng.stop();

  Node again(copy.path);
  CHECK_EQ(again.eng.term(), 3u);
  CHECK_EQ(again.eng.replication_status().proven, 0u);
  CHECK_EQ(answer(again, 0, 0), kRefusedTerm);
  CHECK_EQ(answer(again, 0, 3), 0u);
  again.eng.stop();
  std::printf("the term is durable before the answer; older links end; no proof crosses it\n");
}

// No shard answers the new primary while another may still serve the old one.
void one_cutover() {
  Node n;
  Link old1(n, 1, 0);
  CHECK_EQ(old1.status(), 0u);
  old1.ping(1);
  CHECK_EQ(old1.acked_ping(), 1u);
  ShardHold hold;
  hold.take(n.eng);
  Link p(n, 0, 3);
  CHECK(becomes([&] { return disk(n.dir).term == 3; }));
  CHECK(!becomes([&] { return !p.silent(); }, 300));
  CHECK_EQ(n.eng.term(), 0u);
  hold.release();
  CHECK_EQ(answer(n, 0, 3), 0u);
  old1.ping(2);  // the link has ended: neither read nor acknowledged
  CHECK_EQ(old1.acked_ping(), 0u);
  n.eng.stop();
  std::printf("no shard answers the new primary before all have left the old one\n");
}

// A Hello refused for any reason changes nothing, whatever term it names.
void refused_changes_nothing() {
  Node n;
  CHECK_EQ(answer(n, 0, 0), 0u);  // its history and authority are known now
  const u64 gen = disk(n.dir).generation;
  auto refused = [&](u32 why, const std::function<void(Hello&)>& change) {
    Hello h = n.hello(0, 3);
    change(h);
    CHECK_EQ(Link(n, h).status(), why);
  };
  refused(kRefusedSpace, [](Hello& h) { h.space_uuid[0] ^= 1; });
  refused(kRefusedSpace, [](Hello& h) { h.slot_crc ^= 1; });
  refused(kRefusedHistory, [](Hello& h) { h.history[0] ^= 1; });
  refused(kRefusedAuthority, [](Hello& h) { h.lease_authority ^= 2; });
  refused(kRefusedSpace, [](Hello& h) { h.term = kMaxTerm + 1; });
  CHECK_EQ(answer(n, 0, 0), 0u);  // an adoption under way would refuse it
  n.eng.stop();
  CHECK_EQ(disk(n.dir).term, 0u);
  CHECK_EQ(disk(n.dir).generation, gen);
  std::printf("a refused Hello changes no term\n");
}

// Each side holds what the other needs in turn: neither waits for ever, and
// the superblock keeps both updates.
void against_checkpoint() {
  Node n;
  CHECK_EQ(answer(n, 0, 0), 0u);
  u64 before = disk(n.dir).active_ckpt;
  CheckpointReport rep;
  Engine::debug_ckpt_hold_commit(true);
  std::thread ck([&] { rep = n.eng.checkpoint(); });
  CHECK(becomes([] { return Engine::debug_ckpt_commit_reached(); }));
  {
    Link p(n, 0, 3);
    CHECK_EQ(p.status(), ~u32{0});  // not answered; it dials again
  }
  CHECK_EQ(n.eng.term(), 0u);
  Engine::debug_ckpt_hold_commit(false);
  ck.join();
  CHECK_EQ(answer(n, 0, 3), 0u);
  CHECK_EQ(disk(n.dir).term, 3u);
  CHECK_EQ(disk(n.dir).active_ckpt, before + 1);
  CHECK_EQ(rep.term, 0u);

  Engine::debug_hold_adoption(2);
  Link p(n, 0, 5);
  CHECK(held(2));
  std::atomic<bool> done{false};
  ck = std::thread([&] {
    rep = n.eng.checkpoint();
    done = true;
  });
  CHECK(!becomes([&] { return done.load(); }, 200));
  Engine::debug_hold_adoption(0);
  ck.join();
  CHECK_EQ(rep.term, 5u);
  CHECK_EQ(disk(n.dir).term, 5u);
  CHECK_EQ(disk(n.dir).active_ckpt, before + 2);
  n.eng.stop();
  std::printf("an adoption and a checkpoint take turns\n");
}

// A promotion decided for a term is run at that term or not at all.
void against_promotion() {
  {
    Node n;
    CHECK_EQ(answer(n, 0, 0), 0u);
    Engine::debug_hold_adoption(1);
    Link p(n, 0, 5);
    CHECK(held(1));
    (void)n.eng.promote(1);
    Engine::debug_hold_adoption(0);
    CHECK(p.closed());
    CHECK_EQ(n.eng.replication_status().role, 0u);
    n.eng.stop();  // waits for the adoption, which found a primary
    CHECK_EQ(disk(n.dir).term, 1u);
  }
  Node n;
  CHECK_EQ(answer(n, 0, 0), 0u);
  Engine::debug_hold_adoption(2);
  Link p(n, 0, 1);
  CHECK(held(2));
  std::atomic<bool> refused{false};
  std::thread pr([&] {
    try {
      (void)n.eng.promote(1);  // authorized while the node was at term 0
    } catch (const std::runtime_error&) {
      refused = true;
    }
  });
  CHECK(becomes([] { return Engine::debug_promote_at_control(); }));
  Engine::debug_hold_adoption(0);
  pr.join();
  CHECK(refused);
  CHECK_EQ(answer(n, 1, 1), 0u);  // still a standby, of the new primary
  (void)n.eng.promote(2);
  CHECK_EQ(n.eng.term(), 2u);
  n.eng.stop();
  std::printf("a promotion and an adoption: the first one wins, and no term has two primaries\n");
}

// stop() waits for an adoption, and an adoption for a checkpoint.
void against_stop() {
  for (const bool behind_checkpoint : {false, true}) {
    Node n;
    std::thread ck;
    if (behind_checkpoint) {
      Engine::debug_ckpt_hold_commit(true);
      ck = std::thread([&] { (void)n.eng.checkpoint(); });
      CHECK(becomes([] { return Engine::debug_ckpt_commit_reached(); }));
      Engine::debug_hold_adoption(1);
    } else {
      Engine::debug_hold_adoption(2);
    }
    Link p(n, 0, 3);
    CHECK(held(behind_checkpoint ? 1 : 2));
    if (behind_checkpoint) Engine::debug_hold_adoption(0);
    std::atomic<bool> stopped{false};
    std::thread s([&] {
      n.eng.stop();
      stopped = true;
    });
    CHECK(!becomes([&] { return stopped.load(); }, 200));
    Engine::debug_hold_adoption(0);
    Engine::debug_ckpt_hold_commit(false);
    s.join();
    if (ck.joinable()) ck.join();
    CHECK_EQ(disk(n.dir).term, 3u);
  }
  std::printf("stop() waits for an adoption under way\n");
}

}  // namespace

int main() {
  durable_before_answer();
  one_cutover();
  refused_changes_nothing();
  against_checkpoint();
  against_promotion();
  against_stop();
  std::printf("test_standby_term: ok\n");
  return 0;
}
