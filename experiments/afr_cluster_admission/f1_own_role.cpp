// Fable F-1 on docs/AFR_CLUSTER_ADMISSION.md rev 3: can the AD-T2/AD-T2c
// directory (a verified empty standby that later ran as a counter primary,
// acknowledged creates, newest superblock copy then damaged or removed) be
// restarted "as a standby in its own role", the start AD-2 exempts, and then
// promoted? Test code only; the engine is unchanged and AD is EMULATED from
// what is on disk. Exit 1 if an expected outcome does not hold.
#define main test_lease_authority_main
#include "test_lease_authority.cpp"
#undef main
#include <sys/wait.h>

namespace {

int misses = 0;
void expect(bool ok, const std::string& what) {
  std::printf("    %s: %s\n", ok ? "ok" : "MISS", what.c_str());
  if (!ok) ++misses;
}

struct Slot {
  bool valid;
  u64 gen, next_lease, lease_hi;
};
Slot slot(const std::string& d, const char* name) {
  const std::string t = tmp(), from = d + "/superblock." + name;
  if (::access(from.c_str(), F_OK) != 0) {
    rm(t);
    return {false, 0, 0, 0};
  }
  put(t + "/superblock.a", slurp(from));
  const std::optional<Superblock> sb = read_superblock(t);
  rm(t);
  return sb ? Slot{true, sb->generation, sb->next_lease, sb->lease_hi} : Slot{false, 0, 0, 0};
}
std::string role(const std::string& d) {
  if (::access((d + "/role").c_str(), F_OK) != 0) return "(missing)";
  const std::string r = slurp(d + "/role");
  return r == "primary\n" ? "primary" : r == "standby\n" ? "standby" : "(damaged)";
}
void show(const char* what, const std::string& d) {
  const Slot a = slot(d, "a"), b = slot(d, "b");
  std::printf("    %-40s role %-9s a:%s gen %llu next_lease %llu  b:%s gen %llu next_lease %llu\n", what,
              role(d).c_str(), a.valid ? "valid" : "absent/invalid", (unsigned long long)a.gen,
              (unsigned long long)a.next_lease, b.valid ? "valid" : "absent/invalid", (unsigned long long)b.gen,
              (unsigned long long)b.next_lease);
}

// A verified standby of a primary on kOtherId that received nothing (the
// AD-T2 "former empty standby").
std::string empty_standby() {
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
  return d;
}

// Runs it as a counter primary (no lease source) in a child: records the
// role at the moment the first create is acknowledged, creates and deletes,
// then dies before any checkpoint or stop. Returns the role seen at the first ack.
std::string counter_run(const std::string& d, int creates) {
  const std::string mark = d + ".role-at-first-ack";
  const pid_t pid = ::fork();
  CHECK(pid >= 0);
  if (pid == 0) {
    Engine e(config(d, false, /*blocks=*/false));
    e.start();
    for (int k = 0; k < creates; ++k) {
      const ExecResult r = create_on(e, static_cast<u16>(k % kShards), true);
      if (r.status != Status::OK) std::_Exit(4);
      if (k == 0) put(mark, role(d));
    }
    std::_Exit(0);
  }
  int st = 0;
  CHECK_EQ(::waitpid(pid, &st, 0), pid);
  CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 0);
  const std::string r = slurp(mark);
  ::unlink(mark.c_str());
  return r;
}

// The newest copy (the counter run's) damaged or removed.
void lose_newest(const std::string& d, bool remove) {
  const Slot a = slot(d, "a"), b = slot(d, "b");
  const std::string newest = d + (a.valid && (!b.valid || a.gen > b.gen) ? "/superblock.a" : "/superblock.b");
  if (remove) CHECK_EQ(::unlink(newest.c_str()), 0);
  else put(newest, std::string(4096, 'x'));
}

// A start with --standby (and optionally --adopt-role standby). Returns
// "started (entering)", "started (own role)" or "refused: ...". Whether it was
// an entering start is read from the role file before the start, the same
// test the engine uses (engine.cpp: entering = standby && role != STANDBY).
std::string standby_start(const std::string& d, bool adopt) {
  const bool entering = role(d) != "standby";
  Engine::Config c = config(d, false);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.replica_port = free_ports(34000, 38000, kShards);
  c.lease_authority = kOtherId;
  if (adopt) c.adopt_role = Engine::Config::AdoptRole::STANDBY;
  try {
    Engine s(c);
    s.start();
    s.stop();
    return entering ? "started (entering: AD-2 applies)" : "started (own role: AD-2 exempt)";
  } catch (const std::exception& ex) {
    return std::string("refused: ") + ex.what();
  }
}

}  // namespace

int main() {
  std::setvbuf(stdout, nullptr, _IONBF, 0);
  register_type();
  for (const bool remove : {false, true}) {
    std::printf("%s: newest copy %s\n", remove ? "AD-T2c" : "AD-T2", remove ? "removed" : "damaged");
    for (const char* variant : {"role as left", "role file removed", "role file removed, --adopt-role standby",
                                "role file damaged"}) {
      const std::string d = empty_standby();
      show("verified empty standby", d);
      expect(role(d) == "standby" && slot(d, "a").next_lease <= 1 + kShards, "role standby, no counter yet");
      const std::string at_ack = counter_run(d, 8);
      show("after counter run (8 acked creates)", d);
      expect(at_ack == "primary", "role file already 'primary' when the first create was acknowledged (got " + at_ack + ")");
      lose_newest(d, remove);
      if (std::string(variant).find("removed") != std::string::npos) CHECK_EQ(::unlink((d + "/role").c_str()), 0);
      if (std::string(variant).find("damaged") != std::string::npos) put(d + "/role", "garbage\n");
      show((std::string("fault, ") + variant).c_str(), d);
      const Slot a = slot(d, "a"), b = slot(d, "b");
      const Slot& s = a.valid ? a : b;
      std::printf("    recovery reads next_lease %llu lease_hi %llu: M is %s\n", (unsigned long long)s.next_lease,
                  (unsigned long long)s.lease_hi, s.lease_hi == 0 && s.next_lease > 1 ? "true" : "false (hidden)");
      const std::string r = standby_start(d, std::string(variant).find("adopt") != std::string::npos);
      std::printf("    --standby start: %s\n", r.c_str());
      expect(r.rfind("started (own role", 0) != 0, std::string(variant) + ": the --standby start is not an own-role start");
      rm(d);
    }
  }
  std::printf(misses == 0 ? "all expected outcomes held\n" : "%d expected outcome(s) did not hold\n", misses);
  return misses == 0 ? 0 : 1;
}
