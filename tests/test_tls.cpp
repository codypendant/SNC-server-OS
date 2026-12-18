// The TLS layer alone (docs/PORT_AUTHENTICATION_DESIGN.md): eviction choice,
// names, the plaintext loopback rule and, under tests/tls_variant.sh,
// handshakes over a socket pair.
#include <arpa/inet.h>
#include <fcntl.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <thread>
#include <vector>

#include "snc/tls.h"

#define CHECK(c)                                              \
  do {                                                        \
    if (!(c)) {                                               \
      std::fprintf(stderr, "FAIL %s:%d %s\n", __FILE__, __LINE__, #c); \
      std::_Exit(1);                                          \
    }                                                         \
  } while (0)

using namespace snc;

static uint32_t ip(const char* s) {
  in_addr a{};
  inet_pton(AF_INET, s, &a);
  return a.s_addr;
}

static void t_victim() {
  const uint32_t a = ip("10.0.0.1"), b = ip("10.0.0.2"), c = ip("10.0.0.3"), d = ip("10.0.0.4"), e = ip("10.0.0.5");
  // One source holds four: its own oldest goes, never another's (Duet F3).
  CHECK(tls::victim({{a, true}, {a, true}, {a, true}, {a, true}}, b) == 0);
  CHECK(tls::victim({{b, true}, {a, true}, {a, true}, {a, true}}, a) == 1);
  // Many silent sources and one dialer that has sent bytes: a silent one goes
  // (#296 H1, prompt first bytes). The rule before 5.4 closed index 0.
  CHECK(tls::victim({{a, true}, {b, false}, {c, false}, {d, false}}, e) == 1);
  CHECK(tls::victim({{b, false}, {a, true}, {c, false}, {d, false}}, e) == 0);
  // All heard: the oldest of the busiest, as before.
  CHECK(tls::victim({{a, true}, {b, true}, {c, true}, {d, true}}, e) == 0);
  // Silence only breaks ties within the busiest address.
  CHECK(tls::victim({{b, false}, {a, true}, {a, true}, {c, false}}, a) == 1);
  CHECK(tls::victim({{b, false}, {a, true}, {a, false}, {c, false}}, a) == 2);
}

static void t_names() {
  std::string e = "w1@127.0.0.1:7000";
  CHECK(tls::split_name(e) == "w1" && e == "127.0.0.1:7000");
  e = "127.0.0.1:7000";
  CHECK(tls::split_name(e).empty() && e == "127.0.0.1:7000");
  CHECK(tls::valid_name("node-3") && tls::valid_name("a.b_c"));
  CHECK(!tls::valid_name("") && !tls::valid_name("Node") && !tls::valid_name("a/b") &&
        !tls::valid_name(std::string(64, 'a')));
}

static void t_plaintext() {
  CHECK(!tls::on());
  CHECK(tls::may_dial(ip("127.0.0.1")) && tls::may_dial(ip("127.9.9.9")));
  CHECK(!tls::may_dial(ip("10.0.0.1")) && !tls::may_dial(ip("0.0.0.0")) && !tls::may_dial(ip("192.168.1.2")));
}

struct Pair {
  int s, c;
};
static Pair pair() {
  int fds[2];
  CHECK(::socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0, fds) == 0);
  return {fds[0], fds[1]};
}

// Server and client in two threads; returns whether each side succeeded.
static void run(tls::Chan sc, unsigned roles, tls::Chan cc, const std::string& name, bool& sok, bool& cok,
                tls::Peer* peer = nullptr) {
  Pair p = pair();
  std::string why;
  std::thread t([&] { cok = tls::handshake(p.c, false, cc, 0, name, 2000, nullptr, &why); });
  std::string swhy;
  sok = tls::handshake(p.s, true, sc, roles, "", 2000, peer, &swhy);
  t.join();
  if (cok && sok) {
    // TLS 1.3: a client learns of a refusal at its first read.
    CHECK(tls::send(p.c, "x", 1) == 1);
    char ch = 0;
    for (int i = 0; i < 200 && tls::recv(p.s, &ch, 1) != 1; ++i) ::usleep(5000);
    CHECK(ch == 'x');
  }
  tls::close(p.s);
  tls::close(p.c);
}

static void t_handshakes(const char* dir) {
  CHECK(tls::init(dir, "lab", tls::MEMBER).empty());
  CHECK(tls::on() && tls::own_name() == "node");
  CHECK(tls::may_dial(ip("10.0.0.1")));
  CHECK(tls::cert_days() >= 364 && tls::cert_days() <= 365);
  bool s = false, c = false;
  tls::Peer peer;
  run(tls::Chan::REPL, tls::MEMBER, tls::Chan::REPL, "node", s, c, &peer);
  CHECK(s && c && peer.role == tls::MEMBER && peer.name == "node");
  run(tls::Chan::REPL, tls::MEMBER, tls::Chan::REPL, "", s, c);
  CHECK(s && c);
  // Wrong expected name: the dialer refuses.
  run(tls::Chan::REPL, tls::MEMBER, tls::Chan::REPL, "other", s, c);
  CHECK(!c);
  // Wrong ALPN: the server refuses.
  run(tls::Chan::REPL, tls::MEMBER, tls::Chan::SEED, "", s, c);
  CHECK(!s && !c);
  // A member where only operators may come: the server refuses.
  run(tls::Chan::WITNESS, tls::OPERATOR, tls::Chan::WITNESS, "", s, c);
  CHECK(!s);
  // Jobs on the handshake thread end the same way.
  Pair p = pair();
  auto js = tls::accept(p.s, tls::Chan::LINK, tls::MEMBER, 2000);
  auto jc = tls::connect(p.c, tls::Chan::LINK, "node", 2000);
  for (int i = 0; i < 400 && (js->state() == tls::Job::RUNNING || jc->state() == tls::Job::RUNNING); ++i)
    ::usleep(5000);
  CHECK(js->state() == tls::Job::OK && jc->state() == tls::Job::OK && js->heard());
  // A paused reader on a small buffer: the accepted bytes stay pending
  // until flush drives them, with no further send or recv on that side.
  int small = 4096;
  ::setsockopt(p.c, SOL_SOCKET, SO_SNDBUF, &small, sizeof(small));
  ::setsockopt(p.s, SOL_SOCKET, SO_RCVBUF, &small, sizeof(small));
  std::vector<char> blk(1000, 'z'), got(1 << 16);
  std::size_t sent = 0, recvd = 0;
  while (!tls::pending(p.c)) {
    const ssize_t n = tls::send(p.c, blk.data(), blk.size());
    CHECK(n > 0);
    sent += static_cast<std::size_t>(n);
  }
  CHECK(tls::send(p.c, blk.data(), blk.size()) < 0 && errno == EAGAIN);
  for (ssize_t n; (n = tls::recv(p.s, got.data(), got.size())) > 0;) recvd += static_cast<std::size_t>(n);
  CHECK(recvd < sent && tls::pending(p.c));
  for (int i = 0; i < 1000 && recvd < sent; ++i) {
    CHECK(tls::flush(p.c) == 0);
    for (ssize_t n; (n = tls::recv(p.s, got.data(), got.size())) > 0;) recvd += static_cast<std::size_t>(n);
  }
  CHECK(recvd == sent && !tls::pending(p.c));
  tls::close(p.s);
  tls::close(p.c);
  // A silent peer: the job fails at its deadline and the fd is closed.
  p = pair();
  auto j = tls::accept(p.s, tls::Chan::LINK, tls::MEMBER, 100);
  for (int i = 0; i < 400 && j->state() == tls::Job::RUNNING; ++i) ::usleep(5000);
  CHECK(j->state() == tls::Job::FAILED && !j->heard());
  ::close(p.c);
  // An Acceptor's fd turns readable as a handshake ends, well or not, so a
  // loop that polls it takes the connection at once.
  tls::Acceptor acc("test", tls::Chan::LINK, tls::MEMBER);
  auto readable = [&](int ms) {
    pollfd q{acc.fd(), POLLIN, 0};
    return ::poll(&q, 1, ms) == 1;
  };
  p = pair();
  acc.add(p.s, ip("127.0.0.1"));
  auto jd = tls::connect(p.c, tls::Chan::LINK, "node", 2000);
  CHECK(readable(2000));
  tls::Acceptor::Ready r{};
  CHECK(acc.take(r) && r.fd == p.s && r.peer.name == "node" && !readable(0));
  for (int i = 0; i < 400 && jd->state() == tls::Job::RUNNING; ++i) ::usleep(5000);
  tls::close(p.s);
  tls::close(p.c);
  // Two handshakes ended before one take: the fd stays readable for the second.
  auto p1 = pair(), p2 = pair();
  acc.add(p1.s, ip("127.0.0.1"));
  acc.add(p2.s, ip("127.0.0.1"));
  auto j1 = tls::connect(p1.c, tls::Chan::LINK, "node", 2000), j2 = tls::connect(p2.c, tls::Chan::LINK, "node", 2000);
  for (int i = 0; i < 400 && (j1->state() == tls::Job::RUNNING || j2->state() == tls::Job::RUNNING); ++i) ::usleep(5000);
  CHECK(j1->state() == tls::Job::OK && j2->state() == tls::Job::OK);
  ::usleep(500000);  // the server side ends just after the client's Finished
  CHECK(acc.take(r) && readable(0) && acc.take(r) && !readable(0));
  for (int fd : {p1.s, p1.c, p2.s, p2.c}) tls::close(fd);
  p = pair();
  acc.add(p.s, ip("127.0.0.1"));  // silent: fails at tls::Acceptor::kMs
  CHECK(!readable(tls::Acceptor::kMs / 2) && readable(2 * tls::Acceptor::kMs) && !acc.take(r) && !readable(0));
  ::close(p.c);
  // That refusal was logged; an eviction from the same address in the same
  // minute is logged too.
  std::fflush(stderr);
  const int saved = ::dup(2);
  std::FILE* log = std::tmpfile();
  ::dup2(::fileno(log), 2);
  std::vector<Pair> held;
  for (int i = 0; i < 16; ++i) {
    held.push_back(pair());
    acc.add(held.back().s, ip("127.0.0.1"));
  }
  std::fflush(stderr);
  ::dup2(saved, 2);
  ::close(saved);
  std::string text(4096, '\0');
  std::rewind(log);
  text.resize(std::fread(text.data(), 1, text.size(), log));
  std::fclose(log);
  CHECK(text.find("handshake pool full, evicted") != std::string::npos);
  for (const Pair& h : held) ::close(h.c);
}

int main() {
  t_victim();
  t_names();
  if (const char* d = std::getenv("SNC_TEST_TLS_DIR")) {
    t_handshakes(d);
  } else {
    t_plaintext();
  }
  std::printf("test_tls: ok\n");
}
