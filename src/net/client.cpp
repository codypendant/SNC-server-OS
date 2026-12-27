// Client: one TCP connection per shard and the server's slot map.
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/epoll.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <cstring>
#include <thread>

#include "snc/net.h"
#include "snc/tls.h"

namespace snc::net {

namespace {
constexpr std::size_t kReadChunk = 256u << 10;

i64 now_ns() {
  return std::chrono::duration_cast<std::chrono::nanoseconds>(
             std::chrono::steady_clock::now().time_since_epoch())
      .count();
}

}  // namespace

int dial(const std::string& host, u16 port, int timeout_ms, std::string* why) {
  int fd = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
  if (fd < 0) return -1;
  if (timeout_ms > 0) {
    timeval tv{timeout_ms / 1000, (timeout_ms % 1000) * 1000};
    ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
  }
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(port);
  if (::inet_pton(AF_INET, host.c_str(), &a.sin_addr) != 1 || !tls::may_dial(a.sin_addr.s_addr)) {
    ::close(fd);
    errno = EACCES;
    if (why) *why = host + ": plaintext mode dials loopback only";
    return -1;
  }
  if (::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) != 0) {
    if (why) *why = std::strerror(errno);
    ::close(fd);
    return -1;
  }
  int one = 1;
  ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
  std::string w;
  if (tls::on() && !tls::handshake(fd, false, tls::Chan::CLIENT, 0, "", timeout_ms > 0 ? timeout_ms : 5000, nullptr, &w)) {
    ::close(fd);
    errno = ECONNREFUSED;
    if (why) *why = "TLS: " + w;
    return -1;
  }
  return fd;
}

namespace {

bool write_all(int fd, const void* p, std::size_t n) {
  const u8* b = static_cast<const u8*>(p);
  while (n > 0) {
    ssize_t w = tls::send(fd, b, n, MSG_NOSIGNAL);
    if (w <= 0) return false;
    b += w;
    n -= static_cast<std::size_t>(w);
  }
  return true;
}

bool read_all(int fd, void* p, std::size_t n) {
  u8* b = static_cast<u8*>(p);
  while (n > 0) {
    ssize_t r = tls::recv(fd, b, n, 0);
    if (r <= 0) return false;
    b += r;
    n -= static_cast<std::size_t>(r);
  }
  return true;
}

// Is the node at the other end of this connection a primary (docs/RETRIES.md, client side)? A DELETE without a target
// changes nothing, and a standby refuses it before anything else; it answers some reads and TOPOLOGY as a primary does.
bool ask_role(int fd) {
  wire::ReqHeader q{};
  q.len = sizeof(q);
  q.kind = wire::Kind::DELETE;
  return write_all(fd, &q, sizeof(q));
}

bool is_primary(int fd) {
  wire::RespHeader r;
  if (!read_all(fd, &r, sizeof(r))) return false;
  errno = EPROTO;
  if (r.kind != wire::Kind::RESP || r.req_id != 0 || r.len < sizeof(r) || r.len > wire::kMaxFrame) return false;
  std::vector<u8> body(r.len - sizeof(r));
  if (!read_all(fd, body.data(), body.size())) return false;
  errno = EAGAIN;
  const auto st = static_cast<Status>(r.status);
  return st == Status::E_NOT_FOUND || st == Status::E_MOVED || st == Status::E_MIGRATING || st == Status::E_OVERLOADED;
}
}  // namespace

Client::~Client() { close_links(); }

void Client::close_links() {
  for (Link& l : links_) {
    if (l.fd >= 0) tls::close(l.fd);
    l.fd = -1;
  }
  if (epfd_ >= 0) ::close(epfd_);
  epfd_ = -1;
}

bool Client::connect(const std::string& host, u16 base_port) {
  if (endpoints_.empty()) endpoints_.push_back({host, base_port});
  else endpoints_[0] = {host, base_port};
  current_ = 0;
  return open(host, base_port);
}

void Client::add_endpoint(const std::string& host, u16 base_port) {
  if (endpoints_.empty()) endpoints_.push_back({host, base_port});  // replaced by connect()
  endpoints_.push_back({host, base_port});
}

void Client::enable_session(int failover_ms, int request_timeout_ms) {
  sessions_ = true;
  failover_ms_ = failover_ms;
  request_timeout_ms_ = request_timeout_ms;
}

bool Client::open(const std::string& host, u16 base_port) {
  auto fail = [&](const char* what) {
    error_ = std::string(what) + ": " + std::strerror(errno);
    return false;
  };
  const int tmo = sessions_ ? request_timeout_ms_ : 0;
  std::string why;
  int fd0 = dial(host, base_port, tmo, &why);
  if (fd0 < 0) {
    error_ = "connect shard 0: " + why;
    return false;
  }

  wire::ReqHeader q{};
  q.len = sizeof(q);
  q.kind = wire::Kind::TOPOLOGY;
  wire::RespHeader h;
  wire::TopologyBody b;
  if (!write_all(fd0, &q, sizeof(q)) || !read_all(fd0, &h, sizeof(h))) {
    tls::close(fd0);
    return fail("topology");
  }
  if (h.kind != wire::Kind::RESP || h.len != sizeof(h) + sizeof(b) || !read_all(fd0, &b, sizeof(b))) {
    tls::close(fd0);
    errno = EPROTO;
    return fail("topology");
  }
  if (sessions_ && !(ask_role(fd0) && is_primary(fd0))) {
    tls::close(fd0);
    return fail("no primary");
  }
  if (!links_.empty() && b.n_shards != map_.n_shards) {
    tls::close(fd0);
    errno = EPROTO;
    return fail("another shard count");
  }
  map_.epoch = b.map_epoch;
  map_.n_shards = b.n_shards;
  std::memcpy(map_.owner.data(), b.owner, sizeof(b.owner));

  epfd_ = ::epoll_create1(EPOLL_CLOEXEC);
  if (epfd_ < 0) return fail("epoll_create1");
  links_.resize(map_.n_shards);
  links_[0].fd = fd0;
  for (u16 s = 1; s < map_.n_shards; ++s) {
    links_[s].fd = dial(host, static_cast<u16>(base_port + s), tmo, &why);
    if (links_[s].fd < 0) {
      error_ = "connect shard: " + why;
      return false;
    }
  }
  if (sessions_) {
    for (u16 s = 1; s < map_.n_shards; ++s)
      if (!ask_role(links_[s].fd)) return fail("no primary");
    for (u16 s = 1; s < map_.n_shards; ++s)
      if (!is_primary(links_[s].fd)) return fail("no primary");
  }
  for (u16 s = 0; s < map_.n_shards; ++s) {
    Link& l = links_[s];
    int flags = 1;
    ::ioctl(l.fd, FIONBIO, &flags);
    l.in.assign(kReadChunk, 0);
    l.in_len = 0;
    l.out.clear();
    l.out_off = 0;
    l.want_out = false;
    epoll_event ev{};
    ev.events = EPOLLIN;
    ev.data.u32 = s;
    if (::epoll_ctl(epfd_, EPOLL_CTL_ADD, l.fd, &ev) != 0) return fail("epoll_ctl");
  }
  return true;
}

void Client::queue_open(Link& l) {
  wire::ReqHeader q{};
  q.len = sizeof(q);
  q.kind = wire::Kind::OPEN;
  q.req_id = kOpenReqId;
  const auto* p = reinterpret_cast<const u8*>(&q);
  l.out.insert(l.out.end(), p, p + sizeof(q));
  l.opening = true;
}

void Client::send(u16 shard, const wire::ReqHeader& h, ByteView args) {
  Link& l = links_[shard];
  wire::ReqHeader q = h;
  const bool seq = sessions_ && (h.kind == wire::Kind::EXEC || h.kind == wire::Kind::CREATE);
  wire::SeqPrefix sp{l.session, 0};
  if (seq) {
    q.flags |= wire::kReqSequenced;
    sp.seq = l.next_seq++;
  }
  // Until the shard's session is open, requests wait in order behind its OPEN.
  const bool hold = sessions_ && (l.held > 0 || (seq && l.session.is_null()));
  if (hold && !l.opening) queue_open(l);
  q.len = static_cast<u32>(sizeof(q) + (seq ? sizeof(sp) : 0)) + args.len;
  const std::size_t at = l.out.size();
  const auto* p = reinterpret_cast<const u8*>(&q);
  l.out.insert(l.out.end(), p, p + sizeof(q));
  if (seq) {
    const auto* x = reinterpret_cast<const u8*>(&sp);
    l.out.insert(l.out.end(), x, x + sizeof(sp));
  }
  if (args.len) l.out.insert(l.out.end(), args.data, args.data + args.len);
  if (sessions_) {
    // Kept until answered, to resend after a failover.
    l.order[h.req_id] = l.base + l.unanswered.size();
    l.unanswered.emplace_back(l.out.begin() + static_cast<std::ptrdiff_t>(at), l.out.end());
    l.sent_ns.push_back(now_ns());
    if (hold) {
      l.out.resize(at);
      ++l.held;
    }
  }
}

void Client::opened(Link& l, const ObjectID& session) {
  l.session = session;
  l.opening = false;
  opened_now_ = true;
  for (std::size_t i = l.unanswered.size() - l.held; i < l.unanswered.size(); ++i) {
    auto& req = l.unanswered[i];
    wire::ReqHeader q;
    std::memcpy(&q, req.data(), sizeof(q));
    if (q.flags & wire::kReqSequenced) std::memcpy(req.data() + sizeof(q), &session, sizeof(session));
    l.out.insert(l.out.end(), req.begin(), req.end());
  }
  l.held = 0;
}

bool Client::fail_over() {
  if (!sessions_ || endpoints_.empty()) return false;
  ++failovers_;
  const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(failover_ms_);
  while (std::chrono::steady_clock::now() < deadline) {
    current_ = (current_ + 1) % endpoints_.size();
    close_links();
    const Endpoint& e = endpoints_[current_];
    if (open(e.host, e.port)) {
      // Resend what was not answered, in its original order.
      const i64 now = now_ns();
      for (Link& l : links_) {
        l.retry.clear();  // a refused replay is among the unanswered
        if (l.opening) queue_open(l);
        for (std::size_t i = 0; i < l.unanswered.size() - l.held; ++i) {
          const auto& req = l.unanswered[i];
          if (req.empty()) continue;
          l.out.insert(l.out.end(), req.begin(), req.end());
          ++resends_;
          max_resend_age_ns_ = std::max(max_resend_age_ns_, now - l.sent_ns[i]);
        }
      }
      progress_ns_ = now_ns();
      return true;
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(20));
  }
  error_ = "failover: no primary answered: " + error_;
  return false;
}

bool Client::flush_all() {
  for (u32 s = 0; s < links_.size(); ++s) {
    Link& l = links_[s];
    while (l.out_off < l.out.size() || tls::pending(l.fd)) {
      ssize_t n = tls::send(l.fd, l.out.data() + l.out_off, l.out.size() - l.out_off, MSG_NOSIGNAL | MSG_DONTWAIT);
      if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR)) break;
      if (n < 0) {
        error_ = std::string("send: ") + std::strerror(errno);
        return false;
      }
      l.out_off += static_cast<std::size_t>(n);
      if (n == 0 && !tls::pending(l.fd)) break;
    }
    if (l.out_off == l.out.size()) {
      l.out.clear();
      l.out_off = 0;
    }
    const bool owed = !l.out.empty() || tls::pending(l.fd);
    if (owed != l.want_out) {
      epoll_event ev{};
      ev.events = EPOLLIN | (owed ? EPOLLOUT : 0u);
      ev.data.u32 = s;
      if (::epoll_ctl(epfd_, EPOLL_CTL_MOD, l.fd, &ev) != 0) {
        error_ = std::string("epoll_ctl: ") + std::strerror(errno);
        return false;
      }
      l.want_out = owed;
    }
  }
  return true;
}

int Client::read_link(Link& l, OnResponse on, void* ctx) {
  if (l.in.size() - l.in_len < kReadChunk / 2) l.in.resize(l.in.size() * 2);
  ssize_t n = tls::recv(l.fd, l.in.data() + l.in_len, l.in.size() - l.in_len, MSG_DONTWAIT);
  if (n == 0) {
    error_ = "server closed the connection";
    return -1;
  }
  if (n < 0) {
    if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) return 0;
    error_ = std::string("recv: ") + std::strerror(errno);
    return -1;
  }
  l.in_len += static_cast<std::size_t>(n);
  int got = 0;
  std::size_t pos = 0;
  while (l.in_len - pos >= sizeof(wire::RespHeader)) {
    wire::RespHeader h;
    std::memcpy(&h, l.in.data() + pos, sizeof(h));
    if (h.len < sizeof(h)) {
      error_ = "bad response frame";
      return -1;
    }
    if (l.in_len - pos < h.len) break;
    if (sessions_ && h.req_id == kOpenReqId) {
      const Status st = static_cast<Status>(h.status);
      if (st == Status::OK) {
        opened(l, h.id);
      } else if (st == Status::E_OVERLOADED) {
        queue_open(l);
      } else {
        error_ = std::string("open session: ") + status_name(st);
        return -1;  // fail over; the open is sent again
      }
      pos += h.len;
      continue;
    }
    if (sessions_) {
      // S1.2: a duplicate of a request the node already applied, refused
      // only for waiter room (E_OVERLOADED marked replayed). It is not an
      // answer: resent later with the same sequence, so the node answers it
      // from its session. Handing it to the caller would invite a resend as
      // a new request, which applies it twice (docs/RETRIES.md).
      // It never reaches the caller: one whose request was already
      // answered (a late copy) is dropped. A refusal is not progress: a
      // replay refused for request_timeout_ms counts as a failed node.
      if (static_cast<Status>(h.status) == Status::E_OVERLOADED && (h.flags & wire::kRespReplayed)) {
        if (l.order.count(h.req_id)) {
          const i64 now = now_ns();
          auto [rt, fresh] = l.retry.try_emplace(h.req_id);
          if (fresh) {
            rt->second.first_ns = now;
            rt->second.backoff_ns = kReplayRetryNs;
          } else {
            rt->second.backoff_ns = std::min(rt->second.backoff_ns * 2, kReplayRetryMaxNs);
          }
          rt->second.due_ns = now + rt->second.backoff_ns;
          ++replay_retries_;
        }
        pos += h.len;
        continue;
      }
      if (static_cast<Status>(h.status) == Status::E_STANDBY ||
          static_cast<Status>(h.status) == Status::E_FENCED || static_cast<Status>(h.status) == Status::E_STALE) {
        error_ = "the node is no longer the primary";
        return -1;  // fail over; the request is resent
      }
      auto it = l.order.find(h.req_id);
      l.retry.erase(h.req_id);
      if (it != l.order.end()) {
        auto& req = l.unanswered[it->second - l.base];
        // In doubt (docs/RETRIES.md): the session is gone, so this request may
        // have run under it or not. New requests go to a new session.
        if (static_cast<Status>(h.status) == Status::E_SESSION_EXPIRED &&
            std::memcmp(req.data() + sizeof(wire::ReqHeader), &l.session, sizeof(ObjectID)) == 0) {
          l.session = ObjectID{};
          l.next_seq = 1;
        }
        req.clear();
        l.order.erase(it);
        while (!l.unanswered.empty() && l.unanswered.front().empty()) {
          l.unanswered.pop_front();
          l.sent_ns.pop_front();
          ++l.base;
        }
      }
    }
    if (h.flags & wire::kRespForwarded) ++forwarded_;
    on(ctx, h, ByteView(l.in.data() + pos + sizeof(h), h.len - static_cast<u32>(sizeof(h))));
    pos += h.len;
    ++got;
  }
  std::memmove(l.in.data(), l.in.data() + pos, l.in_len - pos);
  l.in_len -= pos;
  return got;
}

int Client::next_retry_ms() const {
  i64 due = INT64_MAX;
  for (const Link& l : links_)
    for (const auto& [req_id, rt] : l.retry) due = std::min(due, rt.due_ns);
  if (due == INT64_MAX) return -1;
  const i64 left = due - now_ns();
  return left <= 0 ? 0 : static_cast<int>((left + 999999) / 1000000);
}

int Client::poll(OnResponse on, void* ctx, int timeout_ms) {
  if (sessions_) {
    const i64 now = now_ns();
    for (Link& l : links_) {
      for (auto& [req_id, rt] : l.retry) {
        if (rt.due_ns > now) continue;
        auto it = l.order.find(req_id);
        if (it == l.order.end()) continue;  // answered meanwhile; erased on its answer
        const auto& req = l.unanswered[it->second - l.base];
        l.out.insert(l.out.end(), req.begin(), req.end());
        ++resends_;
        rt.due_ns = INT64_MAX;  // until its next refusal or answer
      }
    }
    // A replay refused for request_timeout_ms: the node is not making it
    // durable. Fail over, as for a request left unanswered that long.
    if (request_timeout_ms_ > 0) {
      for (const Link& l : links_) {
        for (const auto& [req_id, rt] : l.retry) {
          if (now - rt.first_ns > i64(request_timeout_ms_) * 1000000) {
            ++timeouts_;
            error_ = "a replay refused for " + std::to_string(request_timeout_ms_) + " ms";
            return fail_over() ? 0 : -1;
          }
        }
      }
    }
    const int wake = next_retry_ms();
    if (wake >= 0 && (timeout_ms < 0 || timeout_ms > wake)) timeout_ms = wake;
  }
  if (!flush_all()) return fail_over() ? 0 : -1;
  const bool timed = sessions_ && request_timeout_ms_ > 0;
  if (timed && timeout_ms > request_timeout_ms_) timeout_ms = request_timeout_ms_;
  epoll_event evs[64];
  const i64 until = now_ns() + i64(timeout_ms) * 1000000;
  int n = 0, got = 0;
  // An OPEN's answer releases held requests: wait on for their answers.
  do {
    opened_now_ = false;
    const int wait = timeout_ms < 0 ? -1 : static_cast<int>((std::max<i64>(0, until - now_ns()) + 999999) / 1000000);
    n = ::epoll_wait(epfd_, evs, 64, wait);
    for (int i = 0; i < n; ++i) {
      if (!(evs[i].events & (EPOLLIN | EPOLLERR | EPOLLHUP))) continue;
      int r = read_link(links_[evs[i].data.u32], on, ctx);
      if (r < 0) return fail_over() ? got : -1;
      got += r;
    }
    if (n > 0 && !flush_all()) return fail_over() ? got : -1;
  } while (got == 0 && opened_now_ && (timeout_ms < 0 || now_ns() < until));
  if (timed) {
    const i64 now = now_ns();
    bool waiting = false;
    for (const Link& l : links_) waiting |= !l.unanswered.empty();
    if (got > 0 || !waiting || progress_ns_ == 0) {
      progress_ns_ = now;
    } else if (now - progress_ns_ > i64(request_timeout_ms_) * 1000000) {
      ++timeouts_;
      error_ = "no answer in " + std::to_string(request_timeout_ms_) + " ms";
      return fail_over() ? got : -1;
    }
  }
  return got;
}

}  // namespace snc::net
