// The byte vectors of docs/formats/ (tests/vectors/*.hex).
//   test_format_vectors           rebuilds every vector and compares it with its file
//   test_format_vectors --write   writes the files
// Durable files are built with the engine's own encoders and read back by its readers, then by
// a real snc_server and snc_witness; every reply on the wire comes from those processes.
#include <arpa/inet.h>
#include <fcntl.h>
#include <poll.h>
#include <sys/file.h>
#include <sys/wait.h>
#include <xxhash.h>

#include <algorithm>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <map>
#include <sstream>
#include <thread>

#include "../src/core/replication.h"
#include "../src/core/seed.h"
#include "../src/core/session.h"
#include "../src/core/slot_state.h"
#include "harness.h"
#include "migrate.h"
#include "paxos.h"
#include "snc/net.h"
#include "snc/placement.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wire.h"

using namespace snc;
namespace fs = std::filesystem;
namespace acc = snc::account;
using Bytes = std::string;

namespace {

// Its own loopback address: the ports below are in the vectors, so they are fixed.
const std::string kHost = "127.83.78.67";
constexpr u16 kWitness = 29100, kAdmin = 29101, kSeed = 29102, kClient = 29110, kLink = 29120, kPeerAdmin = 29201,
              kPeerClient = 29210, kPeerLink = 29220, kReplica = 29140, kSeedFrom = 29142, kStandby = 29150;
constexpr u64 kAuthority = 0x5ec0de0000000a11, kBlockLo = kFirstBlockLease, kLeases = 65536,
              kNonce = 0x1122334455667788;
constexpr u64 kCkpt = 3, kStart = 5;
constexpr u16 kMoved = 7, kMoving = 9;

Uuid uuid_from(u8 first) {
  Uuid u;
  for (int i = 0; i < 16; ++i) u[i] = static_cast<u8>(first + i);
  return u;
}
const Uuid kSpace = uuid_from(0x10), kPeerSpace = uuid_from(0x30), kClusterId = uuid_from(0x50),
           kHistory = uuid_from(0x70);

std::map<std::string, std::vector<std::pair<std::string, Bytes>>> vectors;
void put(const std::string& file, const std::string& label, const Bytes& b) { vectors[file].emplace_back(label, b); }

template <class T>
Bytes raw(const T& t) {
  return Bytes(reinterpret_cast<const char*>(&t), sizeof(T));
}
Bytes pad(Bytes b, std::size_t to) {
  CHECK(b.size() <= to);
  b.resize(to);
  return b;
}
Bytes slurp(const fs::path& p) {
  std::ifstream f(p, std::ios::binary);
  CHECK(f.good());
  return Bytes(std::istreambuf_iterator<char>(f), {});
}
void spill(const fs::path& p, const Bytes& b) {
  fs::create_directories(p.parent_path());
  std::ofstream(p, std::ios::binary) << b;
}
std::string hex(const Uuid& u) { return migrate::hex(u.data(), 16); }

// ---- Processes and sockets ----------------------------------------------------------------

struct Proc {
  pid_t pid = -1;
  std::string log;
  Proc(const fs::path& log_path, std::vector<std::string> args) : log(log_path) {
    std::vector<char*> av;
    for (auto& a : args) av.push_back(a.data());
    av.push_back(nullptr);
    pid = ::fork();
    CHECK(pid >= 0);
    if (pid == 0) {
      ::prctl(PR_SET_PDEATHSIG, SIGKILL);
      const int fd = ::open(log.c_str(), O_WRONLY | O_CREAT | O_TRUNC, 0644);
      ::dup2(fd, 1);
      ::dup2(fd, 2);
      ::execv(av[0], av.data());
      ::_exit(127);
    }
  }
  void stop() {
    if (pid <= 0) return;
    ::kill(pid, SIGTERM);
    ::waitpid(pid, nullptr, 0);
    pid = -1;
  }
  ~Proc() { stop(); }
  void must_run() {
    if (::waitpid(pid, nullptr, WNOHANG) == 0) return;
    pid = -1;
    std::fprintf(stderr, "a process ended:\n%s\n", slurp(log).c_str());
    std::exit(1);
  }
};

struct Sock {
  int fd = -1;
  explicit Sock(int f) : fd(f) {
    timeval tv{20, 0};
    ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
  }
  Sock(Sock&& o) : fd(std::exchange(o.fd, -1)) {}
  ~Sock() {
    if (fd >= 0) ::close(fd);
  }
  void send(const Bytes& b) { CHECK(::send(fd, b.data(), b.size(), MSG_NOSIGNAL) == static_cast<ssize_t>(b.size())); }
  Bytes recv(std::size_t n) {
    Bytes b(n, 0);
    CHECK(n == 0 || ::recv(fd, b.data(), n, MSG_WAITALL) == static_cast<ssize_t>(n));
    return b;
  }
  Bytes line() {
    Bytes b;
    for (char c; b.empty() || b.back() != '\n'; b += c) CHECK(::recv(fd, &c, 1, 0) == 1);
    return b;
  }
};

Sock dial(u16 port, Proc& p) {
  for (int i = 0; i < 400; ++i) {
    const int fd = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(port);
    ::inet_pton(AF_INET, kHost.c_str(), &a.sin_addr);
    if (::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0) return Sock(fd);
    ::close(fd);
    p.must_run();
    std::this_thread::sleep_for(std::chrono::milliseconds(50));
  }
  CHECK(!"no connection");
  return Sock(-1);
}
Sock listener(u16 port) {
  const int fd = ha::listen_on(kHost, port);
  CHECK(fd >= 0);
  return Sock(fd);
}
Sock accept_one(Sock& l) {
  const int fd = ::accept4(l.fd, nullptr, nullptr, SOCK_CLOEXEC);
  CHECK(fd >= 0);
  return Sock(fd);
}

Bytes ask(Proc& p, u16 port, const std::string& line) {
  Sock s = dial(port, p);
  s.send(line + "\n");
  return s.line();
}
void exchange(const std::string& file, Proc& p, u16 port, const std::string& name, const std::string& line) {
  put(file, name + ": request", line + "\n");
  put(file, name + ": reply", ask(p, port, line));
}
// The reply's keys, for replies whose values are measurements.
Bytes keys_of(const std::string& reply) {
  std::istringstream in(reply);
  Bytes out;
  for (std::string kv; in >> kv;) out += (out.empty() ? "" : " ") + kv.substr(0, kv.find('='));
  return out + "\n";
}

// ---- Durable files ------------------------------------------------------------------------

// The n-th ID of `lease` that group 0's shard `shard` owns.
ObjectID pick(u64 lease, u16 shard, int nth) {
  for (Minter m(lease);;) {
    const ObjectID id = m.next();
    const u16 slot = slot_of(id);
    if (slot < kSlots / 2 && slot % 2 == shard && slot != kMoving && nth-- == 0) return id;
  }
}

acc::AccountV1 account(i64 balance, u64 ops, u64 updated, const std::string& email, const std::string& name) {
  acc::AccountV1 a{};
  a.balance_cents = balance;
  a.op_count = ops;
  a.created_ns = 1000;
  a.updated_ns = updated;
  a.email_len = static_cast<u8>(email.size());
  a.name_len = static_cast<u8>(name.size());
  email.copy(a.email, sizeof(a.email));
  name.copy(a.name, sizeof(a.name));
  return a;
}

template <class T>
Bytes record(RecType t, u64 lsn, u32 type, const ObjectID& id, u64 version, const T& payload, u16 flags = 0) {
  Bytes b(record_size(sizeof(T)), 0);
  encode_record(reinterpret_cast<u8*>(b.data()), t, lsn, type, id, version, 1, reinterpret_cast<const u8*>(&payload),
                sizeof(T), flags);
  return b;
}
Bytes deletion(u64 lsn, const ObjectID& id, u64 version) {
  Bytes b(record_size(0), 0);
  encode_record(reinterpret_cast<u8*>(b.data()), RecType::DELETE, lsn, acc::kTypeId, id, version, 1, nullptr, 0);
  return b;
}
Bytes flush(u64 first, u64 last, const Bytes& records) {
  Bytes f(kFrameSize, 0);
  encode_frame(reinterpret_cast<u8*>(f.data()), Frame{first, last, kNonce});
  const Bytes b = f + records + f;
  return pad(b, (b.size() + kBlock - 1) / kBlock * kBlock);
}
Bytes header(const char* magic, u16 stream, u64 seq, u64 first_lsn) {
  FileHeader h{};
  std::memcpy(h.magic, magic, 8);
  h.format = kFormatVersion;
  h.stream = stream;
  h.seq = seq;
  h.first_lsn = first_lsn;
  std::memcpy(h.space_uuid, kSpace.data(), 16);
  h.crc32c = crc32c(&h, sizeof(h));
  return pad(raw(h), kBlock);
}

Bytes scan_text(const fs::path& dir, u16 stream, u64 from, StreamScan* end = nullptr) {
  Bytes out;
  const StreamScan s = scan_stream(dir, stream, from, kSpace, [&](const WalRecord& r, const u8*) {
    out += std::to_string(r.lsn) + ":" + std::to_string(r.rec_type) + ":" + std::to_string(r.version) + " ";
  });
  if (end) *end = s;
  return out;
}

struct Space {
  ObjectID a = pick(1, 0, 0), b = pick(1, 1, 0), c = pick(1, 0, 1), session = pick(1, 0, 2), state = pick(1, 1, 1);
  Bytes tail[2];     // each shard's WAL records after the checkpoint, no frames
  Bytes plain_records;
  u64 last[2] = {kStart + 4, kStart};
};

// The space snc_server is started on: a checkpoint, a WAL after it, and the small files.
Space build_space(const fs::path& dir) {
  Space s;
  make_dirs(dir);
  init_superblock_files(dir, true);
  Superblock sb = new_superblock(kSpace);
  sb.flags = kSbRoleTracked;
  sb.next_lease = 2;
  sb.term = 2;
  sb.lease_authority = kAuthority;
  sb.lease_lo = kBlockLo;
  sb.lease_hi = kBlockLo + kLeases;
  sb.next_lease = kBlockLo + 2;
  sb.generation = 6;
  write_superblock(dir, sb);
  sb.generation = 7;
  sb.active_ckpt = kCkpt;
  write_superblock(dir, sb);
  CHECK(read_superblock(dir)->generation == 7);
  const Bytes file = slurp(dir / "superblock.a");
  CHECK(file.size() == kSbFileBytes && file == slurp(dir / "superblock.b"));
  put("superblock", "slot 0 (offset 0), generation 6", file.substr(0, kSbSlot));
  put("superblock", "slot 1 (offset 4202496), generation 7", file.substr(kSbSpacing, kSbSlot));

  const auto a1 = account(5000, 1, 2000, "ann@example.com", "Ann");
  const auto b1 = account(700, 0, 1000, "bob@example.com", "Bob");
  SlotStateV1 st{};
  st.slot = kMoved;
  st.phase = static_cast<u8>(SlotPhase::ACTIVE);
  st.group = 1;
  st.move_id = 4;
  st.epoch = 2;
  SessionV1 opened{};
  opened.touched_s = 1700000000;
  const Bytes body[2] = {record(RecType::IMAGE, 2, acc::kTypeId, s.a, 2, a1) +
                             record(RecType::IMAGE, 3, kSessionTypeId, s.session, 1, opened),
                         record(RecType::IMAGE, 1, acc::kTypeId, s.b, 1, b1) +
                             record(RecType::IMAGE, 4, kSlotStateTypeId, s.state, 1, st)};
  Manifest m;
  m.seq = kCkpt;
  m.space_uuid = kSpace;
  m.n_shards = 2;
  m.slots = SlotMap::make_default(2);
  m.start_lsn = {kStart, kStart};
  for (const auto& t : registry().types()) m.types.push_back({t.type_id, t.schema_ver, t.name});
  make_dirs(ckpt_dir(dir, kCkpt));
  for (u16 i = 0; i < 2; ++i) {
    m.parts.push_back({i, 2, body[i].size(), XXH3_64bits(body[i].data(), body[i].size())});
    const Bytes part = header("SNCCKP01", i, kCkpt, kStart) + body[i];
    spill(part_path(dir, kCkpt, i), part);
    put("checkpoint", "ckpt/0000000000000003/part-00" + std::to_string(i) + ".ckpt", part);
    int n = 0;
    CHECK(scan_part(dir, m, m.parts[i], kSpace, [&](const WalRecord&, const u8*) { ++n; }) && n == 2);
  }
  write_manifest(dir, m);
  CHECK(read_manifest(dir, kCkpt)->parts[1].digest == m.parts[1].digest);
  put("checkpoint", "ckpt/0000000000000003/manifest", slurp(fs::path(ckpt_dir(dir, kCkpt)) / "manifest"));

  // Shard 0: a sequenced deposit (its session's record, then the account's, one group), a create,
  // and in a second flush a delete and one more deposit. Shard 1: one deposit.
  SessionV1 used = opened;
  used.last_seq = 1;
  used.last_id = s.a;
  used.last_version = 3;
  const Bytes f1 = record(RecType::UPDATE, 5, kSessionTypeId, s.session, 2, used, kRecGroupNext) +
                   record(RecType::UPDATE, 6, acc::kTypeId, s.a, 3, account(5100, 2, 3000, "ann@example.com", "Ann")) +
                   record(RecType::CREATE, 7, acc::kTypeId, s.c, 1, account(0, 0, 1000, "", "Cy"));
  const Bytes f2 = deletion(8, s.c, 2) +
                   record(RecType::UPDATE, 9, acc::kTypeId, s.a, 4, account(5150, 3, 4000, "ann@example.com", "Ann"));
  const Bytes g1 = record(RecType::UPDATE, 5, acc::kTypeId, s.b, 2, account(750, 1, 3000, "bob@example.com", "Bob"));
  s.tail[0] = f1 + f2;
  s.tail[1] = g1;
  const Bytes seg[2] = {header("SNCWAL01", 0, kNonce, kStart) + flush(5, 7, f1) + flush(8, 9, f2),
                        header("SNCWAL01", 1, kNonce, kStart) + flush(5, 5, g1)};
  for (u16 i = 0; i < 2; ++i) {
    spill(segment_path(dir, i, kStart), seg[i]);
    put("wal", "wal/s00" + std::to_string(i) + "/0000000000000005.wal", seg[i]);
  }
  CHECK_EQ(scan_text(dir, 0, kStart), "5:2:2 6:2:3 7:1:1 8:3:2 9:2:4 ");
  CHECK_EQ(scan_text(dir, 1, kStart), "5:2:2 ");

  write_history(dir, History{kHistory, {4, 0}});
  History h;
  CHECK(read_history(dir, h) == HistoryRead::OK && h.id == kHistory && h.forked_through[0] == 4);
  put("small_files", "history", slurp(dir / "history"));
  write_lease_authority(dir, kAuthority);
  u64 authority = 0;
  CHECK(read_lease_authority(dir, authority) == AuthorityRead::OK && authority == kAuthority);
  put("small_files", "lease_authority", slurp(dir / "lease_authority"));
  const Bytes fence = Bytes("SNCIOF01") + raw(crc32c("SNCIOF01", 8));
  spill(dir / "io_fence", fence);
  put("small_files", "io_fence", fence);
  const Bytes gen = raw(u32{0x47434e53}) + raw(u32{1}) + raw(u64{41});
  const Bytes links = gen + raw(crc32c(gen.data(), gen.size())) + raw(u32{0});
  spill(dir / "links_generation", links);
  put("small_files", "links_generation", links);
  spill(dir / "role", "primary\n");
  put("small_files", "role, a primary's", "primary\n");
  return s;
}

// Streams both engines read: no checkpoint, one shard, no groups; and one cut inside a group.
void build_plain(const fs::path& dir, const Space& s) {
  Superblock sb = new_superblock(kSpace);
  sb.generation = 1;
  sb.next_lease = 2;
  make_dirs(dir);
  init_superblock_files(dir, true);
  write_superblock(dir, sb);
  put("superblock", "slot 1, generation 1, a space with no checkpoint (goes with wal_plain)",
      slurp(dir / "superblock.a").substr(kSbSpacing, kSbSlot));
  const Bytes f1 = record(RecType::CREATE, 1, acc::kTypeId, s.a, 1, account(5000, 0, 1000, "ann@example.com", "Ann")) +
                   record(RecType::CREATE, 2, acc::kTypeId, s.c, 1, account(0, 0, 1000, "", "Cy"));
  const Bytes f2 = record(RecType::UPDATE, 3, acc::kTypeId, s.a, 2, account(5100, 1, 2000, "ann@example.com", "Ann")) +
                   deletion(4, s.c, 2);
  const Bytes seg = header("SNCWAL01", 0, kNonce, 1) + flush(1, 2, f1) + flush(3, 4, f2);
  spill(segment_path(dir, 0, 1), seg);
  put("wal_plain", "wal/s000/0000000000000001.wal", seg);
  CHECK_EQ(scan_text(dir, 0, 1), "1:1:1 2:1:1 3:2:2 4:3:2 ");

  // The first flush whole; the second torn after the first record of its group.
  const Bytes cut = record(RecType::UPDATE, 3, kSessionTypeId, s.session, 2, SessionV1{}, kRecGroupNext);
  Bytes torn = header("SNCWAL01", 0, kNonce, 1) + flush(1, 2, f1) + flush(3, 4, cut).substr(0, kFrameSize + cut.size());
  torn = pad(torn, kBlock * 3);
  spill(segment_path(dir, 0, 1), torn);
  put("wal_torn", "wal/s000/0000000000000001.wal, torn inside a group", torn);
  StreamScan end;
  CHECK_EQ(scan_text(dir, 0, 1, &end), "1:1:1 2:1:1 ");
  CHECK(end.holes == std::vector<u64>{3});
}

Placement placement() {
  Placement p;
  p.version = 2;
  p.cluster_id = kClusterId;
  p.epoch = 2;
  p.nodes = {{1, kHost, kAdmin}, {2, kHost, kPeerAdmin}};
  p.groups = {{2, kSpace, {{1, kLink, kClient}}}, {1, kPeerSpace, {{2, kPeerLink, kPeerClient}}}};
  for (u32 s = kSlots / 2; s < kSlots; ++s) p.slots[s] = 1;
  p.arrived[kMoved] = {4, 2};
  p.move = {6, kMoving, 0, 1, 3, PlacementMove::State::PREPARED};
  CHECK(Placement::decode(p.encode())->encode() == p.encode());
  return p;
}

void ids(const Space& s) {
  for (const ObjectID& id : {kNullId, ObjectID::make(1, 1), ObjectID::make(kFirstBlockLease, 1),
                             ObjectID::make(kLeaseMask, ~u64{0}), s.b, s.c}) {
    const std::string t = id.to_string();
    CHECK(ObjectID::parse(t) == id);
    put("object_id", "ObjectID: 16 bytes", raw(id));
    put("object_id", "its text", t);
    put("object_id", "its hash (u64), then its slot (u16)", raw(snc_hash64(id)) + raw(slot_of(id)));
  }
}

void payloads(const Space& s) {
  acc::AccountV1 a = account(4900, 3, 5000, "ann@example.com", "Ann");
  a.n_out = a.n_in = 1;
  const Bytes tail = raw(acc::OutEntry{3, 250, s.b}) + raw(acc::InEntry{s.b, 9, 1, {}});
  const Bytes b = raw(a) + tail;
  CHECK(registry().type(acc::kTypeId)->check(reinterpret_cast<const u8*>(b.data()), static_cast<u32>(b.size())));
  put("payloads", "Account (type 256) with one outbox and one inbox entry", b);
  SessionV1 v{0, 7, s.a, 4, static_cast<u16>(Status::OK), 0, 1700000000};
  put("payloads", "Session (type 1)", raw(v));
  // A session's last request: its key, then the hash the session record stores.
  const u64 args[2] = {10, 7000};
  const auto request = [&](const std::string& what, const RequestKey& k) {
    put("payloads", "Request key and hash, " + what, raw(k) + raw(request_hash(k)));
  };
  request("deposit 10 to an account", {0, 1003, s.a, 0, XXH3_64bits(args, 16)});
  request("the same at version 4", {0, 1003, s.a, 4, XXH3_64bits(args, 16)});
  request("create an account, no arguments", {1, acc::kTypeId, {}, 0, XXH3_64bits(nullptr, 0)});
  const u64 zero[5] = {0xf91f58602a44a450, 0x1cad21f72c81017d, 0x4c263a81e69035e0,
                         0x2172ffcc7dd05a82, 0x1f67b3b7a4a44072};
  CHECK_EQ(XXH3_64bits(zero, sizeof(zero)), 0u);
  RequestKey k;
  std::memcpy(&k, zero, sizeof(k));
  CHECK_EQ(request_hash(k), 1u);
  request("whose XXH3 is 0", k);
  v = {request_hash({0, 1003, s.a, 0, XXH3_64bits(args, 16)}), 7, s.a, 4, static_cast<u16>(Status::OK), kRequestHashed,
       1700000000};
  put("payloads", "Session with its last request's hash", raw(v));
  SlotStateV1 st{kMoving, static_cast<u8>(SlotPhase::SEALED), 0, 1, 0, 6, 3, 2, 0x0123456789abcdef};
  put("payloads", "SlotState (type 2), sealed", raw(st));
}

// ---- Witness ------------------------------------------------------------------------------

Bytes build_witness_state(const fs::path& path) {
  paxos::Node n;
  n.init(path, {}, 0);
  const auto handle = [&](const std::string& verb, const std::string& rest, const std::string& want) {
    std::istringstream in(rest);
    std::string reply;
    CHECK(n.handle(verb, in, reply));
    CHECK_EQ(reply, want);
  };
  char id[17];
  std::snprintf(id, sizeof(id), "%016llx", (unsigned long long)kAuthority);
  handle("COMMIT", "ha/0 3 " + hex(kSpace) + " 2 0 0", "OK");
  handle("COMMIT", "leases 1 next " + std::to_string(kBlockLo + kLeases) + " id " + id + " by 1", "OK");
  handle("COMMIT", "placement 6 " + placement().encode(), "OK");
  handle("PREPARE", "ha/1 1 64 0 -", "PROMISE 0 0 -");
  handle("ACCEPT", "ha/1 1 64 1 " + hex(kPeerSpace) + " 1 1 0", "ACCEPTED");
  return slurp(path);
}

std::vector<std::string> witness_args(const fs::path& state) {
  return {SNC_WITNESS, "--port", std::to_string(kWitness), "--host", kHost, "--peers",
          kHost + ":" + std::to_string(kWitness), "--id", "0", "--state", state};
}

void witness(const fs::path& dir, const Bytes& state) {
  put("witness", "state file", state);
  spill(dir / "w1", state);
  auto args = witness_args(dir / "w1");
  args.insert(args.end(), {"--group", "0=" + kHost + ":" + std::to_string(kAdmin) + "," + kHost + ":" +
                                          std::to_string(kPeerAdmin)});
  Proc w(dir / "w1.log", args);
  const std::string sp = hex(kSpace), pl = placement().encode();
  int n = 0;
  const auto ex = [&](const std::string& line) {
    char name[16];
    std::snprintf(name, sizeof(name), "%02d", ++n);
    exchange("witness", w, kWitness, name, line);
  };
  ex("READ ha/0");
  ex("READ nothing");
  ex("PREPARE t 1 64 0 -");
  ex("PREPARE t 1 64 0 -");
  ex("ACCEPT t 1 63 1 early");
  ex("ACCEPT t 1 64 1 a body");
  ex("PREPARE t 1 128 0 -");
  ex("COMMIT t 1 a body");
  ex("PREPARE t 1 192 0 -");
  ex("ACCEPT t 3 192 3 c");
  ex("PREPARE t 2 256 1 a body");
  ex("PREPARE t 3 256 1 a body");
  ex("READY " + sp + " 2 after=3");
  ex("NOTREADY " + sp + " 2 after=2");
  ex("NOTREADY " + sp + " 2 0 after=3");
  ex("READY " + sp + " 2 0 after=3");
  ex("READY " + sp + " 2 0 after=9");
  ex("READY " + sp + " 2 0 after=4");
  ex("DEGRADE " + sp + " 2 0 after=5");
  ex("READY " + sp + " 1 0 after=6");
  ex("READY " + hex(kPeerSpace) + " 2 0 after=6");
  ex("READY " + sp + " 2 0");
  ex("READY " + sp + " 2 5 after=6");
  ex("SYNCED " + sp + " 2 0");
  ex("SLOT " + sp + " " + kHost + ":" + std::to_string(kAdmin) + " 0");
  ex("SLOT " + sp + " " + kHost + ":1 0");
  ex("PLACEMENT GET");
  ex("PLACEMENT SYNC");
  ex("PLACEMENT INIT v1");
  ex("PLACEMENT CAS 5 " + pl);
  ex("PLACEMENT CAS 6 " + pl);
  ex("LEASES ID");
  ex("LEASES TAKE 65536");
  ex("LEASES TAKE 0");
  ex("HEALTH");
  ex("NOSUCH");
}

// ---- A primary: replication, seed, client and admin ports ---------------------------------

repl::Hello hello(u16 shard) {
  repl::Hello h{};
  std::memcpy(h.magic, repl::kMagic, 8);
  std::memcpy(h.space_uuid, kSpace.data(), 16);
  h.shard = shard;
  h.n_shards = 2;
  h.slot_crc = repl::slot_map_crc(SlotMap::make_default(2));
  h.term = 2;
  std::memcpy(h.history, kHistory.data(), 16);
  h.lease_authority = kAuthority;
  return h;
}
Bytes records_frame(const Bytes& recs, u64 first, u64 last) {
  return raw(repl::RecordsHeader{static_cast<u32>(recs.size()), repl::kFrameRecords, first, last}) + recs;
}

void shipped(const Space& s, Sock (&ls)[2]) {
  for (u16 i = 0; i < 2; ++i) {
    Sock c = accept_one(ls[i]);
    CHECK_EQ(c.recv(sizeof(repl::Hello)), raw(hello(i)));
    repl::HelloAck a{};
    std::memcpy(a.magic, repl::kMagic, 8);
    a.next_lsn = kStart;
    a.lease_authority = kAuthority;
    c.send(raw(a));
    Bytes got;
    while (got.size() < s.tail[i].size()) {
      repl::RecordsHeader h;
      std::memcpy(&h, c.recv(sizeof(h)).data(), sizeof(h));
      if (h.kind == repl::kFrameRecords) got += c.recv(h.len);
    }
    CHECK_EQ(got, s.tail[i]);
  }
}

Bytes seed_request(const Uuid& space, u64 authority) {
  SeedRequest r{};
  std::memcpy(r.magic, kSeedMagic, 8);
  std::memcpy(r.space_uuid, space.data(), 16);
  r.lease_authority = authority;
  return raw(r);
}

// Whether another process holds the lock on `path` (a directory, or a file the engine writes).
bool locked(const fs::path& path) {
  const int fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  CHECK(fd >= 0);
  const bool held = ::flock(fd, LOCK_EX | LOCK_NB) != 0;
  CHECK(!held || errno == EWOULDBLOCK);
  ::close(fd);
  return held;
}

// The whole answer to an accepted request, its files in name order.
Bytes seed_exchange(Proc& p) {
  Sock c = dial(kSeed, p);
  c.send(seed_request(kSpace, kAuthority));
  put("seed", "request", seed_request(kSpace, kAuthority));
  const Bytes h = c.recv(sizeof(SeedHeader));
  put("seed", "header, accepted", h);
  SeedHeader sh;
  std::memcpy(&sh, h.data(), sizeof(sh));
  std::map<std::string, Bytes> files;
  for (u32 i = 0; i < sh.n_files; ++i) {
    SeedFile f;
    const Bytes fh = c.recv(sizeof(f));
    std::memcpy(&f, fh.data(), sizeof(f));
    const Bytes name = c.recv(f.name_len);
    files[name] = fh + name + c.recv(f.size);
  }
  c.send(Bytes(1, 1));
  Bytes all = h;
  for (const auto& [name, b] : files) {
    put("seed", "file " + name + ": header and name; its bytes follow, as in checkpoint",
        b.substr(0, 16 + name.size()));
    CHECK_EQ(b.substr(16 + name.size()), slurp(fs::path(p.log).parent_path() / "space/ckpt/0000000000000003" / name));
    all += b;
  }
  put("seed", "done, from the standby", Bytes(1, 1));
  for (const auto& [name, req] : {std::pair{"another space", seed_request(kPeerSpace, kAuthority)},
                                  std::pair{"another authority", seed_request(kSpace, 1)}}) {
    Sock r = dial(kSeed, p);
    r.send(req);
    put("seed", std::string("request, ") + name, req);
    put("seed", std::string("header, ") + name, r.recv(sizeof(SeedHeader)));
  }
  return all;
}

void client_exchange(Proc& p, const Space& s) {
  Sock c = dial(kClient, p);
  u64 req = 100;
  const auto call = [&](const std::string& name, wire::Kind kind, u32 op, const ObjectID& target, const Bytes& body,
                        u8 flags = 0, u64 expected = 0) {
    wire::ReqHeader h{};
    h.len = static_cast<u32>(sizeof(h) + body.size());
    h.kind = kind;
    h.flags = flags;
    h.op = op;
    h.req_id = ++req;
    h.target = target;
    h.expected_version = expected;
    c.send(raw(h) + body);
    put("client", name + ": request", raw(h) + body);
    const Bytes rh = c.recv(sizeof(wire::RespHeader));
    wire::RespHeader r;
    std::memcpy(&r, rh.data(), sizeof(r));
    const Bytes rb = c.recv(r.len - sizeof(r));
    put("client", name + ": response", rh + rb);
    return std::pair{r, rb};
  };
  using K = wire::Kind;
  acc::CreateArgs ca{};
  ca.balance_cents = 300;
  ca.created_ns = 7000;
  ca.email_len = 15;
  ca.name_len = 3;
  std::memcpy(ca.email, "dee@example.com", 15);
  std::memcpy(ca.name, "Dee", 3);
  const Bytes amount = raw(acc::AmountArgs{25, 8000});
  call("TOPOLOGY", K::TOPOLOGY, 0, kNullId, "");
  call("CLUSTER", K::CLUSTER, 0, kNullId, "");
  const auto [dee, _] = call("CREATE", K::CREATE, acc::kTypeId, kNullId, raw(ca));
  CHECK_EQ(dee.status, 0);
  call("EXEC deposit", K::EXEC, acc::kOpDeposit, dee.id, amount, 0, 1);
  call("EXEC deposit, version conflict", K::EXEC, acc::kOpDeposit, dee.id, amount, 0, 1);
  call("EXEC balance, durability applied", K::EXEC, acc::kOpGetBalance, s.a, "", wire::kReqApplied);
  call("EXEC balance of another shard's account", K::EXEC, acc::kOpGetBalance, s.b, "", wire::kReqAllowUndurable);
  call("EXEC withdraw, refused by the app", K::EXEC, acc::kOpWithdraw, dee.id, raw(acc::AmountArgs{1000000, 8000}));
  const auto [open, _2] = call("OPEN", K::OPEN, 0, kNullId, "");
  const ObjectID session = open.id;
  const auto seq = [&](u64 n) { return raw(wire::SeqPrefix{session, n}) + amount; };
  call("EXEC sequenced", K::EXEC, acc::kOpDeposit, s.a, seq(1), wire::kReqSequenced);
  CHECK(call("EXEC sequenced, sent again", K::EXEC, acc::kOpDeposit, s.a, seq(1), wire::kReqSequenced).first.flags &
        wire::kRespReplayed);
  call("EXEC sequenced, the next", K::EXEC, acc::kOpDeposit, s.a, seq(2), wire::kReqSequenced);
  call("EXEC sequenced, older", K::EXEC, acc::kOpDeposit, s.a, seq(1), wire::kReqSequenced);
  call("EXEC sequenced, to a shard that does not own the target", K::EXEC, acc::kOpDeposit, s.b, seq(3),
       wire::kReqSequenced);
  call("EXEC sequenced, no such session", K::EXEC, acc::kOpDeposit, s.a,
       raw(wire::SeqPrefix{pick(1, 0, 9), 1}) + amount, wire::kReqSequenced);
  call("INDEX", K::INDEX, acc::kEmailIndex, kNullId, raw(wire::IndexQueryBody{10, 0}) + "ann@example.com");
  ObjectID foreign = ObjectID::make(1, 1);
  while (slot_of(foreign) < kSlots / 2) ++foreign.lo;
  CHECK_EQ(call("EXEC, another group's object", K::EXEC, acc::kOpGet, foreign, "").first.status,
           static_cast<u16>(Status::E_MOVED));
  call("EXEC transfer", K::EXEC, acc::kOpTransfer, s.a, raw(acc::TransferArgs{s.b, 50, 9000}));
  call("DELETE, refused by the app: not empty", K::DELETE, 0, dee.id, "");
  call("EXEC withdraw", K::EXEC, acc::kOpWithdraw, dee.id, raw(acc::AmountArgs{325, 8000}));
  call("DELETE", K::DELETE, 0, dee.id, "", 0, 3);
  call("EXEC, unknown op", K::EXEC, 9999, s.a, "");
  call("EXEC, no such object", K::EXEC, acc::kOpGet, pick(1, 0, 9), "");
  call("unknown kind", static_cast<K>(9), 0, kNullId, "");
}

void admin_exchange(Proc& p) {
  const auto ex = [&](const std::string& line) { exchange("admin", p, kAdmin, line, line); };
  // The transfer's follow-ups change both accounts after its reply: wait for the last of them.
  while (ask(p, kAdmin, "AUDIT").find(" 5950 0 ") == Bytes::npos) {
    std::this_thread::sleep_for(std::chrono::milliseconds(5));
  }
  char a[32];
  std::snprintf(a, sizeof(a), " authority=%llx", (unsigned long long)kAuthority);
  for (const char* v : {"HEALTH", "STATUS", "RESOURCES"}) {
    put("admin", std::string(v) + ": request", std::string(v) + "\n");
    put("admin", std::string(v) + ": the reply's keys, in order", keys_of(ask(p, kAdmin, v)));
  }
  const std::string health = ask(p, kAdmin, "HEALTH");
  put("admin", "HEALTH: the reply up to shards=", health.substr(0, health.find(" stall_ms=")));
  ex("GAUGES 2");
  ex("AUDIT");
  ex("AUDIT name");
  ex("PROMOTE");
  ex("NOSUCH");
  ex("MOVE ROLE");
  ex("MOVE STATES");
  ex("MOVE INFO 7");
  ex("MOVE INFO 4096");
  ex("MOVE HAVE " + std::to_string(slot_of(pick(1, 0, 0))));
  ex("MOVE INFO " + std::to_string(slot_of(pick(1, 0, 0))));
  ex("MOVE EXPORT 9 6 0 0");
  ex(std::string("MOVE SEAL 9 5 1 3") + a);
  ex(std::string("MOVE SEAL 9 6 1 3") + a);
  ex("MOVE SEAL 9 6 1 3");
  ex("MOVE UNSEAL 9");
  ex(std::string("MOVE STAGE 9 6 1 3") + a + " 0 0 0 0");
  ex("MOVE ACTIVATE 7");
  ex("MOVE REFRESH");
  Sock k = dial(kAdmin, p);
  for (const char* l : {"KEEP 1", "K 1 AUDIT", "K 2 MOVE ROLE"}) {
    k.send(std::string(l) + "\n");
    put("admin", std::string("kept connection, ") + l + ": request", std::string(l) + "\n");
    put("admin", std::string("kept connection, ") + l + ": reply", k.line());
  }
  SlotObject o{};
  o.id = pick(1, 0, 0);
  o.version = 4;
  o.type_id = acc::kTypeId;
  o.schema_ver = 1;
  o.has_payload = true;
  o.payload = {0xde, 0xad};
  const Bytes head = raw(o.type_id) + raw(o.schema_ver);
  o.crc = crc32c(o.payload.data(), 2, crc32c(head.data(), head.size()));
  put("admin", "one object in a MOVE list", migrate::encode(o));
}

// ---- A standby, seeded and fed by this test -----------------------------------------------

void standby_exchange(const fs::path& dir, const Space& s, const Bytes& seed) {
  Sock l = listener(kSeedFrom);
  Proc p(dir / "standby.log",
         {SNC_SERVER, "--host", kHost, "--shards", "2", "--data-dir", dir / "standby", "--standby",
          std::to_string(kStandby), "--standby-host", kHost, "--seed-from", kHost + ":" + std::to_string(kSeedFrom),
          "--space-uuid", hex(kSpace), "--leases", kHost + ":" + std::to_string(kWitness), "--lease-authority",
          "5ec0de0000000a11", "--sb-placement", "unchecked"});
  {
    Sock c = accept_one(l);
    CHECK_EQ(c.recv(sizeof(SeedRequest)), seed_request(kSpace, kAuthority));
    c.send(seed);
    CHECK_EQ(c.recv(1), Bytes(1, 1));
  }
  const auto say = [](Sock& c, const std::string& name, const Bytes& b) {
    c.send(b);
    put("replication", "primary: " + name, b);
  };
  const auto hear = [](Sock& c, const std::string& name, std::size_t n) {
    put("replication", "standby: " + name, c.recv(n));
  };
  {
    Sock c = dial(kStandby, p);
    say(c, "Hello", raw(hello(0)));
    hear(c, "HelloAck", sizeof(repl::HelloAck));
    say(c, "Records, LSN 5 to 9", records_frame(s.tail[0], 5, 9));
    hear(c, "Ack, durable", sizeof(repl::Ack));
    say(c, "Proven", raw(repl::RecordsHeader{0, repl::kFrameProven, 9, 2}));
    say(c, "Lease echo", raw(repl::RecordsHeader{0, repl::kFrameLease, 123456789, 0}));
    say(c, "Ping", raw(repl::RecordsHeader{0, repl::kFramePing, 987654321, 0}));
    hear(c, "Ack, answering the ping", sizeof(repl::Ack));
  }
  repl::Hello space = hello(0), term = hello(0), history = hello(0), authority = hello(0);
  space.n_shards = 3;
  term.term = 1;
  std::memcpy(history.history, kSpace.data(), 16);
  authority.lease_authority = 1;
  for (const auto& [name, h] : {std::pair{"another shape", space}, std::pair{"an older term", term},
                                std::pair{"another history", history}, std::pair{"another authority", authority}}) {
    Sock c = dial(kStandby, p);
    say(c, std::string("Hello, ") + name, raw(h));
    hear(c, std::string("HelloAck, ") + name, sizeof(repl::HelloAck));
  }
  put("replication", "standby: Ack asking for a read lease (--standby-reads)",
      raw(repl::Ack{9, 123456789, 50000000, 0}));
  p.must_run();
  p.stop();
  // What the standby wrote itself is what this test wrote for the primary.
  for (const char* f : {"lease_authority", "io_fence"}) CHECK_EQ(slurp(dir / "standby" / f), slurp(dir / "space" / f));
  History h;
  CHECK(read_history(dir / "standby", h) == HistoryRead::OK && h.id == kHistory);
  put("small_files", "role, a standby's", slurp(dir / "standby/role"));
  CHECK_EQ(scan_text(dir / "standby", 0, kStart), "5:2:2 6:2:3 7:1:1 8:3:2 9:2:4 ");
}

// The other direction: with the directory locked by this process, snc_server does not start.
void refused_while_locked(const fs::path& dir) {
  const int fd = ::open((dir / "space").c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC);
  CHECK(fd >= 0 && ::flock(fd, LOCK_EX | LOCK_NB) == 0);
  Proc p(dir / "refused.log", {SNC_SERVER, "--host", kHost, "--control", kHost + ":" + std::to_string(kWitness),
                               "--node-id", "1", "--data-dir", dir / "space", "--lease-authority", "5ec0de0000000a11",
                               "--sb-placement", "unchecked"});
  int status = 0;
  CHECK(::waitpid(p.pid, &status, 0) == p.pid);
  p.pid = -1;
  CHECK(WIFEXITED(status) && WEXITSTATUS(status) != 0);
  CHECK(slurp(p.log).find("in use by another engine") != Bytes::npos);
  ::close(fd);
}

void servers(const fs::path& dir, const Space& s, const Bytes& state) {
  spill(dir / "w2", state);
  Proc w(dir / "w2.log", witness_args(dir / "w2"));
  dial(kWitness, w);
  Bytes seed;
  {
    Sock ls[2] = {listener(kReplica), listener(kReplica + 1)};
    Proc p(dir / "primary.log",
           {SNC_SERVER, "--host", kHost, "--control", kHost + ":" + std::to_string(kWitness), "--node-id", "1",
            "--data-dir", dir / "space", "--lease-authority", "5ec0de0000000a11", "--admin-port",
            std::to_string(kAdmin), "--seed-port", std::to_string(kSeed), "--replica-of",
            kHost + ":" + std::to_string(kReplica), "--async-replica", "--accept-acked-write-loss",
            "--session-ttl-s", "0", "--sb-placement", "unchecked"});
    shipped(s, ls);
    seed = seed_exchange(p);
    client_exchange(p, s);
    admin_exchange(p);
    p.must_run();
    // The locks of SMALL_FILES.md: the directory's, and each stream's newest segment's.
    std::vector<fs::path> locks{dir / "space"};
    for (const char* stream : {"wal/s000", "wal/s001"}) {
      fs::path newest;
      for (const auto& e : fs::directory_iterator(dir / "space" / stream)) {
        if (e.path().extension() == ".wal") newest = std::max(newest, e.path());
      }
      locks.push_back(newest);
    }
    for (const auto& l : locks) CHECK(locked(l));
    p.stop();
    for (const auto& l : locks) CHECK(!locked(l));
    refused_while_locked(dir);
    for (const char* f : {"node", "placement"}) put("small_files", f, slurp(dir / "space" / f));
  }
  standby_exchange(dir, s, seed);
}

Bytes render(const std::vector<std::pair<std::string, Bytes>>& v) {
  Bytes o;
  for (const auto& [label, b] : v) {
    o += "# " + label + "\n";
    for (std::size_t i = 0; i < b.size(); i += 32) {
      o += migrate::hex(reinterpret_cast<const u8*>(b.data()) + i, std::min<std::size_t>(32, b.size() - i)) + "\n";
    }
  }
  return o;
}

}  // namespace

int main(int argc, char** argv) {
  const bool write = argc == 2 && std::string(argv[1]) == "--write";
  acc::register_type();
  register_session_type();
  register_slot_state_type();
  char tmpl[] = "/tmp/snc-vectors-XXXXXX";
  const fs::path dir = ::mkdtemp(tmpl);
  const Space s = build_space(dir / "space");
  build_plain(dir / "plain", s);
  ids(s);
  payloads(s);
  const Bytes state = build_witness_state(dir / "w0");
  witness(dir, state);
  servers(dir, s, state);
  fs::remove_all(dir);

  const fs::path out = fs::path(SNC_SOURCE_DIR) / "tests/vectors";
  int bad = 0;
  for (const auto& [name, v] : vectors) {
    const fs::path f = out / (name + ".hex");
    const Bytes want = render(v);
    if (write) {
      spill(f, want);
    } else if (!fs::exists(f) || slurp(f) != want) {
      std::istringstream a(fs::exists(f) ? slurp(f) : ""), b(want);
      std::string la, lb, label;
      while (std::getline(b, lb) && std::getline(a, la) && la == lb) {
        if (lb[0] == '#') label = lb;
      }
      std::fprintf(stderr, "%s differs from what this build writes, at \"%s\"\n  file  %s\n  build %s\n", f.c_str(),
                   label.c_str(), la.c_str(), lb.c_str());
      ++bad;
    }
  }
  for (const auto& e : fs::directory_iterator(out)) {
    if (e.path().extension() == ".hex" && !vectors.count(e.path().stem())) {
      std::fprintf(stderr, "%s: no such vector\n", e.path().c_str());
      ++bad;
    }
  }
  if (bad == 0) std::printf("test_format_vectors: %zu files, OK\n", vectors.size());
  return bad != 0;
}
