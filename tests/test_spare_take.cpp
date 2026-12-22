// A WAL spare is never replaced while a shard is taking it. A rollover that
// found the spare still being prepared left the slot's request set after the
// spare was published; at the next take the preparer saw that request with
// an empty slot and unlinked spare.tmp before the shard renamed it, so the
// shard went on writing acknowledged records into an unlinked file.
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
std::atomic<bool> g_held{false};
std::atomic<bool> g_release{false};

void on_prepared(u16 stream) {
  // Hold the first spare of stream 0 just before it is published, so the
  // shard's take finds the slot empty and requests one (the race's opening).
  if (stream == 0 && g_prepared[0].load() == 0) {
    g_held = true;
    while (!g_release.load()) std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
  ++g_prepared[stream];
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

}  // namespace

int main() {
  char tmpl[] = "/tmp/snc-spare-take-XXXXXX";
  CHECK(::mkdtemp(tmpl) != nullptr);
  const std::string dir = tmpl;
  debug_on_spare_prepared(on_prepared);
  {
    SegmentPreparer p(dir, 2, 1u << 20, false);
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
    struct stat st{};
    CHECK_EQ(::stat(spare_path(dir, 0).c_str(), &st), 0);
    CHECK_EQ(st.st_ino, inode_of_fd(fd0));
    ::close(fd0);
    ::close(fd1);
  }
  CHECK_EQ(std::system(("rm -rf '" + dir + "'").c_str()), 0);
  std::printf("test_spare_take: a spare being taken is never replaced\n");
  return 0;
}
