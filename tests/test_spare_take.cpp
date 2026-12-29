// A WAL spare is never replaced while a shard is taking it. A rollover that
// found the spare still being prepared left the slot's request set after the
// spare was published; at the next take the preparer saw that request with
// an empty slot and unlinked spare.tmp before the shard renamed it, so the
// shard went on writing acknowledged records into an unlinked file.
// The preparer also reads the slot before the request: read the other way, a
// request left on a full slot, then a take between the two reads, looks like
// an empty slot that is wanted.
#include <sys/stat.h>
#include <unistd.h>

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <thread>

#include "harness.h"
#include "snc/storage.h"

using namespace snc;

namespace {

std::atomic<int> g_prepared[2];
std::atomic<bool> g_hold_armed{false};
std::atomic<bool> g_held{false};
std::atomic<bool> g_release{false};
std::atomic<bool> g_check_armed{false};
std::atomic<bool> g_check_held{false};
std::atomic<bool> g_check_release{false};
std::atomic<int> g_idle_checks{0};

// A held preparer may own the request mutex, so a hold that is never
// released fails here instead of hanging the test.
void hold_until(const std::atomic<bool>& release) {
  const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(10);
  while (!release.load()) {
    CHECK(std::chrono::steady_clock::now() < end);
    std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
}

void on_prepared(u16 stream) {
  // Hold the first spare of stream 0 just before it is published, so the
  // shard's take finds the slot empty and requests one (the race's opening).
  if (stream == 0 && g_hold_armed.exchange(false)) {
    g_held = true;
    hold_until(g_release);
  }
  ++g_prepared[stream];
}

void on_check(u16 stream) {
  // Hold the preparer between its two reads of stream 0's slot, once.
  if (stream == 0 && g_check_armed.exchange(false)) {
    g_check_held = true;
    hold_until(g_check_release);
  }
  // A pass after both spares are ready; the preparer then waits for a request.
  if (stream == 1 && g_prepared[1].load() > 0) ++g_idle_checks;
}

void wait_for(const std::atomic<int>& n, int want) {
  for (int i = 0; i < 10000 && n.load() < want; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
  CHECK_EQ(n.load(), want);
}

int take_ready(SegmentPreparer& p, u16 stream) {
  bool direct = false;
  for (int i = 0; i < 10000; ++i) {
    const int fd = p.take(stream, &direct);
    if (fd >= 0) return fd;
    p.request(stream);  // what the shard does when no spare is ready
    std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
  CHECK(false);
  return -1;
}

ino_t inode_of_fd(int fd) {
  struct stat st{};
  CHECK_EQ(::fstat(fd, &st), 0);
  return st.st_ino;
}

std::string make_dir() {
  char tmpl[] = "/tmp/snc-spare-take-XXXXXX";
  CHECK(::mkdtemp(tmpl) != nullptr);
  return tmpl;
}

void check_spare_is(const std::string& dir, int fd) {
  struct stat st{};
  CHECK_EQ(::stat(spare_path(dir, 0).c_str(), &st), 0);
  CHECK_EQ(st.st_ino, inode_of_fd(fd));
}

void request_left_by_a_late_rollover() {
  const std::string dir = make_dir();
  g_hold_armed = true;
  {
    SegmentPreparer p(dir, 2, 1u << 20, false);
    p.request(0);
    p.request(1);
    bool direct = false;
    for (int i = 0; i < 10000 && !g_held.load(); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    CHECK(g_held.load());
    CHECK(p.take(0, &direct) < 0);
    p.request(0);
    g_release = true;
    wait_for(g_prepared[0], 1);
    wait_for(g_prepared[1], 1);
    // A shard takes stream 0's spare and has not renamed it yet.
    const int fd0 = take_ready(p, 0);
    // Another stream's rollover wakes the preparer; its pass reaches stream 0
    // before it prepares stream 1 again.
    const int fd1 = take_ready(p, 1);
    p.request(1);
    wait_for(g_prepared[1], 2);
    // Once more: a pass that began after fd0 was taken has now visited stream 0.
    const int fd1b = take_ready(p, 1);
    p.request(1);
    wait_for(g_prepared[1], 3);
    ::close(fd1b);
    CHECK_EQ(g_prepared[0].load(), 1);
    check_spare_is(dir, fd0);
    ::close(fd0);
    ::close(fd1);
  }
  CHECK_EQ(std::system(("rm -rf '" + dir + "'").c_str()), 0);
}

void take_between_the_preparers_reads() {
  const std::string dir = make_dir();
  g_prepared[0] = g_prepared[1] = 0;
  g_idle_checks = 0;
  {
    SegmentPreparer p(dir, 2, 1u << 20, false);
    p.request(0);
    p.request(1);
    wait_for(g_prepared[0], 1);
    wait_for(g_prepared[1], 1);
    for (int i = 0; i < 10000 && g_idle_checks.load() == 0; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    CHECK(g_idle_checks.load() > 0);
    // A request on a full slot, as a rollover can leave it, wakes the
    // preparer; it is held after its first read of stream 0.
    g_check_armed = true;
    p.request(0);
    for (int i = 0; i < 10000 && !g_check_held.load(); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    CHECK(g_check_held.load());
    bool direct = false;
    const int fd0 = p.take(0, &direct);
    CHECK(fd0 >= 0);
    const int fd1 = p.take(1, &direct);
    CHECK(fd1 >= 0);
    g_check_release = true;
    // Stream 1's spare comes after the held pass has finished with stream 0.
    p.request(1);
    wait_for(g_prepared[1], 2);
    CHECK_EQ(g_prepared[0].load(), 1);
    check_spare_is(dir, fd0);
    ::close(fd0);
    ::close(fd1);
  }
  CHECK_EQ(std::system(("rm -rf '" + dir + "'").c_str()), 0);
}

}  // namespace

int main() {
  debug_on_spare_prepared(on_prepared);
  debug_on_spare_check(on_check);
  request_left_by_a_late_rollover();
  take_between_the_preparers_reads();
  std::printf("test_spare_take: a spare being taken is never replaced\n");
  return 0;
}
