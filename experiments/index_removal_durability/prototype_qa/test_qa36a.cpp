// QA r36: a seal (slot leaving this group) hides index entries without the
// lookup waiting for the seal to be durable; a crash undoes the seal.
#include <sys/wait.h>
#include <unistd.h>

#include <chrono>
#include <condition_variable>
#include <cstring>
#include <memory>
#include <mutex>
#include <string>
#include <thread>

#include "harness.h"
#include "snc/cluster.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {
constexpr u16 kShards = 2;

CreateArgs account_args(const char* email) {
  CreateArgs a{};
  a.balance_cents = 1000;
  a.created_ns = 1;
  a.email_len = static_cast<u8>(std::strlen(email));
  std::memcpy(a.email, email, a.email_len);
  a.name_len = 1;
  a.name[0] = 'n';
  return a;
}

Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c;
  c.runtime.n_shards = kShards;
  c.runtime.pin = false;
  c.data_dir = dir;
  c.init = init;
  ClusterGroup g;
  g.n_shards = kShards;
  g.members.push_back(ClusterMember{"127.0.0.1", 1, 0});
  c.cluster = {g, g};
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  c.group_id = 0;
  return c;
}

struct Ans {
  std::mutex mu;
  std::condition_variable cv;
  bool done = false;
  Status st = Status::OK;
  std::vector<ObjectID> ids;
};

// Returns false if not answered within ms.
bool timed_lookup(Engine& eng, u16 shard, const std::string& key, int ms, Status& st,
                  std::vector<ObjectID>& ids) {
  auto* a = new Ans;  // leaked if never answered
  auto* k = new std::string(key);
  eng.data_plane().submit(shard, [a, k] {
    index_lookup(kEmailIndex, ByteView(k->data(), static_cast<u32>(k->size())), 1000,
                 [](void* c, Status s, const ObjectID* p, u32 n) {
                   auto* x = static_cast<Ans*>(c);
                   std::lock_guard<std::mutex> g(x->mu);
                   x->ids.assign(p, p + n);
                   x->st = s;
                   x->done = true;
                   x->cv.notify_all();
                 },
                 a);
  });
  std::unique_lock<std::mutex> g(a->mu);
  if (!a->cv.wait_for(g, std::chrono::milliseconds(ms), [&] { return a->done; })) return false;
  st = a->st;
  ids = a->ids;
  return true;
}
}  // namespace

int main(int argc, char** argv) {
  account::register_type();
  const bool unseal = argc > 1 && std::string(argv[1]) == "unseal";
  char tmpl[] = "/tmp/snc-qa36a-XXXXXX";
  CHECK(::mkdtemp(tmpl) != nullptr);
  const std::string dir = tmpl;
  ClusterMap genesis = ClusterMap::make(config("", true).cluster);
  int pipefd[2];
  CHECK(::pipe(pipefd) == 0);
  pid_t pid = ::fork();
  if (pid == 0) {
    Engine eng(config(dir, true));
    eng.start();
    ObjectID x0;
    for (int tries = 0; tries < 64; ++tries) {
      CreateArgs a = account_args("x");
      OneResult r = one(eng, 0, [&](Completion d, void* ctx) { create(kTypeId, ByteView(&a, sizeof(a)), {}, d, ctx); });
      CHECK_EQ(r.r.status, Status::OK);
      if (genesis.group_of[slot_of(r.r.id)] == 0) { x0 = r.r.id; break; }
    }
    CHECK(x0 != ObjectID{});
    const u16 X = slot_of(x0);
    std::printf("child: slot X=%u owner shard %u, lookup before: %zu\n", X, eng.slot_owner(X),
                lookup(eng, 0, kEmailIndex, "x").size());
    SlotReport rep;
    if (unseal) {
      CHECK_EQ(eng.seal_slot(X, 0x10, 1, 2, rep), Status::OK);  // durable seal
      std::printf("child: sealed durably, lookup: %zu\n", lookup(eng, 0, kEmailIndex, "x").size());
    }
    for (u16 s = 0; s < kShards; ++s) Engine::debug_hold_wal(s, true);
    Status ss = unseal ? eng.unseal_slot(X, 0x10, rep, 0.3) : eng.seal_slot(X, 0x10, 1, 2, rep, 0.3);
    std::printf("child: %s returned %s (record durable=%d phase=%u)\n", unseal ? "unseal" : "seal",
                status_name(ss), rep.durable, rep.phase);
    for (u16 s = 0; s < kShards; ++s) {
      Status st;
      std::vector<ObjectID> ids;
      bool ans = timed_lookup(eng, s, "x", 500, st, ids);
      std::printf("child: lookup from shard %u while undurable: answered=%d status=%s ids=%zu\n", s, ans,
                  ans ? status_name(st) : "-", ids.size());
    }
    std::fflush(stdout);
    ::_exit(0);  // crash: the held WAL is never written
  }
  int wst = 0;
  ::waitpid(pid, &wst, 0);
  {
    Engine eng(config(dir, false));
    eng.start();
    std::printf("after crash+restart: lookup x -> %zu entries\n", lookup(eng, 0, kEmailIndex, "x").size());
    eng.stop();
  }
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  return 0;
}
