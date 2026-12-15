// Codex SL-1 on PR #284: a standalone primary (no lease source) whose role
// file is lost, today and under rule N3 (docs/AFR_SPACE_LINEAGE.md). Test code
// only; the engine is unchanged. N3 is EMULATED: the start is skipped when the
// gate N3 proposes (engine.cpp:1112 without `cfg_.lease_blocks`) would refuse.
// Also prints what a directory holds after the fault, for the question whether
// anything durable tells a standalone primary's directory from a standby's.
// Every expected outcome is asserted: exit 1 on a miss.
#define main test_lease_authority_main
#include "test_lease_authority.cpp"
#undef main

namespace {

ObjectID mk(Engine& e, u16 shard) {
  const ExecResult r = create_on(e, shard, true);
  if (r.status != Status::OK) std::printf("    create: %s\n", status_name(r.status));
  CHECK_EQ(r.status, Status::OK);
  return r.id;
}

struct Disk {
  std::string role;
  bool tracked, verified_file, history_file;
  u64 record, lease_hi, next_lease;
  // Everything but next_lease, a mint position rather than a record of
  // what the directory was (it differs below, and section 4 N3 of the design
  // says why it is not provenance).
  bool same_records(const Disk& o) const {
    return role == o.role && tracked == o.tracked && verified_file == o.verified_file &&
           history_file == o.history_file && record == o.record && lease_hi == o.lease_hi;
  }
};
Disk disk(const std::string& d) {
  const std::optional<Superblock> sb = read_superblock(d);
  CHECK(sb.has_value());
  History h;
  u64 v = 0;
  const std::string r = ::access((d + "/role").c_str(), F_OK) == 0 ? slurp(d + "/role") : "(missing)";
  return {r == "primary\n" ? "primary" : r == "standby\n" ? "standby" : r == "(missing)" ? r : "(damaged)",
          (sb->flags & kSbRoleTracked) != 0,
          read_lease_authority(d, v) == AuthorityRead::OK,
          read_history(d, h) == HistoryRead::OK,
          sb->lease_authority, sb->lease_hi, sb->next_lease};
}
void print(const char* what, const Disk& k) {
  std::printf("    %-34s role %-9s tracked %d record %llu lease_hi %llu next_lease %llu verified-file %d history-file %d\n",
              what, k.role.c_str(), k.tracked, (unsigned long long)k.record, (unsigned long long)k.lease_hi,
              (unsigned long long)k.next_lease, k.verified_file, k.history_file);
}
// The start gate as N3 proposes it, for a start as a primary.
bool n3_refuses(const Disk& k) { return k.role != "primary" && k.tracked && !k.verified_file; }

Engine::Config standalone(const std::string& d, bool init) {
  Engine::Config c = config(d, init, /*blocks=*/false);
  c.init_uuid = Uuid{};  // generated, as N1 requires of a directory that can mint
  return c;
}

// Starts d as a standalone primary (no lease source). "started" or "refused: <why>".
std::string start_standalone(const std::string& d, int creates) {
  try {
    Engine e(standalone(d, false));
    e.start();
    for (int k = 0; k < creates; ++k) (void)mk(e, static_cast<u16>(k % kShards));
    e.stop();
    return "started";
  } catch (const std::exception& ex) {
    return std::string("refused: ") + ex.what();
  }
}

// A standalone primary created, `creates` objects, stopped.
std::string founder(int creates) {
  const std::string d = tmp();
  Engine e(standalone(d, true));
  e.start();
  for (int k = 0; k < creates; ++k) (void)mk(e, static_cast<u16>(k % kShards));
  e.stop();
  CHECK(slurp(d + "/role") == "primary\n");
  return d;
}

// A standby of a primary on B that verified B (handshake accepted), received
// nothing that was minted (the primary created nothing), stopped.
std::string connected_standby() {
  const std::string d = tmp(), pb = tmp();
  const u16 port = free_ports(30000, 34000, kShards);
  Engine::Config c = config(d, true);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.replica_port = port;
  c.lease_authority = kOtherId;
  {
    Engine s(c);
    s.start();
    g_id = kOtherId;
    Primary b = start_primary(pb, true, kOtherId, port, 0, 0, true);
    CHECK(wait_verified(d));
    end(b, true);
    s.stop();
    g_id = kId;
  }
  rm(pb);
  CHECK(slurp(d + "/role") == "standby\n");
  return d;
}

// A standby that never met its primary (review A's E3b directory).
std::string unconnected_standby() {
  const std::string d = tmp();
  Engine::Config c = config(d, true);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.replica_port = free_ports(34000, 38000, kShards);
  c.lease_authority = kOtherId;
  Engine s(c);
  s.start();
  ::usleep(200000);
  s.stop();
  return d;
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
  std::printf("SL-1: standalone primary, role file lost (no lease source anywhere)\n");
  for (const char* fault : {"role file removed", "role file damaged"}) {
    const std::string d = founder(8);
    if (fault[10] == 'r') CHECK_EQ(::unlink((d + "/role").c_str()), 0);
    else put(d + "/role", "garbage\n");
    const Disk k = disk(d);
    print(fault, k);
    const std::string today = start_standalone(d, 8);
    std::printf("    today:          %s\n", today.c_str());
    expect(today == "started", "today a standalone primary restarts after losing its role file");
    std::printf("    N3 (emulated):  %s\n", n3_refuses(k) ? "refused (may hold a standby's records, never verified)" : "started");
    expect(n3_refuses(k), "N3 refuses it");
    expect(slurp(d + "/role") == "primary\n", "today's start wrote role primary");
    rm(d);
  }

  std::printf("E3b: a standby that never met its primary, started standalone (role intact)\n");
  {
    const std::string d = unconnected_standby();
    const Disk k = disk(d);
    print("never-connected standby", k);
    const std::string today = start_standalone(d, 1);
    std::printf("    today:          %s\n", today.c_str());
    expect(today == "started", "today E3b starts as a standalone primary");
    expect(n3_refuses(k), "N3 refuses E3b");
    std::printf("    N3 (emulated):  refused\n");
    rm(d);
  }

  std::printf("Provenance: what each directory holds after the fault (role file and verified-authority file lost)\n");
  {
    const std::string a = founder(0), c = connected_standby(), u = unconnected_standby();
    CHECK_EQ(::unlink((a + "/role").c_str()), 0);
    CHECK_EQ(::unlink((c + "/role").c_str()), 0);
    CHECK_EQ(::unlink((c + "/lease_authority").c_str()), 0);
    CHECK_EQ(::unlink((u + "/role").c_str()), 0);
    const Disk ka = disk(a), kc = disk(c), ku = disk(u);
    print("standalone founder, role lost", ka);
    print("verified standby, both files lost", kc);
    print("never-connected standby, role lost", ku);
    expect(ka.same_records(kc), "a standalone founder's directory and a verified standby's look the same");
    expect(ka.history_file && kc.history_file && !ku.history_file,
           "only the never-connected standby lacks a history file");
    std::printf("    founder and verified standby alike in role, tracking, record, lease block, verified file, history file: %s\n",
                ka.same_records(kc) ? "yes" : "no");
    std::printf("    today, standalone start: founder %s; verified standby %s; never-connected standby %s\n",
                start_standalone(a, 1).c_str(), start_standalone(c, 1).c_str(), start_standalone(u, 1).c_str());
    rm(a), rm(c), rm(u);
  }
  std::printf(misses == 0 ? "all expected outcomes held\n" : "%d expected outcome(s) did not hold\n", misses);
  return misses == 0 ? 0 : 1;
}
