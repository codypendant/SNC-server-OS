// Mint leases come only from the lease authority (docs/AFR_LEASE_REUSE.md 7.4, I-1..I-4).
#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <set>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <string>

#include "check.h"
#include "harness.h"
#include "snc/cluster.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wal_format.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {

const Uuid kUuid = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
constexpr u16 kShards = 2;

// The authority: blocks of 65536 from `next`, or none while down; its
// identity g_id.
constexpr u64 kId = 0xa1, kOtherId = 0xb2;
u64 g_next = kFirstBlockLease;
u64 g_id = kId;
bool g_down = false;
int g_calls = 0;
bool authority(u64 want, u64& lo, u64& hi, u64& id) {
  ++g_calls;
  if (g_down) return false;
  id = g_id;
  lo = g_next;
  hi = g_next += 65536;
  return want <= hi - lo;
}

Engine::Config config(const std::string& dir, bool init, bool blocks = true) {
  Engine::Config c;
  c.runtime.n_shards = kShards;
  c.runtime.pin = false;
  c.expected_objects = 4096;
  c.data_dir = dir;
  c.init = init;
  c.init_uuid = kUuid;
  c.wal_segment_bytes = 1u << 20;
  if (blocks) c.lease_blocks = authority;
  return c;
}

std::string tmp() {
  std::string t = "/tmp/snc-lease-auth-XXXXXX";
  return mkdtemp(t.data());
}
void rm(const std::string& d) { (void)!std::system(("rm -rf " + d).c_str()); }
std::string slurp(const std::string& p) {
  std::ifstream f(p, std::ios::binary);
  return {std::istreambuf_iterator<char>(f), {}};
}
void put(const std::string& p, const std::string& b) {
  std::ofstream f(p, std::ios::binary | std::ios::trunc);
  f << b;
}
struct Sbs {
  std::string a, b;
};
Sbs save(const std::string& d) { return {slurp(d + "/superblock.a"), slurp(d + "/superblock.b")}; }
void restore(const std::string& d, const Sbs& s) {
  put(d + "/superblock.a", s.a);
  put(d + "/superblock.b", s.b);
}

ExecResult create_on(Engine& eng, u16 shard, bool valid, i64 balance = 1) {
  return one(eng, shard, [&](Completion c, void* ctx) {
           CreateArgs a{};
           a.balance_cents = balance;
           a.email_len = 1;
           a.email[0] = 'e';
           a.name_len = 1;
           a.name[0] = 'n';
           create(kTypeId, ByteView(&a, valid ? sizeof(a) : 3), {}, c, ctx);
         }).r;
}
ObjectID good(Engine& eng, u16 shard = 0, i64 balance = 1) {
  ExecResult r = create_on(eng, shard, true, balance);
  CHECK_EQ(r.status, Status::OK);
  return r.id;
}
void del(Engine& eng, ObjectID id, u16 shard = 0) {
  const Status st = one(eng, shard, [&](Completion c, void* ctx) { remove(id, {}, c, ctx); }).r.status;
  if (st != Status::OK) std::printf("delete: %s\n", status_name(st));
  CHECK_EQ(st, Status::OK);
}

// Refused, for the reason `why`.
bool start_refused(const Engine::Config& c, const char* what, const char* why) {
  try {
    Engine e(c);
    e.start();
    e.stop();
    return false;
  } catch (const std::exception& ex) {
    std::printf("  refused (%s): %s\n", what, ex.what());
    return std::string(ex.what()).find(why) != std::string::npos;
  }
}
const char* kNoAuthority = "of its named lease authority";
const char* kUsedBlocks = "minted from lease blocks";
const char* kNoBlock = "no mint lease block";
const char* kBelow = "below one this directory used";
const char* kInBlock = "is in the fresh lease block";
const char* kNotNamed = "not the one this cluster names";
const char* kNotDirs = "not the one this directory took blocks from";

// I-1, B3/B3d and the cases around them: an ID answered OK, then the newest superblock write is lost
// (both copies stay valid, one generation older). The restart mints nothing it answered before.
enum class After { KEEP, DELETE, DELETE_CHECKPOINT };
void lost_superblock_write(const char* name, After after) {
  const std::string d = tmp();
  { Engine e(config(d, true)); e.start(); e.stop(); }
  const Sbs before = save(d);
  ObjectID x[kShards];
  {
    Engine e(config(d, false));
    e.start();
    for (u16 s = 0; s < kShards; ++s) x[s] = good(e, s, after == After::KEEP ? 1 : 0);
    if (after != After::KEEP) {
      for (u16 s = 0; s < kShards; ++s) del(e, x[s], s);
    }
    if (after == After::DELETE_CHECKPOINT) {
      CHECK(e.checkpoint().seq != 0);
      CHECK(e.checkpoint().seq != 0);  // the second reclaims the segments holding the creates and deletes
    }
    e.stop();
  }
  // After a checkpoint the newest write is its commit, and the older copy names a checkpoint the
  // reclaim removed: that restart fails stop, so this case restarts without the fault.
  if (after != After::DELETE_CHECKPOINT) restore(d, before);
  {
    Engine e(config(d, false));
    e.start();
    for (int k = 0; k < 64; ++k) {
      ObjectID y = good(e, static_cast<u16>(k % kShards));
      for (ObjectID xs : x) CHECK(!(y == xs));
    }
    e.stop();
  }
  std::printf("%s: no answered ID minted again\n", name);
  rm(d);
}

void i1() {
  lost_superblock_write("B3 lost superblock write, created", After::KEEP);
  lost_superblock_write("B3d lost superblock write, created then deleted", After::DELETE);
  lost_superblock_write("B3d+C created, deleted, checkpoints reclaimed the records, restarted",
                        After::DELETE_CHECKPOINT);
  // The damaged newest copy (C1/C5): the older one wins.
  const std::string d = tmp();
  { Engine e(config(d, true)); e.start(); e.stop(); }
  ObjectID x;
  { Engine e(config(d, false)); e.start(); x = good(e, 0, 0); del(e, x); e.stop(); }
  const auto a = read_superblock(d);
  CHECK(a.has_value());
  for (const char* f : {"/superblock.a", "/superblock.b"}) {
    std::string b = slurp(d + f);
    Superblock sb{};
    std::memcpy(&sb, b.data(), sizeof(sb));
    if (sb.generation == a->generation) {
      b[200] ^= 1;
      put(d + f, b);
    }
  }
  CHECK(read_superblock(d)->generation < a->generation);
  { Engine e(config(d, false)); e.start(); for (int k = 0; k < 64; ++k) CHECK(!(good(e) == x)); e.stop(); }
  std::printf("C5 damaged newest superblock copy: no answered ID minted again\n");
  rm(d);
}

// I-2: every start as a primary takes a fresh block, above every one this directory used.
void i2() {
  const std::string d = tmp();
  u64 last_hi = 0;
  for (int k = 0; k < 3; ++k) {
    g_calls = 0;
    Engine e(config(d, k == 0));
    e.start();
    CHECK_EQ(g_calls, 1);
    const auto [lo, hi] = e.lease_block();
    CHECK(lo >= last_hi && lo >= kFirstBlockLease);
    CHECK_EQ(good(e).lease(), lo);
    last_hi = hi;
    e.stop();
  }
  std::printf("I-2 three starts as primary: three fresh blocks, each above the last\n");
  rm(d);
}

// I-3: no counter minting for a replicated node, or in a directory that used blocks.
void i3() {
  const std::string d = tmp();
  Engine::Config p = config(d, true, false);
  p.replica_host = "127.0.0.1";
  p.replica_port = free_ports(20000, 30000, 1);
  CHECK(start_refused(p, "replicated primary, no authority", kNoAuthority));
  Engine::Config s = config(d, true, false);
  s.standby = true;
  s.standby_host = "127.0.0.1";
  s.replica_port = p.replica_port;
  CHECK(start_refused(s, "standby, no authority", kNoAuthority));
  rm(d);

  // Standalone without blocks: the space's own counter, below the block range.
  const std::string c = tmp();
  { Engine e(config(c, true, false)); e.start(); CHECK(good(e).lease() < kFirstBlockLease); e.stop(); }
  const Sbs counter = save(c);
  // Then with blocks (a configuration change towards the authority is allowed) ...
  { Engine e(config(c, false)); e.start(); CHECK(good(e).lease() >= kFirstBlockLease); e.stop(); }
  // ... and never back.
  CHECK(start_refused(config(c, false, false), "used blocks, started without", kUsedBlocks));
  // The superblock rolled back to before the blocks: the WAL still holds a block's ID.
  restore(c, counter);
  CHECK(start_refused(config(c, false, false), "superblock from before the blocks, block IDs in the WAL", kUsedBlocks));
  rm(c);

  // A directory seeded from a block-minting primary: next_lease from its block, no block of its own.
  const std::string e2 = tmp();
  { Engine e(config(e2, true)); e.start(); e.stop(); }
  Superblock sb = *read_superblock(e2);
  sb.lease_lo = sb.lease_hi = 0;
  ++sb.generation;
  write_superblock(e2, sb);
  CHECK(start_refused(config(e2, false, false), "next_lease in the block range, started without", kUsedBlocks));
  rm(e2);
  std::printf("I-3 refused: replicated without authority, and counter minting after blocks\n");
}

// The authority down, replaced or rolled back: nothing is minted.
void authority_faults() {
  const std::string d = tmp();
  { Engine e(config(d, true)); e.start(); e.stop(); }
  g_down = true;
  CHECK(start_refused(config(d, false), "authority down", kNoBlock));
  g_down = false;
  // A replaced authority starting again from the bottom of the range.
  const u64 next = g_next;
  g_next = kFirstBlockLease;
  CHECK(start_refused(config(d, false), "block below the one held", kBelow));
  g_next = next;
  // Rolled back by one block, the superblock too: an ID in the WAL is in the block it gives again.
  const Sbs before = save(d);
  const u64 again = g_next;
  { Engine e(config(d, false)); e.start(); CHECK_EQ(good(e).lease(), again); e.stop(); }
  restore(d, before);
  g_next = again;
  CHECK(start_refused(config(d, false), "authority and superblock rolled back", kInBlock));
  // A block just above this directory's next lease but below the end of the block it held.
  const u64 held_hi = read_superblock(d)->lease_hi;
  g_next = read_superblock(d)->next_lease + 1;
  CHECK(g_next < held_hi);
  CHECK(start_refused(config(d, false), "block inside the one held", kBelow));
  g_next = next + (u64{1} << 24);
  rm(d);
  // Seeded: next_lease from the primary's block, no block of its own; a block below that lease.
  const std::string e2 = tmp();
  { Engine e(config(e2, true)); e.start(); e.stop(); }
  Superblock sb = *read_superblock(e2);
  const u64 seeded_lo = sb.lease_lo;
  sb.lease_lo = sb.lease_hi = 0;
  ++sb.generation;
  write_superblock(e2, sb);
  g_next = seeded_lo;
  CHECK(start_refused(config(e2, false), "block below a seeded next lease", kBelow));
  g_next = next + (u64{2} << 24);
  rm(e2);
  // Garbled blocks on a fresh directory: below 2^32, or past the 56-bit lease space.
  for (u64 lo : {u64{5000}, (u64{1} << 56) - 10}) {
    const std::string f = tmp();
    g_next = lo;
    CHECK(start_refused(config(f, true), "garbled block", kNoBlock));
    rm(f);
  }
  g_next = next + (u64{3} << 24);
  std::printf("authority down, replaced, rolled back, inside the held block, below a seeded lease, garbled: "
              "start refused each time\n");
}

// I-4 and promotion: a standby asks for nothing and mints nothing; its promotion takes a fresh
// block, or changes nothing.
Engine::Config standby(const std::string& d, bool init, u16 port) {
  Engine::Config c = config(d, init);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.replica_port = port;
  c.lease_authority = kId;
  return c;
}
void promotion() {
  const std::string d = tmp();
  const u16 port = free_ports(20000, 30000, 1);
  {
    g_calls = 0;
    Engine e(standby(d, true, port));
    e.start();
    CHECK_EQ(g_calls, 0);
    CHECK(create_on(e, 0, true).status != Status::OK);
    g_down = true;
    bool refused = false;
    try {
      (void)e.promote();
    } catch (const std::exception& ex) {
      refused = true;
      std::printf("  promote refused (authority down): %s\n", ex.what());
    }
    CHECK(refused);
    CHECK_EQ(e.term(), 0u);
    CHECK_EQ(read_superblock(d)->term, 0u);
    e.stop();
  }
  g_down = false;
  // Restarts as a standby leave next_lease where it was (they used to climb toward the next block).
  const u64 next_lease = read_superblock(d)->next_lease;
  for (int k = 0; k < 3; ++k) {
    Engine e(standby(d, false, port));
    e.start();
    e.stop();
    CHECK_EQ(read_superblock(d)->next_lease, next_lease);
  }
  {
    Engine e(standby(d, false, port));
    e.start();
    const u64 lo = g_next;
    (void)e.promote();
    CHECK_EQ(e.term(), 1u);
    CHECK_EQ(e.lease_block().first, lo);
    CHECK_EQ(good(e).lease(), lo);
    e.stop();
  }
  rm(d);
  std::printf("I-4/promotion: the standby asked for nothing and minted nothing, its restarts left next_lease; "
              "promotion took a fresh block, and without one changed nothing\n");
}

// A promotion whose block holds an ID the standby received by replication (the authority rolled
// back past its primary's block) is refused.
void promotion_in_block() {
  const std::string sd = tmp(), pd = tmp();
  const u16 port = free_ports(20000, 30000, 1);
  const u64 primary_block = kFirstBlockLease + (u64{1} << 30);
  // This directory once held a block of its own, below the primary's.
  { Engine s(standby(sd, true, port)); s.start(); s.stop(); }
  Superblock sb = *read_superblock(sd);
  sb.lease_lo = kFirstBlockLease;
  sb.lease_hi = kFirstBlockLease + 65536;
  ++sb.generation;
  write_superblock(sd, sb);
  Engine s(standby(sd, false, port));
  s.start();
  std::fflush(stdout);
  const pid_t child = ::fork();
  CHECK(child >= 0);
  if (child == 0) {
    Engine::Config c = config(pd, true);
    c.replica_host = "127.0.0.1";
    c.replica_port = port;
    c.replica_sync = true;
    c.lease_authority = kId;
    c.lease_blocks = [primary_block](u64, u64& lo, u64& hi, u64& authority) {
      authority = kId;
      lo = primary_block;
      hi = lo + 65536;
      return true;
    };
    Engine p(c);
    p.start();
    for (int k = 0; k < 8; ++k) good(p, static_cast<u16>(k % kShards));
    p.stop();
    _exit(0);
  }
  int st = 0;
  CHECK_EQ(::waitpid(child, &st, 0), child);
  CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  g_next = primary_block;
  bool refused = false;
  try {
    (void)s.promote();
  } catch (const std::exception& ex) {
    refused = std::string(ex.what()).find(kInBlock) != std::string::npos;
    std::printf("  promote refused (block holds a replicated ID): %s\n", ex.what());
  }
  CHECK(refused);
  CHECK_EQ(s.term(), 0u);
  CHECK_EQ(read_superblock(sd)->term, 0u);
  // Its checkpoint records the replicated IDs in next_lease, once their records may go.
  CHECK(s.checkpoint().seq != 0);
  CHECK(read_superblock(sd)->next_lease > primary_block);
  s.stop();
  g_next = primary_block + (u64{1} << 24);
  rm(sd);
  rm(pd);
  std::printf("promotion into a block holding a replicated ID: refused, term unchanged\n");
}

// L1-C: once slots can move between groups, two groups minting from their
// own counters can mint one ID twice (docs/CONTROL_PLANE.md section 11). A
// node of a multi-group cluster is refused without the authority, on disk
// and in memory; with it, the two groups mint from disjoint blocks.
void cluster() {
  const u16 base = free_ports(20000, 32000, 4);
  const std::string d = tmp(), gens = tmp();
  auto member = [&](u16 group, bool on_disk, bool blocks) {
    Engine::Config c = config(on_disk ? d : "", true, blocks);
    for (u16 g = 0; g < 2; ++g) {
      ClusterGroup grp;
      grp.n_shards = kShards;
      grp.members.push_back({"127.0.0.1", static_cast<u16>(base + g), static_cast<u16>(base + 2 + g)});
      c.cluster.push_back(grp);
    }
    c.group_id = group;
    if (blocks) c.lease_authority = kId;
    if (!on_disk) c.links_generation_file = gens + "/g" + std::to_string(group);
    return c;
  };
  const char* kCluster = "multi-group cluster";
  CHECK(start_refused(member(0, true, false), "two groups, on disk, no authority", kCluster));
  CHECK(start_refused(member(0, false, false), "two groups, in memory, no authority", kCluster));
  Engine::Config unnamed = member(0, false, true);
  unnamed.lease_authority = 0;
  CHECK(start_refused(unnamed, "two groups, an authority the cluster does not name", kCluster));
  g_id = kOtherId;
  CHECK(start_refused(member(0, false, true), "two groups, in memory, another authority", kNotNamed));
  g_id = kId;
  CHECK(!read_superblock(d));
  g_id = kOtherId;
  CHECK(start_refused(member(0, true, true), "two groups, on disk, another authority", kNotNamed));
  g_id = kId;
  Engine a(member(0, false, true)), b(member(1, false, true));
  a.start();
  b.start();
  constexpr u64 kLease = (u64{1} << 56) - 1;
  u64 la[kShards], lb[kShards];
  for (u16 s = 0; s < kShards; ++s) {
    la[s] = good(a, s).hi & kLease;
    lb[s] = good(b, s).hi & kLease;
  }
  for (u16 s = 0; s < kShards; ++s) {
    CHECK(la[s] >= kFirstBlockLease && lb[s] >= kFirstBlockLease);
    for (u16 t = 0; t < kShards; ++t) CHECK(la[s] != lb[t]);
  }
  a.stop();
  b.stop();
  rm(d);
  rm(gens);
  std::printf("cluster: two groups refused without the authority; with it, disjoint leases\n");
}

// L1-D: two groups of one cluster that names authority kId. Group B
// pointed at its own authority (another identity, also from 2^32) is
// refused; with the one authority, slot X moves from A to B and B's
// mints into X are new IDs. Without the check, B re-mints A's IDs there
// (the engine aborts: ObjectID minted twice).
void two_authorities() {
  struct Authority {
    u64 id, next = kFirstBlockLease;
  };
  Authority shared{kId}, other{kOtherId};
  const std::string da = tmp(), db = tmp(), db2 = tmp();
  auto member = [&](const std::string& d, u16 group, Authority* auth) {
    Engine::Config c = config(d, true, false);
    for (u16 g = 0; g < 2; ++g) {
      ClusterGroup grp;
      grp.n_shards = kShards;
      grp.members.push_back({"127.0.0.1", 1, 0});
      c.cluster.push_back(grp);
    }
    c.group_id = group;
    c.lease_authority = kId;
    c.lease_blocks = [auth](u64 want, u64& lo, u64& hi, u64& id) {
      id = auth->id;
      lo = auth->next;
      hi = auth->next += std::max<u64>(want, 65536);
      return true;
    };
    return c;
  };
  CHECK(start_refused(member(db2, 1, &other), "group B on its own authority", kNotNamed));
  Engine a(member(da, 0, &shared)), b(member(db, 1, &shared));
  a.start();
  b.start();
  const ClusterMap genesis = ClusterMap::make(a.cluster().groups);
  ObjectID x0;
  while (x0 == ObjectID{}) {
    const ObjectID id = good(a, 0);
    if (genesis.group_of[slot_of(id)] == 0) x0 = id;
  }
  const u16 X = slot_of(x0);
  std::vector<ObjectID> in_x{x0};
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
  for (int i = 0; i < 4; ++i) {
    const ExecResult r = near(a);
    CHECK_EQ(r.status, Status::OK);
    in_x.push_back(r.id);
  }
  SlotReport rep;
  CHECK_EQ(a.seal_slot(X, 0x10, 1, 2, rep), Status::OK);
  std::vector<SlotObject> objs;
  u64 count = 0, digest = 0;
  CHECK_EQ(a.export_slot(X, 0x10, true, {}, objs, count, digest), Status::OK);
  CHECK_EQ(count, in_x.size());
  std::array<u8, kSlots> slots = genesis.group_of;
  slots[X] = 1;
  std::array<SlotArrival, kSlots> arr{};
  arr[X] = {0x10, 2};
  CHECK(a.update_placement(slots, 2, &arr));
  CHECK_EQ(b.stage_slot(X, 0x10, 0, 2, true, objs, count, digest, rep), Status::OK);
  CHECK(b.update_placement(slots, 2, &arr));
  for (int i = 0; i < 4; ++i) {
    const ExecResult r = near(b);
    CHECK_EQ(r.status, Status::OK);
    CHECK(std::find(in_x.begin(), in_x.end(), r.id) == in_x.end());
  }
  a.stop();
  b.stop();
  for (const auto& d : {da, db, db2}) rm(d);
  std::printf("two_authorities: another authority refused; with the one, a moved slot gets new IDs\n");
}

// L1-D: the authority's identity, on disk and at promotion.
void set_authority(const std::string& d, u64 id) {
  Superblock sb = *read_superblock(d);
  sb.lease_authority = id;
  ++sb.generation;
  write_superblock(d, sb);
}
bool promote_refused(Engine& e, const char* what, const char* why) {
  try {
    (void)e.promote();
    return false;
  } catch (const std::exception& ex) {
    std::printf("  promote refused (%s): %s\n", what, ex.what());
    return std::string(ex.what()).find(why) != std::string::npos;
  }
}
void identity() {
  const char* kNoId = "has no identity";
  const std::string d = tmp();
  g_id = kId;
  {
    Engine e(config(d, true));
    e.start();
    good(e);
    e.stop();
  }
  CHECK_EQ(read_superblock(d)->lease_authority, kId);
  {
    Engine e(config(d, false));
    e.start();
    e.stop();
  }
  const u64 next = g_next;
  // Another authority, its counter above: refused (before, it started).
  g_id = kOtherId;
  CHECK(start_refused(config(d, false), "another authority, above", kNotDirs));
  // A replaced authority (fresh state, a new identity, from 2^32).
  g_next = kFirstBlockLease;
  CHECK(start_refused(config(d, false), "a replaced authority", kNotDirs));
  g_next = next;
  g_id = 0;
  CHECK(start_refused(config(d, false), "an authority without identity", kNoId));
  // The same identity rolled back: the identity cannot tell; the block
  // below what this directory used still refuses it.
  g_id = kId;
  g_next = kFirstBlockLease;
  CHECK(start_refused(config(d, false), "the same authority, rolled back", kBelow));
  g_next = next;
  // A configured identity on a single group too.
  Engine::Config named = config(d, false);
  named.lease_authority = kOtherId;
  CHECK(start_refused(named, "an identity the configuration does not name", kNotNamed));
  // Migration: a directory that took blocks before identities adopts the
  // first authority whose block passes the directory's own evidence.
  set_authority(d, 0);
  g_id = kOtherId;
  g_next = kFirstBlockLease;
  CHECK(start_refused(config(d, false), "pre-identity directory, a fresh authority", kBelow));
  g_next = next;
  {
    Engine e(config(d, false));
    e.start();
    e.stop();
  }
  CHECK_EQ(read_superblock(d)->lease_authority, kOtherId);
  g_id = kId;
  CHECK(start_refused(config(d, false), "pre-identity directory, after adopting", kNotDirs));
  rm(d);

  // Promotion: a standby whose directory holds kId, or whose configuration
  // names it, is not promoted on another authority; its term stays.
  const std::string sd = tmp();
  const u16 port = free_ports(20000, 30000, 1);
  {
    Engine e(standby(sd, true, port));
    e.start();
    e.stop();
  }
  set_authority(sd, kId);
  g_id = kOtherId;
  {
    Engine::Config c = standby(sd, false, port);
    c.lease_authority = kOtherId;
    CHECK(start_refused(c, "standby whose directory holds another authority", kNotDirs));
  }
  set_authority(sd, 0);
  {
    Engine::Config c = standby(sd, false, port);
    c.lease_authority = kId;
    Engine e(c);
    e.start();
    CHECK(promote_refused(e, "configuration names another authority", kNotNamed));
    CHECK_EQ(e.term(), 0u);
    e.stop();
  }
  CHECK_EQ(read_superblock(sd)->term, 0u);
  g_id = kId;
  {
    Engine::Config c = standby(sd, false, port);
    c.lease_authority = kId;
    Engine e(c);
    e.start();
    (void)e.promote();
    CHECK_EQ(e.term(), 1u);
    e.stop();
  }
  CHECK_EQ(read_superblock(sd)->lease_authority, kId);
  g_next += u64{1} << 24;
  rm(sd);
  std::printf("identity: another, replaced or unnamed authority refused at start and promotion; rollback still by evidence\n");
}

// L1-E: one replicated pair, its members on two authorities that both start
// at 2^32. The primary acknowledges creates its async standby never
// receives; the standby is promoted on its own authority. Every replicated
// node names the authority, so that standby is refused.
int reissued_after_promotion(const Engine::Config& c, const std::set<ObjectID>& acked, const char* what) {
  int reissued = 0;
  Engine s(c);
  s.start();
  (void)s.promote();
  for (int k = 0; k < 8; ++k) reissued += acked.count(good(s, static_cast<u16>(k % kShards)));
  s.stop();
  std::printf("  %s: promoted, %d of 8 new IDs were acknowledged by the old primary\n", what, reissued);
  return reissued;
}
void pair() {
  const std::string pd = tmp();
  const u16 port = free_ports(20000, 30000, 1);
  const u16 nowhere = free_ports(30000, 40000, 1);
  std::fflush(stdout);
  int fds[2];
  CHECK(::pipe(fds) == 0);
  g_next = kFirstBlockLease;
  const pid_t child = ::fork();
  CHECK(child >= 0);
  if (child == 0) {
    Engine::Config c = config(pd, true);
    c.lease_authority = kId;
    c.replica_host = "127.0.0.1";
    c.replica_port = nowhere;
    c.replica_sync = false;
    Engine p(c);
    p.start();
    for (int k = 0; k < 8; ++k) {
      const ObjectID id = good(p, static_cast<u16>(k % kShards));
      (void)!::write(fds[1], &id, sizeof id);
    }
    p.stop();
    _exit(0);
  }
  ::close(fds[1]);
  std::set<ObjectID> acked;
  ObjectID id;
  while (::read(fds[0], &id, sizeof id) == static_cast<ssize_t>(sizeof id)) acked.insert(id);
  ::close(fds[0]);
  int st = 0;
  CHECK_EQ(::waitpid(child, &st, 0), child);
  CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  CHECK_EQ(acked.size(), u64{8});

  // The standby's own authority B, fresh: it starts at 2^32 again.
  g_id = kOtherId;
  for (const u64 named : {u64{0}, kOtherId}) {
    const std::string sd = tmp();
    g_next = kFirstBlockLease;
    Engine::Config c = standby(sd, true, port);
    c.lease_authority = named;
    if (named == 0) {
      if (!start_refused(c, "standby naming no authority", kNoAuthority)) {
        CHECK_EQ(reissued_after_promotion(c, acked, "standby naming no authority"), 0);
      }
    } else {
      // Residual (docs/AFR_LEASE_REUSE.md 7.8): members configured with
      // different IDs; nothing on the wire compares them.
      (void)reissued_after_promotion(c, acked, "residual, the standby names B and the primary A");
    }
    rm(sd);
  }
  // Named A, but B answers: the promotion is refused, the term stays.
  {
    const std::string sd = tmp();
    g_next = kFirstBlockLease;
    Engine e(standby(sd, true, port));
    e.start();
    CHECK(promote_refused(e, "standby names A, B answers", kNotNamed));
    CHECK_EQ(e.term(), 0u);
    e.stop();
    CHECK_EQ(read_superblock(sd)->term, 0u);
    // The standby recorded A: restarted as a primary (without --standby),
    // named or not, or as a standby naming B, B is refused.
    CHECK_EQ(read_superblock(sd)->lease_authority, kId);
    CHECK(start_refused(config(sd, false), "the standby's directory as a primary, B answers", kNotDirs));
    Engine::Config named_b = config(sd, false);
    named_b.lease_authority = kOtherId;
    CHECK(start_refused(named_b, "the standby's directory as a primary naming B", kNotDirs));
    Engine::Config standby_b = standby(sd, false, port);
    standby_b.lease_authority = kOtherId;
    CHECK(start_refused(standby_b, "the standby's directory as a standby naming B", kNotDirs));
    // A standby's directory from before it recorded one names its authority.
    set_authority(sd, 0);
    CHECK(start_refused(config(sd, false), "a pre-identity standby's directory as a primary, unnamed",
                        "was a standby's"));
    rm(sd);
  }
  // A seed source minting from blocks names its authority too.
  {
    const std::string sd = tmp();
    Engine::Config c = config(sd, true);
    c.seed_port = port;
    CHECK(start_refused(c, "a seed source naming no authority", kNoAuthority));
    rm(sd);
  }
  // On A, the one both name: a block above the primary's.
  g_id = kId;
  g_next = kFirstBlockLease + 65536;  // A gave the primary (in the child) its first block
  {
    const std::string sd = tmp();
    CHECK_EQ(reissued_after_promotion(standby(sd, true, port), acked, "standby on A"), 0);
    rm(sd);
  }
  g_next = kFirstBlockLease + (u64{1} << 26);
  rm(pd);
  std::printf("pair: a standby naming no authority, or another than the one answering, is refused\n");
}

}  // namespace

int main(int argc, char** argv) {
  register_type();
  const std::string only = argc > 1 ? argv[1] : "";
  if (only.empty() || only == "i1") i1();
  if (only.empty() || only == "i2") i2();
  if (only.empty() || only == "i3") i3();
  if (only.empty() || only == "authority") authority_faults();
  if (only.empty() || only == "promotion") promotion();
  if (only.empty() || only == "promotion_in_block") promotion_in_block();
  if (only.empty() || only == "cluster") cluster();
  if (only.empty() || only == "two_authorities") two_authorities();
  if (only.empty() || only == "identity") identity();
  if (only.empty() || only == "pair") pair();
  std::printf("test_lease_authority: OK\n");
  return 0;
}
