// AFR-R-36: an index lookup never answers from a change a crash can undo.
// A child process builds a durable base, holds every shard's WAL, makes one
// change, asks lookups from every shard and exits without writing the held
// records (the crash). The parent restarts on the directory: every lookup the
// child got an OK answer to must match the recovered index, and the quiet key
// must have answered.
//
//   deposit, create, delete, rekey (A to B), aba (A to B to A), recreate
//   (delete then create under one key): two shards, no cluster
//   seal, unseal: a slot of group 0 sealed (or unsealed) undurably
//   delete-clears, delete-rekeys: a type whose delete op clears or rewrites
//   the indexed key in its apply
#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

#include "harness.h"
#include "snc/cluster.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {

constexpr u16 kShards = 2;
constexpr u32 kQType = 0x7800, kQIndex = 0x51;
constexpr OpID kQCreate = 0x7801, kQDelete = 0x7802;
u32 g_index = kEmailIndex;
int g_delete_mode = 0;  // 1: the delete op clears the key, 2: rewrites it

struct QV1 {
  u8 len;
  char key[31];
};
Status q_ok(OpCtx&, const ObjectHeader&, ByteView) { return Status::OK; }
void q_create(OpCtx& c, ByteView a) { std::memcpy(c.obj()->payload(), a.data, sizeof(QV1)); }
void q_delete(OpCtx& c, ByteView) {
  auto* v = reinterpret_cast<QV1*>(c.obj()->payload());
  if (g_delete_mode == 1) v->len = 0;
  if (g_delete_mode == 2) v->len = static_cast<u8>(std::snprintf(v->key, sizeof(v->key), "gone@x"));
}
u32 q_extract(const u8* p, u32, u8* out) {
  auto* v = reinterpret_cast<const QV1*>(p);
  std::memcpy(out, v->key, v->len);
  return v->len;
}
void register_q() {
  Registry& r = registry();
  TypeDescriptor t;
  t.type_id = kQType;
  t.name = "Q";
  t.initial_size = sizeof(QV1);
  t.max_size = sizeof(QV1);
  t.create_op = kQCreate;
  t.delete_op = kQDelete;
  r.add_type(t);
  OpDescriptor c;
  c.op_id = kQCreate, c.type_id = kQType, c.name = "Q.create", c.kind = OpKind::CREATE;
  c.max_args = sizeof(QV1), c.validate = q_ok, c.apply = q_create;
  r.add_op(c);
  OpDescriptor d;
  d.op_id = kQDelete, d.type_id = kQType, d.name = "Q.delete", d.kind = OpKind::DELETE;
  d.validate = q_ok, d.apply = q_delete;
  r.add_op(d);
  IndexDescriptor i;
  i.index_id = kQIndex, i.type_id = kQType, i.name = "Q.key", i.extract = q_extract;
  r.add_index(i);
}
const std::vector<std::string> kKeys = {"alice@x", "bob@x", "quiet@x"};

Engine::Config config(const std::string& dir, bool init, bool cluster) {
  Engine::Config c;
  c.runtime.n_shards = kShards;
  c.runtime.pin = false;
  c.expected_objects = 1 << 12;
  c.data_dir = dir;
  c.init = init;
  c.wal_segment_bytes = 4u << 20;
  if (cluster) {
    ClusterGroup g;
    g.n_shards = kShards;
    g.members.push_back(ClusterMember{"127.0.0.1", 1, 0});
    c.cluster = {g, g};
    c.lease_blocks = lease_blocks;
    c.lease_authority = kLeaseAuthority;
    c.group_id = 0;
  }
  return c;
}

CreateArgs args(const std::string& email) {
  CreateArgs a{};
  a.balance_cents = 0;
  a.created_ns = 1;
  a.name_len = 1;
  a.name[0] = 'n';
  a.email_len = static_cast<u8>(email.size());
  std::memcpy(a.email, email.data(), email.size());
  return a;
}

// A durable account in a slot group 0 serves (every slot without a cluster),
// avoiding `avoid_slot`.
ObjectID make(Engine& eng, const std::string& email, const ClusterMap* map, int avoid_slot = -1) {
  if (g_index == kQIndex) {
    QV1 v{};
    v.len = static_cast<u8>(email.size());
    std::memcpy(v.key, email.data(), email.size());
    OneResult r = one(eng, 0, [&](Completion d, void* ctx) { create(kQType, ByteView(&v, sizeof(v)), {}, d, ctx); });
    CHECK_EQ(r.r.status, Status::OK);
    return r.r.id;
  }
  for (int k = 0; k < 256; ++k) {
    CreateArgs a = args(email);
    OneResult r = one(eng, 0, [&](Completion d, void* ctx) { create(kTypeId, ByteView(&a, sizeof(a)), {}, d, ctx); });
    CHECK_EQ(r.r.status, Status::OK);
    const u16 s = slot_of(r.r.id);
    if ((map == nullptr || map->group_of[s] == 0) && s != avoid_slot) return r.r.id;
    OneResult d = one(eng, 0, [&](Completion cb, void* ctx) { remove(r.r.id, {}, cb, ctx); });
    CHECK_EQ(d.r.status, Status::OK);
  }
  CHECK(false);
  return {};
}

// Fire-and-forget on a shard; the answer, if any, is never waited for.
void submit_op(Engine& eng, u16 shard, std::function<void(Completion, void*)> issue) {
  eng.data_plane().submit(shard, [issue] {
    issue([](void*, const ExecResult& r) { if (r.status != Status::OK) std::fprintf(stderr, "op refused: %s\n", status_name(r.status)); }, nullptr);
  });
}

struct Ans {
  std::mutex mu;
  std::condition_variable cv;
  bool done = false;
  Status st = Status::OK;
  std::vector<ObjectID> ids;
};

std::shared_ptr<Ans> ask(Engine& eng, u16 shard, const std::string& key) {
  auto a = std::make_shared<Ans>();
  auto* keep = new std::shared_ptr<Ans>(a);  // released by the answer, leaked if none comes
  eng.data_plane().submit(shard, [keep, key] {
    index_lookup(g_index, ByteView(key.data(), static_cast<u32>(key.size())), 1000,
                 [](void* c, Status s, const ObjectID* p, u32 n) {
                   auto* k = static_cast<std::shared_ptr<Ans>*>(c);
                   {
                     std::lock_guard<std::mutex> g((*k)->mu);
                     (*k)->st = s;
                     (*k)->ids.assign(p, p + n);
                     (*k)->done = true;
                   }
                   (*k)->cv.notify_all();
                   delete k;
                 },
                 keep);
  });
  return a;
}

std::string encode(const std::vector<ObjectID>& ids) {
  std::vector<ObjectID> v = ids;
  std::sort(v.begin(), v.end(), [](const ObjectID& x, const ObjectID& y) { return x.hi != y.hi ? x.hi < y.hi : x.lo < y.lo; });
  std::string s;
  char b[40];
  for (const ObjectID& id : v) {
    std::snprintf(b, sizeof(b), "%016llx%016llx,", static_cast<unsigned long long>(id.hi),
                  static_cast<unsigned long long>(id.lo));
    s += b;
  }
  return s;
}

void child(const std::string& scenario, const std::string& dir, int out) {
  const bool cluster = scenario == "seal" || scenario == "unseal";
  Engine eng(config(dir, true, cluster));
  eng.start();
  const ClusterMap map = ClusterMap::make(config("", true, true).cluster);
  const ClusterMap* m = cluster ? &map : nullptr;
  ObjectID a{};
  if (scenario != "create") a = make(eng, "alice@x", m);
  make(eng, "quiet@x", m, a == ObjectID{} ? -1 : slot_of(a));
  const u16 slot = slot_of(a);
  SlotReport rep;
  if (scenario == "unseal") CHECK_EQ(eng.seal_slot(slot, 0x10, 1, 2, eng.lineage(), rep), Status::OK);
  for (u16 s = 0; s < kShards; ++s) Engine::debug_hold_wal(s, true);
  const u16 owner = eng.slot_owner(slot);
  auto set_email = [&](const char* e) {
    submit_op(eng, owner, [a, e](Completion d, void* ctx) {
      SetEmailArgs s{};
      s.now_ns = 9;
      s.email_len = static_cast<u8>(std::strlen(e));
      std::memcpy(s.email, e, s.email_len);
      execute(a, kOpSetEmail, ByteView(&s, sizeof(s)), {}, d, ctx);
    });
  };
  auto create_alice = [&] {
    submit_op(eng, 0, [](Completion d, void* ctx) {
      CreateArgs c = args("alice@x");
      create(kTypeId, ByteView(&c, sizeof(c)), {}, d, ctx);
    });
  };
  auto delete_a = [&] { submit_op(eng, owner, [a](Completion d, void* ctx) { remove(a, {}, d, ctx); }); };
  if (scenario == "deposit") {
    submit_op(eng, owner, [a](Completion d, void* ctx) {
      AmountArgs x{5, 9};
      execute(a, kOpDeposit, ByteView(&x, sizeof(x)), {}, d, ctx);
    });
  } else if (scenario == "create") {
    create_alice();
  } else if (scenario == "delete" || scenario == "delete-clears" || scenario == "delete-rekeys") {
    delete_a();
  } else if (scenario == "rekey") {
    set_email("bob@x");
  } else if (scenario == "aba") {
    set_email("bob@x");
    set_email("alice@x");
  } else if (scenario == "recreate") {
    delete_a();
    create_alice();
  } else if (scenario == "seal") {
    eng.seal_slot(slot, 0x10, 1, 2, eng.lineage(), rep, 0.3);
  } else if (scenario == "unseal") {
    eng.unseal_slot(slot, 0x10, rep, 0.3);
  }
  ::usleep(50 * 1000);
  std::vector<std::pair<std::string, std::shared_ptr<Ans>>> asked;
  for (u16 s = 0; s < kShards; ++s)
    for (const std::string& k : kKeys) asked.emplace_back(k, ask(eng, s, k));
  ::usleep(400 * 1000);
  std::string report;
  for (auto& [k, x] : asked) {
    std::lock_guard<std::mutex> g(x->mu);
    if (!x->done) {
      report += k + " held\n";
    } else {
      report += k + " " + std::to_string(static_cast<int>(x->st)) + " " + encode(x->ids) + "\n";
    }
  }
  CHECK_EQ(::write(out, report.data(), report.size()), static_cast<ssize_t>(report.size()));
  ::_exit(0);
}

int run(const std::string& scenario) {
  char tmpl[] = "/tmp/snc-ixcrash-XXXXXX";
  CHECK(::mkdtemp(tmpl) != nullptr);
  const std::string dir = tmpl;
  int fds[2];
  CHECK(::pipe(fds) == 0);
  std::fflush(stdout);
  const pid_t pid = ::fork();
  CHECK(pid >= 0);
  if (pid == 0) {
    ::close(fds[0]);
    ::alarm(60);
    child(scenario, dir, fds[1]);
  }
  ::close(fds[1]);
  std::string report;
  char buf[4096];
  ssize_t n;
  while ((n = ::read(fds[0], buf, sizeof(buf))) > 0) report.append(buf, static_cast<std::size_t>(n));
  ::close(fds[0]);
  int st = 0;
  CHECK_EQ(::waitpid(pid, &st, 0), pid);
  CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);

  const bool cluster = scenario == "seal" || scenario == "unseal";
  std::map<std::string, std::string> recovered;
  {
    Engine eng(config(dir, false, cluster));
    eng.start();
    for (const std::string& k : kKeys) {
      Status s = Status::OK;
      const std::vector<ObjectID> ids = lookup(eng, 0, g_index, k, &s);
      CHECK_EQ(s, Status::OK);
      recovered[k] = encode(ids);
    }
    eng.stop();
  }
  int bad = 0, quiet = 0, held = 0;
  std::size_t at = 0;
  if (std::getenv("SNC_VERBOSE")) std::fprintf(stderr, "%s report:\n%s", scenario.c_str(), report.c_str());
  while (at < report.size()) {
    const std::size_t nl = report.find('\n', at);
    const std::string line = report.substr(at, nl - at);
    at = nl + 1;
    const std::size_t sp = line.find(' ');
    const std::string key = line.substr(0, sp), rest = line.substr(sp + 1);
    if (rest == "held") {
      ++held;
      continue;
    }
    const std::size_t sp2 = rest.find(' ');
    const int status = std::stoi(rest.substr(0, sp2));
    const std::string ids = sp2 == std::string::npos ? "" : rest.substr(sp2 + 1);
    if (key == "quiet@x") ++quiet;
    if (status == static_cast<int>(Status::OK) && ids != recovered[key]) {
      std::fprintf(stderr, "%s: %s answered {%s} before the crash, recovered {%s}\n", scenario.c_str(), key.c_str(),
                   ids.c_str(), recovered[key].c_str());
      ++bad;
    }
  }
  CHECK_EQ(std::system(("rm -rf " + dir).c_str()), 0);
  CHECK_EQ(quiet, static_cast<int>(kShards));
  CHECK_EQ(bad, 0);
  std::printf("%s: no lookup answered from a change the crash undid (%d held)\n", scenario.c_str(), held);
  return 0;
}

}  // namespace

int main(int argc, char** argv) {
  register_type();
  register_q();
  const std::vector<std::string> all = {"deposit", "create",  "delete",        "rekey",        "aba",
                                        "recreate", "seal",   "unseal",        "delete-clears", "delete-rekeys"};
  for (const std::string& s : all) {
    bool go = argc == 1;
    for (int k = 1; k < argc; ++k) go |= s == argv[k];
    if (!go) continue;
    g_index = s.rfind("delete-", 0) == 0 ? kQIndex : kEmailIndex;
    g_delete_mode = s == "delete-clears" ? 1 : s == "delete-rekeys" ? 2 : 0;
    run(s);
  }
  return 0;
}
