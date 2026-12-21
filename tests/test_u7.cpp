// U-7 (docs/U7_REFUSAL_DURABILITY.md 5, 7; accepted as design direction in
// docs/handoff/U7_Owner_Decision.md). One shard, its WAL held so nothing
// becomes durable until released.
//
//   U1 refusals and request errors after the lookup wait for the writes they
//      observed (R-U7-1), are released durable by the commit (R-U7-6), and
//      opted-out requests answer at once (R-U7-5)
//   U2 errors on an object whose create is not durable wait (existence)
//   U3 M-U7: with no waiter room, a mutation is refused E_OVERLOADED with no
//      data whether its target is present, absent or would fail validate; a
//      read is refused only when it would wait (P-U7-1)
//   U4 a refusal computed from a local() peer's undurable write waits for it
//   U5 E_NOT_FOUND on an undurable tombstone waits unless opted out; quiet
//      objects and pre-state replies answer at once
//   U6 after a restart (recovered objects: last_lsn 0) a refusal is durable
//   U7 E_TYPE_MISMATCH and a client's follow-up op wait
//   U8 the exchange-budget refusal after validate waits, also for a
//      tombstoned local() peer
//   U9 a refusal forwarded from another shard waits on the owner
//   U10 fencing answers held LOCAL and REMOTE waiters E_FENCED with no version,
//      app code or result (P-U7-2)
//   U11 index lookups (AFR-R-36): on the gathering shard and on a serving
//      shard, a lookup whose key saw an undurable create, delete, key change or
//      update waits for it; fencing answers it E_FENCED with no IDs; with no
//      waiter room only a lookup that would wait is refused
//   U12 A-to-B-to-A, delete then recreate under one key, and a key never
//      written: the first two wait, the last answers at once
//   U13 a refused part makes the whole lookup answer with no IDs
//   U14 a query reaching a withdrawn serving shard answers E_FENCED at once
//   U15 a held part counts the IDs it holds against the waiter budget
//   U16 ... and the IDs other shards return while it is held
//   U17 ... and any IDs kept while another shard's part waits (three shards)
//   U18 a lookup waiting on another shard counts its gather on the asking shard
#include <unistd.h>

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <latch>
#include <limits>
#include <mutex>
#include <string>
#include <vector>

#include "harness.h"
#include "snc/gauges.h"
#include "snc/slot_map.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {

std::string temp_dir() {
  std::string t = "/tmp/snc-u7-XXXXXX";
  std::vector<char> b(t.begin(), t.end());
  b.push_back(0);
  char* d = mkdtemp(b.data());
  CHECK(d != nullptr);
  return std::string(d);
}

Engine::Config config(const std::string& dir, u16 shards = 1) {
  Engine::Config c;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  c.runtime.n_shards = shards;
  c.expected_objects = 1 << 12;
  c.data_dir = dir;
  c.init = true;
  c.wal_segment_bytes = 4u << 20;
  return c;
}

ObjectID account(Engine& eng, i64 balance, u16 owner = 0) {
  const SlotMap map = SlotMap::make_default(eng.shard_count());
  for (int guard = 0; guard < 10000; ++guard) {
    OneResult r = one(eng, 0, [&](Completion cb, void* ctx) {
      CreateArgs a{};
      a.balance_cents = balance;
      a.created_ns = 1;
      create(kTypeId, ByteView(&a, sizeof(a)), {}, cb, ctx);
    });
    CHECK_EQ(r.r.status, Status::OK);
    CHECK(r.r.durable);
    if (map.owner_of(r.r.id) == owner) return r.r.id;
  }
  CHECK(false);
  return {};
}

// A second type, so an account op can name the wrong one.
constexpr u32 kOtherType = 0x7700;
constexpr OpID kOtherCreate = 0x7701, kOtherRead = 0x7702;
Status ok_v(OpCtx&, const ObjectHeader&, ByteView) { return Status::OK; }
void register_other() {
  Registry& r = registry();
  TypeDescriptor t;
  t.type_id = kOtherType;
  t.name = "Other";
  t.initial_size = 8;
  t.max_size = 8;
  t.create_op = kOtherCreate;
  r.add_type(t);
  for (auto [id, kind] : {std::pair{kOtherCreate, OpKind::CREATE}, std::pair{kOtherRead, OpKind::READ}}) {
    OpDescriptor d;
    d.op_id = id;
    d.type_id = kOtherType;
    d.name = "Other.op";
    d.kind = kind;
    d.validate = ok_v;
    r.add_op(d);
  }
}

// Answers in issue order; `got[i]` stays false until answer i arrives.
struct Probes {
  std::mutex mu;
  std::vector<ExecResult> r;
  std::vector<bool> got;
  std::atomic<u32> n{0};
  struct Slot {
    Probes* p;
    u32 i;
  };
  std::vector<Slot*> slots;
  ~Probes() {
    for (Slot* s : slots) delete s;
  }
  static void cb(void* ctx, const ExecResult& res) {
    auto* s = static_cast<Slot*>(ctx);
    std::lock_guard<std::mutex> g(s->p->mu);
    s->p->r[s->i] = res;
    s->p->r[s->i].result = ByteView(nullptr, res.result.len);
    s->p->got[s->i] = true;
    ++s->p->n;
  }
  void* next() {
    std::lock_guard<std::mutex> g(mu);
    r.emplace_back();
    got.push_back(false);
    slots.push_back(new Slot{this, static_cast<u32>(r.size() - 1)});
    return slots.back();
  }
  bool answered(u32 i) {
    std::lock_guard<std::mutex> g(mu);
    return got[i];
  }
  ExecResult at(u32 i) {
    std::lock_guard<std::mutex> g(mu);
    CHECK(got[i]);
    return r[i];
  }
  void wait_all() {
    for (int i = 0; i < 20000 && n.load() < r.size(); ++i) ::usleep(1000);
    CHECK_EQ(n.load(), static_cast<u32>(r.size()));
  }
};

void on_shard(Engine& eng, const std::function<void()>& fn, u16 shard = 0) {
  std::latch l(1);
  const Engine::DataPlane dp = eng.data_plane();
  CHECK(dp);
  dp.submit(shard, [&] {
    fn();
    l.count_down();
  });
  l.wait();
}

const u8 three_bytes[3] = {1, 2, 3};

ExecOptions opts(bool undurable = false, bool applied = false, u64 expected = 0) {
  ExecOptions o;
  o.allow_undurable = undurable;
  o.durability = applied ? Durability::APPLIED : Durability::DURABLE;
  o.expected_version = expected;
  return o;
}

u32 amount(Probes& p, ObjectID id, OpID op, i64 cents, const ExecOptions& o) {
  AmountArgs a{cents, 9};
  void* ctx = p.next();
  execute(id, op, ByteView(&a, sizeof(a)), o, &Probes::cb, ctx);
  return static_cast<u32>(p.r.size() - 1);
}
u32 raw(Probes& p, ObjectID id, OpID op, ByteView args, const ExecOptions& o) {
  void* ctx = p.next();
  execute(id, op, args, o, &Probes::cb, ctx);
  return static_cast<u32>(p.r.size() - 1);
}
u32 del(Probes& p, ObjectID id, const ExecOptions& o) {
  void* ctx = p.next();
  remove(id, o, &Probes::cb, ctx);
  return static_cast<u32>(p.r.size() - 1);
}

void expect(const ExecResult& r, Status s, u16 app, u64 version, bool durable, const char* what) {
  if (r.status != s || r.app_code != app || r.version != version || r.durable != durable) {
    std::fprintf(stderr, "%s: got %s app %u v%llu durable %d, want %s app %u v%llu durable %d\n", what,
                 status_name(r.status), r.app_code, static_cast<unsigned long long>(r.version), r.durable,
                 status_name(s), app, static_cast<unsigned long long>(version), durable);
    CHECK(false);
  }
}

// ---- U1 -------------------------------------------------------------------------------

void test_refusals_wait() {
  const std::string dir = temp_dir();
  Engine eng(config(dir));
  eng.start();
  const ObjectID a = account(eng, 100);
  const ObjectID e = account(eng, 0);
  Probes p;
  Engine::debug_hold_wal(0, true);
  u32 w, p1, p2, p3, p4, p5, p6, p7, p8, q1, q2, q3, q4, q5, de;
  const u8 junk[1] = {1};
  on_shard(eng, [&] {
    w = amount(p, a, kOpWithdraw, 100, opts());
    p1 = amount(p, a, kOpWithdraw, 50, opts());                      // insufficient funds
    p2 = amount(p, a, kOpDeposit, 1, opts(false, false, 1));         // version conflict
    p3 = amount(p, a, kOpDeposit, 0, opts());                        // validate: amount <= 0
    p4 = raw(p, a, kOpGetBalance, ByteView(junk, 1), opts());        // max_args
    p5 = raw(p, a, 9999, ByteView{}, opts());                        // unknown op
    p6 = raw(p, a, kOpCreate, ByteView{}, opts());                   // create op as exec
    p7 = del(p, a, opts(false, false, 1));                           // delete version conflict
    de = amount(p, e, kOpDeposit, 5, opts());
    p8 = del(p, e, opts());                                          // delete refused NOT_EMPTY
    q1 = amount(p, a, kOpWithdraw, 50, opts(true));                  // allow_undurable
    q2 = amount(p, a, kOpWithdraw, 50, opts(false, true));           // APPLIED
    q3 = del(p, a, opts(false, true, 1));                            // APPLIED delete
    q4 = raw(p, a, kOpGetBalance, ByteView{}, opts(true));           // undurable read
    q5 = raw(p, a, kOpGetBalance, ByteView(junk, 1), opts(false, true));  // APPLIED means nothing to a read
  });
  ::usleep(200 * 1000);
  for (u32 i : {w, p1, p2, p3, p4, p5, p6, p7, p8, de, q5}) {
    if (p.answered(i)) {
      std::fprintf(stderr, "probe %u answered while the state it observed is not durable\n", i);
      CHECK(false);
    }
  }
  expect(p.at(q1), Status::E_APP, kAppInsufficientFunds, 2, false, "allow_undurable refusal");
  expect(p.at(q2), Status::E_APP, kAppInsufficientFunds, 2, false, "APPLIED refusal");
  expect(p.at(q3), Status::E_VERSION_CONFLICT, 0, 2, false, "APPLIED delete conflict");
  CHECK_EQ(p.at(q4).status, Status::OK);
  CHECK(!p.at(q4).durable);
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  expect(p.at(w), Status::OK, 0, 2, true, "withdraw");
  expect(p.at(p1), Status::E_APP, kAppInsufficientFunds, 2, true, "P1");
  expect(p.at(p2), Status::E_VERSION_CONFLICT, 0, 2, true, "P2");
  expect(p.at(p3), Status::E_BAD_ARGS, 0, 2, true, "P3");
  expect(p.at(p4), Status::E_BAD_ARGS, 0, 0, true, "P4");
  expect(p.at(p5), Status::E_UNKNOWN_OP, 0, 0, true, "P5");
  expect(p.at(p6), Status::E_UNKNOWN_OP, 0, 0, true, "P6");
  expect(p.at(p7), Status::E_VERSION_CONFLICT, 0, 2, true, "P7");
  expect(p.at(p8), Status::E_APP, kAppNotEmpty, 2, true, "P8");
  expect(p.at(q5), Status::E_BAD_ARGS, 0, 0, true, "Q5");
  // Quiet now: a refusal answers at once, durable.
  OneResult r = one(eng, 0, [&](Completion cb, void* ctx) {
    AmountArgs x{50, 9};
    execute(a, kOpWithdraw, ByteView(&x, sizeof(x)), {}, cb, ctx);
  });
  expect(r.r, Status::E_APP, kAppInsufficientFunds, 2, true, "quiet refusal");
  r = one(eng, 0, [&](Completion cb, void* ctx) {
    AmountArgs x{50, 9};
    execute(a, kOpWithdraw, ByteView(&x, sizeof(x)), opts(true), cb, ctx);
  });
  expect(r.r, Status::E_APP, kAppInsufficientFunds, 2, true, "quiet refusal, allow_undurable");
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U1 refusals after the lookup wait; opted-out ones answer at once\n");
}

// ---- U2 -------------------------------------------------------------------------------

void test_existence() {
  const std::string dir = temp_dir();
  Engine eng(config(dir));
  eng.start();
  const ObjectID a = account(eng, 0);
  const ObjectID h{a.hi, a.lo + 1};  // IDs are minted in sequence on one shard
  const ObjectID never{a.hi, a.lo + 2};
  Probes p;
  Engine::debug_hold_wal(0, true);
  u32 c, e1, e2, e3, e4, e5;
  const u8 three[3] = {1, 2, 3};
  on_shard(eng, [&] {
    CreateArgs ca{};
    void* ctx = p.next();
    create(kTypeId, ByteView(&ca, sizeof(ca)), {}, &Probes::cb, ctx);
    c = 0;
    e1 = raw(p, h, kOpDeposit, ByteView(three, 3), opts());
    e2 = raw(p, h, 9999, ByteView{}, opts());
    e3 = raw(p, h, kOpCreate, ByteView{}, opts());
    e4 = raw(p, never, 9999, ByteView{}, opts());
    e5 = raw(p, h, 9999, ByteView{}, opts(true));
  });
  ::usleep(200 * 1000);
  for (u32 i : {c, e1, e2, e3}) CHECK(!p.answered(i));
  expect(p.at(e4), Status::E_NOT_FOUND, 0, 0, false, "E4 unminted");
  expect(p.at(e5), Status::E_UNKNOWN_OP, 0, 0, false, "E5 allow_undurable");
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  CHECK(p.at(c).id == h);
  for (u32 i : {e1, e2, e3}) CHECK(p.at(i).durable);
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U2 errors about an undurable create wait\n");
}

// ---- U3 -------------------------------------------------------------------------------

void test_admission_before_lookup() {
  const std::string dir = temp_dir();
  Engine::Config cfg = config(dir);
  cfg.waiter_budget_bytes = 1;  // one waiter at a time
  Engine eng(cfg);
  eng.start();
  const ObjectID a = account(eng, 100);
  const ObjectID quiet = account(eng, 100);
  const ObjectID never{a.hi, quiet.lo + 100};
  Probes p;
  Engine::debug_hold_wal(0, true);
  u32 w, o1, o2, o3, o4, o5, r1, r2, r3, r4;
  on_shard(eng, [&] {
    w = amount(p, a, kOpWithdraw, 100, opts());
    o1 = amount(p, a, kOpDeposit, 1, opts());          // present
    o2 = amount(p, never, kOpDeposit, 1, opts());      // absent
    o3 = amount(p, a, kOpWithdraw, 1, opts());         // would fail validate
    o4 = del(p, never, opts());                        // delete of an absent ID
    o5 = raw(p, a, 9999, ByteView{}, opts());          // unknown op: its error would wait
    r1 = raw(p, a, kOpGetBalance, ByteView{}, opts());      // would wait
    r2 = raw(p, never, kOpGetBalance, ByteView{}, opts());  // absent
    r3 = raw(p, quiet, kOpGetBalance, ByteView{}, opts());  // quiet
    r4 = amount(p, a, kOpWithdraw, 1, opts(false, true));   // APPLIED needs no waiter
  });
  CHECK(!p.answered(w));
  for (u32 i : {o1, o2, o3, o4, o5, r1}) expect(p.at(i), Status::E_OVERLOADED, 0, 0, false, "no room");
  expect(p.at(r2), Status::E_NOT_FOUND, 0, 0, false, "absent read");
  CHECK_EQ(p.at(r3).status, Status::OK);
  expect(p.at(r4), Status::E_APP, kAppInsufficientFunds, 2, false, "APPLIED refusal");
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U3 admission before the lookup: the same refusal for present, absent and failing\n");
}

// ---- U4 -------------------------------------------------------------------------------

void test_peer() {
  const std::string dir = temp_dir();
  Engine eng(config(dir));
  eng.start();
  const ObjectID a = account(eng, 1000);
  const ObjectID b = account(eng, std::numeric_limits<i64>::max() - 100);
  Probes p;
  Engine::debug_hold_wal(0, true);
  u32 d, t;
  on_shard(eng, [&] {
    d = amount(p, b, kOpDeposit, 50, opts());
    TransferArgs x{b, 60, 1};
    t = raw(p, a, kOpTransfer, ByteView(&x, sizeof(x)), opts());  // overflows only after the deposit
  });
  ::usleep(200 * 1000);
  CHECK(!p.answered(d));
  CHECK(!p.answered(t));
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  expect(p.at(t), Status::E_APP, kAppOverflow, 1, true, "peer overflow");
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U4 a refusal from a local() peer's undurable write waits for it\n");
}

// ---- U5 -------------------------------------------------------------------------------

void test_tombstone_and_pre_state() {
  const std::string dir = temp_dir();
  Engine eng(config(dir));
  eng.start();
  const ObjectID a = account(eng, 0);
  Probes p;
  Engine::debug_hold_wal(0, true);
  u32 d, n1, n2, n3, m1, m2, m3, c1, c2;
  on_shard(eng, [&] {
    d = del(p, a, opts(false, true));
    n1 = raw(p, a, kOpGetBalance, ByteView{}, opts());
    n2 = amount(p, a, kOpDeposit, 1, opts());
    n3 = del(p, a, opts());
    m1 = raw(p, a, kOpGetBalance, ByteView{}, opts(true));
    m2 = amount(p, a, kOpDeposit, 1, opts(false, true));
    m3 = del(p, a, opts(false, true));
    void* ctx = p.next();
    create(77777, ByteView{}, {}, &Probes::cb, ctx);
    c1 = static_cast<u32>(p.r.size() - 1);
    CreateArgs bad{};
    bad.balance_cents = -1;
    ctx = p.next();
    create(kTypeId, ByteView(&bad, sizeof(bad)), {}, &Probes::cb, ctx);
    c2 = static_cast<u32>(p.r.size() - 1);
  });
  ::usleep(200 * 1000);
  CHECK_EQ(p.at(d).status, Status::OK);
  for (u32 i : {n1, n2, n3}) CHECK(!p.answered(i));
  for (u32 i : {m1, m2, m3}) expect(p.at(i), Status::E_NOT_FOUND, 0, 0, false, "opted-out tombstone");
  CHECK(p.at(c1).status != Status::OK && !p.at(c1).durable);
  CHECK(p.at(c2).status != Status::OK && !p.at(c2).durable);
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  for (u32 i : {n1, n2, n3}) expect(p.at(i), Status::E_NOT_FOUND, 0, 0, true, "tombstone");
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U5 tombstones wait unless opted out; pre-state replies answer at once\n");
}


// ---- U6 -------------------------------------------------------------------------------

void test_after_restart() {
  const std::string dir = temp_dir();
  ObjectID a;
  {
    Engine eng(config(dir));
    eng.start();
    a = account(eng, 10);
    eng.stop();
  }
  Engine::Config c = config(dir);
  c.init = false;
  Engine eng(c);
  eng.start();
  for (bool undurable : {false, true}) {
    OneResult r = one(eng, 0, [&](Completion cb, void* ctx) {
      AmountArgs x{50, 9};
      execute(a, kOpWithdraw, ByteView(&x, sizeof(x)), opts(undurable), cb, ctx);
    });
    expect(r.r, Status::E_APP, kAppInsufficientFunds, 1, true, undurable ? "recovered, allow_undurable" : "recovered");
  }
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U6 refusals about recovered objects say durable\n");
}

// ---- U7 -------------------------------------------------------------------------------

void test_type_and_followup_errors() {
  const std::string dir = temp_dir();
  Engine eng(config(dir));
  eng.start();
  const ObjectID a = account(eng, 100);
  Probes p;
  Engine::debug_hold_wal(0, true);
  u32 w, t1, t2;
  CreditArgs cr{1, 1};
  on_shard(eng, [&] {
    w = amount(p, a, kOpDeposit, 1, opts());
    t1 = raw(p, a, kOtherRead, ByteView{}, opts());
    t2 = raw(p, a, kOpXferCredit, ByteView(&cr, sizeof(cr)), opts());
  });
  ::usleep(200 * 1000);
  for (u32 i : {w, t1, t2}) CHECK(!p.answered(i));
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  expect(p.at(t1), Status::E_TYPE_MISMATCH, 0, 0, true, "type mismatch");
  expect(p.at(t2), Status::E_BAD_ARGS, 0, 0, true, "client follow-up op");
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U7 type mismatch and a client's follow-up op wait\n");
}

// ---- U8 -------------------------------------------------------------------------------

void test_exchange_gate() {
  const std::string dir = temp_dir();
  Engine::Config c = config(dir);
  c.exchange_budget = 1;
  c.hold_emits = true;  // the first transfer's credit stays queued: its exchange stays open
  Engine eng(c);
  eng.start();
  const ObjectID a = account(eng, 100);
  const ObjectID t = account(eng, 0);
  const ObjectID never{a.hi, t.lo + 100};
  OneResult first = one(eng, 0, [&](Completion cb, void* ctx) {
    TransferArgs x{never, 1, 1};
    execute(a, kOpTransfer, ByteView(&x, sizeof(x)), {}, cb, ctx);
  });
  CHECK_EQ(first.r.status, Status::OK);
  Probes p;
  Engine::debug_hold_wal(0, true);
  u32 d, x1, x2;
  on_shard(eng, [&] {
    d = del(p, t, opts(false, true));
    TransferArgs x{t, 1, 1};
    x1 = raw(p, a, kOpTransfer, ByteView(&x, sizeof(x)), opts());  // a is quiet; the tombstone is not
    TransferArgs y{never, 1, 1};
    x2 = raw(p, a, kOpTransfer, ByteView(&y, sizeof(y)), opts());  // nothing undurable observed
  });
  ::usleep(200 * 1000);
  CHECK_EQ(p.at(d).status, Status::OK);
  CHECK(!p.answered(x1));
  expect(p.at(x2), Status::E_OVERLOADED, 0, 2, true, "exchange full, quiet");
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  expect(p.at(x1), Status::E_OVERLOADED, 0, 2, true, "exchange full, tombstoned peer");
  eng.release_emits();
  CHECK(eng.wait_emits());
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U8 the exchange-budget refusal waits for what validate observed\n");
}

// ---- U9 -------------------------------------------------------------------------------

void test_forwarded() {
  const std::string dir = temp_dir();
  Engine eng(config(dir, 2));
  eng.start();
  const ObjectID a = account(eng, 100, 0);
  Probes p;
  Engine::debug_hold_wal(0, true);
  u32 w, f1, f2;
  on_shard(eng, [&] { w = amount(p, a, kOpWithdraw, 100, opts()); });
  on_shard(
      eng,
      [&] {
        f1 = amount(p, a, kOpWithdraw, 50, opts());
        f2 = raw(p, a, kOpGetBalance, ByteView(three_bytes, 3), opts());
      },
      1);
  ::usleep(200 * 1000);
  for (u32 i : {w, f1, f2}) CHECK(!p.answered(i));
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  expect(p.at(f1), Status::E_APP, kAppInsufficientFunds, 2, true, "forwarded refusal");
  expect(p.at(f2), Status::E_BAD_ARGS, 0, 0, true, "forwarded read error");
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U9 a forwarded refusal waits on the owner\n");
}
// ---- U10 ------------------------------------------------------------------------------

void test_fenced_waiters() {
  const std::string dir = temp_dir();
  Engine eng(config(dir, 2));
  eng.start();
  const ObjectID a = account(eng, 100, 0);
  Probes p;
  Engine::debug_hold_wal(0, true);
  std::vector<u32> local, remote;
  on_shard(eng, [&] {
    local.push_back(amount(p, a, kOpWithdraw, 100, opts()));
    local.push_back(amount(p, a, kOpWithdraw, 50, opts()));
    local.push_back(raw(p, a, kOpGetBalance, {}, opts()));
  });
  on_shard(
      eng,
      [&] {
        remote.push_back(amount(p, a, kOpWithdraw, 50, opts()));
        remote.push_back(raw(p, a, kOpGetBalance, {}, opts()));
      },
      1);
  ::usleep(200 * 1000);
  for (u32 i : local) CHECK(!p.answered(i));
  for (u32 i : remote) CHECK(!p.answered(i));
  eng.withdraw();
  p.wait_all();
  for (const auto* ids : {&local, &remote}) {
    for (u32 i : *ids) {
      const ExecResult r = p.at(i);
      if (r.status != Status::E_FENCED || r.version != 0 || r.app_code != 0 || r.result.len != 0) {
        std::fprintf(stderr, "%s waiter %u: %s v%llu app %u result %u bytes\n", ids == &local ? "LOCAL" : "REMOTE", i,
                     status_name(r.status), static_cast<unsigned long long>(r.version), r.app_code, r.result.len);
        CHECK(false);
      }
    }
  }
  Engine::debug_hold_wal(0, false);
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U10 fenced waiters carry no version, app code or result\n");
}
// ---- U11 ------------------------------------------------------------------------------

struct Lookups {
  std::mutex mu;
  struct Ans {
    bool got = false;
    Status s = Status::OK;
    std::vector<ObjectID> ids;
  };
  std::vector<Ans> a;
  struct Slot {
    Lookups* l;
    u32 i;
  };
  std::vector<Slot*> slots;
  ~Lookups() {
    for (Slot* s : slots) delete s;
  }
  static void cb(void* ctx, Status st, const ObjectID* ids, u32 n) {
    auto* s = static_cast<Slot*>(ctx);
    std::lock_guard<std::mutex> g(s->l->mu);
    Ans& x = s->l->a[s->i];
    x.got = true;
    x.s = st;
    x.ids.assign(ids, ids + n);
  }
  u32 ask(const std::string& key, u32 max_results = 16) {
    u32 i;
    Slot* s;
    {
      std::lock_guard<std::mutex> g(mu);
      a.emplace_back();
      i = static_cast<u32>(a.size() - 1);
      s = new Slot{this, i};
      slots.push_back(s);
    }
    index_lookup(kEmailIndex, ByteView(key.data(), static_cast<u32>(key.size())), max_results, &Lookups::cb, s);
    return i;
  }
  Ans at(u32 i) {
    for (int k = 0; k < 20000; ++k) {
      {
        std::lock_guard<std::mutex> g(mu);
        if (a[i].got) return a[i];
      }
      ::usleep(1000);
    }
    CHECK(false);
    return {};
  }
  bool answered(u32 i) {
    std::lock_guard<std::mutex> g(mu);
    return a[i].got;
  }
};

ObjectID account_with(Engine& eng, const std::string& email, u16 owner) {
  const SlotMap map = SlotMap::make_default(eng.shard_count());
  for (u32 guard = 0; guard < 10000; ++guard) {
    OneResult r = one(eng, 0, [&](Completion cb, void* ctx) {
      CreateArgs a{};
      a.created_ns = 1;
      a.email_len = static_cast<u8>(email.size());
      std::memcpy(a.email, email.data(), email.size());
      create(kTypeId, ByteView(&a, sizeof(a)), {}, cb, ctx);
    });
    CHECK_EQ(r.r.status, Status::OK);
    if (map.owner_of(r.r.id) == owner) return r.r.id;
    OneResult d = one(eng, 0, [&](Completion cb, void* ctx) { remove(r.r.id, {}, cb, ctx); });
    CHECK_EQ(d.r.status, Status::OK);
  }
  CHECK(false);
  return {};
}

u32 set_email(Probes& p, ObjectID id, const std::string& email) {
  SetEmailArgs a{};
  a.now_ns = 9;
  a.email_len = static_cast<u8>(email.size());
  std::memcpy(a.email, email.data(), email.size());
  return raw(p, id, kOpSetEmail, ByteView(&a, sizeof(a)), opts());
}

bool has(const Lookups::Ans& x, ObjectID id) {
  for (const ObjectID& o : x.ids)
    if (o == id) return true;
  return false;
}

// Each change is made on shard 0 (the owner) with its WAL held; lookups for the
// keys it touched are issued from shard 0 (own partition) and shard 1 (served
// by shard 0), plus a quiet key that must answer at once.
void test_index_lookups() {
  enum Change { DELETE, REKEY, DEPOSIT, CREATE, FENCE };
  for (Change c : {DELETE, REKEY, DEPOSIT, CREATE, FENCE}) {
    const std::string dir = temp_dir();
    Engine::Config cfg = config(dir, 2);
    cfg.mint_local = true;  // CREATE's new account must land on shard 0, whose WAL is held
    Engine eng(cfg);
    eng.start();
    const ObjectID quiet = account_with(eng, "quiet@x", 0);
    const ObjectID a = c == CREATE ? ObjectID{} : account_with(eng, "alice@x", 0);
    Probes p;
    Lookups l;
    Engine::debug_hold_wal(0, true);
    u32 m = 0;
    on_shard(eng, [&] {
      if (c == DELETE || c == FENCE) m = del(p, a, opts());
      if (c == REKEY) m = set_email(p, a, "bob@x");
      if (c == DEPOSIT) m = amount(p, a, kOpDeposit, 5, opts());
    });
    ObjectID made{};
    if (c == CREATE) {
      on_shard(eng, [&] {
        CreateArgs ca{};
        ca.created_ns = 1;
        ca.email_len = 7;
        std::memcpy(ca.email, "alice@x", 7);
        void* ctx = p.next();
        create(kTypeId, ByteView(&ca, sizeof(ca)), {}, &Probes::cb, ctx);
        m = static_cast<u32>(p.r.size() - 1);
      });
    }
    std::vector<u32> held, quiet_q;
    for (u16 s : {u16{0}, u16{1}}) {
      on_shard(
          eng,
          [&] {
            held.push_back(l.ask("alice@x"));
            if (c == REKEY) held.push_back(l.ask("bob@x"));
            quiet_q.push_back(l.ask("quiet@x"));
          },
          s);
    }
    for (u32 i : quiet_q) {
      const Lookups::Ans x = l.at(i);
      CHECK_EQ(x.s, Status::OK);
      CHECK(x.ids.size() == 1 && x.ids[0] == quiet);
    }
    ::usleep(200 * 1000);
    for (u32 i : held) {
      if (l.answered(i)) {
        std::fprintf(stderr, "change %d: lookup %u answered while its change was undurable\n", c, i);
        CHECK(false);
      }
    }
    if (c == FENCE) {
      eng.withdraw();
      for (u32 i : held) {
        const Lookups::Ans x = l.at(i);
        CHECK_EQ(x.s, Status::E_FENCED);
        CHECK(x.ids.empty());
      }
      Engine::debug_hold_wal(0, false);
      eng.stop();
      CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
      continue;
    }
    Engine::debug_hold_wal(0, false);
    p.wait_all();
    CHECK_EQ(p.at(m).status, Status::OK);
    if (c == CREATE) made = p.at(m).id;
    for (u32 i : held) {
      const Lookups::Ans x = l.at(i);
      CHECK_EQ(x.s, Status::OK);
    }
    const Lookups::Ans first = l.at(held[0]);
    if (c == DELETE) CHECK(first.ids.empty());
    if (c == DEPOSIT) CHECK(has(first, a) && first.ids.size() == 1);
    if (c == CREATE) CHECK(has(first, made) && first.ids.size() == 1);
    if (c == REKEY) {
      CHECK(first.ids.empty());
      const Lookups::Ans bob = l.at(held[1]);
      CHECK(has(bob, a) && bob.ids.size() == 1);
    }
    eng.stop();
    CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  }

  const std::string dir = temp_dir();
  Engine::Config cfg = config(dir, 2);
  cfg.waiter_budget_bytes = 1;
  Engine eng(cfg);
  eng.start();
  const ObjectID quiet = account_with(eng, "quiet@x", 0);
  const ObjectID a = account_with(eng, "alice@x", 0);
  Probes p;
  Lookups l;
  Engine::debug_hold_wal(0, true);
  u32 w;
  on_shard(eng, [&] { w = del(p, a, opts()); });
  u32 own, served, q0, q1;
  on_shard(eng, [&] {
    own = l.ask("alice@x");
    q0 = l.ask("quiet@x");
  });
  on_shard(
      eng,
      [&] {
        q1 = l.ask("quiet@x");
        served = l.ask("alice@x");
      },
      1);
  for (u32 i : {own, served}) {
    const Lookups::Ans x = l.at(i);
    CHECK_EQ(x.s, Status::E_OVERLOADED);
    CHECK(x.ids.empty());
  }
  // Each outstanding lookup is charged its gather and the IDs it keeps. On
  // shard 1 (no waiter yet) the first fits; on shard 0 nothing does.
  const Lookups::Ans x1 = l.at(q1);
  CHECK_EQ(x1.s, Status::OK);
  CHECK(x1.ids.size() == 1 && x1.ids[0] == quiet);
  const Lookups::Ans x0 = l.at(q0);
  CHECK_EQ(x0.s, Status::E_OVERLOADED);
  CHECK(x0.ids.empty());
  CHECK(!p.answered(w));
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U11 index lookups wait for the undurable changes they saw\n");
}
// ---- U12-U15 --------------------------------------------------------------------------

void test_index_sequences() {
  const std::string dir = temp_dir();
  Engine eng(config(dir, 2));
  eng.start();
  const ObjectID a = account_with(eng, "alice@x", 0);
  const ObjectID d = account_with(eng, "dora@x", 0);
  Probes p;
  Lookups l;
  Engine::debug_hold_wal(0, true);
  on_shard(eng, [&] {
    set_email(p, a, "bob@x");
    set_email(p, a, "alice@x");
    del(p, d, opts());
    CreateArgs ca{};
    ca.created_ns = 1;
    ca.email_len = 6;
    std::memcpy(ca.email, "dora@x", 6);
    create(kTypeId, ByteView(&ca, sizeof(ca)), {}, &Probes::cb, p.next());
  });
  std::vector<u32> held;
  u32 never0 = 0, never1 = 0;
  for (u16 s : {u16{0}, u16{1}}) {
    on_shard(
        eng,
        [&] {
          for (const char* k : {"alice@x", "bob@x", "dora@x"}) held.push_back(l.ask(k));
          (s == 0 ? never0 : never1) = l.ask("never@x");
        },
        s);
  }
  for (u32 i : {never0, never1}) {
    const Lookups::Ans x = l.at(i);
    CHECK_EQ(x.s, Status::OK);
    CHECK(x.ids.empty());
  }
  ::usleep(200 * 1000);
  for (u32 i : held) CHECK(!l.answered(i));
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  const ObjectID d2 = p.at(3).id;
  for (u32 k = 0; k < held.size(); ++k) {
    const Lookups::Ans x = l.at(held[k]);
    CHECK_EQ(x.s, Status::OK);
    if (k % 3 == 0) CHECK(x.ids.size() == 1 && x.ids[0] == a);
    if (k % 3 == 1) CHECK(x.ids.empty());
    if (k % 3 == 2) CHECK(x.ids.size() == 1 && x.ids[0] == d2);
  }
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U12 A-B-A and delete-recreate wait; a never-written key answers at once\n");
}

void test_index_partial_failure() {
  const std::string dir = temp_dir();
  Engine::Config cfg = config(dir, 2);
  cfg.waiter_budget_bytes = 1;
  Engine eng(cfg);
  eng.start();
  const ObjectID a0 = account_with(eng, "both@x", 0);
  account_with(eng, "both@x", 1);
  Probes p;
  Lookups l;
  Engine::debug_hold_wal(0, true);
  u32 w;
  on_shard(eng, [&] { w = amount(p, a0, kOpDeposit, 1, opts()); });
  u32 q;
  on_shard(eng, [&] { q = l.ask("both@x"); });
  const Lookups::Ans x = l.at(q);
  CHECK_EQ(x.s, Status::E_OVERLOADED);
  CHECK(x.ids.empty());
  CHECK(!p.answered(w));
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U13 a refused part leaves the lookup with no IDs\n");
}

void test_index_withdrawn_server() {
  const std::string dir = temp_dir();
  Engine eng(config(dir, 2));
  eng.start();
  const ObjectID a = account_with(eng, "alice@x", 0);
  Probes p;
  Lookups l;
  Engine::debug_hold_wal(0, true);
  u32 m;
  on_shard(eng, [&] { m = amount(p, a, kOpDeposit, 5, opts()); });
  u32 q = 0;
  on_shard(
      eng,
      [&] {
        eng.withdraw();
        ::usleep(300 * 1000);  // shard 0 withdraws; this shard has not polled yet
        q = l.ask("alice@x");
      },
      1);
  const Lookups::Ans x = l.at(q);
  CHECK_EQ(x.s, Status::E_FENCED);
  CHECK(x.ids.empty());
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  CHECK_EQ(p.at(m).status, Status::E_FENCED);
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U14 a withdrawn serving shard answers E_FENCED with no IDs\n");
}

void test_index_held_bytes() {
  const std::string dir = temp_dir();
  Engine::Config cfg = config(dir, 1);
  Engine eng(cfg);
  eng.start();
  const ObjectID a = account_with(eng, "alice@x", 0);
  const ObjectID b = account_with(eng, "alice@x", 0);
  Probes p;
  Lookups l;
  Engine::debug_hold_wal(0, true);
  on_shard(eng, [&] { amount(p, a, kOpDeposit, 1, opts()); });
  ::usleep(100 * 1000);
  const u64 before = eng.gauges(0)[G_WAITER_BYTES_NOW];
  u32 q;
  on_shard(eng, [&] { q = l.ask("alice@x"); });
  ::usleep(100 * 1000);
  CHECK(!l.answered(q));
  const u64 held = eng.gauges(0)[G_WAITER_BYTES_NOW] - before;
  if (held != 256 + 2 * sizeof(ObjectID)) {
    std::fprintf(stderr, "held lookup costs %llu bytes\n", static_cast<unsigned long long>(held));
    CHECK(false);
  }
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  const Lookups::Ans x = l.at(q);
  CHECK(x.s == Status::OK && x.ids.size() == 2);
  (void)b;
  ::usleep(100 * 1000);
  CHECK_EQ(eng.gauges(0)[G_WAITER_BYTES_NOW], u64{0});
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U15 a held lookup counts the IDs it holds\n");
}

void test_index_held_remote_bytes() {
  const std::string dir = temp_dir();
  Engine::Config cfg = config(dir, 2);
  cfg.waiter_budget_bytes = 4096;
  Engine eng(cfg);
  eng.start();
  const u32 n = 120;
  for (u32 k = 0; k < n; ++k) account_with(eng, "hot@x", 1);
  const ObjectID a0 = account_with(eng, "hot@x", 0);
  Probes p;
  Lookups l;
  Engine::debug_hold_wal(0, true);
  on_shard(eng, [&] { amount(p, a0, kOpDeposit, 1, opts()); });
  std::vector<u32> q;
  for (u32 k = 0; k < 40; ++k) on_shard(eng, [&] { q.push_back(l.ask("hot@x", 100000)); });
  ::usleep(300 * 1000);
  Engine::debug_hold_wal(0, false);
  p.wait_all();
  u64 held = 256;  // the deposit's waiter
  for (u32 i : q) {
    const Lookups::Ans x = l.at(i);
    if (x.s == Status::OK) {
      CHECK_EQ(x.ids.size(), std::size_t{n + 1});
      held += 256 + x.ids.size() * sizeof(ObjectID);
    } else {
      CHECK(x.s == Status::E_OVERLOADED && x.ids.empty());
    }
  }
  if (held > cfg.waiter_budget_bytes) {
    std::fprintf(stderr, "held lookups kept %llu bytes, budget %llu\n", static_cast<unsigned long long>(held),
                 static_cast<unsigned long long>(cfg.waiter_budget_bytes));
    CHECK(false);
  }
  ::usleep(100 * 1000);
  CHECK_EQ(eng.gauges(0)[G_WAITER_BYTES_NOW], u64{0});
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U16 IDs gathered from other shards while a part is held count against its budget\n");
}

// Lookups waiting on another shard's part each hold a gather on the asking
// shard: counted against its waiter budget, so their number is bounded there.
void test_index_outstanding_gathers() {
  const std::string dir = temp_dir();
  Engine::Config cfg = config(dir, 2);
  cfg.waiter_budget_bytes = 64 * 1024;
  Engine eng(cfg);
  eng.start();
  const ObjectID a1 = account_with(eng, "hot@x", 1);
  Probes p;
  Lookups l;
  Engine::debug_hold_wal(1, true);
  on_shard(eng, [&] { amount(p, a1, kOpDeposit, 1, opts()); }, 1);
  std::vector<u32> q;
  on_shard(eng, [&] {
    for (u32 k = 0; k < 4000; ++k) q.push_back(l.ask("hot@x"));
  });
  ::usleep(200 * 1000);
  u32 outstanding = 0;
  for (u32 i : q) outstanding += !l.answered(i);
  const u64 counted = eng.gauges(0)[G_WAITER_BYTES_NOW];
  if (outstanding == 0 || counted < u64{outstanding} * 32 || counted > cfg.waiter_budget_bytes) {
    std::fprintf(stderr, "%u lookups outstanding, %llu bytes counted on the asking shard\n", outstanding,
                 static_cast<unsigned long long>(counted));
    CHECK(false);
  }
  Engine::debug_hold_wal(1, false);
  p.wait_all();
  for (u32 i : q) {
    const Lookups::Ans x = l.at(i);
    CHECK((x.s == Status::OK && x.ids.size() == 1) || (x.s == Status::E_OVERLOADED && x.ids.empty()));
  }
  ::usleep(100 * 1000);
  for (u16 s = 0; s < 2; ++s) CHECK_EQ(eng.gauges(s)[G_WAITER_BYTES_NOW], u64{0});
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U18 lookups waiting on another shard are counted on the asking shard (%u held)\n", outstanding);
}

// Three shards: many matches on shard 1 (durable), one on shard 2 whose part
// waits. Shard 0 keeps shard 1's IDs until shard 2 answers, whether or not
// its own part waited first (own_first: shard 0's part waits too and is
// released before shard 2's).
void test_index_kept_ids(bool own_first, bool fence = false) {
  const std::string dir = temp_dir();
  Engine::Config cfg = config(dir, 3);
  cfg.waiter_budget_bytes = 4096;
  Engine eng(cfg);
  eng.start();
  const u32 n = 120;
  for (u32 k = 0; k < n; ++k) account_with(eng, "hot@x", 1);
  const ObjectID a0 = account_with(eng, "hot@x", 0);
  const ObjectID a2 = account_with(eng, "hot@x", 2);
  Probes p;
  Lookups l;
  Engine::debug_hold_wal(2, true);
  on_shard(eng, [&] { amount(p, a2, kOpDeposit, 1, opts()); }, 2);
  if (own_first) {
    Engine::debug_hold_wal(0, true);
    on_shard(eng, [&] { amount(p, a0, kOpDeposit, 1, opts()); });
  }
  std::vector<u32> q;
  for (u32 k = 0; k < 40; ++k) on_shard(eng, [&] { q.push_back(l.ask("hot@x", 100000)); });
  ::usleep(200 * 1000);
  if (own_first) {
    Engine::debug_hold_wal(0, false);
    ::usleep(200 * 1000);
  }
  const u64 kept = eng.gauges(0)[G_WAITER_BYTES_NOW];
  for (u32 i : q) {
    if (!l.answered(i)) continue;
    const Lookups::Ans x = l.at(i);
    CHECK(x.s == Status::E_OVERLOADED && x.ids.empty());
  }
  if (fence) {
    eng.withdraw();
    for (u32 i : q) {
      const Lookups::Ans x = l.at(i);
      CHECK(x.s != Status::OK && x.ids.empty());
    }
    ::usleep(100 * 1000);
    for (u16 s = 0; s < 3; ++s) CHECK_EQ(eng.gauges(s)[G_WAITER_BYTES_NOW], u64{0});
    Engine::debug_hold_wal(2, false);
    eng.stop();
    CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
    std::printf("U17c fencing answers kept lookups with no IDs and releases what they kept\n");
    return;
  }
  Engine::debug_hold_wal(2, false);
  p.wait_all();
  u64 held = 0;
  for (u32 i : q) {
    const Lookups::Ans x = l.at(i);
    if (x.s == Status::OK) {
      CHECK_EQ(x.ids.size(), std::size_t{n + 2});
      held += (n + 1) * sizeof(ObjectID);  // shard 1's and shard 0's, kept until shard 2 answered
    } else {
      CHECK(x.s == Status::E_OVERLOADED && x.ids.empty());
    }
  }
  if (held > cfg.waiter_budget_bytes || kept > cfg.waiter_budget_bytes || kept < held) {
    std::fprintf(stderr, "kept %llu bytes of IDs (gauge %llu), budget %llu\n", static_cast<unsigned long long>(held),
                 static_cast<unsigned long long>(kept), static_cast<unsigned long long>(cfg.waiter_budget_bytes));
    CHECK(false);
  }
  ::usleep(100 * 1000);
  for (u16 s = 0; s < 3; ++s) CHECK_EQ(eng.gauges(s)[G_WAITER_BYTES_NOW], u64{0});
  eng.stop();
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  std::printf("U17%s IDs kept for a lookup until its last part answers count against the budget\n",
              own_first ? "b" : "a");
}
}  // namespace

int main(int argc, char** argv) {
  register_type();
  register_other();
  const std::vector<std::pair<const char*, std::function<void()>>> tests = {
      {"U1", test_refusals_wait}, {"U2", test_existence}, {"U3", test_admission_before_lookup},
      {"U4", test_peer},          {"U5", test_tombstone_and_pre_state},
      {"U6", test_after_restart}, {"U7", test_type_and_followup_errors},
      {"U8", test_exchange_gate}, {"U9", test_forwarded},
      {"U10", test_fenced_waiters}, {"U11", test_index_lookups},
      {"U12", test_index_sequences},   {"U13", test_index_partial_failure},
      {"U14", test_index_withdrawn_server}, {"U15", test_index_held_bytes},
      {"U16", test_index_held_remote_bytes},
      {"U17a", [] { test_index_kept_ids(false); }}, {"U17b", [] { test_index_kept_ids(true); }},
      {"U17c", [] { test_index_kept_ids(false, true); }}, {"U18", test_index_outstanding_gathers},
  };
  for (const auto& [name, fn] : tests) {
    bool run = argc == 1;
    for (int k = 1; k < argc; ++k) run |= std::string(argv[k]) == name;
    if (run) fn();
  }
  return 0;
}
