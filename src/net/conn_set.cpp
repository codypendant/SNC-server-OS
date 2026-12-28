// ConnSet: a listening socket and its connections on one thread.
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <unistd.h>

#include <algorithm>
#include <cstdio>
#include <cstdlib>

#include "snc/net.h"
#include "snc/tls.h"

namespace snc::net {

namespace {
constexpr u32 kReadChunk = 64u << 10;
// Output a client has not read: past kOutSoft no more of its requests run,
// past kOutHard it is closed. Between them only answers already owed land.
constexpr std::size_t kOutSoft = 1u << 20;
constexpr std::size_t kOutHard = 8u << 20;
constexpr int kMaxEvents = 64;

[[noreturn]] void die(const char* what) {
  std::perror(what);
  std::abort();
}
}  // namespace

struct ConnSet::Conn {
  int fd = -1;
  u64 number = 0;
  u32 refs = 1;  // the open connection holds one
  u32 events = 0;
  bool closed = false;
  bool dirty = false;    // in dirty_, holding a ref
  bool blocked = false;  // the socket is full; waiting for EPOLLOUT
  bool eof = false;      // the client shut its side; answer what it sent, then close
  std::vector<u8> in;
  std::size_t in_len = 0;
  std::vector<u8> out;
  std::size_t out_off = 0;

  std::size_t queued() const { return out.size() - out_off; }
  bool idle() const { return queued() == 0 && refs == 1u + dirty && !tls::pending(fd); }
};

ConnSet::ConnSet(const std::string& host, u16 port, OnRequest on_request, void* user)
    : on_request_(on_request), user_(user) {
  listen_fd_ = ::socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
  if (listen_fd_ < 0) die("socket");
  int one = 1;
  ::setsockopt(listen_fd_, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(port);
  // The address is in the message (docs/LISTENER_EXPOSURE.md): --host now
  // names every listener, so a wrong one should say which.
  const std::string where = host + ":" + std::to_string(port);
  if (::inet_pton(AF_INET, host.c_str(), &a.sin_addr) != 1) die(("inet_pton " + where).c_str());
  if (::bind(listen_fd_, reinterpret_cast<sockaddr*>(&a), sizeof(a)) != 0) die(("bind " + where).c_str());
  if (::listen(listen_fd_, 1024) != 0) die("listen");
  epfd_ = ::epoll_create1(EPOLL_CLOEXEC);
  if (epfd_ < 0) die("epoll_create1");
  epoll_event ev{};
  ev.events = EPOLLIN;
  ev.data.ptr = nullptr;  // the listener
  if (::epoll_ctl(epfd_, EPOLL_CTL_ADD, listen_fd_, &ev) != 0) die("epoll_ctl");
  if (tls::on()) {
    acc_ = std::make_unique<tls::Acceptor>("client", tls::Chan::CLIENT, tls::CLIENT | tls::OPERATOR);
    if (::epoll_ctl(epfd_, EPOLL_CTL_ADD, acc_->fd(), &ev) != 0) die("epoll_ctl");  // handshakes ended
  }
}

ConnSet::~ConnSet() {
  acc_.reset();
  for (Conn* c : conns_) {
    tls::close(c->fd);
    delete c;
  }
  ::close(epfd_);
  ::close(listen_fd_);
}

void ConnSet::hold(Conn* c) { ++c->refs; }
u64 ConnSet::number(const Conn* c) { return c->number; }

void ConnSet::release(Conn* c) {
  if (--c->refs == 0) delete c;
}

// At most 16 a poll, so a connection flood leaves the shard its other work;
// the listener is level-triggered, so the rest come next poll.
void ConnSet::accept_all() {
  for (int i = 0; i < 16; ++i) {
    sockaddr_in a{};
    socklen_t al = sizeof(a);
    int fd = ::accept4(listen_fd_, reinterpret_cast<sockaddr*>(&a), &al, SOCK_NONBLOCK | SOCK_CLOEXEC);
    if (fd < 0) return;
    int one = 1;
    ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
    if (acc_) acc_->add(fd, a.sin_addr.s_addr);
    else add_conn(fd);
  }
}

void ConnSet::add_conn(int fd) {
  auto* c = new Conn;
  c->fd = fd;
  c->events = EPOLLIN;
  epoll_event ev{};
  ev.events = c->events;
  ev.data.ptr = c;
  if (::epoll_ctl(epfd_, EPOLL_CTL_ADD, fd, &ev) != 0) die("epoll_ctl");
  conns_.push_back(c);
  c->number = ++stats_.accepted;
}

void ConnSet::close_conn(Conn* c) {
  if (c->closed) return;
  ::epoll_ctl(epfd_, EPOLL_CTL_DEL, c->fd, nullptr);
  tls::close(c->fd);
  c->fd = -1;
  c->closed = true;
  conns_.erase(std::find(conns_.begin(), conns_.end(), c));
  release(c);
}

// Level-triggered: a readable socket we will not read must leave the set, or
// the loop wakes for it forever.
void ConnSet::watch(Conn* c) {
  u32 want = 0;
  if (!c->eof && c->queued() <= kOutSoft) want |= EPOLLIN;
  if (c->blocked) want |= EPOLLOUT;
  if (want == c->events) return;
  epoll_event ev{};
  ev.events = want;
  ev.data.ptr = c;
  if (::epoll_ctl(epfd_, EPOLL_CTL_MOD, c->fd, &ev) != 0) die("epoll_ctl");
  c->events = want;
}

bool ConnSet::read_conn(Conn* c) {
  if (c->in.size() - c->in_len < kReadChunk) c->in.resize(c->in_len + kReadChunk);
  ssize_t n = tls::recv(c->fd, c->in.data() + c->in_len, c->in.size() - c->in_len, MSG_DONTWAIT);
  ++stats_.recv_calls;
  if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR)) return false;
  if (n < 0) {
    close_conn(c);
    return true;
  }
  if (n == 0) {
    c->eof = true;
  } else {
    stats_.bytes_in += static_cast<u64>(n);
    c->in_len += static_cast<std::size_t>(n);
  }
  hold(c);
  run(c);
  const bool open = !c->closed;
  release(c);
  if (open) settle(c);
  return true;
}

// Runs whole frames until the client owes kOutSoft of unread output; the
// rest wait in `in` until it drains.
bool ConnSet::run(Conn* c) {
  if (on_batch_) {
    batch_.clear();
    for (std::size_t p = 0; c->in_len - p >= sizeof(wire::ReqHeader);) {
      wire::ReqHeader h;
      std::memcpy(&h, c->in.data() + p, sizeof(h));
      if (h.len < sizeof(h) || c->in_len - p < h.len) break;
      batch_.push_back(h.target);
      p += h.len;
    }
    if (!batch_.empty()) on_batch_(user_, batch_.data(), static_cast<u32>(batch_.size()));
  }
  hold(c);
  bool ran = false;
  std::size_t pos = 0;
  while (!c->closed && c->queued() <= kOutSoft && c->in_len - pos >= sizeof(u32)) {
    u32 len;
    std::memcpy(&len, c->in.data() + pos, sizeof(len));
    if (len < sizeof(wire::ReqHeader) || len > wire::kMaxFrame) {
      close_conn(c);  // protocol error
      break;
    }
    if (c->in_len - pos < len) break;
    wire::ReqHeader h;
    std::memcpy(&h, c->in.data() + pos, sizeof(h));
    ++stats_.frames_in;
    ran = true;
    on_request_(user_, c, h,
                ByteView(c->in.data() + pos + sizeof(h), len - static_cast<u32>(sizeof(h))));
    pos += len;
  }
  if (!c->closed && pos > 0) {
    std::memmove(c->in.data(), c->in.data() + pos, c->in_len - pos);
    c->in_len -= pos;
  }
  release(c);
  return ran;
}

void ConnSet::settle(Conn* c) {
  if (c->closed) return;
  if (c->eof && c->idle()) {
    close_conn(c);
    return;
  }
  watch(c);
}

bool ConnSet::poll() {
  epoll_event evs[kMaxEvents];
  int n = ::epoll_wait(epfd_, evs, kMaxEvents, 0);
  bool did = false;
  if (acc_) {
    for (tls::Acceptor::Ready r; acc_->take(r); did = true) add_conn(r.fd);
  }
  for (int i = 0; i < n; ++i) {
    auto* c = static_cast<Conn*>(evs[i].data.ptr);
    const u32 e = evs[i].events;
    if (c == nullptr) {
      accept_all();
      did = true;
    } else if (e & (EPOLLERR | EPOLLHUP)) {
      close_conn(c);
      did = true;
    } else {
      if (e & EPOLLOUT) {
        c->blocked = false;
        mark_dirty(c);
      }
      if (e & EPOLLIN) did |= read_conn(c);
    }
  }
  return flush() || did;
}

void ConnSet::mark_dirty(Conn* c) {
  if (c->dirty) return;
  c->dirty = true;
  hold(c);
  dirty_.push_back(c);
}

void ConnSet::respond(Conn* c, const wire::RespHeader& h, ByteView body) {
  if (c->closed) return;
  if (c->queued() + sizeof(h) + body.len > kOutHard) {
    ++stats_.overflowed;
    close_conn(c);
    return;
  }
  const auto* hp = reinterpret_cast<const u8*>(&h);
  c->out.insert(c->out.end(), hp, hp + sizeof(h));
  if (body.len) c->out.insert(c->out.end(), body.data, body.data + body.len);
  ++stats_.frames_out;
  if (!c->blocked) mark_dirty(c);
}

// One send per connection; what the socket will not take waits for EPOLLOUT.
// A connection that drained below kOutSoft runs the requests it held back,
// which may queue it here again.
bool ConnSet::flush() {
  bool did = false;
  for (std::size_t i = 0; i < dirty_.size(); ++i) {
    Conn* c = dirty_[i];
    c->dirty = false;
    if (!c->closed && (c->queued() > 0 || tls::pending(c->fd))) {
      ssize_t n = tls::send(c->fd, c->out.data() + c->out_off, c->queued(), MSG_NOSIGNAL | MSG_DONTWAIT);
      ++stats_.send_calls;
      if (n > 0) {
        stats_.bytes_out += static_cast<u64>(n);
        c->out_off += static_cast<std::size_t>(n);
        did = true;
      } else if (n < 0 && errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR) {
        close_conn(c);
        did = true;
      }
      if (!c->closed) {
        c->blocked = c->queued() > 0 || tls::pending(c->fd);
        if (c->out_off == c->out.size() || c->out_off > (1u << 20)) {
          c->out.erase(c->out.begin(), c->out.begin() + static_cast<std::ptrdiff_t>(c->out_off));
          c->out_off = 0;
        }
      }
    }
    if (!c->closed && c->in_len >= sizeof(wire::ReqHeader)) did |= run(c);
    const bool open = !c->closed;
    release(c);
    if (open) settle(c);
  }
  dirty_.clear();
  return did;
}

}  // namespace snc::net
