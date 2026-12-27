// U-5 residual / AFR-R-23 lease case (docs/AFR_LEASE_REUSE.md). Not part of the build. Build and run:
//   g++ -std=c++20 -O1 -Iinclude -Itests experiments/afr_lease_reuse/repro.cpp <build>/libsnc_core.a
//       -lmimalloc -lxxhash -luring -lpthread -o /tmp/snc-lease-repro && /tmp/snc-lease-repro
// Each case: a refused create reports ID X (K1: a created one); later a successful create gets ID Y.
// REUSED means Y == X.
#include <csignal>
#include <exception>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <string>
#include <sys/wait.h>
#include <unistd.h>
#include "harness.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wal_format.h"
using namespace snc; using namespace snc::account; using namespace snc::test;

const Uuid kUuid = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
u16 g_port = 0;
std::string g_blocks;  // non-empty: control-plane lease blocks, handed out from a counter in this file
u64 g_block_size = 65536;  // = n_shards (1): every start as primary uses its whole block, so the next takes a fresh one
bool g_authority_down = false;

// Stands in for the control plane's leases machine: disjoint blocks from 2^32 up, never repeated.
bool take_block(u64 want, u64& lo, u64& hi) {
  if (g_authority_down) return false;
  u64 n = 0;
  { std::ifstream f(g_blocks); f >> n; }
  { std::ofstream f(g_blocks, std::ios::trunc); f << n + 1; }
  lo = (u64{1} << 32) + n * 65536; hi = lo + g_block_size;
  return want <= g_block_size;
}

Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c; c.runtime.n_shards = 1; c.expected_objects = 4096; c.data_dir = dir; c.init = init;
  c.init_uuid = kUuid; c.wal_segment_bytes = 1u << 20;
  if (!g_blocks.empty()) c.lease_blocks = take_block;
  return c;
}
Engine::Config primary(const std::string& dir, bool init, bool sync = true, u32 timeout_ms = 0) {
  Engine::Config c = config(dir, init); c.replica_host = "127.0.0.1"; c.replica_port = g_port;
  c.replica_sync = sync; c.replica_timeout_ms = timeout_ms; return c;
}
std::string tmp(const char* tag) {
  std::string t = std::string("/tmp/snc-lease-") + tag + "-XXXXXX"; return mkdtemp(t.data());
}
ExecResult create_with(Engine& eng, bool valid, i64 balance = 1) {
  return one(eng, 0, [&](Completion c, void* ctx) {
    CreateArgs a{}; a.balance_cents = balance; a.created_ns = 1; a.email_len = 1; a.email[0] = 'e'; a.name_len = 1; a.name[0] = 'n';
    create(kTypeId, ByteView(&a, valid ? sizeof(a) : 3), {}, c, ctx); }).r;
}
ObjectID refused(Engine& eng) {
  ExecResult r = create_with(eng, false);
  CHECK(r.status != Status::OK); CHECK(!(r.id == ObjectID{}));
  return r.id;
}
ObjectID good(Engine& eng, i64 balance = 1) {
  ExecResult r = create_with(eng, true, balance); CHECK_EQ(r.status, Status::OK); return r.id;
}
std::string newest(const std::string& d) {
  u64 ga = 0, gb = 0;
  for (auto [n, g] : {std::pair{"/superblock.a", &ga}, std::pair{"/superblock.b", &gb}}) {
    std::ifstream f(d + n, std::ios::binary); Superblock sb{}; f.read(reinterpret_cast<char*>(&sb), sizeof(sb));
    if (f) *g = sb.generation;
  }
  return d + (ga > gb ? "/superblock.a" : "/superblock.b");
}
std::string slurp(const std::string& p) { std::ifstream f(p, std::ios::binary); return {std::istreambuf_iterator<char>(f), {}}; }
void put(const std::string& p, const std::string& b) { std::ofstream f(p, std::ios::binary | std::ios::trunc); f << b; }
void report(const char* name, ObjectID x, ObjectID y) {
  std::printf("%s: earlier X=%016llx-%016llx  later Y=%016llx-%016llx  %s\n", name,
              (unsigned long long)x.hi, (unsigned long long)x.lo, (unsigned long long)y.hi, (unsigned long long)y.lo,
              x == y ? "REUSED" : "distinct");
}

// C1: the newest superblock copy fails its CRC; the older copy wins. The first start writes two
// generations (the lease, then the fresh directory's checkpoint commit), so the case needs a restart;
// every later start writes one. The flipped byte is in the block's unused tail, so the damaged copy
// cannot be mistaken for the older one.
void damaged_newest(const char* name) {
  std::string d = tmp("c1"); ObjectID x, y;
  { Engine e(config(d, true)); e.start(); e.stop(); }
  { Engine e(config(d, false)); e.start(); x = refused(e); e.stop(); }
  std::string p = newest(d), b = slurp(p); b[200] ^= 1; put(p, b);
  { Engine e(config(d, false)); e.start(); y = good(e); e.stop(); }
  report(name, x, y);
  (void)!std::system(("rm -rf " + d).c_str());
}

// C2: the reservation's superblock write is acknowledged and lost (both copies stay CRC-valid).
// What the lost lease minted: a refused create (C2), a created object (K3), or a created then deleted
// object (its delete stays in the WAL). Run in a child so an abort is reported, not fatal.
enum class Minted { REFUSED, CREATED, DELETED };
void lost_write(const char* name, Minted what = Minted::REFUSED) {
  std::string d = tmp("c2");
  int out[2]; CHECK_EQ(::pipe(out), 0);
  pid_t c = ::fork(); CHECK(c >= 0);
  if (c == 0) {
    ObjectID xy[2];
    { Engine e(config(d, true)); e.start(); e.stop(); }
    std::string a = slurp(d + "/superblock.a"), b = slurp(d + "/superblock.b");
    { Engine e(config(d, false)); e.start();
      xy[0] = what == Minted::REFUSED ? refused(e) : good(e, what == Minted::DELETED ? 0 : 1);
      if (what == Minted::DELETED) {
        ExecResult r = one(e, 0, [&](Completion k, void* ctx) { remove(xy[0], {}, k, ctx); }).r;
        if (r.status != Status::OK) { std::fprintf(stderr, "delete: %s\n", status_name(r.status)); _exit(5); }
      }
      e.stop(); }
    std::string p = newest(d); put(p, p.back() == 'a' ? a : b);
    { Engine e(config(d, false)); e.start(); xy[1] = good(e); e.stop(); }
    if (::write(out[1], xy, sizeof(xy)) != sizeof(xy)) _exit(3);
    _exit(0);
  }
  ::close(out[1]);
  ObjectID xy[2];
  ssize_t n = ::read(out[0], xy, sizeof(xy));
  int st = 0; CHECK_EQ(::waitpid(c, &st, 0), c);
  if (n == (ssize_t)sizeof(xy) && WIFEXITED(st) && WEXITSTATUS(st) == 0) report(name, xy[0], xy[1]);
  else std::printf("%s: restart ABORTED (signal %d)\n", name, WIFSIGNALED(st) ? WTERMSIG(st) : -1);
  ::close(out[0]);
  (void)!std::system(("rm -rf " + d).c_str());
}

// C3: no fault at all. Sync primary/standby without a control plane: the primary restarts, its new
// lease sees only a refused create, then the standby's directory is started as the primary.
// in_place: promoted with Engine::promote() (the witness PROMOTE path) instead of a restart.
// control: the restarted primary's create succeeds instead (replicated), so its lease is seen.
// Gap modes, each with an acknowledged create in the restarted primary's lease:
//   ASYNC   async replication, standby down (accepted loss, CORE_CONTRACTS 9);
//   DEGRADE sync, standby down, the primary degrades after 200 ms (replica_degrade_gated off, the default);
//   LOST    sync, replicated, then the standby's WAL segment loses that write (one lost write on the standby).
// Then the standby's directory is started as the primary.
enum class Gap { NONE, ASYNC, DEGRADE, LOST };
void failover(const char* name, bool in_place, bool control, Gap gap = Gap::NONE) {
  const bool down = gap == Gap::ASYNC || gap == Gap::DEGRADE;
  std::string pd = tmp("c3p"), sd = tmp("c3s"); ObjectID x, y;
  int out[2]; CHECK_EQ(::pipe(out), 0);
  int ready[2]; CHECK_EQ(::pipe(ready), 0);
  pid_t sb = ::fork(); CHECK(sb >= 0);
  if (sb == 0) {
    sigset_t set; sigemptyset(&set); sigaddset(&set, SIGTERM); sigaddset(&set, SIGUSR1);
    pthread_sigmask(SIG_BLOCK, &set, nullptr);
    Engine::Config c = config(sd, true); c.standby = true; c.standby_host = "127.0.0.1"; c.replica_port = g_port;
    Engine e(c); e.start(); char k = 1; if (::write(ready[1], &k, 1) != 1) _exit(3);
    int sig = 0; sigwait(&set, &sig);
    if (sig == SIGUSR1) {
      e.promote(e.term() + 1); ObjectID r = good(e);
      if (::write(out[1], &r, sizeof(r)) != sizeof(r)) _exit(3);
    }
    e.stop(); _exit(0);
  }
  char k; CHECK_EQ(::read(ready[0], &k, 1), 1);
  pid_t p1 = ::fork(); CHECK(p1 >= 0);
  if (p1 == 0) { Engine e(primary(pd, true)); e.start(); good(e); e.stop(); _exit(0); }
  int st = 0; CHECK_EQ(::waitpid(p1, &st, 0), p1); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  if (down) { ::kill(sb, SIGTERM); CHECK_EQ(::waitpid(sb, &st, 0), sb); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0); }
  std::string seg = segment_path(sd, 0, list_segments(sd, 0).back()), seg_before = slurp(seg);
  pid_t p2 = ::fork(); CHECK(p2 >= 0);
  if (p2 == 0) {
    Engine e(primary(pd, false, gap != Gap::ASYNC, gap == Gap::DEGRADE ? 200 : 0)); e.start();
    ObjectID r = control || gap != Gap::NONE ? good(e) : refused(e); e.stop();
    if (::write(out[1], &r, sizeof(r)) != sizeof(r)) _exit(3);
    _exit(0);
  }
  CHECK_EQ(::read(out[0], &x, sizeof(x)), (ssize_t)sizeof(x));
  CHECK_EQ(::waitpid(p2, &st, 0), p2); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  if (in_place) {
    ::kill(sb, SIGUSR1);
    CHECK_EQ(::read(out[0], &y, sizeof(y)), (ssize_t)sizeof(y));
    ::kill(sb, SIGTERM); CHECK_EQ(::waitpid(sb, &st, 0), sb); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  } else {
    if (!down) { ::kill(sb, SIGTERM); CHECK_EQ(::waitpid(sb, &st, 0), sb); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0); }
    if (gap == Gap::LOST) put(seg, seg_before);
    pid_t v = ::fork(); CHECK(v >= 0);
    if (v == 0) {
      Engine e(config(sd, false)); e.start(); ObjectID r = good(e); e.stop();
      if (::write(out[1], &r, sizeof(r)) != sizeof(r)) _exit(3);
      _exit(0);
    }
    CHECK_EQ(::read(out[0], &y, sizeof(y)), (ssize_t)sizeof(y));
    CHECK_EQ(::waitpid(v, &st, 0), v); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  }
  report(name, x, y);
  (void)!std::system(("rm -rf " + pd + " " + sd).c_str());
}

// P: the promotion's own superblock commit is lost after the new primary acknowledged Y1; the role
// file already says primary, so the node restarts as one and mints Y2. down: the lease authority is
// unreachable at the promotion, which must then not happen.
void lost_promotion(const char* name, bool down = false) {
  std::string pd = tmp("pp"), sd = tmp("ps");
  int out[2]; CHECK_EQ(::pipe(out), 0);
  int ready[2]; CHECK_EQ(::pipe(ready), 0);
  pid_t sb = ::fork(); CHECK(sb >= 0);
  if (sb == 0) {
    sigset_t set; sigemptyset(&set); sigaddset(&set, SIGUSR1); pthread_sigmask(SIG_BLOCK, &set, nullptr);
    Engine::Config c = config(sd, true); c.standby = true; c.standby_host = "127.0.0.1"; c.replica_port = g_port;
    ObjectID xy[2];
    {
      Engine e(c); e.start(); char k = 1; if (::write(ready[1], &k, 1) != 1) _exit(3);
      int sig = 0; sigwait(&set, &sig);
      std::string a = slurp(sd + "/superblock.a"), b = slurp(sd + "/superblock.b");
      g_authority_down = down;
      try { e.promote(e.term() + 1); } catch (const std::exception& ex) {
        std::printf("%s: promotion REFUSED (%s)\n", name, ex.what()); e.stop(); _exit(0);
      }
      xy[0] = good(e); e.stop();
      std::string p = newest(sd); put(p, p.back() == 'a' ? a : b);
    }
    { Engine e(config(sd, false)); e.start(); xy[1] = good(e); e.stop(); }
    if (::write(out[1], xy, sizeof(xy)) != sizeof(xy)) _exit(3);
    _exit(0);
  }
  char k; CHECK_EQ(::read(ready[0], &k, 1), 1);
  pid_t p1 = ::fork(); CHECK(p1 >= 0);
  if (p1 == 0) { Engine e(primary(pd, true)); e.start(); good(e); e.stop(); _exit(0); }
  int st = 0; CHECK_EQ(::waitpid(p1, &st, 0), p1); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  ::kill(sb, SIGUSR1);
  ::close(out[1]);
  ObjectID xy[2];
  ssize_t n = ::read(out[0], xy, sizeof(xy));
  CHECK_EQ(::waitpid(sb, &st, 0), sb); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  if (n == (ssize_t)sizeof(xy)) report(name, xy[0], xy[1]);
  ::close(out[0]);
  (void)!std::system(("rm -rf " + pd + " " + sd).c_str());
}

// A: the lease authority is unreachable when a node starts as primary: the start must fail, minting nothing.
void authority_down_at_start(const char* name) {
  std::string d = tmp("a");
  { Engine e(config(d, true)); e.start(); e.stop(); }
  pid_t c = ::fork(); CHECK(c >= 0);
  if (c == 0) {
    g_authority_down = true;
    try { Engine e(config(d, false)); e.start(); std::printf("%s: STARTED, minted %s\n", name, good(e).to_string().c_str()); e.stop(); }
    catch (const std::exception& ex) { std::printf("%s: start REFUSED (%s)\n", name, ex.what()); }
    _exit(0);
  }
  int st = 0; CHECK_EQ(::waitpid(c, &st, 0), c);
  if (!WIFEXITED(st)) std::printf("%s: start ABORTED (signal %d)\n", name, WTERMSIG(st));
  (void)!std::system(("rm -rf " + d).c_str());
}

// E: every local trace of X is gone (acknowledged, deleted, then the whole directory replaced by a
// fresh one of the same space): stronger than any checkpoint reclaim or superblock rollback.
void evidence_gone(const char* name) {
  std::string d = tmp("e"); ObjectID x, y;
  { Engine e(config(d, true)); e.start(); x = good(e, 0);
    CHECK_EQ(one(e, 0, [&](Completion k, void* ctx) { remove(x, {}, k, ctx); }).r.status, Status::OK); e.stop(); }
  (void)!std::system(("rm -rf " + d + " && mkdir " + d).c_str());
  { Engine e(config(d, true)); e.start(); y = good(e); e.stop(); }
  report(name, x, y);
  (void)!std::system(("rm -rf " + d).c_str());
}

int main() {
  register_type();
  std::setvbuf(stdout, nullptr, _IOLBF, 0);
  g_port = free_ports(20000, 32000, 4);
  damaged_newest("C1 damaged newest superblock copy");
  lost_write("C2 lost superblock write");
  lost_write("K3 control: as C2, the create in the lost lease succeeds", Minted::CREATED);
  failover("C3 failover by restart after a primary restart (no fault)", false, false);
  failover("C4 failover in place (promote) after a primary restart (no fault)", true, false);
  failover("K1 control: as C3, restarted primary's create succeeds", false, true);
  failover("C7 async: acknowledged create not shipped, then failover by restart", false, false, Gap::ASYNC);
  failover("C8 sync, degraded: acknowledged create while the standby is down, then failover by restart", false, false, Gap::DEGRADE);
  failover("C9 sync: acknowledged create replicated, then its write lost on the standby, failover by restart", false, false, Gap::LOST);
  const std::string blocks_dir = tmp("blocks");
  g_blocks = blocks_dir + "/next";
  damaged_newest("C5 as C1, with control-plane lease blocks");
  lost_write("C6 as C2, with control-plane lease blocks");
  failover("K2 control: as C3, with control-plane lease blocks", false, false);
  failover("B4 as C4 (in place), with lease blocks", true, false);
  failover("B7 as C7 (async), with lease blocks", false, false, Gap::ASYNC);
  failover("B8 as C8 (degraded), with lease blocks", false, false, Gap::DEGRADE);
  failover("B9 as C9 (lost write on the standby), with lease blocks", false, false, Gap::LOST);
  lost_write("B3 as K3 (acknowledged create in the lost lease), with lease blocks", Minted::CREATED);
  lost_write("B3d as B3, the acknowledged object deleted before the fault", Minted::DELETED);
  lost_promotion("P1 as above, with lease blocks");
  // L: the proposed rule, emulated without an engine change: blocks of exactly n_shards leases, so
  // every start as primary and every promotion mints only from a block the authority just gave.
  g_block_size = 1;
  damaged_newest("L5 as C5 (C1), every start a fresh block");
  lost_write("L6 as C6 (C2), every start a fresh block");
  lost_write("L3 as B3, every start a fresh block", Minted::CREATED);
  lost_write("L3d as B3d, every start a fresh block", Minted::DELETED);
  failover("L4 as C4 (in place), every start a fresh block", true, false);
  failover("L7 as C7 (async), every start a fresh block", false, false, Gap::ASYNC);
  failover("L8 as C8 (degraded), every start a fresh block", false, false, Gap::DEGRADE);
  failover("L9 as C9 (lost write on the standby), every start a fresh block", false, false, Gap::LOST);
  lost_promotion("P2 promotion commit lost, every start a fresh block");
  lost_promotion("A2 lease authority unreachable at promotion", true);
  authority_down_at_start("A1 lease authority unreachable at a start as primary");
  evidence_gone("E1 all local evidence of an acknowledged, deleted ID gone, every start a fresh block");
  g_blocks.clear(); g_block_size = 65536;
  lost_write("K3d control: as B3d without lease blocks", Minted::DELETED);
  lost_promotion("P0 control: P1 without lease blocks");
  evidence_gone("E0 control: E1 without lease blocks");

  (void)!std::system(("rm -rf " + blocks_dir).c_str());
}
