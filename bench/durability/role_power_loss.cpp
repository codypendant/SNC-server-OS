// T11 (docs/AFR_ROLE_LOSS_R_RL2_IMPL.md): R-RL-2's removal of DIR/lease_authority
// against the later durable role "standby", across power loss, under
// bench/durability/dlw.py (bench/durability/role.py runs it).
//   role_power_loss load DIR SECONDS [reversed|nofsync]   repeat: a primary's
//     directory with a record, then a start as a standby (from role primary,
//     missing or malformed); "reversed" instead writes role standby, pauses,
//     then removes the record (the negative control); "nofsync" unlinks the
//     record without a directory fsync, then writes role standby
//   DIR relative: under $DLW_MNT.
//   role_power_loss check DIR   on a replayed image: exit 1 if role "standby"
//     holds a record, or a start as a primary disagrees with the record (a
//     missing or malformed role beside a record is the primary's own state
//     before its standby start removed anything: the recovery case, T2)
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <string>
#include <thread>
#include <unistd.h>

#include "snc/snc.h"
#include "snc/storage.h"

using namespace snc;

namespace {

constexpr u64 kId = 0xa1;
u64 g_next = u64{1} << 32;

Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c;
  c.runtime.n_shards = 1;
  c.runtime.pin = false;
  c.expected_objects = 1024;
  c.data_dir = dir;
  c.init = init;
  c.wal_segment_bytes = 1u << 20;
  c.lease_authority = kId;
  c.lease_blocks = [](u64 want, u64& lo, u64& hi, u64& id) {
    id = kId;
    lo = g_next;
    hi = g_next += 65536;
    return want <= hi - lo;
  };
  return c;
}

void put_role(const std::string& dir, const char* text) {
  const std::string path = dir + "/role", tmp = path + ".tmp";
  const int fd = ::open(tmp.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  const std::size_t n = std::strlen(text);
  if (fd < 0 || ::write(fd, text, n) != static_cast<ssize_t>(n) || ::fsync(fd) != 0) std::abort();
  ::close(fd);
  if (::rename(tmp.c_str(), path.c_str()) != 0) std::abort();
  fsync_dir(dir);
}

std::string role_of(const std::string& dir) {
  char b[32];
  const int fd = ::open((dir + "/role").c_str(), O_RDONLY | O_CLOEXEC);
  if (fd < 0) return "missing";
  const ssize_t n = ::read(fd, b, sizeof b);
  ::close(fd);
  return std::string(b, n > 0 ? static_cast<std::size_t>(n) : 0);
}

int load(const std::string& dir, double seconds, const std::string& mode) {
  { Engine e(config(dir, true)); e.start(); e.stop(); }
  const auto end = std::chrono::steady_clock::now() + std::chrono::duration<double>(seconds);
  for (int k = 0; std::chrono::steady_clock::now() < end; ++k) {
    put_role(dir, "primary\n");
    write_lease_authority(dir, kId);
    if (k % 3 == 1) ::unlink((dir + "/role").c_str());
    if (k % 3 == 2) put_role(dir, "garbage\n");
    if (mode == "reversed") {
      put_role(dir, "standby\n");
      std::this_thread::sleep_for(std::chrono::milliseconds(20));
      remove_lease_authority(dir);
      continue;
    }
    if (mode == "nofsync") {
      ::unlink((dir + "/lease_authority").c_str());
      put_role(dir, "standby\n");
      continue;
    }
    Engine::Config c = config(dir, false);
    c.standby = true;
    c.standby_host = "127.0.0.1";
    c.replica_port = 29411;
    Engine s(c);
    s.start();
    s.stop();
  }
  return 0;
}

int check(const std::string& dir) {
  if (::access((dir + "/role").c_str(), F_OK) != 0 && ::access(dir.c_str(), F_OK) != 0) return 0;
  u64 id = 0;
  const bool record = read_lease_authority(dir, id) == AuthorityRead::OK;
  const std::string role = role_of(dir);
  if (role == "standby\n" && record) {
    std::printf("VIOLATION: role standby with a record\n");
    return 1;
  }
  if (role == "primary\n") return 0;
  g_next = u64{1} << 48;  // above every block the load took
  bool started = false;
  try {
    Engine e(config(dir, false));
    e.start();
    e.stop();
    started = true;
  } catch (const std::exception& ex) {
    if (std::strstr(ex.what(), "never verified its lease authority") == nullptr) {
      std::printf("FAILED: primary start refused for another reason: %s\n", ex.what());
      return 1;
    }
  }
  if (started != record) {
    std::printf("VIOLATION: role %s, record %d, primary start %s\n", role == "missing" ? "missing" : "other",
                record, started ? "allowed" : "refused");
    return 1;
  }
  return 0;
}

std::string under_mount(const char* dir) {
  const char* m = std::getenv("DLW_MNT");
  return m != nullptr && dir[0] != '/' ? std::string(m) + "/" + dir : dir;
}

}  // namespace

int main(int argc, char** argv) {
  if (argc >= 4 && std::strcmp(argv[1], "load") == 0) return load(under_mount(argv[2]), std::stod(argv[3]), argc > 4 ? argv[4] : "");
  if (argc == 3 && std::strcmp(argv[1], "check") == 0) return check(under_mount(argv[2]));
  std::fprintf(stderr, "usage: role_power_loss load DIR SECONDS [reversed|nofsync] | check DIR\n");
  return 2;
}
