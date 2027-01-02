// snc_witness: decides when a standby is promoted (docs/REPLICATION.md,
// "Automatic failover"). It polls two nodes' admin ports: --primary and
// --standby name them as they start; the roles then follow the promotions.
// If the current primary has not answered for --failover-ms and the other
// node is its standby (same space and term), it promotes that standby,
// only from READY: the primary of the current term has proven with READY
// that its standby holds every acknowledged write (docs/SYNC_READINESS.md).
// A primary first learned, or just promoted, is NOT READY until then, and
// so is one let continue without its standby (DEGRADE, NOTREADY).
// Causal order (docs/SYNC_READINESS.md 7): every NOT READY is chosen at a
// fresh version, which NOTREADY answers ("OK v=N"); READY names the
// version its proof follows ("after=N") and is chosen only on that very
// state, so a READY delayed past a later NOT READY is refused. SYNCED
// (older primaries) names none and is refused. A sync primary
// started with --witness asks before continuing without its standby; a
// primary whose term was replaced is refused.
//
// Re-armed after each failover: the old primary, restarted as a standby of
// the new one (seeded from it), is promoted in turn if the new primary
// fails once it has proven the standby back in sync. Until then the
// witnesses do not promote: the group is unavailable rather than wrong.
//
// Replicated (--peers): N witnesses (3 or 5) keep one decision state, and
// every change to it (learning the primary, a NOT READY, the
// standby back in sync, a promotion) is chosen by single-decree Paxos among
// them, one Paxos instance per state version. A change needs a majority, so
// a NOT READY and a promotion can never both be chosen against the same state,
// and any minority of witnesses may be down. Any witness serves the
// primary's requests and may propose the promotion; whichever witnesses
// learn it promote the standby (PROMOTE is idempotent).
//
// Each witness records its state in --state, written and synced before any
// reply that depends on it.
//
// The same witnesses also hold the cluster's placement map
// (docs/CONTROL_PLANE.md): a second, independent state machine on the same
// Paxos library (paxos.h), written once by `snc_ctl init` and read by
// nodes at start (PLACEMENT INIT / GET). A failover never touches it.
// Without --primary and --standby a witness serves placement only.
//
// Several groups (docs/CONTROL_PLANE.md section 10): --group
// G=PRIMARY:ADMIN,STANDBY:ADMIN, repeated, watches each group's pair on its
// own machine, "ha/G", with its own versions and terms (--primary and
// --standby are group 0). A failover in one group never changes another
// group's machine, nor placement. A primary names its group in DEGRADE and
// SYNCED (else the group whose space it is). The same witnesses also hand
// out cluster-wide mint lease blocks (the `leases` machine).
//
// Liveness (docs/HEALTH_DECOUPLING.md): the witness polls each node with
// HEALTH, which a node answers without waiting on its shard threads, so a
// long shard task no longer reads as silence. A node that does not know
// HEALTH (any reply not starting "role=") is polled with STATUS, and HEALTH
// is tried again every 10 s. --health-verb status polls STATUS only (the
// behavior before HEALTH; rollback). The protection against false
// failovers holds only when EVERY witness of a group polls HEALTH: each
// witness decides alone that a primary is silent and proposes the
// promotion. Shard stall reported by HEALTH (stall_ms) is diagnostic and
// drives no decision here (review of PR #36, option B): a live process
// whose shard is stuck is not failed over. Promotion eligibility is
// unchanged: the standby is still checked with STATUS before a promotion
// is proposed, so it must still answer from every shard within --poll-ms.
//
// Usage: snc_witness --port P [--primary [NAME@]HOST:ADMIN --standby [NAME@]HOST:ADMIN]
//                    [--group G=[NAME@]HOST:ADMIN,[NAME@]HOST:ADMIN ...]
//                    --state FILE [--failover-ms N] [--poll-ms N]
//                    [--health-verb health|status]
//                    [--id I --peers HOST:PORT,HOST:PORT,...] [--new-state 1]
//                    [--debug 1] [--tls-dir DIR --cluster-name NAME]
// --peers lists every witness, this one included at index --id.
// --tls-dir (docs/PORT_AUTHENTICATION_DESIGN.md): every connection is
// mutual TLS; --peers entries are NAME@HOST:PORT, NAME each witness's
// member name, and a reply counts only from the name its entry gives.
// Paxos acceptor messages are taken from members only. Watched nodes
// (--primary, --standby, --group) are NAME@HOST:ADMIN, NAME the node's
// member name. Without --tls-dir everything is loopback only.
// --new-state 1: this witness's first start (the state file must not
// exist); without it the state file must exist (docs/PAXOS_BALLOTS.md).
// --debug 1 (tests only) adds DEBUG requests; --debug-clock-offset-ms N
// (with it) shifts the clock ballots are taken from (docs/PAXOS_BALLOTS.md).
#include <arpa/inet.h>
#include <fcntl.h>
#include <ifaddrs.h>
#include <netdb.h>
#include <netinet/in.h>
#include <signal.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include <algorithm>
#include <cctype>
#include <cerrno>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <map>
#include <mutex>
#include <random>
#include <sstream>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "ha.h"
#include "snc/trace.h"
#include "snc/wal_format.h"
#include "paxos.h"

using namespace snc;

namespace {

using u64 = unsigned long long;

// The decision state. Version n is the value chosen by the n-th Paxos
// instance; version 0 is the empty state every witness starts from.
struct State {
  u64 version = 0;
  std::string uuid;  // the space; empty until learned
  u64 term = 0;      // the current primary's term
  // NOT READY (docs/SYNC_READINESS.md): the primary may run without the
  // standby, or has not yet proven it in sync (first learned, or just
  // promoted). The witnesses promote only from false (READY), which only a
  // READY of the current term, naming the NOT READY it follows, records
  // (docs/SYNC_READINESS.md 7).
  bool degraded = false;
  unsigned primary = 0;   // which node (0: --primary, 1: --standby) holds `term`

  std::string str() const {
    std::ostringstream o;
    o << version << ' ' << (uuid.empty() ? "-" : uuid) << ' ' << term << ' ' << degraded << ' '
      << primary;
    return o.str();
  }
  bool parse(std::istream& in) {
    if (!(in >> version >> uuid >> term >> degraded >> primary) || primary > 1) return false;
    if (uuid == "-") uuid.clear();
    return true;
  }
  bool same_decision(const State& o) const {
    return uuid == o.uuid && term == o.term && degraded == o.degraded && primary == o.primary;
  }
};

// This process's member of the witnesses' consensus (tools/paxos.h). Two
// independent machines run on it: "ha/0", the pair's decision state
// (State above), and "placement", the cluster's placement map
// (docs/CONTROL_PLANE.md), which the witnesses store but do not interpret.
paxos::Node px;
// One HA machine per replication group watched: "ha/<group>".
std::string ha_machine(unsigned group) { return "ha/" + std::to_string(group); }
const std::string kPlacement = "placement";

State to_state(const paxos::Value& v) {
  State s;
  if (!v.body.empty()) {
    std::istringstream in(std::to_string(v.version) + " " + v.body);
    s.parse(in);
  }
  s.version = v.version;
  return s;
}

std::string body_of(const State& s) {
  const std::string full = s.str();
  return full.substr(full.find(' ') + 1);
}

State chosen_state(unsigned group) { return to_state(px.chosen(ha_machine(group))); }

// Changes the pair's state with `change`, which returns "" and sets the
// wanted state, or returns why the change is refused. "OK" once the wanted
// decision is chosen (or already holds), "NO <why>" otherwise.
template <class F>
std::string propose(unsigned group, F change, u64* version = nullptr, bool fresh = false) {
  return px.propose(
      ha_machine(group),
      [&](const paxos::Value& base, std::string& want_body) -> std::string {
        const State b = to_state(base);
        State w = b;
        std::string why = change(b, w);
        if (why.empty()) want_body = body_of(w);
        return why;
      },
      [](const std::string& a, const std::string& b) {
        return to_state({1, a}).same_decision(to_state({1, b}));
      },
      // 3 s, as placement: with a witness that accepts connections but
      // does not answer (stopped), each round takes about 1.2 s, and a NOT
      // READY that adopts a value needs two (SYNC_READINESS 7.2).
      3000, version, fresh);
}

// Placement requests (snc_ctl, nodes):
//   PLACEMENT GET          -> MAP <body> | NONE | NO <why>   (a majority read: may be behind)
//   PLACEMENT SYNC [MOVE]  -> STATE <version> <body>         (linearizable, docs/MIGRATION.md; MOVE: a slot move asks)
//   PLACEMENT INIT <body>  -> OK | NO <why>   (only once; the same body again is OK)
//   PLACEMENT CAS V <body> -> OK | NO version <current> | NO <why>
//       the body becomes version V+1 if V is the latest (slot moves; the
//       body is opaque here, its rules are the mover's)
std::string placement(std::istream& in) {
  std::string what;
  in >> what;
  if (what == "GET") {
    paxos::Value v;
    if (!px.read_latest(kPlacement, v)) return "NO no quorum";
    return v.body.empty() ? "NONE" : "MAP " + v.body;
  }
  if (what == "SYNC") {
    // "SYNC MOVE": a slot move's read, whose rounds use kept connections.
    std::string from;
    in >> from;
    paxos::Value v;
    if (!px.read_linear(kPlacement, v, 3000, from == "MOVE")) return "NO no quorum";
    return "STATE " + v.str();
  }
  if (what == "CAS") {
    u64 at = 0;
    std::string body;
    if (!(in >> at)) return "NO bad request";
    std::getline(in, body);
    const auto b = body.find_first_not_of(' ');
    body = b == std::string::npos ? "" : body.substr(b);
    if (body.empty() || at == 0) return "NO bad request";
    return px.propose(
        kPlacement,
        [&](const paxos::Value& base, std::string& want) -> std::string {
          if (base.version != at) return "version " + std::to_string(base.version);
          want = body;
          return "";
        },
        [](const std::string& a, const std::string& b) { return a == b; }, 3000);
  }
  if (what == "INIT") {
    std::string body;
    std::getline(in, body);
    const auto b = body.find_first_not_of(' ');
    body = b == std::string::npos ? "" : body.substr(b);
    if (body.empty()) return "NO bad request";
    return px.propose(
        kPlacement,
        [&](const paxos::Value& base, std::string& want) -> std::string {
          if (!base.body.empty() && base.body != body) return "already initialised";
          want = body;
          return "";
        },
        [](const std::string& a, const std::string& b) { return a == b; }, 3000);
  }
  return "NO bad request";
}

// Mint leases (docs/CONTROL_PLANE.md section 11), a third machine: its
// body is "next N id X", N the first lease never handed out, X the
// authority's permanent identity, chosen with its first round (a state
// from before identities gets one at its next round: the same lineage,
// named; docs/AFR_LEASE_REUSE.md 7.7). Blocks start at 2^32, above any
// lease a space minted from its own counter before blocks.
//   LEASES TAKE COUNT  -> BLOCK LO HI ID | NO <why>
//   LEASES ID          -> ID X | NO <why>
const std::string kLeases = "leases";
constexpr u64 kLeaseLimit = (u64{1} << 56) - 1;

std::string leases(std::istream& in) {
  std::string what;
  u64 count = 0;
  if (!(in >> what) || (what == "TAKE" && (!(in >> count) || count == 0 || count > (u64{1} << 32))) ||
      (what != "TAKE" && what != "ID")) {
    return "NO bad request";
  }
  u64 lo = 0, id = 0;
  thread_local std::mt19937_64 rng(std::random_device{}());
  const std::string tag = std::to_string(rng());
  const u64 fresh_id = rng() | 1;
  const std::string r = px.propose(
      kLeases,
      [&](const paxos::Value& base, std::string& want) -> std::string {
        lo = kFirstBlockLease;
        id = 0;
        if (!base.body.empty() && std::sscanf(base.body.c_str(), "next %llu id %llx", &lo, &id) < 1) return "bad state";
        if (id == 0) id = fresh_id;
        if (lo + count > kLeaseLimit) return "lease space exhausted";
        // Tagged, so two proposals of the same next value from the same
        // base never both count as chosen: each must win its own instance.
        char idx[17];
        std::snprintf(idx, sizeof(idx), "%016llx", (unsigned long long)id);
        want = "next " + std::to_string(lo + count) + " id " + idx + " by " + tag;
        return "";
      },
      [](const std::string& a, const std::string& b) { return a == b; }, 3000);
  if (r != "OK") return r;
  char idx[17];
  std::snprintf(idx, sizeof(idx), "%016llx", (unsigned long long)id);
  if (what == "ID") return std::string("ID ") + idx;
  return "BLOCK " + std::to_string(lo) + " " + std::to_string(lo + count) + " " + idx;
}

std::map<std::string, std::string> fields(const std::string& line) {
  std::map<std::string, std::string> m;
  std::istringstream in(line);
  std::string kv;
  while (in >> kv) {
    auto eq = kv.find('=');
    if (eq != std::string::npos) m[kv.substr(0, eq)] = kv.substr(eq + 1);
  }
  return m;
}

double secs(std::chrono::steady_clock::time_point a, std::chrono::steady_clock::time_point b) {
  return std::chrono::duration<double>(b - a).count();
}

const auto t0 = std::chrono::steady_clock::now();

// One request on an accepted connection.
std::vector<unsigned> watched_groups;  // set before any request is served
struct Pair;
std::map<unsigned, Pair>& pair_of();  // by group, set with watched_groups
std::string slot(std::istream& in);

// --debug 1 (tests only, docs/SYNC_READINESS.md 7): DEBUG HOLD makes every
// readiness request (SYNCED, READY) that arrives wait, before its
// proposal, until DEBUG RELEASE: the deterministic form of a request
// delayed in this witness's proposal queue. DEBUG HELD reports how many
// wait now and how many have waited. DEBUG STALL-PROMISE MS N holds the
// next N promises MS after they are durable, before the reply (R5 tests).
// DEBUG PROMOTE-GATE 1|0 (AFR-R-56 T6) holds a promotion between the
// standby's STATUS sample and the proposal.
bool g_debug = false;
std::mutex hold_mu;
std::condition_variable hold_cv;
bool hold_on = false, gate_on = false;
unsigned held_now = 0, held_total = 0;

void hold_if_asked() {
  if (!g_debug) return;
  std::unique_lock<std::mutex> g(hold_mu);
  if (!hold_on) return;
  ++held_now;
  ++held_total;
  hold_cv.wait(g, [] { return !hold_on; });
  --held_now;
}

// The IPv4 address a peer's host names (the witnesses speak IPv4).
bool resolve_ipv4(const std::string& host, in_addr& out) {
  addrinfo hints{}, *res = nullptr;
  hints.ai_family = AF_INET;
  hints.ai_socktype = SOCK_STREAM;
  if (::getaddrinfo(host.c_str(), nullptr, &hints, &res) != 0 || res == nullptr) return false;
  out = reinterpret_cast<sockaddr_in*>(res->ai_addr)->sin_addr;
  ::freeaddrinfo(res);
  return true;
}
// Whether a connection to the address reaches this machine: loopback
// (127/8), 0.0.0.0, or an address on one of its interfaces. Interfaces
// are listed, not test-bound: with net.ipv4.ip_nonlocal_bind=1 any
// address binds.
bool is_local_ipv4(const in_addr& ip) {
  const uint32_t h = ntohl(ip.s_addr);
  if ((h >> 24) == 127 || h == 0) return true;
  ifaddrs* list = nullptr;
  if (::getifaddrs(&list) != 0) return false;
  bool found = false;
  for (ifaddrs* i = list; i != nullptr && !found; i = i->ifa_next) {
    if (i->ifa_addr != nullptr && i->ifa_addr->sa_family == AF_INET)
      found = reinterpret_cast<sockaddr_in*>(i->ifa_addr)->sin_addr.s_addr == ip.s_addr;
  }
  ::freeifaddrs(list);
  return found;
}

std::string debug_verb(std::istream& in) {
  if (!g_debug) return "NO unknown request";
  std::string what;
  in >> what;
  std::lock_guard<std::mutex> g(hold_mu);
  if (what == "HOLD") {
    hold_on = true;
    held_total = 0;
    return "OK";
  }
  if (what == "RELEASE") {
    hold_on = false;
    hold_cv.notify_all();
    return "OK released " + std::to_string(held_now);
  }
  if (what == "PROMOTE-GATE") {
    int on = 0;
    if (!(in >> on)) return "NO bad request";
    gate_on = on != 0;
    hold_cv.notify_all();
    return "OK";
  }
  if (what == "HELD") return "HELD " + std::to_string(held_now) + " " + std::to_string(held_total);
  if (what == "STALL-PROMISE") {
    int ms = 0, n = 0;
    if (!(in >> ms >> n)) return "NO bad request";
    px.debug_stall_ms.store(ms);
    px.debug_stalls.store(n);
    return "OK";
  }
  if (what == "SKIP-COMMIT") {
    int n = 0;
    in >> n;
    px.debug_skip_commits.store(n);
    return "OK";
  }
  // F8 characterization (docs/PAXOS_BALLOTS.md).
  if (what == "CLOCK-OFFSET-MS") {
    long long ms = 0;
    if (!(in >> ms)) return "NO bad request";
    px.debug_clock_offset_ms.store(ms);
    return "OK";
  }
  if (what == "SET-COUNTER") {
    paxos::u64 c = 0;
    if (!(in >> c)) return "NO bad request";
    px.debug_set_counter(c);
    return "OK";
  }
  if (what == "FAIL-PERSIST") {
    // FAIL-PERSIST STEP [SKIP]: the save after SKIP more fails at STEP.
    static const char* steps[] = {"tmp-open", "tmp-write", "tmp-fsync", "rename", "dir-open", "dir-fsync"};
    std::string step;
    int skip = 0;
    if (!(in >> step)) return "NO bad request";
    in >> skip;
    for (int i = 0; i < 6; ++i) {
      if (step == steps[i]) {
        px.debug_fail_skip.store(skip);
        px.debug_fail_step.store(i + 1);
        return "OK";
      }
    }
    return "NO bad request";
  }
  if (what == "NEXT-BALLOT") return "BALLOT " + std::to_string(px.debug_next_ballot());
  if (what == "PROPOSE") {
    // PROPOSE debug/NAME BODY: choose BODY in a test machine (never a real
    // one); answers with the version and every ballot used on the wire.
    std::string m, body;
    if (!(in >> m >> body) || m.rfind("debug/", 0) != 0) return "NO bad request";
    paxos::u64 v = 0;
    px.debug_take_ballots();
    px.debug_record.store(true);
    std::string r = px.propose(
        m, [&](const paxos::Value&, std::string& want) { want = body; return std::string(); },
        [](const std::string& a, const std::string& b) { return a == b; }, 3000, &v);
    px.debug_record.store(false);
    std::string bs;
    for (paxos::u64 b : px.debug_take_ballots()) bs += (bs.empty() ? "" : ",") + std::to_string(b);
    if (r == "OK") r += " v=" + std::to_string(v);
    return r + " ballots=" + bs;
  }
  return "NO bad request";
}

// One request's reply; false: close without one.
bool answer(const std::string& line, unsigned role, std::string& reply) {
  reply = "NO bad request";
  {
    std::istringstream in(line);
    std::string verb;
    in >> verb;
    // Acceptor messages: members only (5.3). Gated on the verb dispatch uses.
    if (tls::on() && role != tls::MEMBER && (verb == "PREPARE" || verb == "ACCEPT" || verb == "COMMIT")) return false;
    const ha::Caller tag(::snc::trace::enabled() ? "serve " + ha::verb_of(line) : std::string());  // labels this request's own asks
    if (verb == "DEGRADE" || verb == "NOTREADY" || verb == "SYNCED" || verb == "READY") {
      // VERB uuid term [group] [after=N] (docs/SYNC_READINESS.md 7).
      std::string uuid, tok;
      u64 term = 0, after = 0;
      long long g = -1;
      bool has_after = false, bad = false;
      // A whole unsigned number, or false.
      auto number = [](const std::string& t, u64& out) {
        if (t.empty() || !std::isdigit(static_cast<unsigned char>(t[0]))) return false;
        char* end = nullptr;
        errno = 0;
        out = std::strtoull(t.c_str(), &end, 10);
        return errno == 0 && end && *end == '\0';
      };
      if (!(in >> uuid >> tok) || !number(tok, term)) bad = true;
      while (!bad && in >> tok) {
        u64 n = 0;
        if (tok.rfind("after=", 0) == 0 && !has_after && number(tok.substr(6), n)) {
          has_after = true;
          after = n;
        } else if (g < 0 && number(tok, n) && n < (u64{1} << 31)) {
          g = static_cast<long long>(n);
        } else {
          bad = true;
        }
      }
      // The group: given (a clustered node says which), or the one whose
      // space this is, or group 0 (a lone pair).
      if (g < 0) {
        g = 0;
        for (unsigned w : watched_groups) {
          if (chosen_state(w).uuid == uuid) g = w;
        }
      }
      const unsigned group = static_cast<unsigned>(g);
      // NOT READY (DEGRADE, NOTREADY) always chooses a fresh version: any
      // READY computed from an older one can then never be chosen.
      const bool d = verb == "DEGRADE" || verb == "NOTREADY";
      // DEGRADE and NOTREADY name the version their node was last answered
      // (AFR-R-56 S3, 3.1): one without it may be a delayed request.
      if (bad || ((verb == "READY" || d) && !has_after)) {
        reply = "NO bad request";
      } else if (std::find(watched_groups.begin(), watched_groups.end(), group) == watched_groups.end()) {
        reply = "NO group " + std::to_string(group) + " is not watched here";
      } else {
        if (!d) hold_if_asked();
        u64 v = 0;
        paxos::Value latest;
        // The base must be the latest chosen value, not the newest this
        // witness or a majority has learned: a NOT READY accepted by a
        // majority but announced to nobody (a lost COMMIT) is finished
        // first, else READY could read an older READY and answer OK while
        // NOT READY is chosen. If that read fails, READY is not answered.
        if (verb == "READY" && !px.read_linear(ha_machine(group), latest)) {
          reply = "NO no quorum";
        } else {
          reply = propose(
              group,
              [&](const State& base, State& want) -> std::string {
                // Not before the primary is learned: learning records which
                // node is primary (and NOT READY); a grant or READY first
                // would leave that unset. The primary asks again.
                if (base.uuid.empty()) return "not learned yet";
                if (uuid != base.uuid) return "another space";
                if (term != base.term) {
                  return "term " + std::to_string(term) + " was replaced by " + std::to_string(base.term);
                }
                if (verb == "SYNCED") {
                  // It names no causal base, so a delayed one could restore
                  // READY over a later NOT READY (an older primary binary).
                  return "SYNCED has no causal base: READY uuid term [group] after=N is required";
                }
                if (d && !base.degraded && base.version > after) {
                  // READY was chosen after this request's base: it is stale.
                  return "ready since v=" + std::to_string(base.version);
                }
                if (verb == "READY" && base.version < after) {
                  // Not yet learned here (the linear read failed): ask again.
                  return "behind v=" + std::to_string(base.version);
                }
                if (verb == "READY" && base.degraded && base.version != after) {
                  // A NOT READY was chosen after the primary's base N: its
                  // proof does not cover what was acknowledged since.
                  return "not ready since v=" + std::to_string(base.version);
                }
                // READY on a READY state: nothing to choose (want == base).
                want.uuid = uuid;
                want.degraded = d;
                return "";
              },
              &v, d);
          if (reply == "OK" && verb != "DEGRADE") reply += " v=" + std::to_string(v);
        }
      }
      std::printf("t=%.2f group %u %s: primary term %llu %s: %s\n",
                  secs(t0, std::chrono::steady_clock::now()), group, verb.c_str(), term,
                  d ? (verb == "DEGRADE" ? "continues without its standby" : "NOT READY")
                    : (verb == "READY" ? "READY after=" + std::to_string(after) : "SYNCED (no causal base)").c_str(),
                  reply.c_str());
      std::fflush(stdout);
    } else if (verb == "SLOT") {
      reply = slot(in);
    } else if (verb == "DEBUG") {
      reply = debug_verb(in);
    } else if (verb == "PLACEMENT") {
      reply = placement(in);
    } else if (verb == "LEASES") {
      reply = leases(in);
    } else if (verb == "HEALTH") {
      reply = "OK cert_days=" + std::to_string(tls::cert_days());
    } else if (!px.handle(verb, in, reply)) {
      reply = "NO unknown request";
    }
  }
  return true;
}

// Kept connections in TLS mode (docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md,
// as the admin port's, docs/CONTROL_CONNECTIONS_DESIGN.md 4.1): "KEEP 1" from
// a member is answered "OK keep"; then one "K <seq> <line>" at a time, each
// answered "<seq> <reply>". At most kKeptPerPeer per address; closed when
// idle kKeepIdleMs, at the age cap, when the peer's chain is no longer
// valid, or on a malformed request.
constexpr int kKeepIdleMs = 30000;
constexpr int kKeptPerPeer = 8;
std::mutex kept_mu;
std::map<uint32_t, int> kept_from;

void serve_kept(int fd, unsigned role, uint32_t addr) {
  const auto until = ha::keep_until(fd);
  {
    std::lock_guard<std::mutex> g(kept_mu);
    if (kept_from[addr] >= kKeptPerPeer || until <= std::chrono::system_clock::now()) {
      ha::write_all(fd, "NO keep full\n");
      tls::close(fd);
      return;
    }
    ++kept_from[addr];
  }
  std::string line, reply;
  bool ok = ha::write_all(fd, "OK keep\n");
  while (ok && ha::read_line(fd, line, kKeepIdleMs) && ha::keep_ok(fd, until, "on the witness port")) {
    const std::size_t sp = line.find(' ', 2);
    if (line.compare(0, 2, "K ") != 0 || sp == std::string::npos || sp == 2 ||
        line.find_first_not_of("0123456789", 2) != sp || !answer(line.substr(sp + 1), role, reply)) {
      break;
    }
    ok = ha::write_all(fd, line.substr(2, sp - 2) + " " + reply + "\n");
  }
  tls::close(fd);
  std::lock_guard<std::mutex> g(kept_mu);
  if (--kept_from[addr] == 0) kept_from.erase(addr);
}

void serve(int fd, unsigned role, uint32_t addr) {
  std::string line, reply = "NO bad request";
  const bool got = ha::read_line(fd, line, 500);
  if (got && line == "KEEP 1" && tls::on() && role == tls::MEMBER) return serve_kept(fd, role, addr);
  if (!got || answer(line, role, reply)) ha::write_all(fd, reply + "\n");
  tls::close(fd);
}

struct Pair {
  std::string host[2];  // node 0 started as primary, node 1 as its standby
  unsigned port[2];
  std::string name[2];
};
std::map<unsigned, Pair>& pair_of() {
  static std::map<unsigned, Pair> m;
  return m;
}

// SLOT uuid HOST:PORT [group] (docs/AFR_RESTART_YIELD_BUILD_PLAN.md 4.1): a
// linear read of ha/<group> that names the asking node's slot, the one this
// witness dials at HOST:PORT (0: --primary, 1: --standby).
//   -> SLOT <version> <uuid|-> <term> <primary> <degraded> <slot> | NO <why>
std::string slot(std::istream& in) {
  std::string uuid, ep, host;
  unsigned port = 0, g = 0;
  if (!(in >> uuid >> ep) || !ha::parse_hostport(ep, host, port)) return "NO bad request";
  if (!(in >> g)) {
    // A lone pair: the group of its space, else the one unlearned group
    // that dials this endpoint (a pair re-added under a fresh group, #688).
    bool found = false;
    unsigned fresh = 0, n_fresh = 0;
    g = 0;
    for (unsigned w : watched_groups) {
      const std::string u = chosen_state(w).uuid;
      if (u == uuid) {
        g = w;
        found = true;
      }
      const auto p = pair_of().find(w);
      if (u.empty() && p != pair_of().end() &&
          ((p->second.host[0] == host && p->second.port[0] == port) ||
           (p->second.host[1] == host && p->second.port[1] == port))) {
        fresh = w;
        ++n_fresh;
      }
    }
    if (!found && n_fresh == 1) g = fresh;
  }
  const auto it = pair_of().find(g);
  if (it == pair_of().end()) return "NO group " + std::to_string(g) + " is not watched here";
  int k = -1, n = 0;
  for (int m = 0; m < 2; ++m) {
    if (it->second.host[m] == host && it->second.port[m] == port) {
      k = m;
      ++n;
    }
  }
  if (n != 1) return "NO ambiguous identity";
  paxos::Value v;
  if (!px.read_linear(ha_machine(g), v)) return "NO no quorum";
  const State s = to_state(v);
  if (!s.uuid.empty() && s.uuid != uuid) return "NO another space";
  return "SLOT " + std::to_string(s.version) + " " + (s.uuid.empty() ? "-" : s.uuid) + " " + std::to_string(s.term) +
         " " + std::to_string(s.primary) + " " + std::to_string(s.degraded ? 1 : 0) + " " + std::to_string(k) + " " +
         it->second.host[0] + ":" + std::to_string(it->second.port[0]) + " " + it->second.host[1] + ":" +
         std::to_string(it->second.port[1]);
}
void watch(unsigned group, Pair pair, int failover_ms, int poll_ms);
// Poll liveness with HEALTH (false: STATUS only, --health-verb status).
bool g_use_health = true;

}  // namespace

int main(int argc, char** argv) {
  unsigned port = 0, pport = 0, sport = 0;
  std::string phost, shost, pname, sname, peer_list, state_path;
  // The IPv4 address the witness port binds (docs/LISTENER_EXPOSURE.md):
  // loopback unless --host says otherwise. Nothing on it authenticates.
  std::string listen_host = ha::kDefaultListenHost;
  std::map<unsigned, Pair> pairs;
  unsigned self_id = 0;
  int failover_ms = 1000, poll_ms = 100;
  bool new_state = false;
  std::string tls_dir, cluster_name;
  for (int i = 1; i < argc; ++i) {
    std::string k = argv[i];
    if (i + 1 >= argc) {
      std::fprintf(stderr, "missing value for %s\n", k.c_str());
      return 2;
    }
    std::string v = argv[++i];
    if (k == "--port") port = static_cast<unsigned>(std::atoi(v.c_str()));
    else if (k == "--primary" || k == "--standby") {
      const bool p = k == "--primary";
      (p ? pname : sname) = tls::split_name(v);
      if (!ha::parse_hostport(v, p ? phost : shost, p ? pport : sport)) {
        std::fprintf(stderr, "%s takes [NAME@]HOST:ADMIN\n", k.c_str());
        return 2;
      }
    }
    else if (k == "--group") {
      // G=[NAME@]PRIMARY_HOST:ADMIN,[NAME@]STANDBY_HOST:ADMIN
      const auto eq = v.find('='), comma = v.find(',');
      Pair pr;
      std::string node[2];
      if (eq != std::string::npos && comma != std::string::npos && comma > eq) {
        node[0] = v.substr(eq + 1, comma - eq - 1);
        node[1] = v.substr(comma + 1);
      }
      for (int m = 0; m < 2; ++m) pr.name[m] = tls::split_name(node[m]);
      if (node[0].empty() || !ha::parse_hostport(node[0], pr.host[0], pr.port[0]) ||
          !ha::parse_hostport(node[1], pr.host[1], pr.port[1])) {
        std::fprintf(stderr, "--group takes G=[NAME@]PRIMARY_HOST:ADMIN,[NAME@]STANDBY_HOST:ADMIN\n");
        return 2;
      }
      pairs[static_cast<unsigned>(std::atoi(v.c_str()))] = pr;
    }
    else if (k == "--state") state_path = v;
    else if (k == "--failover-ms") failover_ms = std::atoi(v.c_str());
    else if (k == "--poll-ms") poll_ms = std::atoi(v.c_str());
    else if (k == "--id") self_id = static_cast<unsigned>(std::atoi(v.c_str()));
    else if (k == "--peers") {
      if (v.empty()) {
        std::fprintf(stderr, "bad peer list '' (empty; leave --peers out for a lone witness)\n");
        return 2;
      }
      peer_list = v;
    }
    else if (k == "--host") listen_host = v;
    else if (k == "--health-verb" && (v == "health" || v == "status")) g_use_health = v == "health";
    else if (k == "--debug") g_debug = v == "1";
    else if (k == "--debug-clock-offset-ms") px.debug_clock_offset_ms.store(std::atoll(v.c_str()));
    else if (k == "--new-state" && (v == "0" || v == "1")) new_state = v == "1";
    else if (k == "--tls-dir") tls_dir = v;
    else if (k == "--cluster-name") cluster_name = v;
    else {
      std::fprintf(stderr, "bad flag %s %s\n", k.c_str(), v.c_str());
      return 2;
    }
  }
  if (port == 0 || (pport == 0) != (sport == 0) || state_path.empty() || (pport != 0 && pairs.count(0))) {
    std::fprintf(stderr, "usage: snc_witness --port P [--primary [NAME@]HOST:ADMIN --standby [NAME@]HOST:ADMIN] "
                         "[--group G=[NAME@]PHOST:ADMIN,[NAME@]SHOST:ADMIN ...] --state FILE [--failover-ms N] "
                         "[--health-verb health|status] "
                         "[--poll-ms N] [--id I --peers H:P,...] [--new-state 1] [--host ADDR]\n");
    return 2;
  }
  if (!ha::valid_listen_host(listen_host)) {
    std::fprintf(stderr, "snc_witness: --host %s is not an IPv4 address (0.0.0.0 is every interface)\n",
                 listen_host.c_str());
    return 2;
  }
  if (px.debug_clock_offset_ms.load() != 0 && !g_debug) {
    std::fprintf(stderr, "--debug-clock-offset-ms needs --debug 1 (tests only)\n");
    return 2;
  }
  if (pport != 0) pairs[0] = Pair{{phost, shost}, {pport, sport}, {pname, sname}};
  if (tls_dir.empty() != cluster_name.empty()) {
    std::fprintf(stderr, "snc_witness: --tls-dir and --cluster-name go together\n");
    return 2;
  }
  if (!tls_dir.empty()) {
    if (const std::string why = tls::init(tls_dir, cluster_name, tls::MEMBER); !why.empty()) {
      std::fprintf(stderr, "snc_witness: TLS: %s\n", why.c_str());
      return 2;
    }
    for (const auto& [g, pr] : pairs) {
      for (int m = 0; m < 2; ++m) {
        if (const std::string why = ha::expect(pr.host[m], pr.port[m], tls::Chan::ADMIN, pr.name[m]); !why.empty()) {
          std::fprintf(stderr, "snc_witness: group %u: %s\n", g, why.c_str());
          return 2;
        }
      }
    }
  } else if (!ha::is_loopback_ipv4(listen_host)) {
    std::fprintf(stderr, "snc_witness: --host %s is not loopback: without --tls-dir every channel is loopback only "
                         "(docs/PORT_AUTHENTICATION_DESIGN.md 5.1)\n", listen_host.c_str());
    return 2;
  }
  // Watched nodes on another machine dial this witness (SYNCED, READY,
  // DEGRADE; QA 2): a loopback bind would leave them unable to.
  if (ha::is_loopback_ipv4(listen_host)) {
    for (const auto& [g, pr] : pairs) {
      for (int m = 0; m < 2; ++m) {
        if (ha::peer_off_loopback(pr.host[m])) {
          std::fprintf(stderr, "snc_witness: group %u's node %s is on another machine and dials this witness, but "
                               "it would listen on %s only. Pass --host with this machine's address (or --host "
                               "0.0.0.0) (docs/LISTENER_EXPOSURE.md)\n", g, pr.host[m].c_str(), listen_host.c_str());
          return 2;
        }
      }
    }
  }
  for (auto& [g, pr] : pairs) {
    watched_groups.push_back(g);
    pair_of()[g] = pr;
  }
  std::vector<paxos::Peer> peers;
  std::vector<std::string> names;
  if (peer_list.empty()) {
    // Alone it dials itself at 127.0.0.1 (LB-T4c, docs/AFR_LEASE_BLOCKS_FIRST_START.md section 4).
    if (listen_host != "127.0.0.1" && listen_host != "0.0.0.0") {
      std::fprintf(stderr, "snc_witness: --host %s without --peers: alone it would dial itself at 127.0.0.1:%u and "
                           "never reach its own quorum. Pass --peers naming this witness at %s:%u\n",
                   listen_host.c_str(), port, listen_host.c_str(), port);
      return 2;
    }
    peers.push_back({"127.0.0.1", port});
    names.push_back(tls::own_name());
    self_id = 0;
  } else {
    if (peer_list.back() == ',') {
      std::fprintf(stderr, "bad peer list %s (trailing comma)\n", peer_list.c_str());
      return 2;
    }
    std::istringstream in(peer_list);
    std::string hp;
    while (std::getline(in, hp, ',')) {
      paxos::Peer p;
      const std::string name = tls::split_name(hp);
      if (!ha::parse_hostport(hp, p.host, p.port) || (!name.empty() && !tls::valid_name(name))) {
        std::fprintf(stderr, "bad peer %s\n", hp.c_str());
        return 2;
      }
      if (tls::on() && name.empty()) {
        std::fprintf(stderr, "snc_witness: in TLS mode every --peers entry is NAME@HOST:PORT (%s has no name)\n",
                     hp.c_str());
        return 2;
      }
      if (std::find(names.begin(), names.end(), name) != names.end() && !name.empty()) {
        std::fprintf(stderr, "snc_witness: --peers names %s twice: one witness would count twice\n", name.c_str());
        return 2;
      }
      peers.push_back(p);
      names.push_back(name);
    }
    if (tls::on() && self_id < names.size() && names[self_id] != tls::own_name()) {
      std::fprintf(stderr, "snc_witness: --peers names this witness (--id %u) %s, but its certificate is %s\n",
                   self_id, names[self_id].c_str(), tls::own_name().c_str());
      return 2;
    }
    if (self_id >= peers.size() || peers[self_id].port != port || peers.size() > 63) {
      std::fprintf(stderr, "--id must index this witness (port %u) in --peers\n", port);
      return 2;
    }
    // One acceptor, one place in the quorum (docs/PAXOS_BALLOTS.md 9):
    // every entry names a distinct endpoint, this witness's entry is one of
    // this machine's addresses, and no two entries reach one port on this
    // machine (it may listen on all its addresses, --host 0.0.0.0, so two
    // local entries on one port are refused whatever --host is). Not detectable here: one
    // remote host named by two of its addresses (PAXOS_BALLOTS.md 9.1).
    std::vector<std::string> norm(peers.size());
    std::vector<bool> local(peers.size());
    for (std::size_t i = 0; i < peers.size(); ++i) {
      in_addr ip{};
      if (!resolve_ipv4(peers[i].host, ip)) {
        std::fprintf(stderr, "peer %s:%u: cannot resolve its host\n", peers[i].host.c_str(), peers[i].port);
        return 2;
      }
      char txt[INET_ADDRSTRLEN] = {};
      ::inet_ntop(AF_INET, &ip, txt, sizeof(txt));
      local[i] = is_local_ipv4(ip);
      // Every address of this machine may reach the same listener (with
      // --host 0.0.0.0 it binds all of them): local entries are one
      // endpoint per port.
      norm[i] = (local[i] ? std::string("this machine") : std::string(txt)) + ":" + std::to_string(peers[i].port);
      for (std::size_t j = 0; j < i; ++j) {
        if (norm[j] == norm[i]) {
          std::fprintf(stderr, "--peers names %s twice (entries %zu and %zu): one witness would count twice "
                               "toward a majority\n", norm[i].c_str(), j, i);
          return 2;
        }
      }
    }
    if (!local[self_id]) {
      std::fprintf(stderr, "--id %u names %s, which is not an address of this machine\n", self_id,
                   norm[self_id].c_str());
      return 2;
    }
    // The other witnesses dial this one at its --peers entry: the bind must
    // serve exactly that address, or be 0.0.0.0. Otherwise it would start
    // and never be reached: refused, with the fix (AFR-S-2), as snc_server
    // refuses a cluster member.
    // The reverse (QA 1): its own entry loopback while a peer is on
    // another machine; that peer dials 127.x on its own host.
    if (ha::is_loopback_ipv4(peers[self_id].host)) {
      for (std::size_t i = 0; i < peers.size(); ++i) {
        if (i != self_id && ha::peer_off_loopback(peers[i].host)) {
          std::fprintf(stderr, "snc_witness: --peers names this witness (--id %u) at %s, but peer %s is on another "
                               "machine and could not reach it there: name this machine's address in --peers and "
                               "pass it as --host (docs/LISTENER_EXPOSURE.md)\n", self_id,
                       peers[self_id].host.c_str(), peers[i].host.c_str());
          return 2;
        }
      }
    }
    std::string self_ip;
    if (ha::resolve_ipv4_text(peers[self_id].host, self_ip) && !ha::bind_serves(listen_host, self_ip)) {
      std::fprintf(stderr, "snc_witness: --peers names this witness (--id %u) at %s, but it would listen on %s "
                           "only: the other witnesses could not reach it. Pass --host %s (or --host 0.0.0.0); "
                           "nothing on the witness port authenticates its peer (docs/LISTENER_EXPOSURE.md)\n",
                   self_id, peers[self_id].host.c_str(), listen_host.c_str(), self_ip.c_str());
      return 2;
    }
  }
  for (std::size_t i = 0; i < peers.size(); ++i) {
    in_addr ip{};
    if (!resolve_ipv4(peers[i].host, ip)) {
      std::fprintf(stderr, "peer %s:%u: cannot resolve its host\n", peers[i].host.c_str(), peers[i].port);
      return 2;
    }
    if (!tls::may_dial(ip.s_addr)) {
      std::fprintf(stderr, "snc_witness: peer %s:%u is not loopback: without --tls-dir every channel is loopback "
                           "only\n", peers[i].host.c_str(), peers[i].port);
      return 2;
    }
    const std::string why = tls::expect(ip.s_addr, static_cast<uint16_t>(peers[i].port), tls::Chan::WITNESS, names[i]);
    if (!why.empty()) {
      std::fprintf(stderr, "snc_witness: --peers: %s\n", why.c_str());
      return 2;
    }
  }
  // The state file: created only on a witness's first start, never
  // recreated (docs/PAXOS_BALLOTS.md 6 and 9). A witness that answered
  // Paxos requests and lost its state must not come back as itself.
  {
    struct stat st{};
    const bool exists = ::stat(state_path.c_str(), &st) == 0;
    if (!exists && errno != ENOENT) {
      std::fprintf(stderr, "snc_witness: state file %s: %s\n", state_path.c_str(), std::strerror(errno));
      return 2;
    }
    if (exists && !S_ISREG(st.st_mode)) {
      std::fprintf(stderr, "snc_witness: state file %s is not a regular file\n", state_path.c_str());
      return 2;
    }
    if (exists && new_state) {
      std::fprintf(stderr, "snc_witness: --new-state 1 but %s exists: refusing to replace a witness's state "
                           "(a witness that lost its state must not rejoin as itself)\n", state_path.c_str());
      return 2;
    }
    if (!exists && !new_state) {
      std::fprintf(stderr, "snc_witness: state file %s does not exist. A witness's first start says so with "
                           "--new-state 1; a witness that ran before and lost its state must not be restarted "
                           "as itself (docs/PAXOS_BALLOTS.md)\n", state_path.c_str());
      return 2;
    }
  }
  ::signal(SIGPIPE, SIG_IGN);
  px.init(state_path, peers, self_id, /*legacy=*/ha_machine(0));  // older state files hold one pair's
  if (new_state) px.create();
  int lfd = ha::listen_on(listen_host, port);
  if (lfd < 0) {
    std::fprintf(stderr, "snc_witness: cannot listen on %s:%u: %s\n", listen_host.c_str(), port, std::strerror(errno));
    return 1;
  }
  std::printf("snc_witness: port %u, %zu witness%s\n", port, peers.size(), peers.size() == 1 ? "" : "es");
  std::printf("snc_witness: listening on %s%s (--host)\n", listen_host.c_str(),
              ha::is_loopback_ipv4(listen_host) ? ", loopback only" : listen_host == "0.0.0.0" ? ", every interface" : "");
  for (unsigned g : watched_groups) {
    const State chosen = chosen_state(g);
    std::printf("snc_witness: group %u: state version %llu, term %llu, primary node %u%s\n", g, chosen.version,
                chosen.term, chosen.primary, chosen.degraded ? ", running without its standby" : "");
  }
  if (pairs.empty()) std::printf("snc_witness: no pair to watch: placement and leases only\n");
  else std::printf("snc_witness: liveness polled with %s\n", g_use_health ? "HEALTH (STATUS for nodes without it)"
                                                                         : "STATUS (--health-verb status)");
  std::fflush(stdout);

  // Requests: Paxos messages from witnesses, and the primary's.
  if (tls::on()) {
    std::printf("snc_witness: TLS as %s in cluster %s (%s), certificate expires in %ld days\n",
                tls::own_name().c_str(), tls::cluster().c_str(), tls::library().c_str(), tls::cert_days());
  }
  std::fflush(stdout);
  std::thread([lfd] {
    tls::Acceptor acc("witness", tls::Chan::WITNESS, tls::MEMBER | tls::OPERATOR);
    while (true) {
      pollfd p[2] = {{lfd, POLLIN, 0}, {acc.fd(), POLLIN, 0}};
      if (::poll(p, 2, 1000) > 0 && p[0].revents) {
        sockaddr_in peer{};
        socklen_t len = sizeof(peer);
        const int fd = ::accept4(lfd, reinterpret_cast<sockaddr*>(&peer), &len, SOCK_CLOEXEC | SOCK_NONBLOCK);
        if (fd >= 0) acc.add(fd, peer.sin_addr.s_addr);
      }
      for (tls::Acceptor::Ready r; acc.take(r);) std::thread(serve, r.fd, r.peer.role, r.addr).detach();
    }
  }).detach();
  // One watcher per group, each on its own machine: a failover in one
  // group never touches another's state, nor placement.
  for (auto& [g, pr] : pairs) {
    std::thread(watch, g, pr, failover_ms, poll_ms).detach();
  }
  while (true) std::this_thread::sleep_for(std::chrono::hours(1));
}

namespace {

// Watches one group's pair (its HA machine): learns the primary, and
// promotes the standby when the primary has been silent for failover_ms,
// only from READY (docs/SYNC_READINESS.md).
void watch(unsigned group, Pair pair, int failover_ms, int poll_ms) {
  const ha::Caller tag("watch");
  using clock = std::chrono::steady_clock;
  const std::string* host = pair.host;
  const unsigned* aport = pair.port;
  // Asks one node `verb`, within poll_ms; false is silence.
  auto ask_node = [&](unsigned node, const char* verb, std::map<std::string, std::string>& f) {
    std::string reply;
    const u64 t_ask = trace::enabled() ? trace::now_ns() : 0;
    const bool ok = ha::ask(host[node], aport[node], verb, reply, poll_ms);
    if (trace::enabled()) {
      const double ms = (trace::now_ns() - t_ask) / 1e6;
      if (!ok || ms >= 20) {
        SNC_TRACE("witness_ask group=%u node=%u port=%u verb=%s ok=%d ms=%.1f reply=%.60s", group, node, aport[node],
                  verb, ok ? 1 : 0, ms, reply.c_str());
      }
    }
    if (!ok) return false;
    f = fields(reply);
    // Every answer this witness reads starts with role= (an old node
    // answers HEALTH "NO unknown request").
    if (reply.rfind("role=", 0) != 0) f["role"] = "";
    return true;
  };
  // Per node: polled with STATUS because it did not know HEALTH, and when
  // to try HEALTH again (an upgraded node is picked up without a restart).
  bool fallback[2] = {false, false};
  clock::time_point retry_health[2] = {t0, t0};
  // Liveness: HEALTH, or STATUS for a node that does not know HEALTH.
  auto status = [&](unsigned node, std::map<std::string, std::string>& f) {
    const auto now = clock::now();
    if (!g_use_health || (fallback[node] && now < retry_health[node])) return ask_node(node, "STATUS", f);
    if (!ask_node(node, "HEALTH", f)) return false;  // silence: no fallback
    if (!f["role"].empty()) {
      if (fallback[node]) {
        fallback[node] = false;
        std::printf("t=%.2f group %u node %u answers HEALTH: polled with HEALTH again\n", secs(t0, now), group, node);
        std::fflush(stdout);
      }
      return true;
    }
    if (!fallback[node]) {
      std::printf("t=%.2f group %u node %u does not know HEALTH: polled with STATUS (a busy shard there still "
                  "reads as silence)\n", secs(t0, now), group, node);
      std::fflush(stdout);
    }
    fallback[node] = true;
    retry_health[node] = now + std::chrono::seconds(10);
    return ask_node(node, "STATUS", f);
  };
  auto primary_ok = t0;  // last time the current primary answered as primary
  u64 watched = 0;       // the state version primary_ok refers to
  u64 announced = ~0ull;  // the term last reported serving (~0: none yet)
  // "primary up" is printed once, by whichever path first sees the space
  // served: this witness's own proposal learning it, or (when a peer's
  // proposal was chosen first) its first poll of the primary serving.
  bool up_reported = false;
  auto t_decided = t0;
  double silent_s = 0;   // how long the old primary had been silent then
  u64 decided_term = ~0ull;  // the term of a promotion this witness's proposal made
  auto last_promote = t0 - std::chrono::seconds(1);  // when this witness last sent PROMOTE
  u64 refused_term = ~0ull;  // the decided term whose refusal was last logged
  const auto poll = std::chrono::milliseconds(poll_ms);
  auto looked = t0;   // when the last round ended
  bool late = false;  // and whether this process stood still in it
  auto pause = std::chrono::milliseconds(0);
  while (true) {
    std::this_thread::sleep_for(std::exchange(pause, poll));
    const State st = chosen_state(group);
    const auto now = clock::now();
    std::map<std::string, std::string> f;
    if (st.uuid.empty()) {
      // Learn the space from whichever node serves as primary.
      for (unsigned n = 0; n < 2; ++n) {
        if (!status(n, f) || (f["role"] != "p" && f["role"] != "n")) continue;
        const std::string uuid = f["uuid"];
        const u64 term = std::strtoull(f["term"].c_str(), nullptr, 10);
        if (propose(group, [&](const State& base, State& want) -> std::string {
              if (!base.uuid.empty()) return "";  // already learned
              want.uuid = uuid;
              want.term = term;
              want.primary = n;
              // NOT READY until the primary proves its standby in sync
              // (READY; docs/SYNC_READINESS.md 2, 7).
              want.degraded = true;
              return "";
            }) == "OK") {
          std::printf("t=%.2f group %u primary up: term %llu\n", secs(t0, now), group, term);
          std::fflush(stdout);
          up_reported = true;
        }
        break;
      }
      continue;
    }
    if (st.version != watched) {
      // A new decision: the primary it names gets a full timeout from now.
      watched = st.version;
      primary_ok = looked = now;
    }
    const unsigned p = st.primary, o = 1 - p;
    bool serves = false, promoting = false;
    if (status(p, f)) {
      const u64 term = std::strtoull(f["term"].c_str(), nullptr, 10);
      if ((f["role"] == "p" || f["role"] == "n") && term == st.term) {
        primary_ok = clock::now();
        serves = true;
        if (announced != st.term && st.term == decided_term) {
          std::printf("t=%.2f group %u failover: primary silent for %.2fs, standby promoted to term %llu "
                      "in %.3fs\n", secs(t0, now), group, silent_s, st.term,
                      secs(t_decided, now));
          std::fflush(stdout);
        } else if (announced != st.term && announced != ~0ull) {
          std::printf("t=%.2f group %u failover learned: node %u serves as primary, term %llu\n",
                      secs(t0, now), group, p, st.term);
          std::fflush(stdout);
        } else if (!up_reported) {
          // The space was chosen by a peer's proposal before this witness
          // proposed (it never ran the branch above).
          std::printf("t=%.2f group %u primary up: term %llu (learned from a peer)\n", secs(t0, now), group,
                      st.term);
          std::fflush(stdout);
        }
        up_reported = true;
        announced = st.term;
      } else if (f["role"] == "s" && term + 1 == st.term && f["uuid"] == st.uuid) {
        // Decided: never undone, since a lost reply may hide a promotion
        // that happened. Ask until it serves as primary.
        // At most every 50 ms: HEALTH answers at once while the promotion
        // runs, so it no longer paces these requests as STATUS did.
        if (clock::now() - last_promote >= std::chrono::milliseconds(50)) {
          std::string reply;
          if (ha::ask(host[p], aport[p], "PROMOTE " + std::to_string(st.term) + " " + st.uuid, reply, 1000) &&
              reply.rfind("NO", 0) == 0 && refused_term != st.term) {
            refused_term = st.term;
            std::printf("t=%.2f group %u decided promotion refused by node %u at term %llu: %s\n",
                        secs(t0, clock::now()), group, p, st.term, reply.c_str());
            std::fflush(stdout);
          }
          last_promote = clock::now();
        }
        promoting = true;
      }
    }
    const auto round = clock::now() - looked;
    looked += round;
    if (promoting) pause = std::chrono::milliseconds(2);
    const bool was_late = std::exchange(late, !serves && !promoting && 2 * round > 5 * poll);
    if (promoting || serves) continue;
    // A sleep and a question take two polls. A longer round had a pause of this process in it: it shows one question
    // without an answer, and the primary is asked once more first. Where every round is as long, they count all the same.
    if (late) primary_ok += round - poll;
    if ((late && !was_late) || secs(primary_ok, clock::now()) * 1000 < failover_ms) continue;
    // The primary is gone. Promote its standby if it has every acked write.
    SNC_TRACE("witness_suspect group=%u primary=%u term=%llu silent_ms=%.1f degraded=%d", group, p,
              (unsigned long long)st.term, secs(primary_ok, clock::now()) * 1000, st.degraded ? 1 : 0);
    if (st.degraded) continue;  // it may not: wait for the primary
    // Eligibility: STATUS, as before HEALTH, never HEALTH. STATUS needs
    // every standby shard to run a task within poll_ms; HEALTH would drop
    // that requirement and so widen eligibility (a standby with a stuck
    // shard would be promoted, and Engine::promote would hang on it).
    // Only a standby a primary of its term proved in sync in its current
    // process (docs/AFR_RESTART_YIELD_BUILD_PLAN.md S1, S2).
    if (!ask_node(o, "STATUS", f) || f["role"] != "s" || f["proven"] != "1") continue;
    if (g_debug) {
      std::unique_lock<std::mutex> g(hold_mu);
      if (gate_on) {
        std::printf("t=%.2f group %u promotion gated after the standby's STATUS\n", secs(t0, clock::now()), group);
        std::fflush(stdout);
        hold_cv.wait(g, [] { return !gate_on; });
      }
    }
    const std::string suuid = f["uuid"];
    const u64 sterm = std::strtoull(f["term"].c_str(), nullptr, 10);
    const auto tp = clock::now();
    bool ours = false;  // this witness's proposal made the change
    std::string r = propose(group, [&](const State& base, State& want) -> std::string {
      ours = false;
      if (base.version != st.version) return "";  // decided meanwhile; look again
      if (base.degraded) return "the primary runs without its standby";
      if (suuid != base.uuid || sterm != base.term) return "the standby is not the primary's";
      if (base.term >= kMaxTerm) return "no term is left after this one";
      want.term = base.term + 1;  // promotion bumps the standby's term by one
      want.primary = o;
      // The new primary has no standby proven in sync: NOT READY until its
      // SYNCED (docs/SYNC_READINESS.md 2). Never copied from the old term.
      want.degraded = true;
      ours = true;
      return "";
    });
    SNC_TRACE("witness_propose_promote group=%u to=%u term=%llu result=%.40s ours=%d propose_ms=%.1f", group, o,
              (unsigned long long)(st.term + 1), r.c_str(), ours ? 1 : 0, secs(tp, clock::now()) * 1000);
    if (r == "OK" && ours) {
      silent_s = secs(primary_ok, tp);
      t_decided = tp;
      decided_term = st.term + 1;
    }
  }
}

}  // namespace
