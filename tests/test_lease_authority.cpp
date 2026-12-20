// Mint leases come only from the lease authority (docs/AFR_LEASE_REUSE.md 7.4, I-1..I-4).
#include <arpa/inet.h>
#include <netinet/in.h>
#include <fcntl.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <signal.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <filesystem>
#include <map>
#include <set>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <string>
#include <thread>

#include "../src/core/replication.h"
#include "../src/core/seed.h"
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
// Shared with forked primaries, as one authority would be.
u64& shared_next() {
  static u64* p = [] {
    auto* q = static_cast<u64*>(::mmap(nullptr, sizeof(u64), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0));
    *q = kFirstBlockLease;
    return q;
  }();
  return *p;
}
u64& g_next = shared_next();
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
  c.wal_segment_bytes = 1u << 20;
  if (blocks) c.lease_blocks = authority;
  return c;
}

// The space a new standby joins: a primary's generated one once the test has founded it (N1).
Uuid g_space = kUuid;

Uuid space_of(const std::string& d) {
  Uuid u;
  std::memcpy(u.data(), read_superblock(d)->space_uuid, 16);
  return u;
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
  rm(c);
  // With blocks, never back.
  const std::string b = tmp();
  { Engine e(config(b, true)); e.start(); CHECK(good(e).lease() >= kFirstBlockLease); e.stop(); }
  CHECK(start_refused(config(b, false, false), "used blocks, started without", kUsedBlocks));
  // The superblock rolled back to before the blocks: the WAL still holds a block's ID.
  Superblock pre = *read_superblock(b);
  pre.lease_lo = pre.lease_hi = 0;
  pre.next_lease = 1;
  ++pre.generation;
  write_superblock(b, pre);
  CHECK(start_refused(config(b, false, false), "superblock from before the blocks, block IDs in the WAL", kUsedBlocks));
  rm(b);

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
// A new standby has met a primary naming its authority, unless `met` is false.
Engine::Config standby(const std::string& d, bool init, u16 port, bool met = true) {
  Engine::Config c = config(d, init);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.init_uuid = g_space;
  c.replica_port = port;
  c.lease_authority = kId;
  if (init && met) {
    {
      Engine e(c);
      e.start();
      e.stop();
    }
    write_lease_authority(d, kId);
    c.init = false;
  }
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
  // The primary founds its space and waits; then this directory, which once
  // held a block of its own below the primary's, joins it.
  int ready[2], go[2];
  CHECK(::pipe(ready) == 0 && ::pipe(go) == 0);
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
    (void)!::write(ready[1], "r", 1);
    char b;
    (void)!::read(go[0], &b, 1);
    for (int k = 0; k < 8; ++k) good(p, static_cast<u16>(k % kShards));
    p.stop();
    _exit(0);
  }
  char b;
  CHECK_EQ(::read(ready[0], &b, 1), 1);
  g_space = space_of(pd);
  { Engine s(standby(sd, true, port)); s.start(); s.stop(); }
  Superblock sb = *read_superblock(sd);
  sb.lease_lo = kFirstBlockLease;
  sb.lease_hi = kFirstBlockLease + 65536;
  ++sb.generation;
  write_superblock(sd, sb);
  Engine s(standby(sd, false, port));
  s.start();
  CHECK_EQ(::write(go[1], "g", 1), 1);
  int st = 0;
  CHECK_EQ(::waitpid(child, &st, 0), child);
  CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  for (int fd : {ready[0], ready[1], go[0], go[1]}) ::close(fd);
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
  CHECK_EQ(a.seal_slot(X, 0x10, 1, 2, b.lineage(), rep), Status::OK);
  std::vector<SlotObject> objs;
  u64 count = 0, digest = 0;
  CHECK_EQ(a.export_slot(X, 0x10, true, {}, objs, count, digest), Status::OK);
  CHECK_EQ(count, in_x.size());
  std::array<u8, kSlots> slots = genesis.group_of;
  slots[X] = 1;
  std::array<SlotArrival, kSlots> arr{};
  arr[X] = {0x10, 2};
  CHECK(a.update_placement(slots, 2, &arr));
  CHECK_EQ(b.stage_slot(X, 0x10, 0, 2, a.lineage(), true, objs, count, digest, rep), Status::OK);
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
  // A directory that took blocks before identities (no authority on record)
  // never adopts one (N2): refused whatever the authority offers.
  set_authority(d, 0);
  g_id = kOtherId;
  g_next = kFirstBlockLease;
  CHECK(start_refused(config(d, false), "pre-identity directory, a fresh authority", "held a lease block (N2)"));
  g_next = next;
  CHECK(start_refused(config(d, false), "pre-identity directory, above its use", "held a lease block (N2)"));
  CHECK_EQ(read_superblock(d)->lease_authority, 0u);
  g_id = kId;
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

// L1-E: one replicated pair whose members may name two authorities that
// both start at 2^32. Each member verifies the other's authority on the wire
// (handshake, seed), and a standby is promoted only once a primary naming its
// authority has met it.
struct Primary {
  pid_t pid = -1;
  int ids = -1;  // the IDs it acknowledged, from the child
};
// A primary in a child process on authority `id`: async to `port`, serving
// seeds on `seed` (0: none), `creates` acknowledged creates, then it runs
// until killed (keep) or stops.
// space: a directory of that space created as before N1 (P8), for RL-B states N1 now refuses at creation.
Primary start_primary(const std::string& pd, bool init, u64 id, u16 port, u16 seed, int creates, bool keep,
                      const Uuid& space = {}) {
  std::fflush(stdout);
  int fds[2];
  CHECK(::pipe(fds) == 0);
  const pid_t child = ::fork();
  CHECK(child >= 0);
  if (child == 0) {
    ::prctl(PR_SET_PDEATHSIG, SIGKILL);
    ::close(fds[0]);
    g_id = id;
    Engine::Config c = config(pd, init);
    c.init_uuid = space;
    c.init_uuid_from_map = space != Uuid{};
    c.lease_authority = id;
    c.replica_host = "127.0.0.1";
    c.replica_port = port;
    c.replica_sync = false;
    c.seed_port = seed;
    Engine p(c);
    p.start();
    for (int k = 0; k < creates; ++k) {
      const ObjectID oid = good(p, static_cast<u16>(k % kShards));
      (void)!::write(fds[1], &oid, sizeof oid);
    }
    ::close(fds[1]);
    while (keep) ::pause();
    p.stop();
    _exit(0);
  }
  ::close(fds[1]);
  return {child, fds[0]};
}
std::set<ObjectID> acked_by(Primary& p) {
  std::set<ObjectID> acked;
  ObjectID oid;
  while (::read(p.ids, &oid, sizeof oid) == static_cast<ssize_t>(sizeof oid)) acked.insert(oid);
  ::close(p.ids);
  return acked;
}
void end(Primary& p, bool kill) {
  if (kill) ::kill(p.pid, SIGKILL);
  int st = 0;
  CHECK_EQ(::waitpid(p.pid, &st, 0), p.pid);
  if (!kill) CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
}
bool verified(const std::string& d) {
  u64 id = 0;
  return read_lease_authority(d, id) == AuthorityRead::OK;
}
bool wait_verified(const std::string& d) {
  for (int k = 0; k < 300 && !verified(d); ++k) ::usleep(20000);
  return verified(d);
}
int reissued_after_promotion(Engine& s, const std::set<ObjectID>& acked, const char* what) {
  int reissued = 0;
  (void)s.promote();
  for (int k = 0; k < 8; ++k) reissued += acked.count(good(s, static_cast<u16>(k % kShards)));
  std::printf("  %s: promoted, %d of 8 new IDs were acknowledged by the old primary\n", what, reissued);
  return reissued;
}
// Promotion refused before anything changed; or, if not refused, no ID the
// old primary acknowledged issued again.
void refused_or_distinct(Engine& s, const std::set<ObjectID>& acked, const char* what, const char* why) {
  try {
    CHECK_EQ(reissued_after_promotion(s, acked, what), 0);
    CHECK(!"promotion refused");
  } catch (const std::exception& ex) {
    std::printf("  promote refused (%s): %s\n", what, ex.what());
    CHECK(std::string(ex.what()).find(why) != std::string::npos);
    CHECK_EQ(s.term(), 0u);
  }
}
std::string read_reply(int fd, std::size_t want) {
  std::string got;
  char b[256];
  timeval tv{3, 0};
  ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
  while (got.size() < want) {
    const ssize_t r = ::recv(fd, b, sizeof b, 0);
    if (r <= 0) break;
    got.append(b, static_cast<std::size_t>(r));
  }
  return got;
}
int dial(u16 port) {
  const int fd = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(port);
  a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  for (int k = 0; k < 200; ++k) {
    if (::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof a) == 0) return fd;
    ::usleep(20000);
  }
  CHECK(!"connect");
  return -1;
}
const char* kUnverified = "never verified its lease authority";

void pair() {
  const u16 port = free_ports(20000, 30000, kShards);
  const u16 nowhere = free_ports(30000, 34000, kShards);

  // The reproduction: the primary on A acknowledges creates its standby never
  // receives; the standby names B, or A, but never met a primary.
  // B gives the same blocks A gave the primary, as two fresh authorities would.
  std::string pd = tmp();
  const u64 a_first = g_next;
  Primary p = start_primary(pd, true, kId, nowhere, 0, 8, false);
  const std::set<ObjectID> acked = acked_by(p);
  end(p, false);
  CHECK_EQ(acked.size(), u64{8});
  g_space = space_of(pd);
  for (const u64 named : {u64{0}, kOtherId, kId}) {
    const std::string sd = tmp();
    g_id = named == 0 ? kOtherId : named;
    Engine::Config c = standby(sd, true, port, false);
    c.lease_authority = named;
    if (named == 0) {
      CHECK(start_refused(c, "standby naming no authority", kNoAuthority));
    } else {
      {
        const u64 next = g_next;
        if (named == kOtherId) g_next = a_first;
        Engine s(c);
        s.start();
        refused_or_distinct(s, acked, named == kId ? "never met a primary, names A" : "never met a primary, names B",
                            kUnverified);
        s.stop();
        g_next = std::max(g_next, next);
      }
      CHECK(!verified(sd));
      CHECK(start_refused(config(sd, false), "its directory as a primary", kUnverified));
    }
    rm(sd);
  }
  g_id = kId;

  // Connected, naming B against a primary naming A: the standby refuses the
  // handshake, records nothing, and is not promoted.
  {
    const std::string sd = tmp();
    Engine::Config c = standby(sd, true, port, false);
    c.lease_authority = kOtherId;
    Engine s(c);
    s.start();
    const u64 a_next = g_next;
    Primary q = start_primary(pd, false, kId, port, 0, 8, true);
    const std::set<ObjectID> acked_q = acked_by(q);
    ::usleep(300000);
    end(q, true);
    CHECK(!verified(sd));
    const u64 next = g_next;
    g_id = kOtherId;
    g_next = a_next;
    refused_or_distinct(s, acked_q, "met a primary naming A, names B", kUnverified);
    g_id = kId;
    g_next = std::max(g_next, next);
    s.stop();
    rm(sd);
  }

  // Both name A: the handshake records it; restarted later (the primary gone,
  // having acknowledged creates the standby never got), it is promoted on A
  // above the primary's blocks.
  {
    const std::string sd = tmp();
    {
      Engine s(standby(sd, true, port, false));
      s.start();
      Primary q = start_primary(pd, false, kId, port, 0, 0, true);
      (void)acked_by(q);
      CHECK(wait_verified(sd));
      end(q, true);
      s.stop();
    }
    Primary q = start_primary(pd, false, kId, nowhere, 0, 8, false);
    const std::set<ObjectID> acked_q = acked_by(q);
    end(q, false);
    Engine s(standby(sd, false, port));
    s.start();
    CHECK_EQ(reissued_after_promotion(s, acked_q, "verified, restarted, promoted on A"), 0);
    s.stop();
    // A directory that verified A refuses a standby start naming B.
    Engine::Config b = standby(sd, false, port);
    b.lease_authority = kOtherId;
    CHECK(start_refused(b, "a verified directory as a standby naming B", kNotDirs));
    rm(sd);
  }

  // Seeding: the primary on A refuses a standby naming B, and the standby
  // checks the primary's; a seed from A records A.
  {
    const u16 seed = free_ports(34000, 38000, 1);
    Primary q = start_primary(pd, false, kId, nowhere, seed, 0, true);
    (void)acked_by(q);
    const std::string sb = tmp();
    Engine::Config c = standby(sb + "/s", false, port);
    c.seed_from = "127.0.0.1:" + std::to_string(seed);
    c.lease_authority = kOtherId;
    CHECK(start_refused(c, "seeded from a primary naming A, names B", "names another lease authority"));
    CHECK(!verified(sb + "/s"));
    c.lease_authority = kId;
    {
      Engine s(c);
      s.start();
      CHECK(verified(sb + "/s"));
      s.stop();
    }
    // Old protocol versions: a seed request of the previous version gets no
    // header, and does not hold the seed server (it answers the next one).
    const int fd = dial(seed);
    char old_req[24] = {'S', 'N', 'C', 'S', 'E', 'E', 'D', '2'};  // SNCSEED2's request
    CHECK(::send(fd, old_req, sizeof old_req, 0) == static_cast<ssize_t>(sizeof old_req));
    // A request naming B, the old one still open: status 4, no files.
    const int fb = dial(seed);
    SeedRequest req{};
    std::memcpy(req.magic, kSeedMagic, 8);
    req.lease_authority = kOtherId;
    CHECK(::send(fb, &req, sizeof req, 0) == static_cast<ssize_t>(sizeof req));
    const std::string hdr = read_reply(fb, sizeof(SeedHeader) + 1);
    CHECK_EQ(hdr.size(), sizeof(SeedHeader));
    SeedHeader h;
    std::memcpy(&h, hdr.data(), sizeof h);
    CHECK_EQ(h.status, 4u);
    ::close(fb);
    CHECK(read_reply(fd, 1).empty());
    ::close(fd);
    end(q, true);
    // A seed source answering for B, or of the previous version: the standby naming A refuses it.
    for (const bool old : {false, true}) {
      const u16 fake = free_ports(38000, 42000, 1);
      const int ls = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
      const int one = 1;
      ::setsockopt(ls, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
      sockaddr_in a{};
      a.sin_family = AF_INET;
      a.sin_port = htons(fake);
      a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
      CHECK(::bind(ls, reinterpret_cast<sockaddr*>(&a), sizeof a) == 0 && ::listen(ls, 4) == 0);
      std::thread server([ls, old] {
        const int c = ::accept(ls, nullptr, nullptr);
        if (c < 0) return;
        (void)read_reply(c, sizeof(SeedRequest));
        SeedHeader h{};
        std::memcpy(h.magic, kSeedMagic, 8);
        if (old) h.magic[7] = '2';
        h.seq = 1;
        h.next_lease = kFirstBlockLease;
        h.history[0] = 1;
        h.lease_authority = kOtherId;
        (void)!::send(c, &h, sizeof h, 0);
        ::close(c);
      });
      const std::string fd2 = tmp();
      Engine::Config f = standby(fd2 + "/s", false, port);
      f.seed_from = "127.0.0.1:" + std::to_string(fake);
      CHECK(start_refused(f, old ? "seed source of the previous version" : "seed source naming B",
                          old ? "no answer" : "names another lease authority"));
      server.join();
      ::close(ls);
      CHECK(!verified(fd2 + "/s"));
      rm(fd2);
    }
    rm(sb);
  }
  {
    const std::string sd = tmp();
    Engine s(standby(sd, true, port, false));
    s.start();
    const int fd = dial(port);
    char old_hello[56] = {'S', 'N', 'C', 'R', 'E', 'P', 'L', '2'};
    CHECK(::send(fd, old_hello, sizeof old_hello, 0) == static_cast<ssize_t>(sizeof old_hello));
    const std::string ack = read_reply(fd, sizeof(repl::HelloAck));
    CHECK(ack.size() >= 12 && std::memcmp(ack.data(), repl::kMagic, 8) == 0);
    u32 status = 0;
    std::memcpy(&status, ack.data() + 8, 4);
    CHECK(status != 0);
    ::close(fd);
    CHECK(!verified(sd));
    s.stop();
    rm(sd);
  }
  // A standby that answers the handshake naming another authority: the
  // primary ships it nothing.
  {
    const int ls = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
    const int one = 1;
    ::setsockopt(ls, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(::bind(ls, reinterpret_cast<sockaddr*>(&a), sizeof a) == 0 && ::listen(ls, 4) == 0);
    Primary q = start_primary(pd, false, kId, port, 0, 0, true);
    const int c = ::accept(ls, nullptr, nullptr);
    CHECK(c >= 0);
    CHECK_EQ(read_reply(c, sizeof(repl::Hello)).size(), sizeof(repl::Hello));
    repl::HelloAck ack{};
    std::memcpy(ack.magic, repl::kMagic, 8);
    ack.next_lsn = 1;
    ack.lease_authority = kOtherId;
    CHECK(::send(c, &ack, sizeof ack, 0) == static_cast<ssize_t>(sizeof ack));
    CHECK(read_reply(c, 1).empty());  // closed: no records
    ::close(c);
    ::close(ls);
    end(q, true);
  }
  // A never-verified standby's directory whose role file is damaged or gone
  // still does not start as a primary.
  for (const bool gone : {false, true}) {
    const std::string sd = tmp();
    {
      Engine s(standby(sd, true, port, false));
      s.start();
      s.stop();
    }
    if (gone) {
      CHECK_EQ(::unlink((sd + "/role").c_str()), 0);
    } else {
      put(sd + "/role", "garbage\n");
    }
    CHECK(start_refused(config(sd, false), gone ? "role file gone" : "role file damaged", "never verified"));
    rm(sd);
  }
  // A file left in a directory without a space is no evidence.
  {
    const std::string sd = tmp();
    write_lease_authority(sd, kId);
    Engine s(standby(sd, true, port, false));
    s.start();
    CHECK(!verified(sd));
    refused_or_distinct(s, acked, "a leftover file in a new directory", kUnverified);
    s.stop();
    rm(sd);
  }
  // A standby that has not verified its authority serves no seed (it would
  // pass on an authority nobody verified).
  {
    const u16 seed = free_ports(42000, 46000, 1);
    const std::string sd = tmp();
    Engine::Config c = standby(sd, true, port, false);
    c.seed_port = seed;
    {
      Engine s(c);
      s.start();
      Primary q = start_primary(pd, false, kId, port, 0, 0, true);
      (void)acked_by(q);
      CHECK(wait_verified(sd));
      end(q, true);
      s.stop();
    }
    CHECK_EQ(::unlink((sd + "/lease_authority").c_str()), 0);
    c.init = false;
    Engine s(c);
    s.start();
    for (const bool verified_again : {false, true}) {
      if (verified_again) {
        Primary q = start_primary(pd, false, kId, port, 0, 0, true);
        (void)acked_by(q);
        CHECK(wait_verified(sd));
        end(q, true);
      }
      const int fd = dial(seed);
      SeedRequest req{};
      std::memcpy(req.magic, kSeedMagic, 8);
      req.lease_authority = kId;
      CHECK(::send(fd, &req, sizeof req, 0) == static_cast<ssize_t>(sizeof req));
      const std::string hdr = read_reply(fd, sizeof(SeedHeader));
      CHECK(hdr.size() >= sizeof(SeedHeader));
      SeedHeader h;
      std::memcpy(&h, hdr.data(), sizeof h);
      std::printf("  seed from a standby %s: status %u\n", verified_again ? "verified" : "not verified", h.status);
      CHECK(verified_again ? h.status != 3 : h.status == 3);
      ::close(fd);
    }
    s.stop();
    rm(sd);
  }
  // The record damaged, or naming another authority than the superblock: refused.
  {
    const std::string sd = tmp();
    { Engine s(standby(sd, true, port)); s.start(); s.stop(); }
    put(sd + "/lease_authority", "garbage");
    CHECK(start_refused(standby(sd, false, port), "damaged record", "damaged lease_authority file"));
    write_lease_authority(sd, kOtherId);
    set_authority(sd, kId);
    CHECK(start_refused(standby(sd, false, port), "record and superblock disagree", kNotDirs));
    rm(sd);
  }
  // A primary's directory from before role files and identities (role and
  // superblock authority gone) that took blocks: refused even when the
  // operator adopts it (N2); the same directory role-tracked but with its
  // role file lost is refused as a possible standby's (no evidence).
  for (const bool tracked : {false, true}) {
    const std::string d = tmp();
    { Engine e(config(d, true)); e.start(); good(e); e.stop(); }
    Superblock sb = *read_superblock(d);
    sb.lease_authority = 0;
    sb.flags = tracked ? kSbRoleTracked : 0;
    for (int k = 0; k < 2; ++k) {  // both copies
      ++sb.generation;
      write_superblock(d, sb);
    }
    CHECK_EQ(::unlink((d + "/role").c_str()), 0);
    Engine::Config c = config(d, false);
    if (!tracked) c.adopt_role = Engine::Config::AdoptRole::PRIMARY;
    if (tracked) {
      CHECK(start_refused(c, "role-tracked, role lost, no evidence", "never verified"));
    } else {
      CHECK(start_refused(c, "a legacy primary's directory that took blocks, adopted", "held a lease block (N2)"));
    }
    rm(d);
  }
  // L1-F: a directory that took blocks from B, then was a standby of the
  // primary on A naming B (refused, never verified), its role file lost or
  // damaged: not started as a primary on B, which gives the primary's blocks.
  for (const bool gone : {false, true}) {
    const std::string sd = tmp();
    g_id = kOtherId;
    {
      Engine::Config c = config(sd, true);
      c.init_uuid = space_of(pd);  // pd's space, created on B as before N1 (P8): RL-B
      c.init_uuid_from_map = true;
      Engine e(c);
      e.start();
      e.stop();
    }
    CHECK_EQ(read_superblock(sd)->lease_authority, kOtherId);
    g_id = kId;
    const u64 a_next = g_next;
    {
      Engine::Config c = standby(sd, false, port);
      c.lease_authority = kOtherId;
      Engine s(c);
      s.start();
      Primary q = start_primary(pd, false, kId, nowhere, 0, 8, false);
      const std::set<ObjectID> acked_q = acked_by(q);
      end(q, false);
      Primary r = start_primary(pd, false, kId, port, 0, 0, true);
      (void)acked_by(r);
      ::usleep(300000);
      end(r, true);
      s.stop();
      CHECK(!verified(sd));
      if (gone) {
        CHECK_EQ(::unlink((sd + "/role").c_str()), 0);
      } else {
        put(sd + "/role", "garbage\n");
      }
      g_id = kOtherId;
      const u64 next = g_next;
      g_next = a_next;
      Engine::Config b = config(sd, false);
      b.lease_authority = kOtherId;
      try {
        Engine e(b);
        e.start();
        int reissued = 0;
        for (int k = 0; k < 8; ++k) reissued += acked_q.count(good(e, static_cast<u16>(k % kShards)));
        std::printf("  L1-F (role %s): started on B, %d of 8 new IDs were acknowledged by the primary on A\n",
                    gone ? "gone" : "damaged", reissued);
        e.stop();
        CHECK(!"start refused");
      } catch (const std::exception& ex) {
        std::printf("  refused (L1-F, role %s): %s\n", gone ? "gone" : "damaged", ex.what());
        CHECK(std::string(ex.what()).find("never verified") != std::string::npos);
      }
      g_next = std::max(g_next, next);
      g_id = kId;
    }
    rm(sd);
  }
  rm(pd);
  g_next += u64{1} << 24;
  std::printf("pair: unverified standbys (never met a primary, or one naming another authority) not promoted; "
              "a verified one is, with no acknowledged ID again; seeds and old protocol versions refused\n");
}


// R-RL-2 (docs/AFR_ROLE_LOSS_R_RL2_IMPL.md): a primary records its authority at
// its first accepted HelloAck; a start as a standby from any other role removes
// the record first. B hands out A's blocks where a case needs it.
Engine::Config standby_of(const std::string& d, bool init, u16 port, u64 named) {
  Engine::Config c = config(d, init);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.init_uuid = g_space;
  c.replica_port = port;
  c.lease_authority = named;
  return c;
}
// p: a primary on B whose standby (in sb) connected; both record B. Returns
// the IDs of `creates` acknowledged creates.
std::set<ObjectID> primary_met_standby(const std::string& p, const std::string& sb, int creates = 0) {
  const u16 port = free_ports(30000, 34000, kShards);
  Primary b = start_primary(p, true, kOtherId, port, 0, creates, true);
  const std::set<ObjectID> acked = acked_by(b);
  CHECK_EQ(acked.size(), static_cast<u64>(creates));
  g_space = space_of(p);
  Engine s(standby_of(sb, true, port, kOtherId));
  s.start();
  CHECK(wait_verified(sb));
  CHECK(wait_verified(p));
  end(b, true);
  s.stop();
  return acked;
}
// pa: a primary on A of p's space (RL-B, as created before N1).
std::set<ObjectID> primary_on_a(const std::string& pa, const std::string& p) {
  Primary q = start_primary(pa, true, kId, free_ports(34000, 38000, kShards), 0, 8, false, space_of(p));
  const std::set<ObjectID> acked = acked_by(q);
  end(q, false);
  CHECK_EQ(acked.size(), u64{8});
  return acked;
}
// d as a standby of the primary on A naming B: refused both ways.
void standby_toward_a(const std::string& d, const std::string& pa) {
  const u16 port = free_ports(20000, 30000, kShards);
  Engine s(standby_of(d, true, port, kOtherId));  // snc_server always passes init
  s.start();
  Primary r = start_primary(pa, false, kId, port, 0, 0, true);
  ::usleep(300000);
  end(r, true);
  s.stop();
  CHECK(!verified(pa));  // T10: a refused HelloAck records nothing
}
enum class Loss { LEFT, GONE, DAMAGED };
const char* loss_name(Loss l) { return l == Loss::LEFT ? "left" : l == Loss::GONE ? "gone" : "damaged"; }
void lose_role(const std::string& d, Loss l) {
  if (l == Loss::GONE) CHECK_EQ(::unlink((d + "/role").c_str()), 0);
  if (l == Loss::DAMAGED) put(d + "/role", "garbage\n");
}
// d as a primary on B; with `from` B gives those blocks. -1 refused, else
// how many of 8 new IDs are in `acked`.
int start_on_b(const std::string& d, u64 from, const std::set<ObjectID>& acked) {
  g_id = kOtherId;
  const u64 next = g_next;
  if (from != 0) g_next = from;
  int reissued = -1;
  try {
    Engine::Config c = config(d, false);
    c.lease_authority = kOtherId;
    Engine e(c);
    e.start();
    reissued = 0;
    for (int k = 0; k < 8; ++k) reissued += acked.count(good(e, static_cast<u16>(k % kShards)));
    e.stop();
    std::printf("    started, %d of 8 new IDs were acknowledged by the primary on A\n", reissued);
  } catch (const std::exception& ex) {
    std::printf("    refused: %s\n", ex.what());
    CHECK(std::string(ex.what()).find(kUnverified) != std::string::npos);
  }
  g_next = std::max(g_next, next) + (u64{1} << 24);
  g_id = kId;
  return reissued;
}
// A standby start of d that dies at `point`, or aborts; returns the status.
int standby_start_dies(const std::string& d, u8 point, u64 named = kOtherId) {
  std::fflush(stdout);
  const pid_t child = ::fork();
  CHECK(child >= 0);
  if (child == 0) {
    ::prctl(PR_SET_PDEATHSIG, SIGKILL);
    Engine::Config c = standby_of(d, true, free_ports(20000, 30000, kShards), named);
    c.debug_role_crash = point;
    Engine s(c);
    s.start();
    _exit(0);
  }
  int st = 0;
  CHECK_EQ(::waitpid(child, &st, 0), child);
  return st;
}

void role_loss() {
  // T1 RL-A: a primary on B that met its standby, then a standby toward A
  // naming B, role left, lost or damaged: refused, no ID of A's again.
  for (const Loss l : {Loss::LEFT, Loss::GONE, Loss::DAMAGED}) {
    const std::string p = tmp(), sb = tmp(), pa = tmp();
    primary_met_standby(p, sb);
    const u64 a_next = g_next;
    const std::set<ObjectID> acked = primary_on_a(pa, p);
    standby_toward_a(p, pa);
    lose_role(p, l);
    std::printf("  T1 RL-A, role %s:\n", loss_name(l));
    CHECK_EQ(start_on_b(p, a_next, acked), -1);
    rm(p), rm(sb), rm(pa);
  }
  // T2 the recovery: the same primary, no standby period, role lost or
  // damaged: starts through the barrier, no acknowledged ID again; an
  // authority handing its old blocks again is refused. T3: one that never
  // met a standby stays refused.
  for (const Loss l : {Loss::GONE, Loss::DAMAGED}) {
    const std::string p = tmp(), sb = tmp(), q = tmp();
    const u64 before = g_next;
    const std::set<ObjectID> acked = primary_met_standby(p, sb, 8);
    lose_role(p, l);
    {
      g_id = kOtherId;
      g_next = before;
      Engine::Config c = config(p, false);
      c.lease_authority = kOtherId;
      bool started = false;
      try {
        Engine e(c);
        e.start();
        started = true;
        e.stop();
      } catch (const std::exception& ex) {
        std::printf("  T2 its own blocks handed out again, role %s: refused: %s\n", loss_name(l), ex.what());
      }
      CHECK(!started);
      CHECK(slurp(p + "/role") != "primary\n");
      g_id = kId;
    }
    g_next = before + (u64{1} << 24);
    CHECK_EQ(start_on_b(p, 0, acked), 0);
    CHECK(slurp(p + "/role") == "primary\n");
    Primary q0 = start_primary(q, true, kOtherId, free_ports(34000, 38000, kShards), 0, 0, false);
    (void)acked_by(q0);
    end(q0, false);
    CHECK(!verified(q));
    lose_role(q, l);
    std::printf("  T3 never met a standby, role %s:\n", loss_name(l));
    CHECK_EQ(start_on_b(q, 0, {}), -1);
    std::printf("  T2 met its standby, role %s: started\n", loss_name(l));
    rm(p), rm(sb), rm(q);
  }
  // T4 a crash after the removal, before role "standby": the old role holds;
  // an ordinary primary restart. T5 a crash after role "standby": no record,
  // refused as a primary.
  {
    const std::string p = tmp(), sb = tmp();
    primary_met_standby(p, sb);
    const int st = standby_start_dies(p, 1);
    CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 9);
    CHECK(slurp(p + "/role") == "primary\n");
    CHECK(!verified(p));
    CHECK_EQ(start_on_b(p, 0, {}), 0);
    std::printf("  T4 crash before role standby: role primary, no record, restarted as a primary\n");
    const int st2 = standby_start_dies(p, 2);
    CHECK(WIFEXITED(st2) && WEXITSTATUS(st2) == 9);
    CHECK(slurp(p + "/role") == "standby\n");
    CHECK(!verified(p));
    std::printf("  T5 crash after role standby:\n");
    CHECK_EQ(start_on_b(p, 0, {}), -1);
    rm(p), rm(sb);
  }
  // T6 the same crashes from a missing or malformed role: never a primary.
  for (const Loss l : {Loss::GONE, Loss::DAMAGED}) {
    for (const u8 point : {u8{1}, u8{2}}) {
      const std::string p = tmp(), sb = tmp();
      primary_met_standby(p, sb);
      lose_role(p, l);
      const int st = standby_start_dies(p, point);
      CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 9);
      CHECK(!verified(p));
      std::printf("  T6 role %s, crash %u:\n", loss_name(l), point);
      CHECK_EQ(start_on_b(p, 0, {}), -1);
      rm(p), rm(sb);
    }
  }
  // T7 the removal fails: the start stops, the role is unchanged.
  {
    const std::string p = tmp(), sb = tmp();
    primary_met_standby(p, sb);
    CHECK_EQ(::unlink((p + "/lease_authority").c_str()), 0);
    CHECK_EQ(::mkdir((p + "/lease_authority").c_str(), 0755), 0);
    put(p + "/lease_authority/x", "x");
    const int st = standby_start_dies(p, 0);
    CHECK(WIFSIGNALED(st) && WTERMSIG(st) == SIGABRT);
    CHECK(slurp(p + "/role") == "primary\n");
    std::printf("  T7 removal fails: start aborted, role primary\n");
    rm(p), rm(sb);
  }
  // T10 a HelloAck refused with the primary's own ID (another space) records
  // nothing.
  {
    const std::string q = tmp(), sb = tmp();
    const u16 port = free_ports(30000, 34000, kShards);
    Engine::Config c = standby_of(sb, true, port, kOtherId);
    c.init_uuid = Uuid{9, 9, 9};
    Engine s(c);
    s.start();
    Primary b = start_primary(q, true, kOtherId, port, 0, 0, true);
    ::usleep(300000);
    end(b, true);
    s.stop();
    CHECK(!verified(q));
    std::printf("  T10 refused HelloAck naming the same authority: no record\n");
    rm(q), rm(sb);
  }
  // T8 a standby restarted as a standby keeps its record and starts as a
  // primary. T9 the former primary then rejoins it: no record until the
  // handshake, then recorded again.
  {
    const std::string p = tmp(), sb = tmp();
    const std::set<ObjectID> acked = primary_met_standby(p, sb, 8);
    { Engine s(standby_of(sb, false, free_ports(20000, 30000, kShards), kOtherId)); s.start(); s.stop(); }
    CHECK(verified(sb));
    CHECK(slurp(sb + "/role") == "standby\n");
    g_next += u64{1} << 24;  // past the blocks the primary's child took
    CHECK_EQ(start_on_b(sb, 0, acked), 0);  // promoted with no new handshake
    CHECK(slurp(sb + "/role") == "primary\n");
    const u16 port = free_ports(30000, 34000, kShards);
    Engine s(standby_of(p, false, port, kOtherId));
    s.start();
    CHECK(!verified(p));
    std::fflush(stdout);
    const pid_t child = ::fork();
    CHECK(child >= 0);
    if (child == 0) {
      ::prctl(PR_SET_PDEATHSIG, SIGKILL);
      g_id = kOtherId;
      Engine::Config c = config(sb, false);
      c.lease_authority = kOtherId;
      c.replica_host = "127.0.0.1";
      c.replica_port = port;
      c.replica_sync = false;
      Engine e(c);
      e.start();
      while (true) ::pause();
    }
    CHECK(wait_verified(p));
    ::kill(child, SIGKILL);
    int st = 0;
    CHECK_EQ(::waitpid(child, &st, 0), child);
    s.stop();
    std::printf("  T8 standby restarted keeps its record, starts as a primary; T9 the old primary rejoins: "
                "recorded only at the handshake\n");
    rm(p), rm(sb);
  }
  // T11 AFR-R-45: a refused standby start leaves a primary's directory as it
  // was (role, record, superblocks), and it starts again as a primary.
  {
    const std::string p = tmp(), sb = tmp(), pa = tmp();
    primary_met_standby(p, sb, 8);
    (void)primary_on_a(pa, p);
    const auto untouched = [](const std::string& d, const Sbs& before, bool record) {
      CHECK(slurp(d + "/role") == "primary\n");
      CHECK_EQ(verified(d), record);
      const Sbs now = save(d);
      CHECK(now.a == before.a && now.b == before.b);
    };
    const u16 port = free_ports(20000, 30000, kShards);
    Sbs before = save(p);
    CHECK(start_refused(standby_of(p, true, port, kId), "T11 replicated primary, wrong authority", kNotDirs));
    untouched(p, before, true);
    before = save(pa);
    CHECK(start_refused(standby_of(pa, true, port, kOtherId), "T11 lone primary, wrong authority", kNotDirs));
    untouched(pa, before, false);
    const std::string hist = slurp(p + "/history");
    CHECK_EQ(::unlink((p + "/history").c_str()), 0);
    before = save(p);
    CHECK(start_refused(standby_of(p, true, port, kOtherId), "T11 no history file", "no history file"));
    untouched(p, before, true);
    put(p + "/history", hist);
    CHECK_EQ(start_on_b(p, 0, {}), 0);
    { Engine e(config(pa, false)); e.start(); e.stop(); }
    // A record about to be removed refuses nothing: damaged, or naming
    // another authority than the superblock.
    put(p + "/lease_authority", "garbage\n");
    write_lease_authority(pa, kOtherId);
    for (const auto& [d, named] : {std::pair{p, kOtherId}, std::pair{pa, kId}}) {
      Engine s(standby_of(d, true, port, named));
      s.start();
      s.stop();
      CHECK(slurp(d + "/role") == "standby\n");
      CHECK(!verified(d));
    }
    std::printf("  T11 refused standby starts: role, record and superblocks unchanged; both start as primaries; "
                "a damaged or foreign record does not refuse an entry into the standby role\n");
    rm(p), rm(sb), rm(pa);
  }
  // T12 AFR-R-45: a standby start that gets past every check but cannot
  // listen on its replica port leaves the directory as it was.
  {
    const std::string p = tmp(), sb = tmp(), pa = tmp();
    primary_met_standby(p, sb, 8);
    (void)primary_on_a(pa, p);
    const u16 port = free_ports(20000, 30000, kShards);
    const int blocker = repl::listen_on("127.0.0.1", port);
    CHECK(blocker >= 0);
    for (const auto& [d, named, record] : {std::tuple{p, kOtherId, true}, std::tuple{pa, kId, false}}) {
      const Sbs before = save(d);
      CHECK(start_refused(standby_of(d, true, port, named), "T12 replica port in use", "standby cannot listen"));
      CHECK(slurp(d + "/role") == "primary\n");
      CHECK_EQ(verified(d), record);
      const Sbs now = save(d);
      CHECK(now.a == before.a && now.b == before.b);
    }
    ::close(blocker);
    CHECK_EQ(start_on_b(p, 0, {}), 0);
    { Engine e(config(pa, false)); e.start(); e.stop(); }
    std::printf("  T12 standby start with its replica port in use: refused before any write; both start as primaries\n");
    rm(p), rm(sb), rm(pa);
  }
  // T13 AFR-R-45: a legacy directory whose standby start dies before its
  // role write stays untracked (not "tracked, role missing"); once the start
  // completes, it is tracked with role "standby".
  {
    const std::string d = tmp();
    { Engine e(config(d, true)); e.start(); e.stop(); }
    Superblock sb = *read_superblock(d);
    sb.flags = 0;
    for (int k = 0; k < 2; ++k) {
      ++sb.generation;
      write_superblock(d, sb);
    }
    CHECK_EQ(::unlink((d + "/role").c_str()), 0);
    const int st = standby_start_dies(d, 1, g_id);
    CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 9);
    CHECK(::access((d + "/role").c_str(), F_OK) != 0);
    CHECK(!(read_superblock(d)->flags & kSbRoleTracked));
    { Engine s(standby_of(d, true, free_ports(20000, 30000, kShards), g_id)); s.start(); s.stop(); }
    CHECK(slurp(d + "/role") == "standby\n");
    CHECK(read_superblock(d)->flags & kSbRoleTracked);
    std::printf("  T13 legacy directory, standby start dies before the role write: still untracked; "
                "a completed start tracks it as a standby\n");
    rm(d);
    // A fresh standby directory writes its role before its first superblock,
    // as before: one that dies there holds nothing and starts as a primary.
    const std::string f = tmp();
    const int fs = standby_start_dies(f, 1, g_id);
    CHECK(WIFEXITED(fs) && WEXITSTATUS(fs) == 9);
    CHECK(!read_superblock(f));
    { Engine e(config(f, true)); e.start(); e.stop(); }
    std::printf("  T13 fresh standby directory, same crash: starts as a primary\n");
    rm(f);
  }
  std::printf("role_loss: R-RL-2 T1-T13 hold\n");
}
}  // namespace

// AD-0, AD-1 (docs/AFR_CLUSTER_ADMISSION.md 4): a directory that minted from
// its own counter never takes a block, in any role; refused before anything
// is written or asked of the authority.
std::map<std::string, std::string> files(const std::string& d) {
  std::map<std::string, std::string> m;
  for (const auto& e : std::filesystem::recursive_directory_iterator(d)) {
    m[e.path().string()] = e.is_regular_file() ? slurp(e.path().string()) : "<dir>";
  }
  return m;
}
const char* kCounter = "minted IDs from its own counter";
const char* kSpent = "would reach the lease-block range";
bool refused_untouched(const Engine::Config& c, const char* what, const char* why) {
  const auto before = files(c.data_dir);
  g_calls = 0;
  const bool r = start_refused(c, what, why);
  CHECK_EQ(g_calls, 0);
  CHECK(files(c.data_dir) == before);
  return r;
}
void set_counter(const std::string& d, u64 next) {
  Superblock sb = *read_superblock(d);
  sb.lease_lo = sb.lease_hi = 0;
  sb.next_lease = next;
  ++sb.generation;
  write_superblock(d, sb);
}
std::string counter_dir(int creates) {
  const std::string d = tmp();
  Engine e(config(d, true, false));
  e.start();
  std::vector<ObjectID> ids;
  for (int k = 0; k < creates; ++k) ids.push_back(good(e, static_cast<u16>(k % kShards), 0));
  for (std::size_t k = 0; k < ids.size(); k += 2) del(e, ids[k], static_cast<u16>(k % kShards));
  if (creates) (void)e.checkpoint();
  e.stop();
  return d;
}
void admission() {
  const u16 port = free_ports(20000, 30000, kShards);
  // AD-T1: creates, deletes, a checkpoint; every lease-block start refused.
  const std::string c = counter_dir(8);
  CHECK(refused_untouched(config(c, false), "AD-T1 primary with blocks", kCounter));
  CHECK(refused_untouched(standby(c, false, port), "AD-T1 --standby", kCounter));
  CHECK(slurp(c + "/role") == "primary\n");
  {
    Superblock sb = *read_superblock(c);
    sb.flags &= static_cast<u16>(~kSbRoleTracked);
    ++sb.generation;
    write_superblock(c, sb);
    ::unlink((c + "/role").c_str());
    Engine::Config a = config(c, false);
    a.adopt_role = Engine::Config::AdoptRole::PRIMARY;
    int asked = 0;
    a.adopt_primary_check = [&asked](const Uuid&, u64) { ++asked; };
    CHECK(refused_untouched(a, "AD-T1 legacy --adopt-role primary", kCounter));
    CHECK_EQ(asked, 0);
  }
  // AD-T6: two counter directories as the groups of one cluster.
  const std::string c2 = counter_dir(8);
  for (u16 g = 0; g < 2; ++g) {
    Engine::Config m = config(g == 0 ? c : c2, false);
    m.adopt_role = g == 0 ? Engine::Config::AdoptRole::PRIMARY : Engine::Config::AdoptRole::NONE;
    for (u16 k = 0; k < 2; ++k) {
      ClusterGroup grp;
      grp.n_shards = kShards;
      grp.members.push_back({"127.0.0.1", 1, 0});
      m.cluster.push_back(grp);
    }
    m.group_id = g;
    m.lease_authority = kId;
    CHECK(refused_untouched(m, "AD-T6 counter directory as a cluster group", kCounter));
  }
  rm(c);
  rm(c2);
  // AD-T3: started once, nothing created.
  const std::string c3 = counter_dir(0);
  CHECK(refused_untouched(config(c3, false), "AD-T3 counter start, no creates", kCounter));
  rm(c3);
  {
    const std::string d = tmp();
    Engine::Config one_shard = config(d, true, false);
    one_shard.runtime.n_shards = 1;
    { Engine e(one_shard); e.start(); e.stop(); }
    CHECK_EQ(read_superblock(d)->next_lease, 2u);
    Engine::Config b1 = config(d, false);
    b1.runtime.n_shards = 1;
    CHECK(refused_untouched(b1, "AD-T3 one shard, next_lease 2", kCounter));
    rm(d);
  }
  // AD-T5b: a standby that met its authority, restarted as a counter primary.
  const std::string sd = tmp();
  { Engine e(standby(sd, true, port)); e.start(); e.stop(); }
  CHECK(verified(sd));
  { Engine e(config(sd, false, false)); e.start(); (void)good(e); e.stop(); }
  CHECK(refused_untouched(config(sd, false), "AD-T5b verified ex-standby after counter creates", kCounter));
  {
    // Its counter IDs are not seeded into a standby either.
    Engine::Config src = config(sd, false, false);
    src.lease_authority = kId;
    src.seed_port = free_ports(34000, 38000, 1);
    Engine e(src);
    e.start();
    (void)e.checkpoint();
    const std::string fresh = tmp();
    Engine::Config c = standby(fresh + "/s", true, port, false);
    c.seed_from = "127.0.0.1:" + std::to_string(src.seed_port);
    g_calls = 0;
    CHECK(start_refused(c, "AD-1 seed from a counter primary", "minted IDs from its own counter"));
    CHECK_EQ(g_calls, 0);
    CHECK(!read_superblock(fresh + "/s"));
    CHECK(!std::filesystem::exists(fresh + "/s/ckpt") || std::filesystem::is_empty(fresh + "/s/ckpt"));
    e.stop();
    rm(fresh);
  }
  rm(sd);
  // AD-T4, AD-T5 and the bounds of M: lease_hi 0 with next_lease 1 or above
  // 2^32 (a standby's checkpoint) starts; 2^32 is counter history.
  const std::string b = tmp();
  { Engine e(config(b, true)); e.start(); (void)good(e); e.stop(); }
  { Engine e(config(b, false)); e.start(); e.stop(); }
  set_counter(b, kFirstBlockLease + 1);
  { Engine e(config(b, false)); e.start(); e.stop(); }
  set_counter(b, kFirstBlockLease);
  CHECK(refused_untouched(config(b, false), "AD-T5c next_lease 2^32", kCounter));
  rm(b);
  // AD-T5c: the counter stays below 2^32, at start and after replay.
  const u64 last = kFirstBlockLease - kShards - 1;
  for (u64 next : {last + 1, kFirstBlockLease - 1}) {
    const std::string d = counter_dir(0);
    set_counter(d, next);
    CHECK(start_refused(config(d, false, false), "AD-T5c counter at the bound", kSpent));
    CHECK(refused_untouched(config(d, false), "AD-T5c blocks after the refusal", kCounter));
    rm(d);
  }
  {
    const std::string d = counter_dir(0);
    set_counter(d, last);
    { Engine e(config(d, false, false)); e.start(); e.stop(); }
    CHECK(start_refused(config(d, false, false), "AD-T5c restart after the last start", kSpent));
    CHECK(refused_untouched(config(d, false), "AD-T5c blocks after the refusal", kCounter));
    rm(d);
  }
  // Replayed IDs above the superblock's counter: max_seen + 1 + n < 2^32.
  // From `at`, shard 1 mints at + 1.
  for (u64 at : {kFirstBlockLease - 5, kFirstBlockLease - 4, kFirstBlockLease - 3}) {
    const std::string d = counter_dir(0);
    set_counter(d, at);
    { Engine e(config(d, false, false)); e.start(); CHECK_EQ(good(e, 1).lease(), at + 1); e.stop(); }
    set_counter(d, 2);
    if (at + 2 + kShards < kFirstBlockLease) {
      Engine e(config(d, false, false));
      e.start();
      CHECK_EQ(good(e, 0).lease(), at + 2);
      e.stop();
    } else {
      CHECK(start_refused(config(d, false, false), "AD-T5c replayed ID at the bound", kSpent));
      CHECK(refused_untouched(config(d, false), "AD-T5c blocks after the refusal", kCounter));
    }
    rm(d);
  }
  // The start-up warning, on every counter start.
  {
    const std::string d = tmp();
    char log[] = "/tmp/snc-lease-auth-log-XXXXXX";
    const int fd = ::mkstemp(log);
    std::fflush(stderr);
    const int saved = ::dup(2);
    ::dup2(fd, 2);
    { Engine e(config(d, true, false)); e.start(); e.stop(); }
    std::fflush(stderr);
    const std::size_t first = slurp(log).size();
    { Engine e(config(d, false, false)); e.start(); e.stop(); }
    std::fflush(stderr);
    ::dup2(saved, 2);
    ::close(saved);
    ::close(fd);
    CHECK(slurp(log).find("WARNING: counter mode") < first);
    CHECK(slurp(log).find("WARNING: counter mode", first) != std::string::npos);
    ::unlink(log);
    rm(d);
  }
  std::printf("admission: counter history refused at every lease-block start, untouched; counter bounded below 2^32\n");
}

// AD-2, AD-2a: a first block only on both superblock copies; new directories
// write both.
void damage(const std::string& p) {
  std::string b = slurp(p);
  b[40] ^= 0x5a;
  put(p, b);
}
const char* kOneCopy = "needs both (AD-2)";
bool both_valid(const std::string& d) {
  bool both = false;
  (void)read_superblock(d, &both);
  return both;
}
// A former empty standby run once as a counter primary, killed before any
// checkpoint: its newest copy shows the counter, the other does not.
std::string ad_t2(u16 port) {
  const std::string d = tmp();
  { Engine e(standby(d, true, port)); e.start(); e.stop(); }
  CHECK(both_valid(d));
  const pid_t child = ::fork();
  if (child == 0) {
    Engine e(config(d, false, false));
    e.start();
    std::vector<ObjectID> ids;
    for (int k = 0; k < 4; ++k) ids.push_back(good(e, static_cast<u16>(k % kShards), 0));
    del(e, ids[0], 0);
    ::_exit(0);
  }
  int st = 0;
  CHECK_EQ(::waitpid(child, &st, 0), child);
  CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  const Superblock sb = *read_superblock(d);
  CHECK_EQ(sb.lease_hi, 0u);
  CHECK_EQ(sb.next_lease, 1u + kShards);
  return d;
}
std::string newest_slot(const std::string& d) {
  return d + (read_superblock(d)->generation % 2 ? "/superblock.b" : "/superblock.a");
}
void admission2() {
  const u16 port = free_ports(20000, 30000, kShards);
  // AD-T2d, AD-2a: both copies valid once a first start is up, as a primary
  // (with blocks or without), a standby, or a seeded standby.
  {
    const std::string d = tmp(), c = tmp(), sd = tmp(), seeded = tmp();
    Engine::Config src = config(d, true);
    src.lease_authority = kId;
    src.seed_port = free_ports(34000, 38000, 1);
    for (const Engine::Config& x : {src, config(c, true, false), standby(sd, true, port, false)}) {
      Engine e(x);
      e.start();
      CHECK(both_valid(x.data_dir));
      if (x.seed_port != 0) {
        (void)e.checkpoint();
        Engine::Config f = standby(seeded + "/s", false, port, false);
        f.seed_from = "127.0.0.1:" + std::to_string(src.seed_port);
        f.init_uuid = space_of(d);
        Engine s2(f);
        s2.start();
        CHECK(both_valid(f.data_dir));
        s2.stop();
      }
      e.stop();
    }
    write_lease_authority(sd, kId);
    // Promoted offline, and online.
    { Engine e(config(sd, false)); e.start(); CHECK(good(e).lease() >= kFirstBlockLease); e.stop(); }
    const std::string so = tmp();
    { Engine e(standby(so, true, port)); e.start(); e.stop(); }
    {
      Engine e(standby(so, false, port));
      e.start();
      (void)e.promote();
      CHECK(good(e).lease() >= kFirstBlockLease);
      e.stop();
    }
    for (const auto& x : {d, c, sd, so, seeded}) rm(x);
  }
  // AD-T2, AD-T2c, AD-T2f: the newest copy damaged or removed, the role file
  // as left, removed, damaged; every lease-block start refused, untouched.
  for (const bool removed : {false, true}) {
    for (const char* role : {"left", "removed", "damaged"}) {
      const std::string d = ad_t2(port);
      const std::string n = newest_slot(d);
      if (removed) {
        ::unlink(n.c_str());
      } else {
        damage(n);
      }
      CHECK_EQ(read_superblock(d)->next_lease, 1u);  // the counter is hidden
      if (std::string(role) == "removed") ::unlink((d + "/role").c_str());
      if (std::string(role) == "damaged") put(d + "/role", "prim");
      CHECK(refused_untouched(config(d, false), "AD-T2 primary with blocks", kOneCopy));
      CHECK(refused_untouched(standby(d, false, port), "AD-T2 --standby", kOneCopy));
      if (std::string(role) == "removed") {
        Engine::Config a = standby(d, false, port);
        a.adopt_role = Engine::Config::AdoptRole::STANDBY;
        CHECK(refused_untouched(a, "AD-T2f --adopt-role standby", "never overridden"));
      }
      rm(d);
    }
  }
  // AD-T2e, AD-T2b: one copy (an older binary's directory, or a torn one):
  // refused at a first block; a restart in its own role rewrites it.
  for (const bool torn : {false, true}) {
    const std::string sd = tmp();
    { Engine e(standby(sd, true, port)); e.start(); e.stop(); }
    const std::string n = newest_slot(sd);
    const std::string other = n.back() == 'a' ? sd + "/superblock.b" : sd + "/superblock.a";
    if (torn) {
      damage(other);
    } else {
      ::unlink(other.c_str());
    }
    CHECK(refused_untouched(config(sd, false), "AD-T2e offline promotion, one copy", kOneCopy));
    { Engine e(standby(sd, false, port)); e.start(); e.stop(); }
    CHECK(both_valid(sd));
    { Engine e(config(sd, false)); e.start(); e.stop(); }
    rm(sd);
  }
  // A deposed block primary with a torn older copy rejoins as a standby: not a
  // first block, and nothing older than a block copy can be counter history.
  {
    const std::string d = tmp();
    { Engine e(config(d, true)); e.start(); e.stop(); }
    const std::string n = newest_slot(d);
    damage(n.back() == 'a' ? d + "/superblock.b" : d + "/superblock.a");
    { Engine e(standby(d, false, port)); e.start(); e.stop(); }
    rm(d);
  }
  // One failed read of the newest copy (Codex at 5688eac3): the copy chosen
  // and the count of valid copies come from the same reads; an error other
  // than absence refuses the start.
  for (const int err : {ENOENT, EIO}) {
    const std::string d = ad_t2(port);
    for (const bool as_standby : {true, false}) {
      Engine::Config c = as_standby ? standby(d, false, port) : config(d, false);
      debug_fail_superblock_read_once(newest_slot(d), err);
      CHECK(refused_untouched(c, err == EIO ? "AD-2 newest copy unreadable once" : "AD-2 newest copy absent once",
                              err == EIO ? "cannot read superblock copy" : kOneCopy));
    }
    rm(d);
  }
  // The mirror, lease_hi 0 with a torn older copy: an entering standby start
  // (role file gone) is refused.
  {
    const std::string sd = tmp();
    { Engine e(standby(sd, true, port)); e.start(); e.stop(); }
    const std::string n = newest_slot(sd);
    damage(n.back() == 'a' ? sd + "/superblock.b" : sd + "/superblock.a");
    ::unlink((sd + "/role").c_str());
    CHECK(refused_untouched(standby(sd, false, port), "AD-2 entering standby, lease_hi 0, torn older copy", kOneCopy));
    rm(sd);
  }
  // The newest copy took the first block, the older one did not; the newest
  // lost: refused, the surviving copy has lease_hi 0.
  {
    const std::string sd = tmp();
    { Engine e(standby(sd, true, port)); e.start(); e.stop(); }
    const pid_t child = ::fork();
    if (child == 0) {
      Engine e(config(sd, false));
      e.start();
      ::_exit(0);
    }
    int st = 0;
    CHECK_EQ(::waitpid(child, &st, 0), child);
    CHECK(read_superblock(sd)->lease_hi != 0);
    ::unlink(newest_slot(sd).c_str());
    CHECK_EQ(read_superblock(sd)->lease_hi, 0u);
    CHECK(refused_untouched(config(sd, false), "AD-2 first block lost, older copy lease_hi 0", kOneCopy));
    rm(sd);
  }
  std::printf("admission2: a first block needs both superblock copies; new directories write both\n");
}

// N1 (docs/AFR_SPACE_LINEAGE.md section 4): a new primary's space UUID is generated, or the
// placement map's; any other is refused before anything is written.
const char* kN1 = "never supplied (N1)";
bool n1_refused(const Engine::Config& c, const char* what, const std::set<ObjectID>& acked = {}) {
  const auto before = files(c.data_dir);
  g_calls = 0;
  try {
    Engine e(c);
    e.start();
    int again = 0;
    for (int k = 0; k < 8; ++k) again += static_cast<int>(acked.count(good(e, static_cast<u16>(k % kShards))));
    std::printf("  %s: started, %d of 8 new IDs reissued\n", what, again);
    e.stop();
    return false;
  } catch (const std::exception& ex) {
    std::printf("  refused (%s): %s\n", what, ex.what());
    CHECK_EQ(g_calls, 0);
    CHECK(files(c.data_dir) == before);
    return std::string(ex.what()).find(kN1) != std::string::npos;
  }
}
void n1() {
  // N-1, RL-B at its root: B's primary created with A's space, on another authority that gives
  // it A's blocks (two fresh authorities).
  const std::string pa = tmp(), pb = tmp(), pm = tmp();
  const u64 first = g_next;
  std::set<ObjectID> acked;
  {
    Engine a(config(pa, true));
    a.start();
    for (int k = 0; k < 8; ++k) acked.insert(good(a, static_cast<u16>(k % kShards)));
    a.stop();
  }
  Engine::Config b = config(pb, true);
  b.init_uuid = space_of(pa);
  g_id = kOtherId;
  g_next = first;
  CHECK(n1_refused(b, "N-1 B's new primary with A's space", acked));
  g_id = kId;
  g_next = std::max(g_next, first + (u64{1} << 24));
  // N-3: an Engine whose UUID does not come from the map, with placement callbacks or without.
  const Uuid u{7, 7, 7, 7};
  Engine::Config m = config(pm, true);
  m.init_uuid = u;
  m.placement_sync = [](Placement&) { return false; };
  CHECK(n1_refused(m, "N-3 placement_sync, a UUID not from the map"));
  m.placement_sync = nullptr;
  CHECK(n1_refused(m, "N-3 a supplied UUID, no map"));
  // From the map: created with it (P5). P8: a directory created with a supplied UUID (as before
  // N1) restarts with the same command line.
  m.init_uuid_from_map = true;
  { Engine e(m); e.start(); (void)good(e); e.stop(); }
  CHECK(space_of(pm) == u);
  m.init_uuid_from_map = false;
  { Engine e(m); e.start(); (void)good(e); e.stop(); }
  CHECK(space_of(pm) == u);
  // The superblock read before the lock and the one that creates the space disagree: present
  // at the first, gone at the second. The start is held on a locked WAL file (AFR-R-49 walk)
  // until the directory is emptied.
  {
    const std::string r = tmp();
    { Engine e(config(r, true)); e.start(); e.stop(); }
    rm(r + "/wal");
    rm(r + "/ckpt");
    rm(r + "/io_fence");
    std::filesystem::create_directories(r + "/wal/s000");
    put(r + "/wal/s000/0000000000000000.wal", "");
    const int held = ::open((r + "/wal/s000/0000000000000000.wal").c_str(), O_RDONLY | O_CLOEXEC);
    CHECK(held >= 0 && ::flock(held, LOCK_EX) == 0);
    Engine::Config c = config(r, true);
    c.init_uuid = u;
    c.io_fence_adopt = true;
    std::string err = "started";
    std::thread t([&] {
      try { Engine e(c); e.start(); e.stop(); } catch (const std::exception& ex) { err = ex.what(); }
    });
    for (int ms = 0; ::access((r + "/io_fence").c_str(), F_OK) != 0; ++ms) {
      CHECK(ms < 60'000);
      std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    rm(r + "/superblock.a");
    rm(r + "/superblock.b");
    rm(r + "/wal");
    ::close(held);
    t.join();
    std::printf("  superblock gone after the first read: %s\n", err.c_str());
    CHECK(err.find(kN1) != std::string::npos);
    CHECK(!read_superblock(r));
    rm(r);
  }
  // A standby takes a supplied UUID (E3).
  const std::string sd = tmp();
  { Engine e(standby(sd, true, free_ports(20000, 30000, kShards), false)); e.start(); e.stop(); }
  for (const auto& d : {pa, pb, pm, sd}) rm(d);
  std::printf("N1: a new primary with another space's UUID refused untouched (RL-B root), so is one with a "
              "supplied UUID with placement callbacks or without; the map's UUID and an existing directory's "
              "start; a standby takes a supplied UUID\n");
}
// N2 (docs/AFR_SPACE_LINEAGE.md section 4): a directory with no authority on record takes its
// first one only if it never held a block; anything else is refused before anything is written
// or asked, on every start.
const char* kN2 = "held a lease block (N2)";
void forget_authority(const std::string& d, u64 lease_hi, u64 next_lease) {
  Superblock sb = *read_superblock(d);
  sb.lease_authority = 0;
  sb.lease_lo = lease_hi ? sb.lease_lo : 0;
  sb.lease_hi = lease_hi;
  sb.next_lease = next_lease;
  ++sb.generation;
  write_superblock(d, sb);
}
void n2() {
  const auto refused_twice = [](const std::string& d, const char* what) {
    g_id = kOtherId;
    CHECK(refused_untouched(config(d, false), what, kN2));
    CHECK(refused_untouched(config(d, false), what, kN2));
    g_id = kId;
    rm(d);
  };
  // The refound high-water (docs/AFR_AUTHORITY_REFOUND.md 4.2) sees the same evidence, exactly: the
  // highest record lease + 1.
  const auto hw_is = [](const std::string& d, u64 want) {
    const u64 got = lease_high_water(d, *read_superblock(d));
    if (got != want) std::printf("  high-water %llu, want %llu\n", (unsigned long long)got, (unsigned long long)want);
    CHECK_EQ(got, want);
  };
  const auto hi_of = [](const std::string& d) { return read_superblock(d)->lease_lo + kShards; };  // 8 creates use both shards
  const auto block_dir = [](bool checkpoint, int creates = 8) {
    const std::string d = tmp();
    Engine e(config(d, true));
    e.start();
    for (int k = 0; k < creates; ++k) (void)good(e, static_cast<u16>(k % kShards));
    if (checkpoint) (void)e.checkpoint();
    e.stop();
    return d;
  };
  // N-4: the record lost, the block still on record (no IDs minted from it; the counter low).
  std::string d = block_dir(false, 0);
  forget_authority(d, read_superblock(d)->lease_hi, 1);
  refused_twice(d, "N-4 record 0, lease_hi set");
  // N-4: no block on record, the counter above 2^32 (a standby's checkpoint, outside N2's founders).
  d = block_dir(false, 0);
  forget_authority(d, 0, read_superblock(d)->next_lease);
  hw_is(d, read_superblock(d)->next_lease);
  refused_twice(d, "N-4 record 0, next_lease above 2^32");
  // N-11: the adoption write lost: nothing on record, the block's IDs in the WAL, or in the checkpoint.
  d = block_dir(false);
  u64 hi = hi_of(d);
  forget_authority(d, 0, 1);
  hw_is(d, hi);
  refused_twice(d, "N-11 block IDs in the WAL");
  d = block_dir(true);
  hi = hi_of(d);
  forget_authority(d, 0, 1);
  hw_is(d, hi);
  refused_twice(d, "N-11 block IDs in the checkpoint");
  // Only in the checkpoint: restarted and checkpointed with no write, the WAL that held them reclaimed.
  d = block_dir(false);
  hi = hi_of(d);
  {
    Engine e(config(d, false));
    e.start();
    CHECK(e.checkpoint().segments_deleted > 0);
    e.stop();
  }
  forget_authority(d, 0, 1);
  hw_is(d, hi);
  refused_twice(d, "N-11 block IDs only in the checkpoint");
  // Restarted (a new segment) and checkpointed, the WAL that held them reclaimed: the IDs are in the
  // checkpoint, and a create after it starts the surviving WAL above LSN 1.
  d = block_dir(false);
  {
    Engine e(config(d, false));
    e.start();
    CHECK(e.checkpoint().segments_deleted > 0);
    (void)good(e, 0);
    e.stop();
  }
  CHECK(list_segments(d, 0).front() > 1);
  hi = read_superblock(d)->lease_lo + 1;  // the create after the restart: the restart's block, shard 0
  forget_authority(d, 0, 1);
  hw_is(d, hi);
  refused_twice(d, "N-11 block IDs in the checkpoint, the WAL's prefix reclaimed");
  // The only evidence a deleted ID in a segment the checkpoint covers: reclaimed prefix, no image left.
  d = tmp();
  {
    Engine e(config(d, true));
    e.start();
    const ObjectID id = good(e, 0, 0);
    hi = id.lease() + 1;
    e.stop();
    Engine f(config(d, false));
    f.start();
    del(f, id, 0);
    CHECK(f.checkpoint().segments_deleted > 0);
    f.stop();
  }
  bool reclaimed = false;  // the deleted ID's stream lost its first segment
  for (u16 k = 0; k < kShards; ++k) reclaimed |= list_segments(d, k).front() > 1;
  CHECK(reclaimed);
  forget_authority(d, 0, 1);
  hw_is(d, hi);
  refused_twice(d, "N-11 a deleted ID, only in a covered segment");
  u64 block_id_lease = 0;
  // The only evidence in the oldest surviving segment, with newer ones after it, and none in the
  // checkpoint: a counter-minted object X, a checkpoint that covers it (X's segment reclaimed), one
  // block ID, then deposits to X until its stream rolls to a newer segment holding X's records alone.
  d = tmp();
  {
    Engine e(config(d, true, false));
    e.start();
    const ObjectID x = good(e, 0, 0);
    e.stop();
    forget_authority(d, 0, 1);
    Engine f(config(d, false));
    f.start();
    CHECK(f.checkpoint().segments_deleted > 0);
    // In X's slot, so on X's shard's stream (the stream a create lands on follows the ID's slot).
    const u16 k = SlotMap::make_default(kShards).owner_of(x);
    CreateArgs ca{};
    ca.balance_cents = 1;
    ca.email_len = 1;
    ca.email[0] = 'e';
    ca.name_len = 1;
    ca.name[0] = 'n';
    const ExecResult b =
        one(f, k, [&](Completion c, void* ctx) { create_near(x, kTypeId, ByteView(&ca, sizeof ca), {}, c, ctx); }).r;
    CHECK_EQ(b.status, Status::OK);
    CHECK(b.id.lease() >= kFirstBlockLease && slot_of(b.id) == slot_of(x));
    block_id_lease = b.id.lease();
    const std::vector<u64> held_in = list_segments(d, k);
    AmountArgs a{1, 0};
    for (int n = 0; list_segments(d, k).size() == held_in.size(); ++n) {
      CHECK(n < 1000000);
      CHECK_EQ(one(f, k, [&](Completion c, void* ctx) { execute(x, kOpDeposit, ByteView(&a, sizeof a), {}, c, ctx); })
                   .r.status,
               Status::OK);
    }
    f.stop();
    std::printf("  segments with the block ID %zu (first %llu), after the deposits %zu\n", held_in.size(),
                static_cast<unsigned long long>(held_in.front()), list_segments(d, k).size());
    CHECK(held_in.size() == 1 && held_in.front() > 1 && list_segments(d, k).front() == held_in.front());
  }
  forget_authority(d, 0, 1);
  hw_is(d, block_id_lease + 1);
  refused_twice(d, "N-11 block ID only in an older segment");
  // One ID, at the block's first lease (2^32 exactly).
  const u64 saved = g_next;
  g_next = kFirstBlockLease;
  d = block_dir(false, 1);
  g_next = saved;
  forget_authority(d, 0, 1);
  hw_is(d, kFirstBlockLease + 1);
  refused_twice(d, "N-11 one ID at lease 2^32");
  // Outside N2: the same directory as a standby (its primary's handshake decides, P2), and
  // without lease blocks (never verified: refused by N3).
  d = block_dir(false);
  forget_authority(d, 0, read_superblock(d)->next_lease);
  { Engine e(standby(d, false, free_ports(20000, 30000, kShards), false)); e.start(); e.stop(); }
  CHECK(start_refused(config(d, false, false), "N-4 directory without lease blocks", kUnverified));
  rm(d);
  // A founder whose first start recorded nothing (record 0, no block, no data): adopts.
  d = block_dir(false, 0);
  forget_authority(d, 0, 1);
  g_id = kOtherId;
  { Engine e(config(d, false)); e.start(); (void)good(e); e.stop(); }
  CHECK_EQ(read_superblock(d)->lease_authority, kOtherId);
  g_id = kId;
  rm(d);
  // P1: a new primary adopts; restarted, it keeps its authority.
  d = tmp();
  { Engine e(config(d, true)); e.start(); (void)good(e); e.stop(); }
  CHECK_EQ(read_superblock(d)->lease_authority, kId);
  { Engine e(config(d, false)); e.start(); (void)good(e); e.stop(); }
  rm(d);
  std::printf("N2: a directory with no authority on record that held a block (lease_hi, a counter above 2^32, "
              "block IDs in its WAL or checkpoint) is refused untouched, twice, and starts as a standby; a new "
              "primary, and a founder that recorded nothing, adopt\n");
}
// N3: a directory that may hold a standby's records (role standby, damaged, or missing and tracked)
// never starts as a primary without a verified authority, with or without lease blocks (D7).
void n3() {
  const u16 port = free_ports(20000, 30000, kShards);
  const auto refused_both = [](const std::string& d, const char* what) {
    CHECK(refused_untouched(config(d, false, false), what, kUnverified));
    CHECK(refused_untouched(config(d, false), what, kUnverified));
  };
  // E3b: a never-verified standby's directory started standalone, its role intact, gone or damaged.
  for (const char* fault : {"intact", "gone", "damaged"}) {
    const std::string d = tmp();
    { Engine s(standby(d, true, port, false)); s.start(); s.stop(); }
    if (fault[0] == 'g') CHECK_EQ(::unlink((d + "/role").c_str()), 0);
    if (fault[0] == 'd') put(d + "/role", "garbage\n");
    std::printf("  N3 never-verified standby, role %s:\n", fault);
    refused_both(d, "N3 standby");
    rm(d);
  }
  // D7's cost: a standalone counter primary whose role file is lost or damaged is refused for good;
  // with its role intact it restarts and serves.
  for (const char* fault : {"intact", "gone", "damaged"}) {
    const std::string d = counter_dir(4);
    if (fault[0] == 'g') CHECK_EQ(::unlink((d + "/role").c_str()), 0);
    if (fault[0] == 'd') put(d + "/role", "garbage\n");
    if (fault[0] == 'i') {
      Engine e(config(d, false, false));
      e.start();
      (void)good(e);
      e.stop();
    } else {
      std::printf("  N3 standalone primary, role %s:\n", fault);
      CHECK(refused_untouched(config(d, false, false), "N3 standalone primary", kUnverified));
    }
    rm(d);
  }
  // A verified standby's directory (the primary's handshake wrote the file), no data, started standalone:
  // N3 lets it through, and it serves as a counter primary.
  {
    const std::string pd = tmp();
    Primary p = start_primary(pd, true, kId, port, 0, 0, false);
    end(p, false);
    g_space = space_of(pd);
    const std::string d = tmp();
    {
      Engine s(standby(d, true, port, false));
      s.start();
      Primary q = start_primary(pd, false, kId, port, 0, 0, true);
      (void)acked_by(q);
      CHECK(wait_verified(d));
      end(q, true);
      s.stop();
    }
    {
      Engine e(config(d, false, false));
      e.start();
      (void)good(e);
      e.stop();
    }
    g_space = kUuid;
    rm(pd);
    rm(d);
  }
  std::printf("N3: a possible standby's directory never starts as a primary unverified, with or without lease "
              "blocks; a standalone primary with its role file lost or damaged is refused (D7)\n");
}

// N4, N4b (docs/AFR_SPACE_LINEAGE.md 4): a slot moves only between nodes of one lease lineage, and only
// IDs minted from lease blocks move. Each refusal is E_LINEAGE before anything is written.
struct Lineage {
  u64 id, next = kFirstBlockLease;
};
Engine::Config group_member(const std::string& d, u16 group, Lineage* auth) {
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
  return c;
}
// An entry for `id` as a move request carries it: metadata as `e` holds it; the payload (when sent) is
// placeholder bytes, since the refusal comes before any content check.
SlotObject image_of(Engine& e, const ObjectID& id, bool payload) {
  std::vector<SlotObject> v;
  CHECK_EQ(e.slot_objects(slot_of(id), v), Status::OK);
  for (SlotObject& o : v) {
    if (o.id != id) continue;
    o.has_payload = payload;
    if (payload) o.payload.assign(sizeof(AccountV1), 0);
    return o;
  }
  CHECK(false);
  return {};
}
bool nothing_staged(Engine& b, u16 slot) {
  std::vector<SlotObject> v;
  CHECK_EQ(b.slot_objects(slot, v), Status::OK);
  return v.empty() && b.slot_report(slot).phase == 0;
}
// An object of `group`'s by `genesis`, created at `e` (block-minted), in a slot holding none of `avoid`.
ObjectID owned_by(Engine& e, const ClusterMap& genesis, u16 group, const std::vector<ObjectID>& avoid = {}) {
  for (;;) {
    const ObjectID id = good(e, 0);
    if (genesis.group_of[slot_of(id)] != group) continue;
    bool clean = true;
    for (const ObjectID& a : avoid) clean &= slot_of(a) != slot_of(id);
    if (clean) return id;
  }
}
void n4() {
  Lineage shared{kId}, other{kOtherId};
  // N-8: two groups of one cluster, each on its own authority (counters overlapping from 2^32).
  {
    const std::string da = tmp(), db = tmp();
    Engine a(group_member(da, 0, &shared)), b(group_member(db, 1, &other));
    a.start();
    b.start();
    CHECK_EQ(a.lineage(), kId);
    CHECK_EQ(b.lineage(), kOtherId);
    CHECK_EQ(a.slot_report(0).authority, kId);
    const ClusterMap genesis = ClusterMap::make(a.cluster().groups);
    const ObjectID x0 = owned_by(a, genesis, 0);
    const u16 X = slot_of(x0);
    std::vector<SlotObject> objs;
    u64 count = 0, digest = 0;
    CHECK_EQ(a.export_slot(X, 0x10, false, {}, objs, count, digest), Status::OK);
    SlotReport rep;
    CHECK_EQ(b.stage_slot(X, 0x10, 0, 2, a.lineage(), false, objs, 0, 0, rep), Status::E_LINEAGE);
    CHECK(nothing_staged(b, X));
    CHECK_EQ(rep.authority, kOtherId);  // the refusal reports the refusing node
    CHECK_EQ(a.seal_slot(X, 0x10, 1, 2, b.lineage(), rep), Status::E_LINEAGE);
    CHECK_EQ(rep.authority, kId);
    CHECK_EQ(rep.live_count, a.slot_report(X).live_count);
    CHECK(a.slot_report(X).serving && a.slot_report(X).phase != 2);  // 2: sealed
    u16 Y = 0;  // an empty slot of A's: the seal is the first write
    while (genesis.group_of[Y] != 0 || a.slot_report(Y).live_count != 0) ++Y;
    CHECK_EQ(a.seal_slot(Y, 0x11, 1, 2, b.lineage(), rep), Status::E_LINEAGE);
    CHECK(a.slot_report(Y).phase != 2);
    CHECK(good(a, 0) != ObjectID{});  // still serving
    a.stop();
    b.stop();
    rm(da);
    rm(db);
  }
  // A node with no authority on record takes part in no move.
  {
    const std::string d = counter_dir(2);
    Engine e(config(d, false, false));
    e.start();
    CHECK_EQ(e.lineage(), 0u);
    SlotReport rep;
    std::vector<SlotObject> objs;
    u64 count = 0, digest = 0;
    CHECK_EQ(e.seal_slot(0, 0x10, 1, 2, 0, rep), Status::E_LINEAGE);
    CHECK_EQ(e.export_slot(0, 0x10, false, {}, objs, count, digest), Status::E_LINEAGE);
    CHECK_EQ(e.stage_slot(0, 0x10, 1, 2, 0, false, objs, 0, 0, rep), Status::E_LINEAGE);
    e.stop();
    rm(d);
  }
  // In-memory Engines on one authority: their lineage is the block's, and a slot moves, also one holding
  // an ID at the first block lease (2^32 exactly).
  {
    Lineage fresh{kId};
    Engine a(group_member("", 0, &fresh)), b(group_member("", 1, &fresh));
    a.start();
    b.start();
    CHECK_EQ(a.lineage(), kId);
    CHECK_EQ(b.lineage(), kId);
    const ClusterMap genesis = ClusterMap::make(a.cluster().groups);
    ObjectID x0;
    for (int k = 0; x0 == ObjectID{}; ++k) {
      CHECK(k < 10000);
      const ObjectID id = good(a, static_cast<u16>(k % kShards));
      if (id.lease() == kFirstBlockLease && genesis.group_of[slot_of(id)] == 0) x0 = id;
    }
    const u16 X = slot_of(x0);
    SlotReport rep;
    CHECK_EQ(a.seal_slot(X, 0x10, 1, 2, b.lineage(), rep), Status::OK);
    std::vector<SlotObject> objs;
    u64 count = 0, digest = 0;
    CHECK_EQ(a.export_slot(X, 0x10, true, {}, objs, count, digest), Status::OK);
    CHECK_EQ(b.stage_slot(X, 0x10, 0, 2, a.lineage(), true, objs, count, digest, rep), Status::OK);
    CHECK_EQ(rep.authority, kId);
    CHECK_EQ(rep.count, count);
    a.stop();
    b.stop();
  }
  // N-12 (N4b): a directory that minted from its own counter and then adopted the authority (before AD-1;
  // built here by rewriting its superblock to a founder's), and a group on the same authority.
  {
    const std::string da = tmp(), db = tmp();
    std::vector<ObjectID> counter_ids;
    {
      Engine e(config(da, true, false));
      e.start();
      for (int k = 0; k < 16; ++k) counter_ids.push_back(good(e, static_cast<u16>(k % kShards), 0));
      e.stop();
    }
    forget_authority(da, 0, 1);
    Engine::Config ca = group_member(da, 0, &shared);
    ca.links_generation_min = 1;  // its first start in a cluster
    Engine a(ca), b(group_member(db, 1, &shared));
    a.start();
    b.start();
    CHECK_EQ(a.lineage(), kId);
    const ClusterMap genesis = ClusterMap::make(a.cluster().groups);
    ObjectID c0;
    for (const ObjectID& id : counter_ids) {
      if (c0 == ObjectID{} && genesis.group_of[slot_of(id)] == 0) c0 = id;
    }
    CHECK(c0 != ObjectID{});
    const u16 X = slot_of(c0);
    const ObjectID x1 = owned_by(a, genesis, 0);  // a block ID, in another slot
    std::vector<SlotObject> objs;
    u64 count = 0, digest = 0;
    SlotReport rep;
    // The source: no export of the slot, copy ahead or final.
    CHECK_EQ(a.export_slot(X, 0x10, false, {}, objs, count, digest), Status::E_LINEAGE);
    CHECK(objs.empty() && count == 0);
    // Also while the counter IDs' latest versions are not durable (a copy ahead skips those objects).
    for (u16 k = 0; k < kShards; ++k) Engine::debug_hold_wal(k, true);
    AmountArgs dep{1, 0};
    for (const ObjectID& id : counter_ids) {
      if (slot_of(id) != X) continue;
      CHECK_EQ(one(a, 0, [&](Completion c, void* ctx) {
                 ExecOptions o;
                 o.durability = Durability::APPLIED;
                 execute(id, kOpDeposit, ByteView(&dep, sizeof dep), o, c, ctx);
               }).r.status,
               Status::OK);
    }
    CHECK_EQ(a.export_slot(X, 0x10, false, {}, objs, count, digest), Status::E_LINEAGE);
    CHECK(objs.empty() && count == 0);
    for (u16 k = 0; k < kShards; ++k) Engine::debug_hold_wal(k, false);
    // The destination: no stage of a request naming the counter ID, with payload or without, alone, first,
    // in the middle or last; nothing staged.
    const SlotObject block = image_of(a, x1, true);
    for (const bool payload : {true, false}) {
      for (const int at : {0, 1, 2, 3}) {  // alone, last, first, middle
        std::vector<SlotObject> req;
        if (at == 1 || at == 3) req.push_back(block);
        req.push_back(image_of(a, c0, payload));
        if (at == 2 || at == 3) req.push_back(block);
        CHECK_EQ(b.stage_slot(X, 0x10, 0, 2, a.lineage(), false, req, 0, 0, rep), Status::E_LINEAGE);
        CHECK(nothing_staged(b, X));
        CHECK(nothing_staged(b, slot_of(x1)));
      }
    }
    // The last counter lease (2^32 - 1) is refused too.
    {
      SlotObject last = image_of(a, c0, false);
      last.id = ObjectID::make(kFirstBlockLease - 1, 1);
      CHECK_EQ(b.stage_slot(X, 0x10, 0, 2, a.lineage(), false, {last}, 0, 0, rep), Status::E_LINEAGE);
    }
    // Sealed (same lineage), the final export is refused too.
    CHECK_EQ(a.seal_slot(X, 0x10, 1, 2, b.lineage(), rep), Status::OK);
    CHECK_EQ(a.export_slot(X, 0x10, true, {}, objs, count, digest), Status::E_LINEAGE);
    CHECK(objs.empty());
    CHECK_EQ(a.unseal_slot(X, 0x10, rep), Status::OK);
    // A slot of block IDs only moves.
    const u16 Z = slot_of(x1);
    CHECK_EQ(a.seal_slot(Z, 0x20, 1, 2, b.lineage(), rep), Status::OK);
    objs.clear();
    CHECK_EQ(a.export_slot(Z, 0x20, true, {}, objs, count, digest), Status::OK);
    CHECK_EQ(b.stage_slot(Z, 0x20, 0, 2, a.lineage(), true, objs, count, digest, rep), Status::OK);
    a.stop();
    b.stop();
    rm(da);
    rm(db);
  }
  std::printf("N4, N4b: moves only within one lineage, of block-minted IDs only\n");
}

// Codex, PR 490: the high-water never certifies a checkpoint it cannot read whole. The IDs
// are only in the checkpoint (WAL reclaimed); each damage makes the scan and snc_ctl
// high-water refuse and change nothing, and the intact copy reports them.
void hw_damaged() {
  const std::string d = tmp();
  u64 want = 0;
  {
    Engine e(config(d, true));
    e.start();
    for (int k = 0; k < 8; ++k) (void)good(e, static_cast<u16>(k % kShards));
    e.stop();
    want = read_superblock(d)->lease_lo + kShards;
    Engine f(config(d, false));
    f.start();
    CHECK(f.checkpoint().segments_deleted > 0);
    f.stop();
  }
  forget_authority(d, 0, 1);
  const Superblock sb = *read_superblock(d);
  const std::string ck = d + "/ckpt/" + [&] {
    char b[17];
    std::snprintf(b, sizeof(b), "%016llx", (unsigned long long)sb.active_ckpt);
    return std::string(b);
  }();
  const auto snapshot = [&] {
    std::map<std::string, std::string> files;
    for (const auto& e : std::filesystem::recursive_directory_iterator(d)) {
      if (!e.is_regular_file()) continue;
      std::ifstream in(e.path(), std::ios::binary);
      files[e.path().string()] = std::string(std::istreambuf_iterator<char>(in), {});
    }
    return files;
  };
  const auto cli = [&](std::string& out) {
    FILE* f = ::popen((std::string(SNC_CTL) + " high-water " + d + " 2>/dev/null").c_str(), "r");
    char b[256];
    out.clear();
    while (std::fgets(b, sizeof(b), f) != nullptr) out += b;
    const int st = ::pclose(f);
    return WIFEXITED(st) ? WEXITSTATUS(st) : -1;
  };
  std::string out;
  CHECK_EQ(lease_high_water(d, sb), want);
  CHECK_EQ(cli(out), 0);
  CHECK(out.size() > 1 && out.substr(out.rfind(' ') + 1) == "high_water=" + std::to_string(want) + "\n");
  const std::string saved = tmp();
  CHECK_EQ(std::system(("cp -a " + d + "/. " + saved).c_str()), 0);
  const auto refused = [&](const char* what) {
    const auto before = snapshot();
    bool threw = false;
    try {
      (void)lease_high_water(d, sb);
    } catch (const std::exception& ex) {
      threw = true;
      std::printf("  %s: %s\n", what, ex.what());
    }
    CHECK(threw);
    CHECK_EQ(cli(out), 1);
    CHECK(out.empty());
    CHECK(snapshot() == before);
    rm(d);
    CHECK_EQ(std::system(("cp -a " + saved + " " + d).c_str()), 0);
  };
  CHECK_EQ(::unlink((ck + "/manifest").c_str()), 0);
  refused("manifest missing");
  {
    std::fstream f(ck + "/manifest", std::ios::in | std::ios::out | std::ios::binary);
    f.seekg(20);
    const char c = static_cast<char>(f.get());
    f.seekp(20);
    f.put(static_cast<char>(c ^ 1));
    CHECK(f.flush().good());
  }
  refused("manifest corrupt");
  Manifest m = *read_manifest(d, sb.active_ckpt);
  m.space_uuid[0] ^= 1;
  write_manifest(d, m);
  refused("manifest of another space");
  m = *read_manifest(d, sb.active_ckpt);
  m.seq = sb.active_ckpt + 1;
  const std::string other = d + "/ckpt/" + [&] {
    char b[17];
    std::snprintf(b, sizeof(b), "%016llx", (unsigned long long)m.seq);
    return std::string(b);
  }();
  std::filesystem::create_directories(other);
  write_manifest(d, m);
  CHECK_EQ(::rename((other + "/manifest").c_str(), (ck + "/manifest").c_str()), 0);
  rm(other);
  refused("manifest of another checkpoint");
  m = *read_manifest(d, sb.active_ckpt);
  for (const auto& p : m.parts) {
    if (p.objects == 0) continue;
    char b[24];
    std::snprintf(b, sizeof(b), "/part-%03u.ckpt", p.stream);
    CHECK_EQ(::truncate((ck + b).c_str(), kBlock), 0);
    break;
  }
  refused("part cut to its header");
  CHECK_EQ(lease_high_water(d, sb), want);
  CHECK_EQ(cli(out), 0);
  rm(d);
  rm(saved);
  std::printf("high-water: damaged checkpoint refused, files unchanged; intact copy %llu\n",
              (unsigned long long)want);
}

// Refound rebind (docs/AFR_AUTHORITY_REFOUND.md 4.2; tests T5, T11, T12, T16): records naming the old
// lineage become NEW only below the floor; NEW records make the flag a no-op; anything else is refused.
constexpr u64 kNewId = 0xc3;
const char* kRebindFloor = "above the refound floor";
const char* kRebindNone = "records no lease authority to rebind";
const char* kRebindOther = "records another lease authority";
Engine::Config rebound(Engine::Config c, u64 old_id, u64 floor) {
  c.rebind_old = old_id;
  c.rebind_new = kNewId;
  c.rebind_floor = floor;
  c.lease_authority = kNewId;
  return c;
}
Engine::Config named(Engine::Config c, u64 id) {
  c.lease_authority = id;
  return c;
}
// (superblock record, file record or 0 when missing)
std::pair<u64, u64> records(const std::string& d) {
  u64 f = 0;
  if (read_lease_authority(d, f) != AuthorityRead::OK) f = 0;
  return {read_superblock(d)->lease_authority, f};
}
void set_records(const std::string& d, u64 sbv, u64 filev) {
  Superblock sb = *read_superblock(d);
  sb.lease_authority = sbv;
  ++sb.generation;
  write_superblock(d, sb);
  if (filev != 0) write_lease_authority(d, filev);
  else remove_lease_authority(d);
}
void rebind() {
  using R = std::pair<u64, u64>;
  // A primary's directory on L = kId: (L, missing). Its high-water is its block's end.
  g_id = kId;
  std::string d = tmp();
  {
    Engine e(config(d, true));
    e.start();
    for (int k = 0; k < 4; ++k) (void)good(e, static_cast<u16>(k % kShards));
    e.stop();
  }
  const u64 hw = lease_high_water(d, *read_superblock(d));
  CHECK_EQ(hw, read_superblock(d)->lease_hi);
  CHECK(records(d) == R(kId, 0));
  g_id = kNewId;
  g_next = std::max(g_next, hw);
  // T5: high-water above F refused untouched, every time; no flag on NEW: refused as today.
  CHECK(refused_untouched(rebound(config(d, false), kId, hw - 1), "T5 high-water above F", kRebindFloor));
  CHECK(refused_untouched(rebound(config(d, false), kId, hw - 1), "T5 again", kRebindFloor));
  CHECK(start_refused(named(config(d, false), kNewId), "no flag, records L", kNotDirs));
  // Foreign records: refused.
  CHECK(refused_untouched(rebound(config(d, false), kOtherId, hw), "superblock names another", kRebindOther));
  const Sbs before = save(d);
  set_records(d, kId, kOtherId);
  CHECK(refused_untouched(rebound(config(d, false), kId, hw), "file names another", kRebindOther));
  {
    std::ofstream(d + "/lease_authority", std::ios::binary | std::ios::trunc) << "junk";
  }
  CHECK(refused_untouched(rebound(config(d, false), kId, hw), "file damaged", "damaged lease_authority file"));
  // T11: a crash between the file write and the superblock write leaves (L, NEW): refused without the
  // flag, finished with it.
  set_records(d, kId, kNewId);
  CHECK(start_refused(named(config(d, false), kNewId), "T11 (L, NEW) no flag", kNotDirs));
  {
    Engine e(rebound(config(d, false), kId, hw));
    e.start();
    CHECK(e.lease_block().first >= hw);
    (void)good(e, 0);
    e.stop();
  }
  CHECK(records(d) == R(kNewId, kNewId));
  // T12: rebound, then a NEW block above F used: the flag is a no-op (no floor check); so is no flag.
  CHECK(lease_high_water(d, *read_superblock(d)) > hw);
  { Engine e(rebound(config(d, false), kId, hw)); e.start(); e.stop(); }
  { Engine e(named(config(d, false), kNewId)); e.start(); e.stop(); }
  CHECK(records(d) == R(kNewId, kNewId));
  // An L record back (older superblock copies) with the NEW block's records above F: refused.
  restore(d, before);
  remove_lease_authority(d);
  CHECK(records(d) == R(kId, 0));
  CHECK(refused_untouched(rebound(config(d, false), kId, hw), "T12 L record, high-water above F", kRebindFloor));
  rm(d);
  // (L, missing) straight through: the superblock rewritten, the first block at or above F.
  g_id = kId;
  d = tmp();
  {
    Engine e(config(d, true));
    e.start();
    (void)good(e, 0);
    e.stop();
  }
  const u64 hw2 = lease_high_water(d, *read_superblock(d));
  g_id = kNewId;
  g_next = std::max(g_next, hw2);
  {
    Engine e(rebound(config(d, false), kId, hw2));
    e.start();
    CHECK(e.lease_block().first >= hw2);
    e.stop();
  }
  CHECK(records(d) == R(kNewId, 0));
  rm(d);
  // No record at all: refused by the flag (a fresh directory too, before anything is written).
  d = tmp();
  g_calls = 0;
  CHECK(start_refused(rebound(config(d, true), kId, kFirstBlockLease), "fresh directory", kRebindNone));
  CHECK(!read_superblock(d) && g_calls == 0);
  rm(d);
  // A fresh directory with a leftover file naming NEW or OLD: refused, file kept (Codex, PR 495).
  for (u64 left : {kNewId, kId}) {
    d = tmp();
    write_lease_authority(d, left);
    g_calls = 0;
    CHECK(start_refused(rebound(config(d, true), kId, kFirstBlockLease), "fresh directory, leftover file", kRebindNone));
    u64 kept = 0;
    CHECK(read_lease_authority(d, kept) == AuthorityRead::OK && kept == left);
    CHECK(!read_superblock(d) && g_calls == 0);
    rm(d);
  }

  // T16: a real verified standby holds (superblock 0, file L), L = kOtherId, its records replicated.
  g_id = kOtherId;
  const std::string p = tmp(), sd = tmp();
  (void)primary_met_standby(p, sd, 8);
  CHECK(records(sd) == R(0, kOtherId));
  const Superblock ssb = *read_superblock(sd);
  CHECK(ssb.lease_hi == 0);
  const u64 shw = lease_high_water(sd, ssb);
  CHECK(shw > kFirstBlockLease && shw <= read_superblock(p)->lease_hi);
  g_id = kNewId;
  g_next = std::max(g_next, read_superblock(p)->lease_hi);
  const u16 port = free_ports(34000, 38000, kShards);
  // The high-water counts a record's lease + 1: F one below it is refused.
  CHECK(refused_untouched(rebound(standby_of(sd, false, port, kNewId), kOtherId, shw - 1), "T16 F below", kRebindFloor));
  // Power loss before the directory fsync: the rename is lost, (0, L) remains: refused without the flag
  // on NEW, and the flag redoes it.
  CHECK(start_refused(standby_of(sd, false, port, kNewId), "T16 (0, L) no flag", kNotDirs));
  { Engine e(rebound(standby_of(sd, false, port, kNewId), kOtherId, shw)); e.start(); e.stop(); }
  CHECK(records(sd).second == kNewId && (records(sd).first == 0 || records(sd).first == kNewId));
  // A process crash after the rename leaves (0, NEW): starts with the flag and without it.
  set_records(sd, 0, kNewId);
  { Engine e(rebound(standby_of(sd, false, port, kNewId), kOtherId, shw)); e.start(); e.stop(); }
  set_records(sd, 0, kNewId);
  { Engine e(standby_of(sd, false, port, kNewId)); e.start(); e.stop(); }
  CHECK(records(sd).second == kNewId);
  // (0, missing): refused by the flag.
  set_records(sd, 0, 0);
  CHECK(refused_untouched(rebound(standby_of(sd, false, port, kNewId), kOtherId, shw), "(0, missing)", kRebindNone));
  g_id = kId;
  for (const auto& x : {p, sd}) rm(x);
  std::printf("rebind: high-water above F refused; foreign records refused; (L,NEW) finished only with the flag; "
              "NEW records make it a no-op; a verified standby (0,L) rebinds; (0,NEW) starts; no record refused\n");
}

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
  if (only.empty() || only == "role_loss") role_loss();
  if (only.empty() || only == "admission") admission();
  if (only.empty() || only == "admission2") admission2();
  if (only.empty() || only == "n1") n1();
  if (only.empty() || only == "n2") n2();
  if (only.empty() || only == "hw_damaged") hw_damaged();
  if (only.empty() || only == "n3") n3();
  if (only.empty() || only == "n4") n4();
  if (only.empty() || only == "rebind") rebind();
  std::printf("test_lease_authority: OK\n");
  return 0;
}
