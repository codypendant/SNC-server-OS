// Role provenance after a standby transition (Codex RL-A, RL-B on PR #275).
// Test code only, on main (f7a8d4c); reuses tests/test_lease_authority.cpp's
// harness: primaries in child processes over real sockets, one stand-in
// authority counter, reset by hand so B hands out the blocks A gave (two
// fresh authorities). R-RL-1 and the invalidation rule are EMULATED here (the
// test writes or removes DIR/lease_authority where the proposal would); the
// engine is unchanged. Every expected outcome is asserted: exit 1 on a miss.
// Built with -DRRL2_IMPL (run.sh SRC BUILD impl) against the R-RL-2
// implementation: the "current code" rows are then the real code's, and an
// emulation on top of it changes nothing.
#define main test_lease_authority_main
#include "test_lease_authority.cpp"
#undef main
#ifdef RRL2_IMPL
constexpr bool kImpl = true;
#else
constexpr bool kImpl = false;
#endif

namespace {

enum class Role { INTACT, GONE, DAMAGED };
const char* role_name(Role r) { return r == Role::INTACT ? "intact" : r == Role::GONE ? "gone" : "damaged"; }
enum class Model { CURRENT, RRL1, RRL1_INVALIDATE };
const char* model_name(Model m) {
  return m == Model::CURRENT ? "current code" : m == Model::RRL1 ? "R-RL-1 (emulated)" : "R-RL-1 + invalidation (emulated)";
}
constexpr Uuid kSpaceA2 = {9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9};

// start_primary with a chosen space UUID.
Primary primary_in(const std::string& pd, bool init, u64 id, u16 port, int creates, bool keep, const Uuid& space) {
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
    c.lease_authority = id;
    c.replica_host = "127.0.0.1";
    c.replica_port = port;
    c.replica_sync = false;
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

Engine::Config x_standby_of(const std::string& d, bool init, u16 port, u64 named) {
  Engine::Config c = config(d, init);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.replica_port = port;
  c.lease_authority = named;
  return c;
}

// The primary on A acknowledges 8 creates its standby never receives.
std::set<ObjectID> primary_on_a(const std::string& pa, const Uuid& space) {
  g_id = kId;
  Primary q = primary_in(pa, true, kId, free_ports(34000, 38000, kShards), 8, false, space);
  const std::set<ObjectID> acked = acked_by(q);
  end(q, false);
  CHECK_EQ(acked.size(), u64{8});
  return acked;
}

// d starts as a standby of the primary on A (restarted, on `port`), naming B:
// the handshake is refused, nothing arrives.
void standby_toward_a(const std::string& d, const std::string& pa, const Uuid& space) {
  const u16 port = free_ports(20000, 30000, kShards);
  Engine s(x_standby_of(d, false, port, kOtherId));
  s.start();
  Primary r = primary_in(pa, false, kId, port, 0, true, space);
  ::usleep(300000);
  end(r, true);
  s.stop();
  CHECK(slurp(d + "/role") == "standby\n");
}

void lose_role(const std::string& d, Role r) {
  if (r == Role::GONE) CHECK_EQ(::unlink((d + "/role").c_str()), 0);
  if (r == Role::DAMAGED) put(d + "/role", "garbage\n");
}

// d started as a primary naming B, B handing out A's blocks (a_next).
// Returns -1 if refused, else how many of 8 new IDs A acknowledged.
int x_start_on_b(const std::string& d, u64 a_next, const std::set<ObjectID>& acked) {
  g_id = kOtherId;
  const u64 next = g_next;
  g_next = a_next;
  int reissued = -1;
  try {
    Engine::Config c = config(d, false);
    c.lease_authority = kOtherId;
    Engine e(c);
    e.start();
    reissued = 0;
    for (int k = 0; k < 8; ++k) reissued += acked.count(good(e, static_cast<u16>(k % kShards)));
    e.stop();
  } catch (const std::exception& ex) {
    CHECK(std::string(ex.what()).find("never verified") != std::string::npos);
  }
  g_next = std::max(g_next, next) + (u64{1} << 24);
  g_id = kId;
  return reissued;
}
std::string outcome(int r) { return r < 0 ? "refused" : "started, " + std::to_string(r) + " of 8 reissued"; }

// RL-B (the #275 reproduction, now asserted): D verified B as a standby of a
// primary on B, then a standby toward A naming B (refused), then a primary on B
// with its role file intact (the existing offline promotion). `met_b` false is
// the negative control (no record). `space_a` is A's space.
int rl_b(bool met_b, const Uuid& space_a) {
  const std::string d = tmp(), pb = tmp(), pa = tmp();
  const u16 port_b = free_ports(30000, 34000, kShards);
  {
    Engine s(x_standby_of(d, true, port_b, kOtherId));
    s.start();
    if (met_b) {
      Primary b = start_primary(pb, true, kOtherId, port_b, 0, 0, true);
      CHECK(wait_verified(d));
      end(b, true);
    }
    s.stop();
  }
  CHECK_EQ(verified(d), met_b);
  const u64 a_next = g_next;
  const std::set<ObjectID> acked = primary_on_a(pa, space_a);
  standby_toward_a(d, pa, space_a);
  const int r = x_start_on_b(d, a_next, acked);
  std::printf("  RL-B %s, A's space %s: %s\n", met_b ? "verified on B" : "control (never verified)",
              space_a == kUuid ? "same as B's" : "different", outcome(r).c_str());
  rm(d), rm(pb), rm(pa);
  return r;
}

// RL-A: P is a legitimate primary on B whose standby connects (R-RL-1 would
// record B in P's directory here); then P starts as a standby toward A naming
// B (refused); its role file is then lost, damaged or left; then P starts as a
// primary on B, which hands out A's blocks.
int rl_a(Model m, Role role) {
  const std::string p = tmp(), sb = tmp(), pa = tmp();
  const u16 port_b = free_ports(30000, 34000, kShards);
  {
    Engine s(x_standby_of(sb, true, port_b, kOtherId));
    s.start();
    Primary b = start_primary(p, true, kOtherId, port_b, 0, 0, true);
    CHECK(wait_verified(sb));
    end(b, true);
    s.stop();
  }
  CHECK_EQ(verified(p), kImpl);  // before R-RL-2 a primary records nothing
  if (m != Model::CURRENT) write_lease_authority(p, kOtherId);  // EMULATED R-RL-1
  const u64 a_next = g_next;
  const std::set<ObjectID> acked = primary_on_a(pa, kUuid);
  // EMULATED invalidation: a start as a standby whose role file is not
  // "standby" removes the record before it writes role "standby".
  if (m == Model::RRL1_INVALIDATE && slurp(p + "/role") != "standby\n") ::unlink((p + "/lease_authority").c_str());
  standby_toward_a(p, pa, kUuid);
  lose_role(p, role);
  const int r = x_start_on_b(p, a_next, acked);
  std::printf("  RL-A %-32s role %-7s: %s\n", model_name(m), role_name(role), outcome(r).c_str());
  rm(p), rm(sb), rm(pa);
  return r;
}

// The availability R-RL-1 is for: P met its standby on B, no standby period,
// role file lost or damaged; restarted on B with its own blocks.
int recovery(Model m, Role role) {
  const std::string p = tmp(), sb = tmp();
  const u16 port_b = free_ports(30000, 34000, kShards);
  {
    Engine s(x_standby_of(sb, true, port_b, kOtherId));
    s.start();
    Primary b = start_primary(p, true, kOtherId, port_b, 0, 0, true);
    CHECK(wait_verified(sb));
    end(b, true);
    s.stop();
  }
  if (m != Model::CURRENT) write_lease_authority(p, kOtherId);  // EMULATED R-RL-1
  lose_role(p, role);
  const int r = x_start_on_b(p, g_next, {});
  std::printf("  recovery %-32s role %-7s: %s\n", model_name(m), role_name(role), r < 0 ? "refused" : "started");
  rm(p), rm(sb);
  return r;
}

}  // namespace

int main() {
  register_type();
  // RL-B, current code.
  CHECK_EQ(rl_b(false, kUuid), -1);
  CHECK_EQ(rl_b(true, kUuid), 8);
  CHECK_EQ(rl_b(true, kSpaceA2), 8);
  // RL-A.
  for (const Role r : {Role::INTACT, Role::GONE, Role::DAMAGED}) {
    CHECK_EQ(rl_a(Model::CURRENT, r), -1);
    CHECK_EQ(rl_a(Model::RRL1, r), kImpl ? -1 : 8);
    CHECK_EQ(rl_a(Model::RRL1_INVALIDATE, r), -1);
  }
  // What R-RL-1 recovers, with and without invalidation.
  for (const Role r : {Role::GONE, Role::DAMAGED}) {
    CHECK_EQ(recovery(Model::CURRENT, r) >= 0, kImpl);
    CHECK(recovery(Model::RRL1, r) >= 0);
    CHECK(recovery(Model::RRL1_INVALIDATE, r) >= 0);
  }
  std::printf("offline_promotion_l1f: all expected outcomes held\n");
  return 0;
}
