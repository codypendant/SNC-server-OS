// AFR-R-49 (docs/AFR_R49_FIX_DESIGN.md): a file a ring writes stays locked
// by its writer until all of its I/O has completed, and a start waits for
// every such lock before it reads. A lock held from another fd stands in
// for a dead writer's request that has not completed yet.
//
//   T1/T7 a start waits for a held WAL segment / checkpoint part, then
//      recovers.
//   T2 past io_fence_wait_ms, summed over files, the start is refused
//      before any write.
//   T4 stop releases every lock: an in-process restart does not wait.
//   T5 a second engine on a live directory is still refused by its lock;
//      two directories run side by side.
//   T6 tripwire: rings are set up with flags 0 and no registered files,
//      so every request holds its own file reference.
//   T8 the writer holds the lock: active segment, spare, renamed spare,
//      checkpoint part in flight.
//   T9 io_fence: written on a new directory; a directory with data and no
//      marker (WAL or checkpoint data) is refused unless adopted, at any
//      later time, with an unfenced writer's segment still open; a damaged
//      marker is fatal.
//   T10 the start walk fails closed on anything but directories and
//      regular files in their places.
#include <fcntl.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <functional>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include "harness.h"
#include "snc/storage.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {


std::string fresh_dir(const char* tag) {
  std::string t = std::string("/tmp/snc-iof-") + tag + "-XXXXXX";
  CHECK(::mkdtemp(t.data()) != nullptr);
  return t;
}

void rm_rf(const std::string& d) { CHECK_EQ(std::system(("rm -rf '" + d + "'").c_str()), 0); }

Engine::Config config(const std::string& dir, bool init, u32 wait_ms = 120'000) {
  Engine::Config c;
  c.runtime.n_shards = 1;
  c.expected_objects = 4096;
  c.data_dir = dir;
  c.init = init;
  c.wal_segment_bytes = 1u << 20;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  c.io_fence_wait_ms = wait_ms;
  return c;
}

void make_accounts(Engine& eng, u32 n) {
  for (u32 i = 0; i < n; ++i) {
    OneResult r = one(eng, 0, [&](Completion c, void* ctx) {
      CreateArgs a{};
      a.balance_cents = 1000;
      a.created_ns = 1;
      a.email_len = 1;
      a.email[0] = 'e';
      a.name_len = 1;
      a.name[0] = 'n';
      create(kTypeId, ByteView(&a, sizeof(a)), {}, c, ctx);
    });
    CHECK_EQ(r.r.status, Status::OK);
  }
}

std::vector<std::string> files_under(const std::string& d) {
  std::vector<std::string> out;
  const std::string cmd = "find '" + d + "' -type f 2>/dev/null | sort";
  FILE* p = ::popen(cmd.c_str(), "r");
  CHECK(p != nullptr);
  char line[4096];
  while (std::fgets(line, sizeof(line), p) != nullptr) {
    std::string s(line);
    if (!s.empty() && s.back() == '\n') s.pop_back();
    out.push_back(s);
  }
  ::pclose(p);
  return out;
}

bool locked(const std::string& path) {
  const int fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  if (fd < 0) return false;
  const bool held = ::flock(fd, LOCK_EX | LOCK_NB) != 0 && errno == EWOULDBLOCK;
  ::close(fd);
  return held;
}

int hold(const std::string& path) {
  const int fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  CHECK(fd >= 0);
  CHECK_EQ(::flock(fd, LOCK_EX | LOCK_NB), 0);
  return fd;
}

u64 now_ms() {
  return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch())
      .count();
}

std::pair<int, std::string> in_child(const std::string& dir, const std::function<void()>& fn) {
  std::fflush(stdout);
  const std::string err = dir + ".stderr";
  const pid_t pid = ::fork();
  CHECK(pid >= 0);
  if (pid == 0) {
    const int efd = ::open(err.c_str(), O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (efd < 0 || ::dup2(efd, 2) < 0) std::_Exit(3);
    ::alarm(60);
    fn();
    std::_Exit(0);
  }
  int ws = 0;
  CHECK_EQ(::waitpid(pid, &ws, 0), pid);
  std::ifstream f(err);
  std::stringstream ss;
  ss << f.rdbuf();
  ::unlink(err.c_str());
  return {WIFEXITED(ws) ? WEXITSTATUS(ws) : 128 + WTERMSIG(ws), ss.str()};
}

// A directory with one checkpoint and WAL after it.
std::string populated(const char* tag) {
  const std::string dir = fresh_dir(tag);
  Engine eng(config(dir, true));
  eng.start();
  make_accounts(eng, 50);
  eng.checkpoint();
  make_accounts(eng, 50);
  eng.stop();
  return dir;
}

std::string first_matching(const std::string& dir, const char* needle) {
  for (const std::string& f : files_under(dir)) {
    if (f.find(needle) != std::string::npos) return f;
  }
  CHECK(false);
  return {};
}

u64 generation(const std::string& dir) { return read_superblock(dir)->generation; }

void waits_for(const char* tag, const char* needle) {
  const std::string dir = populated(tag);
  const std::string f = first_matching(dir, needle);
  const int fd = hold(f);
  const u64 gen = generation(dir);
  const u64 t0 = now_ms();
  std::thread release([fd] {
    std::this_thread::sleep_for(std::chrono::milliseconds(500));
    ::close(fd);
  });
  {
    Engine eng(config(dir, false));
    eng.start();
    CHECK(now_ms() - t0 >= 500);
    CHECK_EQ(eng.recovery().objects, 100u);
    eng.stop();
  }
  release.join();
  CHECK(generation(dir) > gen);
  rm_rf(dir);
  std::printf("T%s: start waited for the held %s, then recovered all 100 objects\n", tag + 1, f.c_str() + dir.size());
}

void t2_refused() {
  const std::string dir = populated("t2");
  const std::string f = first_matching(dir, ".wal");
  const int fd = hold(f);
  const u64 gen = generation(dir);
  auto [code, err] = in_child(dir, [&] {
    Engine eng(config(dir, false, 200));
    eng.start();
  });
  ::close(fd);  // held by parent and child alike: the refusal names it either way
  CHECK(code != 0);
  CHECK(err.find("file still locked after 200 ms: " + f) != std::string::npos);
  CHECK(err.find("AFR-R-49") != std::string::npos);
  CHECK_EQ(generation(dir), gen);
  rm_rf(dir);
  std::printf("T2: a lock held past io_fence_wait_ms refuses the start before any write\n");
}

// The bound is summed over files: with a segment held 700 ms and a part held
// throughout, the start is refused before it has waited 1000 ms for the part.
void t2_summed() {
  const std::string dir = populated("t2s");
  const int seg = hold(first_matching(dir, ".wal"));
  const int part = hold(first_matching(dir, ".ckpt"));
  u64 released = 0;
  std::thread release([&] {
    std::this_thread::sleep_for(std::chrono::milliseconds(700));
    ::close(seg);
    released = now_ms();
  });
  auto [code, err] = in_child(dir, [&] {
    ::close(seg);  // the child's copies would keep the locks
    ::close(part);
    Engine eng(config(dir, false, 1000));
    eng.start();
  });
  const u64 refused = now_ms();
  release.join();
  ::close(part);
  CHECK(code != 0);
  CHECK(err.find("file still locked after 1000 ms: " + first_matching(dir, ".ckpt")) != std::string::npos);
  CHECK(refused - released < 1000);
  rm_rf(dir);
  std::printf("T2: the bound is summed over files (1000 ms: refused %llu ms after the first of two locks was let go)\n",
              (unsigned long long)(refused - released));
}

void t4_restart() {
  const std::string dir = fresh_dir("t4");
  Engine eng(config(dir, true, 100));
  eng.start();
  make_accounts(eng, 20);
  eng.checkpoint();
  make_accounts(eng, 20);
  eng.stop();
  for (int i = 0; i < 3; ++i) {
    Engine again(config(dir, false, 100));
    again.start();
    CHECK_EQ(again.recovery().objects, 40u + 10u * i);
    make_accounts(again, 10);
    again.checkpoint();
    again.stop();
  }
  for (const std::string& f : files_under(dir)) CHECK(!locked(f));
  rm_rf(dir);
  std::printf("T4: stop leaves no lock: three in-process restarts with a 100 ms bound start at once\n");
}

void t5_two_engines() {
  const std::string a = fresh_dir("t5a"), b = fresh_dir("t5b");
  {
    Engine ea(config(a, true, 100)), eb(config(b, true, 100));
    ea.start();
    eb.start();
    make_accounts(ea, 10);
    make_accounts(eb, 10);
    auto [code, err] = in_child(b, [&] {
      Engine twin(config(b, false, 100));
      twin.start();
    });
    CHECK(code != 0 && err.find("is in use by another engine") != std::string::npos);
    ea.stop();
    Engine ea2(config(a, false, 100));
    ea2.start();
    CHECK_EQ(ea2.recovery().objects, 10u);
    ea2.stop();
    eb.stop();
  }
  rm_rf(a);
  rm_rf(b);
  std::printf("T5: a second engine on a live directory is refused by the directory lock; two directories run side by side\n");
}

std::string slurp(const std::string& path) {
  std::ifstream f(path);
  CHECK(f.good());
  std::stringstream ss;
  ss << f.rdbuf();
  return ss.str();
}

void t6_tripwire() {
  for (const char* rel : {"src/native/runtime.cpp", "src/seastar/runtime.cc"}) {
    const std::string s = slurp(std::string(SNC_SOURCE_DIR) + "/" + rel);
    std::size_t at = 0, inits = 0;
    while ((at = s.find("io_uring_queue_init", at)) != std::string::npos) {
      const std::size_t end = s.find(')', at);
      CHECK(s.compare(end - 3, 3, ", 0") == 0);
      ++inits;
      at = end;
    }
    CHECK(inits == 1);
    for (const char* banned : {"io_uring_queue_init_params", "register_files", "IORING_SETUP_SQPOLL",
                               "IORING_SETUP_ATTACH_WQ", "IOSQE_FIXED_FILE"}) {
      if (s.find(banned) != std::string::npos) {
        std::fprintf(stderr, "%s uses %s: see docs/AFR_R49_FIX_DESIGN.md section 4.3\n", rel, banned);
      }
      CHECK(s.find(banned) == std::string::npos);
    }
  }
  std::vector<std::string> sources = files_under(std::string(SNC_SOURCE_DIR) + "/src");
  for (const char* d : {"/tools", "/include"}) {
    for (const std::string& f : files_under(std::string(SNC_SOURCE_DIR) + d)) sources.push_back(f);
  }
  for (const std::string& f : sources) {
    const std::string s = slurp(f);
    for (const char* banned : {"io_uring_register_files", "IORING_SETUP_SQPOLL", "IORING_SETUP_ATTACH_WQ",
                               "IORING_REGISTER_FILES", "IOSQE_FIXED_FILE", "_direct(", "FIXED_FD_INSTALL",
                               "io_uring_setup(", "__NR_io_uring", "fork(", "posix_spawn", "LOCK_UN"}) {
      if (s.find(banned) != std::string::npos) {
        std::fprintf(stderr, "%s uses %s: see docs/AFR_R49_FIX_DESIGN.md section 4.3 before changing this\n",
                     f.c_str(), banned);
      }
      CHECK(s.find(banned) == std::string::npos);
    }
  }
  std::printf("T6: both runtimes set up rings with flags 0 and no registered or fixed files\n");
}

void t8_writer_holds() {
  const std::string dir = fresh_dir("t8");
  Engine eng(config(dir, true));
  eng.start();
  make_accounts(eng, 10);
  const std::string stream = dir + "/wal/s000";
  bool spare = false;
  for (int i = 0; i < 500 && !spare; ++i) {
    spare = ::access((stream + "/spare.tmp").c_str(), F_OK) == 0;
    if (!spare) std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  CHECK(spare);
  CHECK(locked(stream + "/spare.tmp"));
  struct stat sp;
  CHECK_EQ(::stat((stream + "/spare.tmp").c_str(), &sp), 0);
  const std::string first = files_under(stream).front();
  CHECK(first.ends_with(".wal") && locked(first));
  u32 segs = 1;
  while (segs < 2) {
    make_accounts(eng, 200);
    segs = 0;
    for (const std::string& f : files_under(stream)) segs += f.ends_with(".wal");
  }
  std::string active;
  for (const std::string& f : files_under(stream)) {
    if (f.ends_with(".wal")) active = f;
  }
  struct stat ac;
  CHECK_EQ(::stat(active.c_str(), &ac), 0);
  CHECK(active != first && ac.st_ino == sp.st_ino && locked(active));

  Engine::debug_ckpt_hold_writes(true);
  std::thread ck([&] { eng.checkpoint(); });
  bool part = false;
  for (int i = 0; i < 500 && !part; ++i) {
    for (const std::string& f : files_under(dir + "/ckpt")) part |= f.ends_with(".ckpt") && locked(f);
    if (!part) std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  Engine::debug_ckpt_hold_writes(false);
  ck.join();
  CHECK(part);
  eng.stop();
  rm_rf(dir);
  std::printf("T8: the writer locks the first segment, the spare, the spare once renamed, and a part in flight\n");
}

void t9_io_fence() {
  const std::string fresh = fresh_dir("t9");
  {
    Engine eng(config(fresh, true));
    eng.start();
    eng.stop();
  }
  const std::string marker = slurp(fresh + "/io_fence");
  CHECK(marker.size() == 12 && marker.compare(0, 8, "SNCIOF01") == 0);

  // A: an unfenced writer keeps a segment open, unlocked. B: a clean start
  // and stop standing in for an old binary (the marker removed after it).
  const std::string dir = populated("t9b");
  const int a = ::open(first_matching(dir, ".wal").c_str(), O_WRONLY | O_CLOEXEC);
  CHECK(a >= 0);
  CHECK_EQ(::unlink((dir + "/io_fence").c_str()), 0);
  {
    Engine::Config c = config(dir, false);
    c.io_fence_adopt = true;
    Engine b(c);
    b.start();
    make_accounts(b, 10);
    b.stop();
  }
  CHECK_EQ(::unlink((dir + "/io_fence").c_str()), 0);
  const u64 gen = generation(dir);
  for (int round = 0; round < 2; ++round) {
    if (round == 1) std::this_thread::sleep_for(std::chrono::milliseconds(300));
    auto [code, err] = in_child(dir, [&] {
      Engine eng(config(dir, false, 200));
      eng.start();
    });
    CHECK(code != 0);
    CHECK(err.find("--io-fence-adopt") != std::string::npos && err.find("Rule Q") != std::string::npos);
    CHECK_EQ(generation(dir), gen);
    CHECK(::access((dir + "/io_fence").c_str(), F_OK) != 0);
  }
  ::close(a);
  {
    Engine::Config c = config(dir, false);
    c.io_fence_adopt = true;
    Engine eng(c);
    eng.start();
    CHECK_EQ(eng.recovery().objects, 110u);
    eng.stop();
  }
  CHECK(slurp(dir + "/io_fence") == marker);
  {
    Engine eng(config(dir, false));
    eng.start();
    eng.stop();
  }
  CHECK(slurp(dir + "/io_fence") == marker);

  const std::string ck = populated("t9c");
  rm_rf(ck + "/wal");
  CHECK_EQ(::unlink((ck + "/io_fence").c_str()), 0);
  {
    auto [code, err] = in_child(ck, [&] {
      Engine eng(config(ck, false));
      eng.start();
    });
    CHECK(code != 0 && err.find("Rule Q") != std::string::npos);
    CHECK(::access((ck + "/io_fence").c_str(), F_OK) != 0);
  }
  rm_rf(ck);

  auto damaged = [&](const std::function<void()>& damage) {
    damage();
    auto [code, err] = in_child(dir, [&] {
      Engine::Config c = config(dir, false);
      c.io_fence_adopt = true;
      Engine eng(c);
      eng.start();
    });
    CHECK(code != 0);
    CHECK(err.find("damaged " + dir + "/io_fence") != std::string::npos);
    CHECK_EQ(::unlink((dir + "/io_fence").c_str()) == 0 || ::rmdir((dir + "/io_fence").c_str()) == 0, true);
  };
  auto write_marker = [&](const std::string& bytes) {
    std::ofstream f(dir + "/io_fence", std::ios::binary | std::ios::trunc);
    f << bytes;
  };
  std::string flipped = marker;
  flipped[11] ^= 1;
  damaged([&] { write_marker(flipped); });
  damaged([&] { write_marker(marker.substr(0, 11)); });
  damaged([&] { write_marker(marker + "x"); });
  damaged([&] { write_marker(std::string("SNCIOF02") + marker.substr(8)); });
  damaged([&] { CHECK_EQ(::mkdir((dir + "/io_fence").c_str(), 0755), 0); });
  rm_rf(fresh);
  rm_rf(dir);
  std::printf("T9: io_fence written on a new directory; data without it refused (Rule Q) and nothing written; "
              "with an unfenced writer's segment still open, refused again later (the refusal is not timed), then adopted once; "
              "checkpoint data alone also counts; "
              "five damaged markers fatal even with adopt\n");
}

void t10_walk() {
  const std::string dir = populated("t10");
  const std::string seg = first_matching(dir, ".wal");
  const std::string part = first_matching(dir, ".ckpt");
  struct Case {
    const char* what;
    std::function<void()> make, undo;
    std::string expect;
  };
  const std::string s = dir + "/wal/s000";
  const std::string c = part.substr(0, part.rfind('/'));
  std::vector<Case> cases = {
      {"symlink segment", [&] { CHECK_EQ(::symlink(seg.c_str(), (s + "/link.wal").c_str()), 0); },
       [&] { ::unlink((s + "/link.wal").c_str()); }, "not a regular file or directory: " + s + "/link.wal"},
      {"fifo in stream", [&] { CHECK_EQ(::mkfifo((s + "/f").c_str(), 0644), 0); }, [&] { ::unlink((s + "/f").c_str()); },
       "not a regular file or directory: " + s + "/f"},
      {"dir in stream", [&] { CHECK_EQ(::mkdir((s + "/d").c_str(), 0755), 0); }, [&] { ::rmdir((s + "/d").c_str()); },
       "not a regular file: " + s + "/d"},
      {"file in wal/", [&] { CHECK_EQ(::close(::open((dir + "/wal/x").c_str(), O_CREAT | O_WRONLY, 0644)), 0); },
       [&] { ::unlink((dir + "/wal/x").c_str()); }, "not a directory: " + dir + "/wal/x"},
      {"file in ckpt/", [&] { CHECK_EQ(::close(::open((dir + "/ckpt/x").c_str(), O_CREAT | O_WRONLY, 0644)), 0); },
       [&] { ::unlink((dir + "/ckpt/x").c_str()); }, "not a directory: " + dir + "/ckpt/x"},
      {"symlink part", [&] { CHECK_EQ(::symlink(part.c_str(), (c + "/l").c_str()), 0); },
       [&] { ::unlink((c + "/l").c_str()); }, "not a regular file or directory: " + c + "/l"},
      {"symlink stream", [&] { CHECK_EQ(::rename(s.c_str(), (s + ".d").c_str()), 0);
                               CHECK_EQ(::symlink((s + ".d").c_str(), s.c_str()), 0); },
       [&] { ::unlink(s.c_str()); ::rename((s + ".d").c_str(), s.c_str()); }, "not a regular file or directory: " + s},
      {"file as s000", [&] { CHECK_EQ(::rename(s.c_str(), (dir + "/s.d").c_str()), 0);
                             CHECK_EQ(::close(::open(s.c_str(), O_CREAT | O_WRONLY, 0644)), 0); },
       [&] { ::unlink(s.c_str()); ::rename((dir + "/s.d").c_str(), s.c_str()); }, "not a directory: " + s},
      {"symlink checkpoint", [&] { CHECK_EQ(::rename(c.c_str(), (dir + "/c.d").c_str()), 0);
                                   CHECK_EQ(::symlink((dir + "/c.d").c_str(), c.c_str()), 0); },
       [&] { ::unlink(c.c_str()); ::rename((dir + "/c.d").c_str(), c.c_str()); }, "not a regular file or directory: " + c},
      {"symlink ckpt/", [&] { CHECK_EQ(::rename((dir + "/ckpt").c_str(), (dir + "/ckpt.d").c_str()), 0);
                              CHECK_EQ(::symlink((dir + "/ckpt.d").c_str(), (dir + "/ckpt").c_str()), 0); },
       [&] { ::unlink((dir + "/ckpt").c_str()); ::rename((dir + "/ckpt.d").c_str(), (dir + "/ckpt").c_str()); },
       "not a regular file or directory: " + dir + "/ckpt"},
      {"wal/ a symlink", [&] { CHECK_EQ(::rename((dir + "/wal").c_str(), (dir + "/wal.d").c_str()), 0);
                               CHECK_EQ(::symlink((dir + "/wal.d").c_str(), (dir + "/wal").c_str()), 0); },
       [&] { ::unlink((dir + "/wal").c_str()); ::rename((dir + "/wal.d").c_str(), (dir + "/wal").c_str()); },
       "not a regular file or directory: " + dir + "/wal"},
      {"wal/ a file", [&] { CHECK_EQ(::rename((dir + "/wal").c_str(), (dir + "/wal.d").c_str()), 0);
                         CHECK_EQ(::close(::open((dir + "/wal").c_str(), O_CREAT | O_WRONLY, 0644)), 0); },
       [&] { ::unlink((dir + "/wal").c_str()); ::rename((dir + "/wal.d").c_str(), (dir + "/wal").c_str()); },
       "not a directory: " + dir + "/wal"},
  };
  const u64 gen = generation(dir);
  for (Case& k : cases) {
    k.make();
    auto [code, err] = in_child(dir, [&] {
      Engine eng(config(dir, false));
      eng.start();
    });
    if (err.find(k.expect) == std::string::npos) std::fprintf(stderr, "%s: %s\n", k.what, err.c_str());
    CHECK(code != 0);
    CHECK(err.find(k.expect) != std::string::npos);
    CHECK_EQ(generation(dir), gen);
    k.undo();
  }
  {
    Engine eng(config(dir, false));
    eng.start();
    CHECK_EQ(eng.recovery().objects, 100u);
    eng.stop();
  }
  rm_rf(dir);
  std::printf("T10: twelve entries out of place under wal/ and ckpt/ stop the start before any write\n");
}

}  // namespace

int main() {
  register_type();
  waits_for("t1", ".wal");
  waits_for("t7", ".ckpt");
  t2_refused();
  t2_summed();
  t4_restart();
  t5_two_engines();
  t6_tripwire();
  t8_writer_holds();
  t9_io_fence();
  t10_walk();
  return 0;
}
