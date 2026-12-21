// AFR-R-34 M1 (docs/AFR_LEASE_REUSE.md): a create answer carries the new
// ObjectID only with status OK; every refusal, local or forwarded, and an
// in-doubt E_FENCED, carries the null ID.
#include <atomic>
#include <csignal>
#include <cstdlib>
#include <functional>
#include <latch>
#include <mutex>
#include <string>
#include <sys/prctl.h>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>

#include "harness.h"
#include "snc/slot_map.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {

constexpr u16 kShards = 4;

CreateArgs account_args(i64 balance) {
  CreateArgs a{};
  a.balance_cents = balance;
  a.created_ns = 1;
  a.email_len = 1;
  a.email[0] = 'e';
  a.name_len = 1;
  a.name[0] = 'n';
  return a;
}

ExecResult make(Engine& eng, u16 shard, u32 type, ByteView args) {
  return one(eng, shard, [&](Completion c, void* ctx) { create(type, args, {}, c, ctx); }).r;
}

u64 remote_ops(Engine& eng) {
  u64 n = 0;
  for (u16 s = 0; s < kShards; ++s) n += eng.stats(s).ops_remote;
  return n;
}
u64 served_ops(Engine& eng) {
  u64 n = 0;
  for (u16 s = 0; s < kShards; ++s) n += eng.stats(s).ops_served;
  return n;
}
u64 pending_refusals(Engine& eng) {
  u64 n = 0;
  for (u16 s = 0; s < kShards; ++s) n += eng.stats(s).refused_pending;
  return n;
}

void refusals() {
  Engine::Config c;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  c.runtime.n_shards = kShards;
  c.expected_objects = 4096;
  Engine eng(c);
  eng.start();
  const u8 junk[3] = {1, 2, 3};
  const CreateArgs negative = account_args(-1);
  for (u16 s = 0; s < kShards; ++s) {
    for (int i = 0; i < 16; ++i) {
      ExecResult r = make(eng, s, kTypeId, ByteView(junk, sizeof(junk)));
      CHECK_EQ(r.status, Status::E_BAD_ARGS);
      CHECK(r.id == ObjectID{});
      r = make(eng, s, 9999, ByteView(junk, sizeof(junk)));
      CHECK_EQ(r.status, Status::E_TYPE_MISMATCH);
      CHECK(r.id == ObjectID{});
      r = make(eng, s, kTypeId, ByteView(&negative, sizeof(negative)));
      CHECK_EQ(r.status, Status::E_APP);
      CHECK(r.id == ObjectID{});
    }
  }
  CHECK(remote_ops(eng) > 0);
  const CreateArgs good = account_args(1);
  ExecResult r = make(eng, 0, kTypeId, ByteView(&good, sizeof(good)));
  CHECK_EQ(r.status, Status::OK);
  CHECK(!(r.id == ObjectID{}));
  eng.stop();
}

// A burst of forwarded creates through rings of two slots: the full ring
// refuses some before they are sent (fail_pending).
void ring_full() {
  Engine::Config c;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  c.runtime.n_shards = kShards;
  c.runtime.ring_slots = 2;
  c.runtime.overflow_limit = 0;
  c.expected_objects = 8192;
  Engine eng(c);
  eng.start();
  const CreateArgs good = account_args(1);
  u64 ok = 0;
  std::atomic<u64> refused{0};
  run_all(
      eng, 256, [&](u16, u64, Completion d, void* ctx) { create(kTypeId, ByteView(&good, sizeof(good)), {}, d, ctx); },
      [&](u16, u64, const ExecResult& r) {
        if (r.status == Status::OK) {
          CHECK(!(r.id == ObjectID{}));
          return;
        }
        CHECK(r.id == ObjectID{});
        ++refused;
      });
  for (u16 s = 0; s < kShards; ++s) ok += eng.stats(s).refused_ring;
  CHECK(ok > 0);
  std::printf("ring_full: %llu refused, %llu by a full ring\n", (unsigned long long)refused.load(), (unsigned long long)ok);
  eng.stop();
}

// Creates waiting for a stopped sync standby, local and forwarded, then the
// primary is fenced: E_FENCED (in doubt) and the pending-budget refusals
// all carry the null ID. With `near`, every create is placed near one
// object, so all but its owner's are forwarded, and all end E_FENCED.
void fenced(bool near) {
  const u16 port = free_ports(20000, 32000, 1);
  char pt[] = "/tmp/snc-create-ids-p-XXXXXX", st[] = "/tmp/snc-create-ids-s-XXXXXX";
  const std::string pd = mkdtemp(pt), sd = mkdtemp(st);
  Uuid space{};  // the primary's, generated (N1)
  auto config = [&](const std::string& dir) {
    Engine::Config c;
    c.lease_blocks = snc::test::lease_blocks;
    c.lease_authority = snc::test::kLeaseAuthority;
    c.runtime.n_shards = kShards;
    c.expected_objects = 4096;
    c.data_dir = dir;
    c.init = true;
    c.init_uuid = space;
    c.wal_segment_bytes = 1u << 20;
    c.replica_port = port;
    return c;
  };
  {
    Engine e(config(pd));
    e.start();
    space = e.space_uuid();
    e.stop();
  }
  int ready[2];
  CHECK_EQ(::pipe(ready), 0);
  const pid_t standby = ::fork();
  CHECK(standby >= 0);
  if (standby == 0) {
    ::prctl(PR_SET_PDEATHSIG, SIGKILL);
    sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, SIGTERM);
    pthread_sigmask(SIG_BLOCK, &set, nullptr);
    Engine::Config c = config(sd);
    c.standby = true;
    c.standby_host = "127.0.0.1";
    Engine eng(c);
    eng.start();
    char b = 1;
    if (::write(ready[1], &b, 1) != 1) _exit(3);
    int sig = 0;
    sigwait(&set, &sig);
    eng.stop();
    _exit(0);
  }
  char b;
  CHECK_EQ(::read(ready[0], &b, 1), 1);
  Engine::Config c = config(pd);
  c.replica_host = "127.0.0.1";
  c.replica_sync = true;
  c.pending_budget = near ? 64 : 2;
  Engine eng(c);
  eng.start();
  const CreateArgs good = account_args(1);
  const ExecResult first = make(eng, 0, kTypeId, ByteView(&good, sizeof(good)));
  CHECK_EQ(first.status, Status::OK);
  CHECK_EQ(::kill(standby, SIGSTOP), 0);

  std::vector<ExecResult> results(kShards * 8);
  const u64 remote0 = remote_ops(eng), served0 = served_ops(eng), pending0 = pending_refusals(eng);
  std::thread t([&] {
    run_all(
        eng, 8,
        [&](u16, u64, Completion d, void* ctx) {
          if (near) create_near(first.id, kTypeId, ByteView(&good, sizeof(good)), {}, d, ctx);
          else create(kTypeId, ByteView(&good, sizeof(good)), {}, d, ctx);
        },
        [&](u16 s, u64 i, const ExecResult& r) { results[s * 8 + i] = r; });
  });
  std::this_thread::sleep_for(std::chrono::milliseconds(300));
  eng.withdraw();
  t.join();
  u32 fenced = 0, overloaded = 0;
  for (const ExecResult& r : results) {
    CHECK(r.status != Status::OK);
    CHECK(r.id == ObjectID{});
    fenced += r.status == Status::E_FENCED;
    overloaded += r.status == Status::E_OVERLOADED;
  }
  // Every E_OVERLOADED is the entry's pending budget; every forwarded create
  // reached its owner, so the rest, local and forwarded, ended E_FENCED.
  CHECK(fenced > 0);
  if (near) CHECK_EQ(remote_ops(eng) - remote0, u64{(kShards - 1) * 8});
  CHECK_EQ(u64{overloaded}, pending_refusals(eng) - pending0);
  CHECK_EQ(u64{fenced} + overloaded, results.size());
  CHECK(remote_ops(eng) > remote0);
  CHECK_EQ(served_ops(eng) - served0, remote_ops(eng) - remote0);
  eng.stop();
  CHECK_EQ(::kill(standby, SIGCONT), 0);
  CHECK_EQ(::kill(standby, SIGTERM), 0);
  int status = 0;
  CHECK_EQ(::waitpid(standby, &status, 0), standby);
  std::printf("fenced%s: %u E_FENCED, %u E_OVERLOADED of %zu creates\n", near ? " near" : "", fenced, overloaded, results.size());
  (void)!std::system(("rm -rf " + pd + " " + sd).c_str());
}

// A sequenced create applied, then resent while the follow-up gate is
// closed: the resend is answered from the session (replayed). Refused for
// waiter room (E_OVERLOADED), or held and then fenced (E_FENCED), it
// carries the null ID; so does the fenced original, and an original that
// becomes durable keeps its ID with OK.
struct Answers {
  std::mutex mu;
  std::vector<ExecResult> v;
  static void cb(void* p, const ExecResult& r) {
    auto* a = static_cast<Answers*>(p);
    std::lock_guard<std::mutex> g(a->mu);
    a->v.push_back(r);
  }
  std::size_t size() {
    std::lock_guard<std::mutex> g(mu);
    return v.size();
  }
};

void on_shard(Engine& eng, u16 s, const std::function<void()>& fn) {
  std::latch l(1);
  const Engine::DataPlane dp = eng.data_plane();
  CHECK(dp);
  dp.submit(s, [&] {
    fn();
    l.count_down();
  });
  l.wait();
}

void gate_replay(bool fence, bool near) {
  char t[] = "/tmp/snc-create-ids-g-XXXXXX";
  const std::string dir = mkdtemp(t);
  Engine::Config c;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  c.runtime.n_shards = 2;
  c.expected_objects = 1 << 16;
  c.data_dir = dir;
  c.init = true;
  c.wal_segment_bytes = 4u << 20;
  c.hold_emits = true;
  c.exchange_gate = false;
  if (!fence) c.waiter_budget_bytes = 1;
  Engine eng(c);
  eng.start();
  const CreateArgs good = account_args(1000000);
  std::vector<ObjectID> src;
  ObjectID dst{};
  const SlotMap map = SlotMap::make_default(2);
  while (src.size() < 40 || dst == ObjectID{}) {
    const ExecResult r = make(eng, static_cast<u16>(src.size() % 2), kTypeId, ByteView(&good, sizeof(good)));
    CHECK_EQ(r.status, Status::OK);
    if (map.owner_of(r.id) == 0) src.push_back(r.id);
    else dst = r.id;
  }
  ExecOptions seq;
  seq.client_id = 0xc0de;
  seq.seq = 1;
  seq.durability = Durability::APPLIED;
  Engine::debug_hold_wal(0, true);
  Answers orig;
  const auto send = [&](const ExecOptions& o, Answers* a) {
    if (near) create_near(src[0], kTypeId, ByteView(&good, sizeof(good)), o, &Answers::cb, a);
    else create(kTypeId, ByteView(&good, sizeof(good)), o, &Answers::cb, a);
  };
  on_shard(eng, 0, [&] { send(seq, &orig); });
  Answers xfers;
  // A create closes the follow-up gate; a create_near's resend is answered before it.
  for (u64 i = 0; !near && eng.stats(0).emits_in_flight <= 1024; ++i) {
    CHECK(i < 100000);
    on_shard(eng, 0, [&] {
      ExecOptions o;
      o.durability = Durability::APPLIED;
      TransferArgs a{dst, 1, 7};
      execute(src[1 + i % (src.size() - 1)], kOpTransfer, ByteView(&a, sizeof(a)), o, &Answers::cb, &xfers);
    });
  }
  Answers re;
  seq.durability = Durability::DURABLE;
  on_shard(eng, 0, [&] {
    for (int i = 0; i < 3; ++i) send(seq, &re);
  });
  if (fence) {
    CHECK_EQ(re.size(), 0u);
    eng.withdraw();
    for (int i = 0; i < 5000 && re.size() < 3; ++i) ::usleep(1000);
  }
  CHECK_EQ(re.size(), 3u);
  for (const ExecResult& r : re.v) {
    CHECK_EQ(r.status, fence ? Status::E_FENCED : Status::E_OVERLOADED);
    CHECK(r.replayed);
    CHECK(r.id == ObjectID{});
  }
  Engine::debug_hold_wal(0, false);
  for (int i = 0; i < 5000 && orig.size() < 1; ++i) ::usleep(1000);
  CHECK_EQ(orig.size(), 1u);
  CHECK_EQ(orig.v[0].status, fence ? Status::E_FENCED : Status::OK);
  CHECK_EQ(orig.v[0].id == ObjectID{}, fence);
  eng.stop();
  (void)!std::system(("rm -rf " + dir).c_str());
  std::printf("gate_replay: 3 resends of an applied %s, %s, null IDs\n",
              near ? "create_near" : "create behind the closed follow-up gate", fence ? "held then E_FENCED" : "refused E_OVERLOADED");
}

}  // namespace

int main() {
  register_type();
  refusals();
  ring_full();
  fenced(false);
  fenced(true);
  for (const bool near : {false, true}) {
    gate_replay(false, near);
    gate_replay(true, near);
  }
  std::printf("test_create_ids: ok\n");
  return 0;
}
