// Mint leases come only from the lease authority (docs/AFR_LEASE_REUSE.md 7.4, I-1..I-4).
#include <sys/wait.h>
#include <unistd.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <string>

#include "check.h"
#include "harness.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wal_format.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {

const Uuid kUuid = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
constexpr u16 kShards = 2;

// The authority: blocks of 65536 from `next`, or none while down.
u64 g_next = kFirstBlockLease;
bool g_down = false;
int g_calls = 0;
bool authority(u64 want, u64& lo, u64& hi) {
  ++g_calls;
  if (g_down) return false;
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
const char* kNoAuthority = "none are configured";
const char* kUsedBlocks = "minted from lease blocks";
const char* kNoBlock = "no mint lease block";
const char* kBelow = "below one this directory used";
const char* kInBlock = "is in the fresh lease block";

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
    c.lease_blocks = [primary_block](u64, u64& lo, u64& hi) {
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
    if (!on_disk) c.links_generation_file = gens + "/g" + std::to_string(group);
    return c;
  };
  const char* kCluster = "multi-group cluster";
  CHECK(start_refused(member(0, true, false), "two groups, on disk, no authority", kCluster));
  CHECK(start_refused(member(0, false, false), "two groups, in memory, no authority", kCluster));
  CHECK(!read_superblock(d));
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
  std::printf("test_lease_authority: OK\n");
  return 0;
}
