// K2: one watermark write in flight. Flushes that complete while it is held
// go on, durable_lsn stays at the last completed watermark, and the next
// watermark write names the newest flushed LSN. Linked with --wrap=sri_write:
// the test holds each watermark write's completion.
#include <unistd.h>

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>
#include <thread>
#include <vector>

#include "check.h"
#include "snc/native_runtime.h"
#include "snc/storage.h"
#include "snc/wal_format.h"

using namespace snc;

namespace {
std::unique_ptr<WalStream> g_wal;

struct Held {
  IoDone done;
  void* ctx;
  u64 lsn;
  int result;
  std::atomic<bool> ready{false};
};
Held g_wm[4];
std::atomic<u32> g_wm_count{0};

void hold(void* slot, int result) {
  auto* h = static_cast<Held*>(slot);
  h->result = result;
  h->ready = true;
}

bool poll(void*) {
  if (g_wal) g_wal->poll(sri_now_ns(), false);
  return false;
}
}  // namespace

extern "C" bool __real__ZN3snc9sri_writeEimPKvjbPFvPviES2_(int, u64, const void*, u32, bool, IoDone, void*);
extern "C" bool __wrap__ZN3snc9sri_writeEimPKvjbPFvPviES2_(int fd, u64 off, const void* buf, u32 len, bool dsync,
                                                            IoDone done, void* ctx) {
  char link[512];
  const ssize_t k = ::readlink(("/proc/self/fd/" + std::to_string(fd)).c_str(), link, sizeof(link) - 1);
  if (k <= 0 || !std::string(link, k).ends_with("/watermark")) {
    return __real__ZN3snc9sri_writeEimPKvjbPFvPviES2_(fd, off, buf, len, dsync, done, ctx);
  }
  const u32 n = g_wm_count;
  CHECK(n < 4);
  Held* h = &g_wm[n];
  h->done = done;
  h->ctx = ctx;
  std::memcpy(&h->lsn, static_cast<const u8*>(buf) + offsetof(WatermarkSlot, lsn), 8);
  g_wm_count = n + 1;
  return __real__ZN3snc9sri_writeEimPKvjbPFvPviES2_(fd, off, buf, len, dsync, hold, h);
}

namespace {
NativeRuntime* g_rt;

template <class F>
void wait_until(F ok) {
  for (int i = 0; i < 10000; ++i) {
    bool done = false;
    g_rt->run_on_all([&](u16) { done = ok(); });
    if (done) return;
    std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
  CHECK(!"timed out");
}

void flush_one(u64 i) {
  g_rt->submit(0, [i] {
    const u8 payload[16] = {};
    g_wal->append(RecType::UPDATE, 300, ObjectID{1, i}, 1, 1, payload, sizeof(payload));
    g_wal->poll(sri_now_ns(), /*force=*/true);
  });
  wait_until([i] { return g_wal->stats().flushes == i; });
}

void release(u32 k) {
  wait_until([k] { return g_wm[k].ready.load(); });
  g_rt->run_on_all([k](u16) { g_wm[k].done(g_wm[k].ctx, g_wm[k].result); });
}
}  // namespace

int main() {
  char t[] = "/tmp/snc-wmoverlap-XXXXXX";
  CHECK(::mkdtemp(t) != nullptr);
  const std::string dir = t;
  const Uuid uuid{9};

  ShardHooks hooks;
  hooks.poll = poll;
  RuntimeConfig rc;
  rc.n_shards = 1;
  rc.pin = false;
  NativeRuntime rt(rc, hooks);
  g_rt = &rt;
  rt.start();
  rt.run_on_all([&](u16) {
    WalConfig wc;
    wc.data_dir = dir;
    wc.uuid = uuid;
    wc.segment_bytes = 16ull << 20;
    g_wal = std::make_unique<WalStream>(wc, 0, 1);
  });
  const u32 opened = g_wm_count;

  flush_one(1);
  wait_until([&] { return g_wm_count == opened + 1; });
  CHECK_EQ(g_wm[opened].lsn, 1u);
  flush_one(2);
  flush_one(3);
  rt.run_on_all([&](u16) {
    CHECK_EQ(g_wm_count.load(), opened + 1);
    CHECK_EQ(g_wal->durable_lsn(), 0u);
  });

  release(opened);
  rt.run_on_all([&](u16) {
    CHECK_EQ(g_wal->durable_lsn(), 1u);
    CHECK_EQ(g_wm_count.load(), opened + 2);
    CHECK_EQ(g_wm[opened + 1].lsn, 3u);
  });
  release(opened + 1);
  rt.run_on_all([&](u16) {
    CHECK_EQ(g_wal->durable_lsn(), 3u);
    CHECK_EQ(g_wm_count.load(), opened + 2);
    g_wal.reset();
  });
  rt.stop();

  u64 w = 0, gen = 0;
  CHECK(read_watermark(dir, 0, uuid, &w, &gen) == WatermarkRead::OK);
  CHECK_EQ(w, 3u);
  CHECK_EQ(std::system(("rm -rf '" + dir + "'").c_str()), 0);
  std::printf("test_watermark_overlap: flushes 2 and 3 completed under a held watermark write; durable_lsn moved 0 -> 1 -> 3 with one coalesced watermark write\n");
  return 0;
}
