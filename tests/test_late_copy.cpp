// AFR-R-62 (docs/AFR_LATE_COPY.md): a client sends a request again on a new connection and is refused; its first copy, late on
// the old connection, must then not run. The node runs a session only from its newest connection, and net::Client sends
// nothing sequenced on a connection that has not answered as a primary's.
#include <arpa/inet.h>
#include <poll.h>
#include <stdlib.h>
#include <unistd.h>

#include <atomic>
#include <cstring>
#include <mutex>
#include <optional>
#include <string>
#include <thread>

#include "harness.h"
#include "snc/net.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;

namespace {

constexpr u16 kShards = 2;
constexpr i64 kStart = 1000;

int dial(u16 port) {
  const int fd = net::dial("127.0.0.1", port, 5000, nullptr);
  CHECK(fd >= 0);
  return fd;
}

bool get(int fd, void* p, std::size_t n) { return ::recv(fd, p, n, MSG_WAITALL) == static_cast<ssize_t>(n); }

struct Request {
  wire::Kind kind = wire::Kind::EXEC;
  u32 op = 0;
  ObjectID target{};
  std::string args;
  ObjectID session{};
  u64 seq = 0, expected = 0;
};

struct Conn {
  explicit Conn(u16 port) : fd(dial(port)) {}
  ~Conn() { ::close(fd); }
  // Nothing if the node closed the connection.
  std::optional<wire::RespHeader> ask(const Request& r) {
    std::string body = r.args;
    wire::ReqHeader h{};
    if (!r.session.is_null()) {
      const wire::SeqPrefix sp{r.session, r.seq};
      body.insert(0, reinterpret_cast<const char*>(&sp), sizeof(sp));
      h.flags = wire::kReqSequenced;
    }
    h.len = static_cast<u32>(sizeof(h) + body.size());
    h.kind = r.kind;
    h.op = r.op;
    h.target = r.target;
    h.expected_version = r.expected;
    body.insert(0, reinterpret_cast<const char*>(&h), sizeof(h));
    if (::send(fd, body.data(), body.size(), MSG_NOSIGNAL) != static_cast<ssize_t>(body.size())) return {};
    wire::RespHeader a;
    if (!get(fd, &a, sizeof(a))) return {};
    result.resize(a.len - sizeof(a));
    CHECK(result.empty() || get(fd, result.data(), result.size()));
    return a;
  }
  Status status(const Request& r) {
    const auto a = ask(r);
    CHECK(a.has_value());
    return static_cast<Status>(a->status);
  }
  int fd;
  std::string result;
};

std::string amount(i64 cents) {
  const AmountArgs a{cents, 1};
  return std::string(reinterpret_cast<const char*>(&a), sizeof(a));
}

std::string account_args() {
  CreateArgs a{};
  a.balance_cents = kStart;
  a.email_len = a.name_len = 1;
  a.email[0] = a.name[0] = 'x';
  return std::string(reinterpret_cast<const char*>(&a), sizeof(a));
}

struct Node {
  explicit Node(u16 group = 0, bool authority = true, bool standby = false)
      : ports(test::free_ports(20000, 26000, 40)), port(ports), server(front(ports), kShards) {
    char t[] = "/tmp/snc-late-XXXXXX";
    CHECK(mkdtemp(t) != nullptr);
    dir = t;
    Engine::Config c;
    c.runtime.n_shards = kShards;
    c.runtime.pin = false;
    c.expected_objects = 4096;
    c.mint_local = true;
    c.data_dir = dir;
    c.init = true;
    c.session_ttl_s = 1;
    c.lease_blocks = test::lease_blocks;
    c.lease_authority = test::kLeaseAuthority;
    for (u16 g = 0; g < 2; ++g) {
      ClusterGroup grp;
      grp.n_shards = kShards;
      const u16 at = static_cast<u16>(ports + 10 + g * 10);
      grp.members.push_back({"127.0.0.1", at, static_cast<u16>(at + 5)});
      c.cluster.push_back(grp);
    }
    c.group_id = group;
    c.replica_port = static_cast<u16>(ports + 32);
    if (!authority) {
      c.replica_host = "127.0.0.1";
      c.replica_sync = c.replica_degrade_gated = true;
    }
    if (standby) {
      c.standby = true;
      c.standby_read_lease_ms = 500;
    }
    c.app_poll = net::NetServer::poll_hook;
    c.app_user = &server;
    eng = std::make_unique<Engine>(c);
    eng->start();
  }
  ~Node() {
    eng->stop();
    CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  }
  static net::NetServer::Config front(u16 p) {
    net::NetServer::Config n;
    n.base_port = p;
    return n;
  }
  u16 ports, port;
  net::NetServer server;
  std::string dir;
  std::unique_ptr<Engine> eng;
};

ObjectID made(Conn& c) {
  const auto a = c.ask({.kind = wire::Kind::CREATE, .op = kTypeId, .args = account_args()});
  CHECK(a && a->status == 0);
  return a->id;
}

ObjectID opened(Conn& c) {
  const auto a = c.ask({.kind = wire::Kind::OPEN});
  CHECK(a && a->status == 0);
  return a->id;
}

i64 balance(Conn& c, const ObjectID& id) {
  CHECK(c.status({.op = kOpGetBalance, .target = id}) == Status::OK);
  BalanceResult b;
  std::memcpy(&b, c.result.data(), sizeof(b));
  return b.balance_cents;
}

void refusals(Node& n) {
  Conn other(n.port);
  const ObjectID id = made(other);
  const Request pay{.op = kOpDeposit, .target = id, .args = amount(10)};
  i64 want = kStart;
  auto late = [&](const char* what, Request r, Status refusal, auto&& then) {
    Conn first(n.port);
    balance(first, id);  // the node has taken it
    auto second = std::make_unique<Conn>(n.port);
    r.session = opened(*second);
    r.seq = 1;
    CHECK_EQ(second->status(r), refusal);
    second.reset();  // the mark stays
    then();
    CHECK(!first.ask(r));
    CHECK_EQ(balance(other, id), want);
    Conn third(n.port);
    Request next = pay;
    next.session = r.session;
    next.seq = 2;
    if (refusal != Status::E_MIGRATING) {
      CHECK_EQ(third.status(next), Status::OK);
      want += 10;
    }
    std::printf("%-18s refused, then its late first copy: not run, connection closed\n", what);
  };
  auto paid = [&] {
    CHECK_EQ(other.status(pay), Status::OK);
    want += 10;
  };
  late("E_APP", {.op = kOpWithdraw, .target = id, .args = amount(kStart + 5)}, Status::E_APP, paid);
  Request nobody = pay;
  do ++nobody.target.lo;
  while (slot_of(nobody.target) != slot_of(id));
  late("E_NOT_FOUND", nobody, Status::E_NOT_FOUND, [] {});
  const auto now = other.ask(pay);
  want += 10;
  Request versioned = pay;
  versioned.expected = now->version + 1;
  late("E_VERSION_CONFLICT", versioned, Status::E_VERSION_CONFLICT, paid);

  // The first copy arrives first: it runs once, and the resend is answered from the session.
  {
    Conn first(n.port), second(n.port);
    Request r = pay;
    r.session = opened(first);
    r.seq = 1;
    CHECK_EQ(first.status(r), Status::OK);
    const auto again = second.ask(r);
    CHECK(again && again->status == 0 && (again->flags & wire::kRespReplayed));
    CHECK_EQ(balance(other, id), want += 10);
    CHECK_EQ(first.status({.op = kOpGetBalance, .target = id}), Status::OK);  // unsequenced: no order to keep
  }

  SlotReport rep;
  CHECK_EQ(n.eng->seal_slot(slot_of(id), 1, 1, n.eng->cluster().epoch + 1, n.eng->lineage(), rep), Status::OK);
  Conn first(n.port);
  made(first);
  Conn second(n.port);
  Request r = pay;
  r.session = opened(second);
  r.seq = 1;
  CHECK_EQ(second.status(r), Status::E_MIGRATING);
  CHECK_EQ(n.eng->unseal_slot(slot_of(id), 1, rep), Status::OK);
  CHECK(!first.ask(r));
  CHECK_EQ(balance(other, id), want);
  std::printf("%-18s refused, then its late first copy: not run, connection closed\n", "E_MIGRATING");
}

void marks(Node& n) {
  Conn c(n.port);
  const ObjectID id = made(c);
  const u64 before = n.eng->stats(0).session_marks;
  Request r{.op = kOpDeposit, .target = id, .args = amount(1), .session = {7, 0}, .seq = 1};
  for (; r.session.lo < 1000; ++r.session.lo) CHECK_EQ(c.status(r), Status::E_SESSION_EXPIRED);
  CHECK_EQ(n.eng->stats(0).session_marks, before);
  r.session = opened(c);
  CHECK_EQ(c.status(r), Status::OK);
  CHECK_EQ(n.eng->stats(0).session_marks, before + 1);
  std::this_thread::sleep_for(std::chrono::milliseconds(2100));
  n.eng->checkpoint();
  CHECK_EQ(n.eng->stats(0).session_marks, 0u);
  std::printf("marks: none for 1,000 made-up sessions, one for a used one, none once the sessions expired\n");
}

Request probe() { return {.kind = wire::Kind::DELETE}; }

bool accepted(const Node& n) {
  net::Client c;
  c.enable_session(1000, 1000);
  return c.connect("127.0.0.1", n.port);
}

// The probe on each shard of a primary with and without the null target's slot, one without authority, and a standby.
void probes() {
  int moved = 0;
  for (const u16 group : {0, 1}) {
    Node n(group);
    CHECK(accepted(n));
    for (u16 s = 0; s < kShards; ++s) {
      const Status got = Conn(static_cast<u16>(n.port + s)).status(probe());
      CHECK(got == Status::E_NOT_FOUND || got == Status::E_MOVED);
      moved += got == Status::E_MOVED;
    }
  }
  CHECK_EQ(moved, int(kShards));  // one of the two groups
  for (const u16 group : {0, 1}) {
    Node cut(group, false), sb(group, true, true);
    CHECK(!accepted(sb));
    for (u16 s = 0; s < kShards; ++s) {
      Conn c(static_cast<u16>(cut.port + s));
      const Status got = c.status(probe());
      CHECK(got == Status::E_STALE || got == Status::E_MOVED);
      Request r{.op = kOpDeposit, .args = amount(1), .session = {7, 7}, .seq = 1};
      while (cut.eng->cluster().group_of[slot_of(r.target)] != group || SlotMap::make_default(kShards).owner_of(r.target) != s) ++r.target.lo;
      CHECK_EQ(c.status(r), Status::E_STALE);
      CHECK_EQ(Conn(static_cast<u16>(sb.port + s)).status(probe()), Status::E_STANDBY);
    }
  }
  std::printf("probe: primaries E_NOT_FOUND or E_MOVED, standby shards E_STANDBY, and net::Client takes only the primaries; without authority a deposit is E_STALE\n");
}

// Answers TOPOLOGY as a node of two shards, and the probe on shard 1 as told; counts what it is sent beyond these, and
// closes a connection that sends it.
struct Fake {
  explicit Fake(u16 at, std::optional<wire::RespHeader> answer) : port(at), say(answer) {
    for (u16 s = 0; s < kShards; ++s) {
      l[s] = ::socket(AF_INET, SOCK_STREAM, 0);
      int one = 1;
      ::setsockopt(l[s], SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
      sockaddr_in a{};
      a.sin_family = AF_INET;
      a.sin_port = htons(static_cast<u16>(port + s));
      a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
      CHECK(::bind(l[s], reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0 && ::listen(l[s], 8) == 0);
      t[s] = std::thread([this, s] { serve(s); });
    }
  }
  ~Fake() {
    stop = true;
    for (auto& x : t) x.join();
    for (int fd : l) ::close(fd);
  }
  void serve(u16 s) {
    while (!stop) {
      pollfd p{l[s], POLLIN, 0};
      if (::poll(&p, 1, 20) != 1) continue;
      const int c = ::accept(l[s], nullptr, nullptr);
      while (answer(s, c)) {}
      ::close(c);
    }
  }
  bool answer(u16 s, int c) {
    pollfd p{c, POLLIN, 0};
    while (::poll(&p, 1, 20) == 0)
      if (stop) return false;
    wire::ReqHeader q;
    if (!get(c, &q, sizeof(q))) return false;
    if (q.kind == wire::Kind::TOPOLOGY) {
      wire::TopologyBody b{};
      const SlotMap m = SlotMap::make_default(kShards);
      b.n_shards = kShards;
      std::memcpy(b.owner, m.owner.data(), sizeof(b.owner));
      wire::RespHeader h{};
      h.len = sizeof(h) + sizeof(b);
      h.kind = wire::Kind::RESP;
      return ::send(c, &h, sizeof(h), MSG_NOSIGNAL | MSG_MORE) == sizeof(h) && ::send(c, &b, sizeof(b), MSG_NOSIGNAL) == sizeof(b);
    }
    if (q.kind != wire::Kind::DELETE || !q.target.is_null()) return ++more, false;
    ++probed[s];
    p.revents = 0;
    if (::poll(&p, 1, 50) != 0) ++more;  // nothing may follow the probe before its answer
    wire::RespHeader h{};
    h.len = sizeof(h);
    h.kind = wire::Kind::RESP;
    h.status = u16(Status::E_NOT_FOUND);
    if (s == 1) {
      if (!say) return false;
      h = *say;
    }
    if (h.len == 0) return true;  // silent
    std::string out(h.len < sizeof(h) ? sizeof(h) : std::min<u32>(h.len, 4096), 'x');
    std::memcpy(out.data(), &h, sizeof(h));
    return ::send(c, out.data(), out.size(), MSG_NOSIGNAL) == static_cast<ssize_t>(out.size());
  }
  u16 port;
  std::optional<wire::RespHeader> say;  // none: closes instead
  std::atomic<bool> stop{false};
  std::atomic<int> more{0}, probed[kShards]{};
  int l[kShards];
  std::thread t[kShards];
};

void wait_one(net::Client& c, wire::RespHeader& got) {
  int n = 0;
  while (n == 0) {
    n = c.poll([](void* p, const wire::RespHeader& h, ByteView) { *static_cast<wire::RespHeader*>(p) = h; }, &got, 50);
    if (n < 0) std::printf("%s\n", c.error().c_str());
    CHECK(n >= 0);
  }
}

void send(net::Client& c, u16 shard, wire::Kind kind, u32 op, const ObjectID& target, const std::string& args) {
  wire::ReqHeader q{};
  q.kind = kind;
  q.op = op;
  q.target = target;
  c.send(shard, q, ByteView(args.data(), static_cast<u32>(args.size())));
}

// A client with one failed node goes on to one whose shard 1 answers the probe in some way, then to a real one.
void client_probe(Node& n) {
  auto reply = [](Status s, u32 body = 0) {
    wire::RespHeader h{};
    h.len = static_cast<u32>(sizeof(h)) + body;
    h.kind = wire::Kind::RESP;
    h.status = u16(s);
    return h;
  };
  auto wrong = [&](auto&& f) {
    wire::RespHeader h = reply(Status::E_NOT_FOUND);
    f(h);
    return h;
  };
  const struct {
    const char* name;
    std::optional<wire::RespHeader> say;
    bool used;
  } cases[] = {
      {"E_NOT_FOUND", reply(Status::E_NOT_FOUND), true},
      {"E_MOVED with a body", reply(Status::E_MOVED, 32), true},
      {"E_MIGRATING with a body", reply(Status::E_MIGRATING, 32), true},
      {"E_OVERLOADED", reply(Status::E_OVERLOADED), true},
      {"E_STANDBY", reply(Status::E_STANDBY), false},
      {"E_STALE", reply(Status::E_STALE), false},
      {"E_FENCED", reply(Status::E_FENCED), false},
      {"OK", reply(Status::OK), false},
      {"closed", {}, false},
      {"silent", wrong([](auto& h) { h.len = 0; }), false},
      {"another kind", wrong([](auto& h) { h.kind = wire::Kind::EXEC; }), false},
      {"another request", wrong([](auto& h) { h.req_id = 9; }), false},
      {"shorter than a header", wrong([](auto& h) { h.len = 8; }), false},
      {"longer than a frame", wrong([](auto& h) { h.len = 1u << 30; }), false},
      {"cut short", wrong([](auto& h) { h.len = 8192; }), false},
  };
  const u16 at = test::free_ports(26000, 32000, 4);
  for (const auto& k : cases) {
    Fake down(at, reply(Status::E_NOT_FOUND)), next(static_cast<u16>(at + 2), k.say);
    net::Client c;
    c.enable_session(20000, 300);
    c.add_endpoint("127.0.0.1", at);
    c.add_endpoint("127.0.0.1", next.port);
    c.add_endpoint("127.0.0.1", n.port);
    CHECK(c.connect("127.0.0.1", at));
    send(c, 1, wire::Kind::CREATE, kTypeId, {}, account_args());
    wire::RespHeader got{};
    wait_one(c, got);
    CHECK_EQ(got.status, 0);
    CHECK(next.probed[0] > 0 && next.probed[1] > 0);
    if ((next.more > 0) != k.used) std::printf("%s: %d requests\n", k.name, next.more.load());
    CHECK_EQ(next.more > 0, k.used);
  }
  std::printf("client: %zu answers to shard 1's probe; requests follow only E_NOT_FOUND, E_MOVED, E_MIGRATING, E_OVERLOADED\n", std::size(cases));
}

// Between client and node: hold() keeps back what clients send on the connections open then, deliver() lets it through.
struct Relay {
  Relay(u16 at, u16 to) : to(to) {
    l = ::socket(AF_INET, SOCK_STREAM, 0);
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(at);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(::bind(l, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0 && ::listen(l, 8) == 0);
    t = std::thread([this] { run(); });
  }
  ~Relay() {
    stop = true;
    t.join();
    ::close(l);
    for (const Path& p : paths) ::close(p.c), ::close(p.s);
  }
  struct Path {
    int c, s;
    bool held = false;
    std::string kept;
    bool c_open = true, s_open = true;
  };
  void run() {
    while (!stop) {
      std::lock_guard g(m);
      pollfd a{l, POLLIN, 0};
      if (::poll(&a, 1, 1) == 1) paths.push_back({::accept(l, nullptr, nullptr), dial(to)});
      char b[4096];
      for (Path& p : paths) {
        ssize_t k;
        if (p.c_open && (k = ::recv(p.c, b, sizeof(b), MSG_DONTWAIT)) >= 0) {
          if (k == 0) p.c_open = false;
          p.kept.append(b, static_cast<std::size_t>(k));
        }
        if (!p.held && !p.kept.empty()) {
          ::send(p.s, p.kept.data(), p.kept.size(), MSG_NOSIGNAL);
          p.kept.clear();
        }
        if (p.s_open && (k = ::recv(p.s, b, sizeof(b), MSG_DONTWAIT)) >= 0) {
          if (k == 0) p.s_open = false, ::shutdown(p.c, SHUT_WR);
          else ::send(p.c, b, static_cast<std::size_t>(k), MSG_NOSIGNAL);
        }
      }
    }
  }
  void hold(bool on) {
    std::lock_guard g(m);
    for (Path& p : paths) p.held = on;
  }
  std::size_t kept() {
    std::lock_guard g(m);
    std::size_t k = 0;
    for (const Path& p : paths) k += p.held ? p.kept.size() : 0;
    return k;
  }
  u16 to;
  int l;
  std::atomic<bool> stop{false};
  std::mutex m;
  std::vector<Path> paths;
  std::thread t;
};

// net::Client gives up a withdrawal after its timeout, sends it again and is refused; then a deposit makes it possible, and
// the first copy arrives.
void late_client(Node& n) {
  const u16 at = test::free_ports(26000, 32000, 2);
  Relay r0(at, n.port), r1(static_cast<u16>(at + 1), static_cast<u16>(n.port + 1));
  Conn other(n.port);
  const ObjectID id = made(other);
  net::Client c;
  c.enable_session(20000, 300);
  CHECK(c.connect("127.0.0.1", at));
  wire::RespHeader got{};
  send(c, 0, wire::Kind::EXEC, kOpDeposit, id, amount(10));
  wait_one(c, got);
  CHECK_EQ(got.status, u16(Status::OK));
  r0.hold(true);
  send(c, 0, wire::Kind::EXEC, kOpWithdraw, id, amount(kStart + 15));
  wait_one(c, got);
  CHECK_EQ(got.status, u16(Status::E_APP));
  CHECK(c.resends() > 0 && r0.kept() > 0);
  CHECK_EQ(other.status({.op = kOpDeposit, .target = id, .args = amount(10)}), Status::OK);
  r0.hold(false);
  std::this_thread::sleep_for(std::chrono::milliseconds(300));
  CHECK_EQ(balance(other, id), kStart + 20);
  send(c, 0, wire::Kind::EXEC, kOpDeposit, id, amount(10));
  wait_one(c, got);
  CHECK_EQ(got.status, u16(Status::OK));
  CHECK_EQ(balance(other, id), kStart + 30);
  std::printf("client: a withdrawal refused after a resend stays undone when its first copy arrives\n");
}

}  // namespace

int main() {
  register_type();
  {
    Node n;
    late_client(n);
    refusals(n);
    marks(n);
    client_probe(n);
  }
  probes();
  std::printf("test_late_copy: OK\n");
}
