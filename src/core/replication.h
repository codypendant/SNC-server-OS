// WAL replication, one primary to one standby (docs/REPLICATION.md).
//
// Each primary shard runs a Sender that connects to the standby's shard of
// the same number (port base + shard) and ships the records of every WAL
// flush, in LSN order, as the flush starts. Each standby shard runs a
// Receiver that hands the records to its shard, which installs them and
// appends them to its own WAL with the same LSNs, and that acks what its
// WAL has made durable. Both are polled from the shard's loop and use
// non-blocking sockets; neither blocks the shard.
#pragma once

#include <atomic>
#include <condition_variable>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

#include <time.h>

#include "snc/storage.h"
#include "snc/tls.h"

namespace snc::repl {

// Frames, little-endian, on one TCP connection per shard.
//   primary -> standby: Hello, then Records frames.
//   standby -> primary: HelloAck, then Ack frames.
inline constexpr char kMagic[8] = {'S', 'N', 'C', 'R', 'E', 'P', 'L', '6'};

// Primary lease (docs/AFR_PRIMARY_LEASE_DESIGN.md 5.2): a constant of the
// wire version, since a restart must know the longest grant it gave.
inline constexpr u64 kLeaseNs = 1'000'000'000;
inline constexpr u64 kPingNs = kLeaseNs / 4;
// Every lease value and comparison: counts through suspend (5.5).
inline u64 lease_now() {
  timespec ts;
  ::clock_gettime(CLOCK_BOOTTIME, &ts);
  return static_cast<u64>(ts.tv_sec) * 1'000'000'000ull + static_cast<u64>(ts.tv_nsec);
}
struct Hello {
  char magic[8];
  u8 space_uuid[16];
  u16 shard;
  u16 n_shards;
  u32 slot_crc;     // slot_map_crc
  u64 term;         // the primary's term: a standby refuses an older one
  u8 history[16];   // the primary's history (DIR/history): a standby refuses another
  u64 lease_authority;  // the authority the primary names: a standby refuses another (L1-E)
};
struct HelloAck {
  char magic[8];
  u32 status;       // 0 = accepted; otherwise why not (kRefused*)
  u32 last_crc;     // crc32c of record next_lsn - 1 (0 = unknown): detects divergence
  u64 next_lsn;     // first LSN the standby does not have
  u64 lease_authority;  // the authority the standby names: a primary refuses another
};
static_assert(sizeof(Hello) == 64 && sizeof(HelloAck) == 32, "SNCREPL6 wire sizes");
struct RecordsHeader {
  u32 len;          // bytes of records that follow
  u32 kind;         // kFrameRecords; kFrameLease or kFramePing: len 0, first_lsn = a timestamp
  u64 first_lsn;
  u64 last_lsn;
};
inline constexpr u32 kFrameRecords = 0;
inline constexpr u32 kFrameLease = 1;
// Primary lease: first_lsn = the primary's lease_now() when sent. The
// standby grants kLeaseNs from receipt and answers with Ack.ping_ts.
inline constexpr u32 kFramePing = 2;
// The sync readiness predicate holds for this link (docs/AFR_RESTART_YIELD_BUILD_PLAN.md
// S1): first_lsn = the durable LSN it covered, last_lsn = the primary's term.
inline constexpr u32 kFrameProven = 3;
// Standby to primary. With lease_ns set, the standby asks for a read lease
// (docs/REPLICATION.md, "Reads on the standby"): a sync primary that
// receives it echoes lease_ts and does not continue without this standby
// for lease_ns from receipt. The standby, counting from lease_ts (its own
// clock, before the primary's receipt), may serve reads until then.
struct Ack {
  u64 durable_lsn;  // the standby's WAL is durable up to here
  u64 lease_ts;     // the standby's clock when sent (0: no lease asked)
  u64 lease_ns;
  u64 ping_ts;      // the ping answered (0: none)
};
static_assert(sizeof(Ack) == 32, "SNCREPL6 wire sizes");
inline constexpr u32 kRefusedSpace = 1;   // other space, shard count or slot map
inline constexpr u32 kRefusedTerm = 3;    // a primary from an older term (fenced)
inline constexpr u32 kRefusedHistory = 4; // another history: this standby must be reseeded
inline constexpr u32 kRefusedAuthority = 5; // another (or no) lease authority

// The authority this node names; established once a primary's accepted
// handshake or a seed carried it, or the node took blocks from it (made
// durable by establish before the standby answers).
struct NodeAuthority {
  std::mutex mu;
  u64 id = 0;
  bool established = false;
  std::function<void()> establish;
};

// The node's term as its superblock holds it, and the newest term a standby's
// shard saw a primary announce (AFR-R-60). The engine makes `wanted` durable,
// ends every shard's link of the older term, then sets `now`; until then no
// shard answers that primary.
struct NodeTerm {
  std::atomic<u64> now{0};
  std::atomic<u64> wanted{0};
  void want(u64 term) {
    u64 cur = wanted.load();
    while (cur < term && !wanted.compare_exchange_weak(cur, term)) {}
    wanted.notify_one();
  }
};

// Unknown only in an empty standby directory, which adopts its first primary's.
struct NodeHistory {
  std::mutex mu;
  Uuid id{};
  bool known = false;
  std::function<void(const Uuid&)> adopt;
};

// Tests only (snc_server --debug-admin, DEBUG REPL-PAUSE): while set, every
// Sender in this process ships nothing more and does not time out its
// standby, so a test decides exactly which records a standby lacks.
// Process-wide: one engine per process (snc_server).
void set_debug_pause(bool on);
bool debug_paused();
// Tests only: every catch-up reader stalls in its WAL read, cancelled or not.
void set_debug_stall_reads(bool on);

// Primary side, one per shard.
class Sender {
 public:
  struct Config {
    std::string host;
    u16 port = 0;            // this shard's port (base + shard)
    std::string name;        // TLS mode: the standby's member name
    Uuid uuid{};
    u16 shard = 0;
    u16 n_shards = 0;
    u32 slot_crc = 0;
    u64 retain_bytes = 1ull << 30;  // unacked records kept for catch-up
    u64 term = 0;
    Uuid history{};
    u64 lease_authority = 0;
    NodeAuthority* authority = nullptr;  // recorded at the first accepted HelloAck (R-RL-2)
    int epoll_fd = -1;       // if set, sockets are added here for idle wake-ups
    // This shard's WAL: records the standby lacks that are no longer in
    // memory are read back from here (catch-up from disk).
    std::string data_dir;
    u64 start_lsn = 1;       // the WAL stream's next LSN when the Sender starts
    // Catch-up from disk sends at most this many bytes a second (0: no
    // limit), so a joining standby costs this shard's clients less.
    u64 catchup_bytes_per_s = 0;
    // A live link whose standby acks nothing new for this long while
    // records wait, or a dial or Hello it leaves unanswered this long, is
    // treated as down (a hung or stopped standby keeps its socket open). 0: never.
    u64 ack_timeout_ns = 0;
    // CPUs a catch-up-from-disk reader thread runs on: the CPUs the process
    // was allowed before its shards pinned themselves (Engine::start_ captures them,
    // docs/CPU_PLACEMENT_R1.md D1). The reader starts on the shard's CPU and
    // must not stay there, nor widen to CPUs outside this set (another
    // process's, under taskset or a cpuset). Empty: the main thread's set.
    std::vector<int> reader_cpus;
  };
  explicit Sender(const Config& cfg);
  ~Sender();
  Sender(const Sender&) = delete;
  Sender& operator=(const Sender&) = delete;

  // WAL flush hook: queue a copy of the records for the standby.
  void on_flush(const u8* recs, u32 len, u64 first_lsn, u64 last_lsn);
  // Connects, handshakes, writes and reads acks. Returns true if the acked
  // LSN advanced (the shard then releases waiters).
  bool poll(u64 now_ns);

  u64 acked_lsn() const { return acked_; }
  bool live() const { return state_ == State::LIVE; }
  // Sync readiness (docs/SYNC_READINESS.md 3): what the current link has
  // proven the standby holds (its verified handshake position, then its
  // acks; 0 while down). acked_lsn() only grows and may have been earned by
  // an earlier standby process; this does not.
  u64 link_acked_lsn() const { return state_ == State::LIVE ? link_acked_ : 0; }
  // The standby came back without records this primary had counted as
  // acknowledged (reseeded, wiped or restored): latched until cleared by
  // the shard once readiness is proven again on a link.
  bool regressed() const { return regressed_; }
  void clear_regressed() { regressed_ = false; }
  // Nanoseconds since the link was last live (0 while live).
  u64 down_since_ns() const { return down_since_; }
  // The standby needs records that are neither in memory nor on disk: it
  // must be reseeded. The link stays down until then.
  bool lost() const { return lost_; }
  // A member of this group refused our term: it was promoted over this
  // primary, which is fenced for good (it stops reconnecting).
  bool fenced() const { return fenced_; }
  // First LSN the standby may still need from disk (0: none, it is lost):
  // its next record, and the one before it, which proves its log is ours.
  // Checkpoints keep the WAL segments from here on.
  u64 retain_from() const { return lost_ ? 0 : std::max<u64>(live() ? link_acked_ : left_acked_, 1); }
  bool catching_up() const { return disk_ != nullptr; }
  // Whether this primary currently holds client acks for the standby (sync,
  // not degraded): only then does it grant read leases, and only once the
  // standby has what was logged before this link (OKs for it did not wait).
  void set_in_sync(bool on) { in_sync_ = on; }
  // Whether the shard's sync readiness predicate holds, up to durable LSN
  // `lsn`. Sent once each time it starts to hold on a link.
  void set_proven(bool on, u64 lsn) {
    if (!on) proven_sent_ = false;
    proven_ = on;
    proven_lsn_ = lsn;
  }
  // A sync primary must not continue without the standby before this.
  u64 lease_until_ns() const { return lease_until_; }
  // The primary lease: the standby will not serve as primary before this.
  u64 auth_until_ns() const { return auth_until_; }
  int fd() const { return fd_; }

  struct Stats {
    u64 bytes_sent = 0;
    u64 frames_sent = 0;
    u64 connects = 0;
    u64 retained_bytes = 0;
    u64 disk_bytes = 0;      // sent from WAL files rather than memory
  };
  const Stats& stats() const { return stats_; }

 private:
  // Catch-up from WAL files on a helper thread, which fills frames that
  // the shard thread sends. Shared so a cancelled reader can finish alone.
  struct DiskRead {
    std::mutex mu;
    std::condition_variable cv;
    std::deque<std::vector<u8>> frames;
    std::size_t bytes = 0;
    bool done = false, ok = true, diverged = false;
    bool reading = false;  // past the wait for the shard's previous reader
    // Set by stop_disk(): the reader stops producing at its next record
    // (docs/BASELINE_READINESS.md B3). Read without the lock per record.
    std::atomic<bool> cancel{false};
    ~DiskRead();  // frames never sent leave the process-wide gauge
  };
  // Reads [from, to). With verify_crc, first checks that record from - 1
  // has that crc (the standby's last record matches ours).
  void start_disk(u64 from, u64 to, u32 verify_crc = 0);
  void diverged(u64 now_ns, u64 lsn);
  void stop_disk();
  u64 mem_first() const { return chunks_.empty() ? next_expected_ : chunks_.front().first_lsn; }
  bool send_disk(u64 now_ns, bool& advanced);
  void apply_verified(bool& advanced);
  enum class State { DOWN, TLS, CONNECTING, HELLO, LIVE };
  struct Chunk {
    u64 first_lsn, last_lsn;
    std::vector<u8> bytes;  // RecordsHeader + records
  };
  void close_link(u64 now_ns);
  void start_connect(u64 now_ns);
  bool read_acks(u64 now_ns);
  void position_at(u64 next_lsn, u32 tail_crc, u64 now_ns);
  void trim();
  void sent_frame(const std::vector<u8>& frame);

  Config cfg_;
  State state_ = State::DOWN;
  int fd_ = -1;
  std::shared_ptr<tls::Job> job_;  // the handshake, off this thread
  u32 ip_ = 0;                     // the standby's address, for refusal logs
  u64 retry_at_ = 0;
  u64 down_since_ = 0;
  u64 progress_ns_ = 0;    // dialing: when the dial began; HELLO: when the Hello went out; live: last time acks advanced, bytes went out, or nothing was owed
  u64 owed_ = 0;           // last LSN of any frame begun on this link
  // Read leases: the latest lease_ts to echo, and the echo frame being sent.
  bool in_sync_ = false;
  bool proven_ = false, proven_sent_ = false;
  u64 proven_lsn_ = 0;
  u64 lease_until_ = 0;
  u64 echo_ts_ = 0;
  // Primary lease: pings due every kPingNs; one answered ends owing.
  u64 auth_until_ = 0;
  u64 ping_at_ = 0;
  u64 ping_sent_ = 0, ping_acked_ = 0;
  bool pinged_ = false;  // a newer ping answered since the last poll
  std::vector<u8> echo_;  // the control frame being sent: a lease echo or a ping
  std::size_t echo_off_ = 0;
  bool lost_ = false;
  bool fenced_ = false;
  u64 acked_ = 0;
  u64 link_acked_ = 0;     // proven on the current link (see link_acked_lsn)
  u64 left_acked_ = 0;     // link_acked_ when the last link ended
  u64 link_from_ = 0;      // the log's last LSN when the link came up
  bool regressed_ = false;
  std::deque<Chunk> chunks_;
  u64 retained_ = 0;
  // Send position: chunk index and offset within its bytes. A chunk may
  // start mid-way when catch-up resumes inside it.
  std::size_t send_chunk_ = 0, send_off_ = 0;
  std::vector<u8> partial_;  // a resumed chunk's header + tail, sent first
  std::size_t partial_off_ = 0;
  u64 next_expected_ = 1;  // LSN after the last record queued by on_flush
  std::shared_ptr<DiskRead> disk_;
  // The last cancelled reader that had begun reading; the next one waits
  // for it, so a shard has one reader reading at a time.
  std::shared_ptr<DiskRead> stopping_;
  u64 disk_to_ = 0;
  u64 verify_ack_ = 0;  // the standby's tail, acked once the disk reader has checked it
  std::vector<u8> disk_frame_;
  std::size_t disk_off_ = 0;
  // Token bucket for catchup_bytes_per_s.
  u64 disk_tokens_ = 0;
  u64 disk_refill_ns_ = 0;
  u8 in_[64];
  std::size_t in_len_ = 0;
  Hello hello_{};
  std::size_t hello_off_ = 0;
  Stats stats_;
};

// Standby side, one per shard.
class Receiver {
 public:
  struct Config {
    std::string host = "127.0.0.1";  // loopback unless set (docs/LISTENER_EXPOSURE.md)
    u16 port = 0;
    Uuid uuid{};
    u16 shard = 0;
    u16 n_shards = 0;
    u32 slot_crc = 0;
    u64 term = 0;            // primaries from an older term are refused
    NodeTerm* node_term = nullptr;  // a newer primary is answered once this is its term
    NodeHistory* history = nullptr;  // primaries on another history are refused
    NodeAuthority* authority = nullptr;  // primaries naming another authority are refused
    int epoll_fd = -1;       // if set, sockets are added here for idle wake-ups
    u64 lease_ns = 0;        // ask for read leases this long (0: none)
    u64* grant_until = nullptr;  // primary lease grants (the shard's: outlives this)
    u64* proven = nullptr;       // term + 1 of the last kFrameProven at `term` (the shard's)
    int listen_fd = -1;      // already listening (listen_on), owned from here on
    // The log has its budget waiting for the disk: nothing more is taken (AFR-R-15).
    bool (*log_full)(void* ctx) = nullptr;
  };
  // `apply` runs for each record of a whole atomic group, in order; it
  // returns false if the group cannot follow the WAL (an LSN gap), which
  // drops the connection.
  using Apply = bool (*)(void* ctx, const u8* rec);
  Receiver(const Config& cfg, Apply apply, void* ctx);
  ~Receiver();
  Receiver(const Receiver&) = delete;
  Receiver& operator=(const Receiver&) = delete;

  // Accepts, reads frames, applies them, and acks `durable_lsn` when it
  // moved. `next_lsn` is the first LSN this shard lacks (for the
  // handshake). Returns true if it did work.
  // `tail_crc` is the crc32c of record next_lsn - 1 (0 = unknown).
  bool poll(u64 next_lsn, u64 durable_lsn, u32 tail_crc, u64 now_ns);
  bool connected() const { return conn_ >= 0; }
  // Reads may be served: the primary granted a lease that has not expired.
  bool lease_valid(u64 now_ns) const { return conn_ >= 0 && now_ns < lease_until_; }
  int listen_fd() const { return listen_; }
  int conn_fd() const { return conn_; }
  // Promotion: install nothing more, and from now on answer every primary
  // that connects with a refusal, kRefusedTerm if its term is below
  // `new_term`. The old primary, if it is alive and reaches this listener,
  // learns that it was replaced and withdraws (docs/CLUSTER.md).
  void fence(u64 new_term);
  void adopt(u64 term);  // ends the older link; answered once node_term is there

  struct Stats {
    u64 records = 0;
    u64 frames = 0;
    u64 connects = 0;
    u64 refused = 0;
  };
  const Stats& stats() const { return stats_; }

  // Connections that have not yet finished their handshake and sent a
  // whole Hello (AFR-R-42): at most kMaxPending, each for at most kHelloNs.
  // When full, one goes by tls::victim (docs/PORT_AUTHENTICATION_DESIGN.md
  // 5.4): from the address holding the most, its oldest silent one first,
  // so one flooding host cannot push out a primary connecting from another.
  static constexpr std::size_t kMaxPending = 4;
  static constexpr u64 kHelloNs = 1'000'000'000;

 private:
  struct Pending {
    int fd;
    u32 addr;
    u64 deadline_ns;
    std::size_t len;
    u8 hello[sizeof(Hello)];
    std::shared_ptr<tls::Job> job;  // TLS mode, until the handshake ends
    std::string name;               // TLS mode: the dialer's verified name
  };
  void close_pending(Pending& p);
  void drop();
  // Takes the control frames and whole groups that are here. False: the link must end.
  bool take(u64 durable_lsn);
  bool full() const { return cfg_.log_full != nullptr && cfg_.log_full(ctx_); }
  bool serve_pending(u64 next_lsn, u32 tail_crc, u64 now_ns);
  u32 admit(const Hello& h);
  bool same_history(const u8* id);
  bool same_authority(u64 id);
  bool fencing_ = false;

  Config cfg_;
  Apply apply_;
  void* ctx_;
  int listen_ = -1;
  int conn_ = -1;
  std::vector<Pending> pending_;
  bool greeted_ = false;
  std::vector<u8> in_;
  std::size_t in_off_ = 0, in_len_ = 0;  // [in_off_, in_len_) is not taken yet
  std::size_t left_ = 0;                 // of the records frame under way, the bytes to come
  std::vector<u8> out_;  // pending HelloAck / Ack bytes
  u64 acked_ = 0;
  u64 lease_until_ = 0;
  u64 lease_sent_ = 0;     // when the last lease request went out
  u64 ping_ts_ = 0;        // a ping to answer
  Stats stats_;
};

// To check both sides route alike and changed their shard count as often: a
// cleared directory must not pass for a copy of one that changed it.
u32 slot_map_crc(const SlotMap& m);

// The restart probe (Y1, docs/AFR_RESTART_YIELD_BUILD_PLAN.md S3): one
// Hello to a standby shard and its HelloAck, then closed; nothing is
// shipped and no proof is set. False if no HelloAck arrives within ms.
bool probe_standby(const Sender::Config& cfg, int ms, HelloAck& ack);

// Moves the calling thread onto `cpus` (empty: the main thread's CPUs).
// False, with errno set, if it could not (the thread stays where it is).
// For threads started from a pinned shard thread (docs/CPU_PLACEMENT_R1.md D1).
bool leave_shard_cpu(const std::vector<int>& cpus);
// A listening TCP socket on host:port, or -1 with errno set.
int listen_on(const std::string& host, u16 port);

}  // namespace snc::repl
