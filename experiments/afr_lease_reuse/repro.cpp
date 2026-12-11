// U-5 residual / AFR-R-23 lease case (docs/AFR_LEASE_REUSE.md). Not part of the build. Build and run:
//   g++ -std=c++20 -O1 -Iinclude -Itests experiments/afr_lease_reuse/repro.cpp <build>/libsnc_core.a
//       -lmimalloc -lxxhash -luring -lpthread -o /tmp/snc-lease-repro && /tmp/snc-lease-repro
// Each case: a refused create reports ID X (K1: a created one); later a successful create gets ID Y.
// REUSED means Y == X.
#include <csignal>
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

// Stands in for the control plane's leases machine: disjoint blocks of 2^16 from 2^32 up, never repeated.
bool take_block(u64 want, u64& lo, u64& hi) {
  u64 n = 0;
  { std::ifstream f(g_blocks); f >> n; }
  { std::ofstream f(g_blocks, std::ios::trunc); f << n + 1; }
  lo = (u64{1} << 32) + n * 65536; hi = lo + 65536;
  return want <= 65536;
}

Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c; c.runtime.n_shards = 1; c.expected_objects = 4096; c.data_dir = dir; c.init = init;
  c.init_uuid = kUuid; c.wal_segment_bytes = 1u << 20;
  if (!g_blocks.empty()) c.lease_blocks = take_block;
  return c;
}
Engine::Config primary(const std::string& dir, bool init, bool sync = true) {
  Engine::Config c = config(dir, init); c.replica_host = "127.0.0.1"; c.replica_port = g_port;
  c.replica_sync = sync; c.replica_timeout_ms = 0; return c;
}
std::string tmp(const char* tag) {
  std::string t = std::string("/tmp/snc-lease-") + tag + "-XXXXXX"; return mkdtemp(t.data());
}
ExecResult create_with(Engine& eng, bool valid) {
  return one(eng, 0, [&](Completion c, void* ctx) {
    CreateArgs a{}; a.balance_cents = 1; a.created_ns = 1; a.email_len = 1; a.email[0] = 'e'; a.name_len = 1; a.name[0] = 'n';
    create(kTypeId, ByteView(&a, valid ? sizeof(a) : 3), {}, c, ctx); }).r;
}
ObjectID refused(Engine& eng) {
  ExecResult r = create_with(eng, false);
  CHECK(r.status != Status::OK); CHECK(!(r.id == ObjectID{}));
  return r.id;
}
ObjectID good(Engine& eng) {
  ExecResult r = create_with(eng, true); CHECK_EQ(r.status, Status::OK); return r.id;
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
// generations (lease, then the role-tracking flag), so the case needs a restart; every later start
// writes one.
void damaged_newest(const char* name) {
  std::string d = tmp("c1"); ObjectID x, y;
  { Engine e(config(d, true)); e.start(); e.stop(); }
  { Engine e(config(d, false)); e.start(); x = refused(e); e.stop(); }
  std::string p = newest(d), b = slurp(p); b[40] ^= 1; put(p, b);
  { Engine e(config(d, false)); e.start(); y = good(e); e.stop(); }
  report(name, x, y);
  (void)!std::system(("rm -rf " + d).c_str());
}

// C2: the reservation's superblock write is acknowledged and lost (both copies stay CRC-valid).
// control: the create in the lost lease succeeds, so the WAL carries the lease.
void lost_write(const char* name, bool control = false) {
  std::string d = tmp("c2"); ObjectID x, y;
  { Engine e(config(d, true)); e.start(); e.stop(); }
  std::string a = slurp(d + "/superblock.a"), b = slurp(d + "/superblock.b");
  { Engine e(config(d, false)); e.start(); x = control ? good(e) : refused(e); e.stop(); }
  std::string p = newest(d); put(p, p.back() == 'a' ? a : b);
  { Engine e(config(d, false)); e.start(); y = good(e); e.stop(); }
  report(name, x, y);
  (void)!std::system(("rm -rf " + d).c_str());
}

// C3: no fault at all. Sync primary/standby without a control plane: the primary restarts, its new
// lease sees only a refused create, then the standby's directory is started as the primary.
// in_place: promoted with Engine::promote() (the witness PROMOTE path) instead of a restart.
// control: the restarted primary's create succeeds instead (replicated), so its lease is seen.
// async_gap: async replication, the standby down while the restarted primary acknowledges a create
// (accepted loss, CORE_CONTRACTS 9), then the standby's directory is started as the primary.
void failover(const char* name, bool in_place, bool control, bool async_gap = false) {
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
      e.promote(); ObjectID r = good(e);
      if (::write(out[1], &r, sizeof(r)) != sizeof(r)) _exit(3);
    }
    e.stop(); _exit(0);
  }
  char k; CHECK_EQ(::read(ready[0], &k, 1), 1);
  pid_t p1 = ::fork(); CHECK(p1 >= 0);
  if (p1 == 0) { Engine e(primary(pd, true)); e.start(); good(e); e.stop(); _exit(0); }
  int st = 0; CHECK_EQ(::waitpid(p1, &st, 0), p1); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  if (async_gap) { ::kill(sb, SIGTERM); CHECK_EQ(::waitpid(sb, &st, 0), sb); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0); }
  pid_t p2 = ::fork(); CHECK(p2 >= 0);
  if (p2 == 0) {
    Engine e(primary(pd, false, !async_gap)); e.start(); ObjectID r = control || async_gap ? good(e) : refused(e); e.stop();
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
    if (!async_gap) { ::kill(sb, SIGTERM); CHECK_EQ(::waitpid(sb, &st, 0), sb); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0); }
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

int main() {
  register_type();
  std::setvbuf(stdout, nullptr, _IOLBF, 0);
  g_port = free_ports(20000, 32000, 4);
  damaged_newest("C1 damaged newest superblock copy");
  lost_write("C2 lost superblock write");
  lost_write("K3 control: as C2, the create in the lost lease succeeds", true);
  failover("C3 failover by restart after a primary restart (no fault)", false, false);
  failover("C4 failover in place (promote) after a primary restart (no fault)", true, false);
  failover("K1 control: as C3, restarted primary's create succeeds", false, true);
  failover("C7 async: acknowledged create not shipped, then failover by restart", false, false, true);
  g_blocks = tmp("blocks") + "/next";
  damaged_newest("C5 as C1, with control-plane lease blocks");
  lost_write("C6 as C2, with control-plane lease blocks");
  failover("K2 control: as C3, with control-plane lease blocks", false, false);
  (void)!std::system(("rm -rf " + g_blocks.substr(0, g_blocks.rfind('/'))).c_str());
}
