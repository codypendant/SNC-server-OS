// Mutual TLS 1.3 under SNC's TCP channels (docs/PORT_AUTHENTICATION_DESIGN.md).
// A process is in TLS mode (init) or plaintext mode, which may listen on and
// dial loopback only. Handshakes never run on a shard thread: shards hand
// them to the handshake thread (accept, connect) and poll the Job; other
// threads may run one in place (handshake). After it, recv/send/close stand
// in for ::recv/::send/::close on any socket, TLS or not.
#pragma once

#include <sys/types.h>

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <vector>

namespace snc::tls {

enum Role : unsigned { MEMBER = 1, OPERATOR = 2, CLIENT = 4 };
enum class Chan { REPL, SEED, LINK, WITNESS, ADMIN, CLIENT };
const char* alpn(Chan c);

// TLS mode for this process, from DIR/ca.pem, cert.pem and key.pem; the
// certificate must name `cluster` and one of the `own` roles. "" when on,
// else why not (the caller exits 2).
std::string init(const std::string& dir, const std::string& cluster, unsigned own);
bool on();
const std::string& cluster();
const std::string& own_name();
long cert_days();
// The linked OpenSSL and its providers, for logs and manifests.
std::string library();

bool loopback(uint32_t ip_be);
// Plaintext mode dials loopback only (5.7); TLS mode anything.
bool may_dial(uint32_t ip_be);
bool may_dial(const std::string& host);

// Who answers at ip:port in TLS mode, from the configuration. ha::ask
// dials only addresses registered here. "" or the conflict: one address
// with two names, or one name at two addresses.
std::string expect(uint32_t ip_be, uint16_t port, Chan chan, const std::string& name);
bool expected(uint32_t ip_be, uint16_t port, Chan& chan, std::string& name);
// Some registered endpoint is at this address.
bool known(uint32_t ip_be);
// "NAME@HOST:PORT" or "HOST:PORT": splits off the name ("" without one).
std::string split_name(std::string& entry);
bool valid_name(const std::string& name);

struct Peer {
  unsigned role = 0;
  std::string name;
};

// An eventfd, readable once a handshake it was given to has ended.
struct Bell {
  int fd;
  Bell();
  ~Bell();
  Bell(const Bell&) = delete;
  Bell& operator=(const Bell&) = delete;
  void ring() const;
  void clear() const;
};

class Job {
 public:
  enum State { RUNNING, OK, FAILED, DROPPED };
  State state() const { return static_cast<State>(state_.load(std::memory_order_acquire)); }
  bool heard() const { return heard_.load(std::memory_order_relaxed); }
  int fd() const { return fd_; }
  const Peer& peer() const { return peer_; }
  const std::string& why() const { return why_; }

 private:
  friend struct Engine;
  friend void drop(std::shared_ptr<Job>& job);
  std::atomic<int> state_{RUNNING};
  std::atomic<bool> heard_{false};
  int fd_ = -1;
  Peer peer_;
  std::string why_;
  std::shared_ptr<const Bell> bell_;
};

// On the handshake thread, within ms; fd must be non-blocking. accept: the
// peer must hold one of `roles`; connect: the server must be a member of
// this cluster, named `name` unless it is empty. The Job owns fd until OK.
std::shared_ptr<Job> accept(int fd, Chan chan, unsigned roles, int ms, std::shared_ptr<const Bell> bell = nullptr);
std::shared_ptr<Job> connect(int fd, Chan chan, const std::string& name, int ms);
// Ends a job and closes its fd, whatever its state.
void drop(std::shared_ptr<Job>& job);

// The same, on the calling thread (never a shard's). fd keeps its mode.
bool handshake(int fd, bool server, Chan chan, unsigned roles, const std::string& name, int ms, Peer* peer,
               std::string* why);

ssize_t recv(int fd, void* p, std::size_t n, int flags = 0);
ssize_t send(int fd, const void* p, std::size_t n, int flags = 0);
int close(int fd);
// A send takes all the plaintext it accepts, but a full socket can leave
// its records owed: the caller drives flush on writability until none are.
bool pending(int fd);
int flush(int fd);  // -1 on a socket error

// A kept connection's peer chain (docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md
// R1, R2): every certificate in it valid now, else why not; when its first
// certificate expires (seconds since the epoch). True and 0 for a plaintext fd.
bool chain_valid(int fd, std::string* why);
long long chain_not_after(int fd);

// A refused or failed handshake, logged once a minute per address.
void log_refusal(const char* where, uint32_t ip_be, const std::string& why, bool evicted = false);

// Pending connections, oldest first: which one goes when the pool is full
// and one from new_addr arrives (5.4). The busiest address, counting the
// new one; within it, the oldest silent one, else its oldest.
struct Pending {
  uint32_t addr;
  bool heard;
};
std::size_t victim(const std::vector<Pending>& pool, uint32_t new_addr);

// Accepted connections until their handshake ends, each for at most kMs:
// at most kMaxPending from known addresses, so strangers cannot crowd out
// configured peers, and kMaxStrangers from others, at most kPerSource from
// any one address, so a few flooding addresses cannot crowd out the rest.
// Plaintext mode hands them on at once.
class Acceptor {
 public:
  static constexpr std::size_t kMaxPending = 4;
  static constexpr std::size_t kMaxStrangers = 64;
  static constexpr std::size_t kPerSource = 4;
  static constexpr int kMs = 1000;
  struct Ready {
    int fd;
    uint32_t addr;
    Peer peer;
  };
  Acceptor(const char* where, Chan chan, unsigned roles) : where_(where), chan_(chan), roles_(roles) {}
  ~Acceptor();
  Acceptor(const Acceptor&) = delete;
  Acceptor& operator=(const Acceptor&) = delete;
  // An accepted, non-blocking socket.
  void add(int fd, uint32_t addr);
  // Handshakes that ended well; failed ones are closed and logged.
  bool take(Ready& out);
  // Readable when take may have more: poll it with the listener.
  int fd() const { return bell_->fd; }

 private:
  struct P {
    std::shared_ptr<Job> job;
    uint32_t addr;
    bool known;
  };
  const char* where_;
  Chan chan_;
  unsigned roles_;
  std::vector<P> pool_;
  std::vector<Ready> ready_;
  std::shared_ptr<const Bell> bell_ = std::make_shared<const Bell>();
};

}  // namespace snc::tls
