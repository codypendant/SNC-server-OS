// A client with more queued than the socket takes must keep sending while no
// answer comes (Codex B2 on PR #357): a TLS server that reads slowly and never
// answers still receives every byte. Under tests/tls_variant.sh only.
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <openssl/ssl.h>

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>
#include <vector>

#include "snc/net.h"
#include "snc/tls.h"
#include "snc/wire.h"

#define CHECK(c)                                                       \
  do {                                                                 \
    if (!(c)) {                                                        \
      std::fprintf(stderr, "FAIL %s:%d %s\n", __FILE__, __LINE__, #c); \
      std::_Exit(1);                                                   \
    }                                                                  \
  } while (0)

using namespace snc;
using clk = std::chrono::steady_clock;

int main() {
  const char* d = std::getenv("SNC_TEST_TLS_DIR");
  if (d == nullptr) {
    std::printf("test_tls_write: skipped (TLS variant only)\n");
    return 0;
  }
  const std::string node = d, app = node + "/../app";
  const std::string why = tls::init(app, "lab", tls::CLIENT);
  if (!why.empty()) {
    std::fprintf(stderr, "TLS: %s\n", why.c_str());
    return 1;
  }
  const int ls = ::socket(AF_INET, SOCK_STREAM, 0);
  const int small = 4096;
  ::setsockopt(ls, SOL_SOCKET, SO_RCVBUF, &small, sizeof(small));
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  CHECK(::bind(ls, reinterpret_cast<sockaddr*>(&a), sizeof(a)) == 0 && ::listen(ls, 4) == 0);
  socklen_t al = sizeof(a);
  ::getsockname(ls, reinterpret_cast<sockaddr*>(&a), &al);

  constexpr int kReqs = 4000;
  constexpr u32 kArgs = 1000;
  constexpr std::size_t kTotal = std::size_t(kReqs) * (sizeof(wire::ReqHeader) + kArgs);
  std::atomic<std::size_t> got{0};
  std::atomic<bool> done{false};
  std::thread server([&] {
    SSL_CTX* ctx = SSL_CTX_new(TLS_server_method());
    SSL_CTX_set_min_proto_version(ctx, TLS1_3_VERSION);
    CHECK(SSL_CTX_use_certificate_chain_file(ctx, (node + "/cert.pem").c_str()) == 1);
    CHECK(SSL_CTX_use_PrivateKey_file(ctx, (node + "/key.pem").c_str(), SSL_FILETYPE_PEM) == 1);
    SSL_CTX_set_alpn_select_cb(
        ctx,
        [](SSL*, const unsigned char** out, unsigned char* outlen, const unsigned char* in, unsigned inlen, void*) {
          return SSL_select_next_proto(const_cast<unsigned char**>(out), outlen,
                                       reinterpret_cast<const unsigned char*>("\x0csnc-client/1"), 13, in, inlen) ==
                         OPENSSL_NPN_NEGOTIATED
                     ? SSL_TLSEXT_ERR_OK
                     : SSL_TLSEXT_ERR_ALERT_FATAL;
        },
        nullptr);
    const int fd = ::accept(ls, nullptr, nullptr);
    SSL* ssl = SSL_new(ctx);
    SSL_set_fd(ssl, fd);
    CHECK(SSL_accept(ssl) == 1);
    wire::ReqHeader q;
    CHECK(SSL_read(ssl, &q, sizeof(q)) == int(sizeof(q)) && q.kind == wire::Kind::TOPOLOGY);
    struct {
      wire::RespHeader h;
      wire::TopologyBody b;
    } r{};
    r.h.len = sizeof(r);
    r.h.kind = wire::Kind::RESP;
    r.b.n_shards = 1;
    CHECK(SSL_write(ssl, &r, sizeof(r)) == int(sizeof(r)));
    std::this_thread::sleep_for(std::chrono::milliseconds(300));  // the client's socket fills
    std::vector<char> buf(1 << 16);
    while (got < kTotal) {
      const int n = SSL_read(ssl, buf.data(), int(buf.size()));
      if (n <= 0) break;
      got += std::size_t(n);
    }
    while (!done) std::this_thread::sleep_for(std::chrono::milliseconds(10));
    SSL_free(ssl);
    ::close(fd);
    SSL_CTX_free(ctx);
  });

  net::Client c;
  CHECK(c.connect("127.0.0.1", ntohs(a.sin_port)));
  std::vector<u8> args(kArgs, 7);
  for (int i = 0; i < kReqs; ++i) {
    wire::ReqHeader h{};
    h.kind = wire::Kind::EXEC;
    h.req_id = u64(i) + 1;
    c.send(0, h, ByteView(args.data(), kArgs));
  }
  const auto end = clk::now() + std::chrono::seconds(10);
  while (got < kTotal && clk::now() < end) CHECK(c.poll(nullptr, nullptr, 2000) >= 0);
  const std::size_t n = got;
  std::fprintf(stderr, "test_tls_write: the server got %zu of %zu bytes\n", n, kTotal);
  CHECK(n == kTotal);
  done = true;
  server.join();
  ::close(ls);
  std::printf("test_tls_write: ok\n");
  return 0;
}
