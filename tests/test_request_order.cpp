// Requests between shards (docs/AFR_REQUEST_ORDER_DESIGN.md).
// R57: a batch refused by a full ring, whose completions issue new requests.
#include <chrono>
#include <cstdio>
#include <thread>

#include "harness.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::test;

namespace {

std::atomic<u64> g_turn{0};  // loop turns of shard 0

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
  FullRing() : eng(config()) {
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
      ExecOptions direct;
      direct.expected_version = 1;
      for (int i = 0; i < 100; ++i) execute(b, account::kOpGetBalance, {}, direct, [](void*, const ExecResult&) {}, nullptr);
    });
  }
  ~FullRing() { eng.stop(); }

  void release() { release_ = true; }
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
  static Engine::Config config() {
    Engine::Config c;
    c.lease_blocks = lease_blocks;
    c.lease_authority = kLeaseAuthority;
    c.runtime.n_shards = 3;
    c.runtime.pin = false;
    c.runtime.ring_slots = 64;
    c.runtime.overflow_limit = 16;
    c.expected_objects = 1024;
    c.app_poll = [](void*, u16 shard) {
      if (shard == 0) ++g_turn;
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

}  // namespace

int main() {
  std::setvbuf(stdout, nullptr, _IOLBF, 0);
  account::register_type();
  for (int again : {0, 1, 2}) refusal_issues(again);
  retry_does_not_block_others();
  std::printf("test_request_order: all passed\n");
  return 0;
}
