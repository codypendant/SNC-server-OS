// Codex SL-4 on PR #284: does N4 as proposed in revision 3 (Engine-API moves
// refused without a control-plane placement source) keep a slot from moving
// between two lineages? Test code only; the engine is unchanged. Two Engines
// of one two-group cluster, each with placement callbacks, take blocks from
// two authorities whose counters overlap (both start at 2^32). Both gates are
// EVALUATED as predicates on what each Engine has (callbacks; the authority
// recorded in its superblock); the move itself runs on today's engine, which
// has neither gate. Every expected outcome is asserted: exit 1 on a miss.
#define main test_lease_authority_main
#include "test_lease_authority.cpp"
#undef main

namespace {

struct Authority {
  u64 id, next = kFirstBlockLease;
};

// A member of group `group` of a two-group cluster, naming `auth`, with
// placement callbacks supplied (they answer nothing: their presence is all
// revision 3's N4 gate looks at).
Engine::Config member(const std::string& d, u16 group, Authority* auth) {
  Engine::Config c = config(d, true, false);
  for (u16 g = 0; g < 2; ++g) {
    ClusterGroup grp;
    grp.n_shards = kShards;
    grp.members.push_back({"127.0.0.1", 1, 0});
    c.cluster.push_back(grp);
  }
  c.group_id = group;
  c.lease_authority = auth->id;
  c.lease_blocks = [auth](u64 want, u64& lo, u64& hi, u64& id) {
    id = auth->id;
    lo = auth->next;
    hi = auth->next += std::max<u64>(want, 65536);
    return true;
  };
  c.placement_fetch = [](Placement&) { return false; };
  c.placement_sync = [](Placement&) { return false; };
  return c;
}

// Revision 3's N4: a placement source on both sides.
bool gate_r3(const Engine::Config& a, const Engine::Config& b) {
  return static_cast<bool>(a.placement_sync) && static_cast<bool>(b.placement_sync);
}
// Revision 4's N4: both sides have a lineage (the authority recorded in the
// superblock, checked against every block it took) and it is the same.
bool gate_r4(const std::string& da, const std::string& db) {
  const u64 la = read_superblock(da)->lease_authority, lb = read_superblock(db)->lease_authority;
  std::printf("    lineage recorded: source %llx, destination %llx\n", (unsigned long long)la, (unsigned long long)lb);
  return la != 0 && la == lb;
}

// Slot X moves from A (group 0) to B (group 1) through the Engine API, then
// B creates 64 objects into X. Child process: exit 0 = every new ID distinct
// from X's moved objects; 3 = an ID repeated; killed by SIGABRT = the engine
// aborted ("ObjectID minted twice").
int move_and_mint(const Engine::Config& ca, const Engine::Config& cb) {
  std::fflush(stdout);
  const pid_t child = ::fork();
  CHECK(child >= 0);
  if (child == 0) {
    Engine a(ca), b(cb);
    a.start();
    b.start();
    const ClusterMap genesis = ClusterMap::make(a.cluster().groups);
    ObjectID x0;
    while (x0 == ObjectID{}) {
      const ObjectID id = good(a, 0);
      if (genesis.group_of[slot_of(id)] == 0) x0 = id;
    }
    const u16 X = slot_of(x0);
    CreateArgs args{};
    args.balance_cents = 1;
    args.email_len = 1;
    args.email[0] = 'e';
    args.name_len = 1;
    args.name[0] = 'n';
    auto near = [&](Engine& eng) {
      return one(eng, 1, [&](Completion d, void* ctx) {
               create_near(x0, kTypeId, ByteView(&args, sizeof(args)), {}, d, ctx);
             }).r;
    };
    std::set<ObjectID> in_x{x0};
    for (int i = 0; i < 16; ++i) in_x.insert(near(a).id);
    SlotReport rep;
    CHECK_EQ(a.seal_slot(X, 0x10, 1, 2, rep), Status::OK);
    std::vector<SlotObject> objs;
    u64 count = 0, digest = 0;
    CHECK_EQ(a.export_slot(X, 0x10, true, {}, objs, count, digest), Status::OK);
    std::array<u8, kSlots> slots = genesis.group_of;
    slots[X] = 1;
    std::array<SlotArrival, kSlots> arr{};
    arr[X] = {0x10, 2};
    CHECK(a.update_placement(slots, 2, &arr));
    CHECK_EQ(b.stage_slot(X, 0x10, 0, 2, true, objs, count, digest, rep), Status::OK);
    CHECK(b.update_placement(slots, 2, &arr));
    for (int i = 0; i < 64; ++i) {
      const ExecResult r = near(b);
      if (r.status != Status::OK || in_x.count(r.id)) _exit(3);
    }
    a.stop();
    b.stop();
    _exit(0);
  }
  int st = 0;
  CHECK(::waitpid(child, &st, 0) == child);
  return WIFSIGNALED(st) ? -WTERMSIG(st) : WEXITSTATUS(st);
}
std::string outcome(int r) {
  return r == 0 ? "moved; B's new IDs in the slot all distinct"
         : r == -SIGABRT ? "moved; B's next mint into the slot aborted the engine (ObjectID minted twice)"
         : r == 3 ? "moved; B minted an ID already in the slot"
                  : "other (" + std::to_string(r) + ")";
}

int misses = 0;
void expect(bool ok, const char* what) {
  if (!ok) {
    std::printf("    MISS: %s\n", what);
    ++misses;
  }
}

}  // namespace

int main() {
  std::setvbuf(stdout, nullptr, _IONBF, 0);
  register_type();
  for (bool same : {false, true}) {
    Authority a1{kId}, b1{same ? kId : kOtherId};
    Authority* bauth = same ? &a1 : &b1;
    const std::string da = tmp(), db = tmp();
    std::printf("%s\n", same ? "one lineage (both groups on authority a1): the legitimate move"
                             : "two lineages (a1 and b2, both counters from 2^32), placement callbacks on both");
    const Engine::Config ca = member(da, 0, &a1), cb = member(db, 1, bauth);
    {  // record each side's lineage as its first start does
      Engine a(ca), b(cb);
      a.start();
      b.start();
      a.stop();
      b.stop();
    }
    const bool r3 = gate_r3(ca, cb), r4 = gate_r4(da, db);
    std::printf("    revision 3 gate (placement callbacks present): %s\n", r3 ? "allows the move" : "refuses");
    std::printf("    revision 4 gate (same recorded lineage on both sides): %s\n", r4 ? "allows the move" : "refuses");
    // Restart both from what they recorded (a fresh block each, as every start
    // as a primary takes; the separate authorities keep counting).
    Engine::Config ra = ca, rb = cb;
    ra.init = rb.init = false;
    const int r = move_and_mint(ra, rb);
    std::printf("    the move on today's engine (no gate): %s\n", outcome(r).c_str());
    if (same) {
      expect(r3 && r4, "both gates allow the one-lineage move");
      expect(r == 0, "the one-lineage move gives distinct IDs");
    } else {
      expect(r3, "revision 3's gate allows the cross-lineage move");
      expect(!r4, "revision 4's gate refuses it");
      expect(r == -SIGABRT || r == 3, "without the lineage check the move reissues an ID of the slot");
    }
    rm(da), rm(db);
  }
  std::printf(misses == 0 ? "all expected outcomes held\n" : "%d expected outcome(s) did not hold\n", misses);
  return misses == 0 ? 0 : 1;
}
