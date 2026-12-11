// AFR-R-34 M1 (docs/AFR_LEASE_REUSE.md): a create answer carries the new
// ObjectID only with status OK; every refusal, local or forwarded, and an
// in-doubt E_FENCED, carries the null ID.
#include <atomic>
#include <csignal>
#include <cstdlib>
#include <string>
#include <sys/prctl.h>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>

#include "harness.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {

constexpr u16 kShards = 4;
const Uuid kUuid = {7, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};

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

void refusals() {
  Engine::Config c;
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
// all carry the null ID.
void fenced() {
  const u16 port = free_ports(20000, 32000, 1);
  char pt[] = "/tmp/snc-create-ids-p-XXXXXX", st[] = "/tmp/snc-create-ids-s-XXXXXX";
  const std::string pd = mkdtemp(pt), sd = mkdtemp(st);
  auto config = [&](const std::string& dir) {
    Engine::Config c;
    c.runtime.n_shards = kShards;
    c.expected_objects = 4096;
    c.data_dir = dir;
    c.init = true;
    c.init_uuid = kUuid;
    c.wal_segment_bytes = 1u << 20;
    c.replica_port = port;
    return c;
  };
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
  c.pending_budget = 2;
  Engine eng(c);
  eng.start();
  const CreateArgs good = account_args(1);
  CHECK_EQ(make(eng, 0, kTypeId, ByteView(&good, sizeof(good))).status, Status::OK);
  CHECK_EQ(::kill(standby, SIGSTOP), 0);

  std::vector<ExecResult> results(kShards * 8);
  const u64 remote0 = remote_ops(eng);
  std::thread t([&] {
    run_all(
        eng, 8, [&](u16, u64, Completion d, void* ctx) { create(kTypeId, ByteView(&good, sizeof(good)), {}, d, ctx); },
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
  CHECK(fenced > 0);
  CHECK(overloaded > 0);
  CHECK(remote_ops(eng) > remote0);
  eng.stop();
  CHECK_EQ(::kill(standby, SIGCONT), 0);
  CHECK_EQ(::kill(standby, SIGTERM), 0);
  int status = 0;
  CHECK_EQ(::waitpid(standby, &status, 0), standby);
  std::printf("fenced: %u E_FENCED, %u E_OVERLOADED of %zu creates\n", fenced, overloaded, results.size());
  (void)!std::system(("rm -rf " + pd + " " + sd).c_str());
}

}  // namespace

int main() {
  register_type();
  refusals();
  ring_full();
  fenced();
  std::printf("test_create_ids: ok\n");
  return 0;
}
