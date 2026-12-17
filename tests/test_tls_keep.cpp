// Kept TLS connections' certificate checks (docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md
// R1, R2) at both ends of one connection: a certificate in the peer chain
// expires while the connection stays open. MODE leaf: the leaf expires;
// MODE intermediate: an intermediate CA does while the leaf stays valid.
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include <openssl/evp.h>
#include <openssl/pem.h>
#include <openssl/x509v3.h>

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <thread>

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

int main(int argc, char** argv) {
  CHECK(argc == 2);
  const bool leaf = std::string(argv[1]) == "leaf";
  char tmpl[] = "/tmp/snc-tlskeep.XXXXXX";
  const std::string dir = ::mkdtemp(tmpl);
  EVP_PKEY *rk = key(), *ik = key(), *lk = key();
  X509* root = cert(rk, "root", nullptr, nullptr, 86400L * 3650, true, nullptr);
  X509* mid = cert(ik, "mid", root, rk, leaf ? 86400L * 3650 : 3, true, nullptr);
  X509* me = cert(lk, "node", mid, ik, leaf ? 3 : 86400L * 365, false, "URI:snc://lab/member/node");
  write(dir + "/ca.pem", root, mid);
  write(dir + "/cert.pem", me);
  FILE* f = std::fopen((dir + "/key.pem").c_str(), "w");
  PEM_write_PrivateKey(f, lk, nullptr, nullptr, 0, nullptr, nullptr);
  std::fclose(f);
  ::chmod((dir + "/key.pem").c_str(), 0600);
  CHECK(tls::init(dir, "lab", tls::MEMBER).empty());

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
  for (const char* n : {"/ca.pem", "/cert.pem", "/key.pem"}) ::unlink((dir + n).c_str());
  ::rmdir(dir.c_str());
  std::printf("test_tls_keep %s: ok\n", argv[1]);
}
