// Codex SL-5 on PR #284: IDs minted from a directory's own counter before it
// adopted a shared lease authority, then moved through the Engine API. Test
// code only; the engine is unchanged. Today's engine already behaves as N2
// proposes for these directories (a tracked primary, record 0, no block, no ID
// at or above 2^32 adopts the first authority it is given), and N2's
// predicate is checked on disk. The gates (revision 4's N4, and N4's added
// rule "only IDs minted from blocks move") are evaluated as predicates; the
// moves run on today's engine, which has neither. Exit 1 on a missed outcome.
#define main test_lease_authority_main
#include "test_lease_authority.cpp"
#undef main
#include "snc/types/account.h"

namespace {

struct Auth {
  u64 id, next = kFirstBlockLease;
};
Auth shared_auth{kId};

Engine::Config standalone(const std::string& d) {
  Engine::Config c = config(d, true, false);
  c.init_uuid = Uuid{};  // generated: two different spaces
  return c;
}
Engine::Config member(const std::string& d, u16 group, bool init) {
  Engine::Config c = config(d, init, false);
  c.init_uuid = Uuid{};
  for (u16 g = 0; g < 2; ++g) {
    ClusterGroup grp;
    grp.n_shards = kShards;
    grp.members.push_back({"127.0.0.1", 1, 0});
    c.cluster.push_back(grp);
  }
  c.group_id = group;
  // A directory that held state before it joined a cluster names its links
  // floor once (the operator step for a pre-D.2 or restored directory).
  if (!init) c.links_generation_min = 1;
  c.lease_authority = kId;
  c.lease_blocks = [](u64 want, u64& lo, u64& hi, u64& id) {
    id = shared_auth.id;
    lo = shared_auth.next;
    hi = shared_auth.next += std::max<u64>(want, 65536);
    return true;
  };
  return c;
}

i64 balance(Engine& e, const ObjectID& id, Status& st) {
  const OneResult r = one(e, e.slot_owner(slot_of(id)), [&](Completion c, void* ctx) {
    execute(id, kOpGetBalance, {}, {}, c, ctx);
  });
  st = r.r.status;
  return st == Status::OK ? r.as<BalanceResult>().balance_cents : 0;
}

bool n2_founder(const std::string& d) {
  const Superblock sb = *read_superblock(d);
  return slurp(d + "/role") == "primary\n" && (sb.flags & kSbRoleTracked) && sb.lease_authority == 0 &&
         sb.lease_hi == 0 && sb.next_lease < kFirstBlockLease;
}

struct Result {
  bool r4_admits, rule_admits, staged;
  i64 b_after;
  Status st_after;
};

// A and B: `counter` = each first minted 8 objects from its own counter as a
// standalone primary (A with balance 100, B with 200, or 0 when it deletes them: the same IDs), then
// both joined a two-group cluster on one authority. Otherwise both were
// cluster members on that authority from creation. `deleted`: B deleted the
// colliding object and checkpointed before joining (an issued ID, gone from
// its state). Slot X (group 0, A's) holds the colliding ID; it moves A -> B.
Result run(bool counter, bool deleted, bool post = false) {
  const std::string da = tmp(), db = tmp();
  std::vector<ObjectID> ids;
  const ClusterMap genesis0 = ClusterMap::make(member(da, 0, true).cluster);
  if (counter) {
    Engine a(standalone(da)), b(standalone(db));
    a.start();
    b.start();
    for (int k = 0; k < 8; ++k) {
      const ObjectID ia = good(a, static_cast<u16>(k % kShards), 100);  // acknowledged: OK returned
      const ObjectID ib = good(b, static_cast<u16>(k % kShards), deleted ? 0 : 200);  // an Account deletes only at balance 0
      CHECK(ia == ib);
      ids.push_back(ia);
    }
    CHECK(a.space_uuid() != b.space_uuid());
    if (deleted) {  // every colliding ID in A's slots: deleted by B, checkpointed
      for (const ObjectID& id : ids)
        if (genesis0.group_of[slot_of(id)] == 0) del(b, id, b.slot_owner(slot_of(id)));
      b.checkpoint();
    }
    a.stop();
    b.stop();
    std::printf("    two standalone spaces minted the same 8 IDs from their counters (e.g. lease %llu seq %llu)\n",
                (unsigned long long)ids[0].lease(), (unsigned long long)ids[0].seq());
    CHECK(n2_founder(da) && n2_founder(db));
    std::printf("    both pass N2's founder rule (tracked primary, record 0, no block, own counter below 2^32)\n");
  }
  Result out{};
  std::fflush(stdout);
  int fds[2];
  CHECK(::pipe(fds) == 0);
  const pid_t child = ::fork();
  CHECK(child >= 0);
  if (child == 0) {
    ::close(fds[0]);
    Engine a(member(da, 0, !counter)), b(member(db, 1, !counter));
    a.start();
    b.start();
    const ClusterMap genesis = ClusterMap::make(a.cluster().groups);
    ObjectID x;
    if (counter && post) {  // a slot of A's holding only objects created after adoption
      std::set<u16> pre;
      for (const ObjectID& id : ids) pre.insert(slot_of(id));
      while (x == ObjectID{}) {
        const ObjectID id = good(a, 0, 100);
        if (genesis.group_of[slot_of(id)] == 0 && !pre.count(slot_of(id))) x = id;
      }
    } else if (counter) {
      for (const ObjectID& id : ids)
        if (genesis.group_of[slot_of(id)] == 0) x = id;
      CHECK(!(x == ObjectID{}));
    } else {
      while (x == ObjectID{}) {
        const ObjectID id = good(a, 0, 100);
        if (genesis.group_of[slot_of(id)] == 0) x = id;
      }
    }
    const u16 X = slot_of(x);
    Result r{};
    std::vector<SlotObject> probe;
    u64 cnt = 0, dg = 0;
    CHECK_EQ(a.export_slot(X, 0x10, false, {}, probe, cnt, dg), Status::OK);
    r.rule_admits = std::all_of(probe.begin(), probe.end(), [](const SlotObject& o) { return o.id.lease() >= kFirstBlockLease; });
    r.r4_admits = read_superblock(da)->lease_authority == read_superblock(db)->lease_authority &&
                  read_superblock(da)->lease_authority != 0;
    SlotReport rep;
    CHECK_EQ(a.seal_slot(X, 0x10, 1, 2, rep), Status::OK);
    std::vector<SlotObject> objs;
    CHECK_EQ(a.export_slot(X, 0x10, true, {}, objs, cnt, dg), Status::OK);
    std::array<u8, kSlots> slots = genesis.group_of;
    slots[X] = 1;
    std::array<SlotArrival, kSlots> arr{};
    arr[X] = {0x10, 2};
    CHECK(a.update_placement(slots, 2, &arr));
    r.staged = b.stage_slot(X, 0x10, 0, 2, true, objs, cnt, dg, rep) == Status::OK;
    if (r.staged) CHECK(b.update_placement(slots, 2, &arr));
    r.b_after = balance(b, x, r.st_after);
    (void)!::write(fds[1], &r, sizeof r);
    a.stop();
    b.stop();
    _exit(0);
  }
  ::close(fds[1]);
  const bool got = ::read(fds[0], &out, sizeof out) == static_cast<ssize_t>(sizeof out);
  ::close(fds[0]);
  int st = 0;
  ::waitpid(child, &st, 0);
  CHECK(got);
  rm(da), rm(db);
  return out;
}

int misses = 0;
void expect(bool ok, const char* what) {
  if (!ok) {
    std::printf("    MISS: %s\n", what);
    ++misses;
  }
}
void report(const Result& r) {
  std::printf("    revision 4 gate (same recorded authority): %s\n", r.r4_admits ? "admits" : "refuses");
  std::printf("    added rule (every moving ID minted from a block, lease >= 2^32): %s\n",
              r.rule_admits ? "admits" : "refuses");
  std::printf("    today's engine: stage %s; the ID at B after the move: %s",
              r.staged ? "accepted" : "refused", status_name(r.st_after));
  if (r.st_after == Status::OK) std::printf(", balance %lld", (long long)r.b_after);
  std::printf("\n");
}

}  // namespace

int main() {
  std::setvbuf(stdout, nullptr, _IONBF, 0);
  register_type();
  std::printf("SL-5: pre-adoption counter IDs, both directories then on one authority, slot moved A -> B\n");
  {
    const Result r = run(true, false);
    report(r);
    expect(r.r4_admits, "revision 4's gate admits it (one recorded authority)");
    expect(!r.rule_admits, "the added rule refuses it");
    expect(r.staged && r.st_after == Status::OK && r.b_after == 100,
           "today the move completes and the ID B acknowledged for its own object (balance 200) names A's (100)");
  }
  std::printf("SL-5, B deleted its object and checkpointed before joining (an issued ID, gone from its state)\n");
  {
    const Result r = run(true, true);
    report(r);
    expect(r.r4_admits && !r.rule_admits, "revision 4 admits, the added rule refuses");
    expect(r.staged && r.st_after == Status::OK && r.b_after == 100,
           "today the move completes and B's deleted, issued ID names A's object");
  }
  std::printf("P5: the same adopted directories, a slot holding only objects created after adoption\n");
  {
    const Result r = run(true, false, true);
    report(r);
    expect(r.r4_admits && r.rule_admits, "both rules admit a slot of post-adoption objects");
    expect(r.staged && r.st_after == Status::OK && r.b_after == 100, "the move completes");
  }
  std::printf("P5: both groups minted from the shared authority from creation\n");
  {
    const Result r = run(false, false);
    report(r);
    expect(r.r4_admits && r.rule_admits, "both gates admit the legitimate move");
    expect(r.staged && r.st_after == Status::OK && r.b_after == 100, "the move completes");
  }
  std::printf(misses == 0 ? "all expected outcomes held\n" : "%d expected outcome(s) did not hold\n", misses);
  return misses == 0 ? 0 : 1;
}
