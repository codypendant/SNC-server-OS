// Socket front end and owner-aware client (docs/ROUTING.md): topology, creates
// that stay on their entry shard (mint_local), requests sent to the owner run
// there, requests sent elsewhere are forwarded and say so, durable responses,
// and a client that disconnects with requests in flight.
#include <stdlib.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <latch>
#include <cstring>
#include <map>
#include <string>
#include <thread>

#include "harness.h"
#include "snc/net.h"
#include "snc/snc.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;

namespace {

struct Got {
  wire::RespHeader h;
  std::vector<u8> body;
};

// Waits for `n` responses and returns them by req_id.
std::map<u64, Got> collect(net::Client& c, std::size_t n) {
  std::map<u64, Got> out;
  while (out.size() < n) {
    int r = c.poll(
        [](void* ctx, const wire::RespHeader& h, ByteView b) {
          auto& m = *static_cast<std::map<u64, Got>*>(ctx);
          m[h.req_id] = Got{h, std::vector<u8>(b.data, b.data + b.len)};
        },
        &out, 100);
    CHECK(r >= 0);
  }
  return out;
}

CreateArgs account_args(u64 i) {
  CreateArgs a{};
  a.balance_cents = 1000;
  a.created_ns = i;
  a.email_len = static_cast<u8>(std::snprintf(a.email, sizeof(a.email), "n%llu@x", (unsigned long long)i));
  a.name_len = 1;
  a.name[0] = 'x';
  return a;
}

void run(const std::string& data_dir, u16 port) {
  const u16 n = 3;
  Engine::Config cfg;
  cfg.lease_blocks = snc::test::lease_blocks;
  cfg.lease_authority = snc::test::kLeaseAuthority;
  cfg.runtime.n_shards = n;
  cfg.runtime.pin = false;
  cfg.expected_objects = 10000;
  cfg.mint_local = true;
  cfg.data_dir = data_dir;
  cfg.init = true;
  net::NetServer::Config ncfg;
  ncfg.base_port = port;
  net::NetServer server(ncfg, n);
  cfg.app_poll = net::NetServer::poll_hook;
  cfg.app_user = &server;
  Engine eng(cfg);
  eng.start();

  net::Client c;
  CHECK(c.connect("127.0.0.1", port));
  CHECK_EQ(c.shard_count(), n);
  CHECK_EQ(c.slot_map().owner[7], SlotMap::make_default(n).owner[7]);

  // Creates sent to every shard run on that shard and mint IDs it owns.
  const u64 kAccounts = 600;
  for (u64 i = 0; i < kAccounts; ++i) {
    CreateArgs a = account_args(i);
    wire::ReqHeader q{};
    q.kind = wire::Kind::CREATE;
    q.op = kTypeId;
    q.req_id = i;
    c.send(static_cast<u16>(i % n), q, ByteView(&a, sizeof(a)));
  }
  auto created = collect(c, kAccounts);
  std::vector<ObjectID> ids(kAccounts);
  for (auto& [i, g] : created) {
    CHECK_EQ(g.h.status, u16(Status::OK));
    CHECK_EQ(g.h.owner, i % n);
    CHECK_EQ(c.owner_of(g.h.id), i % n);
    CHECK(!(g.h.flags & wire::kRespForwarded));
    CHECK(g.h.flags & wire::kRespDurable);  // in memory every state reports durable
    ids[i] = g.h.id;
  }
  for (u16 s = 0; s < n; ++s) CHECK_EQ(eng.stats(s).ops_remote, 0u);

  // A CREATE naming a target places the new object in the target's slot
  // (create_near), wherever it is sent.
  u64 near_forwarded = 0;
  for (u64 i = 0; i < 8; ++i) {
    near_forwarded += static_cast<u16>((i + 1) % n) != c.owner_of(ids[i]);
    CreateArgs a = account_args(kAccounts + i);
    wire::ReqHeader q{};
    q.kind = wire::Kind::CREATE;
    q.op = kTypeId;
    q.req_id = i;
    q.target = ids[i];
    c.send(static_cast<u16>((i + 1) % n), q, ByteView(&a, sizeof(a)));
  }
  for (auto& [i, g] : collect(c, 8)) {
    CHECK_EQ(g.h.status, u16(Status::OK));
    CHECK_EQ(slot_of(g.h.id), slot_of(ids[i]));
    CHECK_EQ(g.h.owner, c.owner_of(ids[i]));
  }

  // Deposits: even i to the owner, odd i to the next shard (forwarded).
  for (u64 i = 0; i < kAccounts; ++i) {
    u16 owner = c.owner_of(ids[i]);
    wire::ReqHeader q{};
    q.kind = wire::Kind::EXEC;
    q.op = kOpDeposit;
    q.req_id = i;
    q.target = ids[i];
    AmountArgs d{static_cast<i64>(i + 1), 1};
    c.send(i % 2 ? static_cast<u16>((owner + 1) % n) : owner, q, ByteView(&d, sizeof(d)));
  }
  auto dep = collect(c, kAccounts);
  for (auto& [i, g] : dep) {
    CHECK_EQ(g.h.status, u16(Status::OK));
    CHECK_EQ(g.h.version, 2u);
    CHECK_EQ(bool(g.h.flags & wire::kRespForwarded), i % 2 == 1);
    CHECK_EQ(g.h.owner, c.owner_of(ids[i]));
  }
  CHECK_EQ(c.forwarded(), kAccounts / 2 + near_forwarded);

  // Reads return the balance through either path.
  for (u64 i = 0; i < kAccounts; ++i) {
    wire::ReqHeader q{};
    q.kind = wire::Kind::EXEC;
    q.op = kOpGetBalance;
    q.req_id = i;
    q.target = ids[i];
    c.send(static_cast<u16>(i % n), q, {});
  }
  auto bal = collect(c, kAccounts);
  for (auto& [i, g] : bal) {
    CHECK_EQ(g.h.status, u16(Status::OK));
    CHECK_EQ(g.body.size(), sizeof(BalanceResult));
    BalanceResult r;
    std::memcpy(&r, g.body.data(), sizeof(r));
    CHECK_EQ(r.balance_cents, static_cast<i64>(1001 + i));
    CHECK(g.h.flags & wire::kRespDurable);  // in memory every state reports durable
  }

  // Unknown target and unknown op.
  {
    wire::ReqHeader q{};
    q.kind = wire::Kind::EXEC;
    q.op = kOpGetBalance;
    q.req_id = 1;
    q.target = ObjectID::make(999999, 1);
    c.send(0, q, {});
    q.req_id = 2;
    q.target = ids[0];
    q.op = 4242;
    c.send(c.owner_of(ids[0]), q, {});
    auto e = collect(c, 2);
    CHECK_EQ(e[1].h.status, u16(Status::E_NOT_FOUND));
    CHECK_EQ(e[2].h.status, u16(Status::E_UNKNOWN_OP));
  }

  // INDEX (docs/EXPERIMENTAL_BASELINE.md X1): index_lookup on the wire. Ten
  // accounts share an email, spread over every shard; any shard answers
  // for the whole node, with the IDs the engine's own lookup returns.
  {
    std::vector<ObjectID> shared;
    for (u64 i = 0; i < 10; ++i) {
      CreateArgs a = account_args(5000 + i);
      a.email_len = static_cast<u8>(std::snprintf(a.email, sizeof(a.email), "shared@x"));
      wire::ReqHeader q{};
      q.kind = wire::Kind::CREATE;
      q.op = kTypeId;
      q.req_id = 100 + i;
      c.send(static_cast<u16>(i % n), q, ByteView(&a, sizeof(a)));
    }
    for (auto& [i, g] : collect(c, 10)) {
      CHECK_EQ(g.h.status, u16(Status::OK));
      shared.push_back(g.h.id);
    }
    auto query = [&](u64 req_id, u32 index_id, const std::string& key, u32 max, u8 flags = 0,
                     u32 body_len = ~0u, u32 reserved = 0) {
      std::vector<u8> body(sizeof(wire::IndexQueryBody) + key.size());
      wire::IndexQueryBody b{max, reserved};
      std::memcpy(body.data(), &b, sizeof(b));
      std::memcpy(body.data() + sizeof(b), key.data(), key.size());
      wire::ReqHeader q{};
      q.kind = wire::Kind::INDEX;
      q.op = index_id;
      q.flags = flags;
      q.req_id = req_id;
      c.send(static_cast<u16>(req_id % n), q,
             ByteView(body.data(), body_len == ~0u ? static_cast<u32>(body.size()) : body_len));
    };
    auto ids_of = [](const Got& g) {
      std::vector<ObjectID> v(g.body.size() / sizeof(ObjectID));
      std::memcpy(v.data(), g.body.data(), v.size() * sizeof(ObjectID));
      std::sort(v.begin(), v.end());
      return v;
    };
    std::sort(shared.begin(), shared.end());
    // The same answer from every shard; matches the in-process lookup.
    for (u64 r = 0; r < n; ++r) query(200 + r, kEmailIndex, "shared@x", 100);
    auto got = collect(c, n);
    for (u64 r = 0; r < n; ++r) {
      CHECK_EQ(got[200 + r].h.status, u16(Status::OK));
      CHECK_EQ(got[200 + r].body.size(), 10 * sizeof(ObjectID));
      CHECK(ids_of(got[200 + r]) == shared);
    }
    std::vector<ObjectID> local;
    {
      std::latch done(1);
      struct L {
        std::vector<ObjectID>* out;
        std::latch* done;
      } l{&local, &done};
      const Engine::DataPlane dp = eng.data_plane();
      CHECK(dp);
      dp.submit(0, [&] {
        index_lookup(kEmailIndex, ByteView("shared@x", 8), 100,
                     [](void* ctx, Status st, const ObjectID* v, u32 k) {
                       auto* x = static_cast<L*>(ctx);
                       CHECK_EQ(st, Status::OK);
                       x->out->assign(v, v + k);
                       x->done->count_down();
                     },
                     &l);
      });
      done.wait();
    }
    std::sort(local.begin(), local.end());
    CHECK(local == shared);
    // max_results caps the answer; a key nobody has answers OK and empty;
    // a single-owner email finds its account.
    query(210, kEmailIndex, "shared@x", 3);
    query(211, kEmailIndex, "nobody@x", 10);
    query(212, kEmailIndex, "n7@x", 10);
    got = collect(c, 3);
    CHECK_EQ(got[210].h.status, u16(Status::OK));
    CHECK_EQ(got[210].body.size(), 3 * sizeof(ObjectID));
    for (const ObjectID& id : ids_of(got[210])) CHECK(std::binary_search(shared.begin(), shared.end(), id));
    CHECK_EQ(got[211].h.status, u16(Status::OK));
    CHECK_EQ(got[211].body.size(), 0u);
    CHECK_EQ(got[212].h.status, u16(Status::OK));
    CHECK(ids_of(got[212]) == std::vector<ObjectID>{ids[7]});
    // A key longer than a message's inline bytes (kMsgInlineBytes) goes to
    // the other shards in an allocated buffer: six accounts with a 40-byte
    // email, found from every shard.
    {
      const std::string longkey = "a-forty-byte-email-address-0123@long.xyz";
      CHECK_EQ(longkey.size(), 40u);
      std::vector<ObjectID> lng;
      for (u64 i = 0; i < 6; ++i) {
        CreateArgs a = account_args(6000 + i);
        a.email_len = static_cast<u8>(longkey.size());
        std::memcpy(a.email, longkey.data(), longkey.size());
        wire::ReqHeader q{};
        q.kind = wire::Kind::CREATE;
        q.op = kTypeId;
        q.req_id = 300 + i;
        c.send(static_cast<u16>(i % n), q, ByteView(&a, sizeof(a)));
      }
      for (auto& [i, g] : collect(c, 6)) {
        CHECK_EQ(g.h.status, u16(Status::OK));
        lng.push_back(g.h.id);
      }
      std::sort(lng.begin(), lng.end());
      for (u64 r = 0; r < n; ++r) query(310 + r, kEmailIndex, longkey, 100);
      auto lg = collect(c, n);
      for (u64 r = 0; r < n; ++r) {
        CHECK_EQ(lg[310 + r].h.status, u16(Status::OK));
        CHECK(ids_of(lg[310 + r]) == lng);
      }
    }
    // Refused cleanly, the connection kept: an unknown index, a key longer
    // than kMaxIndexKey, max_results 0 or above kMaxIndexResults, a body
    // shorter than IndexQueryBody, the sequenced flag, a non-zero reserved.
    query(220, 999, "shared@x", 10);
    query(221, kEmailIndex, std::string(kMaxIndexKey + 1, 'k'), 10);
    query(222, kEmailIndex, "shared@x", 0);
    query(223, kEmailIndex, "shared@x", wire::kMaxIndexResults + 1);
    query(224, kEmailIndex, "shared@x", 10, 0, 4);
    query(225, kEmailIndex, "shared@x", 10, wire::kReqSequenced);
    query(226, kEmailIndex, "shared@x", 10, 0, ~0u, 1);
    got = collect(c, 7);
    for (u64 r = 220; r <= 226; ++r) {
      CHECK_EQ(got[r].h.status, u16(Status::E_BAD_ARGS));
      CHECK_EQ(got[r].body.size(), 0u);
    }
    // A kind this server does not know (as INDEX is to a server from before
    // it) is answered E_BAD_ARGS, and the connection stays usable: what an
    // older server does with INDEX.
    {
      wire::ReqHeader q{};
      q.kind = static_cast<wire::Kind>(8);
      q.req_id = 230;
      c.send(0, q, {});
      q.kind = wire::Kind::EXEC;
      q.op = kOpGetBalance;
      q.req_id = 231;
      q.target = ids[3];
      c.send(c.owner_of(ids[3]), q, {});
      got = collect(c, 2);
      CHECK_EQ(got[230].h.status, u16(Status::E_BAD_ARGS));
      CHECK_EQ(got[231].h.status, u16(Status::OK));
    }
    // AFR-R-44: the sequenced flag with a prefix shorter than SeqPrefix, or
    // with a null session, is refused rather than run unsequenced; a resend
    // of a valid sequenced deposit is replayed, not applied twice. AFR-R-06:
    // a session not held here, or seq 0, is refused and runs nothing.
    {
      const ObjectID a = ids[11];
      const u16 sh = c.owner_of(a);
      auto send = [&](u64 req_id, u16 op, const void* p, u32 len) {
        wire::ReqHeader q{};
        q.kind = wire::Kind::EXEC;
        q.op = op;
        q.req_id = req_id;
        q.target = a;
        q.flags = wire::kReqSequenced;
        c.send(sh, q, ByteView(static_cast<const u8*>(p), len));
      };
      auto balance = [&] {
        wire::ReqHeader q{};
        q.kind = wire::Kind::EXEC;
        q.op = kOpGetBalance;
        q.req_id = 249;
        q.target = a;
        c.send(sh, q, {});
        auto g = collect(c, 1);
        CHECK_EQ(g[249].h.status, u16(Status::OK));
        BalanceResult b{};
        std::memcpy(&b, g[249].body.data(), sizeof(b));
        return b.balance_cents;
      };
      const i64 before = balance();
      const u8 pad[sizeof(wire::SeqPrefix)] = {};
      send(240, kOpGetBalance, pad, 0);
      send(241, kOpGetBalance, pad, 8);
      send(242, kOpGetBalance, pad, sizeof(pad) - 1);
      struct {
        wire::SeqPrefix sp;
        AmountArgs d;
      } dep{{ObjectID{}, 1}, {100, 1}};
      send(243, kOpDeposit, &dep, sizeof(dep));
      send(244, kOpDeposit, &dep, sizeof(dep));
      got = collect(c, 5);
      for (u64 r = 240; r <= 244; ++r) CHECK_EQ(got[r].h.status, u16(Status::E_BAD_ARGS));
      CHECK_EQ(balance(), before);

      u64 objects = 0;
      for (u16 s = 0; s < n; ++s) objects += eng.stats(s).objects;
      wire::ReqHeader o{};
      o.kind = wire::Kind::OPEN;
      o.req_id = 251;
      o.flags = wire::kReqSequenced;
      c.send(sh, o, ByteView(&dep, sizeof(dep.sp)));
      o.req_id = 252;
      o.flags = 0;
      c.send(sh, o, ByteView(&dep, 1));
      o.req_id = 253;
      o.flags = wire::kReqApplied;
      c.send(sh, o, {});
      got = collect(c, 3);
      CHECK_EQ(got[253].h.status, u16(Status::E_BAD_ARGS));
      CHECK_EQ(got[251].h.status, u16(Status::E_BAD_ARGS));
      CHECK_EQ(got[252].h.status, u16(Status::E_BAD_ARGS));
      u64 after = 0;
      for (u16 s = 0; s < n; ++s) after += eng.stats(s).objects;
      CHECK_EQ(after, objects);
      o.req_id = 250;
      o.flags = 0;
      c.send(sh, o, {});
      got = collect(c, 1);
      CHECK_EQ(got[250].h.status, u16(Status::OK));
      const ObjectID session = got[250].h.id;
      CHECK(!session.is_null());
      after = 0;
      for (u16 s = 0; s < n; ++s) after += eng.stats(s).objects;
      CHECK_EQ(after, objects + 1);
      dep.sp.session = ObjectID{session.hi, session.lo + 1};
      send(247, kOpDeposit, &dep, sizeof(dep));
      dep.sp = {session, 0};
      send(248, kOpDeposit, &dep, sizeof(dep));
      got = collect(c, 2);
      CHECK_EQ(got[247].h.status, u16(Status::E_SESSION_EXPIRED));
      CHECK_EQ(got[248].h.status, u16(Status::E_BAD_ARGS));
      CHECK_EQ(balance(), before);

      dep.sp = {session, 1};
      send(245, kOpDeposit, &dep, sizeof(dep));
      CHECK_EQ(collect(c, 1)[245].h.status, u16(Status::OK));
      send(246, kOpDeposit, &dep, sizeof(dep));
      got = collect(c, 1);
      CHECK_EQ(got[246].h.status, u16(Status::OK));
      CHECK(got[246].h.flags & wire::kRespReplayed);
      CHECK_EQ(balance(), before + 100);
    }
  }

  // A client that disconnects with requests in flight, and one that sends a
  // malformed frame, must not disturb the server.
  {
    auto gone = std::make_unique<net::Client>();
    CHECK(gone->connect("127.0.0.1", port));
    for (u64 i = 0; i < 2000; ++i) {
      wire::ReqHeader q{};
      q.kind = wire::Kind::EXEC;
      q.op = kOpDeposit;
      q.req_id = i;
      q.target = ids[i % kAccounts];
      AmountArgs d{1, 1};
      gone->send(static_cast<u16>(i % n), q, ByteView(&d, sizeof(d)));
    }
    gone->poll([](void*, const wire::RespHeader&, ByteView) {}, nullptr, 0);
    gone.reset();

    // A frame shorter than a request header: the server drops the connection.
    int fd = ::socket(AF_INET, SOCK_STREAM, 0);
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(static_cast<u16>(port + 1));
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0);
    u32 junk[4] = {8, 0, 0, 0};
    CHECK(::send(fd, junk, sizeof(junk), 0) == sizeof(junk));
    char buf[64];
    CHECK(::recv(fd, buf, sizeof(buf), 0) == 0);  // closed by the server
    ::close(fd);
  }

  // A client that shuts its side right after its creates still gets every
  // answer, then the server closes (AFR-R-43).
  {
    const u64 k = 20;
    std::vector<u8> req;
    for (u64 i = 0; i < k; ++i) {
      CreateArgs a = account_args(10000 + i);
      wire::ReqHeader q{};
      q.len = static_cast<u32>(sizeof(q) + sizeof(a));
      q.kind = wire::Kind::CREATE;
      q.op = kTypeId;
      q.req_id = i;
      const auto* qp = reinterpret_cast<const u8*>(&q);
      const auto* ap = reinterpret_cast<const u8*>(&a);
      req.insert(req.end(), qp, qp + sizeof(q));
      req.insert(req.end(), ap, ap + sizeof(a));
    }
    int fd = ::socket(AF_INET, SOCK_STREAM, 0);
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0);
    CHECK(::send(fd, req.data(), req.size(), 0) == static_cast<ssize_t>(req.size()));
    CHECK(::shutdown(fd, SHUT_WR) == 0);
    std::vector<u8> got;
    u8 buf[4096];
    for (ssize_t r; (r = ::recv(fd, buf, sizeof(buf), 0)) > 0;) got.insert(got.end(), buf, buf + r);
    ::close(fd);
    u64 answered = 0;
    for (std::size_t p = 0; got.size() - p >= sizeof(wire::RespHeader);) {
      wire::RespHeader h;
      std::memcpy(&h, got.data() + p, sizeof(h));
      CHECK_EQ(h.status, u16(Status::OK));
      CHECK_EQ(h.req_id, answered);
      ++answered;
      p += h.len;
    }
    CHECK_EQ(answered, k);
  }

  // The original client still works.
  {
    wire::ReqHeader q{};
    q.kind = wire::Kind::EXEC;
    q.op = kOpGetBalance;
    q.req_id = 7;
    q.target = ids[7];
    c.send(c.owner_of(ids[7]), q, {});
    auto g = collect(c, 1);
    CHECK_EQ(g[7].h.status, u16(Status::OK));
  }

  eng.stop();
}

// AFR-R-06 through net::Client: requests in a session that expired are each
// answered E_SESSION_EXPIRED once (in doubt) and never resent; the next
// request opens a new session and runs once.
void run_session_expiry(const std::string& data_dir, u16 port) {
  Engine::Config cfg;
  cfg.lease_blocks = snc::test::lease_blocks;
  cfg.lease_authority = snc::test::kLeaseAuthority;
  cfg.runtime.n_shards = 1;
  cfg.runtime.pin = false;
  cfg.expected_objects = 1000;
  cfg.mint_local = true;
  cfg.data_dir = data_dir;
  cfg.init = true;
  cfg.session_ttl_s = 1;
  net::NetServer::Config ncfg;
  ncfg.base_port = port;
  net::NetServer server(ncfg, 1);
  cfg.app_poll = net::NetServer::poll_hook;
  cfg.app_user = &server;
  Engine eng(cfg);
  eng.start();
  {
    net::Client c;
    CHECK(c.connect("127.0.0.1", port));
    c.enable_session(30000, 0);
    CreateArgs a = account_args(1);
    wire::ReqHeader q{};
    q.kind = wire::Kind::CREATE;
    q.op = kTypeId;
    q.req_id = 1;
    c.send(0, q, ByteView(&a, sizeof(a)));
    auto g = collect(c, 1);
    CHECK_EQ(g[1].h.status, u16(Status::OK));
    const ObjectID acc = g[1].h.id;
    const ObjectID first = c.session(0);
    CHECK(!first.is_null());
    auto deposit = [&](u64 req_id) {
      wire::ReqHeader d{};
      d.kind = wire::Kind::EXEC;
      d.op = kOpDeposit;
      d.req_id = req_id;
      d.target = acc;
      AmountArgs x{100, 7};
      c.send(0, d, ByteView(&x, sizeof(x)));
    };
    deposit(2);
    CHECK_EQ(collect(c, 1)[2].h.status, u16(Status::OK));
    std::this_thread::sleep_for(std::chrono::milliseconds(2100));
    eng.checkpoint();
    CHECK_EQ(eng.stats(0).sessions_expired, 1u);
    for (u64 r = 10; r < 13; ++r) deposit(r);
    g = collect(c, 3);
    for (u64 r = 10; r < 13; ++r) {
      CHECK_EQ(g[r].h.status, u16(Status::E_SESSION_EXPIRED));
      CHECK(!(g[r].h.flags & wire::kRespReplayed));
    }
    CHECK(c.session(0).is_null());
    std::map<u64, Got> late;
    for (int i = 0; i < 10; ++i) {
      CHECK(c.poll([](void* p, const wire::RespHeader& h, ByteView) { (*static_cast<std::map<u64, Got>*>(p))[h.req_id] = Got{h, {}}; },
                   &late, 10) >= 0);
    }
    CHECK(late.empty());
    deposit(13);
    g = collect(c, 1);
    CHECK_EQ(g[13].h.status, u16(Status::OK));
    CHECK(!(g[13].h.flags & wire::kRespReplayed));
    CHECK(!c.session(0).is_null() && !(c.session(0) == first));
    wire::ReqHeader b{};
    b.kind = wire::Kind::EXEC;
    b.op = kOpGetBalance;
    b.req_id = 14;
    b.target = acc;
    c.send(0, b, {});
    g = collect(c, 1);
    BalanceResult bal{};
    std::memcpy(&bal, g[14].body.data(), sizeof(bal));
    CHECK_EQ(bal.balance_cents, 1000 + 200);
  }
  eng.stop();
}

}  // namespace

int main() {
  register_type();
  u16 port = test::free_ports(20000, 26000, 21);
  run("", port);
  char tmpl[] = "/tmp/snc-test-net-XXXXXX";
  CHECK(mkdtemp(tmpl) != nullptr);
  run(tmpl, static_cast<u16>(port + 10));
  std::string cmd = std::string("rm -rf ") + tmpl;
  CHECK(std::system(cmd.c_str()) == 0);
  char tmpl2[] = "/tmp/snc-test-net-XXXXXX";
  CHECK(mkdtemp(tmpl2) != nullptr);
  run_session_expiry(tmpl2, static_cast<u16>(port + 20));
  CHECK(std::system((std::string("rm -rf ") + tmpl2).c_str()) == 0);
  std::puts("test_net: OK");
  return 0;
}
