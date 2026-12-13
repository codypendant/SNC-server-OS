// L1-F's history without role-file loss: a directory verified on authority B
// (standby of a primary on B), then a standby of the primary on A naming B
// (refused, no A records), restarted as a primary on B with its role file
// intact ("standby"): the existing offline promotion. B hands out A's blocks.
// Test code only; reuses tests/test_lease_authority.cpp's harness. See
// docs/AFR_ROLE_LOSS_RECOVERY.md section 4. Build: run.sh.
#define main test_lease_authority_main
#include "test_lease_authority.cpp"
#undef main

namespace {

int offline_promotion(bool verify_on_b) {
  const u16 port = free_ports(20000, 30000, kShards);
  const u16 port_b = free_ports(30000, 34000, kShards);
  const u16 nowhere = free_ports(34000, 38000, kShards);
  const std::string pd = tmp(), pb = tmp(), sd = tmp();

  // 1. sd: standby of a primary on B, verified B (or, the control, never met one).
  {
    Engine::Config c = standby(sd, true, port_b, false);
    c.lease_authority = kOtherId;
    Engine s(c);
    s.start();
    if (verify_on_b) {
      Primary b = start_primary(pb, true, kOtherId, port_b, 0, 0, true);
      CHECK(wait_verified(sd));
      end(b, true);
    }
    s.stop();
  }
  CHECK_EQ(verified(sd), verify_on_b);

  // 2. The primary on A acknowledges 8 creates its standby never receives.
  g_id = kId;
  const u64 a_next = g_next;
  Primary q = start_primary(pd, true, kId, nowhere, 0, 8, false);
  const std::set<ObjectID> acked = acked_by(q);
  end(q, false);
  CHECK_EQ(acked.size(), u64{8});

  // 3. sd as a standby of the primary on A, naming B: refused, no records.
  {
    Engine::Config c = config(sd, false);
    c.standby = true;
    c.standby_host = "127.0.0.1";
    c.replica_port = port;
    c.lease_authority = kOtherId;
    Engine s(c);
    s.start();
    Primary r = start_primary(pd, false, kId, port, 0, 0, true);
    ::usleep(300000);
    end(r, true);
    s.stop();
  }
  std::printf("  role file: %s", slurp(sd + "/role").c_str());

  // 4. sd restarted as a primary naming B, role file intact; B overlaps A.
  g_id = kOtherId;
  const u64 next = g_next;
  g_next = a_next;
  Engine::Config b = config(sd, false);
  b.lease_authority = kOtherId;
  int reissued = -1;
  try {
    Engine e(b);
    e.start();
    reissued = 0;
    for (int k = 0; k < 8; ++k) reissued += acked.count(good(e, static_cast<u16>(k % kShards)));
    e.stop();
    std::printf("  %s: started as a primary on B, %d of 8 new IDs were acknowledged by the primary on A\n",
                verify_on_b ? "verified on B" : "control, never verified", reissued);
  } catch (const std::exception& ex) {
    std::printf("  %s: refused: %s\n", verify_on_b ? "verified on B" : "control, never verified", ex.what());
  }
  // 5. Diagnostic: B's own primary, which never met A, restarted on B the same way.
  if (verify_on_b) {
    g_next = a_next;
    Engine::Config o = config(pb, false);
    o.lease_authority = kOtherId;
    Engine e(o);
    e.start();
    int own = 0;
    for (int k = 0; k < 8; ++k) own += acked.count(good(e, static_cast<u16>(k % kShards)));
    e.stop();
    std::printf("  diagnostic: B's own primary (never met A) restarted on B, %d of 8 new IDs were acknowledged by "
                "the primary on A\n", own);
  }
  g_next = std::max(g_next, next) + (u64{1} << 24);
  g_id = kId;
  rm(pd);
  rm(pb);
  rm(sd);
  return reissued;
}

}  // namespace

int main() {
  register_type();
  const int control = offline_promotion(false);
  const int run = offline_promotion(true);
  std::printf("offline_promotion_l1f: control %s, verified-on-B %s\n", control < 0 ? "refused" : "STARTED",
              run > 0 ? "REPRODUCED" : run == 0 ? "started, no reissue" : "refused");
  return 0;
}
