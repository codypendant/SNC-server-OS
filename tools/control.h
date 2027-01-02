// The control plane's client side (docs/CONTROL_PLANE.md sections 7 and 9):
// fetch the placement map from the control members (the witnesses), write
// the first one (snc_ctl init), and set a node up from it at start. The
// node keeps its last map and its NodeID in its data directory.
#pragma once

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

#include <algorithm>
#include <cerrno>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <functional>
#include <memory>
#include <mutex>
#include <optional>
#include <sstream>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "ha.h"
#include "snc/placement.h"
#include "snc/snc.h"
#include "snc/storage.h"

namespace snc::control {

using Members = std::vector<std::pair<std::string, unsigned>>;

// "[NAME@]HOST:PORT,...": NAME is the member's name, required in TLS mode.
inline bool parse_members(const std::string& text, Members& out, std::vector<std::string>* names = nullptr) {
  std::istringstream in(text);
  std::string hp, h;
  unsigned p = 0;
  out.clear();
  if (names) names->clear();
  if (!text.empty() && text.back() == ',') return false;
  while (std::getline(in, hp, ',')) {
    const std::string name = tls::split_name(hp);
    if (!ha::parse_hostport(hp, h, p) || (!name.empty() && !tls::valid_name(name))) return false;
    out.emplace_back(h, p);
    if (names) names->push_back(name);
  }
  return !out.empty();
}

// The members as witness channels, each named once in TLS mode.
inline std::string bind_members(const Members& ms, const std::vector<std::string>& names) {
  for (std::size_t i = 0; i < ms.size(); ++i) {
    const std::string name = i < names.size() ? names[i] : "";
    for (std::size_t j = 0; j < i && tls::on() && !name.empty(); ++j) {
      if (names[j] == name) return "the member name " + name + " is given twice";
    }
    if (const std::string why = ha::expect(ms[i].first, ms[i].second, tls::Chan::WITNESS, name); !why.empty()) {
      return why;
    }
  }
  return "";
}

// In TLS mode, the map's admin ports as node-<NodeID>.
inline std::string bind_nodes(const Placement& p) {
  for (const PlacementNode& n : p.nodes) {
    if (!tls::on() || n.admin_port == 0) continue;
    if (const std::string why = ha::expect(n.host, n.admin_port, tls::Chan::ADMIN, "node-" + std::to_string(n.id));
        !why.empty()) {
      return why;
    }
  }
  return "";
}

enum class Got { MAP, NONE, UNREACHABLE };

// Asks the members in turn; the first that answers for a majority decides
// (each reads the latest placement a majority holds).
inline Got get(const Members& ms, Placement& out, std::string& why) {
  why = "no control member answered";
  for (const auto& [h, p] : ms) {
    std::string reply;
    if (!ha::ask(h, p, "PLACEMENT GET", reply, 2000)) continue;
    if (reply == "NONE") return Got::NONE;
    if (reply.rfind("MAP ", 0) == 0) {
      if (auto pl = Placement::decode(reply.substr(4))) {
        why = bind_nodes(*pl);
        if (!why.empty()) continue;
        out = *pl;
        return Got::MAP;
      }
      why = "a malformed map from " + h + ":" + std::to_string(p);
      continue;
    }
    why = h + ":" + std::to_string(p) + ": " + reply;
  }
  return Got::UNREACHABLE;
}

// The placement, linearizably (PLACEMENT SYNC): the control plane's latest,
// with the placement machine's version. Decisions that must not rest on a
// stale view use it: unsealing, the driver's next step, and the start
// barrier (docs/MIGRATION_FAIL_CLOSED.md 5a). `ask` sends the request to
// one member (the MOVE handler's goes on a kept connection).
using SyncAsk = std::function<bool(const std::string& host, unsigned port, std::string& reply)>;
inline bool sync(const Members& ms, u64& version, Placement& out, std::string& why, const SyncAsk& ask = nullptr) {
  why = "no control member answered";
  for (const auto& [h, port] : ms) {
    std::string reply;
    if (!(ask ? ask(h, port, reply) : ha::ask(h, port, "PLACEMENT SYNC", reply, 4000))) continue;
    std::istringstream in(reply);
    std::string tag;
    if (!(in >> tag) || tag != "STATE" || !(in >> version)) {
      why = h + ":" + std::to_string(port) + ": " + reply;
      continue;
    }
    std::string body;
    std::getline(in, body);
    const auto b = body.find_first_not_of(' ');
    body = b == std::string::npos ? "" : body.substr(b);
    auto p = Placement::decode(body);
    if (!p) {
      why = "no placement (or a malformed one) in the control plane";
      return false;
    }
    why = bind_nodes(*p);
    if (!why.empty()) return false;
    out = std::move(*p);
    return true;
  }
  return false;
}

// "OK" once the placement is chosen; "NO ..." otherwise (already
// initialised with another map, no quorum, nobody answered).
inline std::string init(const Members& ms, const Placement& p) {
  std::string last = "NO no control member answered";
  for (const auto& [h, port] : ms) {
    std::string reply;
    if (!ha::ask(h, port, "PLACEMENT INIT " + p.encode(), reply, 5000)) continue;
    if (reply == "OK" || reply.rfind("NO already", 0) == 0) return reply;
    last = reply;
  }
  return last;
}

// A block of mint leases from the control plane (the `leases` machine):
// [lo, hi), at least `want` and normally kLeaseBlock, given to no one else.
// Tries the members in turn for up to wait_ms.
inline constexpr u64 kLeaseBlock = u64{1} << 16;

inline bool take_leases(const Members& ms, u64 want, u64& lo, u64& hi, u64& authority, int wait_ms = 5000) {
  const u64 count = std::max(want, kLeaseBlock);
  const auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(wait_ms);
  do {
    for (const auto& [h, p] : ms) {
      std::string reply;
      if (!ha::ask(h, p, "LEASES TAKE " + std::to_string(count), reply, 4000)) continue;
      unsigned long long a = 0, b = 0, id = 0;
      if (std::sscanf(reply.c_str(), "BLOCK %llu %llu %llx", &a, &b, &id) == 3 && b >= a + want) {
        lo = a;
        hi = b;
        authority = id;
        return true;
      }
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(100));
  } while (std::chrono::steady_clock::now() < end);
  return false;
}

// The `leases` machine's permanent identity (chosen on first use).
inline bool lease_authority_id(const Members& ms, u64& id) {
  for (const auto& [h, p] : ms) {
    std::string reply;
    unsigned long long x = 0;
    if (ha::ask(h, p, "LEASES ID", reply, 4000) && std::sscanf(reply.c_str(), "ID %llx", &x) == 1 && x != 0) {
      id = x;
      return true;
    }
  }
  return false;
}

// ---- A node's start ---------------------------------------------------------------------

// Its first line; nullopt: there is no such file. Any other failure throws.
inline std::optional<std::string> read_small(const std::string& path) {
  const int fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  if (fd < 0 && errno == ENOENT) return std::nullopt;
  std::string s;
  char b[4096];
  ssize_t n = fd < 0 ? -1 : 0;
  while (fd >= 0 && ((n = ::read(fd, b, sizeof(b))) > 0 || (n < 0 && errno == EINTR))) {
    if (n > 0) s.append(b, static_cast<std::size_t>(n));
  }
  const int err = errno;
  if (fd >= 0) ::close(fd);
  if (n < 0) throw std::runtime_error("cannot read " + path + ": " + std::strerror(err));
  return s.substr(0, s.find('\n'));
}

// Written whole and synced, then renamed into place. True: it is there after a power cut too.
inline bool write_synced(const std::string& path, const std::string& text) {
  const std::string tmp = path + ".tmp";
  int fd = ::open(tmp.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  if (fd < 0) return false;
  const std::string s = text + "\n";
  const bool ok = ::write(fd, s.data(), s.size()) == static_cast<ssize_t>(s.size()) && ::fsync(fd) == 0;
  ::close(fd);
  if (!ok || ::rename(tmp.c_str(), path.c_str()) != 0) return false;
  const std::string dir = path.substr(0, path.rfind('/'));
  fd = ::open(dir.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC);
  if (fd < 0) return false;
  const bool synced = ::fsync(fd) == 0;
  ::close(fd);
  return synced;
}

// What the data directory says: whether it names this node (throws if
// another), and the map kept there.
struct Kept {
  bool named = false;
  std::optional<Placement> map;
};
inline Kept kept(const std::string& data_dir, u32 node_id) {
  Kept k;
  if (const auto had = read_small(data_dir + "/node")) {
    if (*had != std::to_string(node_id)) throw std::runtime_error("this data directory belongs to node " + *had);
    k.named = true;
  }
  const std::string map_path = data_dir + "/placement";
  if (const auto s = read_small(map_path)) {
    k.map = Placement::decode(*s);
    if (!k.map) throw std::runtime_error("the stored placement map is malformed: " + map_path);
  }
  return k;
}
inline void keep(const std::string& path, const std::string& text) {
  if (!write_synced(path, text)) throw std::runtime_error("cannot write " + path);
}

struct NodeSetup {
  Placement placement;
  u32 node = 0;
  u16 group = 0, member = 0;
  bool stored = false;  // the control plane did not answer: the map kept on disk
};

// Node `node_id` with data in `data_dir`: fetches the placement (trying for
// up to wait_ms), checks it names this node, and keeps it and the NodeID in
// the data directory. Unreachable control plane: the stored map, if any.
// Safe with slot moves: seals and arrival proofs, not the map alone, decide
// what a node serves (docs/MIGRATION.md, docs/MIGRATION_FAIL_CLOSED.md); a
// directory that was last a standby does not start on the stored map at
// all (the start barrier, in Engine::start). False, with `why`, if the node may not start.
// The directory is locked meanwhile: a server that runs there keeps its map.
inline bool resolve(const Members& ms, const std::string& data_dir, u32 node_id, int wait_ms, NodeSetup& out,
                    std::string& why) {
  if (::mkdir(data_dir.c_str(), 0755) == 0) fsync_dir(data_dir + "/..");
  struct Lock {
    int fd = -1;
    ~Lock() {
      if (fd >= 0) ::close(fd);
    }
  } lock;
  Kept had;
  try {
    lock.fd = lock_data_dir(data_dir);
    had = kept(data_dir, node_id);
  } catch (const std::exception& e) {
    why = e.what();
    return false;
  }
  const std::optional<Placement>& stored = had.map;
  Placement p;
  Got got = Got::UNREACHABLE;
  const auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(wait_ms);
  while ((got = get(ms, p, why)) == Got::UNREACHABLE && std::chrono::steady_clock::now() < end) {
    std::this_thread::sleep_for(std::chrono::milliseconds(100));
  }
  if (got == Got::NONE) {
    why = "the cluster has no placement yet (snc_ctl init)";
    return false;
  }
  if (got == Got::UNREACHABLE) {
    if (!stored) {
      why += ", and no map is stored";
      return false;
    }
    p = *stored;
    out.stored = true;
  } else if (stored) {
    if (stored->cluster_id != p.cluster_id) {
      why = "the control plane serves another cluster than the stored map's";
      return false;
    }
    if (stored->epoch > p.epoch) {
      why = "the stored map is newer than the control plane's";
      return false;
    }
  }
  if (!p.find(node_id, out.group, out.member)) {
    why = "node " + std::to_string(node_id) + " is in no group of the placement map";
    return false;
  }
  try {
    if (!out.stored) keep(data_dir + "/placement", p.encode());
    if (!had.named) keep(data_dir + "/node", std::to_string(node_id));
  } catch (const std::exception& e) {
    why = e.what();
    return false;
  }
  out.placement = std::move(p);
  out.node = node_id;
  return true;
}

// The engine's cluster settings from a resolved placement. A new data
// directory is initialised with the group's space UUID; mint leases come in
// cluster-wide blocks from the control members; newer placements (a slot
// moved, docs/MIGRATION.md) are fetched from them and kept in the data
// directory, newest only.
inline void apply(const NodeSetup& s, const Members& ms, Engine::Config& c) {
  c.cluster = s.placement.cluster_groups();
  c.cluster_slots.assign(s.placement.slots.begin(), s.placement.slots.end());
  c.cluster_epoch = s.placement.epoch;
  c.cluster_arrived.assign(s.placement.arrived.begin(), s.placement.arrived.end());
  c.group_id = s.group;
  c.member = s.member;
  c.init_uuid = s.placement.groups[s.group].space;
  c.init_uuid_from_map = true;
  c.lease_blocks = [ms](u64 want, u64& lo, u64& hi, u64& authority) {
    const ha::Caller tag("lease_blocks");
    return take_leases(ms, want, lo, hi, authority);
  };
  const std::string dir = c.data_dir;
  // Another server may have run there since `resolve`, and --rejoin may have moved the directory away.
  c.locked = [dir, node_id = s.node, mine = s.placement] {
    const Kept k = kept(dir, node_id);
    if (k.map && (k.map->cluster_id != mine.cluster_id || k.map->epoch > mine.epoch)) {
      throw std::runtime_error("another server kept another map in this data directory meanwhile");
    }
    if (!k.map) keep(dir + "/placement", mine.encode());
    if (!k.named) keep(dir + "/node", std::to_string(node_id));
  };
  // A node goes only by a map that it kept: else a start without the control
  // plane would go back behind what it served by. Written as read: a v2
  // placement stays v2 with its arrivals. A majority read may be behind one
  // this node had: only a newer one is kept.
  struct Newest {
    std::mutex mu;
    u64 epoch, failed = 0;
  };
  auto newest = std::make_shared<Newest>();
  newest->epoch = s.placement.epoch;
  const auto take = [newest, path = dir + "/placement"](const Placement& p) {
    std::lock_guard<std::mutex> g(newest->mu);
    if (p.epoch <= newest->epoch) return true;
    if (!write_synced(path, p.encode())) {
      if (newest->failed != p.epoch) {
        std::fprintf(stderr, "control: cannot write %s: placement epoch %llu is not adopted\n", path.c_str(),
                     static_cast<unsigned long long>(p.epoch));
      }
      newest->failed = p.epoch;
      return false;
    }
    newest->epoch = p.epoch;
    return true;
  };
  const Uuid cluster = s.placement.cluster_id;
  c.placement_fetch = [ms, take, cluster](Placement& out) {
    const ha::Caller tag("placement_fetch");
    Placement p;
    std::string why;
    if (get(ms, p, why) != Got::MAP || p.cluster_id != cluster || !take(p)) return false;
    out = std::move(p);
    return true;
  };
  c.placement_sync = [ms, take, cluster](Placement& out) {
    const ha::Caller tag("placement_sync");
    u64 version = 0;
    Placement p;
    std::string why;
    if (!sync(ms, version, p, why)) {
      std::fprintf(stderr, "control: no linearizable placement read: %s\n", why.c_str());
      return false;
    }
    if (p.cluster_id != cluster) {
      std::fprintf(stderr, "control: the control plane serves another cluster\n");
      return false;
    }
    if (!take(p)) return false;
    out = std::move(p);
    return true;
  };
}

}  // namespace snc::control
