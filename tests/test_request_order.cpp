// Requests between shards (docs/AFR_REQUEST_ORDER_DESIGN.md).
// R57: a batch refused by a full ring, whose completions issue new requests.
// R04: requests from one caller to one shard run in the order they were issued.
#include <chrono>
#include <cstdio>
#include <limits>
#include <random>
#include <thread>

#include "harness.h"
#include "snc/net.h"
#include "snc/registry.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::test;

namespace {

std::atomic<u64> g_turn{0};    // loop turns of shard 0
std::atomic<u64> g_turn_b{0};  // and of shard 2

template <class F>
void wait_for(F f) {
  const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(60);
  while (!f()) {
    CHECK(std::chrono::steady_clock::now() < end);
    std::this_thread::yield();
  }
}

// Shard 0 issues, shard 1 is healthy, shard 2 stands still with a full ring until release().
class FullRing {
 public:
  explicit FullRing(u32 overflow = 16) : eng(config(overflow)) {
    eng.start();
    a = make(1);
    b = make(2);
    std::atomic<bool> held{false};
    const Engine::DataPlane dp = eng.data_plane();
    dp.submit(2, [&] {
      held = true;
      while (!release_) std::this_thread::yield();
    });
    wait_for([&] { return held.load(); });
    on0([this] {
      for (int i = 0; i < 100; ++i) read_direct();
    });
  }
  ~FullRing() {
    // stop() can hang while a shard still waits for another shard's answer.
    wait_for([this] { return unanswered_ == 0; });
    eng.stop();
  }

  void release() { release_ = true; }
  // On shard 0: a request to the full shard that is never batched.
  void read_direct() {
    ExecOptions direct;
    direct.expected_version = 1;
    ++unanswered_;
    execute(b, account::kOpGetBalance, {}, direct,
            [](void* v, const ExecResult&) { --static_cast<FullRing*>(v)->unanswered_; }, this);
  }
  void on0(const std::function<void()>& f) {
    std::latch done(1);
    const Engine::DataPlane dp = eng.data_plane();
    dp.submit(0, [&] {
      f();
      done.count_down();
    });
    done.wait();
  }
  i64 balance(ObjectID id, u16 shard) {
    return one(eng, shard, [&](Completion c, void* x) { execute(id, account::kOpGetBalance, {}, {}, c, x); })
        .as<account::BalanceResult>()
        .balance_cents;
  }

  Engine eng;
  ObjectID a, b;

 private:
  static Engine::Config config(u32 overflow) {
    Engine::Config c;
    c.lease_blocks = lease_blocks;
    c.lease_authority = kLeaseAuthority;
    c.runtime.n_shards = 3;
    c.runtime.pin = false;
    c.runtime.ring_slots = 64;
    c.runtime.overflow_limit = overflow;
    c.expected_objects = 1024;
    c.mint_local = true;
    c.app_poll = [](void*, u16 shard) {
      if (shard == 0) ++g_turn;
      if (shard == 2) ++g_turn_b;
      return false;
    };
    return c;
  }
  ObjectID make(u16 owner) {
    account::CreateArgs args{};
    args.email_len = args.name_len = 1;
    for (;;) {
      const OneResult r = one(eng, owner, [&](Completion c, void* x) {
        create(account::kTypeId, ByteView(&args, sizeof(args)), {}, c, x);
      });
      CHECK_EQ(r.r.status, Status::OK);
      if (SlotMap::make_default(3).owner_of(r.r.id) == owner) return r.r.id;
    }
  }

  std::atomic<bool> release_{false};
  std::atomic<int> unanswered_{0};
};

void deposit(ObjectID id, i64 cents, Completion c, void* ctx) {
  const account::AmountArgs args{cents, 1};
  execute(id, account::kOpDeposit, ByteView(&args, sizeof(args)), {}, c, ctx);
}

// Four deposits are refused and each refusal issues `again` more. Every deposit has its own power of two, so the
// balance names the ones that ran.
void refusal_issues(int again) {
  struct Run;
  struct Op {
    Run* run;
    int i;
    int answers = 0;
    Status st = Status::OK;
  };
  struct Run {
    ObjectID b;
    int again;
    int n = 0;
    std::atomic<int> answered{0};
    Op ops[12];
    void issue() {
      Op& o = ops[n];
      o.run = this;
      o.i = n++;
      deposit(b, i64{1} << o.i, done, &o);
    }
    static void done(void* v, const ExecResult& r) {
      auto* o = static_cast<Op*>(v);
      ++o->answers;
      o->st = r.status;
      if (o->i < 4) {
        CHECK_EQ(r.status, Status::E_OVERLOADED);
        for (int k = 0; k < o->run->again; ++k) o->run->issue();
      }
      ++o->run->answered;
    }
  };
  FullRing t;
  Run run{t.b, again};
  t.on0([&] {
    for (int i = 0; i < 4; ++i) run.issue();
  });
  wait_for([&] { return run.answered >= 4; });
  t.release();
  const int total = 4 + 4 * again;
  wait_for([&] { return run.answered == total; });
  const i64 balance = t.balance(t.b, 2);
  t.on0([&] {
    CHECK_EQ(run.n, total);
    i64 ran = 0;
    for (int i = 0; i < total; ++i) {
      CHECK_EQ(run.ops[i].answers, 1);
      if (run.ops[i].st == Status::OK) ran |= i64{1} << i;
    }
    CHECK_EQ(balance, ran);
  });
  std::printf("R57 %d new request(s) per refusal: all %d answered once, refused ones did not run\n", again, total);
}

// A refusal that retries forever must not hold back the other shard's batch, and retries once per turn.
void retry_does_not_block_others() {
  struct Run {
    ObjectID b;
    std::atomic<int> refused{0}, ok{0}, a_ok{0};
    u64 last_turn = 0;
    static void done(void* v, const ExecResult& r) {
      auto* q = static_cast<Run*>(v);
      if (r.status == Status::OK) {
        ++q->ok;
        return;
      }
      CHECK_EQ(r.status, Status::E_OVERLOADED);
      CHECK(g_turn > q->last_turn);
      q->last_turn = g_turn;
      ++q->refused;
      deposit(q->b, 1, done, q);
    }
  };
  FullRing t;
  Run run;
  run.b = t.b;
  t.on0([&] {
    deposit(t.a, 1, [](void* v, const ExecResult& r) {
      CHECK_EQ(r.status, Status::OK);
      ++static_cast<Run*>(v)->a_ok;
    }, &run);
    deposit(t.b, 1, Run::done, &run);
  });
  wait_for([&] { return run.a_ok == 1 && run.refused >= 100; });
  CHECK_EQ(run.ok.load(), 0);
  t.release();
  wait_for([&] { return run.ok == 1; });
  CHECK_EQ(t.balance(t.b, 2), 1);
  std::printf("R57 a full shard's retries: the other shard's request was answered, one retry per turn\n");
}

// A register: set replaces the value, which is also its index key.
constexpr u32 kReg = 300, kRegIndex = 30;
enum : OpID { kRegCreate = 3001, kRegGet, kRegSet, kRegDelete, kRegNote };
std::vector<u32> g_ran;  // the numbers kRegNote ran with, in order (on the owner shard)
struct Reg {
  u32 len;
  char v[60];
};
Reg* reg(OpCtx& c) { return reinterpret_cast<Reg*>(c.obj()->payload()); }

void register_reg() {
  TypeDescriptor t;
  t.type_id = kReg;
  t.name = "Register";
  t.initial_size = t.max_size = sizeof(Reg);
  t.check = [](const u8* p, u32 n) { return n == sizeof(Reg) && reinterpret_cast<const Reg*>(p)->len <= 60; };
  t.create_op = kRegCreate;
  t.delete_op = kRegDelete;
  registry().add_type(t);
  auto op = [](OpID id, const char* name, OpKind k, u32 args, u32 result, void (*apply)(OpCtx&, ByteView)) {
    OpDescriptor d;
    d.op_id = id;
    d.type_id = kReg;
    d.name = name;
    d.kind = k;
    d.max_args = args;
    d.max_result = result;
    d.validate = [](OpCtx&, const ObjectHeader&, ByteView) { return Status::OK; };
    d.apply = apply;
    registry().add_op(d);
  };
  op(kRegCreate, "Register.create", OpKind::CREATE, 0, 0, [](OpCtx&, ByteView) {});
  op(kRegGet, "Register.get", OpKind::READ, 0, 60, [](OpCtx& c, ByteView) { c.set_result(reg(c)->v, reg(c)->len); });
  op(kRegSet, "Register.set", OpKind::MUTATE, 60, 0, [](OpCtx& c, ByteView a) {
    std::memset(reg(c)->v, 0, sizeof(reg(c)->v));
    std::memcpy(reg(c)->v, a.data, a.len);
    reg(c)->len = a.len;
  });
  op(kRegNote, "Register.note", OpKind::MUTATE, 60, 0, [](OpCtx&, ByteView a) {
    u32 n;
    std::memcpy(&n, a.data, sizeof(n));
    g_ran.push_back(n);
  });
  op(kRegDelete, "Register.delete", OpKind::DELETE, 0, 0, nullptr);
  IndexDescriptor i;
  i.index_id = kRegIndex;
  i.type_id = kReg;
  i.name = "Register.value";
  i.extract = [](const u8* p, u32, u8* out) {
    const auto* r = reinterpret_cast<const Reg*>(p);
    std::memcpy(out, r->v, r->len);
    return r->len;
  };
  registry().add_index(i);
}

ByteView view(const std::string& s) { return ByteView(s.data(), static_cast<u32>(s.size())); }

ObjectID make_reg(Engine& eng, u16 owner) {
  for (;;) {
    const OneResult r = one(eng, owner, [](Completion c, void* x) { create(kReg, {}, {}, c, x); });
    CHECK_EQ(r.r.status, Status::OK);
    if (SlotMap::make_default(eng.shard_count()).owner_of(r.r.id) == owner) return r.r.id;
  }
}

std::string reg_value(Engine& eng, u16 shard, ObjectID id) {
  const OneResult r = one(eng, shard, [&](Completion c, void* x) { execute(id, kRegGet, {}, {}, c, x); });
  CHECK_EQ(r.r.status, Status::OK);
  return std::string(r.bytes.begin(), r.bytes.end());
}

struct Answer {
  std::latch* done;
  Status st = Status::OK;
  u32 found = 0;
  static void exec(void* v, const ExecResult& r) {
    auto* a = static_cast<Answer*>(v);
    a->st = r.status;
    a->done->count_down();
  }
  static void index(void* v, Status s, const ObjectID*, u32 n) {
    auto* a = static_cast<Answer*>(v);
    a->st = s;
    a->found = n;
    a->done->count_down();
  }
};

// A small request, then one that is never batched, issued in one task on the other shard.
void direct_after_batched() {
  Engine::Config c;
  c.lease_blocks = lease_blocks;
  c.lease_authority = kLeaseAuthority;
  c.runtime.n_shards = 2;
  c.runtime.pin = false;
  c.expected_objects = 1024;
  Engine eng(c);
  eng.start();
  const std::string small = "old", large = "new value, longer than sixteen bytes";
  for (int i = 0; i < 20; ++i) {
    const std::string key = "k" + std::to_string(i);
    const ObjectID a = make_reg(eng, 1), b = make_reg(eng, 1), d = make_reg(eng, 1);
    std::latch done(6);
    Answer r[6] = {{&done}, {&done}, {&done}, {&done}, {&done}, {&done}};
    const Engine::DataPlane dp = eng.data_plane();
    dp.submit(0, [&] {
      execute(a, kRegSet, view(small), {}, Answer::exec, &r[0]);
      execute(a, kRegSet, view(large), {}, Answer::exec, &r[1]);
      ExecOptions second;
      second.expected_version = 2;
      execute(b, kRegSet, view(small), {}, Answer::exec, &r[2]);
      execute(b, kRegSet, view("cas"), second, Answer::exec, &r[3]);
      execute(d, kRegSet, view(key), {}, Answer::exec, &r[4]);
      index_lookup(kRegIndex, view(key), 10, Answer::index, &r[5]);
    });
    done.wait();
    for (const Answer& x : r) CHECK_EQ(x.st, Status::OK);
    CHECK(reg_value(eng, 1, a) == large);
    CHECK(reg_value(eng, 1, b) == "cas");
    CHECK_EQ(r[5].found, 1u);
  }

  // Any mix of sizes and conditions, over several objects of the shard, runs in the order of issue.
  constexpr u32 kNotes = 2000;
  ObjectID ids[5];
  for (ObjectID& id : ids) id = make_reg(eng, 1);
  std::minstd_rand rng(1);
  for (u32 at = 0; at < kNotes; at += 100) {  // 100 at a time: the ring must not refuse any
    std::latch noted(100);
    std::vector<Answer> notes(100, Answer{&noted});
    const Engine::DataPlane dp = eng.data_plane();
    dp.submit(0, [&] {
      static u64 version[5] = {1, 1, 1, 1, 1};
      for (u32 i = at; i < at + 100; ++i) {
        char args[60] = {};
        std::memcpy(args, &i, sizeof(i));
        const u32 k = rng() % 5;
        ExecOptions o;
        if (rng() % 4 == 0) o.expected_version = version[k];
        ++version[k];
        execute(ids[k], kRegNote, ByteView(args, rng() % 4 == 0 ? 60 : 4 + rng() % 13), o, Answer::exec, &notes[i - at]);
      }
    });
    noted.wait();
    for (const Answer& x : notes) CHECK_EQ(x.st, Status::OK);
  }
  eng.stop();
  CHECK_EQ(g_ran.size(), kNotes);
  for (u32 i = 0; i < kNotes; ++i) CHECK_EQ(g_ran[i], i);
  std::printf("R04 in process: large write, version condition and index lookup each see the small write before them; "
              "%u mixed requests ran in order\n", kNotes);
}

// The same over TCP: two requests in one write to the port of a shard that does not own the object.
void pipelined_to_another_shard(u16 port) {
  net::NetServer::Config nc;
  nc.base_port = port;
  net::NetServer server(nc, 2);
  Engine::Config c;
  c.lease_blocks = lease_blocks;
  c.lease_authority = kLeaseAuthority;
  c.runtime.n_shards = 2;
  c.runtime.pin = false;
  c.expected_objects = 4096;
  c.mint_local = true;
  c.app_poll = net::NetServer::poll_hook;
  c.app_user = &server;
  Engine eng(c);
  eng.start();
  net::Client cl;
  CHECK(cl.connect("127.0.0.1", port));
  auto answers = [&](u64 n) {
    std::vector<Status> st(n + 1);
    struct X { std::vector<Status>* st; u64 left; ObjectID id; } x{&st, n, {}};
    while (x.left != 0) {
      cl.poll([](void* v, const wire::RespHeader& h, ByteView) {
        auto* y = static_cast<X*>(v);
        (*y->st)[h.req_id] = static_cast<Status>(h.status);
        y->id = h.id;
        --y->left;
      }, &x, 100);
    }
    return std::pair(st, x.id);
  };
  auto send = [&](u16 shard, wire::Kind kind, u32 op, ObjectID target, u64 req, ByteView args) {
    wire::ReqHeader q{};
    q.kind = kind;
    q.op = op;
    q.req_id = req;
    q.target = target;
    cl.send(shard, q, args);
  };
  auto account = [&](i64 balance) {  // owned by shard 1
    account::CreateArgs a{};
    a.balance_cents = balance;
    a.email_len = a.name_len = 1;
    send(1, wire::Kind::CREATE, account::kTypeId, {}, 1, ByteView(&a, sizeof(a)));
    const auto [st, id] = answers(1);
    CHECK_EQ(st[1], Status::OK);
    CHECK_EQ(cl.owner_of(id), 1);
    return id;
  };
  const account::AmountArgs hundred{100, 1};
  const ByteView amount(&hundred, sizeof(hundred));
  auto pair = [&](u32 op, ObjectID first, wire::Kind kind, u32 op2, ObjectID second, ByteView args) {
    send(0, wire::Kind::EXEC, op, first, 1, amount);
    send(0, kind, op2, second, 2, args);
    const auto st = answers(2).first;
    CHECK_EQ(st[1], Status::OK);
    return st[2];
  };
  for (int i = 0; i < 20; ++i) {
    const ObjectID poor = account(0), full = account(100), idle = account(0), to = account(0);
    const ObjectID rich = account(std::numeric_limits<i64>::max()), from = account(100);
    account::TransferArgs t{to, 100, 1};
    CHECK_EQ(pair(account::kOpDeposit, poor, wire::Kind::EXEC, account::kOpTransfer, poor, ByteView(&t, sizeof(t))),
             Status::OK);
    CHECK_EQ(pair(account::kOpWithdraw, full, wire::Kind::DELETE, 0, full, {}), Status::OK);
    CHECK_EQ(pair(account::kOpDeposit, idle, wire::Kind::DELETE, 0, idle, {}), Status::E_APP);
    t.to = rich;  // the transfer changes `rich` too, so room must be made there first
    CHECK_EQ(pair(account::kOpWithdraw, rich, wire::Kind::EXEC, account::kOpTransfer, from, ByteView(&t, sizeof(t))),
             Status::OK);
  }
  eng.stop();
  std::printf("R04 over TCP: transfer and delete see the deposit or withdrawal pipelined before them\n");
}

// A refusal that issues a small and a direct request to the same full shard must not recurse.
void refusal_issues_direct() {
  struct Run {
    FullRing* t;
    std::atomic<int> refused{0}, ok{0};
    int depth = 0;
    static void done(void* v, const ExecResult& r) {
      auto* q = static_cast<Run*>(v);
      if (r.status == Status::OK) {
        ++q->ok;
        return;
      }
      CHECK_EQ(q->depth, 0);
      ++q->depth;
      ++q->refused;
      deposit(q->t->b, 1, done, q);
      q->t->read_direct();
      --q->depth;
    }
  };
  FullRing t;
  Run run;
  run.t = &t;
  t.on0([&] { deposit(t.b, 1, Run::done, &run); });
  wait_for([&] { return run.refused >= 100; });
  t.release();
  wait_for([&] { return run.ok == 1; });
  CHECK_EQ(t.balance(t.b, 2), 1);
  std::printf("R04 a refusal that issues a small and a direct request does not recurse\n");
}

// A refused request to the full shard, then a lookup of `key`. The refusal writes `key` on the healthy shard: that is
// issued after the lookup, so it goes out after the lookup's queries. `drained`: the full shard has room again by the
// time of the lookup, which is then answered OK and must not find the write.
void lookup_before_refusal_writes(bool drained) {
  const std::string key = "a key longer than sixteen bytes";
  struct Run {
    ObjectID a;
    const std::string* key;
    bool looked_up = false;
    std::atomic<int> refused{0};
    std::latch done{2};
    Answer write{&done}, lookup{&done};
    static void refusal(void* v, const ExecResult& r) {
      auto* q = static_cast<Run*>(v);
      CHECK_EQ(r.status, Status::E_OVERLOADED);
      CHECK(q->looked_up);
      if (q->refused++ == 0) execute(q->a, kRegSet, view(*q->key), {}, Answer::exec, &q->write);
    }
  };
  FullRing t(drained ? 0 : 16);
  Run run;
  run.a = make_reg(t.eng, 1);
  run.key = &key;
  t.on0([&] {
    const int n = drained ? 32 : 1;  // a full batch is sent, and refused, at once
    for (int i = 0; i < n; ++i) deposit(t.b, 1, Run::refusal, &run);
    if (drained) {
      t.release();
      const u64 turn = g_turn_b;
      wait_for([&] { return g_turn_b >= turn + 3; });
    }
    index_lookup(kRegIndex, view(key), 10, Answer::index, &run.lookup);
    run.looked_up = true;
  });
  wait_for([&] { return run.refused == (drained ? 32 : 1); });
  t.release();
  run.done.wait();
  CHECK_EQ(run.lookup.st, drained ? Status::OK : Status::E_OVERLOADED);
  CHECK_EQ(run.lookup.found, 0u);
  CHECK_EQ(run.write.st, Status::OK);
  CHECK(reg_value(t.eng, 1, run.a) == key);
  std::printf("R04 lookup %s: a refusal's write goes out after it and is applied\n",
              drained ? "answered OK without the write" : "refused by the full shard");
}

}  // namespace

int main() {
  std::setvbuf(stdout, nullptr, _IOLBF, 0);
  account::register_type();
  register_reg();
  for (int again : {0, 1, 2}) refusal_issues(again);
  retry_does_not_block_others();
  direct_after_batched();
  pipelined_to_another_shard(free_ports(26000, 28000, 2));
  refusal_issues_direct();
  for (bool drained : {false, true}) lookup_before_refusal_writes(drained);
  std::printf("test_request_order: all passed\n");
  return 0;
}
