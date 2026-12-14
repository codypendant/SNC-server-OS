// ConnSet output bound (AFR-R-41) and half-closed clients (AFR-R-43), driven
// from this thread with no engine: a client that never reads holds at most
// the soft bound of queued answers and no longer wakes the loop; owed answers
// past the hard bound close it; a client that shuts its side still gets every
// answer; a malformed frame closes a client; past the connection limit new
// clients are refused.
#include <arpa/inet.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cstring>
#include <string>
#include <vector>

#include "harness.h"
#include "snc/net.h"

using namespace snc;

namespace {

constexpr std::size_t kSoft = 1u << 20;  // conn_set.cpp kOutSoft
constexpr std::size_t kHard = 8u << 20;  // conn_set.cpp kOutHard
constexpr u32 kBody = 8192;

struct Server {
  net::ConnSet* cs = nullptr;
  bool defer = false;
  std::vector<std::pair<net::ConnSet::Conn*, u64>> owed;
  std::vector<u8> body = std::vector<u8>(kBody, 0x5a);

  static void on_request(void* user, net::ConnSet::Conn* c, const wire::ReqHeader& h, ByteView) {
    auto* s = static_cast<Server*>(user);
    if (s->defer) {
      net::ConnSet::hold(c);
      s->owed.emplace_back(c, h.req_id);
    } else {
      s->answer(c, h.req_id);
    }
  }
  void answer(net::ConnSet::Conn* c, u64 req_id) {
    wire::RespHeader r{};
    r.len = static_cast<u32>(sizeof(r)) + kBody;
    r.kind = wire::Kind::RESP;
    r.req_id = req_id;
    cs->respond(c, r, ByteView(body.data(), kBody));
  }
  void answer_owed() {
    for (auto& [c, id] : owed) {
      answer(c, id);
      net::ConnSet::release(c);
    }
    owed.clear();
  }
};

int dial(u16 port, int rcvbuf = 0, int sndbuf = 0) {
  int fd = ::socket(AF_INET, SOCK_STREAM, 0);
  CHECK(fd >= 0);
  if (rcvbuf) ::setsockopt(fd, SOL_SOCKET, SO_RCVBUF, &rcvbuf, sizeof(rcvbuf));
  if (sndbuf) ::setsockopt(fd, SOL_SOCKET, SO_SNDBUF, &sndbuf, sizeof(sndbuf));
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(port);
  a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  CHECK(::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0);
  return fd;
}

std::vector<u8> frames(u64 first, u64 n) {
  std::vector<u8> out(n * sizeof(wire::ReqHeader));
  for (u64 i = 0; i < n; ++i) {
    wire::ReqHeader q{};
    q.len = sizeof(q);
    q.kind = wire::Kind::EXEC;
    q.req_id = first + i;
    std::memcpy(out.data() + i * sizeof(q), &q, sizeof(q));
  }
  return out;
}

// Sends what the socket takes without blocking; returns the bytes sent.
std::size_t push(int fd, const std::vector<u8>& b, std::size_t off) {
  ssize_t n = ::send(fd, b.data() + off, b.size() - off, MSG_DONTWAIT | MSG_NOSIGNAL);
  return n > 0 ? static_cast<std::size_t>(n) : 0;
}

void spin(net::ConnSet& cs, int rounds) {
  for (int i = 0; i < rounds; ++i) {
    cs.poll();
    ::usleep(200);
  }
}

bool wakes(net::ConnSet& cs) {
  pollfd p{cs.wait_fd(), POLLIN, 0};
  return ::poll(&p, 1, 0) > 0;
}

std::size_t queued(const net::ConnSet& cs) {
  const auto& s = cs.stats();
  return s.frames_out * (sizeof(wire::RespHeader) + kBody) - s.bytes_out;
}

// Reads answers until EOF or `want` arrive, sending the rest of `req` from
// `sent` as the socket takes it; returns the req_ids seen in order.
std::vector<u64> drain(net::ConnSet& cs, int fd, u64 want, const std::vector<u8>* req = nullptr,
                       std::size_t sent = 0) {
  std::vector<u64> ids;
  std::vector<u8> buf;
  u8 chunk[1 << 16];
  for (int idle = 0; ids.size() < want && idle < 20000;) {
    if (req && sent < req->size()) sent += push(fd, *req, sent);
    cs.poll();
    ssize_t n = ::recv(fd, chunk, sizeof(chunk), MSG_DONTWAIT);
    if (n == 0) break;
    if (n < 0) {
      ++idle;
      ::usleep(50);
      continue;
    }
    idle = 0;
    buf.insert(buf.end(), chunk, chunk + n);
    std::size_t p = 0;
    while (buf.size() - p >= sizeof(wire::RespHeader)) {
      wire::RespHeader h;
      std::memcpy(&h, buf.data() + p, sizeof(h));
      if (buf.size() - p < h.len) break;
      ids.push_back(h.req_id);
      p += h.len;
    }
    buf.erase(buf.begin(), buf.begin() + static_cast<std::ptrdiff_t>(p));
  }
  return ids;
}

bool closed_by_server(net::ConnSet& cs, int fd) {
  for (int i = 0; i < 20000; ++i) {
    cs.poll();
    char b;
    ssize_t n = ::recv(fd, &b, 1, MSG_DONTWAIT);
    if (n == 0 || (n < 0 && errno != EAGAIN && errno != EWOULDBLOCK)) return true;
    ::usleep(50);
  }
  return false;
}

// A client that sends without reading: the server stops taking its requests
// at the soft bound, stops reading it and waking for it, and still serves
// others. With half_close it sends less, so all of it fits in the sockets,
// and shuts its side. Once it reads, every request it sent is answered in
// order.
void unread(u16 port, bool half_close) {
  Server s;
  net::ConnSet cs("127.0.0.1", port, &Server::on_request, &s);
  s.cs = &cs;
  const u64 n = half_close ? 4096 : 16384;
  const auto req = frames(0, n);
  int fd = dial(port, 4096, half_close ? 0 : 4096);
  std::size_t sent = 0;
  for (int i = 0; i < 2000 && sent < req.size(); ++i) {
    sent += push(fd, req, sent);
    cs.poll();
  }
  if (half_close) {
    CHECK_EQ(sent, req.size());
    CHECK(::shutdown(fd, SHUT_WR) == 0);
  }
  spin(cs, 200);
  CHECK(cs.stats().frames_in < n);
  if (!half_close) {
    CHECK(sent < req.size());
    CHECK(cs.stats().bytes_in <= (256u << 10));
  }
  CHECK(queued(cs) <= kSoft + sizeof(wire::RespHeader) + kBody);
  CHECK(!wakes(cs));
  CHECK(!cs.poll());

  int other = dial(port);
  const auto one = frames(n, 1);
  CHECK(::send(other, one.data(), one.size(), 0) == static_cast<ssize_t>(one.size()));
  auto got = drain(cs, other, 1);
  CHECK(got.size() == 1 && got[0] == n);
  ::close(other);

  got = drain(cs, fd, n, &req, sent);
  CHECK_EQ(got.size(), n);
  for (u64 i = 0; i < n; ++i) CHECK_EQ(got[i], i);
  if (half_close) CHECK(closed_by_server(cs, fd));
  ::close(fd);
}

// Answers owed past the hard bound close a client that does not read.
void overflow(u16 port) {
  Server s;
  s.defer = true;
  net::ConnSet cs("127.0.0.1", port, &Server::on_request, &s);
  s.cs = &cs;
  const u64 n = kHard / kBody + 64;
  const auto req = frames(0, n);
  int fd = dial(port, 4096);
  std::size_t sent = 0;
  while (s.owed.size() < n) {
    sent += push(fd, req, sent);
    cs.poll();
  }
  s.answer_owed();
  CHECK(closed_by_server(cs, fd));
  CHECK_EQ(cs.stats().overflowed, 1u);
  ::close(fd);
}

// Answers that land after the client shut its side still reach it, then the
// server closes.
void half_closed(u16 port) {
  Server s;
  s.defer = true;
  net::ConnSet cs("127.0.0.1", port, &Server::on_request, &s);
  s.cs = &cs;
  const u64 n = 20;
  const auto req = frames(0, n);
  int fd = dial(port);
  CHECK(::send(fd, req.data(), req.size(), 0) == static_cast<ssize_t>(req.size()));
  CHECK(::shutdown(fd, SHUT_WR) == 0);
  spin(cs, 100);
  CHECK_EQ(s.owed.size(), n);
  CHECK(!wakes(cs));
  s.answer_owed();
  auto got = drain(cs, fd, n);
  CHECK_EQ(got.size(), n);
  CHECK(closed_by_server(cs, fd));
  ::close(fd);
}

// A frame shorter than a header closes the connection (under ASan: without
// touching it after it is freed).
void bad_frame(u16 port) {
  Server s;
  net::ConnSet cs("127.0.0.1", port, &Server::on_request, &s);
  s.cs = &cs;
  int fd = dial(port);
  u32 junk[4] = {8, 0, 0, 0};
  CHECK(::send(fd, junk, sizeof(junk), 0) == sizeof(junk));
  CHECK(closed_by_server(cs, fd));
  ::close(fd);
}

// Past the connection limit a new client is closed at once.
void limit(u16 port) {
  const std::size_t max_conns = 1024;
  rlimit rl{};
  CHECK(::getrlimit(RLIMIT_NOFILE, &rl) == 0);
  if (rl.rlim_cur < 2 * max_conns + 64) {
    rl.rlim_cur = std::min<rlim_t>(rl.rlim_max, 2 * max_conns + 64);
    ::setrlimit(RLIMIT_NOFILE, &rl);
  }
  if (rl.rlim_cur < 2 * max_conns + 64) {
    std::puts("test_conn_set: connection limit skipped (RLIMIT_NOFILE)");
    return;
  }
  Server s;
  net::ConnSet cs("127.0.0.1", port, &Server::on_request, &s);
  s.cs = &cs;
  std::vector<int> fds;
  for (std::size_t i = 0; i < max_conns; ++i) {
    fds.push_back(dial(port));
    cs.poll();
  }
  spin(cs, 10);
  CHECK_EQ(cs.stats().accepted, max_conns);
  int extra = dial(port);
  CHECK(closed_by_server(cs, extra));
  CHECK_EQ(cs.stats().refused, 1u);
  ::close(extra);
  const auto one = frames(0, 1);
  CHECK(::send(fds[0], one.data(), one.size(), 0) == static_cast<ssize_t>(one.size()));
  CHECK_EQ(drain(cs, fds[0], 1).size(), 1u);
  for (int fd : fds) ::close(fd);
}

}  // namespace

int main(int argc, char** argv) {
  const u16 port = test::free_ports(26000, 32000, 6);
  const std::string only = argc > 1 ? argv[1] : "";
  auto want = [&](const char* name) { return only.empty() || only == name; };
  if (want("unread")) unread(port, false);
  if (want("unread_half_closed")) unread(static_cast<u16>(port + 1), true);
  if (want("overflow")) overflow(static_cast<u16>(port + 2));
  if (want("half_closed")) half_closed(static_cast<u16>(port + 3));
  if (want("limit")) limit(static_cast<u16>(port + 4));
  if (want("bad_frame")) bad_frame(static_cast<u16>(port + 5));
  std::puts("test_conn_set: OK");
  return 0;
}
