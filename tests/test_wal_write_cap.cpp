// A WAL flush larger than kMaxWalWrite goes out as several writes of at most
// kMaxWalWrite, all in flight together, and the stream reads back whole. The
// superblock's slot spacing relies on this bound (AFR-D-02, D02-4). Linked
// with --wrap=sri_write: the test holds each write's completion and delivers
// them last-first, and durable_lsn must not move until the last one.
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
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
std::atomic<bool> g_durable{false};
u32 g_issued = 0;
u32 g_durable_calls = 0;

struct Held {
  IoDone done;
  void* ctx;
  int result;
  bool ready;
};
Held g_held[8];

void hold(void* slot, int result) {
  auto* h = static_cast<Held*>(slot);
  h->result = result;
  h->ready = true;
}

bool poll(void*) {
  if (!g_wal) return false;
  const u32 n = g_issued;
  if (n > 1 && !g_durable && std::all_of(g_held, g_held + n, [](const Held& h) { return h.ready; })) {
    for (u32 i = n; i-- > 0;) {
      CHECK_EQ(g_wal->durable_lsn(), 0u);
      CHECK_EQ(g_durable_calls, 0u);
      g_held[i].done(g_held[i].ctx, g_held[i].result);
    }
    CHECK_EQ(g_durable_calls, 1u);
    g_issued = 0;
  }
  g_wal->poll(sri_now_ns(), false);
  return false;
}
}  // namespace

extern "C" bool __real__ZN3snc9sri_writeEimPKvjbPFvPviES2_(int, u64, const void*, u32, bool, IoDone, void*);
extern "C" bool __wrap__ZN3snc9sri_writeEimPKvjbPFvPviES2_(int fd, u64 off, const void* buf, u32 len, bool dsync,
                                                            IoDone done, void* ctx) {
  CHECK(g_issued < 8);
  Held* h = &g_held[g_issued++];
  *h = Held{done, ctx, 0, false};
  return __real__ZN3snc9sri_writeEimPKvjbPFvPviES2_(fd, off, buf, len, dsync, hold, h);
}

int main() {
  char t[] = "/tmp/snc-walcap2-XXXXXX";
  CHECK(::mkdtemp(t) != nullptr);
  const std::string dir = t;
  const Uuid uuid{7};
  constexpr u64 kRecords = 5;

  ShardHooks hooks;
  hooks.poll = poll;
  RuntimeConfig rc;
  rc.n_shards = 1;
  rc.pin = false;
  NativeRuntime rt(rc, hooks);
  rt.start();
  WalStream::Stats stats;
  rt.submit(0, [&] {
    WalConfig wc;
    wc.data_dir = dir;
    wc.uuid = uuid;
    wc.segment_bytes = 16ull << 20;
    g_wal = std::make_unique<WalStream>(wc, 0, 1);
    g_wal->on_durable = [](void*) {
      ++g_durable_calls;
      if (g_wal->durable_lsn() == kRecords) g_durable = true;
    };
    std::vector<u8> payload(kMaxPayload, 0x5a);
    for (u64 i = 0; i < kRecords; ++i) {
      g_wal->append(RecType::UPDATE, 300, ObjectID{1, i + 1}, 1, 1, payload.data(), kMaxPayload);
    }
    g_wal->poll(sri_now_ns(), /*force=*/true);
  });
  for (int i = 0; i < 10000 && !g_durable; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
  CHECK(g_durable.load());
  rt.run_on_all([&](u16) {
    stats = g_wal->stats();
    g_wal.reset();
  });
  rt.stop();

  CHECK_EQ(stats.flushes, 1u);
  CHECK(stats.written_bytes > 2ull * kMaxWalWrite);
  CHECK_EQ(stats.write_bytes_max, u64{kMaxWalWrite});
  u64 seen = 0;
  const StreamScan s = scan_stream(dir, 0, 1, uuid, [&](const WalRecord& r, const u8*) {
    CHECK_EQ(r.lsn, seen + 1);
    ++seen;
  });
  CHECK_EQ(seen, kRecords);
  CHECK_EQ(s.torn_tails, 0u);
  CHECK_EQ(std::system(("rm -rf '" + dir + "'").c_str()), 0);
  std::printf("test_wal_write_cap: a %llu-byte flush went out in writes of at most %u bytes and reads back whole\n",
              static_cast<unsigned long long>(stats.written_bytes), kMaxWalWrite);
  return 0;
}
