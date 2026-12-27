// AFR-R-04 in process: a request overtakes an earlier one from the same shard to the same object.
// Usage: order_inproc DIR   (docs/AFR_REQUEST_ORDER_DESIGN.md section 2)
#include <sys/wait.h>

#include <chrono>
#include <cstring>
#include <filesystem>
#include <latch>
#include <string>
#include <thread>

#include "harness.h"
#include "snc/registry.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::test;

namespace {

// A register: Set replaces the whole value (at most 64 bytes), which is also its index key.
constexpr u32 kReg = 300, kRegIndex = 30;
enum : OpID { kRegCreate = 3001, kRegGet, kRegSet, kRegDelete };
struct Reg {
  u32 len;
  u32 pad;
  char v[64];
};
Reg* reg(OpCtx& c) { return reinterpret_cast<Reg*>(c.obj()->payload()); }

void register_type() {
  TypeDescriptor t;
  t.type_id = kReg;
  t.name = "Register";
  t.initial_size = t.max_size = sizeof(Reg);
  t.check = [](const u8* p, u32 n) { return n == sizeof(Reg) && reinterpret_cast<const Reg*>(p)->len <= 64; };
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
  op(kRegGet, "Register.get", OpKind::READ, 0, 64, [](OpCtx& c, ByteView) { c.set_result(reg(c)->v, reg(c)->len); });
  op(kRegSet, "Register.set", OpKind::MUTATE, 64, 0, [](OpCtx& c, ByteView a) {
    std::memset(reg(c)->v, 0, 64);
    std::memcpy(reg(c)->v, a.data, a.len);
    reg(c)->len = a.len;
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

Engine::Config config(const std::string& dir, bool batch, u16 shards = 2) {
  Engine::Config c;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  c.runtime.n_shards = shards;
  c.runtime.pin = false;
  c.expected_objects = 4096;
  c.data_dir = dir;
  c.init = true;
  c.batch_remote = batch;
  return c;
}

ObjectID make(Engine& eng, u16 owner = 1, u16 shards = 2) {
  for (;;) {
    const OneResult r = one(eng, owner, [](Completion c, void* x) { create(kReg, {}, {}, c, x); });
    CHECK_EQ(r.r.status, Status::OK);
    if (SlotMap::make_default(shards).owner_of(r.r.id) == owner) return r.r.id;
  }
}

std::string get(Engine& eng, ObjectID id) {
  const OneResult r = one(eng, 1, [&](Completion c, void* x) { execute(id, kRegGet, {}, {}, c, x); });
  CHECK_EQ(r.r.status, Status::OK);
  return std::string(r.bytes.begin(), r.bytes.end());
}

// `from` issues set(first) then set(second) in one task and both are answered OK (durable). The process is
// SIGKILLed, the space reopened, and the value read back.
void last_write(const std::string& dir, const char* name, u16 from, bool batch, const std::string& first,
                const std::string& second) {
  constexpr int kTrials = 100;
  struct Shared {
    ObjectID ids[kTrials];
    int acked;
  };
  auto* sh = static_cast<Shared*>(::mmap(nullptr, sizeof(Shared), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0));
  std::filesystem::remove_all(dir);
  const pid_t p = ::fork();
  if (p == 0) {
    Engine eng(config(dir, batch));
    eng.start();
    for (int i = 0; i < kTrials; ++i) {
      sh->ids[i] = make(eng);
      std::latch done(2);
      std::atomic<int> ok{0};
      struct X { std::latch* d; std::atomic<int>* ok; } x{&done, &ok};
      const Completion c = [](void* v, const ExecResult& r) {
        auto* y = static_cast<X*>(v);
        if (r.status == Status::OK && r.durable) ++*y->ok;
        y->d->count_down();
      };
      {
        const Engine::DataPlane dp = eng.data_plane();
        dp.submit(from, [&] {
          execute(sh->ids[i], kRegSet, view(first), {}, c, &x);
          execute(sh->ids[i], kRegSet, view(second), {}, c, &x);
        });
        done.wait();
      }
      sh->acked += ok == 2;
    }
    ::kill(::getpid(), SIGKILL);
  }
  int st = 0;
  ::waitpid(p, &st, 0);
  CHECK(WIFSIGNALED(st) && WTERMSIG(st) == SIGKILL);
  int lost = 0;
  {
    Engine eng(config(dir, batch));
    eng.start();
    for (const ObjectID& id : sh->ids) {
      const std::string v = get(eng, id);
      CHECK(v == first || v == second);
      lost += v == first;
    }
    eng.stop();
  }
  std::filesystem::remove_all(dir);
  std::printf("%-46s both acknowledged durable %d/%d; after SIGKILL and restart the FIRST value stands %d/%d\n", name,
              sh->acked, kTrials, lost, kTrials);
}

// set(key) then index_lookup(key) from one task: does the lookup find it?
void lookup_after(const char* name, bool batch) {
  Engine eng(config("", batch));
  eng.start();
  constexpr int kTrials = 100;
  int missed = 0;
  for (int i = 0; i < kTrials; ++i) {
    const ObjectID id = make(eng);
    const std::string key = "k" + std::to_string(i);
    std::latch done(2);
    struct X { std::latch* d; u32 n = 0; } x{&done};
    const Engine::DataPlane dp = eng.data_plane();
    dp.submit(0, [&] {
      execute(id, kRegSet, view(key), {}, [](void* v, const ExecResult& r) {
        CHECK_EQ(r.status, Status::OK);
        static_cast<X*>(v)->d->count_down();
      }, &x);
      index_lookup(kRegIndex, view(key), 10, [](void* v, Status s, const ObjectID*, u32 n) {
        CHECK_EQ(s, Status::OK);
        static_cast<X*>(v)->n = n;
        static_cast<X*>(v)->d->count_down();
      }, &x);
    });
    done.wait();
    missed += x.n == 0;
  }
  eng.stop();
  std::printf("%-46s lookup issued after the set misses it %d/%d\n", name, missed, kTrials);
}

// The path to shard 1 is full, so a batch flush is refused. Each refused deposit's completion issues `again`
// new deposits. Every deposit has its own amount (a power of two), so the balance names the ones that ran.
int refused_batch(int again) {
  Engine::Config c = config("", true);
  c.runtime.ring_slots = 64;
  c.runtime.overflow_limit = 16;
  Engine eng(c);
  eng.start();
  ObjectID acct;
  do {
    account::CreateArgs a{};
    a.email_len = a.name_len = 1;
    const OneResult r = one(eng, 1, [&](Completion cb, void* x) {
      create(account::kTypeId, ByteView(&a, sizeof(a)), {}, cb, x);
    });
    CHECK_EQ(r.r.status, Status::OK);
    acct = r.r.id;
  } while (SlotMap::make_default(2).owner_of(acct) != 1);

  struct Op { struct Run* run; int i; int answers = 0; Status st = Status::OK; };
  struct Run { ObjectID acct; int again; int n = 0; Op ops[60]; } run{acct, again};
  static void (*issue)(Run*);
  static Completion answered = [](void* v, const ExecResult& r) {
    auto* o = static_cast<Op*>(v);
    ++o->answers;
    o->st = r.status;
    if (r.status == Status::E_OVERLOADED && o->i < 4) {
      for (int k = 0; k < o->run->again; ++k) issue(o->run);
    }
  };
  issue = [](Run* q) {
    Op& o = q->ops[q->n];
    o.run = q;
    o.i = q->n++;
    account::AmountArgs a{i64{1} << o.i, 1};
    execute(q->acct, account::kOpDeposit, ByteView(&a, sizeof(a)), {}, answered, &o);
  };
  std::atomic<bool> release{false}, held{false}, sent{false};
  {
    const Engine::DataPlane dp = eng.data_plane();
    dp.submit(1, [&] {
      held = true;
      while (!release) std::this_thread::yield();
    });
    while (!held) std::this_thread::yield();
    dp.submit(0, [&] {
      ExecOptions direct;
      direct.expected_version = 1;
      for (int i = 0; i < 100; ++i) {  // more than the ring and its overflow hold
        execute(acct, account::kOpGetBalance, {}, direct, [](void*, const ExecResult&) {}, nullptr);
      }
      for (int i = 0; i < 4; ++i) issue(&run);
    });
    dp.submit(0, [&] { sent = true; });
    while (!sent) std::this_thread::yield();
    std::this_thread::sleep_for(std::chrono::milliseconds(100));
    release = true;
    std::this_thread::sleep_for(std::chrono::milliseconds(500));
  }
  int never = 0;
  for (int i = 0; i < run.n; ++i) never += run.ops[i].answers == 0;
  std::printf("refused flush, %d new request(s) per refusal: %d issued, %d never answered 500 ms after the ring drained\n",
              again, run.n, never);
  std::fflush(stdout);
  // 28 more fill the stranded batch to its 32, which sends it.
  const int before = run.n;
  one(eng, 0, [&](Completion cb, void* x) {
    for (int i = 0; i < 28; ++i) issue(&run);
    execute(ObjectID{}, account::kOpGetBalance, {}, {}, cb, x);
  });
  std::this_thread::sleep_for(std::chrono::milliseconds(200));
  const auto bal = one(eng, 1, [&](Completion cb, void* x) {
    execute(acct, account::kOpGetBalance, {}, {}, cb, x);
  }).as<account::BalanceResult>().balance_cents;
  never = 0;
  int refused_applied = 0;
  for (int i = 0; i < before; ++i) {
    const Op& o = run.ops[i];
    never += o.answers == 0;
    refused_applied += o.answers > 0 && o.st == Status::E_OVERLOADED && ((bal >> i) & 1);
  }
  std::printf("  after 28 more: %d of the first %d never answered, %d answered E_OVERLOADED but applied\n", never,
              before, refused_applied);
  std::fflush(stdout);
  ::_exit(0);  // stop() may wait for stranded requests
}

// Three shards: 0 issues, A (1) is healthy, B (2) stands still with a full ring until `release`.
std::atomic<u64> g_turn{0};

struct ThreeShards {
  Engine eng;
  ObjectID a, b;
  std::atomic<bool> release{false};

  static Engine::Config cfg(u32 overflow) {
    Engine::Config c = config("", true, 3);
    c.runtime.ring_slots = 64;
    c.runtime.overflow_limit = overflow;
    c.app_poll = [](void*, u16 shard) {
      if (shard == 0) ++g_turn;
      return false;
    };
    return c;
  }
  explicit ThreeShards(u32 overflow) : eng(cfg(overflow)) {
    eng.start();
    a = make(eng, 1, 3);
    b = make(eng, 2, 3);
    std::atomic<bool> held{false};
    const Engine::DataPlane dp = eng.data_plane();
    dp.submit(2, [&] {
      held = true;
      while (!release) std::this_thread::yield();
    });
    while (!held) std::this_thread::yield();
    on0([&] {
      ExecOptions direct;
      direct.expected_version = 1;
      for (int i = 0; i < 100; ++i) execute(b, kRegGet, {}, direct, [](void*, const ExecResult&) {}, nullptr);
    });
  }
  template <class F>
  void on0(F f) {
    std::atomic<bool> done{false};
    const Engine::DataPlane dp = eng.data_plane();
    dp.submit(0, [&] { f(); });
    dp.submit(0, [&] { done = true; });
    while (!done) std::this_thread::yield();
  }
};

void sleep_ms(int ms) { std::this_thread::sleep_for(std::chrono::milliseconds(ms)); }

// One request to A, one to B whose refusal issues a retry, or (`direct_too`) a retry and a direct request to B.
int retrying_neighbour(bool direct_too) {
  ThreeShards t(16);
  static ThreeShards* g;
  g = &t;
  static bool direct;
  direct = direct_too;
  static std::atomic<int> a_ok{0}, b_ok{0}, refusals{0}, same_turn{0};
  static u64 last_turn = 0;
  static Completion b_done = [](void*, const ExecResult& r) {
    if (r.status == Status::OK) {
      ++b_ok;
      return;
    }
    ++refusals;
    same_turn += last_turn == g_turn;
    last_turn = g_turn;
    execute(g->b, kRegSet, view("b"), {}, b_done, nullptr);
    if (direct) {
      ExecOptions o;
      o.expected_version = 1;
      execute(g->b, kRegGet, {}, o, [](void*, const ExecResult&) {}, nullptr);
    }
  };
  t.on0([&] {
    execute(t.a, kRegSet, view("a"), {}, [](void*, const ExecResult& r) { a_ok += r.status == Status::OK; }, nullptr);
    execute(t.b, kRegSet, view("b"), {}, b_done, nullptr);
  });
  sleep_ms(300);
  const int a_while_full = a_ok, n = refusals;
  t.release = true;
  sleep_ms(300);
  std::printf("  A answered while B is full: %s; B refused %s, %d of them a retry in the same turn; B answered after it drains: %s\n",
              a_while_full ? "yes" : "NO", n > 1 ? "repeatedly" : "once", same_turn.load(), b_ok ? "yes" : "NO");
  std::fflush(stdout);
  ::_exit(0);
}

// A request to B waits in its batch, then index_lookup(key). The refusal issues set(A, key), after the lookup.
// `drains`: B catches up during that completion, so the lookup's own query to B goes through.
int nested_write(bool drains) {
  ThreeShards t(drains ? 0 : 16);
  static ThreeShards* g;
  g = &t;
  static bool drain;
  drain = drains;
  static const std::string key = "a key longer than sixteen bytes";
  static std::atomic<int> refused{0}, status{-1}, found{0};
  t.on0([&] {
    execute(t.b, kRegSet, view("b"), {}, [](void*, const ExecResult& r) {
      if (r.status != Status::E_OVERLOADED) return;
      ++refused;
      if (drain) {
        g->release = true;
        sleep_ms(50);
      }
      execute(g->a, kRegSet, view(key), {}, [](void*, const ExecResult&) {}, nullptr);
    }, nullptr);
    index_lookup(kRegIndex, view(key), 10, [](void*, Status s, const ObjectID*, u32 n) {
      found = static_cast<int>(n);
      status = static_cast<int>(s);
    }, nullptr);
  });
  sleep_ms(100);
  t.release = true;
  sleep_ms(200);
  std::printf("  request to B refused: %d; lookup status %d, finds the write issued after it: %s\n", refused.load(),
              status.load(), found ? "YES" : "no");
  std::fflush(stdout);
  ::_exit(0);
}

void in_child(const char* name, int (*f)(bool), bool arg) {
  std::printf("%s\n", name);
  std::fflush(stdout);
  const pid_t p = ::fork();
  if (p == 0) ::_exit(f(arg));
  int st = 0;
  ::waitpid(p, &st, 0);
  if (WIFSIGNALED(st)) std::printf("  killed by signal %d\n", WTERMSIG(st));
}

}  // namespace

int main(int argc, char** argv) {
  CHECK(argc == 2);
  const std::string dir = std::string(argv[1]) + "/space";
  std::setvbuf(stdout, nullptr, _IOLBF, 0);
  account::register_type();
  register_type();
  const std::string small = "old", large = "new value, longer than sixteen bytes";
  last_write(dir, "small then large, from the other shard:", 0, true, small, large);
  last_write(dir, "control, batching off:", 0, false, small, large);
  last_write(dir, "control, from the owner shard:", 1, true, small, large);
  last_write(dir, "control, two small:", 0, true, small, "new");
  lookup_after("set then index lookup:", true);
  lookup_after("control, batching off:", false);
  for (int again : {0, 1, 2}) {
    std::fflush(stdout);
    const pid_t p = ::fork();
    if (p == 0) return refused_batch(again);
    int st = 0;
    ::waitpid(p, &st, 0);
    if (WIFSIGNALED(st)) std::printf("refused flush, %d new request(s) per refusal: killed by signal %d\n", again, WTERMSIG(st));
  }
  in_child("B full, its refusal retries:", retrying_neighbour, false);
  in_child("B full, its refusal retries and sends a direct request:", retrying_neighbour, true);
  in_child("write issued by a refusal during index_lookup, B stays full:", nested_write, false);
  in_child("write issued by a refusal during index_lookup, B drains meanwhile:", nested_write, true);
  return 0;
}
