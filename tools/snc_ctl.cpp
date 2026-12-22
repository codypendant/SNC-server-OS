// snc_ctl: the cluster's placement map (docs/CONTROL_PLANE.md).
//
//   snc_ctl --control HOST:PORT,... get
//       prints the map the control plane holds (one line), or "none".
//   snc_ctl --control HOST:PORT,... init --nodes ID@HOST:ADMIN,...
//                                         --groups GROUP,GROUP,...
//       writes the first map (placement epoch 1): a random cluster ID, the
//       nodes, and one replication group per GROUP, each
//       SHARDS:NODE/LINK/CLIENT+NODE/LINK/CLIENT... (members in order; which
//       is primary is HA state, not placement), with a random space UUID.
//       Slots are split in contiguous ranges by shard count. Refused once a
//       map exists (the same map again is accepted).
//
//   snc_ctl --control HOST:PORT,... lease-authority
//       prints the identity of the lease authority those members run (hex;
//       chosen on first use): every node of a cluster of two or more groups
//       is started with snc_server --lease-authority ID
//       (docs/AFR_LEASE_REUSE.md 7.7). --control may name lone --leases
//       witnesses here.
//
//   snc_ctl --control HOST:PORT,... move SLOT GROUP
//       moves SLOT to replication group GROUP (docs/MIGRATION.md), or
//       carries on the move of SLOT in progress; prints DONE, ABORTED,
//       BUSY ..., or STUCK <why> (then run it again: every step resumes);
//       REFUSED lineage ... (the two groups are not on one lease authority,
//       nothing recorded) and ABORTED ... E_LINEAGE (a node refused the
//       move's lineage) exit 1.
//   snc_ctl --control HOST:PORT,... [--placement-v2] placement backfill
//       sets the arrival (placement v2) of slots that moved before v2, from
//       unambiguous evidence only (docs/MIGRATION_FAIL_CLOSED.md 15); prints
//       BACKFILLED N at epoch E, or NOTHING, and the slots it could not
//       settle (UNRESOLVED). Needs --placement-v2: it writes v2.
//   --placement-v2 (with move or init): write placement v2, recording each
//       commit's arrival. Only once every node, driver and snc_ctl reads v2;
//       a placement already v2 stays v2 whatever the flag. There is no
//       command back to v1 (docs/MIGRATION_FAIL_CLOSED.md 15, "Rollback").
//   snc_ctl --control HOST:PORT,... move --abort SLOT
//       aborts the move of SLOT if it has not committed (ABORTED, NONE,
//       or "NO committed": then only finishing it with move is possible).
//
// Offline, on a stopped witness's state file (docs/AFR_AUTHORITY_REFOUND.md
// 4.1, 4.3; never on a running witness):
//
//   snc_ctl witness-state FILE
//       prints the leases machine: chosen version, next and ID, the accepted
//       value's version and next (- if none), the open instance, and the
//       file's SHA-256.
//   snc_ctl high-water DIR
//       on a stopped data directory: its two lease authority records (the
//       superblock's, 0 = none; the lease_authority file's, or missing) and
//       its lease high-water (docs/AFR_AUTHORITY_REFOUND.md 4.2).
//   snc_ctl refound-state IN OUT --from B --lineage L --new NEW|random
//                                --floor F --version V
//       writes OUT (which must not exist): IN with the leases machine
//       replaced by the chosen value "next max(N,F) id NEW by refound" at
//       version V, nothing promised or accepted. B is the ID in IN (0 for
//       a backup from before the authority had one), L the ID the
//       directories record; IDs in hex. Refused unless B is L or 0, NEW is
//       neither 0 nor L, F >= 2^32 and covers IN's accepted value, V is
//       above every leases version and instance in IN and below 2^63, IN's
//       leases values read whole (damaged evidence refused), and one more take
//       of 2^32 fits below 2^56. Prints the record and OUT's SHA-256.
//
// --control lists the control members (the witnesses). Nodes are then
// started with snc_server --control ... --node-id ID.
// --tls-dir DIR --cluster-name NAME (docs/PORT_AUTHENTICATION_DESIGN.md):
// mutual TLS with an operator certificate; --control entries are then
// NAME@HOST:PORT, and move and backfill expect each map node's admin port
// to answer as node-<NodeID>. Without --tls-dir, loopback only.
#include <openssl/evp.h>
#include <fcntl.h>
#include <sys/file.h>
#include <sys/stat.h>

#include <algorithm>
#include <cerrno>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <random>
#include <sstream>
#include <string>
#include <vector>

#include "control.h"
#include "migrate.h"
#include "paxos.h"
#include "snc/storage.h"
#include "snc/wal_format.h"

using namespace snc;

namespace {

std::vector<std::string> split(const std::string& s, char sep) {
  std::vector<std::string> out;
  std::istringstream in(s);
  for (std::string x; std::getline(in, x, sep);) out.push_back(x);
  return out;
}

int usage() {
  std::fprintf(stderr,
               "usage: snc_ctl --control HOST:PORT,... get | lease-authority\n"
               "       snc_ctl --control HOST:PORT,... init --nodes ID@HOST:ADMIN,... "
               "--groups SHARDS:NODE/LINK/CLIENT+...,...\n"
               "       snc_ctl --control HOST:PORT,... [--placement-v2] move [--stop-after STEP] [--chunk N] SLOT GROUP | move --abort SLOT\n"
               "       snc_ctl --control HOST:PORT,... --placement-v2 placement backfill\n"
               "STEP (for crash tests): prepared copying copied sealed staged committed activated\n"
               "N: objects per request when copying ahead of the seal (default 8)\n"
               "       snc_ctl witness-state FILE | high-water DIR\n"
               "       snc_ctl refound-state IN OUT --from B --lineage L --new NEW|random --floor F --version V\n");
  return 2;
}

constexpr u64 kTakeMax = u64{1} << 32;            // largest LEASES TAKE count (snc_witness.cpp leases())
constexpr u64 kLeaseLimit = (u64{1} << 56) - 1;  // as snc_witness.cpp

bool hex_u64(const std::string& s, u64& out) {
  if (s.empty() || s.size() > 16 || s.find_first_not_of("0123456789abcdefABCDEF") != std::string::npos) return false;
  out = std::stoull(s, nullptr, 16);
  return true;
}
bool dec_u64(const std::string& s, u64& out) {
  if (s.empty() || s.size() > 20 || s.find_first_not_of("0123456789") != std::string::npos) return false;
  try {
    out = std::stoull(s);
  } catch (const std::exception&) {
    return false;
  }
  return true;
}
bool dec_max(const std::string& s, u64 max, u64& out) { return dec_u64(s, out) && out <= max; }
std::string hex16(u64 v) {
  char b[17];
  std::snprintf(b, sizeof(b), "%016llx", (unsigned long long)v);
  return b;
}

// A leases body as the witness writes it: "next N id X by TAG", or "next N
// by TAG" from before identities (ID 0), or empty (no round yet: the first
// block is 2^32). Anything else is damaged evidence, never read in part.
bool leases_body(const std::string& b, u64& next, u64& id) {
  next = kFirstBlockLease;
  id = 0;
  if (b.empty()) return true;
  std::vector<std::string> t;
  std::istringstream in(b);
  for (std::string x; in >> x;) t.push_back(x);
  const bool with_id = t.size() == 6 && t[2] == "id" && t[3].size() == 16 && hex_u64(t[3], id);
  return (with_id || (t.size() == 4 && t[2] != "id")) && t[0] == "next" && dec_u64(t[1], next) &&
         next <= kLeaseLimit && t[t.size() - 2] == "by";
}

std::string file_sha256(const std::string& path) {
  std::ifstream f(path, std::ios::binary);
  const std::string data((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
  unsigned char md[EVP_MAX_MD_SIZE];
  unsigned len = 0;
  if (!f.good() && !f.eof()) return "";
  if (EVP_Digest(data.data(), data.size(), md, &len, EVP_sha256(), nullptr) != 1) return "";
  std::string out;
  char b[3];
  for (unsigned i = 0; i < len; ++i) {
    std::snprintf(b, sizeof(b), "%02x", md[i]);
    out += b;
  }
  return out;
}

// Loads a stopped witness's state file with the witness's own rules (any
// line it cannot read stops snc_ctl, exit 2).
bool load_state(const std::string& path, paxos::Node& n) {
  struct stat st;
  if (::stat(path.c_str(), &st) != 0) {
    std::fprintf(stderr, "snc_ctl: %s: %s\n", path.c_str(), std::strerror(errno));
    return false;
  }
  n.init(path, {}, 0, /*legacy=*/"ha/0");
  return true;
}

int witness_state(int argc, char** argv) {
  if (argc != 3) return usage();
  paxos::Node n;
  if (!load_state(argv[2], n)) return 1;
  const paxos::Node::Acceptor a = n.acceptor("leases");
  u64 next = 0, id = 0, acc_next = 0, acc_id = 0;
  if (!leases_body(a.chosen.body, next, id)) {
    std::fprintf(stderr, "snc_ctl: cannot read the chosen leases value: %s\n", a.chosen.body.c_str());
    return 1;
  }
  const bool accepted = a.acc_ballot != 0;
  if (accepted && !leases_body(a.acc_value.body, acc_next, acc_id)) {
    std::fprintf(stderr, "snc_ctl: cannot read the accepted leases value: %s\n", a.acc_value.body.c_str());
    return 1;
  }
  const std::string sha = file_sha256(argv[2]);
  std::printf("leases chosen_version=%llu next=%llu id=%s accepted_version=%s accepted_next=%s open=%llu sha256=%s\n",
              (unsigned long long)a.chosen.version, (unsigned long long)next, hex16(id).c_str(),
              accepted ? std::to_string(a.acc_value.version).c_str() : "-",
              accepted ? std::to_string(acc_next).c_str() : "-", (unsigned long long)a.open_v, sha.c_str());
  return sha.empty() ? 1 : 0;
}

int high_water(int argc, char** argv) {
  if (argc != 3) return usage();
  const std::string dir = argv[2];
  const int lfd = ::open(dir.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC);
  if (lfd < 0) {
    std::fprintf(stderr, "snc_ctl: cannot open %s\n", dir.c_str());
    return 1;
  }
  if (::flock(lfd, LOCK_EX | LOCK_NB) != 0) {
    std::fprintf(stderr, "snc_ctl: %s is in use by a running engine (its lock is held): stop it first\n", dir.c_str());
    return 1;
  }
  const std::optional<Superblock> sb = read_superblock(dir);
  if (!sb) {
    std::fprintf(stderr, "snc_ctl: no valid superblock in %s\n", dir.c_str());
    return 1;
  }
  u64 file = 0;
  const AuthorityRead r = read_lease_authority(dir, file);
  if (r == AuthorityRead::DAMAGED) {
    std::fprintf(stderr, "snc_ctl: the lease_authority file in %s is damaged\n", dir.c_str());
    return 1;
  }
  u64 hw = 0;
  try {
    hw = lease_high_water(dir, *sb);
  } catch (const std::exception& e) {
    std::fprintf(stderr, "snc_ctl: %s\n", e.what());
    return 1;
  }
  std::printf("authority superblock=%s file=%s lease_lo=%llu lease_hi=%llu next_lease=%llu high_water=%llu\n",
              hex16(sb->lease_authority).c_str(), r == AuthorityRead::OK ? hex16(file).c_str() : "missing",
              (unsigned long long)sb->lease_lo, (unsigned long long)sb->lease_hi,
              (unsigned long long)sb->next_lease, (unsigned long long)hw);
  return 0;
}

int refound_state(int argc, char** argv) {
  if (argc != 14) return usage();
  const std::string in_path = argv[2], out_path = argv[3];
  u64 b = 0, l = 0, fresh = 0, f = 0, v = 0;
  bool has_b = false, has_l = false, has_new = false, has_f = false, has_v = false;
  for (int i = 4; i + 1 < argc; i += 2) {
    const std::string k = argv[i], x = argv[i + 1];
    bool ok = false;
    if (k == "--from") ok = !has_b && (has_b = hex_u64(x, b));
    else if (k == "--lineage") ok = !has_l && (has_l = hex_u64(x, l));
    else if (k == "--new" && x == "random") {
      std::random_device rd;
      fresh = ((u64{rd()} << 32) | rd()) | 1;
      ok = !has_new && (has_new = true);
    } else if (k == "--new") ok = !has_new && (has_new = hex_u64(x, fresh));
    else if (k == "--floor") ok = !has_f && (has_f = dec_u64(x, f));
    else if (k == "--version") ok = !has_v && (has_v = dec_u64(x, v));
    if (!ok) return usage();
  }
  if (!(has_b && has_l && has_new && has_f && has_v)) return usage();
  auto refuse = [](const std::string& why) {
    std::fprintf(stderr, "snc_ctl: refound refused: %s\n", why.c_str());
    return 1;
  };
  struct stat st;
  if (::stat(out_path.c_str(), &st) == 0) return refuse(out_path + " exists");
  paxos::Node n;
  if (!load_state(in_path, n)) return 1;
  const paxos::Node::Acceptor a = n.acceptor("leases");
  u64 next = 0, id = 0;
  if (!leases_body(a.chosen.body, next, id)) return refuse("cannot read the chosen leases value: " + a.chosen.body);
  if (l == 0) return refuse("--lineage is 0");
  if (id != b) return refuse("the leases ID in " + in_path + " is " + hex16(id) + ", not --from " + hex16(b));
  if (b != l && b != 0) return refuse("--from must be --lineage, or 0 for a backup from before the authority's ID");
  if (fresh == 0 || fresh == l) return refuse("--new must be nonzero and differ from --lineage");
  if (f < kFirstBlockLease) return refuse("--floor is below 2^32");
  const u64 top = std::max({a.chosen.version, a.open_v, a.acc_value.version});
  if (v <= top) return refuse("--version must be above " + std::to_string(top) + " (leases chosen, open, accepted)");
  if (v >= u64{1} << 63) return refuse("--version must be below 2^63 (room for the instances after it)");
  if (a.acc_ballot != 0) {
    u64 acc_next = 0, acc_id = 0;
    if (!leases_body(a.acc_value.body, acc_next, acc_id))
      return refuse("cannot read the accepted leases value: " + a.acc_value.body);
    if (acc_next > f) return refuse("--floor is below the accepted value's next " + std::to_string(acc_next));
  }
  const u64 start = std::max(next, f);
  if (start > kLeaseLimit - kTakeMax) return refuse("lease space exhausted");
  const std::string body = "next " + std::to_string(start) + " id " + hex16(fresh) + " by refound";
  n.write_reset("leases", paxos::Value{v, body}, out_path);
  paxos::Node check;
  load_state(out_path, check);
  const paxos::Node::Acceptor c = check.acceptor("leases");
  if (c.chosen.version != v || c.chosen.body != body || c.open_v != v + 1 || c.promised != 0 || c.acc_ballot != 0)
    return refuse(out_path + " does not read back as written");
  const std::string sha = file_sha256(out_path);
  std::printf("refound from=%s lineage=%s new=%s floor=%llu version=%llu next=%llu sha256=%s\n", hex16(b).c_str(),
              hex16(l).c_str(), hex16(fresh).c_str(), (unsigned long long)f, (unsigned long long)v,
              (unsigned long long)start, sha.c_str());
  return sha.empty() ? 1 : 0;
}

}  // namespace

int main(int argc, char** argv) {
  if (argc > 1 && std::string(argv[1]) == "witness-state") return witness_state(argc, argv);
  if (argc > 1 && std::string(argv[1]) == "refound-state") return refound_state(argc, argv);
  if (argc > 1 && std::string(argv[1]) == "high-water") return high_water(argc, argv);
  control::Members ms;
  std::vector<std::string> names;
  std::string cmd, nodes_arg, groups_arg, tls_dir, cluster_name;
  std::vector<std::string> move_args;
  bool v2 = false;
  for (int i = 1; i < argc; ++i) {
    const std::string k = argv[i];
    if (k == "--placement-v2") {
      v2 = true;
      continue;
    }
    if (k == "placement" && i + 1 < argc && std::string(argv[i + 1]) == "backfill") {
      cmd = "backfill";
      ++i;
      continue;
    }
    if (k == "get" || k == "init" || k == "lease-authority") {
      cmd = k;
      continue;
    }
    if (k == "move") {
      cmd = k;
      for (++i; i < argc; ++i) move_args.push_back(argv[i]);
      break;
    }
    if (i + 1 >= argc) return usage();
    const std::string v = argv[++i];
    if (k == "--control") {
      if (!control::parse_members(v, ms, &names)) return usage();
    } else if (k == "--tls-dir") {
      tls_dir = v;
    } else if (k == "--cluster-name") {
      cluster_name = v;
    } else if (k == "--nodes") {
      nodes_arg = v;
    } else if (k == "--groups") {
      groups_arg = v;
    } else {
      return usage();
    }
  }
  if (ms.empty() || cmd.empty() || tls_dir.empty() != cluster_name.empty()) return usage();
  if (!tls_dir.empty()) {
    if (const std::string why = tls::init(tls_dir, cluster_name, tls::OPERATOR); !why.empty()) {
      std::fprintf(stderr, "snc_ctl: TLS: %s\n", why.c_str());
      return 2;
    }
  }
  if (const std::string why = control::bind_members(ms, names); !why.empty()) {
    std::fprintf(stderr, "snc_ctl: --control %s\n", why.c_str());
    return 2;
  }

  if (cmd == "get") {
    Placement p;
    std::string why;
    switch (control::get(ms, p, why)) {
      case control::Got::MAP: std::printf("%s\n", p.encode().c_str()); return 0;
      case control::Got::NONE: std::printf("none\n"); return 0;
      case control::Got::UNREACHABLE: std::fprintf(stderr, "snc_ctl: %s\n", why.c_str()); return 1;
    }
  }

  if (cmd == "lease-authority") {
    u64 id = 0;
    if (!control::lease_authority_id(ms, id)) {
      std::fprintf(stderr, "snc_ctl: no lease authority answered\n");
      return 1;
    }
    std::printf("%016llx\n", (unsigned long long)id);
    return 0;
  }

  if (cmd == "backfill") {
    if (!v2) {
      std::fprintf(stderr, "snc_ctl: backfill writes placement v2: pass --placement-v2 once every node reads v2\n");
      return 2;
    }
    migrate::Driver d(ms);
    d.deadline_ms = 60000;
    const std::string r = d.backfill();
    std::fputs(d.log.c_str(), stderr);
    std::printf("%s\n", r.c_str());
    return r.rfind("BACKFILLED", 0) == 0 || r.rfind("NOTHING", 0) == 0 ? 0 : 1;
  }

  if (cmd == "move") {
    migrate::Driver d(ms);
    d.deadline_ms = 60000;
    d.placement_v2 = v2;
    while (move_args.size() >= 4 && (move_args[0] == "--stop-after" || move_args[0] == "--chunk")) {
      const std::string v = move_args[1];
      if (move_args[0] == "--chunk") d.chunk = std::max(1, std::atoi(v.c_str()));
      else d.stop_at = [v](const std::string& step) { return step == v; };
      move_args.erase(move_args.begin(), move_args.begin() + 2);
    }
    std::string r;
    u64 slot = 0, group = 0;
    if (move_args.size() == 2 && move_args[0] == "--abort") {
      if (!dec_max(move_args[1], kSlots - 1, slot)) return usage();
      r = d.abort(static_cast<u16>(slot));
    } else if (move_args.size() == 2) {
      if (!dec_max(move_args[0], kSlots - 1, slot) || !dec_max(move_args[1], 0xffff, group)) return usage();
      r = d.move(static_cast<u16>(slot), static_cast<u16>(group));
    } else {
      return usage();
    }
    std::fputs(d.log.c_str(), stderr);
    std::printf("%s\n", r.c_str());
    const bool refused = r.find("E_LINEAGE") != std::string::npos;
    return !refused && (r == "DONE" || r.rfind("ABORTED", 0) == 0 || r == "NONE" || r.rfind("STOPPED", 0) == 0) ? 0 : 1;
  }

  // init
  if (nodes_arg.empty() || nodes_arg.back() == ',' || groups_arg.empty() || groups_arg.back() == ',') {
    std::fprintf(stderr, "snc_ctl: --nodes and --groups take a list with no trailing comma\n");
    return 2;
  }
  std::vector<PlacementNode> nodes;
  for (const std::string& e : split(nodes_arg, ',')) {
    const auto at = e.find('@');
    PlacementNode n;
    unsigned port = 0;
    u64 id = 0;
    if (at == std::string::npos || !dec_max(e.substr(0, at), 0xffffffff, id) ||
        !ha::parse_hostport(e.substr(at + 1), n.host, port)) {
      std::fprintf(stderr, "snc_ctl: bad node '%s' (ID@HOST:ADMIN)\n", e.c_str());
      return 2;
    }
    n.id = static_cast<u32>(id);
    n.admin_port = static_cast<u16>(port);
    nodes.push_back(n);
  }
  std::vector<PlacementGroup> groups;
  for (const std::string& e : split(groups_arg, ',')) {
    const auto colon = e.find(':');
    PlacementGroup g;
    u64 shards = 0;
    if (colon == std::string::npos || !dec_max(e.substr(0, colon), 0xffff, shards) || e.back() == '+') {
      std::fprintf(stderr, "snc_ctl: bad group '%s' (SHARDS:NODE/LINK/CLIENT+...)\n", e.c_str());
      return 2;
    }
    g.n_shards = static_cast<u16>(shards);
    g.space = random_uuid();
    for (const std::string& m : split(e.substr(colon + 1), '+')) {
      const auto f = split(m, '/');
      u64 node = 0, link = 0, client = 0;
      if (f.size() != 3 || m.back() == '/' || !dec_max(f[0], 0xffffffff, node) || !dec_max(f[1], 0xffff, link) ||
          !dec_max(f[2], 0xffff, client)) {
        std::fprintf(stderr, "snc_ctl: bad member '%s' (NODE/LINK/CLIENT)\n", m.c_str());
        return 2;
      }
      g.members.push_back({static_cast<u32>(node), static_cast<u16>(link), static_cast<u16>(client)});
    }
    groups.push_back(std::move(g));
  }
  Placement p;
  try {
    p = Placement::initial(random_uuid(), nodes, groups);
    if (v2) p.version = 2;
  } catch (const std::exception& e) {
    std::fprintf(stderr, "snc_ctl: %s\n", e.what());
    return 2;
  }
  const std::string r = control::init(ms, p);
  std::printf("%s\n", r == "OK" ? p.encode().c_str() : r.c_str());
  return r == "OK" ? 0 : 1;
}
