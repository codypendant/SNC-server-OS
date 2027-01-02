// SNC server: the engine with the socket front end (docs/ROUTING.md). Shard i
// listens on port + i. Runs until SIGINT or SIGTERM, then prints per-shard
// request and forwarding counts.
//
// Usage: snc_server [--shards N] [--cpus 0,1,...] [--host H] [--port P]
//                   [--objects N] [--data-dir DIR] [--group-commit-us N]
//                   [--no-mint-local] [--spin] [--pages 4k|thp|hugetlb]
//                   [--replica-of HOST:PORT [--async-replica] [--replica-timeout-ms N]]
//                   [--accept-acked-write-loss] (--replica-of without --witness, unless sync with timeout 0)
//                   [--standby PORT [--standby-host H] [--space-uuid HEX]
//                    [--seed-from HOST:PORT]] [--seed-port P] [--report-ms N]
//                   [--checkpoint-s N] [--session-ttl-s N] [--replica-retain-mib N] [--catchup-mib-s N]
//                   [--admin-port P [--debug-admin] [--no-keep]] [--witness HOST:PORT] [--admin-endpoint HOST:PORT]
//                   [--standby-reads LEASE_MS]
//                   [--adopt-role primary|standby]
//                   [--io-fence-adopt] [--sb-placement unchecked]
//                   [--move-units on|off] [--move-unit-us N] [--move-unit-bytes N]
//                   [--move-window-bytes N]
//                   [--admission s1|legacy] [--waiter-budget-bytes N]
//                   [--wal-buffer-budget-bytes N] [--pending-budget N]
//                   [--ckpt-pacing on|off] [--ckpt-target-ms N] [--ckpt-max-age-ms N]
//                   [--ckpt-walk-batch N] [--ckpt-walk-min-us N] [--ckpt-walk-max-us N]
//                   [--ckpt-walk-ceiling-us N] [--ckpt-walk-step-us N]
//                   [--ckpt-io legacy|dsync] [--ckpt-window N] [--ckpt-sync-tokens K]
//                   [--rejoin STANDBY_PORT,[NAME@]PEER_HOST:ADMIN,[NAME@]PEER_HOST:SEED]
//                   [--cluster GROUP,GROUP,... --group G [--member M]]
//                   [--control HOST:PORT,... --node-id N] [--leases HOST:PORT,...] [--lease-authority ID]
//                   [--rebind-authority OLD:NEW@F]
//                   [--tls-dir DIR --cluster-name NAME] [--versions]
//
// --move-units (docs/MIGRATION_STAGING.md 18): a stage request for a slot
// moving here runs as a chain of shard tasks of about --move-unit-us
// (default 1000) or --move-unit-bytes (default 1 MiB) each, waiting while
// more than --move-window-bytes (default 8 MiB) it wrote is not yet
// durable; off runs each request as one task (the rollback).
//
// --control (docs/CLUSTER.md, "Starting from the control plane"): instead
// of --cluster/--group/--member, fetch the placement map from the control
// members (the witnesses; written once by snc_ctl init), find this node's
// group by --node-id, and keep the map in --data-dir; if no control member
// answers within 10 s, start from the stored map (provisional; a primary
// still needs a mint lease block from them, so only a standby gets this far).
//
// Replication (docs/REPLICATION.md): a primary started with --replica-of
// ships shard i's WAL to HOST:PORT+i. A standby started with --standby PORT
// listens on PORT+i, keeps a copy and serves no ops. A new standby is
// created with its primary's space UUID (printed at start). Promote a
// standby with SIGUSR1 (in place; it then ships to --replica-of if given,
// and --standby takes the port to listen on), or by stopping it and starting
// it without --standby on the same --data-dir. Either way the start barrier
// runs first (docs/MIGRATION_FAIL_CLOSED.md 5a, 8): the placement read
// linearizably and adopted, a slot this group is moving away re-sealed,
// and only then role "primary" in DIR/role; a directory last a standby
// does not start while the control plane cannot be read (ROLE m on the
// admin port while an in-place promotion runs it). Promotion starts a new term:
// standbys refuse a primary of an older term, so an old primary that comes
// back with --replica-timeout-ms 0 can acknowledge no durable write.
// A primary started with --seed-port serves its latest checkpoint; a
// standby started with --seed-from on an empty --data-dir fetches it first,
// then catches up from the primary's WAL. --report-ms prints a line of
// replication state every N ms (lag = durable records not yet acked).
// --adopt-role (docs/LEGACY_ROLE.md): a data directory written by a binary
// from before role files (no DIR/role, no role tracking in its superblock)
// may be a standby's, so it does not start as a primary: start it once
// with --standby, or with --adopt-role primary if it is its group's
// primary's own disk. That is refused if the control plane did not answer
// or any other member of the group is silent, serving or promoting, or at
// a newer term; then the start barrier runs, and only its end records the
// directory as a primary's. --adopt-role standby (with --standby) is the
// same as --standby. On a directory with a role on record the flag must
// match it (then it does nothing).
// Slot moves (docs/MIGRATION.md): with --control, --admin-port also answers
// the MOVE requests of snc_ctl move (tools/migrate.h). --admin-port also
// answers AUDIT [NAME] (the accounts served here; docs/REAL_MACHINES.md):
// with NAME, also their balances, written to NAME inside --audit-dir only.
// Listeners (docs/LISTENER_EXPOSURE.md): every one this process opens (client
// data ports, admin, seed, node links, and the standby's replication ports
// unless --standby-host says otherwise) binds --host, 127.0.0.1 by default.
// A cluster member whose map address is not loopback must be given --host.
// Port authentication (docs/PORT_AUTHENTICATION_DESIGN.md): without
// --tls-dir every bind and dial is loopback only. With --tls-dir (ca.pem,
// cert.pem, key.pem of a member) and --cluster-name, every port and dial is
// mutual TLS 1.3; the client ports, opened only by --port or the map, take
// client and operator certificates.
// Each dialed peer is NAME@HOST:PORT (--replica-of, --seed-from, --witness,
// --leases, --control, --rejoin), a map node node-<NodeID>.
// Automatic failover (snc_witness): --admin-port answers HEALTH, STATUS and
// PROMOTE lines (role p primary with a replication sender, n primary
// without one, s standby, f fenced: a newer primary exists, and this node
// has left the data plane). HEALTH (docs/HEALTH_DECOUPLING.md) answers at
// once from published state, with shard and main-loop progress as
// diagnostics; it is the witness's liveness signal and proves nothing
// about replication or promotion eligibility. STATUS asks every shard for
// its replication state and may be slow. --debug-admin also accepts DEBUG
// STALL <shard> <ms>, DEBUG REPL-PAUSE 1|0, DEBUG CATCHUP-STALL 1|0, DEBUG PROMOTE-HOLD 1|0, DEBUG DROP-ANSWERS 1|0, DEBUG CKPT-HOLD commit|sync 1|0
// and DEBUG MOVE-STOP <phase> <unit>
// The admin port keeps a connection that asks with "KEEP 1" (K0,
// docs/CONTROL_CONNECTIONS_DESIGN.md 4.1, 4.3; only the test probe asks
// today); --no-keep refuses that, as a server from before K0 does.
// hold:MS|crash, and --debug-barrier hold:MS|crash
// (the end of the start barrier, docs/MIGRATION_FAIL_CLOSED.md; tests only).
// With --witness (which needs --replica-of, on a standby too: its peer once
// promoted) a write is answered OK only once both nodes hold it: past
// --replica-timeout-ms without its standby a primary has the witness record
// NOT READY and serves reads while writes wait, and tells the witness when
// its standby is back in sync. --witness takes a comma-separated
// list of replicated witnesses; each request goes to the first that
// answers; mint leases then come in blocks from them, or from the snc_witness
// processes --leases names (without --control, every node needs one of the
// two, a single node too: one snc_witness beside it;
// docs/AFR_LEASE_BLOCKS_FIRST_START.md LB-3). --lease-authority (hex, from
// `snc_ctl --control ... lease-authority`, read once when the node is
// founded) names the one lease authority, required on every node; blocks
// from any other are refused (docs/AFR_LEASE_REUSE.md 7.7, 7.8). --rebind-authority
// OLD:NEW@F (with --lease-authority NEW), once after a refound of a restored
// authority (docs/AFR_AUTHORITY_REFOUND.md 4.2): this directory's records
// naming OLD become NEW if it used no lease at or above F; a no-op once they
// name NEW. --standby-reads lets
// a standby serve reads under leases from its sync primary (E_STALE without one).
// --rejoin: a node started as primary first asks the other node of its pair;
// if that one is now the primary of this directory's space, the node moves
// its data directory aside (DIR.stale-TIME) and starts as that primary's
// standby, listening on STANDBY_PORT and seeded from PEER_HOST:SEED. So a
// supervisor can restart a failed primary with its usual command line. On an
// empty directory it needs --space-uuid and starts only as that standby
// (with --control the space is the map's). Under witnesses their record
// decides instead (rule RJ): no majority, exit 5; it names the other node,
// which is not primary, exit 6; it names this node at a term this directory
// never reached, exit 7 (start --standby, then PROMOTE FORCE).
// Under witnesses PROMOTE is PROMOTE <term> <uuid> (from a witness, only on a
// standby proven in this process) or PROMOTE FORCE <term> (an operator); the
// promotion runs only if the witnesses name this node, by --admin-endpoint
// (default: --host and --admin-port, as the witnesses dial it), at that term.
// --space-uuid names the space a standby or a --rejoin joins: a new
// primary's space UUID is generated, or the --control map's (N1,
// docs/AFR_SPACE_LINEAGE.md); start the primary first, then its standby with
// the UUID it prints.
// Cluster (docs/CLUSTER.md): --cluster lists every replication group, the
// same list on each node; a GROUP is its members separated by '|', each
// HOST:LINK_PORT:SHARDS[:CLIENT_PORT]. --group and --member say which this
// node is (member defaults to 0). The group owns a fixed share of the
// slots, refuses ops on the others' objects (E_MOVED), and sends
// follow-ups for them over node links (shard i of its primary listens on
// LINK_PORT + i). Members of a group replicate as any primary and standby
// (--replica-of, --standby, --witness ...); a promoted standby opens the
// group's links, and the other groups find it there. A CLUSTER request
// returns the map with each member's CLIENT_PORT, so that
// net::ClusterClient sends each request to its owner's primary.
#include <fcntl.h>
#include <limits.h>
#include <netdb.h>
#include <sched.h>
#include <signal.h>
#include <sys/random.h>
#include <sys/stat.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <mutex>
#include <memory>
#include <optional>
#include <condition_variable>
#include <filesystem>
#include <cctype>
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include "admin_loop.h"
#include "control.h"
#include "ha.h"
#include "migrate.h"
#include "restart_classify.h"
#include "snc/net.h"
#include "snc/snc.h"
#include "snc/trace.h"
#include "snc/types/account.h"

using namespace snc;

namespace {

// GAUGES [SHARD] (S0, include/snc/gauges.h): the node's checkpoint, then
// every published gauge of every shard (or one), as "s<i>.<name>=<value>".
// Times named *_ns are steady-clock instants; *_age_ms are computed here.
std::string gauges_line(const Engine& eng, const std::string& arg) {
  const u16 n = eng.shard_count();
  u16 lo = 0, hi = n;
  // About 2.5 KB per shard (S4). The admin loop delivers an inline reply
  // whole or closes it without its newline (S4.1, tools/admin_loop.h);
  // beyond 8 shards ask for one at a time to keep each reply small.
  if (arg.empty() && n > 8) return "NO GAUGES <shard> needed above 8 shards, shard < " + std::to_string(n);
  if (!arg.empty()) {
    char* end = nullptr;
    const unsigned long v = std::strtoul(arg.c_str(), &end, 10);
    if (end == arg.c_str() || *end != '\0' || v >= n) return "NO GAUGES [shard], shard < " + std::to_string(n);
    lo = static_cast<u16>(v);
    hi = static_cast<u16>(v + 1);
  }
  const u64 now = sri_now_ns();
  auto age_ms = [now](u64 t) -> unsigned long long { return t != 0 && now > t ? (now - t) / 1000000 : 0; };
  const NodeCkptGauges& ng = eng.checkpoint_gauges();
  std::string out;
  char b[512];
  std::snprintf(b, sizeof(b),
                "shards=%u ckpt=%s ckpt_seq=%llu ckpt_age_ms=%llu ckpt_last_ms=%llu ckpt_last_shards_ms=%llu "
                "ckpt_last_commit_ms=%llu ckpt_last_reclaim_ms=%llu ckpt_done=%llu",
                n, node_ckpt_phase_name(ng.phase.load()), (unsigned long long)ng.seq.load(),
                age_ms(ng.started_ns.load()), (unsigned long long)ng.last_total_us.load() / 1000,
                (unsigned long long)ng.last_shards_us.load() / 1000, (unsigned long long)ng.last_commit_us.load() / 1000,
                (unsigned long long)ng.last_reclaim_us.load() / 1000, (unsigned long long)ng.completed.load());
  out += b;
  {
    // S4 (docs/S4_SYNC_TOKENS.md): the node's final-sync tokens.
    const Engine::SyncTokenStats t = eng.sync_tokens();
    std::snprintf(b, sizeof(b),
                  " sync_tokens_k=%u sync_tokens_requests=%llu sync_tokens_grants=%llu sync_tokens_releases=%llu "
                  "sync_tokens_active=%llu sync_tokens_waiting=%llu sync_tokens_active_peak=%llu "
                  "sync_tokens_waiting_peak=%llu sync_tokens_wait_max_us=%llu syncs_inflight=%llu "
                  "syncs_inflight_peak=%llu",
                  t.limit, (unsigned long long)t.requests, (unsigned long long)t.grants,
                  (unsigned long long)t.releases, (unsigned long long)t.active, (unsigned long long)t.waiting,
                  (unsigned long long)t.active_peak, (unsigned long long)t.waiting_peak,
                  (unsigned long long)t.wait_max_us, (unsigned long long)t.syncs_inflight,
                  (unsigned long long)t.syncs_inflight_peak);
    out += b;
  }
  for (u16 s = lo; s < hi; ++s) {
    const GaugeSnapshot g = eng.gauges(s);
    for (u32 i = 0; i < kGaugeCount; ++i) {
      std::snprintf(b, sizeof(b), " s%u.%s=%llu", s, kGaugeNames[i], (unsigned long long)g.v[i]);
      out += b;
    }
    std::snprintf(b, sizeof(b),
                  " s%u.ckpt_phase_name=%s s%u.ckpt_age_ms=%llu s%u.ckpt_phase_age_ms=%llu s%u.wal_flush_age_ms=%llu "
                  "s%u.committed_start_lsn=%llu s%u.wal_replay_records=%llu s%u.consistent=%d",
                  s, ckpt_phase_name(g[G_CKPT_PHASE]), s, age_ms(g[G_CKPT_STARTED_NS]), s,
                  age_ms(g[G_CKPT_PHASE_SINCE_NS]), s, age_ms(g[G_WAL_FLUSH_SINCE_NS]), s,
                  (unsigned long long)g.committed_start_lsn, s, (unsigned long long)g.replay_records(), s,
                  g.consistent ? 1 : 0);
    out += b;
  }
  return out;
}

// Whether the directory open as dirfd is `target` (st_dev/st_ino) or lies
// below it: walks ".." up to the root.
bool dir_within(int dirfd, const struct stat& target) {
  int cur = ::dup(dirfd);
  bool found = false;
  for (int depth = 0; cur >= 0 && depth < 4096; ++depth) {
    struct stat st{};
    if (::fstat(cur, &st) != 0) break;
    if (st.st_dev == target.st_dev && st.st_ino == target.st_ino) {
      found = true;
      break;
    }
    const int up = ::openat(cur, "..", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    struct stat ust{};
    const bool root = up < 0 || (::fstat(up, &ust) == 0 && ust.st_dev == st.st_dev && ust.st_ino == st.st_ino);
    ::close(cur);
    cur = up;
    if (root) break;
  }
  if (cur >= 0) ::close(cur);
  return found;
}

// Whether NAME may name a file in --audit-dir: 1 to 128 of [A-Za-z0-9._-],
// not starting with '.' (so never ".", ".." or a path).
bool audit_name_ok(const std::string& name) {
  if (name.empty() || name.size() > 128 || name[0] == '.') return false;
  for (char c : name) {
    const bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' ||
                    c == '_' || c == '-';
    if (!ok) return false;
  }
  return true;
}

// AUDIT [NAME] (docs/REAL_MACHINES.md): the accounts this node serves now.
// "AUDIT accounts total pending epoch held misrouted", pending being
// unsettled transfer entries (outbox plus inbox). With NAME, also writes
// "ID BALANCE" for each of those accounts to the file NAME in the directory
// --audit-dir named at start (audit_dir, an open descriptor; -1: none, and
// NAME is refused). Before AFR-S-2 the argument was any path, opened with
// "w": any peer of the admin port could create or truncate any file this
// user may write (docs/LISTENER_EXPOSURE.md). Now it is a plain name, never
// followed through a symbolic link, and only a regular file is written.
std::string audit(Engine& eng, const std::string& name, int audit_dir) {
  const bool to_file = !name.empty();
  if (to_file && audit_dir < 0) return "NO AUDIT NAME needs --audit-dir on this node";
  if (to_file && !audit_name_ok(name)) {
    return "NO AUDIT NAME is a file name in --audit-dir: 1-128 of A-Z a-z 0-9 . _ - and no leading '.'";
  }
  u64 accounts = 0, pending = 0, held = 0, misrouted = 0;
  i64 total = 0;
  std::string bal;
  for (u16 sh = 0; sh < eng.shard_count(); ++sh) {
    eng.for_each_served_object(sh, [&](const ObjectHeader& h) {
      if (h.type_id != account::kTypeId) return;
      const auto* a = reinterpret_cast<const account::AccountV1*>(h.payload());
      ++accounts;
      total += a->balance_cents;
      pending += a->n_out + a->n_in;
      if (to_file) bal += h.id.to_string() + " " + std::to_string(a->balance_cents) + "\n";
    });
    const ShardStats st = eng.stats(sh);
    held += st.emits_held;
    misrouted += st.node_emits_misrouted;
  }
  if (to_file) {
    // Never opened in place: an existing NAME could be a symbolic or hard
    // link to a file outside the directory (QA 1), and O_TRUNC would act on
    // the target before any check. The balances go to a new file, created
    // with O_EXCL under a name AUDIT cannot be given (leading '.'), then
    // renamed over NAME: rename replaces the directory entry, never what a
    // link points at. An existing NAME that is not a regular file (a
    // symbolic link, a directory, a FIFO) is refused and left alone.
    struct stat st{};
    if (::fstatat(audit_dir, name.c_str(), &st, AT_SYMLINK_NOFOLLOW) == 0 && !S_ISREG(st.st_mode)) {
      return "NO cannot write " + name + ": not a regular file";
    }
    // A random suffix, retried on a clash: a predictable name could be
    // pre-created to make AUDIT fail (QA 1).
    std::string tmp;
    int fd = -1;
    for (int attempt = 0; attempt < 16 && fd < 0; ++attempt) {
      u64 r = 0;
      if (::getrandom(&r, sizeof(r), 0) != static_cast<ssize_t>(sizeof(r))) r ^= sri_now_ns();
      char hex[17];
      std::snprintf(hex, sizeof(hex), "%016llx", (unsigned long long)r);
      tmp = std::string(".audit-") + hex;
      fd = ::openat(audit_dir, tmp.c_str(), O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
      if (fd < 0 && errno != EEXIST) break;
    }
    if (fd < 0) return "NO cannot write " + name + ": " + std::strerror(errno);
    bool ok = true;
    for (std::size_t off = 0; ok && off < bal.size();) {
      const ssize_t w = ::write(fd, bal.data() + off, bal.size() - off);
      if (w < 0 && errno == EINTR) continue;
      ok = w > 0;
      if (ok) off += static_cast<std::size_t>(w);
    }
    if (::close(fd) != 0) ok = false;
    if (ok && ::renameat(audit_dir, tmp.c_str(), audit_dir, name.c_str()) != 0) ok = false;
    if (!ok) {
      const int e = errno;
      ::unlinkat(audit_dir, tmp.c_str(), 0);
      return "NO cannot write " + name + ": " + std::strerror(e);
    }
  }
  return "AUDIT " + std::to_string(accounts) + " " + std::to_string(total) + " " + std::to_string(pending) + " " +
         std::to_string(eng.cluster().epoch) + " " + std::to_string(held) + " " + std::to_string(misrouted);
}

}  // namespace

namespace {

std::vector<int> parse_cpus(const char* s) {
  std::vector<int> v;
  for (const char* p = s; *p;) {
    v.push_back(std::atoi(p));
    while (*p && *p != ',') ++p;
    if (*p == ',') ++p;
  }
  return v;
}

bool parse_uuid(const char* s, Uuid& u) {
  std::string h;
  for (const char* p = s; *p; ++p)
    if (*p != '-') h += *p;
  if (h.size() != 32) return false;
  // Every character a hex digit: std::stoul alone throws on "zz" (an abort,
  // D4) and accepts "0x", " 1" or "+1" as a byte.
  for (char c : h)
    if (!std::isxdigit(static_cast<unsigned char>(c))) return false;
  for (int i = 0; i < 16; ++i) u[i] = static_cast<u8>(std::stoul(h.substr(2 * i, 2), nullptr, 16));
  return true;
}

std::string hex_of(const Uuid& u) {
  std::string h;
  for (u8 b : u) {
    char x[3];
    std::snprintf(x, sizeof(x), "%02x", b);
    h += x;
  }
  return h;
}

// The witnesses' ha/<group> record, read linearizably, with this node's slot
// by the admin endpoint they dial it at (SLOT, docs/AFR_RESTART_YIELD_BUILD_PLAN.md
// 4.1). A majority must answer and agree on the slot and both endpoints.
struct HaRecord {
  u64 version = 0, term = 0;
  std::string uuid;  // "-": not learned yet
  unsigned primary = 0, slot = 0;
  bool degraded = false;
  std::string endpoints[2];
};
std::optional<HaRecord> read_record(const std::vector<std::pair<std::string, unsigned>>& ws, const std::string& req,
                                    std::string& why, int timeout_ms = 4000) {
  std::optional<HaRecord> best;
  std::size_t n = 0;
  for (const auto& [h, p] : ws) {
    std::string r;
    if (!ha::ask(h, p, req, r, timeout_ms)) continue;
    if (r == "NO ambiguous identity") {
      why = "ambiguous identity: witness " + h + ":" + std::to_string(p) +
            " dials neither or both of its nodes at this node's admin endpoint (--admin-endpoint)";
      return std::nullopt;
    }
    HaRecord x;
    std::string tag;
    int d = 0;
    std::istringstream in(r);
    if (!(in >> tag >> x.version >> x.uuid >> x.term >> x.primary >> d >> x.slot >> x.endpoints[0] >>
          x.endpoints[1]) ||
        tag != "SLOT") {
      continue;
    }
    x.degraded = d != 0;
    if (best && (best->slot != x.slot || best->endpoints[0] != x.endpoints[0] ||
                 best->endpoints[1] != x.endpoints[1])) {
      why = "the witnesses disagree on this group's node endpoints";
      return std::nullopt;
    }
    ++n;
    if (!best || x.version > best->version) best = x;
  }
  if (n < ws.size() / 2 + 1) {
    why = "no witness majority answered";
    return std::nullopt;
  }
  return best;
}

// A start refused with this exit status (Y1, thrown from Engine::Config::restart_check).
struct StartExit {
  int status;
};

// Every directory a --rejoin moved out of this one's place.
std::vector<std::string> moved_aside(const std::string& dir) {
  namespace fs = std::filesystem;
  const fs::path at(dir);
  std::vector<std::string> all;
  std::error_code e;
  for (const fs::directory_entry& d : fs::directory_iterator(at.has_parent_path() ? at.parent_path() : ".", e)) {
    if (d.path().filename().string().rfind(at.filename().string() + ".stale-", 0) == 0) all.push_back(d.path());
  }
  return all;
}

// Writes path durably: the file, then its directory.
bool write_durable(const std::string& dir, const std::string& path, const std::string& text) {
  const int fd = ::open(path.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  bool ok = fd >= 0 && ::write(fd, text.data(), text.size()) == static_cast<ssize_t>(text.size()) && ::fsync(fd) == 0;
  if (fd >= 0) ok = ::close(fd) == 0 && ok;
  const int d = ok ? ::open(dir.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC) : -1;
  ok = ok && d >= 0 && ::fsync(d) == 0;
  if (d >= 0) ::close(d);
  return ok;
}

}  // namespace

int main(int argc, char** argv) {
  // Trace label for the control requests this thread makes while starting
  // ("ha_ask", tools/ha.h): start, rejoin and the start barrier. Ended before
  // the signal-wait loop, whose requests (readiness, promotion) carry their
  // own labels.
  std::optional<ha::Caller> start_tag;
  start_tag.emplace("start");
  Engine::Config cfg;
  cfg.runtime.n_shards = 0;
  cfg.runtime.ring_slots = 1024;
  cfg.runtime.overflow_limit = 1024;
  cfg.expected_objects = 1000000;
  cfg.mint_local = true;
  cfg.init = true;
  net::NetServer::Config ncfg;
  int report_ms = 0;
  unsigned admin_port = 0;
  bool standby_host_given = false;
  bool accept_loss = false;
  std::string audit_dir_path;  // --audit-dir: where AUDIT NAME writes
  std::vector<std::pair<std::string, unsigned>> witnesses;
  std::string admin_endpoint;  // how the witnesses dial this node's admin port (SLOT)
  u64 resume_term = ~0ull;     // --resume-single-copy (Y1, S3)
  control::Members lease_members;  // --leases, else the witnesses
  double checkpoint_s = 0;  // checkpoint every this many seconds (0 = never)
  // Rejoin (see the header): the other node's admin and seed ports, and the
  // port to listen on as its standby.
  std::string peer_admin_host, peer_seed, peer_admin_name, peer_seed_name;
  unsigned peer_admin_port = 0;
  u16 rejoin_port = 0;
  control::Members control_members;
  long long node_id = -1;
  bool debug_admin = false;  // DEBUG STALL on the admin port (tests only)
  bool admin_keep = true;    // --no-keep: no kept admin connections
  std::string tls_dir, cluster_name;
  bool client_port = false;  // --port, or the map names one
  std::vector<std::string> witness_names, lease_names, control_names;
  for (int i = 1; i < argc; ++i) {
    std::string k = argv[i];
    auto val = [&] {
      if (i + 1 >= argc) {
        std::fprintf(stderr, "missing value for %s\n", k.c_str());
        std::exit(2);
      }
      return argv[++i];
    };
    if (k == "--shards") {
      // Above kMaxShards NativeRuntime aborts, and a value past 65535 wrapped
      // through u16 (65536 read as 0, "not given"): refuse both (D4). A
      // non-number still reads as 0, as before.
      const unsigned long long n = std::strtoull(val(), nullptr, 10);
      if (n > kMaxShards) {
        std::fprintf(stderr, "--shards takes 1 to %u\n", kMaxShards);
        return 2;
      }
      cfg.runtime.n_shards = static_cast<u16>(n);
    }
    else if (k == "--cpus") cfg.runtime.cpus = parse_cpus(val());
    else if (k == "--host") ncfg.host = val();
    else if (k == "--port") {
      ncfg.base_port = static_cast<u16>(std::atoi(val()));
      client_port = true;
    }
    else if (k == "--tls-dir") tls_dir = val();
    else if (k == "--cluster-name") cluster_name = val();
    else if (k == "--versions") {
      std::printf("%s\n", tls::library().c_str());
      return 0;
    }
    else if (k == "--objects") cfg.expected_objects = std::strtoull(val(), nullptr, 10);
    else if (k == "--data-dir") cfg.data_dir = val();
    else if (k == "--group-commit-us") cfg.group_commit_us = static_cast<u32>(std::atoi(val()));
    else if (k == "--no-mint-local") cfg.mint_local = false;
    else if (k == "--spin") cfg.runtime.spin_forever = true;
    else if (k == "--replica-of") {
      std::string v = val();
      cfg.replica_name = tls::split_name(v);
      auto colon = v.rfind(':');
      if (colon == std::string::npos || colon == 0) {
        std::fprintf(stderr, "--replica-of takes [NAME@]HOST:PORT\n");
        return 2;
      }
      cfg.replica_host = v.substr(0, colon);
      cfg.replica_port = static_cast<u16>(std::atoi(v.c_str() + colon + 1));
    }
    else if (k == "--async-replica") cfg.replica_sync = false;
    else if (k == "--accept-acked-write-loss") accept_loss = true;
    else if (k == "--replica-timeout-ms") cfg.replica_timeout_ms = static_cast<u32>(std::atoi(val()));
    else if (k == "--standby") {
      cfg.standby = true;
      cfg.standby_port = static_cast<u16>(std::atoi(val()));
    }
    else if (k == "--standby-host") {
      cfg.standby_host = val();
      standby_host_given = true;
    }
    else if (k == "--audit-dir") audit_dir_path = val();
    else if (k == "--seed-port") cfg.seed_port = static_cast<u16>(std::atoi(val()));
    else if (k == "--seed-from") {
      cfg.seed_from = val();
      cfg.seed_from_name = tls::split_name(cfg.seed_from);
    }
    else if (k == "--cluster") {
      // A malformed list is a configuration error: exit 2 with the reason,
      // not an uncaught exception (D4, docs/STARTUP_ERRORS_D4.md).
      const char* v = val();
      try {
        cfg.cluster = parse_cluster(v);
      } catch (const std::invalid_argument& e) {
        std::fprintf(stderr, "snc_server: --cluster refused: %s\n", e.what());
        return 2;
      }
    }
    else if (k == "--group") cfg.group_id = static_cast<u16>(std::atoi(val()));
    else if (k == "--member") cfg.member = static_cast<u16>(std::atoi(val()));
    else if (k == "--links-generation-file") cfg.links_generation_file = val();
    else if (k == "--xnode-hb-ms") cfg.xnode_hb_ms = static_cast<u32>(std::atoi(val()));
    else if (k == "--xnode-dead-ms") cfg.xnode_dead_ms = static_cast<u32>(std::atoi(val()));
    else if (k == "--xnode-release-ms") cfg.xnode_release_ms = static_cast<u32>(std::atoi(val()));
    else if (k == "--xnode-block-ms") cfg.xnode_block_ms = static_cast<u32>(std::atoi(val()));
    else if (k == "--links-generation-min") {
      // D.2 (docs/CROSS_NODE_EXCHANGE_DESIGN.md 2.1): the operator's floor for
      // a restored or pre-D.2 data directory. Never lowers the stored value.
      const char* v = val();
      char* end = nullptr;
      const unsigned long long n = std::strtoull(v, &end, 10);
      if (end == v || *end != '\0' || n == 0) {
        std::fprintf(stderr, "--links-generation-min takes a number above 0\n");
        return 2;
      }
      cfg.links_generation_min = n;
      std::fprintf(stderr, "snc: --links-generation-min %llu: the links generation is raised to at least this\n", n);
    }
    else if (k == "--control") {
      if (!control::parse_members(val(), control_members, &control_names)) {
        std::fprintf(stderr, "--control takes [NAME@]HOST:PORT[,...]\n");
        return 2;
      }
    }
    else if (k == "--node-id") node_id = std::atoll(val());
    else if (k == "--report-ms") report_ms = std::atoi(val());
    else if (k == "--standby-reads") cfg.standby_read_lease_ms = static_cast<u32>(std::atoi(val()));
    else if (k == "--admin-port") admin_port = static_cast<unsigned>(std::atoi(val()));
    else if (k == "--admin-endpoint") admin_endpoint = val();
    else if (k == "--resume-single-copy") {
      const std::string v = val();
      char* end = nullptr;
      errno = 0;
      const unsigned long long t = v.empty() || !std::isdigit(static_cast<unsigned char>(v[0]))
                                       ? ~0ull
                                       : std::strtoull(v.c_str(), &end, 10);
      if (t == ~0ull || errno != 0 || end == nullptr || *end != '\0') {
        std::fprintf(stderr, "--resume-single-copy takes a term (a whole unsigned number), not '%s'\n", v.c_str());
        return 2;
      }
      resume_term = t;
    }
    else if (k == "--debug-admin") debug_admin = true;
    else if (k == "--no-keep") admin_keep = false;
    else if (k == "--move-units") {
      const std::string v = val();
      if (v != "on" && v != "off") {
        std::fprintf(stderr, "--move-units takes on or off\n");
        return 2;
      }
      cfg.move_units = v == "on";
    }
    else if (k == "--move-unit-us" || k == "--move-unit-bytes" || k == "--move-window-bytes") {
      const char* v = val();
      char* end = nullptr;
      const unsigned long long n = std::strtoull(v, &end, 10);
      if (end == v || *end != '\0' || n == 0 || (k == "--move-unit-us" && n > 10000000)) {
        std::fprintf(stderr, "%s takes a positive number\n", k.c_str());
        return 2;
      }
      if (k == "--move-unit-us") cfg.move_unit_us = static_cast<u32>(n);
      else if (k == "--move-unit-bytes") cfg.move_unit_bytes = n;
      else cfg.move_window_bytes = n;
    }
    else if (k == "--admission") {
      // docs/S1_ADMISSION.md: s1 (default) or legacy, the gate before S1.
      const std::string v = val();
      if (v != "s1" && v != "legacy") {
        std::fprintf(stderr, "--admission takes s1 or legacy\n");
        return 2;
      }
      cfg.admission_legacy = v == "legacy";
    }
    else if (k == "--waiter-budget-bytes" || k == "--wal-buffer-budget-bytes" || k == "--pending-budget") {
      const char* v = val();
      char* end = nullptr;
      errno = 0;
      const unsigned long long n = std::strtoull(v, &end, 10);
      // strtoull accepts "-5" (as a huge number) and saturates on overflow.
      if (v[0] < '0' || v[0] > '9' || end == v || *end != '\0' || errno == ERANGE || n == 0) {
        std::fprintf(stderr, "%s takes a positive number\n", k.c_str());
        return 2;
      }
      if (k == "--pending-budget") cfg.pending_budget = n;
      else if (k == "--waiter-budget-bytes") cfg.waiter_budget_bytes = n;
      else cfg.wal_buffer_budget_bytes = n;
    }
    else if (k == "--ckpt-pacing") {
      // docs/S2_PACING.md: on (default) or off, the walk before S2.
      const std::string v = val();
      if (v != "on" && v != "off") {
        std::fprintf(stderr, "--ckpt-pacing takes on or off\n");
        return 2;
      }
      cfg.ckpt_pacing = v == "on";
    }
    else if (k == "--ckpt-target-ms" || k == "--ckpt-max-age-ms") {
      // 0 = none. Engine refuses a target above the maximum age.
      const char* v = val();
      char* end = nullptr;
      errno = 0;
      const unsigned long long n = std::strtoull(v, &end, 10);
      if (v[0] < '0' || v[0] > '9' || end == v || *end != '\0' || errno == ERANGE || n > (1ull << 40)) {
        std::fprintf(stderr, "%s takes a number of milliseconds\n", k.c_str());
        return 2;
      }
      if (k == "--ckpt-target-ms") cfg.ckpt_target_ms = n;
      else cfg.ckpt_max_age_ms = n;
    }
    else if (k == "--ckpt-walk-batch" || k == "--ckpt-walk-min-us" || k == "--ckpt-walk-max-us" ||
             k == "--ckpt-walk-ceiling-us" || k == "--ckpt-walk-step-us") {
      // docs/S2_PACING.md section 5: the walk values, per machine (the R640's
      // are derived in bench/results/r640-s2-pacing-20261111). Defaults are
      // Engine::Config's. Digits only: strtoull would take "-5" and " 5".
      // Times are 1 us to 60 s, the Engine's bound (ckpt::kMaxIntervalNs).
      const char* v = val();
      char* end = nullptr;
      errno = 0;
      const unsigned long long n = std::strtoull(v, &end, 10);
      const bool batch = k == "--ckpt-walk-batch";
      const unsigned long long hi = batch ? 0xffffffffull : 60'000'000ull;
      if (v[0] < '0' || v[0] > '9' || end == v || *end != '\0' || errno == ERANGE || n == 0 || n > hi) {
        if (batch) std::fprintf(stderr, "--ckpt-walk-batch takes 1 to %llu\n", hi);
        else std::fprintf(stderr, "%s takes 1 to %llu microseconds\n", k.c_str(), hi);
        return 2;
      }
      if (batch) cfg.ckpt_walk_batch = static_cast<u32>(n);
      else if (k == "--ckpt-walk-min-us") cfg.ckpt_walk_min_ns = n * 1000;
      else if (k == "--ckpt-walk-max-us") cfg.ckpt_walk_max_ns = n * 1000;
      else if (k == "--ckpt-walk-ceiling-us") cfg.ckpt_walk_ceiling_ns = n * 1000;
      else cfg.ckpt_walk_step_ns = n * 1000;
    }
    else if (k == "--ckpt-io") {
      // docs/S3_WRITEBACK.md: dsync (default, windowed RWF_DSYNC chunks) or
      // legacy, the write path before S3.
      const std::string v = val();
      if (v != "legacy" && v != "dsync") {
        std::fprintf(stderr, "--ckpt-io takes legacy or dsync\n");
        return 2;
      }
      cfg.ckpt_io_dsync = v == "dsync";
    }
    else if (k == "--ckpt-window") {
      const char* v = val();
      char* end = nullptr;
      errno = 0;
      const unsigned long long n = std::strtoull(v, &end, 10);
      if (v[0] < '0' || v[0] > '9' || end == v || *end != '\0' || errno == ERANGE || n < 1 || n > 64) {
        std::fprintf(stderr, "--ckpt-window takes 1 to 64\n");
        return 2;
      }
      cfg.ckpt_write_window = static_cast<u32>(n);
    }
    else if (k == "--ckpt-sync-tokens") {
      // docs/S4_SYNC_TOKENS.md: final syncs at once on the node; 0 = unlimited.
      const char* v = val();
      char* end = nullptr;
      errno = 0;
      const unsigned long long n = std::strtoull(v, &end, 10);
      if (v[0] < '0' || v[0] > '9' || end == v || *end != '\0' || errno == ERANGE || n > 256) {
        std::fprintf(stderr, "--ckpt-sync-tokens takes 0 (unlimited) to 256\n");
        return 2;
      }
      cfg.ckpt_sync_tokens = static_cast<u32>(n);
    }
    else if (k == "--adopt-role") {
      // docs/LEGACY_ROLE.md: once, for a data directory from before role files.
      const std::string v = val();
      if (v == "primary") cfg.adopt_role = Engine::Config::AdoptRole::PRIMARY;
      else if (v == "standby") cfg.adopt_role = Engine::Config::AdoptRole::STANDBY;
      else {
        std::fprintf(stderr, "--adopt-role takes primary or standby\n");
        return 2;
      }
    }
    else if (k == "--sb-placement") {
      if (std::string(val()) != "unchecked") {
        std::fprintf(stderr, "--sb-placement takes unchecked\n");
        return 2;
      }
      cfg.sb_placement_unchecked = true;
    }
    else if (k == "--io-fence-adopt") {
      cfg.io_fence_adopt = true;  // AFR-R-49 Rule Q: only after a kernel reboot since the last unfenced writer
    }
    else if (k == "--debug-barrier") {
      // Tests only (needs --debug-admin): hold:MS or crash, at the end of
      // the start barrier before role "primary" (Engine::Config).
      const std::string v = val();
      if (v == "crash") cfg.debug_barrier_crash = true;
      else if (v.rfind("hold:", 0) == 0) cfg.debug_barrier_hold_ms = static_cast<u32>(std::atoi(v.c_str() + 5));
      else {
        std::fprintf(stderr, "--debug-barrier takes hold:MS or crash\n");
        return 2;
      }
    }
    else if (k == "--witness" || k == "--leases") {
      auto& to = k == "--witness" ? witnesses : lease_members;
      if (!control::parse_members(val(), to, k == "--witness" ? &witness_names : &lease_names)) {
        std::fprintf(stderr, "%s takes [NAME@]HOST:PORT[,...]\n", k.c_str());
        return 2;
      }
      if (k == "--witness") cfg.replica_degrade_gated = true;
    }
    else if (k == "--lease-authority") {
      const std::string v = val();
      if (v.empty() || v.size() > 16 || v.find_first_not_of("0123456789abcdefABCDEF") != std::string::npos ||
          (cfg.lease_authority = std::stoull(v, nullptr, 16)) == 0) {
        std::fprintf(stderr, "--lease-authority takes the authority's ID (hex)\n");
        return 2;
      }
    }
    else if (k == "--rebind-authority") {
      const std::string v = val();
      const auto colon = v.find(':'), at = v.find('@');
      const auto hex = [](const std::string& x) {
        return !x.empty() && x.size() <= 16 && x.find_first_not_of("0123456789abcdefABCDEF") == std::string::npos;
      };
      const std::string so = v.substr(0, colon), sn = v.substr(colon + 1, at - colon - 1), sf = v.substr(at + 1);
      const bool ok = colon != std::string::npos && at != std::string::npos && colon < at && hex(so) && hex(sn) &&
                      !sf.empty() && sf.size() <= 20 && sf.find_first_not_of("0123456789") == std::string::npos;
      u64 a = ok ? std::stoull(so, nullptr, 16) : 0, b = ok ? std::stoull(sn, nullptr, 16) : 0, f = 0;
      try {
        f = ok ? std::stoull(sf) : 0;
      } catch (const std::exception&) {
      }
      if (!ok || a == 0 || b == 0 || a == b || f < kFirstBlockLease) {
        std::fprintf(stderr, "--rebind-authority takes OLD:NEW@F (IDs in hex, F >= 2^32)\n");
        return 2;
      }
      cfg.rebind_old = a;
      cfg.rebind_new = b;
      cfg.rebind_floor = f;
    }
    else if (k == "--rejoin") {
      std::istringstream in(val());
      std::string port, admin;
      const bool split = std::getline(in, port, ',') && std::getline(in, admin, ',') && std::getline(in, peer_seed);
      peer_admin_name = tls::split_name(admin);
      peer_seed_name = tls::split_name(peer_seed);
      std::string seed_host, seed_ip;
      unsigned seed_port = 0, standby_port = 0;
      if (!split || !ha::parse_port(port, standby_port) || !ha::parse_hostport(admin, peer_admin_host, peer_admin_port) ||
          !ha::parse_hostport(peer_seed, seed_host, seed_port) ||
          !ha::resolve_ipv4_text(seed_host, seed_ip) ||
          (!peer_admin_name.empty() && !tls::valid_name(peer_admin_name)) ||
          (!peer_seed_name.empty() && !tls::valid_name(peer_seed_name))) {
        std::fprintf(stderr, "--rejoin takes STANDBY_PORT,[NAME@]PEER_HOST:ADMIN,[NAME@]PEER_HOST:SEED\n");
        return 2;
      }
      rejoin_port = static_cast<u16>(standby_port);
    }
    else if (k == "--checkpoint-s") checkpoint_s = std::atof(val());
    else if (k == "--session-ttl-s") cfg.session_ttl_s = static_cast<u32>(std::strtoul(val(), nullptr, 10));
    else if (k == "--catchup-mib-s") cfg.replica_catchup_bytes_per_s = static_cast<u64>(std::atof(val()) * (1 << 20));
    else if (k == "--replica-retain-mib") cfg.replica_retain_bytes = std::strtoull(val(), nullptr, 10) << 20;
    else if (k == "--space-uuid") {
      if (!parse_uuid(val(), cfg.init_uuid) || cfg.init_uuid == Uuid{}) {
        std::fprintf(stderr, "--space-uuid takes 32 hex digits, not all zero\n");
        return 2;
      }
    }
    else if (k == "--pages") {
      std::string v = val();
      if (v == "4k") cfg.runtime.pages = PageMode::SMALL;
      else if (v == "thp") cfg.runtime.pages = PageMode::THP;
      else if (v == "hugetlb") cfg.runtime.pages = PageMode::HUGETLB;
      else {
        std::fprintf(stderr, "--pages takes 4k, thp or hugetlb\n");
        return 2;
      }
    }
    else {
      std::fprintf(stderr, "unknown flag %s\n", k.c_str());
      return 2;
    }
  }
  if ((cfg.debug_barrier_crash || cfg.debug_barrier_hold_ms) && !debug_admin) {
    std::fprintf(stderr, "--debug-barrier is for tests: it needs --debug-admin\n");
    return 2;
  }
  if (tls_dir.empty() != cluster_name.empty()) {
    std::fprintf(stderr, "snc_server: --tls-dir and --cluster-name go together\n");
    return 2;
  }
  if (!tls_dir.empty()) {
    const std::string why = tls::init(tls_dir, cluster_name, tls::MEMBER);
    if (!why.empty()) {
      std::fprintf(stderr, "snc_server: --tls-dir %s: %s\n", tls_dir.c_str(), why.c_str());
      return 2;
    }
    const bool standby_source = cfg.standby && !cfg.seed_from.empty();
    if ((!cfg.replica_host.empty() && cfg.replica_name.empty()) || (standby_source && cfg.seed_from_name.empty()) ||
        (rejoin_port != 0 && (peer_admin_name.empty() || peer_seed_name.empty()))) {
      std::fprintf(stderr, "snc_server: in TLS mode --replica-of, --seed-from and both --rejoin peers are "
                           "NAME@HOST:PORT\n");
      return 2;
    }
    std::printf("tls: %s as %s, certificate valid %ld more days, %s\n", cluster_name.c_str(), tls::own_name().c_str(),
                tls::cert_days(), tls::library().c_str());
    std::fflush(stdout);
  }
  if (rejoin_port != 0 && tls::on()) {
    std::string seed_host;
    unsigned seed_port = 0;
    ha::parse_hostport(peer_seed, seed_host, seed_port);
    std::string why = ha::expect(peer_admin_host, peer_admin_port, tls::Chan::ADMIN, peer_admin_name);
    if (why.empty()) why = ha::expect(seed_host, seed_port, tls::Chan::SEED, peer_seed_name);
    if (!why.empty()) {
      std::fprintf(stderr, "snc_server: --rejoin: %s\n", why.c_str());
      return 2;
    }
  }
  for (const auto* m : {&witnesses, &lease_members, &control_members}) {
    const auto& names = m == &witnesses ? witness_names : m == &lease_members ? lease_names : control_names;
    const std::string why = control::bind_members(*m, names);
    if (!why.empty()) {
      std::fprintf(stderr, "snc_server: %s\n", why.c_str());
      return 2;
    }
  }
  if (cfg.rebind_old != 0 && (cfg.data_dir.empty() || cfg.lease_authority != cfg.rebind_new)) {
    std::fprintf(stderr, "--rebind-authority needs --data-dir and --lease-authority NEW\n");
    return 2;
  }
  // LB-2 (docs/AFR_LEASE_BLOCKS_FIRST_START.md): every node mints only from
  // blocks of the lease authority it names, in memory too.
  if ((lease_members.empty() && witnesses.empty() && control_members.empty()) || cfg.lease_authority == 0) {
    std::fprintf(stderr, "snc_server: needs a lease authority: --leases HOST:PORT (or --witness, or --control) and "
                         "--lease-authority ID (from snc_ctl --control HOST:PORT lease-authority)\n");
    return 2;
  }
  if (cfg.standby && cfg.data_dir.empty()) {
    std::fprintf(stderr, "snc_server: --standby needs --data-dir: in memory it would take nothing from a primary, "
                         "and serve\n");
    return 2;
  }
  if (!cfg.replica_host.empty() && cfg.data_dir.empty()) {
    std::fprintf(stderr, "snc_server: --replica-of needs --data-dir: in memory it would serve without its standby\n");
    return 2;
  }
  if (!witnesses.empty() && cfg.replica_host.empty()) {
    std::fprintf(stderr, "snc_server: --witness needs --replica-of, the group's other node, on a primary and on a "
                         "standby: without it the node would acknowledge writes that no other node holds (TC-4)\n");
    return 2;
  }
  // PL-6 (AFR-R-10, R-11): an async standby can lack what its primary
  // acknowledged, so witnesses must never promote it; without witnesses a
  // primary that continues alone (async, or a sync timeout) acknowledges
  // what promoting its standby loses.
  if (!cfg.replica_host.empty() && !cfg.replica_sync && !witnesses.empty()) {
    std::fprintf(stderr, "snc_server: --async-replica with --witness: the witnesses would promote a standby that "
                         "lacks acknowledged writes (AFR-R-10)\n");
    return 2;
  }
  if (!cfg.replica_host.empty() && witnesses.empty() && (!cfg.replica_sync || cfg.replica_timeout_ms != 0)) {
    if (!accept_loss) {
      std::fprintf(stderr, "snc_server: --replica-of without --witness can lose acknowledged writes on failover "
                           "(AFR-R-10, R-11); add --witness, --replica-timeout-ms 0 (sync: never continue alone), "
                           "or --accept-acked-write-loss\n");
      return 2;
    }
    std::printf("replicating without witnesses: a failover can lose acknowledged writes (--accept-acked-write-loss)\n");
  }
  // STATUS min_copies: the durable copies this configuration wants under an OK.
  const bool never_alone = !cfg.replica_host.empty() && cfg.replica_sync && cfg.replica_timeout_ms == 0;
  const int min_copies = cfg.data_dir.empty() ? 0 : !witnesses.empty() || never_alone ? 2 : 1;
  account::register_type();

  // Control plane (docs/CONTROL_PLANE.md): the placement map, this node's
  // group and member, and the group's space, from the control members (or
  // the map stored in --data-dir if they do not answer).
  u16 my_group = 0;
  // --adopt-role primary: the group's other members' admin ports, each
  // asked before a legacy directory is adopted as a primary's.
  std::vector<std::pair<std::string, unsigned>> adopt_peers;
  bool adopt_unknown_peer = false;  // a member with no admin port in the map
  bool adopt_stored_map = false;
  if (!control_members.empty() || node_id >= 0) {
    if (control_members.empty() || node_id < 0 || node_id > 0xffffffffLL || cfg.data_dir.empty() ||
        !cfg.cluster.empty()) {
      std::fprintf(stderr, "--control needs --node-id and --data-dir, and replaces --cluster\n");
      return 2;
    }
    if (cfg.init_uuid != Uuid{}) {
      std::fprintf(stderr, "--control takes the group's space from the placement map, never --space-uuid (N1)\n");
      return 2;
    }
    control::NodeSetup setup;
    std::string why;
    const ha::Caller resolve_tag("resolve");
    if (!control::resolve(control_members, cfg.data_dir, static_cast<u32>(node_id), 10000, setup, why)) {
      std::fprintf(stderr, "control: %s\n", why.c_str());
      return 1;
    }
    if (const std::string bad = control::bind_nodes(setup.placement); !bad.empty()) {
      std::fprintf(stderr, "control: the placement map's admin ports: %s\n", bad.c_str());
      return 2;
    }
    control::apply(setup, control_members, cfg);
    my_group = setup.group;
    adopt_stored_map = setup.stored;
    for (std::size_t i = 0; i < setup.placement.groups[setup.group].members.size(); ++i) {
      if (i == setup.member) continue;
      const u32 id = setup.placement.groups[setup.group].members[i].node;
      const PlacementNode* nd = nullptr;
      for (const PlacementNode& x : setup.placement.nodes) {
        if (x.id == id) nd = &x;
      }
      if (nd == nullptr || nd->admin_port == 0) adopt_unknown_peer = true;
      else adopt_peers.emplace_back(nd->host, nd->admin_port);
    }
    // Clients reach it where the map says (if it says).
    const PlacementMember& me = setup.placement.groups[setup.group].members[setup.member];
    if (me.client_port != 0) {
      ncfg.base_port = me.client_port;
      client_port = true;
    }
    // The map names this node's host for other hosts' clients and nodes;
    // the listeners still bind --host (default loopback): the check after
    // the shard count refuses a non-loopback map address with no --host
    // (docs/LISTENER_EXPOSURE.md). Before AFR-S-2 this was 0.0.0.0.
    std::printf("control: node %lld, group %u member %u, placement epoch %llu%s\n", node_id, setup.group,
                setup.member, (unsigned long long)setup.placement.epoch,
                setup.stored ? " (stored map: the control plane did not answer; provisional)" : "");
    std::fflush(stdout);
  }
  if (!lease_members.empty() && !control_members.empty()) {
    std::fprintf(stderr, "--leases: with --control, mint leases come from the control members\n");
    return 2;
  }
  if (lease_members.empty()) lease_members = witnesses;
  if (!cfg.lease_blocks && !lease_members.empty()) {
    cfg.lease_blocks = [lease_members](u64 want, u64& lo, u64& hi, u64& authority) {
      const ha::Caller tag("lease_blocks");
      return control::take_leases(lease_members, want, lo, hi, authority);
    };
  }

  // Shard count (docs/SHARD_COUNT_D3.md). A cluster member's count is its
  // group's in the placement map (--control) or --cluster, which is
  // authoritative: with neither --shards nor --cpus the node takes it, and a
  // --shards or --cpus that says otherwise is refused here, with both
  // counts, before anything starts.
  if (!cfg.cluster.empty()) {
    if (cfg.group_id >= cfg.cluster.size()) {
      std::fprintf(stderr, "snc_server: --group %u, but the %s has %zu groups\n", cfg.group_id,
                   control_members.empty() ? "--cluster list" : "placement map", cfg.cluster.size());
      return 2;
    }
    if (cfg.member >= cfg.cluster[cfg.group_id].members.size()) {
      std::fprintf(stderr, "snc_server: --member %u, but group %u has %zu members\n", cfg.member, cfg.group_id,
                   cfg.cluster[cfg.group_id].members.size());
      return 2;
    }
    const unsigned want = cfg.cluster[cfg.group_id].n_shards;
    const char* where = control_members.empty() ? "--cluster" : "the placement map";
    if (cfg.runtime.n_shards == 0 && cfg.runtime.cpus.empty()) {
      cfg.runtime.n_shards = static_cast<u16>(want);
    } else {
      const bool by_shards = cfg.runtime.n_shards != 0;
      const unsigned given = by_shards ? cfg.runtime.n_shards : static_cast<unsigned>(cfg.runtime.cpus.size());
      if (given != want) {
        if (by_shards) {
          std::fprintf(stderr, "snc_server: group %u has %u shards in %s, but --shards gives %u; pass --shards %u "
                               "or leave it out\n", cfg.group_id, want, where, given, want);
        } else {
          std::fprintf(stderr, "snc_server: group %u has %u shards in %s, but --cpus gives %u; list %u CPUs or add "
                               "--shards %u\n", cfg.group_id, want, where, given, want, want);
        }
        return 2;
      }
      cfg.runtime.n_shards = static_cast<u16>(given);
    }
  }
  if (cfg.runtime.n_shards == 0) {
    // --cpus: one shard per listed CPU. Otherwise one per CPU this process
    // may run on (taskset or a cgroup cpuset; a CPU quota does not narrow
    // it), not per CPU the host has online: the runtime places shards within
    // this set (docs/CPU_PLACEMENT_R1.md D2).
    unsigned n = 0;
    if (!cfg.runtime.cpus.empty()) {
      n = static_cast<unsigned>(cfg.runtime.cpus.size());
    } else {
      cpu_set_t allowed;
      CPU_ZERO(&allowed);
      if (sched_getaffinity(0, sizeof(allowed), &allowed) == 0) n = static_cast<unsigned>(CPU_COUNT(&allowed));
    }
    if (n == 0) {
      n = std::max(1u, std::thread::hardware_concurrency());
      std::fprintf(stderr, "snc_server: cannot read this process's CPUs (%s); %u shards, one per online CPU\n",
                   std::strerror(errno), n);
    }
    if (n > kMaxShards) {
      // A host (or --cpus list) with more CPUs than shards allowed: refuse
      // with the reason rather than abort in NativeRuntime (D4).
      std::fprintf(stderr, "snc_server: %u CPUs would give %u shards; at most %u, so pass --shards\n", n, n,
                   kMaxShards);
      return 2;
    }
    cfg.runtime.n_shards = static_cast<u16>(n);
  }

  // Listen address (docs/LISTENER_EXPOSURE.md, AFR-S-2). One IPv4 address,
  // --host, for every listener; the standby's replication ports take
  // --standby-host when it is given. Off loopback only in TLS mode. A
  // cluster member whose map address (the one other nodes and clients dial)
  // is not loopback, left on loopback, would start and then be unreachable:
  // refused here instead, with the fix.
  if (!ha::valid_listen_host(ncfg.host)) {
    std::fprintf(stderr, "snc_server: --host %s is not an IPv4 address (0.0.0.0 is every interface)\n",
                 ncfg.host.c_str());
    return 2;
  }
  if (!witnesses.empty() && admin_endpoint.empty() && ncfg.host == "0.0.0.0") {
    std::fprintf(stderr, "snc_server: --host 0.0.0.0 with --witness needs --admin-endpoint HOST:PORT, the address "
                         "the witnesses dial this node's admin port at\n");
    return 2;
  }
  if (!standby_host_given) cfg.standby_host = ncfg.host;
  if (!ha::valid_listen_host(cfg.standby_host)) {
    std::fprintf(stderr, "snc_server: --standby-host %s is not an IPv4 address\n", cfg.standby_host.c_str());
    return 2;
  }
  for (const std::string* h : {&ncfg.host, &cfg.standby_host}) {
    in_addr a{};
    ::inet_pton(AF_INET, h->c_str(), &a);
    if (!tls::on() && !tls::loopback(a.s_addr)) {
      std::fprintf(stderr, "snc_server: binding %s needs --tls-dir: without it every listener is loopback only "
                           "(docs/PORT_AUTHENTICATION_DESIGN.md 5.1)\n", h->c_str());
      return 2;
    }
  }
  if (tls::on()) {
    for (const ClusterGroup& g : cfg.cluster) {
      for (const ClusterMember& m : g.members) {
        if (m.name.empty()) {
          std::fprintf(stderr, "snc_server: in TLS mode every --cluster member is NAME@HOST:...\n");
          return 2;
        }
      }
    }
  }
  cfg.listen_host = ncfg.host;
  if (!cfg.cluster.empty()) {
    // A cluster member is dialed at its map address (node links resolve
    // a name): the bind must serve that address exactly, or be 0.0.0.0.
    // (127.0.0.2 is loopback too, but a socket on 127.0.0.1 refuses it.)
    const std::string& mine = cfg.cluster[cfg.group_id].members[cfg.member].host;
    std::string ip;
    if (ha::resolve_ipv4_text(mine, ip) && !ha::bind_serves(ncfg.host, ip)) {
      std::fprintf(stderr, "snc_server: %s names this node (group %u member %u) at %s%s, but its listeners bind "
                           "%s: nothing would answer there. Pass --host %s (or --host 0.0.0.0 for every "
                           "interface), with --tls-dir off loopback (docs/LISTENER_EXPOSURE.md)\n",
                   control_members.empty() ? "--cluster" : "the placement map", cfg.group_id, cfg.member,
                   mine.c_str(), ip != mine ? (" = " + ip).c_str() : "", ncfg.host.c_str(), ip.c_str());
      return 2;
    }
  }
  if (ha::is_loopback_ipv4(ncfg.host)) {
    // Peers on another machine that dial this process back (QA 2): bound
    // to loopback, it would start and never be reached. Refused, naming
    // the peer. A witness polls the admin port; a standby whose primary
    // is elsewhere is dialed for replication; a primary's standby fetches
    // seeds; a rejoining node is dialed as its peer's standby.
    std::string why;
    for (const auto& [h, p] : witnesses) {
      if (admin_port != 0 && ha::peer_off_loopback(h)) why = "--witness " + h + " polls this node's admin port";
    }
    if (why.empty() && !cfg.replica_host.empty() && cfg.seed_port != 0 && ha::peer_off_loopback(cfg.replica_host)) {
      why = "--replica-of " + cfg.replica_host + " fetches seeds from --seed-port";
    }
    std::string sh;
    unsigned sp = 0;
    if (why.empty() && cfg.standby && !standby_host_given && !cfg.seed_from.empty() &&
        ha::parse_hostport(cfg.seed_from, sh, sp) && ha::peer_off_loopback(sh)) {
      why = "--seed-from " + sh + " is the primary, which dials this standby";
    }
    if (why.empty() && rejoin_port != 0 && ha::peer_off_loopback(peer_admin_host)) {
      why = "--rejoin " + peer_admin_host + " dials this node";
    }
    if (!why.empty()) {
      std::fprintf(stderr, "snc_server: %s on another machine, but every listener binds %s: it could not "
                           "reach this node. Pass --host with this machine's address (or --host 0.0.0.0) and "
                           "--tls-dir (docs/LISTENER_EXPOSURE.md)\n",
                   why.c_str(), ncfg.host.c_str());
      return 2;
    }
  }
  // AUDIT NAME's directory, opened once (a later rename of the path does
  // not move it). Never the data directory or inside it: a name there could
  // replace a WAL segment or the superblock.
  int audit_dir = -1;
  if (!audit_dir_path.empty()) {
    audit_dir = ::open(audit_dir_path.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (audit_dir < 0) {
      std::fprintf(stderr, "snc_server: --audit-dir %s: %s\n", audit_dir_path.c_str(), std::strerror(errno));
      return 2;
    }
    // Compared by device and inode, walking up from the open directory (a
    // symbolic link, bind mount or odd spelling cannot hide it; QA 1). A
    // data directory that does not exist yet cannot contain it.
    struct stat dst{};
    if (!cfg.data_dir.empty() && ::stat(cfg.data_dir.c_str(), &dst) == 0 && dir_within(audit_dir, dst)) {
      std::fprintf(stderr, "snc_server: --audit-dir %s is the data directory %s or inside it: AUDIT NAME could "
                           "replace the node's own files\n", audit_dir_path.c_str(), cfg.data_dir.c_str());
      return 2;
    }
    // The links generation file (D.2) is the other file a node depends on.
    // Resolved first when it exists (a symbolic link to a file in the audit
    // directory must not hide it; QA 1).
    if (!cfg.links_generation_file.empty()) {
      char lr[PATH_MAX];
      std::string parent = ::realpath(cfg.links_generation_file.c_str(), lr) != nullptr ? std::string(lr)
                                                                                         : cfg.links_generation_file;
      const auto slash = parent.rfind('/');
      parent = slash == std::string::npos ? "." : slash == 0 ? "/" : parent.substr(0, slash);
      struct stat pst{}, ast{};
      if (::stat(parent.c_str(), &pst) == 0 && ::fstat(audit_dir, &ast) == 0 && pst.st_dev == ast.st_dev &&
          pst.st_ino == ast.st_ino) {
        std::fprintf(stderr, "snc_server: --audit-dir %s holds --links-generation-file %s: AUDIT NAME could "
                             "replace it\n", audit_dir_path.c_str(), cfg.links_generation_file.c_str());
        return 2;
      }
    }
  }
  std::printf("snc_server: listening on %s%s (--host)%s\n", ncfg.host.c_str(),
              ha::is_loopback_ipv4(ncfg.host) ? ", loopback only" : ncfg.host == "0.0.0.0" ? ", every interface" : "",
              standby_host_given ? (", standby replication on " + cfg.standby_host).c_str() : "");
  std::fflush(stdout);

  if (admin_endpoint.empty()) admin_endpoint = ncfg.host + ":" + std::to_string(admin_port);

  // Y1 step 0 (docs/AFR_RESTART_YIELD_BUILD_PLAN.md S3): a hold stands until
  // an operator removes it, before any --rejoin decision.
  const std::string hold_path = cfg.data_dir.empty() ? "" : cfg.data_dir + "/ha-hold";
  if (!witnesses.empty() && !hold_path.empty() && ::access(hold_path.c_str(), F_OK) == 0) {
    std::fprintf(stderr, "ha-hold: %s is present (this node held for a conflict with its standby); not starting "
                         "until an operator removes it\n", hold_path.c_str());
    return 8;
  }

  // AFR-R-59 (docs/AFR_EMPTY_PRIMARY.md): the group has data, this directory has none.
  const auto emptied = [](const HaRecord& rec) {
    std::fprintf(stderr, "restart: the witnesses name this node primary at term %llu, but its data directory has no "
                         "superblock (a lost or unmounted disk?); not starting. The standby may hold the only copy: do "
                         "not clear or reseed it. See docs/REPLICATION.md, \"Emptied primary\"\n",
                 (unsigned long long)rec.term);
    return 12;
  };
  // Rejoin: a node starting as primary first asks the other node. If that
  // one serves as primary of the same space, the witnesses promoted it
  // while this node was away: this node's data has fallen behind or
  // diverged, so it is moved aside and the node starts as the other's
  // standby, seeded from it.
  // (Not with --adopt-role primary: the adoption check below asks the same
  // peer and refuses if it is primary, before the directory is touched.)
  if (rejoin_port != 0 && !cfg.standby && cfg.adopt_role != Engine::Config::AdoptRole::PRIMARY) {
    // N1: the space to compare is this directory's own, or --space-uuid (with --control, the map's).
    std::optional<Superblock> own;
    // Until it is moved: a server that runs in it would go on under the old name.
    struct Held {
      int fd = -1;
      ~Held() {
        if (fd >= 0) ::close(fd);
      }
    } held;
    const auto there = [&] {
      return !cfg.data_dir.empty() && (::access(cfg.data_dir.c_str(), F_OK) == 0 || errno != ENOENT);
    };
    try {
      if (there()) held.fd = lock_data_dir(cfg.data_dir);
      own = read_superblock(cfg.data_dir);
    } catch (const std::exception& e) {
      std::fprintf(stderr, "snc_server: not started: %s\n", e.what());
      return 1;
    }
    const u64 own_term = own ? own->term : 0;
    if (!cfg.init_uuid_from_map) {
      if (own) {
        Uuid mine;
        std::memcpy(mine.data(), own->space_uuid, 16);
        if (cfg.init_uuid != Uuid{} && cfg.init_uuid != mine) {
          std::fprintf(stderr, "--rejoin: --space-uuid is not this data directory's space\n");
          return 2;
        }
        cfg.init_uuid = mine;
      } else if (cfg.init_uuid == Uuid{}) {
        std::fprintf(stderr, "--rejoin on a data directory with no space needs --space-uuid (the space to rejoin)\n");
        return 2;
      }
    }
    // Rule RJ (docs/AFR_RESTART_YIELD_BUILD_PLAN.md 4): under witnesses the
    // record decides, never the peer's silence.
    bool learned = false, names_peer = false;
    u64 rec_term = 0;
    if (!witnesses.empty()) {
      std::string why;
      std::optional<HaRecord> rec;
      const std::string req = "SLOT " + hex_of(cfg.init_uuid) + " " + admin_endpoint +
                              (cfg.cluster.empty() ? "" : " " + std::to_string(cfg.group_id));
      for (int i = 0; i < 5 && !rec; ++i) {
        if (i) ::usleep(200000);
        rec = read_record(witnesses, req, why);
      }
      if (!rec) {
        std::fprintf(stderr, "rejoin: %s; not starting\n", why.c_str());
        return 5;
      }
      if (rec->uuid != "-") {
        learned = true;
        rec_term = rec->term;
        names_peer = rec->primary != rec->slot;
        if (!names_peer && !own) return emptied(*rec);
        if (!names_peer && rec->term != own_term) {
          std::fprintf(stderr,
                       "rejoin: the witnesses name this node primary at term %llu, this directory is at term %llu: "
                       "a decided promotion with no proof in this process; not starting. Start it with --standby, "
                       "then PROMOTE FORCE %llu on its admin port (possible loss of acknowledged writes)\n",
                       (unsigned long long)rec->term, (unsigned long long)own_term, (unsigned long long)rec->term);
          return 7;
        }
      }
    }
    std::string reply;
    bool asked = false;
    // HEALTH (docs/HEALTH_DECOUPLING.md 3.4): answered without waiting on
    // the peer's shards, so a long shard task there does not read as
    // "unreachable". A peer that does not know the verb is asked STATUS.
    for (int i = 0; i < 5 && !asked; ++i) {
      asked = ha::ask(peer_admin_host, peer_admin_port, "HEALTH", reply, 500);
      if (asked && reply.rfind("role=", 0) != 0) {
        asked = ha::ask(peer_admin_host, peer_admin_port, "STATUS", reply, 500);
      }
      if (!asked) ::usleep(100000);
    }
    std::string role, uuid, peer_term;
    std::istringstream in(reply);
    for (std::string kv; in >> kv;) {
      if (kv.rfind("role=", 0) == 0) role = kv.substr(5);
      else if (kv.rfind("uuid=", 0) == 0) uuid = kv.substr(5);
      else if (kv.rfind("term=", 0) == 0) peer_term = kv.substr(5);
    }
    std::string my_uuid;
    for (u8 b : cfg.init_uuid) {
      char h[3];
      std::snprintf(h, sizeof(h), "%02x", b);
      my_uuid += h;
    }
    const bool peer_primary = asked && (role == "p" || role == "n") && uuid == my_uuid;
    const std::string peer_is =
        asked ? (role.empty() ? "unknown" : role == "s" ? "a standby" : peer_primary ? "primary at term " + peer_term
                                                                                      : "not primary")
              : "unreachable";
    // A learned record moves this directory aside only for the peer it
    // names, serving at the recorded term; any disagreement leaves it intact.
    if (learned && (names_peer ? !(peer_primary && peer_term == std::to_string(rec_term)) : peer_primary)) {
      std::fprintf(stderr, "rejoin: the witnesses name %s primary at term %llu, and the other node is %s; not starting\n",
                   names_peer ? "the other node" : "this node", (unsigned long long)rec_term, peer_is.c_str());
      return 6;
    }
    if (peer_primary && resume_term != ~0ull) {
      std::fprintf(stderr, "--resume-single-copy: the other node is primary at term %s, so this one would rejoin as "
                           "its standby; refused before anything moves\n", peer_term.c_str());
      return 2;
    }
    if (peer_primary) {
      if (there()) {
        if (held.fd < 0) {
          std::fprintf(stderr, "rejoin: data directory %s appeared while the other node was asked; not starting\n",
                       cfg.data_dir.c_str());
          return 1;
        }
        std::string aside = cfg.data_dir + ".stale-" + std::to_string(::time(nullptr));
        if (::rename(cfg.data_dir.c_str(), aside.c_str()) != 0) {
          std::perror("rejoin: cannot move the data directory aside");
          return 1;
        }
        std::printf("rejoin: the other node is primary; old data moved to %s\n", aside.c_str());
      }
      if (!cfg.data_dir.empty()) cfg.links_goes_on_from = moved_aside(cfg.data_dir);
      cfg.standby = true;
      cfg.standby_port = rejoin_port;
      cfg.seed_from = peer_seed;
      cfg.seed_from_name = peer_seed_name;
      std::printf("rejoin: starting as its standby, seeded from %s\n", peer_seed.c_str());
    } else {
      std::printf("rejoin: the other node is %s; starting as primary\n", peer_is.c_str());
    }
    std::fflush(stdout);
  }

  // The latest ha/<group> version this process was answered: NOTREADY names
  // it (after=N), so a delayed one is refused once READY is newer (S3, 3.1).
  u64 known_v = 0;
  // Y1 (docs/AFR_RESTART_YIELD_BUILD_PLAN.md S3): a primary restarting with
  // a standby under witnesses reads its record, then probes the standby
  // before anything is written or served.
  bool y1 = false;
  std::string nr_req;  // NOT READY at this node's term, on the record it read (empty: unlearned)
  u64 y1_v = 0;        // the version of the NOT READY Y1 recorded before any link opened
  if (!witnesses.empty() && !cfg.standby && !cfg.replica_host.empty() && !cfg.data_dir.empty()) {
    std::optional<Superblock> own;
    // Tests only (--debug-admin): the first read fails, or finds nothing.
    const char* dbg = debug_admin ? std::getenv("SNC_DEBUG_SB_FIRST_READ") : nullptr;
    try {
      if (dbg && std::string(dbg) == "fail") throw std::runtime_error("debug: first read fails");
      if (!(dbg && std::string(dbg) == "none")) own = read_superblock(cfg.data_dir);
    } catch (const std::exception& e) {
      std::fprintf(stderr, "restart: cannot read the superblock (%s); not starting\n", e.what());
      return 1;
    }
    // No directory yet: a new primary. One the start then finds was not
    // checked against its standby.
    if (!own) cfg.expect_fresh = true;
    if (own || cfg.init_uuid_from_map) {
      Uuid mine{};
      if (own) std::memcpy(mine.data(), own->space_uuid, 16);
      const std::string req = "SLOT " + hex_of(cfg.init_uuid_from_map ? cfg.init_uuid : mine) + " " +
                              admin_endpoint + (cfg.cluster.empty() ? "" : " " + std::to_string(cfg.group_id));
      std::string why;
      std::optional<HaRecord> rec;
      for (int i = 0; i < 5 && !rec; ++i) {
        if (i) ::usleep(200000);
        rec = read_record(witnesses, req, why);
      }
      if (!rec) {
        std::fprintf(stderr, "restart: %s; not starting\n", why.c_str());
        return 5;
      }
      if (!own && rec->uuid != "-" && rec->primary == rec->slot) return emptied(*rec);
      const u64 own_term = own ? own->term : 0;
      if (rec->uuid != "-" && (rec->primary != rec->slot || rec->term != own_term)) {
        std::fprintf(stderr, "restart: the witnesses name %s primary at term %llu, this directory is at term %llu; "
                             "not starting (start it with --rejoin)\n",
                     rec->primary != rec->slot ? "the other node" : "this node", (unsigned long long)rec->term,
                     (unsigned long long)own_term);
        return 6;
      }
      // An unlearned record (a fresh group) is NOT READY already: probe,
      // record nothing. No record names this node primary, so no override.
      y1 = own.has_value();
      if (rec->uuid == "-" && resume_term != ~0ull) {
        std::fprintf(stderr, "--resume-single-copy: the witnesses have no record naming this node primary; "
                             "refused\n");
        return 2;
      }
      if (rec->uuid != "-") {
        known_v = rec->version;
        nr_req = "NOTREADY " + rec->uuid + " " + std::to_string(rec->term) +
                   (cfg.cluster.empty() ? "" : " " + std::to_string(cfg.group_id)) + " after=" +
                   std::to_string(rec->version);
        if (resume_term != ~0ull && resume_term != rec->term) {
          std::fprintf(stderr, "--resume-single-copy %llu: the witnesses name this node primary at term %llu, this "
                               "directory's term; refused\n",
                       (unsigned long long)resume_term, (unsigned long long)rec->term);
          return 2;
        }
      }
    }
  }
  if (!witnesses.empty() && cfg.standby && cfg.init_uuid != Uuid{}) {
    // An endpoint a majority of the witnesses do not dial would leave every
    // PROMOTE refused (Duet #692 N-1): refuse it at start.
    const std::string req = "SLOT " + hex_of(cfg.init_uuid) + " " + admin_endpoint +
                            (cfg.cluster.empty() ? "" : " " + std::to_string(cfg.group_id));
    std::size_t ambiguous = 0, known = 0;
    for (const auto& [h, p] : witnesses) {
      std::string r;
      if (!ha::ask(h, p, req, r, 4000)) continue;
      ambiguous += r == "NO ambiguous identity";
      known += r.rfind("SLOT ", 0) == 0;
    }
    if (ambiguous > 0 && known < witnesses.size() / 2 + 1) {
      std::fprintf(stderr, "snc_server: ambiguous identity: %zu of %zu witnesses dial neither or both of their nodes at "
                           "this node's admin endpoint (--admin-endpoint); not starting\n",
                   ambiguous, witnesses.size());
      return 5;
    }
  }
  if (resume_term != ~0ull && !y1) {
    std::fprintf(stderr, "--resume-single-copy: needs a primary's directory with --replica-of and --witness, named "
                         "by the witnesses' record; refused\n");
    return 2;
  }
  if (y1) {
    const bool resume = resume_term != ~0ull;
    // Tests only (--debug-admin): the hold's write fails (T22).
    const bool hold_fails = debug_admin && std::getenv("SNC_DEBUG_HOLD_WRITE_FAIL") != nullptr;
    // Tests only (--debug-admin): exit once the hold is durable, before NOT READY (T17).
    const bool hold_crash = debug_admin && std::getenv("SNC_DEBUG_HOLD_CRASH") != nullptr;
    cfg.restart_check = [&witnesses, hold_path, nr_req, dir = cfg.data_dir, resume, hold_fails, hold_crash,
                         &y1_v](const std::vector<Engine::Config::RestartShard>& seen) {
      const RestartVerdict v = classify_restart(seen, resume);
      const std::string& conflict = v.why;
      const unsigned unanswered = v.unanswered;
      if (v.kind == RestartVerdict::CONFLICT) {
        if (hold_fails || !write_durable(dir, hold_path, "conflict with the standby: " + conflict + "\n")) {
          std::fprintf(stderr, "restart: conflict (%s) and %s could not be written durably (%s); not starting\n",
                       conflict.c_str(), hold_path.c_str(), std::strerror(errno));
          throw StartExit{1};
        }
        std::fprintf(stderr, "restart: conflict with the standby (%s): held (%s); recording NOT READY\n",
                     conflict.c_str(), hold_path.c_str());
        if (hold_crash) ::_exit(99);
        // Recorded after the hold is durable; whatever the witnesses answer,
        // every later start refuses at step 0.
        for (const auto& [h, p] : witnesses) {
          std::string reply;
          if (nr_req.empty() || !ha::ask(h, p, nr_req, reply, 1500)) continue;
          std::fprintf(stderr, "restart: NOT READY: %s\n", reply.c_str());
          break;
        }
        throw StartExit{10};
      }
      if (v.kind == RestartVerdict::AHEAD) {
        std::fprintf(stderr, "restart: standby ahead on %s: yielding to it%s\n", v.why.c_str(),
                     resume ? " (--resume-single-copy refused)" : "");
        throw StartExit{9};
      }
      if (v.kind == RestartVerdict::UNANSWERED) {
        std::fprintf(stderr, "restart: the standby did not answer on %u of %zu shards: not serving (never on a "
                             "timeout); the supervisor retries\n", unanswered, seen.size());
        throw StartExit{11};
      }
      if (unanswered > 0 && resume) {
        std::printf("restart: --resume-single-copy with the standby unanswered on %u of %zu shards and behind or "
                    "equal on the rest: serving as a single copy; acknowledged writes may be lost (G-35)\n",
                    unanswered, seen.size());
      }
      // NOT READY before any link opens: a READY kept from before this
      // restart must not let the witnesses promote the standby this
      // process is about to prove, while they still see it silent.
      if (nr_req.empty()) return;
      std::string reply;
      for (const auto& [h, p] : witnesses) {
        if (ha::ask(h, p, nr_req, reply, 1500)) break;
        reply.clear();
      }
      if (reply.rfind("OK v=", 0) != 0) {
        std::fprintf(stderr, "restart: NOT READY not recorded (%s); not starting\n",
                     reply.empty() ? "no witness answered" : reply.c_str());
        throw StartExit{reply.rfind("NO term", 0) == 0 ? 6 : 5};
      }
      y1_v = std::strtoull(reply.c_str() + 5, nullptr, 10);
      std::printf("witness: recorded NOT READY (this primary started) at v=%llu\n", (unsigned long long)y1_v);
      std::fflush(stdout);
    };
  }

  // Legacy directory adopted as a primary's (docs/LEGACY_ROLE.md): refused
  // unless every other member of its group that the map or --rejoin names
  // answers, and none of them is a primary, promoting, or at a newer term
  // of this space. A member that does not answer could be the primary this
  // directory's owner was a standby of; nothing here can tell, so the
  // adoption waits for it (or for the map to drop it). The start barrier
  // runs after this check either way.
  if (cfg.adopt_role == Engine::Config::AdoptRole::PRIMARY) {
    if (peer_admin_port != 0) adopt_peers.emplace_back(peer_admin_host, peer_admin_port);
    const bool by_control = !control_members.empty();
    const Uuid group_space = cfg.init_uuid;
    cfg.adopt_primary_check = [adopt_peers, adopt_unknown_peer, adopt_stored_map, by_control, group_space](
                                  const Uuid& space, u64 my_term) {
      if (by_control && space != group_space) {
        throw std::runtime_error("--adopt-role primary: this data directory holds another space than its group's");
      }
      if (adopt_peers.empty()) {
        std::fprintf(stderr, "adopt: WARNING: no other group member is known to ask (no --control placement "
                             "naming one, no --rejoin): adopting as a primary's on the operator's word alone\n");
      }
      if (adopt_stored_map) {
        throw std::runtime_error("--adopt-role primary: the control plane did not answer (stored map only)");
      }
      if (adopt_unknown_peer) {
        throw std::runtime_error("--adopt-role primary: a member of this group has no admin port in the map, so "
                                 "its role cannot be asked");
      }
      std::string my_uuid;
      for (u8 b : space) {
        char h[3];
        std::snprintf(h, sizeof(h), "%02x", b);
        my_uuid += h;
      }
      for (const auto& [host, port] : adopt_peers) {
        std::string reply;
        bool asked = false;
        for (int i = 0; i < 5 && !asked; ++i) {
          asked = ha::ask(host, port, "HEALTH", reply, 500);
          if (asked && reply.rfind("role=", 0) != 0) asked = ha::ask(host, port, "STATUS", reply, 500);
          if (asked && reply.rfind("role=", 0) != 0) asked = false;
          if (!asked) ::usleep(100000);
        }
        const std::string who = host + ":" + std::to_string(port);
        if (!asked) {
          throw std::runtime_error("--adopt-role primary: group member " + who +
                                   " did not answer; it may be the primary (refused until it answers)");
        }
        std::string role, uuid;
        unsigned long long term = 0;
        std::istringstream in(reply);
        for (std::string kv; in >> kv;) {
          if (kv.rfind("role=", 0) == 0) role = kv.substr(5);
          else if (kv.rfind("uuid=", 0) == 0) uuid = kv.substr(5);
          else if (kv.rfind("term=", 0) == 0) term = std::strtoull(kv.c_str() + 5, nullptr, 10);
        }
        if (uuid.size() != 32 || role.empty()) {
          throw std::runtime_error("--adopt-role primary: group member " + who + " gave an unreadable answer: " +
                                   reply.substr(0, 120));
        }
        if (uuid != my_uuid) {
          std::fprintf(stderr, "adopt: group member %s holds another space (%s); not evidence either way\n",
                       who.c_str(), uuid.c_str());
          continue;
        }
        // HEALTH says s while a standby is inside its promotion; MOVE ROLE
        // says m then (answered with --control; an older binary may not).
        std::string mr;
        if (ha::ask(host, port, "MOVE ROLE", mr, 500) && mr.rfind("ROLE ", 0) == 0 && mr.size() > 5 &&
            (mr[5] == 'm' || mr[5] == 'p')) {
          role = mr[5] == 'm' ? "m" : role == "s" ? "p" : role;
        }
        if (role == "p" || role == "n" || role == "m") {
          throw std::runtime_error("--adopt-role primary: group member " + who + " is serving as primary or " +
                                   "promoting (role " + role + ") of this space");
        }
        // Fenced: it was this space's primary at its term. At this
        // directory's term or a later one, this directory was not.
        if (role == "f" && term >= my_term) {
          throw std::runtime_error("--adopt-role primary: group member " + who + " was this space's primary at term " +
                                   std::to_string(term) + " (fenced), not older than this directory's " +
                                   std::to_string(my_term));
        }
        if (term > my_term) {
          throw std::runtime_error("--adopt-role primary: group member " + who + " is at term " +
                                   std::to_string(term) + ", newer than this directory's " +
                                   std::to_string(my_term) + " (this directory is stale)");
        }
        std::printf("adopt: group member %s is role %s at term %llu (not newer)\n", who.c_str(), role.c_str(), term);
      }
      std::fflush(stdout);
    };
  }

  // Workers inherit this mask, so only the main thread takes the signal.
  sigset_t set;
  sigemptyset(&set);
  sigaddset(&set, SIGINT);
  sigaddset(&set, SIGTERM);
  sigaddset(&set, SIGUSR1);  // a standby: promote to primary
  pthread_sigmask(SIG_BLOCK, &set, nullptr);

  // TLS mode opens no client port it was not given.
  std::optional<net::NetServer> server;
  if (!tls::on() || client_port) {
    server.emplace(ncfg, cfg.runtime.n_shards);
    cfg.app_poll = net::NetServer::poll_hook;
    cfg.app_user = &*server;
  }
  // Its own client port is --port unless the list says otherwise.
  if (server && !cfg.cluster.empty() && cfg.group_id < cfg.cluster.size() &&
      cfg.member < cfg.cluster[cfg.group_id].members.size() &&
      cfg.cluster[cfg.group_id].members[cfg.member].client_port == 0) {
    cfg.cluster[cfg.group_id].members[cfg.member].client_port = ncfg.base_port;
  }
  // Seeds and the witnesses (docs/SYNC_READINESS.md 4): with witnesses, a
  // seed is served only once this process has seen NOT READY recorded for
  // its term (a DEGRADE answered OK, since the last SYNCED). A seed asked
  // for before that makes the main loop record it, and the standby retries.
  std::atomic<bool> not_ready_on_record{false}, seed_wanted{false};
  if (!witnesses.empty()) {
    cfg.seed_gate = [&] {
      if (not_ready_on_record.load()) return true;
      seed_wanted.store(true);
      return false;
    };
  }
  if (cfg.ckpt_max_age_ms != 0 && cfg.ckpt_target_ms > cfg.ckpt_max_age_ms) {
    std::fprintf(stderr, "--ckpt-target-ms (%llu) must not exceed --ckpt-max-age-ms (%llu)\n",
                 (unsigned long long)cfg.ckpt_target_ms, (unsigned long long)cfg.ckpt_max_age_ms);
    return 2;
  }
  // The walk values as they will be used (flags over defaults). Checked here
  // so an inconsistent set exits 2 rather than throwing from Engine::Engine.
  if (!(cfg.ckpt_walk_min_ns <= cfg.ckpt_walk_max_ns && cfg.ckpt_walk_max_ns <= cfg.ckpt_walk_ceiling_ns)) {
    std::fprintf(stderr,
                 "checkpoint walk: need min <= max <= ceiling (min %llu us, max %llu us, ceiling %llu us; "
                 "--ckpt-walk-min-us, --ckpt-walk-max-us, --ckpt-walk-ceiling-us)\n",
                 (unsigned long long)cfg.ckpt_walk_min_ns / 1000, (unsigned long long)cfg.ckpt_walk_max_ns / 1000,
                 (unsigned long long)cfg.ckpt_walk_ceiling_ns / 1000);
    return 2;
  }
  // The constructor validates the configuration (environment overrides,
  // timers, the cluster shape) and throws std::invalid_argument when it
  // refuses one. Built here, inside a try, so a refusal exits 2 with its
  // reason and anything else it throws exits 1, instead of escaping main and
  // aborting (D4, docs/STARTUP_ERRORS_D4.md). `eng` keeps the lifetime and
  // destruction order it had as a local.
  std::optional<Engine> eng_holder;
  try {
    eng_holder.emplace(cfg);
  } catch (const std::invalid_argument& e) {
    std::fflush(stdout);
    std::fprintf(stderr, "snc_server: refused: %s\n", e.what());
    return 2;
  } catch (const std::exception& e) {
    std::fflush(stdout);
    std::fprintf(stderr, "snc_server: not started: %s\n", e.what());
    return 1;
  }
  Engine& eng = *eng_holder;
  try {
    eng.start();
  } catch (const StartExit& e) {
    std::fflush(stdout);
    return e.status;
  } catch (const std::exception& e) {
    // A refused start (legacy directory, start barrier, ...): exit cleanly.
    std::fflush(stdout);
    std::fprintf(stderr, "snc_server: not started: %s\n", e.what());
    return 1;
  }
  if (eng.recovery().final_checkpoint_s > 0 || eng.recovery().remapped) {
    // The recovery checkpoint (Engine::recover step 8) ran before serving.
    std::printf("recovery: checkpoint before serving%s in %.2fs\n",
                eng.recovery().remapped ? " (shard count changed)" : "", eng.recovery().final_checkpoint_s);
  }
  if (!control_members.empty() && eng.space_uuid() != cfg.init_uuid) {
    std::fprintf(stderr, "control: this data directory holds another space than its group's\n");
    eng.stop();
    return 1;
  }
  const std::string ports = server ? std::to_string(ncfg.base_port) + "-" +
                                         std::to_string(ncfg.base_port + cfg.runtime.n_shards - 1)
                                   : "none";
  std::printf("snc_server shards=%u ports %s durability=%s mint_local=%d\n", cfg.runtime.n_shards, ports.c_str(),
              cfg.data_dir.empty() ? "none (in memory)" : "DURABLE (WAL, RWF_DSYNC)",
              cfg.mint_local);
  // The effective checkpoint pacing (docs/S2_PACING.md), so every log
  // records the values a run used.
  std::printf("ckpt_pacing: pacing=%s batch=%u min_us=%llu max_us=%llu ceiling_us=%llu step_us=%llu "
              "update_us=%llu target_ms=%llu max_age_ms=%llu\n",
              cfg.ckpt_pacing ? "on" : "off", cfg.ckpt_walk_batch, (unsigned long long)cfg.ckpt_walk_min_ns / 1000,
              (unsigned long long)cfg.ckpt_walk_max_ns / 1000, (unsigned long long)cfg.ckpt_walk_ceiling_ns / 1000,
              (unsigned long long)cfg.ckpt_walk_step_ns / 1000, (unsigned long long)cfg.ckpt_pace_update_ns / 1000,
              (unsigned long long)cfg.ckpt_target_ms, (unsigned long long)cfg.ckpt_max_age_ms);
  if (!cfg.cluster.empty()) {
    const ClusterMap& m = eng.cluster();
    u32 lo = kSlots, hi = 0;
    for (u32 s = 0; s < kSlots; ++s) {
      if (m.group_of[s] != cfg.group_id) continue;
      lo = std::min(lo, s);
      hi = s;
    }
    const u16 link = m.groups[cfg.group_id].members[cfg.member].link_port;
    std::printf("cluster: group %u of %zu (member %u), slots %u-%u, node links on ports %u-%u while primary "
                "(map crc %08x, placement epoch %llu)\n",
                cfg.group_id, m.groups.size(), cfg.member, lo, hi, link, link + cfg.runtime.n_shards - 1, m.crc(),
                (unsigned long long)m.epoch);
  }
  if (!cfg.data_dir.empty()) {
    std::printf("space uuid ");
    for (u8 b : eng.space_uuid()) std::printf("%02x", b);
    if (cfg.standby) std::printf("  standby, listening on %u-%u", cfg.standby_port,
                                 cfg.standby_port + cfg.runtime.n_shards - 1);
    else if (!cfg.replica_host.empty())
      std::printf("  replicating to %s:%u (%s)", cfg.replica_host.c_str(), cfg.replica_port,
                  cfg.replica_sync ? "sync" : "async");
    std::printf("\n");
  }
  std::fflush(stdout);

  // Admin port (docs/HEALTH_DECOUPLING.md): HEALTH, STATUS, PROMOTE, AUDIT,
  // MOVE. The main thread promotes (on SIGUSR1); the admin side only reads.
  std::string uuid_hex;
  for (u8 b : eng.space_uuid()) {
    char h[3];
    std::snprintf(h, sizeof(h), "%02x", b);
    uuid_hex += h;
  }
  std::atomic<bool> is_standby{cfg.standby};
  // A promotion in progress (from before its start barrier reads the
  // placement until it serves): MOVE ROLE answers m, so a move's commit
  // gate waits (docs/MIGRATION_FAIL_CLOSED.md 5b).
  std::atomic<bool> promoting{false};
  // Under witnesses a promotion runs only for an accepted PROMOTE request:
  // its term (0: none) and whether it was FORCE.
  std::atomic<u64> promote_req{0};
  std::atomic<bool> promote_force{false};
  std::atomic<bool> promote_hold{false};  // DEBUG PROMOTE-HOLD (tests)
  // The mint lease block held (0-0 without blocks), for STATUS.
  std::atomic<u64> lease_lo{eng.lease_block().first}, lease_hi{eng.lease_block().second};
  // The main loop's last iteration (admin::mono_ns), for HEALTH's main_ms.
  std::atomic<u64> main_tick{admin::mono_ns()};
  // Periodic checkpoints (--checkpoint-s), each on its own thread started by
  // the main loop (docs/CHECKPOINT_FAILOVER.md): one running now,
  // and how many completed (RESOURCES; docs/BASELINE_READINESS.md B1).
  std::atomic<u32> ckpt_running{0};
  std::atomic<u64> ckpt_done{0};
  // Role: s standby, f fenced, else p (a replication sender exists) or n.
  // A role fact only: p does not say the standby is connected or in sync.
  auto role_now = [&](bool p_from_status, int status_role) {
    if (is_standby.load()) return 's';
    if (eng.fenced()) return 'f';
    if (p_from_status) return status_role == 1 ? 'p' : 'n';
    return eng.replicating() ? 'p' : 'n';
  };

  // Shard progress (3.2): each shard's loop counter, sampled every 10 ms.
  // HEALTH compares the counter read at answer time with the last sample:
  // changed means progress (stall 0); unchanged means stalled since the
  // sample that last saw it change. A late sampler can only lengthen the
  // stall it reports, never shorten it.
  const u16 n_shards = cfg.runtime.n_shards;
  std::mutex prog_mu;
  std::vector<u64> prog_count(n_shards, 0), prog_changed(n_shards, admin::mono_ns());
  bool prog_ok = true;
  for (u16 s = 0; s < n_shards; ++s) prog_ok &= eng.runtime_view().progress(s, prog_count[s]);
  std::atomic<bool> sampler_stop{false};
  std::thread sampler;
  if (prog_ok) {
    sampler = std::thread([&] {
      while (!sampler_stop.load()) {
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
        const u64 now = admin::mono_ns();
        std::lock_guard<std::mutex> g(prog_mu);
        for (u16 s = 0; s < n_shards; ++s) {
          u64 v = 0;
          eng.runtime_view().progress(s, v);
          if (v != prog_count[s]) {
            prog_count[s] = v;
            prog_changed[s] = now;
          }
        }
      }
    });
  }

  // HEALTH (3.1): published values only; no shard task, no lock a shard
  // thread holds. Liveness of this process and its admin path, plus
  // diagnostics. It does NOT say that replication is current, that the
  // node is eligible for promotion, or that every shard makes progress:
  // stall_ms and main_ms are diagnostic and drive no decision (review of
  // PR #36, option B).
  std::atomic<admin::Loop*> admin_loop{nullptr};
  auto health = [&] {
    // Sized for every field at its maximum (about 1.4 KB with K0's keys) so clamp never
    // cuts a reply that would then still end in its newline (S4.1 review).
    char b[1536];
    int n = std::snprintf(b, sizeof(b), "role=%c term=%llu uuid=%s epoch=%llu leases=%llu-%llu shards=%u",
                          role_now(false, 0), (unsigned long long)eng.term(), uuid_hex.c_str(),
                          (unsigned long long)eng.cluster().epoch, (unsigned long long)lease_lo.load(),
                          (unsigned long long)lease_hi.load(), n_shards);
    auto clamp = [&] { n = std::min(std::max(n, 0), static_cast<int>(sizeof(b)) - 1); };
    clamp();
    const u64 now = admin::mono_ns();
    if (prog_ok) {
      u64 worst = 0;
      unsigned worst_shard = 0;
      std::lock_guard<std::mutex> g(prog_mu);
      for (u16 s = 0; s < n_shards; ++s) {
        u64 v = 0;
        eng.runtime_view().progress(s, v);
        const u64 stall = v != prog_count[s] || now < prog_changed[s] ? 0 : now - prog_changed[s];
        if (stall > worst) {
          worst = stall;
          worst_shard = s;
        }
      }
      n += std::snprintf(b + n, sizeof(b) - n, " stall_ms=%llu stall_shard=%u", (unsigned long long)(worst / 1000000),
                         worst_shard);
      clamp();
    }
    const u64 tick = main_tick.load();
    n += std::snprintf(b + n, sizeof(b) - n, " main_ms=%llu", (unsigned long long)(now > tick ? (now - tick) / 1000000 : 0));
    clamp();
    if (const admin::Loop* al = admin_loop.load()) {
      const admin::Counters& c = al->counters();
      n += std::snprintf(b + n, sizeof(b) - n, " adm_q=%llu adm_q_hw=%llu adm_busy=%llu adm_half=%llu adm_half_hw=%llu "
                    "adm_evicted=%llu adm_timeouts=%llu",
                    c.queue_depth.load(), c.queue_hw.load(), c.busy.load(), c.half.load(), c.half_hw.load(),
                    c.evicted.load(), c.timeouts.load());
      clamp();
    }
    {
      // Checkpoint progress (S0, docs/CHECKPOINT_BACKPRESSURE_DESIGN.md 7.4):
      // published values only. Diagnostic: drives no decision (HL-4).
      const NodeCkptGauges& ng = eng.checkpoint_gauges();
      const u64 phase = ng.phase.load(std::memory_order_relaxed);
      const u64 started = ng.started_ns.load(std::memory_order_relaxed);
      int slow = -1;
      u64 slow_phase = 0, slow_sync_state = 0;
      for (u16 s = 0; s < n_shards; ++s) {
        const GaugeSnapshot g = eng.gauges(s);
        const u64 p = g[G_CKPT_PHASE];
        if (p != 0 && (slow < 0 || p < slow_phase)) {
          slow = s;
          slow_phase = p;
          slow_sync_state = g[G_CKPT_SYNC_STATE];
        }
      }
      n += std::snprintf(b + n, sizeof(b) - n, " ckpt=%s ckpt_age_ms=%llu ckpt_last_ms=%llu ckpt_done=%llu",
                         node_ckpt_phase_name(phase),
                         (unsigned long long)(phase != 0 && started != 0 && now > started ? (now - started) / 1000000 : 0),
                         (unsigned long long)(ng.last_total_us.load(std::memory_order_relaxed) / 1000),
                         (unsigned long long)ng.completed.load(std::memory_order_relaxed));
      clamp();
      // S2 (docs/S2_PACING.md section 4): the worst shard's age state and
      // whether any shard is past its target or catching up. Diagnostic
      // (HL-4): a degraded checkpoint drives no promotion or withdrawal.
      u64 age_state = 0, past = 0, catchup = 0, sync_writes = 0, dsync = 0;
      for (u16 s = 0; s < n_shards; ++s) {
        const GaugeSnapshot g = eng.gauges(s);
        age_state = std::max<u64>(age_state, g[G_CKPT_AGE_STATE]);
        past |= g[G_CKPT_PAST_TARGET];
        catchup |= g[G_CKPT_MODE];
        sync_writes += g[G_CKPT_SYNC_WRITES_TOTAL];
        dsync |= g[G_CKPT_IO_DSYNC];  // the same on every shard (configured)
      }
      static const char* const kAge[] = {"ok", "warn", "degraded"};
      n += std::snprintf(b + n, sizeof(b) - n, " ckpt_state=%s ckpt_past_target=%llu ckpt_catchup=%llu",
                         kAge[age_state < 3 ? age_state : 2], (unsigned long long)past,
                         (unsigned long long)catchup);
      clamp();
      // S3 (docs/S3_WRITEBACK.md section 6): chunk writes that took the
      // synchronous fallback since start, all shards. Non-zero marks a
      // performance run invalid.
      n += std::snprintf(b + n, sizeof(b) - n, " ckpt_io=%s ckpt_sync_writes=%llu",
                         dsync ? "dsync" : "legacy", (unsigned long long)sync_writes);
      clamp();
      if (slow >= 0) {
        n += std::snprintf(b + n, sizeof(b) - n, " ckpt_slow_shard=%d ckpt_slow_phase=%s", slow,
                           ckpt_phase_name(slow_phase));
        clamp();
      }
      // S4 (docs/S4_SYNC_TOKENS.md section 5): the final-sync tokens. K
      // (0 = unlimited), syncs holding a token now, parts waiting for one,
      // and the slowest shard's sync state: token (waiting for a token,
      // phase durable_wait), syncing (phase sync), none (anything else:
      // a durable_wait with sync=none is the WAL, not the token).
      {
        const Engine::SyncTokenStats t = eng.sync_tokens();
        static const char* const kSync[] = {"none", "token", "syncing"};
        n += std::snprintf(b + n, sizeof(b) - n,
                           " ckpt_sync_k=%u ckpt_sync_active=%llu ckpt_sync_waiting=%llu ckpt_slow_sync=%s",
                           t.limit, (unsigned long long)t.active, (unsigned long long)t.waiting,
                           slow >= 0 ? kSync[slow_sync_state < 3 ? slow_sync_state : 0] : "none");
        clamp();
      }
    }
    // S4.1 (tools/admin_loop.h): admin replies waiting for their client,
    // and those closed unfinished (write deadline, send error, evicted).
    if (const admin::Loop* al = admin_loop.load()) {
      const admin::Counters& c = al->counters();
      n += std::snprintf(b + n, sizeof(b) - n,
                         " adm_out=%llu adm_out_hw=%llu adm_write_timeouts=%llu adm_write_failed=%llu "
                         "adm_write_evicted=%llu",
                         c.out.load(), c.out_hw.load(), c.write_timeouts.load(), c.write_failed.load(),
                         c.write_evicted.load());
      clamp();
      // Failed accepts (EMFILE and kin), per attempt; last, as new keys are
      // (docs/CONTROL_CONNECTIONS_DESIGN.md 5, A2).
      n += std::snprintf(b + n, sizeof(b) - n, " adm_accept_fail=%llu", c.accept_fail.load());
      clamp();
      // Kept admin connections (K0, docs/CONTROL_CONNECTIONS_DESIGN.md 4.3).
      n += std::snprintf(b + n, sizeof(b) - n,
                         " adm_kept=%llu adm_keep_ok=%llu adm_keep_full=%llu adm_kept_idle_closed=%llu "
                         "adm_kept_evicted=%llu adm_kept_proto=%llu",
                         c.kept.load(), c.keep_ok.load(), c.keep_full.load(), c.kept_idle_closed.load(),
                         c.kept_evicted.load(), c.kept_proto.load());
      clamp();
    }
    if (tls::on()) {
      n += std::snprintf(b + n, sizeof(b) - n, " cert_days=%ld", tls::cert_days());
      clamp();
    }
    return std::string(b);
  };

  // Slot moves (docs/MIGRATION.md): MOVE requests, each on its own thread
  // (a seal or a stage waits for durability; nothing may wait behind it).
  std::unique_ptr<migrate::NodeHandler> mover;
  if (!control_members.empty()) {
    mover = std::make_unique<migrate::NodeHandler>(eng, control_members, my_group, [&] {
      return promoting.load() ? 'm' : is_standby.load() ? 's' : eng.fenced() ? 'f' : 'p';
    });
  }
  std::mutex move_mu;
  std::condition_variable move_cv;
  int moving = 0;
  std::unique_ptr<admin::Loop> admin_owner;
  if (admin_port != 0) {
    int lfd = ha::listen_on(ncfg.host, admin_port, 256);
    if (lfd < 0) {
      std::fprintf(stderr, "cannot listen on admin port %s:%u: %s\n", ncfg.host.c_str(), admin_port,
                   std::strerror(errno));
      sampler_stop.store(true);
      if (sampler.joinable()) sampler.join();
      eng.stop();
      return 1;
    }
    admin::Loop::Handlers h;
    h.inline_verb = [&](const std::string& line, std::string& reply) {
      if (line == "HEALTH") {
        reply = health();
        return true;
      }
      // GAUGES [shard] (S0, include/snc/gauges.h): every published gauge,
      // one line of key=value. Published values only, like HEALTH: no
      // shard task, so it never waits on a busy shard. Read-only.
      if (line == "GAUGES" || line.rfind("GAUGES ", 0) == 0) {
        reply = gauges_line(eng, line.size() > 7 ? line.substr(7) : "");
        return true;
      }
      // DEBUG STALL <shard> <ms> (tests; docs/HEALTH_DECOUPLING.md 6): one
      // task that spins on that shard's thread. Unknown, as any verb,
      // unless the server was started with --debug-admin.
      if (debug_admin && line.rfind("DEBUG STALL ", 0) == 0) {
        unsigned sh = 0, ms = 0;
        if (std::sscanf(line.c_str() + 12, "%u %u", &sh, &ms) != 2 || sh >= n_shards || ms > 600000) {
          reply = "NO DEBUG STALL <shard> <ms>";
          return true;
        }
        // Fire and forget: nothing waits on it, so the lease ends here.
        const Engine::DataPlane dp = eng.data_plane();
        if (!dp) {
          reply = "NO not running";
          return true;
        }
        dp.submit(static_cast<u16>(sh), [ms] {
          const u64 end = admin::mono_ns() + u64{ms} * 1000000;
          while (admin::mono_ns() < end) {
          }
        });
        std::printf("debug: stalling shard %u for %u ms\n", sh, ms);
        std::fflush(stdout);
        reply = "OK";
        return true;
      }
      // DEBUG ACCEPT-HOLD <ms> (tests; docs/CONTROL_CONNECTIONS_DESIGN.md 5, A2):
      // the admin loop accepts no new connection for ms (0 ends a hold) while
      // it keeps serving those it holds: a stalled accept path.
      if (debug_admin && line.rfind("DEBUG ACCEPT-HOLD ", 0) == 0) {
        unsigned ms = 0;
        char extra = 0;
        if (std::sscanf(line.c_str() + 18, "%u %c", &ms, &extra) != 1 || ms > 600000) {
          reply = "NO DEBUG ACCEPT-HOLD <ms>";
          return true;
        }
        admin::Loop* al = admin_loop.load();
        if (al == nullptr) {
          reply = "NO not running";
          return true;
        }
        al->debug_hold_accept(ms);
        std::printf("debug: admin accept held for %u ms\n", ms);
        std::fflush(stdout);
        reply = "OK";
        return true;
      }
      // DEBUG REPL-PAUSE 1|0 (tests; docs/MIGRATION_FAIL_CLOSED.md 14): this
      // node's replication senders ship nothing more until resumed, so a
      // test chooses exactly which records the standby lacks.
      if (debug_admin && (line == "DEBUG REPL-PAUSE 1" || line == "DEBUG REPL-PAUSE 0")) {
        Engine::debug_pause_replication(line.back() == '1');
        std::printf("debug: replication %s\n", line.back() == '1' ? "paused" : "resumed");
        std::fflush(stdout);
        reply = "OK";
        return true;
      }
      // DEBUG PROMOTE-HOLD 1|0 (tests): witnesses' PROMOTE requests are
      // refused, so a decided promotion stays unexecuted.
      if (debug_admin && (line == "DEBUG PROMOTE-HOLD 1" || line == "DEBUG PROMOTE-HOLD 0")) {
        promote_hold.store(line.back() == '1');
        reply = "OK";
        return true;
      }
      // DEBUG CATCHUP-STALL 1|0 (tests): every catch-up-from-disk reader
      // stalls in its WAL read until released.
      if (debug_admin && (line == "DEBUG CATCHUP-STALL 1" || line == "DEBUG CATCHUP-STALL 0")) {
        Engine::debug_stall_catchup_reads(line.back() == '1');
        reply = "OK";
        return true;
      }
      // DEBUG DROP-ANSWERS 1|0 (tests; docs/EXPERIMENTAL_BASELINE.md T-Q2):
      // sequenced requests still run, but their answers are discarded, as
      // if lost on the way back; the reply counts those dropped so far.
      if (debug_admin && (line == "DEBUG DROP-ANSWERS 1" || line == "DEBUG DROP-ANSWERS 0")) {
        net::NetServer::debug_drop_answers(line.back() == '1');
        std::printf("debug: answers %s\n", line.back() == '1' ? "dropped" : "sent");
        std::fflush(stdout);
        reply = "OK dropped=" + std::to_string(net::NetServer::debug_dropped());
        return true;
      }
      // DEBUG CKPT-HOLD commit|sync 1|0 (tests; docs/CHECKPOINT_FAILOVER.md):
      // checkpoints stop before their commit (every part written and
      // synced) or with their parts' final fdatasync completions held,
      // until released. The reply says whether a checkpoint waits at the
      // commit hold now.
      if (debug_admin && line.rfind("DEBUG CKPT-HOLD ", 0) == 0) {
        const bool on = line.back() == '1';
        if (line == "DEBUG CKPT-HOLD commit 1" || line == "DEBUG CKPT-HOLD commit 0") {
          Engine::debug_ckpt_hold_commit(on);
        } else if (line == "DEBUG CKPT-HOLD sync 1" || line == "DEBUG CKPT-HOLD sync 0") {
          Engine::debug_ckpt_hold_sync(on);
        } else if (line != "DEBUG CKPT-HOLD ?") {
          reply = "NO DEBUG CKPT-HOLD commit|sync 1|0, or ?";
          return true;
        }
        reply = std::string("OK at_commit=") + (Engine::debug_ckpt_commit_reached() ? "1" : "0");
        return true;
      }
      // DEBUG MOVE-STOP <phase> <unit> hold:MS|crash (tests;
      // docs/MIGRATION_STAGING.md 18): the next final stage chain here
      // holds, or the process exits, just before that unit of that phase
      // (admit, check, put, scan, drop, stage; reply: after STAGED is
      // durable, before the answer). Once.
      if (debug_admin && line.rfind("DEBUG MOVE-STOP ", 0) == 0) {
        char ph[16] = {}, how[32] = {};
        unsigned unit = 0, ms = 0;
        int phase = -1;
        if (std::sscanf(line.c_str() + 16, "%15s %u %31s", ph, &unit, how) == 3) {
          static const char* const names[] = {"admit", "check", "put", "scan", "drop", "stage", "reply"};
          for (int i = 0; i < 7; ++i) {
            if (std::strcmp(ph, names[i]) == 0) phase = i;
          }
        }
        const bool crash = std::strcmp(how, "crash") == 0;
        if (phase < 0 || (!crash && (std::sscanf(how, "hold:%u", &ms) != 1 || ms > 600000))) {
          reply = "NO DEBUG MOVE-STOP <admit|check|put|scan|drop|stage|reply> <unit> hold:MS|crash";
          return true;
        }
        eng.debug_stage_stop(phase, unit, crash, ms);
        std::printf("debug: move stop at %s unit %u %s\n", ph, unit, how);
        std::fflush(stdout);
        reply = "OK";
        return true;
      }
      return false;
    };
    h.heavy = [&](const std::string& line) -> std::string {
      if (line == "STATUS") {
        const u64 t_st = trace::enabled() ? trace::now_ns() : 0;
        Engine::ReplStatus st = eng.replication_status();
        if (trace::enabled()) {
          const u64 ms = (trace::now_ns() - t_st) / 1000000;
          if (ms >= 20) SNC_TRACE("admin_status_slow repl_status_ms=%llu", (unsigned long long)ms);
        }
        // Owned slots the map gives this group that fail the serving proof
        // (docs/MIGRATION_FAIL_CLOSED.md 13).
        u64 unproven = 0, waiting = 0;
        for (u16 s = 0; s < n_shards; ++s) {
          const ShardStats ss = eng.stats(s);
          unproven += ss.slots_unproven;
          waiting += ss.waiters_now;
        }
        const char role = role_now(true, st.role);
        const bool proven = st.role == 2 && st.proven == st.shards;
        const bool serving = role == 'p' || role == 'n';
        const char* achievable = cfg.data_dir.empty() ? "none" : !serving || st.wait ? "wait" : st.ha == st.shards ? "ha" : "local";
        const bool both = serving ? st.ha == st.shards : proven && st.live == st.shards;
        char b[448];
        std::snprintf(b, sizeof(b), "role=%c term=%llu uuid=%s shards=%u live=%u degraded=%u blocked=%u epoch=%llu leases=%llu-%llu unproven=%llu proven=%d "
                      "min_copies=%d achievable=%s writes_waiting=%llu reduced=%d",
                      role, (unsigned long long)st.term, uuid_hex.c_str(), st.shards, st.live,
                      st.degraded, st.blocked, (unsigned long long)eng.cluster().epoch,
                      (unsigned long long)lease_lo.load(), (unsigned long long)lease_hi.load(),
                      (unsigned long long)unproven, proven, min_copies, achievable,
                      (unsigned long long)waiting, min_copies == 2 && !both);
        return b;
      }
      if (line == "RESOURCES") {
        // Resource gauges, summed over shards (docs/EXPERIMENTAL_BASELINE.md
        // T-Q4): what grows while durability waits. Read-only.
        u64 heap = 0, waiters = 0, overflow = 0, emits = 0, held = 0, retained = 0, unacked = 0,
            undurable = 0;
        for (u16 s = 0; s < n_shards; ++s) {
          const ShardStats ss = eng.stats(s);
          heap += ss.heap_live_bytes;
          waiters += ss.waiters_now;
          overflow += ss.overflow_now;
          emits += ss.emits_in_flight;
          held += ss.emits_held_now;
          retained += ss.repl_retained_bytes;
          if (ss.repl_role == 1 && ss.wal_durable_lsn > ss.repl_acked_lsn) unacked += ss.wal_durable_lsn - ss.repl_acked_lsn;
          if (ss.wal_next_lsn > ss.wal_durable_lsn + 1) undurable += ss.wal_next_lsn - ss.wal_durable_lsn - 1;
        }
        long rss_kb = -1, hwm_kb = -1;
        if (FILE* f = std::fopen("/proc/self/status", "r")) {
          char l[256];
          while (std::fgets(l, sizeof(l), f)) {
            if (std::strncmp(l, "VmRSS:", 6) == 0) rss_kb = std::strtol(l + 6, nullptr, 10);
            if (std::strncmp(l, "VmHWM:", 6) == 0) hwm_kb = std::strtol(l + 6, nullptr, 10);
          }
          std::fclose(f);
        }
        const Engine::ReplStatus st = eng.replication_status();
        const ReplDiskGauges dg = repl_disk_gauges();
        char b[768];
        std::snprintf(b, sizeof(b),
                      "rss_kb=%ld hwm_kb=%ld heap_live=%llu waiters=%llu overflow=%llu emits_in_flight=%llu "
                      "emits_held=%llu repl_retained=%llu wal_unacked=%llu wal_undurable=%llu blocked=%u degraded=%u "
                      "disk_readers=%llu disk_queued=%llu disk_queued_hwm=%llu disk_started=%llu "
                      "disk_stopped_on_cancel=%llu ckpt_running=%u ckpts=%llu",
                      rss_kb, hwm_kb, (unsigned long long)heap, (unsigned long long)waiters,
                      (unsigned long long)overflow, (unsigned long long)emits, (unsigned long long)held,
                      (unsigned long long)retained, (unsigned long long)unacked, (unsigned long long)undurable,
                      st.blocked, st.degraded, (unsigned long long)dg.readers_live,
                      (unsigned long long)dg.queued_bytes, (unsigned long long)dg.queued_hwm,
                      (unsigned long long)dg.started, (unsigned long long)dg.stopped_on_cancel,
                      ckpt_running.load(), (unsigned long long)ckpt_done.load());
        return b;
      }
      if (line == "AUDIT" || line.rfind("AUDIT ", 0) == 0) return audit(eng, line.size() > 6 ? line.substr(6) : "", audit_dir);
      if (line == "PROMOTE" || line.rfind("PROMOTE ", 0) == 0) {
        if (!is_standby.load()) return "NO not a standby";
        if (witnesses.empty()) {
          if (line != "PROMOTE") return "NO unknown request";
          promote_req.store(eng.term() + 1);
          ::kill(::getpid(), SIGUSR1);
          return "OK";
        }
        // PROMOTE <term> <uuid> (a witness) or PROMOTE FORCE <term> (an
        // operator): docs/AFR_RESTART_YIELD_BUILD_PLAN.md S2, 4.1.
        std::istringstream in(line.substr(7));
        std::string a, b, extra;
        in >> a >> b >> extra;
        const bool force = a == "FORCE";
        const std::string& t_s = force ? b : a;
        if (t_s.empty() || t_s.size() > 20 || t_s.find_first_not_of("0123456789") != std::string::npos ||
            b.empty() || !extra.empty()) {
          return "NO PROMOTE <term> <uuid>, or PROMOTE FORCE <term>";
        }
        const u64 t = std::strtoull(t_s.c_str(), nullptr, 10);
        if (t > kMaxTerm || t != eng.term() + 1) return "NO term " + t_s + " is not this node's term + 1";
        if (!force && b != uuid_hex) return "NO another space";
        if (!force && promote_hold.load()) return "NO held (DEBUG PROMOTE-HOLD)";
        if (!force) {
          const Engine::ReplStatus st = eng.replication_status();
          if (st.role != 2 || st.proven != st.shards) {
            return "NO unproven: no primary of this term proved this standby in this process";
          }
        }
        promote_force.store(force);
        promote_req.store(t);
        ::kill(::getpid(), SIGUSR1);
        return "OK";
      }
      return "NO unknown request";
    };
    if (mover) {
      h.move = [&](int fd, std::string got, u64 deadline, bool strict, admin::Loop::Handlers::MoveDone done) {
        {
          std::lock_guard<std::mutex> g(move_mu);
          ++moving;
        }
        std::thread([&, fd, got = std::move(got), deadline, strict, done = std::move(done)]() mutable {
          const u64 t0 = trace::enabled() ? trace::now_ns() : 0;
          if (admin::finish_line(fd, got, deadline, strict)) {
            const u64 t1 = trace::enabled() ? trace::now_ns() : 0;
            SNC_TRACE("admin_move_in verb=%.24s bytes=%zu read_ms=%.1f", got.c_str() + 5, got.size(), (t1 - t0) / 1e6);
            const std::string out = mover->handle(got);
            const u64 t2 = trace::enabled() ? trace::now_ns() : 0;
            done(true, out);  // writes the reply; closes, or hands a kept connection back
            SNC_TRACE("admin_move_out verb=%.24s handle_ms=%.1f write_ms=%.1f reply=%.40s", got.c_str() + 5,
                      (t2 - t1) / 1e6, trace::enabled() ? (trace::now_ns() - t2) / 1e6 : 0.0, out.c_str());
          } else {
            SNC_TRACE("admin_read_fail move bytes=%zu", got.size());
            done(false, "");
          }
          std::lock_guard<std::mutex> g(move_mu);
          --moving;
          move_cv.notify_all();
        }).detach();
      };
    }
    // Opened only now, after Engine::start: no admin verb, HEALTH
    // included, is answered during recovery (CORE_CONTRACTS E6, E8).
    admin::KeepOptions keep;
    keep.on = admin_keep;
    admin_owner = std::make_unique<admin::Loop>(lfd, std::move(h), admin::kWriteMs, admin::kOutMax, keep);
    admin_loop.store(admin_owner.get());  // before any HEALTH: its counters
    admin_owner->start();
  }
  // granted: NOT READY is on record, so reads go on without the standby (see
  // the header). The primary then owes the witnesses a READY: until one is
  // confirmed they will not promote.
  // Sync readiness (docs/SYNC_READINESS.md): the witnesses record a new
  // primary (first learned, or promoted) as NOT READY, so a primary owes a
  // SYNCED from its start until its standby is proven in sync.
  bool granted = false, refused = false, owe_synced = true;
  // Causal order (docs/SYNC_READINESS.md 7): the version of the NOT READY
  // this process last had chosen (NOTREADY answered "OK v=N"); 0 when it
  // has none, at start and after a promotion. READY names it (after=N), so
  // the witnesses refuse a READY that a later NOT READY overtook.
  u64 ready_base = y1_v;
  // The highest NOT READY version answered to this process, never reset: a
  // NOTREADY answered with a version at or below it is not a grant (it may
  // be one an earlier READY already names).
  u64 max_not_ready = y1_v;
  if (y1_v != 0) {
    known_v = std::max(known_v, y1_v);
    not_ready_on_record.store(true);
    eng.set_alone(eng.term());
  }
  // The witnesses' record names this node primary at its term (AFR-R-59, ED-7).
  bool recorded = y1_v != 0, unrecorded_logged = false;
  const u64 start_term = eng.term();  // promoted later: a higher term
  bool too_old_logged = false;
  u64 refused_term = ~0ull;  // the PROMOTE term whose refusal was last logged
  // Asks the witnesses in turn; the first reply decides. A witness runs
  // Paxos among its peers before answering, so allow it time. A witness
  // that does not know the request (an older binary: no NOTREADY or
  // READY) is skipped: the next one may know it.
  auto ask_witness = [&](const std::string& req, std::string& reply) {
    const ha::Caller tag("ask_witness");
    for (const auto& [h, p] : witnesses) {
      const u64 t0 = trace::enabled() ? trace::now_ns() : 0;
      const bool ok = ha::ask(h, p, req, reply, 1500);
      SNC_TRACE("ask_witness port=%u req=%.24s ok=%d ms=%.1f reply=%.40s", p, req.c_str(), ok ? 1 : 0,
                trace::enabled() ? (trace::now_ns() - t0) / 1e6 : 0.0, reply.c_str());
      if (ok && reply.rfind("NO unknown request", 0) == 0) {
        if (!too_old_logged) {
          too_old_logged = true;
          std::printf("witness %s:%u does not know %s (an older binary): asking the next one; this group's "
                      "readiness is not protected until every witness is upgraded\n",
                      h.c_str(), p, req.substr(0, req.find(' ')).c_str());
        }
        continue;
      }
      if (ok) return true;
    }
    reply.clear();
    return false;
  };
  // NOTREADY: records NOT READY at a fresh version; true once chosen.
  // Pessimistic first: if the reply is lost, NOT READY may be on record
  // anyway, and later than a READY that names an older one: this process
  // owes READY again, on a new base.
  auto not_ready = [&](const std::string& tail, std::string& reply) {
    owe_synced = true;
    ready_base = 0;
    if (!ask_witness("NOTREADY" + tail + " after=" + std::to_string(known_v), reply)) return false;
    if (reply.rfind("NO ready since v=", 0) == 0) {
      // READY at a version this process was not answered (a lost reply):
      // this request is current, so ask again on that base.
      known_v = std::max<u64>(known_v, std::strtoull(reply.c_str() + 17, nullptr, 10));
      return false;
    }
    if (reply.rfind("OK v=", 0) != 0) return false;
    const u64 v = std::strtoull(reply.c_str() + 5, nullptr, 10);
    known_v = std::max(known_v, v);
    if (v <= max_not_ready) {
      std::printf("witness: NOTREADY answered with v=%llu, not above v=%llu; asking again\n",
                  (unsigned long long)v, (unsigned long long)max_not_ready);
      return false;
    }
    if (!recorded) {
      // NOT READY names the space and the term, not the node.
      std::string why;
      const std::optional<HaRecord> rec =
          read_record(witnesses, "SLOT " + uuid_hex + " " + admin_endpoint +
                                     (cfg.cluster.empty() ? "" : " " + std::to_string(cfg.group_id)), why, 1500);
      recorded = rec && rec->uuid == uuid_hex && rec->term == eng.term() && rec->primary == rec->slot;
      if (!recorded) {
        reply = rec ? "the record names another primary" : why;
        return false;
      }
    }
    max_not_ready = ready_base = v;
    eng.set_alone(eng.term());
    return true;
  };

  int sig = 0;
  // Wait for a signal, reporting and checkpointing on the way.
  start_tag.reset();
  {
    using clock = std::chrono::steady_clock;
    const auto t0 = clock::now();
    auto next_report = t0 + std::chrono::milliseconds(report_ms);
    auto next_ckpt = t0 + std::chrono::duration_cast<clock::duration>(
                              std::chrono::duration<double>(checkpoint_s));
    std::thread ckpt_thread;
    std::atomic<bool> ckpt_finished{false};
    CheckpointReport ckpt_report;
    clock::time_point ckpt_end;  // written by the checkpoint thread, read after join
    auto ckpt_join = [&] {
      ckpt_thread.join();
      std::printf("checkpoint: %llu objects in %.2fs, %llu WAL segments deleted\n",
                  (unsigned long long)ckpt_report.objects, ckpt_report.seconds,
                  (unsigned long long)ckpt_report.segments_deleted);
    };
    while (true) {
      main_tick.store(admin::mono_ns());
      auto now = clock::now();
      // At least every 100 ms, so HEALTH's main_ms means something.
      auto wake = now + std::chrono::milliseconds(100);
      if (report_ms > 0) wake = std::min(wake, next_report);
      // While a checkpoint runs, look for its end often (its report and
      // the next one's schedule); otherwise wake for the next one.
      if (ckpt_thread.joinable()) {
        wake = std::min(wake, now + std::chrono::milliseconds(20));
      } else if (checkpoint_s > 0) {
        wake = std::min(wake, next_ckpt);
      }
      if (!witnesses.empty()) wake = std::min(wake, now + std::chrono::milliseconds(50));
      auto ns = std::chrono::duration_cast<std::chrono::nanoseconds>(std::max(wake - now, clock::duration::zero())).count();
      timespec ts{static_cast<time_t>(ns / 1000000000), static_cast<long>(ns % 1000000000)};
      if ((sig = sigtimedwait(&set, nullptr, &ts)) == SIGUSR1) {
        u64 t = promote_req.exchange(0);
        if (cfg.standby && !witnesses.empty()) {
          // The guard where the promotion executes (S2): an accepted
          // request, this term + 1, proof (unless FORCE), and the record
          // naming this node's slot at that term.
          const bool force = promote_force.load();
          std::string why;
          if (t == 0) {
            why = "SIGUSR1 without an accepted PROMOTE request";
          } else if (t != eng.term() + 1) {
            why = "term " + std::to_string(t) + " is not this node's term + 1";
          } else if (const Engine::ReplStatus st = eng.replication_status();
                     !force && (st.role != 2 || st.proven != st.shards)) {
            why = "unproven: no primary of this term proved this standby in this process";
          } else {
            const std::string req = "SLOT " + uuid_hex + " " + admin_endpoint +
                                    (cfg.cluster.empty() ? "" : " " + std::to_string(cfg.group_id));
            const std::optional<HaRecord> rec = read_record(witnesses, req, why);
            if (rec && (rec->uuid != uuid_hex || rec->term != t || rec->primary != rec->slot)) {
              why = "the witnesses do not name this node primary at term " + std::to_string(t);
            }
          }
          if (!why.empty()) {
            if (refused_term != t) {
              refused_term = t;
              std::printf("promote refused: %s\n", why.c_str());
              std::fflush(stdout);
            }
            continue;
          }
          if (force) {
            std::printf("PROMOTE FORCE: promoting to term %llu without proof; acknowledged writes may be lost\n",
                        (unsigned long long)t);
          }
        }
        if (cfg.standby) {
          if (t == 0) t = eng.term() + 1;  // SIGUSR1 without witnesses names no term
          double s = 0;
          promoting.store(true);
          try {
            const ha::Caller::Adopt promote_tag("promote");
            s = eng.promote(t);
          } catch (const std::exception& e) {
            // Nothing changed (no placement read or no lease block): still
            // a standby; the witnesses ask again.
            promoting.store(false);
            std::printf("promote refused: %s\n", e.what());
            std::fflush(stdout);
            continue;
          }
          cfg.standby = false;
          recorded = true;  // checked above
          eng.set_recorded(eng.term());
          owe_synced = true;  // the promotion recorded NOT READY for the new term
          ready_base = 0;     // at a version this process does not know: NOTREADY first
          not_ready_on_record.store(true);
          lease_lo.store(eng.lease_block().first);
          lease_hi.store(eng.lease_block().second);
          is_standby.store(false);
          promoting.store(false);
          std::printf("promoted to primary: term %llu, in %.3fs\n",
                      (unsigned long long)eng.term(), s);
        }
        std::fflush(stdout);
        continue;
      }
      if (sig > 0) break;
      now = clock::now();
      if (!witnesses.empty() && !cfg.standby) {
        Engine::ReplStatus st = eng.replication_status();
        // Clustered, the witnesses keep one HA machine per group: say which.
        const std::string tail = " " + uuid_hex + " " + std::to_string(eng.term()) +
                                 (cfg.cluster.empty() ? "" : " " + std::to_string(cfg.group_id));
        const bool healthy = st.degraded == 0 && st.blocked == 0 && st.live == st.shards;
        std::string reply;
        if (!granted && st.blocked > 0) {
          if (not_ready(tail, reply)) {
            granted = true;
            refused = false;
            not_ready_on_record.store(true);
            std::printf("witness: NOT READY recorded; writes wait for the standby\n");
          } else if (reply.rfind("NO", 0) == 0 && !refused) {
            refused = true;
            std::printf("witness: refused (%s); durable writes wait\n", reply.c_str());
          }
          if (reply.rfind("NO term", 0) == 0 && !eng.fenced()) {
            eng.withdraw();  // replaced: leave the data plane (docs/CLUSTER.md)
            std::printf("witness: this primary's term was replaced; withdrawn\n");
          }
        } else if (granted && healthy) {
          granted = false;
          owe_synced = true;
        }
        // NOT READY to record (docs/SYNC_READINESS.md 4): the standby came
        // back without records it had acknowledged, or a seed is asked for
        // while READY may be on record.
        // At start, this process does not know what is on record (a READY
        // from before a restart, or from an older witness), nor what its
        // standby acknowledged before: it records NOT READY once first.
        // READY needs a causal base: with none (at start, after a
        // promotion, after a refused READY) NOT READY is recorded first.
        const bool regressed = st.regressed > 0 && !not_ready_on_record.load();
        const bool seed = seed_wanted.load() && !not_ready_on_record.load();
        const bool no_base = owe_synced && ready_base == 0;
        if (!granted && (regressed || seed || no_base)) {
          if (not_ready(tail, reply)) {
            not_ready_on_record.store(true);
            seed_wanted.store(false);
            owe_synced = true;
            std::printf("witness: recorded NOT READY (%s) at v=%llu\n",
                        regressed ? "the standby lost acknowledged records"
                        : seed    ? "a seed is asked for"
                        : eng.term() == start_term ? "this primary started"
                                                   : "this primary was promoted",
                        (unsigned long long)ready_base);
            std::fflush(stdout);  // ordered with the seed's stderr lines (tests read both)
          } else if (reply.rfind("NO term", 0) == 0 && !eng.fenced()) {
            eng.withdraw();
            std::printf("witness: this primary's term was replaced; withdrawn\n");
          } else if (!recorded && !unrecorded_logged) {
            unrecorded_logged = true;
            std::printf("witness: this primary is not on record yet (%s); no client is answered until it is\n",
                        reply.empty() ? "no answer" : reply.c_str());
          }
        } else if (seed_wanted.load() && not_ready_on_record.load()) {
          seed_wanted.store(false);
        }
        // READY only once every shard's current link has proven its
        // standby holds every durable record (st.ready, docs/SYNC_READINESS.md 3).
        // The shards are read again first, so the proof is read after the
        // NOT READY it names (section 7), which may have been asked just above.
        const bool can_ready = owe_synced && !granted && ready_base != 0;
        if (can_ready && healthy && st.ready == st.shards && st.regressed == 0) {
          st = eng.replication_status();
        }
        if (can_ready && st.degraded == 0 && st.blocked == 0 && st.live == st.shards &&
            st.ready == st.shards && st.regressed == 0) {
          // Pessimistic before asking: if the reply is lost the witnesses
          // may hold READY, so a seed or a regression must record NOT READY
          // again first.
          not_ready_on_record.store(false);
          eng.clear_alone();
          if (ask_witness("READY" + tail + " after=" + std::to_string(ready_base), reply) &&
              reply.rfind("OK v=", 0) == 0 && std::strtoull(reply.c_str() + 5, nullptr, 10) > ready_base) {
            known_v = std::max<u64>(known_v, std::strtoull(reply.c_str() + 5, nullptr, 10));
            owe_synced = false;
            std::printf("witness: standby back in sync (READY after v=%llu)\n", (unsigned long long)ready_base);
            std::fflush(stdout);
          } else if (reply.rfind("NO not ready since", 0) == 0) {
            // A NOT READY was chosen after ours (a lost reply, or another
            // request): record a new one, then prove the standby again.
            std::printf("witness: READY after v=%llu refused (%s); NOT READY again first\n",
                        (unsigned long long)ready_base, reply.c_str());
            ready_base = 0;
          } else if (reply.rfind("NO term", 0) == 0) {
            owe_synced = false;  // replaced: this node is no longer the primary
            eng.withdraw();
          }
        }
      }
      // A periodic checkpoint runs on its own thread, so this loop keeps
      // talking to the witnesses while it runs (docs/CHECKPOINT_FAILOVER.md):
      // a standby lost mid-checkpoint is granted away at once, not when the
      // checkpoint ends. One at a time; the next is scheduled from the end
      // of the last, as before. Engine::checkpoint and Engine::promote
      // still exclude each other (control_mu_).
      if (ckpt_thread.joinable() && ckpt_finished.load()) {
        ckpt_join();
        next_ckpt = ckpt_end + std::chrono::duration_cast<clock::duration>(
                                       std::chrono::duration<double>(checkpoint_s));
      }
      if (checkpoint_s > 0 && now >= next_ckpt && !cfg.data_dir.empty() && !ckpt_thread.joinable()) {
        ckpt_running.store(1);
        ckpt_finished.store(false);
        ckpt_thread = std::thread([&] {
          ckpt_report = eng.checkpoint();
          ckpt_end = clock::now();
          // RESOURCES sees the checkpoint end when it ends, not when this
          // loop next looks.
          ckpt_running.store(0);
          ckpt_done.fetch_add(1);
          ckpt_finished.store(true);
        });
      }
      if (report_ms > 0 && now >= next_report) {
        next_report += std::chrono::milliseconds(report_ms);
        u64 lag = 0, disk = 0, records = 0, bytes = 0;
        bool live = true, lost = false;
        for (u16 s = 0; s < cfg.runtime.n_shards; ++s) {
          ShardStats ss = eng.stats(s);
          if (ss.wal_durable_lsn > ss.repl_acked_lsn) lag += ss.wal_durable_lsn - ss.repl_acked_lsn;
          disk += ss.repl_disk_bytes;
          bytes += ss.repl_bytes;
          records += ss.repl_records;
          live &= ss.repl_live;
          lost |= ss.repl_lost;
        }
        double t = std::chrono::duration<double>(now - t0).count();
        if (cfg.standby) {
          std::printf("report t=%.2f standby live=%d records=%llu\n", t, live,
                      (unsigned long long)records);
        } else {
          std::printf("report t=%.2f live=%d lost=%d lag=%llu shipped_mib=%.1f from_disk_mib=%.1f\n",
                      t, live, lost, (unsigned long long)lag, bytes / 1048576.0, disk / 1048576.0);
        }
      }
      std::fflush(stdout);
    }
    // A checkpoint still running ends first, as when the loop ran it.
    if (ckpt_thread.joinable()) {
      ckpt_join();
      std::fflush(stdout);
    }
  }
  // Stop the admin side before the engine: no shard task is submitted
  // once eng.stop() begins.
  if (admin_owner) admin_owner->stop();
  sampler_stop.store(true);
  if (sampler.joinable()) sampler.join();
  {
    std::unique_lock<std::mutex> g(move_mu);
    move_cv.wait(g, [&] { return moving == 0; });
  }
  eng.stop();

  u64 req = 0, fwd = 0, recvs = 0, sends = 0, frames = 0, ring = 0;
  for (u16 s = 0; s < cfg.runtime.n_shards; ++s) {
    const net::NetServer::Stats st = server ? server->stats(s) : net::NetServer::Stats{};
    ShardStats ss = eng.stats(s);
    std::printf("shard %u: requests %llu forwarded %.1f%% ops_local %llu ops_remote %llu served %llu "
                "index parts %llu held %llu\n",
                s, (unsigned long long)st.requests,
                100.0 * st.forwarded / std::max<u64>(1, st.requests),
                (unsigned long long)ss.ops_local, (unsigned long long)ss.ops_remote,
                (unsigned long long)ss.ops_served, (unsigned long long)ss.index_parts,
                (unsigned long long)ss.index_parts_held);
    req += st.requests;
    fwd += st.forwarded;
    recvs += st.conn.recv_calls;
    sends += st.conn.send_calls;
    frames += st.conn.frames_in;
    for (u16 d = 0; d < cfg.runtime.n_shards; ++d) ring += eng.runtime_view().ring_stats(s, d).msgs;
  }
  for (u16 s = 0; s < cfg.runtime.n_shards; ++s) {
    ShardStats ss = eng.stats(s);
    if (ss.repl_role == 1) {
      std::printf("shard %u: replication primary, %s%s%s, acked LSN %llu, %.1f MiB shipped, "
                  "%llu connects\n", s, ss.repl_live ? "live" : "down",
                  ss.repl_degraded ? ", degraded" : "", ss.repl_lost ? ", LOST" : "",
                  (unsigned long long)ss.repl_acked_lsn, ss.repl_bytes / 1048576.0,
                  (unsigned long long)ss.repl_connects);
    } else if (ss.repl_role == 2) {
      std::printf("shard %u: standby, %llu records applied, %llu connects\n", s,
                  (unsigned long long)ss.repl_records, (unsigned long long)ss.repl_connects);
    }
  }
  std::printf("total: requests %llu forwarded %.1f%% frames/recv %.1f frames/send %.1f "
              "ring msgs/request %.2f\n",
              (unsigned long long)req, 100.0 * fwd / std::max<u64>(1, req),
              double(frames) / std::max<u64>(1, recvs), double(frames) / std::max<u64>(1, sends),
              double(ring) / std::max<u64>(1, req));
  return 0;
}
