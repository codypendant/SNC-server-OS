// Kept TLS connections (docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md). MODE leaf,
// intermediate (R1, R2): a certificate in the peer chain expires while one
// connection stays open, checked at both ends: the leaf, or an intermediate CA
// while the leaf stays valid. MODE conn: ha::Conn in TLS mode against a
// scripted server: a cold request makes one dial, not two (R3); send and reply
// share one deadline; an unparsed request's reply closes the link (R4).
#include <arpa/inet.h>
#include <pthread.h>
#include <signal.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include <openssl/evp.h>
#include <openssl/pem.h>
#include <openssl/x509v3.h>

#include <atomic>
#include <chrono>
#include <functional>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <thread>
#include <vector>

#include "../tools/ha.h"
#include "snc/tls.h"

#define CHECK(c)                                                       \
  do {                                                                 \
    if (!(c)) {                                                        \
      std::fprintf(stderr, "FAIL %s:%d %s\n", __FILE__, __LINE__, #c); \
      std::_Exit(1);                                                   \
    }                                                                  \
  } while (0)

using namespace snc;

static EVP_PKEY* key() { return EVP_EC_gen("P-256"); }

static X509* cert(EVP_PKEY* k, const char* cn, X509* issuer, EVP_PKEY* ik, long secs, bool ca, const char* uri) {
  X509* x = X509_new();
  static long serial = 1;
  ASN1_INTEGER_set(X509_get_serialNumber(x), serial++);
  X509_gmtime_adj(X509_getm_notBefore(x), -60);
  X509_gmtime_adj(X509_getm_notAfter(x), secs);
  X509_set_pubkey(x, k);
  X509_NAME_add_entry_by_txt(X509_get_subject_name(x), "CN", MBSTRING_ASC,
                             reinterpret_cast<const unsigned char*>(cn), -1, -1, 0);
  X509_set_issuer_name(x, X509_get_subject_name(issuer ? issuer : x));
  X509V3_CTX v;
  X509V3_set_ctx(&v, issuer ? issuer : x, x, nullptr, nullptr, 0);
  auto ext = [&](int nid, const char* val) {
    X509_EXTENSION* e = X509V3_EXT_conf_nid(nullptr, &v, nid, val);
    X509_add_ext(x, e, -1);
    X509_EXTENSION_free(e);
  };
  ext(NID_basic_constraints, ca ? "critical,CA:TRUE" : "critical,CA:FALSE");
  ext(NID_key_usage, ca ? "critical,keyCertSign,cRLSign" : "critical,digitalSignature");
  if (uri) ext(NID_subject_alt_name, uri);
  X509_sign(x, ik ? ik : k, EVP_sha256());
  return x;
}

static void write(const std::string& path, X509* a, X509* b = nullptr) {
  FILE* f = std::fopen(path.c_str(), "w");
  PEM_write_X509(f, a);
  if (b) PEM_write_X509(f, b);
  std::fclose(f);
}


// A TLS server on loopback running script(fd, n) on its n-th connection,
// counting connections the client holds open at once; the handshake of
// connection slow_n starts slow_ms late.
struct Server {
  int lfd = -1;
  uint16_t port = 0;
  std::atomic<int> peak{0}, total{0};
  std::vector<int> fds;  // closed only by ~Server, so each one still shows whether the client closed it
  std::thread t;
  std::vector<std::thread> conns;
  explicit Server(std::function<void(int, int)> script, int slow_n = 0, int slow_ms = 0) {
    lfd = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(::bind(lfd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0 && ::listen(lfd, 16) == 0);
    socklen_t len = sizeof(a);
    ::getsockname(lfd, reinterpret_cast<sockaddr*>(&a), &len);
    port = ntohs(a.sin_port);
    CHECK(tls::expect(htonl(INADDR_LOOPBACK), port, tls::Chan::WITNESS, "").empty());
    t = std::thread([this, script, slow_n, slow_ms] {
      for (;;) {
        const int fd = ::accept4(lfd, nullptr, nullptr, SOCK_CLOEXEC);
        if (fd < 0) return;
        const int n = ++total;
        fds.push_back(fd);
        // Before this connection's handshake: the client waits in its dial.
        int open = 0;
        for (const int f : fds) {
          pollfd p{f, POLLRDHUP, 0};
          open += ::poll(&p, 1, 0) == 0;
        }
        peak = std::max(peak.load(), open);
        conns.emplace_back([this, fd, n, script, slow_n, slow_ms] {
          if (n == slow_n) std::this_thread::sleep_for(std::chrono::milliseconds(slow_ms));
          if (tls::handshake(fd, true, tls::Chan::WITNESS, tls::MEMBER, "", 2000, nullptr, nullptr)) script(fd, n);
        });
      }
    });
  }
  ~Server() {
    ::shutdown(lfd, SHUT_RDWR);
    ::close(lfd);
    t.join();
    for (auto& c : conns) c.join();
    for (const int fd : fds) tls::close(fd);
  }
};

// Answers KEEP 1 and then n requests "K s x" with "s <reply(x)>".
void kept(int fd, int n, const std::function<std::string(const std::string&)>& reply) {
  std::string line;
  if (!ha::read_line(fd, line, 2000) || line != "KEEP 1" || !ha::write_all(fd, "OK keep\n")) return;
  for (int i = 0; i < n && ha::read_line(fd, line, 3000); ++i) {
    const auto sp = line.find(' ', 2);
    ha::write_all(fd, line.substr(2, sp - 2) + " " + reply(line.substr(sp + 1)) + "\n");
  }
}

// Signals this thread every 50 ms, n times, with a handler that does nothing
// (no SA_RESTART): each wait in the request is interrupted.
struct Interrupts {
  std::thread t;
  explicit Interrupts(int n) {
    struct sigaction sa {};
    sa.sa_handler = [](int) {};
    ::sigaction(SIGUSR1, &sa, nullptr);
    t = std::thread([self = ::pthread_self(), n] {
      for (int i = 0; i < n; ++i) {
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
        ::pthread_kill(self, SIGUSR1);
      }
    });
  }
  ~Interrupts() { t.join(); }
};

void conn_tests() {
  using clk = std::chrono::steady_clock;
  std::string r;
  {  // R3: a cold request's only dial is the KEEP one; later ones reuse it.
    Server s([](int fd, int) { kept(fd, 3, [](const std::string& x) { return x + "-ok"; }); });
    ha::Conn c("127.0.0.1", s.port, true);
    CHECK(c.ask("PING", r, 2000) && r == "PING-ok" && c.kept());
    CHECK(c.ask("PING", r, 2000) && r == "PING-ok");
    CHECK(s.total == 1 && s.peak == 1);
  }
  {  // R3, refused: one-shot after the refusal, never two dials at once.
    Server s([](int fd, int n) {
      std::string line;
      if (!ha::read_line(fd, line, 2000)) return;
      ha::write_all(fd, n == 1 ? "NO keep full\n" : line + "-oneshot\n");
    });
    ha::Conn c("127.0.0.1", s.port, true);
    CHECK(c.ask("PING", r, 2000) && r == "PING-oneshot" && !c.kept());
    CHECK(c.ask("PING", r, 2000) && r == "PING-oneshot");  // no KEEP retry within 60 s
    CHECK(s.total == 3 && s.peak == 1);
  }
  {  // One deadline: a send held 300 ms, then a reply 300 ms later, fails a 500 ms request.
    Server s([](int fd, int) {
      std::string line;
      if (!ha::read_line(fd, line, 2000) || !ha::write_all(fd, "OK keep\n")) return;
      std::this_thread::sleep_for(std::chrono::milliseconds(300));
      if (!ha::read_line(fd, line, 3000)) return;
      std::this_thread::sleep_for(std::chrono::milliseconds(300));
      ha::write_all(fd, line.substr(2, line.find(' ', 2) - 2) + " late\n");
    });
    ha::Conn c("127.0.0.1", s.port, true);
    const std::string req = "PUT " + std::string(32u << 20, 'x');
    const auto t0 = clk::now();
    CHECK(!c.ask(req, r, 500));
    CHECK(clk::now() - t0 < std::chrono::milliseconds(560));
    CHECK(!c.kept());
  }
  {  // One deadline through the fallback: KEEP refused, then a one-shot whose
     // handshake starts 300 ms late and whose reply comes 300 ms later.
    Server s(
        [](int fd, int n) {
          std::string line;
          if (!ha::read_line(fd, line, 2000)) return;
          if (n == 1) {
            ha::write_all(fd, "NO keep full\n");
            return;
          }
          std::this_thread::sleep_for(std::chrono::milliseconds(300));
          ha::write_all(fd, line + "-late\n");
        },
        2, 300);
    ha::Conn c("127.0.0.1", s.port, true);
    const auto t0 = clk::now();
    CHECK(!c.ask("PING", r, 500));
    CHECK(clk::now() - t0 < std::chrono::milliseconds(560));
  }
  {  // Interrupted waits keep the deadline: a reply 350 ms late fails a 300 ms
     // request, on a kept link and on the one-shot fallback after a refused KEEP.
    for (const bool refuse : {false, true}) {
      Server s([refuse](int fd, int) {
        std::string line;
        if (!ha::read_line(fd, line, 2000)) return;
        if (!refuse) {
          if (!ha::write_all(fd, "OK keep\n") || !ha::read_line(fd, line, 2000)) return;
          line = line.substr(2, line.find(' ', 2) - 2) + " late";
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(350));
        ha::write_all(fd, refuse ? "NO keep full\n" : line + "\n");
      });
      ha::Conn c("127.0.0.1", s.port, true);
      Interrupts sig(10);
      const auto t0 = clk::now();
      CHECK(!c.ask("PING", r, 300));
      CHECK(clk::now() - t0 < std::chrono::milliseconds(340));
    }
  }
  {  // Break pass: a 300 ms request, signalled every 50 ms, against a peer 350 ms
     // slow at each stage (handshake, KEEP reply, reading the request, reply),
     // kept and after a refused KEEP: each fails within its deadline.
    enum Stage { HS, KEEP, READ, REPLY };
    for (const bool refuse : {false, true}) {
      for (const Stage st : {HS, KEEP, READ, REPLY}) {
        if (refuse && st == KEEP) continue;
        const int slow_conn = st == HS ? (refuse ? 2 : 1) : 0;
        Server s(
            [refuse, st](int fd, int n) {
              std::string line;
              const auto late = [] { std::this_thread::sleep_for(std::chrono::milliseconds(350)); };
              if (refuse && n == 1) {
                if (ha::read_line(fd, line, 2000)) ha::write_all(fd, "NO keep full\n");
                return;
              }
              if (!refuse) {
                if (!ha::read_line(fd, line, 2000)) return;
                if (st == KEEP) late();
                if (!ha::write_all(fd, "OK keep\n")) return;
              }
              if (st == READ) late();
              if (!ha::read_line(fd, line, 3000)) return;
              if (st == REPLY) late();
              ha::write_all(fd, refuse ? line + "\n" : line.substr(2, line.find(' ', 2) - 2) + " ok\n");
            },
            slow_conn, 350);
        ha::Conn c("127.0.0.1", s.port, true);
        const std::string req = st == READ ? "PUT " + std::string(32u << 20, 'x') : std::string("PING");
        Interrupts sig(10);
        const auto t0 = clk::now();
        CHECK(!c.ask(req, r, 300));
        const auto took = clk::now() - t0;
        if (took >= std::chrono::milliseconds(345)) {  // before the peer's 350 ms
          std::fprintf(stderr, "stage %d refuse %d took %lld ms\n", st, refuse,
                       static_cast<long long>(std::chrono::duration_cast<std::chrono::milliseconds>(took).count()));
          CHECK(false);
        }
      }
    }
  }
  {  // Zero and expired budgets: false at once, no dial, a kept link untouched.
    Server s([](int fd, int) { kept(fd, 2, [](const std::string& x) { return x + "-ok"; }); });
    ha::Conn c("127.0.0.1", s.port, true);
    CHECK(!c.ask("PING", r, 0) && !c.ask("PING", r, -5) && s.total == 0);
    CHECK(c.ask("PING", r, 2000) && c.kept());
    CHECK(!c.ask("PING", r, 0) && c.kept());
    CHECK(c.ask("PING", r, 2000) && r == "PING-ok" && s.total == 1);
  }
  {  // R4: an unparsed request is answered, then the link is closed.
    Server s([](int fd, int n) {
      kept(fd, 1, [n](const std::string& x) { return n == 1 ? std::string("NO bad request") : x + "-ok"; });
    });
    ha::Conn c("127.0.0.1", s.port, true);
    CHECK(c.ask("BAD", r, 2000) && r == "NO bad request" && !c.kept());
    CHECK(c.ask("PING", r, 2000) && r == "PING-ok" && c.kept());
    CHECK(s.total == 2);
  }
}

int main(int argc, char** argv) {
  CHECK(argc == 2);
  const std::string mode = argv[1];
  const bool leaf = mode == "leaf", conn = mode == "conn";
  char tmpl[] = "/tmp/snc-tlskeep.XXXXXX";
  const std::string dir = ::mkdtemp(tmpl);
  EVP_PKEY *rk = key(), *ik = key(), *lk = key();
  X509* root = cert(rk, "root", nullptr, nullptr, 86400L * 3650, true, nullptr);
  X509* mid = cert(ik, "mid", root, rk, leaf || conn ? 86400L * 3650 : 3, true, nullptr);
  X509* me = cert(lk, "node", mid, ik, leaf ? 3 : 86400L * 365, false, "URI:snc://lab/member/node");
  write(dir + "/ca.pem", root, mid);
  write(dir + "/cert.pem", me);
  FILE* f = std::fopen((dir + "/key.pem").c_str(), "w");
  PEM_write_PrivateKey(f, lk, nullptr, nullptr, 0, nullptr, nullptr);
  std::fclose(f);
  ::chmod((dir + "/key.pem").c_str(), 0600);
  CHECK(tls::init(dir, "lab", tls::MEMBER).empty());
  for (const char* n : {"/ca.pem", "/cert.pem", "/key.pem"}) ::unlink((dir + n).c_str());
  ::rmdir(dir.c_str());
  if (conn) {
    conn_tests();
    std::printf("test_tls_keep conn: ok\n");
    return 0;
  }

  int sv[2];
  CHECK(::socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0);
  bool sok = false;
  std::thread t([&] { sok = tls::handshake(sv[0], true, tls::Chan::WITNESS, tls::MEMBER, "", 2000, nullptr, nullptr); });
  const bool cok = tls::handshake(sv[1], false, tls::Chan::WITNESS, 0, "node", 2000, nullptr, nullptr);
  t.join();
  CHECK(sok && cok);

  const auto now = std::chrono::system_clock::now();
  const auto later = now + std::chrono::hours(1);
  for (int fd : sv) {
    CHECK(tls::chain_valid(fd, nullptr));
    const long long at = tls::chain_not_after(fd), want = std::chrono::system_clock::to_time_t(now) + 3;
    CHECK(at >= want - 2 && at <= want + 1);
    CHECK(ha::keep_until(fd) <= now);  // within the expiry warning: never kept
    CHECK(ha::keep_ok(fd, later, "under test"));
    CHECK(!ha::keep_ok(fd, now - std::chrono::seconds(1), "under test (age cap expected)"));
  }
  std::this_thread::sleep_for(std::chrono::seconds(5));
  for (int fd : sv) {
    std::string why;
    CHECK(!tls::chain_valid(fd, &why));
    CHECK(why == (leaf ? "the peer certificate has expired" : "a certificate in its chain has expired"));
    CHECK(!ha::keep_ok(fd, later, "under test (peer chain invalid expected)"));
  }
  tls::close(sv[0]);
  tls::close(sv[1]);
  // A plaintext fd: no chain to check.
  CHECK(::socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0);
  CHECK(tls::chain_valid(sv[0], nullptr) && tls::chain_not_after(sv[0]) == 0);
  ::close(sv[0]);
  ::close(sv[1]);
  std::printf("test_tls_keep %s: ok\n", argv[1]);
}
