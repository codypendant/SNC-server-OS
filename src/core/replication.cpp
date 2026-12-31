#include "replication.h"

#include "snc/snc.h"
#include "snc/sri.h"

#include <atomic>
#include <utility>

#include <arpa/inet.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <sched.h>
#include <sys/epoll.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cerrno>
#include <thread>
#include <cstdio>
#include <cstring>

namespace snc::repl {

namespace {
std::atomic<bool> g_debug_pause{false};
std::atomic<bool> g_debug_stall_reads{false};
}  // namespace

void set_debug_pause(bool on) { g_debug_pause.store(on); }
void set_debug_stall_reads(bool on) { g_debug_stall_reads.store(on); }
bool debug_paused() { return g_debug_pause.load(std::memory_order_relaxed); }

namespace {

constexpr u64 kRetryNs = 100'000'000;  // reconnect every 100 ms
// The largest group the engine writes has 3 records. A larger one needs a higher limit on every standby first.
constexpr u32 kGroupRecords = 4;
constexpr std::size_t kReceiveBuffer = 5u << 20;  // room for the largest group
constexpr std::size_t kReceiveTurn = 1u << 20;    // read in one poll
static_assert(kReceiveBuffer >= kGroupRecords * (sizeof(WalRecord) + kMaxPayload + 7));

void set_nonblock(int fd) { ::fcntl(fd, F_SETFL, ::fcntl(fd, F_GETFL) | O_NONBLOCK); }

void set_nodelay(int fd) {
  int one = 1;
  ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
}

// Writes as much of [p, p + n) as the socket takes. Returns bytes written,
// or -1 if the connection failed.
long write_some(int fd, const u8* p, std::size_t n) {
  std::size_t done = 0;
  while (done < n) {
    ssize_t w = tls::send(fd, p + done, n - done);
    if (w > 0) {
      done += static_cast<std::size_t>(w);
      continue;
    }
    if (w < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) break;
    if (w < 0 && errno == EINTR) continue;
    return -1;
  }
  return static_cast<long>(done);
}

// Wakes the shard from its idle sleep when `fd` is readable. A closed fd
// leaves the set by itself.
void watch(int epfd, int fd) {
  if (epfd < 0 || fd < 0) return;
  epoll_event ev{};
  ev.events = EPOLLIN;
  ev.data.fd = fd;
  ::epoll_ctl(epfd, EPOLL_CTL_ADD, fd, &ev);
}

}  // namespace

u32 slot_map_crc(const SlotMap& m) {
  return crc32c(m.owner.data(), m.owner.size() * sizeof(m.owner[0]), m.n_shards + (m.epoch - 1));
}

// ---- Sender -------------------------------------------------------------------

namespace {
Hello make_hello(const Sender::Config& cfg) {
  Hello h{};
  std::memcpy(h.magic, kMagic, 8);
  std::memcpy(h.space_uuid, cfg.uuid.data(), 16);
  h.shard = cfg.shard;
  h.n_shards = cfg.n_shards;
  h.slot_crc = cfg.slot_crc;
  h.term = cfg.term;
  std::memcpy(h.history, cfg.history.data(), 16);
  h.lease_authority = cfg.lease_authority;
  return h;
}
}  // namespace

Sender::Sender(const Config& cfg) : cfg_(cfg), next_expected_(cfg.start_lsn), hello_(make_hello(cfg)) {}

bool probe_standby(const Sender::Config& cfg, int ms, HelloAck& ack) {
  addrinfo hints{}, *res = nullptr;
  hints.ai_family = AF_INET;
  hints.ai_socktype = SOCK_STREAM;
  const std::string port = std::to_string(cfg.port);
  if (::getaddrinfo(cfg.host.c_str(), port.c_str(), &hints, &res) != 0 || res == nullptr) return false;
  const bool dial = tls::may_dial(reinterpret_cast<sockaddr_in*>(res->ai_addr)->sin_addr.s_addr);
  int fd = dial ? ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0) : -1;
  timeval tv{ms / 1000, (ms % 1000) * 1000};
  bool ok = fd >= 0 && ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv)) == 0 &&
            ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv)) == 0 &&
            ::connect(fd, res->ai_addr, res->ai_addrlen) == 0;
  ::freeaddrinfo(res);
  if (ok && tls::on()) ok = tls::handshake(fd, false, tls::Chan::REPL, 0, cfg.name, ms, nullptr, nullptr);
  const Hello h = make_hello(cfg);
  for (std::size_t off = 0; ok && off < sizeof(h);) {
    const ssize_t w = tls::send(fd, reinterpret_cast<const u8*>(&h) + off, sizeof(h) - off);
    ok = w > 0;
    off += ok ? static_cast<std::size_t>(w) : 0;
  }
  for (std::size_t off = 0; ok && off < sizeof(ack);) {
    const ssize_t r = tls::recv(fd, reinterpret_cast<u8*>(&ack) + off, sizeof(ack) - off);
    ok = r > 0;
    off += ok ? static_cast<std::size_t>(r) : 0;
  }
  if (fd >= 0) tls::close(fd);
  return ok && std::memcmp(ack.magic, kMagic, 8) == 0;
}

Sender::~Sender() {
  stop_disk();
  if (job_) tls::drop(job_);
  else if (fd_ >= 0) tls::close(fd_);
}

// ---- Catch-up from WAL files ----------------------------------------------------

namespace {
constexpr std::size_t kDiskFrame = 1u << 20;      // records per frame read from disk
constexpr std::size_t kDiskQueued = 16u << 20;    // read ahead at most this much

// Process-wide catch-up reader gauges (snc::repl_disk_gauges, RESOURCES).
std::atomic<u64> g_readers_live{0}, g_queued{0}, g_queued_hwm{0}, g_started{0}, g_stopped_on_cancel{0};

void queued_add(u64 n) {
  const u64 now = g_queued.fetch_add(n, std::memory_order_relaxed) + n;
  u64 hwm = g_queued_hwm.load(std::memory_order_relaxed);
  while (now > hwm && !g_queued_hwm.compare_exchange_weak(hwm, now, std::memory_order_relaxed)) {
  }
}
void queued_sub(u64 n) { g_queued.fetch_sub(n, std::memory_order_relaxed); }
}  // namespace

Sender::DiskRead::~DiskRead() { queued_sub(bytes); }

bool leave_shard_cpu(const std::vector<int>& cpus) {
  cpu_set_t set;
  CPU_ZERO(&set);
  for (int c : cpus) {
    if (c >= 0 && c < CPU_SETSIZE) CPU_SET(c, &set);
  }
  // No set given: the main thread's, which no shard pins.
  if (CPU_COUNT(&set) == 0 && sched_getaffinity(::getpid(), sizeof(set), &set) != 0) return false;
  const int rc = pthread_setaffinity_np(pthread_self(), sizeof(set), &set);
  if (rc != 0) errno = rc;
  return rc == 0;
}

void Sender::start_disk(u64 from, u64 to, u32 verify_crc) {
  auto d = std::make_shared<DiskRead>();
  disk_ = d;
  disk_to_ = to;
  // A ping waits for the frame ahead of it: at the catch-up rate, at most one ping interval.
  const u64 rate = cfg_.catchup_bytes_per_s;
  const u64 frame = rate ? std::min<u64>(kDiskFrame, rate / (1'000'000'000 / kPingNs)) : kDiskFrame;
  std::thread([d, frame, prev = stopping_, dir = cfg_.data_dir, shard = cfg_.shard, uuid = cfg_.uuid, from, to,
               verify_crc, cpus = cfg_.reader_cpus]() mutable {
    // Not on the shard's core, which this thread inherited, and behind
    // the shards wherever it runs: on the process's own CPUs, never on
    // CPUs outside them (docs/CPU_PLACEMENT_R1.md D1).
    if (!leave_shard_cpu(cpus)) {
      std::fprintf(stderr, "snc: shard %u: catch-up reader cannot leave the shard's CPU (%s); it stays there\n",
                   shard, std::strerror(errno));
    }
    ::setpriority(PRIO_PROCESS, static_cast<id_t>(::gettid()), 10);
    g_started.fetch_add(1, std::memory_order_relaxed);
    auto cancelled = [&] { return d->cancel.load(std::memory_order_relaxed); };
    if (prev) {
      std::unique_lock<std::mutex> g(prev->mu);
      prev->cv.wait(g, [&] { return prev->done || cancelled(); });
    }
    prev.reset();
    {
      std::lock_guard<std::mutex> g(d->mu);
      if (cancelled()) {
        d->ok = false;
        d->done = true;
        d->cv.notify_all();
        return;
      }
      d->reading = true;
    }
    g_readers_live.fetch_add(1, std::memory_order_relaxed);
    std::vector<u8> f;
    u64 first = 0, last = 0;
    bool checking = verify_crc != 0, bad = false;
    // Cancellation means stop producing (docs/BASELINE_READINESS.md B3):
    // once stop_disk() has run, this reader reads, allocates and queues
    // nothing more.
    auto push = [&] {
      if (f.empty()) return true;
      RecordsHeader h{static_cast<u32>(f.size() - sizeof(RecordsHeader)), 0, first, last};
      std::memcpy(f.data(), &h, sizeof(h));
      std::unique_lock<std::mutex> g(d->mu);
      d->cv.wait(g, [&] { return d->bytes < kDiskQueued || cancelled(); });
      if (cancelled()) return false;
      d->bytes += f.size();
      queued_add(f.size());
      d->frames.push_back(std::move(f));
      f.clear();
      return true;
    };
    bool ok = read_stream_range(dir, shard, checking ? from - 1 : from, to, uuid,
                                [&](const u8* rec, u32 len) {
      if (bad || cancelled()) return false;
      if (checking) {
        u32 crc;
        std::memcpy(&crc, rec, 4);  // WalRecord::crc32c
        bad = crc != verify_crc;
        checking = false;
        return !bad;
      }
      if (f.empty()) {
        f.resize(sizeof(RecordsHeader));
        std::memcpy(&first, rec + offsetof(WalRecord, lsn), 8);
      }
      std::memcpy(&last, rec + offsetof(WalRecord, lsn), 8);
      f.insert(f.end(), rec, rec + len);
      // Cut frames only between atomic groups: the standby applies whole frames.
      u16 flags;
      std::memcpy(&flags, rec + offsetof(WalRecord, flags), 2);
      if (f.size() >= frame && !(flags & kRecGroupNext)) return push();
      return true;
    }, [&] {
      while (g_debug_stall_reads.load(std::memory_order_relaxed)) {  // a stalled read
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
      }
      return cancelled();
    });
    if (!bad && !cancelled()) push();
    if (cancelled()) g_stopped_on_cancel.fetch_add(1, std::memory_order_relaxed);
    std::vector<u8>().swap(f);
    g_readers_live.fetch_sub(1, std::memory_order_relaxed);
    std::lock_guard<std::mutex> g(d->mu);
    d->ok = ok && !bad;
    d->diverged = bad;
    d->done = true;
    d->cv.notify_all();
  }).detach();
}

void Sender::stop_disk() {
  if (disk_) {
    std::lock_guard<std::mutex> g(disk_->mu);
    disk_->cancel.store(true, std::memory_order_relaxed);
    disk_->cv.notify_all();
    queued_sub(disk_->bytes);
    disk_->bytes = 0;
    disk_->frames.clear();
    if (disk_->reading && !disk_->done) stopping_ = disk_;
  }
  if (stopping_ && stopping_ != disk_) {
    // Wakes a reader of disk_ still waiting for it.
    std::lock_guard<std::mutex> g(stopping_->mu);
    stopping_->cv.notify_all();
  }
  disk_.reset();
  disk_frame_.clear();
  disk_off_ = 0;
}

// Sends frames read from disk. Returns true once the catch-up is complete
// (the link may then go on to memory), false while it is still going or the
// link failed.
void Sender::apply_verified(bool& advanced) {
  if (verify_ack_ > acked_) {
    acked_ = verify_ack_;
    advanced = true;
  }
  link_acked_ = std::max(link_acked_, verify_ack_);
  verify_ack_ = 0;
}

bool Sender::send_disk(u64 now_ns, bool& advanced) {
  const u64 rate = cfg_.catchup_bytes_per_s;
  if (rate) {
    // Refill, holding at most 10 ms worth.
    if (disk_refill_ns_ == 0) disk_refill_ns_ = now_ns;
    u64 dt = now_ns - disk_refill_ns_;
    u64 add = dt * rate / 1000000000ull;
    if (add) {
      disk_tokens_ = std::min(disk_tokens_ + add, std::max<u64>(rate / 100, 64u << 10));
      disk_refill_ns_ += add * 1000000000ull / rate;
    }
  }
  while (true) {
    if (disk_off_ < disk_frame_.size()) {
      std::size_t n = disk_frame_.size() - disk_off_;
      if (rate) {
        if (disk_tokens_ == 0) {
          progress_ns_ = now_ns;  // our own pacing, not the standby's silence
          return false;  // over the rate: wait for tokens
        }
        n = std::min<std::size_t>(n, disk_tokens_);
      }
      long w = write_some(fd_, disk_frame_.data() + disk_off_, n);
      if (w < 0) {
        close_link(now_ns);
        return false;
      }
      disk_off_ += static_cast<std::size_t>(w);
      stats_.bytes_sent += static_cast<u64>(w);
      stats_.disk_bytes += static_cast<u64>(w);
      if (w > 0) sent_frame(disk_frame_);
      if (rate) disk_tokens_ -= static_cast<u64>(w);
      if (disk_off_ < disk_frame_.size()) {
        // Stopped by our rate, not by a full socket: our pacing.
        if (rate && disk_tokens_ == 0) progress_ns_ = now_ns;
        return false;  // socket full or out of tokens
      }
      ++stats_.frames_sent;
      if (now_ns >= ping_at_) return false;  // a ping goes next, between frames
    }
    bool done, ok, div;
    {
      std::lock_guard<std::mutex> g(disk_->mu);
      if (!disk_->frames.empty()) {
        disk_frame_ = std::move(disk_->frames.front());
        disk_->frames.pop_front();
        disk_->bytes -= disk_frame_.size();
        queued_sub(disk_frame_.size());
        disk_->cv.notify_all();
        disk_off_ = 0;
        apply_verified(advanced);  // the reader checked the tail before the first frame
        continue;
      }
      done = disk_->done;
      ok = disk_->ok;
      div = disk_->diverged;
    }
    if (!done) return false;
    stop_disk();
    if (div) {
      diverged(now_ns, 0);
      return false;
    }
    if (ok) apply_verified(advanced);
    if (!ok) {
      std::fprintf(stderr,
                   "snc: standby shard %u needs WAL records no longer on disk: reseed it\n",
                   cfg_.shard);
      lost_ = true;
      close_link(now_ns);
      return false;
    }
    // Records dropped from memory while this ran are on disk too.
    if (mem_first() > disk_to_) {
      start_disk(disk_to_, mem_first());
      continue;
    }
    return true;
  }
}

void Sender::on_flush(const u8* recs, u32 len, u64 first_lsn, u64 last_lsn) {
  if (len == 0) return;
  Chunk c;
  c.first_lsn = first_lsn;
  c.last_lsn = last_lsn;
  c.bytes.resize(sizeof(RecordsHeader) + len);
  RecordsHeader h{len, 0, first_lsn, last_lsn};
  std::memcpy(c.bytes.data(), &h, sizeof(h));
  std::memcpy(c.bytes.data() + sizeof(h), recs, len);
  retained_ += c.bytes.size();
  chunks_.push_back(std::move(c));
  next_expected_ = last_lsn + 1;
  // Over budget: drop the oldest records from memory. Every dropped chunk's
  // flush has completed (one is in flight at a time), so the standby can
  // still get them from disk.
  bool restart = false;
  u64 unsent_from = 0;
  while (retained_ > cfg_.retain_bytes && chunks_.size() > 1) {
    if (state_ == State::LIVE && !disk_ && send_chunk_ == 0 && chunks_.front().last_lsn > acked_) {
      if (send_off_ > 0 || partial_off_ < partial_.size()) restart = true;
      else if (unsent_from == 0) unsent_from = chunks_.front().first_lsn;
    }
    retained_ -= chunks_.front().bytes.size();
    chunks_.pop_front();
    if (send_chunk_ > 0) --send_chunk_;
    else send_off_ = 0;
  }
  stats_.retained_bytes = retained_;
  if (restart) {
    // A frame half sent is gone: start over from the standby's handshake.
    close_link(sri_now_ns());
  } else if (unsent_from != 0) {
    // Live, with unsent records gone from memory: send them from disk first.
    start_disk(unsent_from, mem_first());
  }
}

void Sender::trim() {
  while (!chunks_.empty() && chunks_.front().last_lsn <= acked_ && send_chunk_ > 0) {
    retained_ -= chunks_.front().bytes.size();
    chunks_.pop_front();
    --send_chunk_;
  }
  stats_.retained_bytes = retained_;
}

void Sender::sent_frame(const std::vector<u8>& frame) {
  // The standby owes acks up to the end of any frame it has begun to get.
  RecordsHeader h;
  std::memcpy(&h, frame.data(), sizeof(h));
  if (h.kind == kFrameRecords && h.last_lsn > owed_) owed_ = h.last_lsn;
}

void Sender::close_link(u64 now_ns) {
  stop_disk();
  owed_ = 0;
  if (state_ == State::LIVE && verify_ack_ == 0) left_acked_ = link_acked_;
  link_acked_ = 0;
  if (job_) tls::drop(job_);
  else if (fd_ >= 0) tls::close(fd_);
  fd_ = -1;
  if (state_ == State::LIVE) down_since_ = now_ns;
  state_ = State::DOWN;
  retry_at_ = now_ns + kRetryNs;
  in_len_ = 0;
  partial_.clear();
  partial_off_ = 0;
  echo_.clear();
  echo_off_ = 0;
  echo_ts_ = 0;
  proven_sent_ = false;
  ping_sent_ = ping_acked_ = 0;
  pinged_ = false;
}

void Sender::start_connect(u64 now_ns) {
  if (down_since_ == 0) down_since_ = now_ns;
  addrinfo hints{};
  hints.ai_family = AF_INET;
  hints.ai_socktype = SOCK_STREAM;
  addrinfo* res = nullptr;
  std::string port = std::to_string(cfg_.port);
  if (::getaddrinfo(cfg_.host.c_str(), port.c_str(), &hints, &res) != 0 || res == nullptr) {
    retry_at_ = now_ns + kRetryNs;
    return;
  }
  ip_ = reinterpret_cast<sockaddr_in*>(res->ai_addr)->sin_addr.s_addr;
  if (!tls::may_dial(ip_)) {
    ::freeaddrinfo(res);
    tls::log_refusal("replication", ip_, "plaintext mode dials loopback only");
    retry_at_ = now_ns + 10 * kRetryNs;
    return;
  }
  fd_ = ::socket(AF_INET, SOCK_STREAM, 0);
  set_nonblock(fd_);
  set_nodelay(fd_);
  int r = ::connect(fd_, res->ai_addr, res->ai_addrlen);
  ::freeaddrinfo(res);
  if (r != 0 && errno != EINPROGRESS) {
    close_link(now_ns);
    return;
  }
  if (tls::on()) {
    job_ = tls::connect(fd_, tls::Chan::REPL, cfg_.name, 1000);
    state_ = State::TLS;
  } else {
    state_ = State::CONNECTING;
    watch(cfg_.epoll_fd, fd_);
  }
  hello_off_ = 0;
  progress_ns_ = now_ns;
  ++stats_.connects;
}

void Sender::diverged(u64 now_ns, u64 lsn) {
  std::fprintf(stderr,
               "snc: standby shard %u has records this primary does not%s%llu (a primary crash "
               "lost them after shipping): reseed it\n",
               cfg_.shard, lsn ? " past LSN " : "", (unsigned long long)lsn);
  lost_ = true;
  close_link(now_ns);
}

// Finds where to resume for a standby that lacks `next_lsn` and up, after
// checking that its last record (crc `tail_crc`) is ours.
void Sender::position_at(u64 next_lsn, u32 tail_crc, u64 now_ns) {
  partial_.clear();
  partial_off_ = 0;
  send_chunk_ = 0;
  send_off_ = 0;
  if (next_lsn > next_expected_) {
    diverged(now_ns, next_expected_ - 1);
    return;
  }
  const u64 tail = next_lsn - 1;
  if (tail != 0 && tail_crc != 0 && tail >= mem_first()) {
    // Its last record is in memory: check it here.
    for (const Chunk& c : chunks_) {
      if (tail < c.first_lsn || tail > c.last_lsn) continue;
      std::size_t off = sizeof(RecordsHeader);
      while (off < c.bytes.size()) {
        WalRecord r;
        std::memcpy(&r, c.bytes.data() + off, sizeof(r));
        if (r.lsn == tail) {
          if (r.crc32c != tail_crc) return diverged(now_ns, tail - 1);
          break;
        }
        off += r.total_len;
      }
      break;
    }
  } else if (tail != 0 && tail_crc != 0) {
    // On disk: the reader checks it before sending anything.
    start_disk(next_lsn, mem_first(), tail_crc);
    return;
  }
  if (next_lsn < mem_first()) {
    // Older than what memory holds: from disk first, then memory.
    start_disk(next_lsn, mem_first());
    return;
  }
  while (send_chunk_ < chunks_.size() && chunks_[send_chunk_].last_lsn < next_lsn) ++send_chunk_;
  if (send_chunk_ == chunks_.size()) return;  // nothing retained it lacks; send live from here
  Chunk& c = chunks_[send_chunk_];
  if (c.first_lsn == next_lsn) return;
  // Resume inside the chunk: skip whole records up to next_lsn.
  std::size_t off = sizeof(RecordsHeader);
  while (off < c.bytes.size()) {
    WalRecord r;
    std::memcpy(&r, c.bytes.data() + off, sizeof(r));
    if (r.lsn == next_lsn) break;
    off += r.total_len;
  }
  RecordsHeader h{static_cast<u32>(c.bytes.size() - off), 0, next_lsn, c.last_lsn};
  partial_.resize(sizeof(h) + h.len);
  std::memcpy(partial_.data(), &h, sizeof(h));
  std::memcpy(partial_.data() + sizeof(h), c.bytes.data() + off, h.len);
  ++send_chunk_;  // the partial frame replaces this chunk
}

bool Sender::read_acks(u64 now_ns) {
  bool advanced = false;
  while (true) {
    ssize_t r = tls::recv(fd_, in_ + in_len_, sizeof(in_) - in_len_);
    if (r == 0 || (r < 0 && errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR)) {
      close_link(now_ns);
      return advanced;
    }
    if (r < 0) return advanced;
    in_len_ += static_cast<std::size_t>(r);
    if (state_ == State::HELLO) {
      if (in_len_ < sizeof(HelloAck)) continue;
      HelloAck a;
      std::memcpy(&a, in_, sizeof(a));
      std::memmove(in_, in_ + sizeof(a), in_len_ - sizeof(a));
      in_len_ -= sizeof(a);
      if (std::memcmp(a.magic, kMagic, 8) != 0 || a.status != 0 || a.lease_authority == 0 ||
          a.lease_authority != cfg_.lease_authority) {
        std::fprintf(stderr, "snc: standby refused shard %u (%s)\n", cfg_.shard,
                     std::memcmp(a.magic, kMagic, 8) != 0 ? "another replication version: a mixed pair does not run"
                     : a.status == kRefusedTerm        ? "this primary's term is older: it was replaced"
                     : a.status == kRefusedHistory   ? "it holds another history than this primary: reseed it"
                     : a.status == kRefusedAuthority || (a.status == 0 && std::memcmp(a.magic, kMagic, 8) == 0)
                         ? "it names another lease authority than this primary"
                         : "another space or shard count, or a copy from before the count changed: reseed it");
        if (a.status == kRefusedTerm) fenced_ = true;
        close_link(now_ns);
        retry_at_ = now_ns + 10 * kRetryNs;
        return advanced;
      }
      if (cfg_.authority != nullptr) {
        std::lock_guard<std::mutex> g(cfg_.authority->mu);
        if (!cfg_.authority->established) {
          cfg_.authority->establish();
          cfg_.authority->established = true;
        }
      }
      verify_ack_ = 0;
      link_acked_ = 0;
      link_from_ = next_expected_ - 1;
      // Below what this primary already counted as acknowledged: the
      // standby lost records it had acked (docs/SYNC_READINESS.md 4).
      if (a.next_lsn > 0 && a.next_lsn - 1 < acked_) {
        std::fprintf(stderr,
                     "snc: standby shard %u came back at LSN %llu, below the acknowledged %llu: "
                     "not ready until it catches up\n",
                     cfg_.shard, (unsigned long long)(a.next_lsn - 1), (unsigned long long)acked_);
        regressed_ = true;
      }
      position_at(a.next_lsn, a.last_crc, now_ns);
      if (lost_) return advanced;
      // It already has up to next_lsn - 1 durably: those count as acked once
      // they are known to be ours (at once, unless the disk reader checks).
      verify_ack_ = a.next_lsn > 0 ? a.next_lsn - 1 : 0;
      if (!disk_) apply_verified(advanced);
      state_ = State::LIVE;
      down_since_ = 0;
      progress_ns_ = now_ns;
      ping_at_ = now_ns;
    }
    while (in_len_ >= sizeof(Ack)) {
      Ack k;
      std::memcpy(&k, in_, sizeof(k));
      std::memmove(in_, in_ + sizeof(k), in_len_ - sizeof(k));
      in_len_ -= sizeof(k);
      if (verify_ack_ == 0) {  // else its tail is not yet known to be ours
        if (k.durable_lsn > acked_) {
          acked_ = k.durable_lsn;
          advanced = true;
        }
        link_acked_ = std::max(link_acked_, k.durable_lsn);
      }
      if (k.lease_ts != 0 && in_sync_ && link_acked_ >= link_from_) {
        // From processing, not from the poll's earlier clock sample.
        lease_until_ = std::max(lease_until_, lease_now() + k.lease_ns);
        echo_ts_ = std::max(echo_ts_, k.lease_ts);
      }
      if (k.ping_ts != 0 && state_ == State::LIVE) {
        auth_until_ = std::max(auth_until_, k.ping_ts + kLeaseNs / 10 * 9);
        if (k.ping_ts > ping_acked_) {
          ping_acked_ = k.ping_ts;
          pinged_ = true;
        }
      }
    }
  }
}

bool Sender::poll(u64 now_ns) {
  if (fenced_) return false;
  if (lost_) {
    if (fd_ >= 0) close_link(now_ns);  // so a sync primary times out and degrades
    return false;
  }
  bool advanced = false;
  switch (state_) {
    case State::DOWN:
      if (now_ns >= retry_at_) start_connect(now_ns);
      return false;
    case State::TLS:
      if (job_->state() == tls::Job::RUNNING) return false;
      if (job_->state() != tls::Job::OK) {
        tls::log_refusal("replication", ip_, job_->why());
        job_.reset();  // the handshake thread closed it
        fd_ = -1;
        close_link(now_ns);
        return false;
      }
      job_.reset();
      watch(cfg_.epoll_fd, fd_);
      state_ = State::CONNECTING;
      progress_ns_ = now_ns;
      return false;
    case State::CONNECTING: {
      // Connected once the Hello can be written.
      long w = write_some(fd_, reinterpret_cast<const u8*>(&hello_) + hello_off_,
                          sizeof(hello_) - hello_off_);
      if (w < 0) {
        close_link(now_ns);
        return false;
      }
      hello_off_ += static_cast<std::size_t>(w);
      if (hello_off_ < sizeof(hello_)) {
        if (cfg_.ack_timeout_ns != 0 && now_ns - progress_ns_ >= cfg_.ack_timeout_ns) {
          std::fprintf(stderr, "snc: standby shard %u did not answer the dial: treating it as down\n", cfg_.shard);
          close_link(now_ns);
        }
        return false;
      }
      state_ = State::HELLO;
      progress_ns_ = now_ns;
      return false;
    }
    case State::HELLO:
      advanced = read_acks(now_ns);
      if (state_ == State::HELLO && cfg_.ack_timeout_ns != 0 && now_ns - progress_ns_ >= cfg_.ack_timeout_ns) {
        std::fprintf(stderr, "snc: standby shard %u did not answer the handshake: treating it as down\n", cfg_.shard);
        close_link(now_ns);
      }
      return advanced;
    case State::LIVE:
      break;
  }
  const u64 had = link_acked_;
  advanced |= read_acks(now_ns);
  if (state_ != State::LIVE) return advanced;
  if (debug_paused()) {
    progress_ns_ = now_ns;  // paused on purpose: not a silent standby
    return advanced;
  }
  // The ack timeout measures the standby, not this primary: it runs only
  // while the standby owes an ack for a frame it has begun to get. Waiting
  // on our own disk reader, or on our catch-up rate (send_disk), is not
  // silence: both used to livelock against this timeout (BASELINE_READINESS F5, and TSan).
  // Bytes accepted by the socket are not progress: a stopped standby's
  // socket buffer would hide it for as long as it takes to fill.
  // A ping is owed too, so an idle link to a silent standby times out; a
  // ping answered counts only while no durable ack is owed.
  const bool pinged = std::exchange(pinged_, false);
  if (link_acked_ > had || ((link_acked_ >= owed_ || link_acked_ + 1 >= next_expected_) && (pinged || ping_acked_ >= ping_sent_))) {
    progress_ns_ = now_ns;
  } else if (cfg_.ack_timeout_ns != 0 && now_ns - progress_ns_ >= cfg_.ack_timeout_ns) {
    std::fprintf(stderr, "snc: standby shard %u stopped acking: treating it as down\n", cfg_.shard);
    const u64 since = progress_ns_;
    close_link(now_ns);
    down_since_ = since;
    return advanced;
  }
  // Control frames go between frames, a ping ahead of catch-up and data.
  const bool between = partial_off_ >= partial_.size() && send_off_ == 0 && disk_off_ >= disk_frame_.size();
  const bool ping = now_ns >= ping_at_;
  const bool prove = proven_ && !proven_sent_;
  if (echo_off_ < echo_.size() || (between && (ping || prove || echo_ts_ != 0))) {
    if (echo_off_ >= echo_.size()) {
      RecordsHeader h{0, kFrameLease, echo_ts_, 0};
      if (ping) {
        h = {0, kFramePing, now_ns, 0};
        ping_sent_ = now_ns;
        ping_at_ = now_ns + kPingNs;
      } else if (prove) {
        h = {0, kFrameProven, proven_lsn_, cfg_.term};
        proven_sent_ = true;
      } else {
        echo_ts_ = 0;
      }
      echo_.assign(reinterpret_cast<const u8*>(&h), reinterpret_cast<const u8*>(&h) + sizeof(h));
      echo_off_ = 0;
    }
    long w = write_some(fd_, echo_.data() + echo_off_, echo_.size() - echo_off_);
    if (w < 0) {
      close_link(now_ns);
      return advanced;
    }
    echo_off_ += static_cast<std::size_t>(w);
    if (echo_off_ < echo_.size()) return advanced;  // socket full
  }
  // Catch-up from disk first, then the resumed partial frame, then whole
  // chunks in order.
  if (disk_ && !send_disk(now_ns, advanced)) return advanced;
  while (partial_off_ < partial_.size()) {
    long w = write_some(fd_, partial_.data() + partial_off_, partial_.size() - partial_off_);
    if (w < 0) {
      close_link(now_ns);
      return advanced;
    }
    partial_off_ += static_cast<std::size_t>(w);
    stats_.bytes_sent += static_cast<u64>(w);
    if (w == 0) return advanced;
    sent_frame(partial_);
  }
  while (send_chunk_ < chunks_.size()) {
    Chunk& c = chunks_[send_chunk_];
    long w = write_some(fd_, c.bytes.data() + send_off_, c.bytes.size() - send_off_);
    if (w < 0) {
      close_link(now_ns);
      return advanced;
    }
    send_off_ += static_cast<std::size_t>(w);
    stats_.bytes_sent += static_cast<u64>(w);
    if (w > 0) sent_frame(c.bytes);
    if (send_off_ < c.bytes.size()) break;  // socket full
    ++stats_.frames_sent;
    ++send_chunk_;
    send_off_ = 0;
  }
  trim();
  return advanced;
}

// ---- Receiver -----------------------------------------------------------------

int listen_on(const std::string& host, u16 port) {
  const int fd = ::socket(AF_INET, SOCK_STREAM, 0);
  if (fd < 0) return -1;
  int one = 1;
  ::setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(port);
  if (::inet_pton(AF_INET, host.c_str(), &a.sin_addr) != 1) errno = EINVAL;
  else if (::bind(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0 && ::listen(fd, 4) == 0) return fd;
  const int e = errno;
  ::close(fd);
  errno = e;
  return -1;
}

Receiver::Receiver(const Config& cfg, Apply apply, void* ctx)
    : cfg_(cfg), apply_(apply), ctx_(ctx) {
  listen_ = cfg_.listen_fd >= 0 ? cfg_.listen_fd : listen_on(cfg_.host, cfg_.port);
  if (listen_ < 0) {
    std::fprintf(stderr, "snc: standby cannot listen on %s:%u: %s\n", cfg_.host.c_str(), cfg_.port,
                 std::strerror(errno));
    std::abort();
  }
  set_nonblock(listen_);
  watch(cfg_.epoll_fd, listen_);
  in_.resize(kReceiveBuffer);
}

Receiver::~Receiver() {
  for (Pending& p : pending_) close_pending(p);
  if (conn_ >= 0) tls::close(conn_);
  if (listen_ >= 0) ::close(listen_);
}

void Receiver::close_pending(Pending& p) {
  if (p.job) tls::drop(p.job);
  else tls::close(p.fd);
}

void Receiver::drop() {
  if (conn_ >= 0) tls::close(conn_);
  conn_ = -1;
  greeted_ = false;
  in_off_ = in_len_ = left_ = 0;
  out_.clear();
  lease_until_ = 0;
  lease_sent_ = 0;
  ping_ts_ = 0;
}

void Receiver::fence(u64 new_term) {
  drop();
  cfg_.term = new_term;
  fencing_ = true;
}

void Receiver::adopt(u64 term) {
  drop();
  cfg_.term = term;
}

bool Receiver::same_history(const u8* id) {
  if (cfg_.history == nullptr) return true;
  NodeHistory& h = *cfg_.history;
  std::lock_guard<std::mutex> g(h.mu);
  if (!h.known) {
    std::memcpy(h.id.data(), id, 16);
    h.adopt(h.id);
    h.known = true;
  }
  if (std::memcmp(h.id.data(), id, 16) == 0) return true;
  std::fprintf(stderr, "snc: standby shard %u: the primary is on another history (AFR-R-33): reseed this standby\n",
               cfg_.shard);
  return false;
}

bool Receiver::same_authority(u64 id) {
  if (cfg_.authority == nullptr) return false;
  NodeAuthority& a = *cfg_.authority;
  std::lock_guard<std::mutex> g(a.mu);
  if (id == 0 || id != a.id) {
    std::fprintf(stderr, "snc: standby shard %u: the primary names another lease authority (%016llx, here %016llx)\n",
                 cfg_.shard, (unsigned long long)id, (unsigned long long)a.id);
    return false;
  }
  return true;
}

// admit()'s answer while the primary's newer term is not this node's yet.
constexpr u32 kAdopting = ~u32{0};

u32 Receiver::admit(const Hello& h) {
  u32 status = 0;
  if (std::memcmp(h.magic, kMagic, 8) != 0 || std::memcmp(h.space_uuid, cfg_.uuid.data(), 16) != 0 ||
      h.shard != cfg_.shard || h.n_shards != cfg_.n_shards || h.slot_crc != cfg_.slot_crc) {
    status = kRefusedSpace;
  } else if (h.term < cfg_.term) {
    status = kRefusedTerm;
  } else if (h.term > kMaxTerm) {
    std::fprintf(stderr, "snc: standby shard %u: the primary's term is not a valid one\n", cfg_.shard);
    status = kRefusedSpace;
  } else if (fencing_) {
    status = kRefusedSpace;  // not a standby any more
  } else if (!same_authority(h.lease_authority)) {
    status = kRefusedAuthority;
  } else if (!same_history(h.history)) {
    status = kRefusedHistory;
  } else if (h.term > cfg_.node_term->now.load()) {
    cfg_.node_term->want(h.term);
    return kAdopting;
  } else {
    std::lock_guard<std::mutex> g(cfg_.authority->mu);
    if (!cfg_.authority->established) {
      cfg_.authority->establish();
      cfg_.authority->established = true;
    }
  }
  if (status != 0) ++stats_.refused;
  return status;
}

// A connection becomes the link only once its Hello is admitted; until then
// the current link is left alone, so a stray connect cannot drop it.
bool Receiver::serve_pending(u64 next_lsn, u32 tail_crc, u64 now_ns) {
  bool did = false;
  for (std::size_t i = 0; i < pending_.size();) {
    Pending& p = pending_[i];
    if (p.job) {
      const tls::Job::State st = p.job->state();
      if (st == tls::Job::RUNNING && now_ns < p.deadline_ns) {
        ++i;
        continue;
      }
      if (st != tls::Job::OK) {
        tls::log_refusal("replication", p.addr, st == tls::Job::RUNNING ? "handshake deadline" : p.job->why());
        close_pending(p);
        pending_.erase(pending_.begin() + static_cast<long>(i));
        continue;
      }
      p.name = p.job->peer().name;
      p.job.reset();
      watch(cfg_.epoll_fd, p.fd);
    }
    const bool whole = p.len == sizeof(Hello);  // waiting for its term to be adopted
    ssize_t r = whole ? 1 : tls::recv(p.fd, p.hello + p.len, sizeof(Hello) - p.len);
    if (r > 0 && !whole) {
      p.len += static_cast<std::size_t>(r);
      did = true;
    }
    const bool gone = r == 0 || (r < 0 && errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR);
    // Another protocol version: its Hello may be shorter than ours.
    const bool foreign = p.len >= 8 && std::memcmp(p.hello, kMagic, 8) != 0;
    if (!gone && !foreign && p.len < sizeof(Hello) && now_ns < p.deadline_ns) {
      ++i;
      continue;
    }
    if (!gone && (foreign || p.len == sizeof(Hello))) {
      u32 status = kRefusedSpace;
      if (!foreign) {
        Hello h;
        std::memcpy(&h, p.hello, sizeof(h));
        status = admit(h);
        if (status == kAdopting && now_ns < p.deadline_ns) {
          ++i;
          continue;
        }
      } else {
        ++stats_.refused;
        std::fprintf(stderr, "snc: standby shard %u: refused another replication version: a mixed pair does not run\n",
                     cfg_.shard);
      }
      if (status == 0) {
        drop();
        char from[INET_ADDRSTRLEN] = {};
        ::inet_ntop(AF_INET, &p.addr, from, sizeof(from));
        std::fprintf(stderr, "snc: standby shard %u: replication link from %s\n", cfg_.shard,
                     tls::on() ? p.name.c_str() : from);
        conn_ = p.fd;
        ++stats_.connects;
        pending_.erase(pending_.begin() + static_cast<long>(i));
        did = true;
        continue;
      }
      if (status == kAdopting) {  // the primary dials again
        close_pending(p);
        pending_.erase(pending_.begin() + static_cast<long>(i));
        continue;
      }
      HelloAck a{};
      std::memcpy(a.magic, kMagic, 8);
      a.status = status;
      a.next_lsn = next_lsn;
      a.last_crc = tail_crc;
      if (cfg_.authority) a.lease_authority = cfg_.authority->id;
      write_some(p.fd, reinterpret_cast<const u8*>(&a), sizeof(a));
    }
    close_pending(p);
    pending_.erase(pending_.begin() + static_cast<long>(i));
    did = true;
  }
  return did;
}

// The size of the atomic group at the start of `p`; 0: it is not all here; -1: it is none. Of its frame, `left` bytes
// are to come and `avail` of them are here.
static i64 check_group(const u8* p, std::size_t avail, std::size_t left) {
  std::size_t at = 0;
  WalRecord r;
  for (u32 n = 1;; ++n) {
    if (n > kGroupRecords || left - at < sizeof(r)) return -1;
    if (avail < at + sizeof(r)) return 0;
    std::memcpy(&r, p + at, sizeof(r));
    if (r.payload_len > kMaxPayload || r.total_len != record_size(r.payload_len) || r.total_len > left - at) return -1;
    at += r.total_len;
    if ((r.flags & kRecGroupNext) == 0) break;
  }
  if (avail < at) return 0;
  // All of it before any is applied.
  u64 lsn = 0;
  for (std::size_t o = 0; o < at; o += r.total_len) {
    if (check_record(p + o, at - o) == 0) return -1;
    std::memcpy(&r, p + o, sizeof(r));
    if (o != 0 && r.lsn != lsn + 1) return -1;
    lsn = r.lsn;
  }
  return static_cast<i64>(at);
}

bool Receiver::take(u64 durable_lsn) {
  while (true) {
    const u8* p = in_.data() + in_off_;
    const std::size_t here = in_len_ - in_off_;
    if (left_ != 0) {
      if (full()) return true;
      const i64 n = check_group(p, std::min(here, left_), left_);
      if (n <= 0) return n == 0;
      for (i64 at = 0; at < n; ++stats_.records) {
        if (!apply_(ctx_, p + at)) return false;
        WalRecord r;
        std::memcpy(&r, p + at, sizeof(r));
        at += r.total_len;
      }
      in_off_ += static_cast<std::size_t>(n);
      left_ -= static_cast<std::size_t>(n);
      continue;
    }
    RecordsHeader h;
    if (here < sizeof(h)) return true;
    std::memcpy(&h, p, sizeof(h));
    in_off_ += sizeof(h);
    if (h.kind == kFrameRecords) {
      left_ = h.len;
      ++stats_.frames;
      continue;
    }
    if (h.len != 0) return false;
    if (h.kind == kFramePing) {
      // From processing: the poll's now_ns may predate the ping's arrival.
      if (cfg_.grant_until) *cfg_.grant_until = std::max(*cfg_.grant_until, lease_now() + kLeaseNs);
      ping_ts_ = std::max(ping_ts_, h.first_lsn);
    } else if (h.kind == kFrameProven) {
      if (cfg_.proven && h.last_lsn == cfg_.term && h.first_lsn <= durable_lsn) *cfg_.proven = h.last_lsn + 1;
    } else if (h.kind == kFrameLease) {
      // Our request sent at first_lsn was granted; keep a 10% margin for
      // the two clocks' rates.
      if (cfg_.lease_ns) lease_until_ = std::max(lease_until_, h.first_lsn + cfg_.lease_ns / 10 * 9);
    } else {
      return false;
    }
  }
}

bool Receiver::poll(u64 next_lsn, u64 durable_lsn, u32 tail_crc, u64 now_ns) {
  bool did = serve_pending(next_lsn, tail_crc, now_ns);
  sockaddr_in peer{};
  socklen_t peer_len = sizeof(peer);
  for (int c; (c = ::accept(listen_, reinterpret_cast<sockaddr*>(&peer), &peer_len)) >= 0;
       peer_len = sizeof(peer)) {
    set_nonblock(c);
    set_nodelay(c);
    const u32 addr = peer.sin_addr.s_addr;
    if (pending_.size() == kMaxPending) {
      std::vector<tls::Pending> v;
      for (const Pending& q : pending_) v.push_back({q.addr, q.job ? q.job->heard() : tls::on() || q.len > 0});
      const std::size_t victim = tls::victim(v, addr);
      close_pending(pending_[victim]);
      pending_.erase(pending_.begin() + static_cast<long>(victim));
    }
    pending_.push_back({c, addr, now_ns + kHelloNs, 0, {}, nullptr, {}});
    if (tls::on()) pending_.back().job = tls::accept(c, tls::Chan::REPL, tls::MEMBER, 1000);
    else watch(cfg_.epoll_fd, c);
    did |= serve_pending(next_lsn, tail_crc, now_ns);
  }
  if (conn_ < 0) return did;
  if (!greeted_) {
    // The answer tells the primary this standby holds everything below
    // next_lsn, and the primary counts that as acknowledged (client OKs,
    // and sync readiness: docs/SYNC_READINESS.md 3). So answer only once
    // every record written here is durable.
    if (durable_lsn + 1 < next_lsn) return true;
    HelloAck a{};
    std::memcpy(a.magic, kMagic, 8);
    a.next_lsn = next_lsn;
    a.last_crc = tail_crc;
    a.lease_authority = cfg_.authority->id;
    const u8* p = reinterpret_cast<const u8*>(&a);
    out_.insert(out_.end(), p, p + sizeof(a));
    greeted_ = true;
    acked_ = next_lsn - 1;
  }
  // What the full log left here first, then what has come.
  bool good = take(durable_lsn), ended = false;
  if (good) {
    std::memmove(in_.data(), in_.data() + in_off_, in_len_ - in_off_);
    in_len_ -= in_off_;
    in_off_ = 0;
    for (const std::size_t end = std::min(in_len_ + kReceiveTurn, in_.size()); in_len_ < end;) {
      const ssize_t r = tls::recv(conn_, in_.data() + in_len_, end - in_len_);
      if (r == 0 || (r < 0 && errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR)) ended = true;
      if (r <= 0) break;
      in_len_ += static_cast<std::size_t>(r);
      did = true;
    }
    good = take(durable_lsn);
  }
  if (!good) std::fprintf(stderr, "snc: standby shard %u: bad record from primary, dropping link\n", cfg_.shard);
  if (!good || ended) {
    drop();
    return true;
  }
  // Ack what is durable here; ask for a lease at least 4 times per lease.
  const bool ask = cfg_.lease_ns != 0 && greeted_ && now_ns - lease_sent_ >= cfg_.lease_ns / 4;
  if (out_.empty() && (durable_lsn > acked_ || ask || ping_ts_ != 0)) {
    Ack k{std::max(durable_lsn, acked_), 0, 0, ping_ts_};
    ping_ts_ = 0;
    if (cfg_.lease_ns != 0 && greeted_) {
      k.lease_ts = now_ns;
      k.lease_ns = cfg_.lease_ns;
      lease_sent_ = now_ns;
    }
    const u8* p = reinterpret_cast<const u8*>(&k);
    out_.insert(out_.end(), p, p + sizeof(k));
    acked_ = k.durable_lsn;
  }
  if (!out_.empty()) {
    long w = write_some(conn_, out_.data(), out_.size());
    if (w < 0) {
      drop();
      return true;
    }
    out_.erase(out_.begin(), out_.begin() + w);
    did = true;
  }
  return did;
}

}  // namespace snc::repl

namespace snc {
ReplDiskGauges repl_disk_gauges() {
  ReplDiskGauges g;
  g.readers_live = repl::g_readers_live.load(std::memory_order_relaxed);
  g.queued_bytes = repl::g_queued.load(std::memory_order_relaxed);
  g.queued_hwm = repl::g_queued_hwm.load(std::memory_order_relaxed);
  g.started = repl::g_started.load(std::memory_order_relaxed);
  g.stopped_on_cancel = repl::g_stopped_on_cancel.load(std::memory_order_relaxed);
  return g;
}
}  // namespace snc
