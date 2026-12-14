// U-7 lead: an index lookup reveals an undurable delete / key change (absence),
// while a direct read of the same object waits. Then a crash loses the delete.
#include <sys/wait.h>
#include <unistd.h>

#include <atomic>
#include <cstdio>
#include <cstring>
#include <functional>
#include <latch>
#include <string>
#include <vector>

#include "harness.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

static Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c;
  c.runtime.n_shards = 1;
  c.expected_objects = 1 << 12;
  c.data_dir = dir;
  c.init = init;
  c.wal_segment_bytes = 4u << 20;
  return c;
}

static void on_shard(Engine& eng, const std::function<void()>& fn) {
  std::latch l(1);
  eng.data_plane().submit(0, [&] {
    fn();
    l.count_down();
  });
  l.wait();
}

struct IdxOut {
  std::atomic<int> done{0};
  Status s;
  u32 n = 0;
};
static void idx_cb(void* ctx, Status s, const ObjectID*, u32 n) {
  auto* o = static_cast<IdxOut*>(ctx);
  o->s = s;
  o->n = n;
  o->done = 1;
}
struct Ans {
  std::atomic<int> done{0};
  ExecResult r;
};
static void ans_cb(void* ctx, const ExecResult& r) {
  auto* a = static_cast<Ans*>(ctx);
  a->r = r;
  a->done = 1;
}

static u32 lookup(Engine& eng, const char* email) {
  IdxOut o;
  on_shard(eng, [&] { index_lookup(kEmailIndex, ByteView(email, std::strlen(email)), 10, idx_cb, &o); });
  for (int i = 0; i < 2000 && !o.done; ++i) usleep(1000);
  CHECK(o.done);
  CHECK_EQ(o.s, Status::OK);
  return o.n;
}

int main(int argc, char** argv) {
  register_type();
  const bool keychange = argc > 1 && std::string(argv[1]) == "key";
  char tmpl[] = "/tmp/snc-idxrepro-XXXXXX";
  std::string dir = mkdtemp(tmpl);
  int pfd[2];
  CHECK_EQ(pipe(pfd), 0);
  pid_t pid = fork();
  if (pid == 0) {
    close(pfd[0]);
    Engine eng(config(dir, true));
    eng.start();
    OneResult c = one(eng, 0, [&](Completion cb, void* ctx) {
      CreateArgs a{};
      a.balance_cents = 0;
      a.created_ns = 1;
      a.email_len = 5;
      std::memcpy(a.email, "alice", 5);
      create(kTypeId, ByteView(&a, sizeof(a)), {}, cb, ctx);
    });
    CHECK_EQ(c.r.status, Status::OK);
    CHECK(c.r.durable);
    const ObjectID id = c.r.id;
    std::printf("created %s durable; index 'alice' -> %u\n", id.to_string().c_str(), lookup(eng, "alice"));
    Engine::debug_hold_wal(0, true);
    Ans del, rd;
    on_shard(eng, [&] {
      if (keychange) {
        SetEmailArgs s{};
        s.now_ns = 2;
        s.email_len = 3;
        std::memcpy(s.email, "bob", 3);
        execute(id, kOpSetEmail, ByteView(&s, sizeof(s)), {}, ans_cb, &del);
      } else {
        remove(id, {}, ans_cb, &del);
      }
    });
    usleep(100 * 1000);
    const u32 n = lookup(eng, "alice");
    on_shard(eng, [&] { execute(id, kOpGetBalance, {}, {}, ans_cb, &rd); });
    usleep(200 * 1000);
    std::printf("WAL held: %s answered=%d; index 'alice' -> %u (answered at once); direct read answered=%d\n",
                keychange ? "set_email(bob)" : "delete", del.done.load(), n, rd.done.load());
    if (keychange) std::printf("WAL held: index 'bob' -> %u\n", lookup(eng, "bob"));
    std::fflush(stdout);
    // Crash with the write never durable.
    if (write(pfd[1], &id, sizeof(id)) != sizeof(id)) _exit(3);
    _exit(0);
  }
  close(pfd[1]);
  ObjectID id;
  CHECK_EQ(read(pfd[0], &id, sizeof(id)), static_cast<ssize_t>(sizeof(id)));
  int st;
  waitpid(pid, &st, 0);
  Engine eng(config(dir, false));
  eng.start();
  OneResult r = one(eng, 0, [&](Completion cb, void* ctx) { execute(id, kOpGetBalance, {}, {}, cb, ctx); });
  std::printf("after crash+restart: read %s -> %s; index 'alice' -> %u\n", id.to_string().c_str(),
              status_name(r.r.status), lookup(eng, "alice"));
  eng.stop();
  std::system(("rm -rf " + dir).c_str());
  return 0;
}
