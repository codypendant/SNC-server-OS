// Seeding a standby (docs/REPLICATION.md). The primary's seed server runs on
// its own thread; the standby fetches a seed during recovery, before its
// shards start.
#include "seed.h"

#include <arpa/inet.h>
#include <dirent.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include <cerrno>
#include <cstdio>
#include <cstring>
#include <stdexcept>

#include "snc/storage.h"
#include "snc/tls.h"

namespace snc {

namespace {

bool send_all(int fd, const void* p, std::size_t n) {
  const u8* b = static_cast<const u8*>(p);
  while (n > 0) {
    ssize_t w = tls::send(fd, b, n);
    if (w < 0 && errno == EINTR) continue;
    if (w <= 0) return false;
    b += w;
    n -= static_cast<std::size_t>(w);
  }
  return true;
}

bool recv_all(int fd, void* p, std::size_t n) {
  u8* b = static_cast<u8*>(p);
  while (n > 0) {
    ssize_t r = tls::recv(fd, b, n);
    if (r < 0 && errno == EINTR) continue;
    if (r <= 0) return false;
    b += r;
    n -= static_cast<std::size_t>(r);
  }
  return true;
}

void set_timeouts(int fd, int seconds) {
  timeval tv{seconds, 0};
  ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
  ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
}

std::vector<std::string> files_in(const std::string& dir) {
  std::vector<std::string> out;
  DIR* d = ::opendir(dir.c_str());
  if (d == nullptr) return out;
  while (dirent* e = ::readdir(d)) {
    std::string n = e->d_name;
    if (n != "." && n != ".." && n.find(".tmp") == std::string::npos) out.push_back(n);
  }
  ::closedir(d);
  return out;
}

// Streams one file. Returns false if the connection failed.
bool send_file(int sock, const std::string& dir, const std::string& name) {
  std::string path = dir + "/" + name;
  int fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  if (fd < 0) return false;
  struct stat st;
  ::fstat(fd, &st);
  SeedFile f{static_cast<u32>(name.size()), 0, static_cast<u64>(st.st_size)};
  bool ok = send_all(sock, &f, sizeof(f)) && send_all(sock, name.data(), name.size());
  std::vector<u8> buf(1u << 20);
  u64 left = f.size;
  while (ok && left > 0) {
    ssize_t r = ::read(fd, buf.data(), std::min<u64>(left, buf.size()));
    if (r <= 0) {
      ok = false;
      break;
    }
    ok = send_all(sock, buf.data(), static_cast<std::size_t>(r));
    left -= static_cast<u64>(r);
  }
  ::close(fd);
  return ok;
}

void remove_ckpt_dir(const std::string& dir) {
  for (const std::string& f : files_in(dir)) ::unlink((dir + "/" + f).c_str());
  ::rmdir(dir.c_str());
}

struct FdGuard {
  int fd;
  ~FdGuard() {
    if (fd >= 0) tls::close(fd);
  }
};

}  // namespace

// ---- Primary: the seed server ---------------------------------------------------

void Engine::serve_seed() {
  Seeding& sd = *seed_;
  tls::Acceptor acc("seed", tls::Chan::SEED, tls::MEMBER);
  while (!sd.stop.load()) {
    pollfd p[2] = {{sd.listen_fd, POLLIN, 0}, {acc.fd(), POLLIN, 0}};
    if (::poll(p, 2, 200) > 0 && p[0].revents) {
      sockaddr_in peer{};
      socklen_t len = sizeof(peer);
      const int a = ::accept4(sd.listen_fd, reinterpret_cast<sockaddr*>(&peer), &len, SOCK_CLOEXEC | SOCK_NONBLOCK);
      if (a >= 0) acc.add(a, peer.sin_addr.s_addr);
    }
    tls::Acceptor::Ready ready;
    if (!acc.take(ready)) continue;
    const int c = ready.fd;
    ::fcntl(c, F_SETFL, ::fcntl(c, F_GETFL) & ~O_NONBLOCK);
    set_timeouts(c, 60);
    SeedRequest req;
    SeedHeader h{};
    std::memcpy(h.magic, kSeedMagic, 8);
    std::memcpy(h.space_uuid, uuid_.data(), 16);
    if (!recv_all(c, &req, 8) || std::memcmp(req.magic, kSeedMagic, 8) != 0 ||
        !recv_all(c, reinterpret_cast<char*>(&req) + 8, sizeof(req) - 8)) {
      tls::close(c);
      continue;
    }
    static const u8 zero[16] = {};
    Uuid history{};
    {
      std::lock_guard<std::mutex> g(sd.history->mu);
      if (sd.history->known) history = sd.history->id;
    }
    u64 seq;
    {
      std::lock_guard<std::mutex> g(sd.mu);
      seq = sb_.active_ckpt;
      h.seq = seq;
      h.next_lease = sb_.next_lease;
      h.term = sb_.term;
      h.lease_authority = cfg_.lease_authority;
      std::memcpy(h.history, history.data(), 16);
      if (std::memcmp(req.space_uuid, zero, 16) != 0 &&
          std::memcmp(req.space_uuid, uuid_.data(), 16) != 0) {
        h.status = 1;
      } else if (req.lease_authority == 0 || req.lease_authority != cfg_.lease_authority) {
        h.status = 4;
      } else if (!authority_established_() && (standby_() || sb_.lease_authority != cfg_.lease_authority)) {
        h.status = 3;  // a standby that has not verified its authority yet (L1-E)
      } else if (seq == 0) {
        h.status = 2;
      } else if (cfg_.seed_gate && !cfg_.seed_gate()) {
        h.status = 3;  // NOT READY not yet on record: the standby retries
      } else if (history == Uuid{}) {
        h.status = 3;  // a standby that has not met its primary yet
      } else {
        // Keep this checkpoint, and the WAL from its start, until the
        // standby has caught up past it (or for an hour).
        ++sd.ckpt_pins[seq];
        std::optional<Manifest> m = read_manifest(cfg_.data_dir, seq);
        for (u16 s = 0; m && s < sd.wal_pin.size() && s < m->start_lsn.size(); ++s) {
          u64 pin = m->start_lsn[s];
          if (sd.wal_pin[s] == 0 || pin < sd.wal_pin[s]) sd.wal_pin[s] = pin;
        }
        sd.wal_pin_until = std::chrono::steady_clock::now() + std::chrono::hours(1);
      }
    }
    if (h.status != 0) {
      send_all(c, &h, sizeof(h));
      tls::close(c);
      continue;
    }
    const std::string dir = ckpt_dir(cfg_.data_dir, seq);
    std::vector<std::string> files = files_in(dir);
    h.n_files = static_cast<u32>(files.size());
    bool ok = send_all(c, &h, sizeof(h));
    for (const std::string& f : files) {
      if (!ok) break;
      ok = send_file(c, dir, f);
    }
    u8 done = 0;
    if (ok) ok = recv_all(c, &done, 1);  // the standby has written and synced it all
    std::fprintf(stderr, "snc: seed of checkpoint %llu %s\n", (unsigned long long)seq,
                 ok ? "sent" : "failed");
    tls::close(c);
    std::lock_guard<std::mutex> g(sd.mu);
    if (--sd.ckpt_pins[seq] == 0) {
      sd.ckpt_pins.erase(seq);
      for (std::size_t i = 0; i < sd.deferred.size(); ++i) {
        if (sd.deferred[i] != seq) continue;
        remove_ckpt_dir(ckpt_dir(cfg_.data_dir, seq));
        sd.deferred.erase(sd.deferred.begin() + static_cast<long>(i));
        break;
      }
    }
  }
}

// ---- Standby: fetching a seed ------------------------------------------------

void Engine::seed_fetch() {
  const std::string& dir = cfg_.data_dir;
  const std::string& from = cfg_.seed_from;
  auto colon = from.rfind(':');
  if (colon == std::string::npos) throw std::runtime_error("seed_from takes host:port");
  std::string host = from.substr(0, colon), port = from.substr(colon + 1);
  addrinfo hints{};
  hints.ai_family = AF_INET;
  hints.ai_socktype = SOCK_STREAM;
  addrinfo* res = nullptr;
  if (::getaddrinfo(host.c_str(), port.c_str(), &hints, &res) != 0 || res == nullptr) {
    throw std::runtime_error("seed: cannot resolve " + from);
  }
  if (!tls::may_dial(reinterpret_cast<sockaddr_in*>(res->ai_addr)->sin_addr.s_addr)) {
    ::freeaddrinfo(res);
    throw std::runtime_error("seed: " + from + " is not loopback, and without --tls-dir every channel is loopback only");
  }
  int c = -1;
  SeedHeader h;
  // Status 3: the primary is recording NOT READY with its witnesses before
  // it serves a seed (docs/SYNC_READINESS.md 4): ask again, for a minute.
  for (int round = 0; round < 300; ++round) {
    // The primary may still be starting: retry for a while.
    for (int attempt = 0; attempt < 600; ++attempt) {
      c = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
      if (::connect(c, res->ai_addr, res->ai_addrlen) == 0) break;
      ::close(c);
      c = -1;
      ::usleep(100000);
    }
    if (c < 0) break;
    std::string why;
    if (tls::on() && !tls::handshake(c, false, tls::Chan::SEED, 0, cfg_.seed_from_name, 1000, nullptr, &why)) {
      ::close(c);
      ::freeaddrinfo(res);
      throw std::runtime_error("seed: TLS to " + from + ": " + why);
    }
    set_timeouts(c, 60);
    SeedRequest req{};
    std::memcpy(req.magic, kSeedMagic, 8);
    std::memcpy(req.space_uuid, cfg_.init_uuid.data(), 16);
    req.lease_authority = cfg_.lease_authority;
    if (!send_all(c, &req, sizeof(req)) || !recv_all(c, &h, sizeof(h)) ||
        std::memcmp(h.magic, kSeedMagic, 8) != 0) {
      tls::close(c);
      ::freeaddrinfo(res);
      throw std::runtime_error("seed: no answer from " + from);
    }
    if (h.status != 3) break;
    tls::close(c);
    c = -1;
    ::usleep(200000);
  }
  ::freeaddrinfo(res);
  if (c < 0) throw std::runtime_error("seed: cannot connect to " + from + " (or it never served a seed)");
  FdGuard guard{c};
  if (h.status != 0) {
    throw std::runtime_error(h.status == 1   ? "seed: the primary is another space"
                             : h.status == 4 ? "seed: the primary names another lease authority (L1-E)"
                                             : "seed: the primary has no checkpoint yet");
  }
  if (h.lease_authority == 0 || h.lease_authority != cfg_.lease_authority) {
    throw std::runtime_error("seed: the primary names another lease authority (L1-E)");
  }
  if (h.term > kMaxTerm) throw std::runtime_error("seed: the primary's term is not a valid one");
  // AD-1 on the source's counter: a block source's next_lease is above 2^32.
  if (h.next_lease > 1 && h.next_lease <= kFirstBlockLease) {
    throw std::runtime_error("seed: the primary minted IDs from its own counter (AD-1): not seeded from it");
  }
  if (cfg_.init_uuid != Uuid{} && std::memcmp(h.space_uuid, cfg_.init_uuid.data(), 16) != 0) {
    throw std::runtime_error("seed: the primary is another space");
  }
  const std::string cdir = ckpt_dir(dir, h.seq);
  make_dirs(cdir);
  std::vector<u8> buf(1u << 20);
  u64 total = 0;
  for (u32 i = 0; i < h.n_files; ++i) {
    SeedFile f;
    std::string name;
    if (!recv_all(c, &f, sizeof(f)) || f.name_len == 0 || f.name_len > 255) {
      throw std::runtime_error("seed: transfer failed");
    }
    name.resize(f.name_len);
    if (!recv_all(c, name.data(), name.size()) || name.find('/') != std::string::npos) {
      throw std::runtime_error("seed: transfer failed");
    }
    std::string path = cdir + "/" + name;
    int fd = ::open(path.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) storage_fatal("seed: cannot create " + path);
    u64 left = f.size;
    while (left > 0) {
      std::size_t n = static_cast<std::size_t>(std::min<u64>(left, buf.size()));
      if (!recv_all(c, buf.data(), n)) throw std::runtime_error("seed: transfer failed");
      if (::write(fd, buf.data(), n) != static_cast<ssize_t>(n)) storage_fatal("seed: write failed");
      left -= n;
    }
    if (::fsync(fd) != 0) storage_fatal("seed: fsync failed");
    ::close(fd);
    total += f.size;
  }
  fsync_dir(cdir);
  fsync_dir(dir + "/ckpt");
  History hist;
  std::memcpy(hist.id.data(), h.history, 16);
  if (hist.id == Uuid{}) storage_fatal("seed: the primary sent no history (AFR-R-33)");
  write_history(dir, hist);
  write_lease_authority(dir, h.lease_authority);
  // The empty log the checkpoint asks for (rule E, docs/RUST_STAGE2_DESIGN.md).
  const std::optional<Manifest> m = read_manifest(dir, h.seq);
  if (!m) throw std::runtime_error("seed: transfer failed");
  WalConfig wc;
  wc.data_dir = dir;
  std::memcpy(wc.uuid.data(), h.space_uuid, 16);
  wc.segment_bytes = cfg_.wal_segment_bytes;
  wc.direct = cfg_.wal_direct;
  for (u16 s = 0; s < m->start_lsn.size(); ++s) WalStream(wc, s, m->start_lsn[s]);
  // Only now does the directory become a space: a crash before this leaves
  // no superblock, and the next start fetches again.
  Uuid uuid;
  std::memcpy(uuid.data(), h.space_uuid, 16);
  Superblock sb = new_superblock(uuid);
  sb.next_lease = h.next_lease;
  sb.active_ckpt = h.seq;
  sb.term = h.term;
  sb.lease_authority = h.lease_authority;
  sb.generation = 1;
  init_superblock_files(dir, cfg_.sb_placement_unchecked);
  write_superblock(dir, sb);
  u8 done = 1;
  send_all(c, &done, 1);
  std::fprintf(stderr, "snc: seeded from %s: checkpoint %llu, %u files, %.1f MiB\n", from.c_str(),
               (unsigned long long)h.seq, h.n_files, total / 1048576.0);
}

}  // namespace snc
