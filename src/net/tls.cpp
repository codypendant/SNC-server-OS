#include "snc/tls.h"

#include <arpa/inet.h>
#include <dirent.h>
#include <fcntl.h>
#include <netdb.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include <openssl/err.h>
#include <openssl/provider.h>
#include <openssl/ssl.h>
#include <openssl/x509v3.h>

#include <algorithm>
#include <cerrno>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <map>
#include <mutex>
#include <system_error>
#include <thread>

namespace snc::tls {

namespace {

cpu_set_t g_cpus;  // the CPUs at init, before shards pin themselves
bool g_cpus_ok = false;

// The CPUs of init, less those a thread of this process is pinned to alone
// (the shards); all of them when that leaves none.
cpu_set_t spare_cpus() {
  cpu_set_t out = g_cpus;
  if (DIR* d = ::opendir("/proc/self/task")) {
    while (dirent* e = ::readdir(d)) {
      cpu_set_t t;
      const pid_t tid = static_cast<pid_t>(std::atoi(e->d_name));
      if (tid > 0 && sched_getaffinity(tid, sizeof(t), &t) == 0 && CPU_COUNT(&t) == 1) {
        for (int c = 0; c < CPU_SETSIZE; ++c) {
          if (CPU_ISSET(c, &t)) CPU_CLR(c, &out);
        }
      }
    }
    ::closedir(d);
  }
  return CPU_COUNT(&out) > 0 ? out : g_cpus;
}

// The process's signals go to the threads that wait for them, never here:
// a thread started before the caller blocks them would take SIGUSR1 or
// SIGTERM and end the process. Nor on a shard's CPU when a spare one exists:
// a shard starts the handshake thread.
template <class F>
void spawn(const char* name, F f) {
  sigset_t all, old;
  sigfillset(&all);
  pthread_sigmask(SIG_BLOCK, &all, &old);
  std::thread t(std::move(f));
  pthread_setname_np(t.native_handle(), name);
  if (g_cpus_ok) {
    const cpu_set_t c = spare_cpus();
    if (const int e = pthread_setaffinity_np(t.native_handle(), sizeof(c), &c); e != 0) {
      std::fprintf(stderr, "snc: TLS thread CPUs not set: %s\n", std::strerror(e));
    }
  }
  t.detach();
  pthread_sigmask(SIG_SETMASK, &old, nullptr);
}

using clock = std::chrono::steady_clock;

struct Conn {
  SSL* ssl;
  std::vector<unsigned char> out;  // ciphertext not yet taken by the socket
  std::size_t off = 0;
};

// One check per handshake: what this side accepts, and what it learned.
struct Check {
  bool server;
  Chan chan;
  unsigned roles;
  std::string name;
  Peer peer;
  std::string why;
};

SSL_CTX* g_ctx = nullptr;
std::string g_cluster, g_name;
X509* g_cert = nullptr;
std::vector<Conn*> g_conns;  // by fd; sized once at init
int g_idx = -1;
std::mutex g_mu;  // g_expect and g_logged
std::map<std::pair<uint32_t, uint16_t>, std::pair<Chan, std::string>> g_expect;
std::map<uint64_t, clock::time_point> g_logged;

Conn* conn(int fd) {
  return fd >= 0 && static_cast<std::size_t>(fd) < g_conns.size() ? g_conns[static_cast<std::size_t>(fd)] : nullptr;
}

bool name_ok(const std::string& s, bool dots) {
  if (s.empty() || s.size() > 63) return false;
  for (char c : s) {
    if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || (dots && (c == '.' || c == '_')))) {
      return false;
    }
  }
  return true;
}

// The certificate's one URI name, snc://<cluster>/<role>/<name>.
std::string identity(X509* cert, std::string& cluster, unsigned& role, std::string& name) {
  GENERAL_NAMES* sans = static_cast<GENERAL_NAMES*>(X509_get_ext_d2i(cert, NID_subject_alt_name, nullptr, nullptr));
  std::string uri;
  int uris = 0;
  for (int i = 0; sans && i < sk_GENERAL_NAME_num(sans); ++i) {
    const GENERAL_NAME* g = sk_GENERAL_NAME_value(sans, i);
    if (g->type != GEN_URI) continue;
    ++uris;
    const ASN1_IA5STRING* s = g->d.uniformResourceIdentifier;
    uri.assign(reinterpret_cast<const char*>(ASN1_STRING_get0_data(s)), static_cast<std::size_t>(ASN1_STRING_length(s)));
  }
  GENERAL_NAMES_free(sans);
  if (uris != 1) return "the certificate has " + std::to_string(uris) + " URI names, not one";
  if (uri.rfind("snc://", 0) != 0) return "URI name " + uri + " is not snc://";
  const std::string rest = uri.substr(6);
  const auto a = rest.find('/'), b = a == std::string::npos ? a : rest.find('/', a + 1);
  if (b == std::string::npos || rest.find('/', b + 1) != std::string::npos) return "malformed URI name " + uri;
  cluster = rest.substr(0, a);
  const std::string r = rest.substr(a + 1, b - a - 1);
  name = rest.substr(b + 1);
  role = r == "member" ? MEMBER : r == "operator" ? OPERATOR : r == "client" ? CLIENT : 0u;
  if (!name_ok(cluster, false) || !name_ok(name, true) || role == 0) return "malformed URI name " + uri;
  return "";
}

const char* role_name(unsigned r) { return r == MEMBER ? "member" : r == OPERATOR ? "operator" : "client"; }

int verify(int ok, X509_STORE_CTX* x) {
  SSL* ssl = static_cast<SSL*>(X509_STORE_CTX_get_ex_data(x, SSL_get_ex_data_X509_STORE_CTX_idx()));
  Check* c = static_cast<Check*>(SSL_get_ex_data(ssl, g_idx));
  if (!ok) {
    if (c->why.empty()) c->why = X509_verify_cert_error_string(X509_STORE_CTX_get_error(x));
    return 0;
  }
  if (X509_STORE_CTX_get_error_depth(x) != 0) return 1;
  std::string cluster, name, why;
  unsigned role = 0;
  why = identity(X509_STORE_CTX_get_current_cert(x), cluster, role, name);
  int err = X509_V_ERR_CERT_REJECTED;
  if (why.empty() && cluster != g_cluster) why = "cluster " + cluster + ", not " + g_cluster;
  if (why.empty()) {
    err = X509_V_ERR_APPLICATION_VERIFICATION;
    if (c->server && !(role & c->roles)) {
      why = std::string(role_name(role)) + " " + name + " may not use this port";
    } else if (!c->server && role != MEMBER) {
      why = "the server is " + std::string(role_name(role)) + " " + name + ", not a member";
    } else if (!c->server && !c->name.empty() && name != c->name) {
      why = "the server is " + name + ", not " + c->name;
    } else if (!c->server) {
      const unsigned char* p = nullptr;
      unsigned n = 0;
      SSL_get0_alpn_selected(ssl, &p, &n);
      const char* want = alpn(c->chan);
      if (n != std::strlen(want) || std::memcmp(p, want, n) != 0) why = std::string("the server did not select ") + want;
    }
  }
  if (why.empty()) {
    c->peer = Peer{role, name};
    return 1;
  }
  c->why = why;
  X509_STORE_CTX_set_error(x, err);
  return 0;
}

int hello(SSL* ssl, int* al, void*) {
  if (!SSL_is_server(ssl)) return SSL_CLIENT_HELLO_SUCCESS;
  const unsigned char* p = nullptr;
  std::size_t n = 0;
  if (SSL_client_hello_get0_ext(ssl, TLSEXT_TYPE_application_layer_protocol_negotiation, &p, &n) == 1) {
    return SSL_CLIENT_HELLO_SUCCESS;
  }
  static_cast<Check*>(SSL_get_ex_data(ssl, g_idx))->why = "no ALPN";
  *al = SSL_AD_NO_APPLICATION_PROTOCOL;
  return SSL_CLIENT_HELLO_ERROR;
}

int select_alpn(SSL* ssl, const unsigned char** out, unsigned char* outlen, const unsigned char* in, unsigned inlen,
                void*) {
  Check* c = static_cast<Check*>(SSL_get_ex_data(ssl, g_idx));
  const char* want = alpn(c->chan);
  const std::size_t wl = std::strlen(want);
  for (unsigned i = 0; i < inlen;) {
    const unsigned l = in[i];
    if (i + 1 + l > inlen) break;
    if (l == wl && std::memcmp(in + i + 1, want, l) == 0) {
      *out = in + i + 1;
      *outlen = static_cast<unsigned char>(l);
      return SSL_TLSEXT_ERR_OK;
    }
    i += 1 + l;
  }
  c->why = std::string("not ") + want;
  return SSL_TLSEXT_ERR_ALERT_FATAL;
}

std::string ssl_error(const Check& c) {
  if (!c.why.empty()) return c.why;
  const unsigned long e = ERR_peek_last_error();
  if (e == 0) return "connection closed";
  char buf[256];
  ERR_error_string_n(e, buf, sizeof(buf));
  return buf;
}

SSL* start(int fd, Check* c) {
  SSL* ssl = SSL_new(g_ctx);
  if (ssl == nullptr) return nullptr;
  SSL_set_fd(ssl, fd);
  SSL_set_ex_data(ssl, g_idx, c);
  if (c->server) {
    SSL_set_accept_state(ssl);
  } else {
    const char* a = alpn(c->chan);
    unsigned char wire[32];
    wire[0] = static_cast<unsigned char>(std::strlen(a));
    std::memcpy(wire + 1, a, wire[0]);
    SSL_set_alpn_protos(ssl, wire, wire[0] + 1u);
    SSL_set_connect_state(ssl);
  }
  return ssl;
}

// 1 done, 0 wants `want`, -1 failed.
int step(SSL* ssl, short& want) {
  ERR_clear_error();
  const int r = SSL_do_handshake(ssl);
  if (r == 1) return 1;
  const int e = SSL_get_error(ssl, r);
  if (e == SSL_ERROR_WANT_READ) want = POLLIN;
  else if (e == SSL_ERROR_WANT_WRITE) want = POLLOUT;
  else return -1;
  return 0;
}

// The handshake is done: the connection writes through a memory BIO, so a
// send takes all it accepts and leaves no retry owed to OpenSSL.
void install(int fd, SSL* ssl) {
  SSL_set_ex_data(ssl, g_idx, nullptr);
  SSL_set0_wbio(ssl, BIO_new(BIO_s_mem()));
  g_conns[static_cast<std::size_t>(fd)] = new Conn{ssl, {}, 0};
}

// Moves ciphertext from the memory BIO to the socket. -1 on a socket error.
int flush(Conn* c, int fd, int flags) {
  BIO* w = SSL_get_wbio(c->ssl);
  if (const std::size_t n = BIO_ctrl_pending(w)) {
    const std::size_t at = c->out.size();
    c->out.resize(at + n);
    BIO_read(w, c->out.data() + at, static_cast<int>(n));
  }
  while (c->off < c->out.size()) {
    const ssize_t s = ::send(fd, c->out.data() + c->off, c->out.size() - c->off, flags | MSG_NOSIGNAL);
    if (s < 0 && errno == EINTR) continue;
    if (s < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) return 0;
    if (s < 0) return -1;
    c->off += static_cast<std::size_t>(s);
  }
  c->out.clear();
  c->off = 0;
  return 0;
}

int set_nonblock(int fd, bool on) {
  const int fl = ::fcntl(fd, F_GETFL);
  ::fcntl(fd, F_SETFL, on ? fl | O_NONBLOCK : fl & ~O_NONBLOCK);
  return fl;
}

bool expired(X509* cert, std::string& why) {
  if (X509_cmp_current_time(X509_get0_notBefore(cert)) > 0) {
    why = "is not valid yet";
    return true;
  }
  if (X509_cmp_current_time(X509_get0_notAfter(cert)) <= 0) {
    why = "has expired";
    return true;
  }
  return false;
}

}  // namespace

// ---- The handshake thread ---------------------------------------------------

struct Engine {
  struct Item {
    std::shared_ptr<Job> job;
    SSL* ssl;
    Check check;
    clock::time_point deadline;
  };
  std::mutex mu;
  std::vector<std::unique_ptr<Item>> incoming;
  int ep = -1, efd = -1;

  // One per process: a forked child (the in-process tests fork) starts its own.
  static Engine& get() {
    static std::mutex m;
    static Engine* e = nullptr;
    static pid_t owner = 0;
    std::lock_guard<std::mutex> g(m);
    if (e == nullptr || owner != ::getpid()) {
      owner = ::getpid();
      auto* x = new Engine;
      x->ep = ::epoll_create1(EPOLL_CLOEXEC);
      x->efd = ::eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
      epoll_event ev{};
      ev.events = EPOLLIN;
      ev.data.ptr = nullptr;
      ::epoll_ctl(x->ep, EPOLL_CTL_ADD, x->efd, &ev);
      spawn("snc-tls", [x] { x->run(); });
      e = x;
    }
    return *e;
  }

  void wake() {
    const uint64_t one = 1;
    (void)!::write(efd, &one, sizeof(one));
  }

  std::shared_ptr<Job> submit(int fd, Check check, int ms, std::shared_ptr<const Bell> bell) {
    auto job = std::make_shared<Job>();
    job->fd_ = fd;
    job->bell_ = std::move(bell);
    auto it = std::make_unique<Item>();
    it->job = job;
    it->check = std::move(check);
    it->deadline = clock::now() + std::chrono::milliseconds(ms);
    it->ssl = nullptr;
    {
      std::lock_guard<std::mutex> g(mu);
      incoming.push_back(std::move(it));
    }
    wake();
    return job;
  }

  static void fail(Item& it, std::string why) {
    it.job->why_ = std::move(why);
    if (it.ssl) SSL_free(it.ssl);
    ::close(it.job->fd_);
    int s = Job::RUNNING;
    if (it.job->state_.compare_exchange_strong(s, Job::FAILED, std::memory_order_acq_rel) && it.job->bell_) {
      it.job->bell_->ring();
    }
  }

  // false: done with it (published or failed).
  bool advance(Item& it) {
    if (it.job->state() == Job::DROPPED) {
      fail(it, "dropped");
      return false;
    }
    if (it.ssl == nullptr) {
      it.ssl = start(it.job->fd_, &it.check);
      if (it.ssl == nullptr) {
        fail(it, "out of memory");
        return false;
      }
    }
    if (it.check.server && !it.job->heard()) {
      pollfd p{it.job->fd_, POLLIN, 0};
      if (::poll(&p, 1, 0) > 0) it.job->heard_.store(true, std::memory_order_relaxed);
    }
    short want = 0;
    const int r = step(it.ssl, want);
    if (r < 0) {
      fail(it, ssl_error(it.check));
      return false;
    }
    if (r == 0) {
      epoll_event ev{};
      ev.events = (want == POLLIN ? EPOLLIN : EPOLLOUT) | EPOLLONESHOT;
      ev.data.ptr = &it;
      if (::epoll_ctl(ep, EPOLL_CTL_MOD, it.job->fd_, &ev) != 0) ::epoll_ctl(ep, EPOLL_CTL_ADD, it.job->fd_, &ev);
      return true;
    }
    ::epoll_ctl(ep, EPOLL_CTL_DEL, it.job->fd_, nullptr);
    it.job->peer_ = it.check.peer;
    install(it.job->fd_, it.ssl);
    int s = Job::RUNNING;
    if (!it.job->state_.compare_exchange_strong(s, Job::OK, std::memory_order_acq_rel)) {
      ::snc::tls::close(it.job->fd_);  // dropped meanwhile
    } else if (it.job->bell_) {
      it.job->bell_->ring();
    }
    return false;
  }

  void run() {
    std::vector<std::unique_ptr<Item>> live;
    while (true) {
      int timeout = 1000;
      const auto now = clock::now();
      for (const auto& it : live) {
        const auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(it->deadline - now).count();
        timeout = std::min<int>(timeout, static_cast<int>(std::max<long long>(0, ms + 1)));
      }
      epoll_event evs[64];
      const int n = ::epoll_wait(ep, evs, 64, timeout);
      std::vector<Item*> ready;
      for (int k = 0; k < n; ++k) {
        if (evs[k].data.ptr == nullptr) {
          uint64_t v;
          while (::read(efd, &v, sizeof(v)) > 0) {
          }
          continue;
        }
        ready.push_back(static_cast<Item*>(evs[k].data.ptr));
      }
      {
        std::lock_guard<std::mutex> g(mu);
        for (auto& it : incoming) {
          ready.push_back(it.get());
          live.push_back(std::move(it));
        }
        incoming.clear();
      }
      for (Item* it : ready) {
        if (it->job->state() != Job::RUNNING && it->job->state() != Job::DROPPED) continue;
        if (!advance(*it)) it->job.reset();
      }
      const auto t = clock::now();
      for (auto& it : live) {
        if (!it->job) continue;
        if (it->job->state() == Job::DROPPED || t >= it->deadline) {
          ::epoll_ctl(ep, EPOLL_CTL_DEL, it->job->fd_, nullptr);
          fail(*it, it->job->state() == Job::DROPPED ? "dropped" : "handshake deadline");
          it->job.reset();
        }
      }
      live.erase(std::remove_if(live.begin(), live.end(), [](const auto& it) { return !it->job; }), live.end());
    }
  }
};

// ---- Public -----------------------------------------------------------------

const char* alpn(Chan c) {
  switch (c) {
    case Chan::REPL: return "snc-repl/3";
    case Chan::SEED: return "snc-seed/1";
    case Chan::LINK: return "snc-link/1";
    case Chan::WITNESS: return "snc-witness/1";
    case Chan::ADMIN: return "snc-admin/1";
    case Chan::CLIENT: return "snc-client/1";
  }
  return "";
}

std::string init(const std::string& dir, const std::string& cluster, unsigned own) {
  if (!name_ok(cluster, false)) return "--cluster-name must be 1-63 of a-z, 0-9, -";
  g_cpus_ok = sched_getaffinity(0, sizeof(g_cpus), &g_cpus) == 0;
  const std::string ca = dir + "/ca.pem", cert = dir + "/cert.pem", key = dir + "/key.pem";
  for (const std::string& f : {ca, cert, key}) {
    if (::access(f.c_str(), R_OK) != 0) return f + ": " + std::strerror(errno);
  }
  struct stat st {};
  if (::stat(key.c_str(), &st) != 0 || (st.st_mode & 077) != 0) {
    return key + ": readable by group or others (chmod 600)";
  }
  SSL_CTX* ctx = SSL_CTX_new(TLS_method());
  auto refuse = [&](const std::string& why) {
    SSL_CTX_free(ctx);
    return why;
  };
  SSL_CTX_set_min_proto_version(ctx, TLS1_3_VERSION);
  SSL_CTX_set_max_proto_version(ctx, TLS1_3_VERSION);
  SSL_CTX_set_options(ctx, SSL_OP_NO_TICKET | SSL_OP_IGNORE_UNEXPECTED_EOF);
  SSL_CTX_set_num_tickets(ctx, 0);
  SSL_CTX_set_session_cache_mode(ctx, SSL_SESS_CACHE_OFF);
  SSL_CTX_set_max_early_data(ctx, 0);
  if (SSL_CTX_use_certificate_chain_file(ctx, cert.c_str()) != 1) return refuse(cert + ": not a certificate");
  if (SSL_CTX_use_PrivateKey_file(ctx, key.c_str(), SSL_FILETYPE_PEM) != 1) return refuse(key + ": not a key");
  if (SSL_CTX_check_private_key(ctx) != 1) return refuse(key + ": does not match " + cert);
  if (SSL_CTX_load_verify_locations(ctx, ca.c_str(), nullptr) != 1) return refuse(ca + ": not a CA certificate");
  X509* mine = SSL_CTX_get0_certificate(ctx);
  std::string why, c, n;
  unsigned role = 0;
  if (expired(mine, why)) return refuse(cert + ": " + why);
  why = identity(mine, c, role, n);
  if (!why.empty()) return refuse(cert + ": " + why);
  if (c != cluster) return refuse(cert + ": names cluster " + c + ", not --cluster-name " + cluster);
  if (!(role & own)) return refuse(cert + ": a " + role_name(role) + " certificate, not one this program uses");
  X509_STORE_CTX* v = X509_STORE_CTX_new();
  X509_STORE_CTX_init(v, SSL_CTX_get_cert_store(ctx), mine, nullptr);
  const bool chained = X509_verify_cert(v) == 1;
  const int verr = X509_STORE_CTX_get_error(v);
  X509_STORE_CTX_free(v);
  if (!chained) return refuse(cert + ": " + X509_verify_cert_error_string(verr) + " against " + ca);
  SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER | SSL_VERIFY_FAIL_IF_NO_PEER_CERT, verify);
  SSL_CTX_set_client_hello_cb(ctx, hello, nullptr);
  SSL_CTX_set_alpn_select_cb(ctx, select_alpn, nullptr);
  rlimit rl{};
  ::getrlimit(RLIMIT_NOFILE, &rl);
  g_conns.assign(std::min<rlim_t>(rl.rlim_cur, 1u << 20), nullptr);
  g_idx = SSL_get_ex_new_index(0, nullptr, nullptr, nullptr, nullptr);
  g_ctx = ctx;
  g_cert = mine;
  g_cluster = cluster;
  g_name = n;
  spawn("snc-tls-expiry", [] {
    while (true) {
      const long d = cert_days();
      if (d <= 30) std::fprintf(stderr, "snc: TLS: this process's certificate expires in %ld days\n", d);
      std::this_thread::sleep_for(std::chrono::hours(24));
    }
  });
  return "";
}

bool on() { return g_ctx != nullptr; }
const std::string& cluster() { return g_cluster; }
const std::string& own_name() { return g_name; }

long cert_days() {
  if (g_cert == nullptr) return -1;
  int days = 0, secs = 0;
  ASN1_TIME_diff(&days, &secs, nullptr, X509_get0_notAfter(g_cert));
  return days;
}

std::string library() {
  std::string s = OpenSSL_version(OPENSSL_VERSION);
  s += ", providers:";
  OSSL_PROVIDER_do_all(
      nullptr,
      [](OSSL_PROVIDER* p, void* out) {
        *static_cast<std::string*>(out) += std::string(" ") + OSSL_PROVIDER_get0_name(p);
        return 1;
      },
      &s);
  return s;
}

bool loopback(uint32_t ip_be) { return (ntohl(ip_be) >> 24) == 127; }
bool may_dial(uint32_t ip_be) { return on() || loopback(ip_be); }

bool may_dial(const std::string& host) {
  if (on()) return true;
  in_addr a{};
  if (::inet_pton(AF_INET, host.c_str(), &a) == 1) return loopback(a.s_addr);
  addrinfo hints{};
  hints.ai_family = AF_INET;
  addrinfo* res = nullptr;
  if (::getaddrinfo(host.c_str(), nullptr, &hints, &res) != 0 || res == nullptr) return false;
  bool ok = true;
  for (addrinfo* r = res; r; r = r->ai_next) ok &= loopback(reinterpret_cast<sockaddr_in*>(r->ai_addr)->sin_addr.s_addr);
  ::freeaddrinfo(res);
  return ok;
}

std::string expect(uint32_t ip_be, uint16_t port, Chan chan, const std::string& name) {
  std::lock_guard<std::mutex> g(g_mu);
  char a[INET_ADDRSTRLEN] = {};
  ::inet_ntop(AF_INET, &ip_be, a, sizeof(a));
  const std::string at = std::string(a) + ":" + std::to_string(port);
  for (const auto& [ep, cn] : g_expect) {
    const bool same = ep.first == ip_be && ep.second == port;
    if (same && cn != std::make_pair(chan, name)) {
      return at + " is configured as both " + (cn.second.empty() ? "unnamed" : cn.second) + " and " +
             (name.empty() ? "unnamed" : name);
    }
    if (!same && !name.empty() && cn.first == chan && cn.second == name) {
      return name + " is configured at two addresses (" + at + " and another)";
    }
  }
  g_expect[{ip_be, port}] = {chan, name};
  return "";
}

bool known(uint32_t ip_be) {
  std::lock_guard<std::mutex> g(g_mu);
  auto it = g_expect.lower_bound({ip_be, 0});
  return it != g_expect.end() && it->first.first == ip_be;
}

bool expected(uint32_t ip_be, uint16_t port, Chan& chan, std::string& name) {
  std::lock_guard<std::mutex> g(g_mu);
  auto it = g_expect.find({ip_be, port});
  if (it == g_expect.end()) return false;
  chan = it->second.first;
  name = it->second.second;
  return true;
}

std::string split_name(std::string& entry) {
  const auto at = entry.find('@');
  if (at == std::string::npos) return "";
  std::string name = entry.substr(0, at);
  entry = entry.substr(at + 1);
  return name;
}

bool valid_name(const std::string& name) { return name_ok(name, true); }

std::shared_ptr<Job> accept(int fd, Chan chan, unsigned roles, int ms, std::shared_ptr<const Bell> bell) {
  return Engine::get().submit(fd, Check{true, chan, roles, "", {}, ""}, ms, std::move(bell));
}

std::shared_ptr<Job> connect(int fd, Chan chan, const std::string& name, int ms) {
  return Engine::get().submit(fd, Check{false, chan, 0, name, {}, ""}, ms, nullptr);
}

Bell::Bell() : fd(::eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC)) {
  if (fd < 0) throw std::system_error(errno, std::generic_category(), "eventfd");
}
Bell::~Bell() { ::close(fd); }
void Bell::ring() const {
  const uint64_t one = 1;
  (void)!::write(fd, &one, sizeof(one));
}
void Bell::clear() const {
  uint64_t v;
  (void)!::read(fd, &v, sizeof(v));
}

void drop(std::shared_ptr<Job>& job) {
  if (!job) return;
  int s = Job::RUNNING;
  if (job->state_.compare_exchange_strong(s, Job::DROPPED, std::memory_order_acq_rel)) {
    Engine::get().wake();
  } else if (s == Job::OK) {
    close(job->fd_);
  }
  job.reset();
}

bool handshake(int fd, bool server, Chan chan, unsigned roles, const std::string& name, int ms, Peer* peer,
               std::string* why) {
  Check c{server, chan, roles, name, {}, ""};
  const int fl = set_nonblock(fd, true);
  SSL* ssl = start(fd, &c);
  const auto end = clock::now() + std::chrono::milliseconds(ms);
  int r = ssl ? 0 : -1;
  while (r == 0) {
    short want = 0;
    r = step(ssl, want);
    if (r != 0) break;
    const int left = static_cast<int>(std::chrono::duration_cast<std::chrono::milliseconds>(end - clock::now()).count());
    pollfd p{fd, want, 0};
    const int pr = left > 0 ? ::poll(&p, 1, left) : 0;
    if (pr < 0 && errno == EINTR) continue;  // the deadline is end, not left
    if (pr <= 0) {
      c.why = "handshake deadline";
      r = -1;
    }
  }
  ::fcntl(fd, F_SETFL, fl);
  if (r < 0) {
    if (why) *why = ssl_error(c);
    if (ssl) SSL_free(ssl);
    return false;
  }
  if (peer) *peer = c.peer;
  install(fd, ssl);
  return true;
}

ssize_t recv(int fd, void* p, std::size_t n, int flags) {
  Conn* c = conn(fd);
  if (c == nullptr) return ::recv(fd, p, n, flags);
  if (c->off < c->out.size() || BIO_ctrl_pending(SSL_get_wbio(c->ssl))) flush(c, fd, MSG_DONTWAIT);
  if (n == 0) return 0;
  ERR_clear_error();
  const int r = SSL_read(c->ssl, p, static_cast<int>(std::min<std::size_t>(n, 1u << 30)));
  if (r > 0) return r;
  switch (SSL_get_error(c->ssl, r)) {
    case SSL_ERROR_WANT_READ:
    case SSL_ERROR_WANT_WRITE: errno = EAGAIN; return -1;
    case SSL_ERROR_ZERO_RETURN: return 0;
    case SSL_ERROR_SYSCALL:
      if (errno == 0) return 0;
      return -1;
    default: errno = ECONNRESET; return -1;
  }
}

ssize_t send(int fd, const void* p, std::size_t n, int flags) {
  Conn* c = conn(fd);
  if (c == nullptr) return ::send(fd, p, n, flags | MSG_NOSIGNAL);
  if (flush(c, fd, flags) < 0) return -1;
  if (c->off < c->out.size()) {
    errno = EAGAIN;
    return -1;
  }
  if (n == 0) return 0;
  const std::size_t m = std::min<std::size_t>(n, 64u << 10);
  ERR_clear_error();
  if (SSL_write(c->ssl, p, static_cast<int>(m)) != static_cast<int>(m)) {
    errno = EPIPE;
    return -1;
  }
  if (flush(c, fd, flags) < 0) return -1;
  return static_cast<ssize_t>(m);
}

bool pending(int fd) {
  Conn* c = conn(fd);
  return c != nullptr && (c->off < c->out.size() || BIO_ctrl_pending(SSL_get_wbio(c->ssl)) > 0);
}

int flush(int fd) {
  Conn* c = conn(fd);
  return c == nullptr ? 0 : flush(c, fd, MSG_DONTWAIT);
}

int close(int fd) {
  if (Conn* c = conn(fd)) {
    SSL_free(c->ssl);
    delete c;
    g_conns[static_cast<std::size_t>(fd)] = nullptr;
  }
  return ::close(fd);
}

bool chain_valid(int fd, std::string* why) {
  Conn* c = conn(fd);
  if (c == nullptr) return true;
  STACK_OF(X509)* ch = SSL_get0_verified_chain(c->ssl);
  std::string w;
  if (ch == nullptr || sk_X509_num(ch) == 0) w = "no verified peer chain";
  for (int i = 0; w.empty() && i < sk_X509_num(ch); ++i) {
    if (expired(sk_X509_value(ch, i), w)) w = (i == 0 ? "the peer certificate " : "a certificate in its chain ") + w;
  }
  if (w.empty()) return true;
  if (why) *why = w;
  return false;
}

long long chain_not_after(int fd) {
  Conn* c = conn(fd);
  STACK_OF(X509)* ch = c ? SSL_get0_verified_chain(c->ssl) : nullptr;
  long long first = 0;
  for (int i = 0; ch != nullptr && i < sk_X509_num(ch); ++i) {
    tm t{};
    if (ASN1_TIME_to_tm(X509_get0_notAfter(sk_X509_value(ch, i)), &t) != 1) continue;
    const long long at = timegm(&t);
    if (first == 0 || at < first) first = at;
  }
  return first;
}

void log_refusal(const char* where, uint32_t ip_be, const std::string& why, bool evicted) {
  {
    std::lock_guard<std::mutex> g(g_mu);
    const auto now = clock::now();
    const uint64_t key = uint64_t{evicted} << 32 | ip_be;  // evictions are rate-limited apart from refusals
    auto it = g_logged.find(key);
    if (it != g_logged.end() && now - it->second < std::chrono::minutes(1)) return;
    g_logged[key] = now;
  }
  char a[INET_ADDRSTRLEN] = "?";
  in_addr x{ip_be};
  ::inet_ntop(AF_INET, &x, a, sizeof(a));
  std::fprintf(stderr, "snc: %s: TLS refused %s: %s\n", where, a, why.c_str());
}

std::size_t victim(const std::vector<Pending>& pool, uint32_t new_addr) {
  auto count = [&](uint32_t a) {
    std::size_t n = a == new_addr;
    for (const Pending& q : pool) n += q.addr == a;
    return n;
  };
  std::size_t most = 0;
  for (const Pending& p : pool) most = std::max(most, count(p.addr));
  std::size_t first = pool.size();
  for (std::size_t i = 0; i < pool.size(); ++i) {
    if (count(pool[i].addr) != most) continue;
    if (!pool[i].heard) return i;
    if (first == pool.size()) first = i;
  }
  return first;
}

Acceptor::~Acceptor() {
  for (P& p : pool_) drop(p.job);
  for (Ready& r : ready_) close(r.fd);
}

void Acceptor::add(int fd, uint32_t addr) {
  if (!on()) {
    ready_.push_back({fd, addr, {}});
    return;
  }
  const bool k = known(addr);
  std::vector<Pending> v;
  std::vector<std::size_t> at;
  std::size_t same = 0;
  for (std::size_t i = 0; i < pool_.size(); ++i) {
    if (pool_[i].known != k) continue;
    v.push_back({pool_[i].addr, pool_[i].job->heard()});
    at.push_back(i);
    same += pool_[i].addr == addr;
  }
  if (v.size() >= (k ? kMaxPending : kMaxStrangers) || (!k && same >= kPerSource)) {
    const std::size_t i = at[victim(v, addr)];
    log_refusal(where_, pool_[i].addr, "handshake pool full, evicted", true);
    drop(pool_[i].job);
    pool_.erase(pool_.begin() + static_cast<long>(i));
  }
  set_nonblock(fd, true);
  pool_.push_back({accept(fd, chan_, roles_, kMs, bell_), addr, k});
}

bool Acceptor::take(Ready& out) {
  bell_->clear();
  for (std::size_t i = 0; i < pool_.size();) {
    const Job::State s = pool_[i].job->state();
    if (s == Job::RUNNING) {
      ++i;
      continue;
    }
    if (s == Job::OK) ready_.push_back({pool_[i].job->fd(), pool_[i].addr, pool_[i].job->peer()});
    else log_refusal(where_, pool_[i].addr, pool_[i].job->why());
    pool_.erase(pool_.begin() + static_cast<long>(i));
  }
  if (ready_.empty()) return false;
  out = ready_.front();
  ready_.erase(ready_.begin());
  if (!ready_.empty()) bell_->ring();
  return true;
}

}  // namespace snc::tls
