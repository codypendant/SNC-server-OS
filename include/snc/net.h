// Socket front end and owner-aware client (docs/ROUTING.md).
//
// ConnSet: one listening TCP socket and its connections, polled from one
//   thread with a non-blocking epoll. Reads request frames, hands them to a
//   callback, buffers responses and writes them back. Knows nothing about
//   SNC execution, so the thread-pool baseline uses it too.
// NetServer: one ConnSet per shard on port base_port + shard, polled from the
//   shard's own loop (Engine::Config::app_poll). Requests run through the
//   normal API, so a request that reaches the wrong shard is forwarded.
// Client: one connection per shard; fetches the slot map once and sends each
//   request to the connection of the shard that owns its target.
#pragma once

#include <array>
#include <memory>
#include <deque>
#include <string>
#include <unordered_map>
#include <vector>

#include "snc/wire.h"

namespace snc::tls {
class Acceptor;
}

namespace snc::net {

// A blocking client-port connection to host:port; in TLS mode after the
// handshake (the server must be a member of this cluster). timeout_ms > 0
// bounds each later send and recv. -1 with *why on failure.
int dial(const std::string& host, u16 port, int timeout_ms, std::string* why);

class ConnSet {
 public:
  struct Conn;
  using OnRequest = void (*)(void* user, Conn* c, const wire::ReqHeader& h, ByteView args);

  // Binds and listens on host:port; aborts if it cannot.
  ConnSet(const std::string& host, u16 port, OnRequest on_request, void* user);
  ~ConnSet();
  ConnSet(const ConnSet&) = delete;
  ConnSet& operator=(const ConnSet&) = delete;

  // Optional: called with the targets of each batch of whole frames read
  // from one connection, before any of them is dispatched.
  using OnBatch = void (*)(void* user, const ObjectID* targets, u32 n);
  void set_on_batch(OnBatch fn) { on_batch_ = fn; }

  // Readable when sockets have work; for sri_watch_fd or an idle poll().
  int wait_fd() const { return epfd_; }

  // Accepts, reads and dispatches whole frames, then writes queued
  // responses. Returns true if it did any work.
  bool poll();
  // Writes queued responses without reading. Returns true if it did any work.
  bool flush();

  // Queues a response on `c`. Dropped if the connection has closed; closes
  // it if the client has left too much output unread.
  void respond(Conn* c, const wire::RespHeader& h, ByteView body);
  // Keeps `c` valid across an asynchronous completion.
  static void hold(Conn* c);
  static void release(Conn* c);
  static u64 number(const Conn* c);  // 1, 2, ... in the order this set took them
  void close(Conn* c) { close_conn(c); }

  struct Stats {
    u64 accepted = 0;
    u64 overflowed = 0;  // connections closed with too much output unread
    u64 frames_in = 0, frames_out = 0;
    u64 bytes_in = 0, bytes_out = 0;
    u64 recv_calls = 0, send_calls = 0;
  };
  const Stats& stats() const { return stats_; }

 private:
  void accept_all();
  void add_conn(int fd);
  bool read_conn(Conn* c);
  bool run(Conn* c);
  void settle(Conn* c);
  void watch(Conn* c);
  void mark_dirty(Conn* c);
  void close_conn(Conn* c);

  int listen_fd_ = -1;
  int epfd_ = -1;
  std::unique_ptr<tls::Acceptor> acc_;  // TLS mode: handshakes off this thread
  OnRequest on_request_;
  OnBatch on_batch_ = nullptr;
  void* user_;
  std::vector<ObjectID> batch_;
  std::vector<Conn*> conns_;  // open connections
  std::vector<Conn*> dirty_;  // connections with output to send (each holds a ref)
  Stats stats_;
};

// SNC server front end. Construct before Engine::start() (it binds the ports),
// and set Engine::Config::app_poll = NetServer::poll_hook, app_user = this.
class NetServer {
 public:
  struct Config {
    std::string host = "127.0.0.1";
    u16 base_port = 7400;
  };
  struct Stats {
    ConnSet::Stats conn;
    u64 requests = 0;
    u64 forwarded = 0;  // target owned by another shard
  };

  NetServer(const Config& cfg, u16 n_shards);
  ~NetServer();

  static bool poll_hook(void* self, u16 shard);
  // Tests only (snc_server --debug-admin, DEBUG DROP-ANSWERS): while on,
  // the answers to sequenced requests are discarded after they ran, as if
  // lost on the way back (docs/EXPERIMENTAL_BASELINE.md T-Q2). Process-wide.
  static void debug_drop_answers(bool on);
  static u64 debug_dropped();
  // Racy while running.
  Stats stats(u16 shard) const;

  struct PerShard;

 private:
  Config cfg_;
  std::vector<std::unique_ptr<PerShard>> shards_;
};

class Client {
 public:
  using OnResponse = void (*)(void* ctx, const wire::RespHeader& h, ByteView body);

  Client() = default;
  ~Client();
  Client(const Client&) = delete;
  Client& operator=(const Client&) = delete;

  // Connects to shard 0, fetches the slot map, then connects to every shard.
  // Returns false (with errno-style text in error()) if any step fails.
  bool connect(const std::string& host, u16 base_port);
  const std::string& error() const { return error_; }

  // Failover (docs/RETRIES.md). Other nodes serving the same space, tried
  // in turn when a connection fails, until one answers as primary (within
  // failover_ms). With sessions, every request not yet answered is then
  // resent in its original order: EXEC and CREATE requests carry a
  // sequence in a session the client opens on each shard (Kind::OPEN), so
  // the new primary answers one already applied from its session
  // (kRespReplayed) instead of running it twice. A request answered
  // E_SESSION_EXPIRED is in doubt: it may have run once, and was not run
  // now; later requests go to a new session. Without sessions, a failure
  // still ends poll() with -1. req_id kOpenReqId is the client's own.
  //
  // request_timeout_ms (sessions only; 0 = off): a node that leaves a request
  // unanswered that long counts as failed, as a broken connection does. It
  // catches a primary that is alive but cut off (fenced, it acknowledges
  // nothing) or hung. It also bounds each step of reconnecting. A false
  // timeout costs a reconnect and a resend, never a double apply.
  void add_endpoint(const std::string& host, u16 base_port);
  static constexpr u64 kOpenReqId = ~u64{0};
  void enable_session(int failover_ms = 30000, int request_timeout_ms = 5000);
  u64 timeouts() const { return timeouts_; }
  u64 failovers() const { return failovers_; }
  // Requests resent after failovers, and the oldest one's age when resent:
  // the time since it was first sent (docs/EXPERIMENTAL_BASELINE.md T-Q1;
  // a resend is answered from the session only while the session lives).
  u64 resends() const { return resends_; }
  u64 max_resend_age_ms() const { return max_resend_age_ns_ / 1000000; }
  // Duplicates the node refused for waiter room (E_OVERLOADED marked
  // replayed), each resent with its sequence instead of being answered.
  u64 replay_retries() const { return replay_retries_; }
  // Milliseconds until the next such resend is due (0 = now), or -1 if
  // none is queued. A caller that waits on wait_fd() itself must wake by
  // then: poll() sends the resend.
  int next_retry_ms() const;

  // The session on `shard` (null until opened). Tests only: send on
  // `shard` in session `s` from sequence `next_seq`, as another client would.
  ObjectID session(u16 shard) const { return links_[shard].session; }
  void debug_use_session(u16 shard, const ObjectID& s, u64 next_seq) {
    links_[shard].session = s;
    links_[shard].next_seq = next_seq;
  }

  u16 shard_count() const { return map_.n_shards; }
  const SlotMap& slot_map() const { return map_; }
  u16 owner_of(const ObjectID& id) const { return map_.owner_of(id); }

  // Queues a request on shard `shard`'s connection. Sent by poll().
  void send(u16 shard, const wire::ReqHeader& h, ByteView args);
  // Sends queued requests, then reads responses and calls `on` for each.
  // Waits up to timeout_ms for the first response when none is ready.
  // Returns the number of responses, or -1 if a connection failed.
  int poll(OnResponse on, void* ctx, int timeout_ms);

  u64 forwarded() const { return forwarded_; }
  // The last poll() had a session OPEN answered (requests held for it went out).
  bool opened_now() const { return opened_now_; }
  // Readable when a response may be waiting (for polling several clients).
  int wait_fd() const { return epfd_; }

 private:
  struct Link {
    int fd = -1;
    std::vector<u8> out;
    std::size_t out_off = 0;
    bool want_out = false;  // registered for EPOLLOUT: the socket took less than was owed
    std::vector<u8> in;
    std::size_t in_len = 0;
    // Session: unanswered requests in send order, to resend after a failover;
    // the last `held` wait for the session's OPEN to be answered.
    ObjectID session;
    bool opening = false;
    std::size_t held = 0;
    u64 next_seq = 1;
    u64 base = 0;  // order of unanswered.front()
    std::deque<std::vector<u8>> unanswered;  // emptied once answered
    std::deque<i64> sent_ns;                 // when each was first sent (steady ns)
    std::unordered_map<u64, u64> order;      // req_id -> its order
    // S1.2: refused replays to resend with the same sequence, by req_id:
    // when first refused, the next resend, and the current backoff.
    struct Retry {
      i64 first_ns = 0;
      i64 due_ns = 0;
      i64 backoff_ns = 0;
    };
    std::unordered_map<u64, Retry> retry;
  };
  // Backoff between resends of a refused replay: 2 ms, doubling to 64 ms.
  static constexpr i64 kReplayRetryNs = 2000000;
  static constexpr i64 kReplayRetryMaxNs = 64000000;
  bool flush_all();
  int read_link(Link& l, OnResponse on, void* ctx);
  bool open(const std::string& host, u16 base_port);
  void close_links();
  bool fail_over();
  void queue_open(Link& l);
  void opened(Link& l, const ObjectID& session);
  struct Endpoint {
    std::string host;
    u16 port;
  };
  std::vector<Endpoint> endpoints_;
  std::size_t current_ = 0;
  bool sessions_ = false;
  bool opened_now_ = false;
  int failover_ms_ = 30000;
  int request_timeout_ms_ = 0;
  u64 failovers_ = 0;
  u64 timeouts_ = 0;
  u64 resends_ = 0;
  u64 replay_retries_ = 0;
  i64 max_resend_age_ns_ = 0;
  // Last answer, or when the client last had nothing unanswered (steady ns).
  i64 progress_ns_ = 0;

  SlotMap map_;
  std::vector<Link> links_;
  int epfd_ = -1;
  u64 forwarded_ = 0;
  std::string error_;
};

// Clustered spaces (docs/CLUSTER.md): fetches the cluster map from any node,
// keeps a Client per replication group, and sends each request to the
// group, and the shard in it, that owns its target. A single space works
// too (one group owning every slot). Each group's Client connects to
// whichever member answers as primary; with sessions it also follows the
// group's failovers (docs/RETRIES.md), which never change the map.
class ClusterClient {
 public:
  ClusterClient() = default;
  ~ClusterClient();
  ClusterClient(const ClusterClient&) = delete;
  ClusterClient& operator=(const ClusterClient&) = delete;

  // Before connect: every group's Client uses sessions, so it fails over
  // to another member of its group and resends safely.
  void enable_sessions(int failover_ms = 30000, int request_timeout_ms = 5000);
  // Asks host:base_port for the cluster map, then connects to every group.
  bool connect(const std::string& host, u16 base_port);
  const std::string& error() const { return error_; }

  u16 group_count() const { return static_cast<u16>(groups_.size()); }
  u16 group_of(const ObjectID& id) const { return group_of_[slot_of(id)]; }
  u32 map_crc() const { return crc_; }
  u64 epoch() const { return epoch_; }
  Client& group(u16 g) { return *groups_[g]; }

  // Slot moves (docs/MIGRATION.md): asks the members for the map again and
  // adopts it if its placement epoch is newer. True if it did.
  bool refresh();
  // An E_MOVED (or E_MIGRATING) result: refreshes if it names a newer
  // epoch than this client's. True if the map changed: resend the request.
  bool on_moved(ByteView result);
  u64 refreshes() const { return refreshes_; }

  // Queues a request on the owner of h.target (a create with a null target
  // goes to `create_group`).
  void send(const wire::ReqHeader& h, ByteView args, u16 create_group = 0);
  // Polls every group's client; waits up to timeout_ms for the first
  // response. Returns responses handled, or -1 if a group's client failed.
  int poll(Client::OnResponse on, void* ctx, int timeout_ms);

 private:
  std::vector<std::unique_ptr<Client>> groups_;
  std::array<u8, kSlots> group_of_{};
  std::vector<std::pair<std::string, u16>> members_;  // client endpoints of every group
  u64 refreshes_ = 0;
  u32 crc_ = 0;
  u64 epoch_ = 0;
  bool sessions_ = false;
  int failover_ms_ = 30000, request_timeout_ms_ = 5000;
  int epfd_ = -1;
  std::string error_;
};

}  // namespace snc::net
