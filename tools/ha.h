// Small line protocol shared by snc_server's admin port and snc_witness
// (docs/REPLICATION.md, "Automatic failover"). One request line, one reply
// line, then the connection closes. ha::Conn (K0,
// docs/CONTROL_CONNECTIONS_DESIGN.md 4.1, 4.2) keeps one connection to an
// admin port for an eligible caller (today only test_migrate's probe).
#pragma once

#include <arpa/inet.h>
#include <fcntl.h>
#include <ifaddrs.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cstdio>
#include <cstring>

#include <algorithm>
#include <cerrno>
#include <chrono>
#include <cstdlib>
#include <mutex>
#include <string>
#include <system_error>
#include <thread>

#include "snc/tls.h"
#include "snc/trace.h"

namespace snc::ha {

// Who is asking, for the SNC_TRACE=1 line every ask writes ("ha_ask",
// docs/CONTROL_CONNECTIONS_DESIGN.md 5, A2): a path of the Caller scopes
// open on this thread, outermost first ("watch/propose/read_latest"), "-"
// with none. It only labels trace lines; nothing reads it otherwise.
inline std::string& caller_path() {
  thread_local std::string p;
  return p;
}
// With tracing off (the default) a scope does nothing: one load and branch
// on trace::enabled(), no string work (docs/HEALTH_BASELINE.md, overhead).
struct Caller {
  static constexpr std::size_t kOff = static_cast<std::size_t>(-1);
  std::size_t prev = kOff;
  explicit Caller(const char* name) {
    if (!::snc::trace::enabled()) return;
    prev = caller_path().size();
    if (prev != 0) caller_path() += '/';
    caller_path() += name;
  }
  explicit Caller(const std::string& name) : Caller(name.c_str()) {}
  // Another thread's path, carried into a helper thread (Paxos broadcast).
  struct Adopt {
    std::string prev;
    bool on = ::snc::trace::enabled();
    explicit Adopt(const std::string& path) {
      if (!on) return;
      prev = caller_path();
      caller_path() = path;
    }
    ~Adopt() {
      if (on) caller_path() = prev;
    }
    Adopt(const Adopt&) = delete;
    Adopt& operator=(const Adopt&) = delete;
  };
  ~Caller() {
    if (prev != kOff) caller_path().resize(prev);
  }
  Caller(const Caller&) = delete;
  Caller& operator=(const Caller&) = delete;
};

// The verb of a request line for a trace: its first word, and its second
// when that is short (a sub-verb or a Paxos machine: "PLACEMENT GET",
// "READ ha/0"; not a space UUID), at most 40 bytes (never a payload).
inline std::string verb_of(const std::string& line) {
  std::size_t e = line.find(' ');
  if (e != std::string::npos) {
    const std::size_t e2 = line.find(' ', e + 1);
    const std::size_t len2 = (e2 == std::string::npos ? line.size() : e2) - (e + 1);
    e = len2 <= 12 ? e2 : e;
  }
  std::string v = line.substr(0, e == std::string::npos ? line.size() : e);
  if (v.size() > 40) v.resize(40);
  for (char& c : v) if (c == '\n' || c == '\r') c = ' ';
  return v;
}

inline bool parse_hostport(const std::string& v, std::string& host, unsigned& port) {
  auto colon = v.rfind(':');
  if (colon == std::string::npos) return false;
  host = v.substr(0, colon);
  port = static_cast<unsigned>(std::atoi(v.c_str() + colon + 1));
  return port != 0;
}

// Listeners bind one IPv4 address that the caller names (docs/LISTENER_EXPOSURE.md):
// every process defaults to 127.0.0.1, and another address (or 0.0.0.0, every
// interface) is a deliberate --host. Nothing here authenticates a peer.
inline constexpr const char* kDefaultListenHost = "127.0.0.1";

// Whether host is an IPv4 literal in 127/8 (false for anything else,
// including names and malformed text).
inline bool is_loopback_ipv4(const std::string& host) {
  in_addr ip{};
  if (::inet_pton(AF_INET, host.c_str(), &ip) != 1) return false;
  return (ntohl(ip.s_addr) >> 24) == 127;
}

// Whether host is an IPv4 literal a listener can be given (0.0.0.0 included).
inline bool valid_listen_host(const std::string& host) {
  in_addr ip{};
  return ::inet_pton(AF_INET, host.c_str(), &ip) == 1;
}

// The IPv4 address host names, as text: a literal as given, a name
// resolved (getaddrinfo). False when it does not resolve.
inline bool resolve_ipv4_text(const std::string& host, std::string& ip) {
  in_addr a{};
  if (::inet_pton(AF_INET, host.c_str(), &a) == 1) {
    ip = host;
    return true;
  }
  addrinfo hints{}, *res = nullptr;
  hints.ai_family = AF_INET;
  hints.ai_socktype = SOCK_STREAM;
  if (::getaddrinfo(host.c_str(), nullptr, &hints, &res) != 0 || res == nullptr) return false;
  char txt[INET_ADDRSTRLEN] = {};
  ::inet_ntop(AF_INET, &reinterpret_cast<sockaddr_in*>(res->ai_addr)->sin_addr, txt, sizeof(txt));
  ::freeaddrinfo(res);
  ip = txt;
  return true;
}

// Whether a listener bound to `bind` accepts connections addressed to
// `advertised` (both IPv4 text): the same address, or 0.0.0.0.
inline bool bind_serves(const std::string& bind, const std::string& advertised) {
  return bind == "0.0.0.0" || bind == advertised;
}

// Whether an IPv4 address (text) is one of this machine's: 127/8, 0.0.0.0,
// or an address on one of its interfaces (getifaddrs).
inline bool is_this_machine_ipv4(const std::string& ip) {
  in_addr a{};
  if (::inet_pton(AF_INET, ip.c_str(), &a) != 1) return false;
  const uint32_t h = ntohl(a.s_addr);
  if ((h >> 24) == 127 || h == 0) return true;
  ifaddrs* list = nullptr;
  if (::getifaddrs(&list) != 0) return false;
  bool found = false;
  for (ifaddrs* i = list; i != nullptr && !found; i = i->ifa_next) {
    if (i->ifa_addr != nullptr && i->ifa_addr->sa_family == AF_INET)
      found = reinterpret_cast<sockaddr_in*>(i->ifa_addr)->sin_addr.s_addr == a.s_addr;
  }
  ::freeifaddrs(list);
  return found;
}

// Whether a peer at `host` is on another machine: it resolves to an
// address that is not this machine's (a local LAN address is this machine,
// QA 1; a peer there can dial back over loopback). A name that does not
// resolve is not counted (nothing can be said about it here).
inline bool peer_off_loopback(const std::string& host) {
  std::string ip;
  return resolve_ipv4_text(host, ip) && !is_this_machine_ipv4(ip);
}

// A listening socket on host:port; -1 when host is not an IPv4 literal or
// the bind or listen fails (errno says which).
inline int listen_on(const std::string& host, unsigned port, int backlog = 16) {
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(static_cast<uint16_t>(port));
  if (::inet_pton(AF_INET, host.c_str(), &a.sin_addr) != 1) {
    errno = EINVAL;
    return -1;
  }
  int fd = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
  if (fd < 0) return -1;
  int one = 1;
  ::setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
  if (::bind(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) != 0 || ::listen(fd, backlog) != 0) {
    const int e = errno;
    ::close(fd);
    errno = e;
    return -1;
  }
  return fd;
}

// Waits up to timeout_ms for fd to be ready for events.
inline bool wait_fd(int fd, short events, int timeout_ms) {
  pollfd p{fd, events, 0};
  int r;
  do r = ::poll(&p, 1, timeout_ms);
  while (r < 0 && errno == EINTR);
  return r > 0;
}

// Reads one line (without the newline) within timeout_ms. One request or
// reply per connection, so whatever follows the line is not kept. Lines
// carry a placement map (a few KiB) or a slot's objects (docs/MIGRATION.md).
inline bool read_line(int fd, std::string& out, int timeout_ms) {
  out.clear();
  auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeout_ms);
  char buf[65536];
  while (out.size() < (std::size_t{1} << 28)) {
    int left = static_cast<int>(std::chrono::duration_cast<std::chrono::milliseconds>(
                                    end - std::chrono::steady_clock::now()).count());
    if (left <= 0 || !wait_fd(fd, POLLIN, left)) return false;
    ssize_t r = tls::recv(fd, buf, sizeof(buf));
    if (r < 0 && (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR)) continue;
    if (r <= 0) return false;
    if (const void* nl = std::memchr(buf, '\n', static_cast<std::size_t>(r))) {
      out.append(buf, static_cast<std::size_t>(static_cast<const char*>(nl) - buf));
      return true;
    }
    out.append(buf, static_cast<std::size_t>(r));
  }
  return false;
}

inline bool write_all(int fd, const std::string& s) {
  std::size_t done = 0;
  while (done < s.size()) {
    ssize_t w = tls::send(fd, s.data() + done, s.size() - done);
    if (w <= 0) {
      if (w < 0 && errno == EINTR) continue;
      if (w < 0 && (errno == EAGAIN || errno == EWOULDBLOCK) && wait_fd(fd, POLLOUT, 5000)) continue;
      return false;
    }
    done += static_cast<std::size_t>(w);
  }
  while (tls::pending(fd)) {
    if (tls::flush(fd) < 0 || (tls::pending(fd) && !wait_fd(fd, POLLOUT, 5000))) return false;
  }
  return true;
}

// The SNC_TRACE=1 line of one request (A2(a)): caller path, verb, port,
// conn=oneshot or conn=kept, result.
inline void trace_ask(const std::string& line, unsigned port, const char* conn, bool ok) {
  if (!::snc::trace::enabled()) return;
  std::string c = caller_path().empty() ? "-" : caller_path();
  for (char& ch : c) if (ch == ' ') ch = '_';  // one token: "serve PLACEMENT SYNC" -> serve_PLACEMENT_SYNC
  ::snc::trace::emit("ha_ask caller=%s verb=%s port=%u conn=%s ok=%d", c.c_str(), verb_of(line).c_str(), port,
                     conn, ok ? 1 : 0);
}

// All of s by the deadline, without blocking past it (the socket is
// non-blocking).
inline bool send_by(int fd, const std::string& s, int timeout_ms) {
  const auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeout_ms);
  std::size_t off = 0;
  while (off < s.size()) {
    const ssize_t r = tls::send(fd, s.data() + off, s.size() - off, MSG_NOSIGNAL);
    if (r < 0 && errno == EINTR) continue;
    if (r < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) {
      const int left = static_cast<int>(
          std::chrono::duration_cast<std::chrono::milliseconds>(end - std::chrono::steady_clock::now()).count());
      if (left <= 0 || !wait_fd(fd, POLLOUT, left)) return false;
      continue;
    }
    if (r <= 0) return false;
    off += static_cast<std::size_t>(r);
  }
  while (tls::pending(fd)) {
    const int left = static_cast<int>(
        std::chrono::duration_cast<std::chrono::milliseconds>(end - std::chrono::steady_clock::now()).count());
    if (tls::flush(fd) < 0 || (tls::pending(fd) && (left <= 0 || !wait_fd(fd, POLLOUT, left)))) return false;
  }
  return true;
}

// One connection: connect, send `line`, read one reply line (ask's body).
// With end, every step stops at that deadline instead of taking timeout_ms.
inline bool ask_once(const std::string& host, unsigned port, const std::string& line, std::string& reply,
                     int timeout_ms, const std::chrono::steady_clock::time_point* end = nullptr);

// Sends `line` to host:port and reads the reply, all within timeout_ms. One
// connection per request (docs/CONTROL_CONNECTIONS_DESIGN.md). With
// SNC_TRACE=1, one "ha_ask" line per call: caller path, verb, port, result.
inline bool ask(const std::string& host, unsigned port, const std::string& line,
                std::string& reply, int timeout_ms) {
  const bool ok = ask_once(host, port, line, reply, timeout_ms);
  trace_ask(line, port, "oneshot", ok);
  return ok;
}

// As ask, by an absolute deadline (a kept connection's fallback).
inline bool ask_by(const std::string& host, unsigned port, const std::string& line, std::string& reply,
                   std::chrono::steady_clock::time_point end) {
  const bool ok = ask_once(host, port, line, reply, 0, &end);
  trace_ask(line, port, "oneshot", ok);
  return ok;
}

inline bool ask_once(const std::string& host, unsigned port, const std::string& line, std::string& reply,
                     int timeout_ms, const std::chrono::steady_clock::time_point* end) {
  const auto ms = [&] {
    return end ? static_cast<int>(std::chrono::duration_cast<std::chrono::milliseconds>(
                                      *end - std::chrono::steady_clock::now())
                                      .count())
               : timeout_ms;
  };
  if (ms() <= 0) return false;
  int fd = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(static_cast<uint16_t>(port));
  if (::inet_pton(AF_INET, host.c_str(), &a.sin_addr) != 1) {
    ::close(fd);
    return false;
  }
  // Plaintext mode dials loopback only; TLS mode only the configured
  // channels (docs/PORT_AUTHENTICATION_DESIGN.md 5.7).
  tls::Chan chan = tls::Chan::ADMIN;
  std::string name;
  if (!tls::may_dial(a.sin_addr.s_addr) ||
      (tls::on() && !tls::expected(a.sin_addr.s_addr, static_cast<uint16_t>(port), chan, name))) {
    tls::log_refusal("dial", a.sin_addr.s_addr,
                     tls::on() ? "no TLS channel configured for port " + std::to_string(port)
                               : "plaintext mode dials loopback only");
    ::close(fd);
    return false;
  }
  int r = ::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a));
  if (r != 0 && errno != EINPROGRESS) {
    ::close(fd);
    return false;
  }
  int err = 0;
  socklen_t len = sizeof(err);
  if (r != 0 && (!wait_fd(fd, POLLOUT, ms()) ||
                 ::getsockopt(fd, SOL_SOCKET, SO_ERROR, &err, &len) != 0 || err != 0)) {
    ::close(fd);
    return false;
  }
  std::string why;
  const int one = 1;
  ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));  // the request right after the TLS Finished
  if (ms() <= 0 || (tls::on() && !tls::handshake(fd, false, chan, 0, name, ms(), nullptr, &why))) {
    if (!why.empty()) tls::log_refusal("dial", a.sin_addr.s_addr, why);
    ::close(fd);
    return false;
  }
  const bool sent = end ? ms() > 0 && send_by(fd, line + "\n", ms()) : write_all(fd, line + "\n");
  bool ok = sent && ms() > 0 && read_line(fd, reply, ms());
  tls::close(fd);
  return ok;
}

// Registers host:port as `chan`, answered by `name` (docs/PORT_AUTHENTICATION_DESIGN.md
// 5.3): in TLS mode the name is required. "" or why not.
inline std::string expect(const std::string& host, unsigned port, tls::Chan chan, const std::string& name) {
  const std::string at = host + ":" + std::to_string(port);
  std::string text;
  in_addr ip{};
  if (!resolve_ipv4_text(host, text) || ::inet_pton(AF_INET, text.c_str(), &ip) != 1) {
    return at + ": does not resolve to an IPv4 address";
  }
  if (!tls::may_dial(ip.s_addr)) return at + ": not loopback, and without --tls-dir every channel is loopback only";
  if (tls::on() && name.empty()) return at + ": in TLS mode a member is NAME@HOST:PORT";
  if (!name.empty() && !tls::valid_name(name)) return at + ": " + name + " is not a member name";
  return tls::expect(ip.s_addr, static_cast<uint16_t>(port), chan, name);
}

// ---- Kept connections (K0) ------------------------------------------------
//
// Off with SNC_HA_KEEP=0 in the environment: every request is one-shot.
// In TLS mode only for the slot-move callers that ask for it
// (docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md).
inline bool keep_enabled(bool in_tls = false) {
  static const bool on = [] {
    const char* v = std::getenv("SNC_HA_KEEP");
    return v == nullptr || std::strcmp(v, "0") != 0;
  }();
  return on && (in_tls || !tls::on());
}

// A kept TLS connection (proposal R1, R2) closes after an hour, or from 30
// days before the first certificate in the peer's chain expires (the expiry
// warning); before each request its chain is checked again.
inline std::chrono::system_clock::time_point keep_until(int fd) {
  auto until = std::chrono::system_clock::now() + std::chrono::hours(1);
  if (const long long at = tls::chain_not_after(fd); at != 0) {
    until = std::min(until, std::chrono::system_clock::from_time_t(at) - std::chrono::hours(24 * 30));
  }
  return until;
}
// False, with the reason logged, when the kept connection `what` must close.
inline bool keep_ok(int fd, std::chrono::system_clock::time_point until, const std::string& what) {
  std::string why;
  if (std::chrono::system_clock::now() >= until) {
    why = "age cap";
  } else if (!tls::chain_valid(fd, &why)) {
    why = "peer chain invalid: " + why;
  } else {
    return true;
  }
  std::fprintf(stderr, "snc: kept connection %s closed: %s\n", what.c_str(), why.c_str());
  return false;
}

// Verbs the library may resend once, one-shot, after a kept request failed
// with no reply byte on a reused connection (design 4.2, 4.7). Read-only
// only; no other verb, idempotent or not, is ever resent.
inline bool read_only_verb(const std::string& line) {
  for (const std::string v : {"MOVE INFO", "MOVE ROLE", "MOVE HAVE", "READ", "PLACEMENT GET"}) {
    // The verb alone ("MOVE ROLE") or followed by its arguments.
    if (line.rfind(v, 0) == 0 && (line.size() == v.size() || line[v.size()] == ' ')) return true;
  }
  return false;
}

// Closes with RST (SO_LINGER {1, 0}): ends the client's side at once and
// stops its retransmissions. Hygiene only: a request the server already
// received may still run (design 4.5).
inline void close_rst(int fd) {
  linger l{1, 0};
  ::setsockopt(fd, SOL_SOCKET, SO_LINGER, &l, sizeof(l));
  tls::close(fd);
}

// One kept connection to one admin port, for an eligible caller only
// (design 4.2's closed list; in K0 the test_migrate probe and node_info).
//
//   - Never on a request's path: a request with no confirmed connection
//     goes one-shot (ask), and a background thread runs the "KEEP 1"
//     handshake; only later requests use the result. A failed handshake
//     (old server, --no-keep, NO busy, timeout) is retried at most once per
//     60 s, and nothing prefixed is ever sent to a server that did not
//     answer "OK keep" on that connection. In TLS mode (proposal R3) the
//     handshake is instead the request's own dial, on its deadline, so a
//     request never has two dials open; refused, the request goes one-shot.
//   - One request at a time: a caller that finds it in use goes one-shot.
//   - A request is "K <seq> <line>", sent and answered by one deadline; the
//     reply must be "<seq> <reply>" with nothing after it. A reply saying the
//     server could not parse the request is returned, then the link closed. On timeout, short reply, EOF, error, a wrong
//     sequence number or stray bytes, the connection is closed with RST and
//     never reused, and the request returns false: false means "unknown",
//     never "not executed".
//   - One resend, one-shot within the same deadline, only for a read-only
//     verb, on a connection that had answered before, when no reply byte
//     arrived (a server's idle close crossing the request).
//   - Idle 20 s: closed by the client, before the server's 30 s.
class Conn {
 public:
  static constexpr int kIdleMs = 20000;
  static constexpr int kRetryMs = 60000;
  static constexpr int kHandshakeMs = 1000;

  // in_tls: also in TLS mode, with the checks of keep_until and keep_ok.
  Conn(std::string host, unsigned port, bool in_tls = false)
      : host_(std::move(host)), port_(port), tls_(in_tls) {}
  ~Conn() {
    std::thread t;
    {
      std::lock_guard<std::mutex> g(mu_);
      stop_ = true;
      t = std::move(hs_);
    }
    if (t.joinable()) t.join();
    if (fd_ >= 0) tls::close(fd_);
  }
  Conn(const Conn&) = delete;
  Conn& operator=(const Conn&) = delete;

  bool ask(const std::string& line, std::string& reply, int timeout_ms) {
    const auto t0 = std::chrono::steady_clock::now();
    int fd = -1;
    bool reused = false;
    {
      std::unique_lock<std::mutex> g(mu_);
      if (fd_ >= 0 && !in_use_) {
        const bool stale = t0 - idle_since_ >= std::chrono::milliseconds(kIdleMs);
        if (stale || !idle_ok(fd_) || (tls::on() && !keep_ok(fd_, until_, "to port " + std::to_string(port_)))) {
          close_rst(fd_);  // idle too long, or the server closed it (EOF, RST, stray bytes)
          fd_ = -1;
        } else {
          fd = fd_;
          reused = used_;
          in_use_ = true;
        }
      }
      if (fd < 0 && tls_ && keep_enabled(true) && !in_use_ && !stop_ && t0 >= next_try_) {
        // TLS (proposal R3): the KEEP dial is this request's only dial, on
        // its deadline, so no request makes two dials at once.
        in_use_ = true;
        g.unlock();
        std::chrono::system_clock::time_point until{};
        const int nfd = dial_keep(left(t0, timeout_ms), until);
        g.lock();
        if (nfd >= 0) {
          fd = fd_ = nfd;
          until_ = until;
          used_ = false;
        } else {
          in_use_ = false;
          next_try_ = std::chrono::steady_clock::now() + std::chrono::milliseconds(kRetryMs);
        }
      }
      if (fd < 0) {
        if (!tls_) start_handshake(g);
        g.unlock();
        return ask_by(host_, port_, line, reply, t0 + std::chrono::milliseconds(timeout_ms));
      }
    }
    bool any_byte = false;
    const bool ok = request(fd, line, reply, t0 + std::chrono::milliseconds(timeout_ms), any_byte);
    // A request the server could not parse: answered, but never reuse the link (R4).
    const bool keep = ok && reply != "NO bad request" && reply != "NO unknown request";
    trace_ask(line, port_, "kept", ok);
    {
      std::unique_lock<std::mutex> g(mu_);
      in_use_ = false;
      if (keep) {
        used_ = true;
        idle_since_ = std::chrono::steady_clock::now();
      } else {
        close_rst(fd_);
        fd_ = -1;
        if (tls_) next_try_ = std::chrono::steady_clock::now();
        else if (!ok) start_handshake(g, /*now_ok=*/true);
      }
    }
    if (ok) return true;
    if (reused && !any_byte && read_only_verb(line)) {
      return ask_by(host_, port_, line, reply, t0 + std::chrono::milliseconds(timeout_ms));
    }
    return false;
  }

  // Tests: whether a confirmed connection is held now.
  bool kept() {
    std::lock_guard<std::mutex> g(mu_);
    return fd_ >= 0;
  }

 private:
  // An idle connection is fine if nothing is readable and no error.
  static bool idle_ok(int fd) {
    pollfd p{fd, POLLIN, 0};
    int r;
    do r = ::poll(&p, 1, 0);
    while (r < 0 && errno == EINTR);
    return r == 0;
  }

  // Starts the background handshake if none runs, none is held, and the
  // last failure is 60 s old (now_ok: a request failed on a confirmed
  // connection; the server did support keep-alive, so try again at once).
  void start_handshake(std::unique_lock<std::mutex>& g, bool now_ok = false) {
    (void)g;
    if (!keep_enabled(tls_) || stop_ || handshaking_ || fd_ >= 0) return;
    const auto now = std::chrono::steady_clock::now();
    if (!now_ok && now < next_try_) return;
    if (hs_.joinable()) hs_.join();  // finished: handshaking_ is false
    try {
      hs_ = std::thread([this] { handshake(); });
      handshaking_ = true;
    } catch (const std::system_error&) {
      next_try_ = now + std::chrono::milliseconds(kRetryMs);  // as a failed handshake; the request goes one-shot
    }
  }

  // One kHandshakeMs budget for the connect, the send and the reply
  // together, so a silent server holds the destructor at most that long.
  void handshake() {
    std::chrono::system_clock::time_point until{};
    const int fd = dial_keep(kHandshakeMs, until);
    std::lock_guard<std::mutex> g(mu_);
    handshaking_ = false;
    if (fd >= 0 && !stop_) {
      fd_ = fd;
      used_ = false;
      idle_since_ = std::chrono::steady_clock::now();
      until_ = until;
      return;
    }
    if (fd >= 0) close_rst(fd);
    next_try_ = std::chrono::steady_clock::now() + std::chrono::milliseconds(kRetryMs);
  }

  static int left(std::chrono::steady_clock::time_point t0, int timeout_ms) {
    return timeout_ms - static_cast<int>(
                            std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - t0)
                                .count());
  }

  // Connect, TLS, "KEEP 1" -> "OK keep", all within ms: the fd, or -1.
  int dial_keep(int ms, std::chrono::system_clock::time_point& until) {
    const auto t0 = std::chrono::steady_clock::now();
    const auto l = [&] { return left(t0, ms); };
    int fd = ms > 0 ? connect_to(ms) : -1;
    bool ok = false;
    if (fd >= 0) {
      int one = 1;
      ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
      std::string got;
      bool any = false;
      ok = l() > 0 && tls_handshake(fd, l()) && l() > 0 && send_by(fd, "KEEP 1\n", l()) && l() > 0 &&
           read_reply(fd, got, l(), any) && got == "OK keep";
    }
    trace_ask("KEEP 1", port_, "handshake", ok);  // A2(a): a KEEP is visible in the trace
    if (!ok && fd >= 0) close_rst(fd);
    if (!ok) return -1;
    until = keep_until(fd);
    return fd;
  }

  // In TLS mode, as ask_once: only to the member configured at host:port,
  // and not when its chain is already within the expiry warning.
  bool tls_handshake(int fd, int timeout_ms) const {
    if (!tls::on()) return true;
    in_addr ip{};
    tls::Chan chan = tls::Chan::ADMIN;
    std::string name, why;
    if (::inet_pton(AF_INET, host_.c_str(), &ip) != 1 ||
        !tls::expected(ip.s_addr, static_cast<uint16_t>(port_), chan, name)) {
      return false;
    }
    if (!tls::handshake(fd, false, chan, 0, name, timeout_ms, nullptr, &why)) {
      tls::log_refusal("dial", ip.s_addr, why);
      return false;
    }
    return keep_until(fd) > std::chrono::system_clock::now();
  }

  int connect_to(int timeout_ms) const {
    int fd = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    if (fd < 0) return -1;
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(static_cast<uint16_t>(port_));
    if (::inet_pton(AF_INET, host_.c_str(), &a.sin_addr) != 1 || !tls::may_dial(a.sin_addr.s_addr)) {
      ::close(fd);
      return -1;
    }
    const int r = ::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a));
    int err = 0;
    socklen_t len = sizeof(err);
    if (r != 0 && (errno != EINPROGRESS || !wait_fd(fd, POLLOUT, timeout_ms) ||
                   ::getsockopt(fd, SOL_SOCKET, SO_ERROR, &err, &len) != 0 || err != 0)) {
      ::close(fd);
      return -1;
    }
    return fd;
  }


  // One reply line within timeout_ms; false if anything follows its
  // newline (the server sends one reply per request). any: a byte arrived.
  static bool read_reply(int fd, std::string& out, int timeout_ms, bool& any) {
    out.clear();
    const auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeout_ms);
    char buf[65536];
    while (out.size() < (std::size_t{1} << 28)) {
      const int left = static_cast<int>(
          std::chrono::duration_cast<std::chrono::milliseconds>(end - std::chrono::steady_clock::now()).count());
      if (left <= 0 || !wait_fd(fd, POLLIN, left)) return false;
      const ssize_t r = tls::recv(fd, buf, sizeof(buf), 0);
      if (r < 0 && errno == EINTR) continue;
      if (r < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) continue;
      if (r <= 0) return false;
      any = true;
      out.append(buf, static_cast<std::size_t>(r));
      const auto nl = out.find('\n');
      if (nl != std::string::npos) {
        if (nl + 1 != out.size()) return false;  // stray bytes after the reply
        out.resize(nl);
        return true;
      }
    }
    return false;
  }

  // One request on the kept connection fd: send and reply by one deadline.
  bool request(int fd, const std::string& line, std::string& reply, std::chrono::steady_clock::time_point end,
               bool& any) {
    const auto l = [&] {
      return static_cast<int>(
          std::chrono::duration_cast<std::chrono::milliseconds>(end - std::chrono::steady_clock::now()).count());
    };
    const std::string seq = std::to_string(++seq_);
    if (l() <= 0) return false;
    const unsigned uto = static_cast<unsigned>(l());
    ::setsockopt(fd, IPPROTO_TCP, TCP_USER_TIMEOUT, &uto, sizeof(uto));
    if (!send_by(fd, "K " + seq + " " + line + "\n", l())) return false;
    std::string got;
    if (l() <= 0 || !read_reply(fd, got, l(), any)) return false;
    if (got.size() < seq.size() + 1 || got.compare(0, seq.size(), seq) != 0 || got[seq.size()] != ' ') {
      return false;  // not this request's reply
    }
    reply = got.substr(seq.size() + 1);
    return true;
  }

  const std::string host_;
  const unsigned port_;
  const bool tls_;
  std::chrono::system_clock::time_point until_{};
  std::mutex mu_;
  int fd_ = -1;  // the confirmed connection, while not in use or in use by one request
  bool in_use_ = false, used_ = false, handshaking_ = false, stop_ = false;
  // Per Conn, not per connection: numbers never repeat across reconnects
  // (a stricter form of design 4.1). Only the request holding in_use_
  // touches it.
  unsigned long long seq_ = 0;
  std::chrono::steady_clock::time_point idle_since_{}, next_try_{};
  std::thread hs_;
};

}  // namespace snc::ha
