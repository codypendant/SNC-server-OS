// A WAL flush larger than kMaxWalWrite goes out as several writes of at most
// kMaxWalWrite, all in flight together, and the stream reads back whole. The
// superblock's slot spacing relies on this bound (AFR-D-02, D02-4). Linked
// with --wrap=sri_write: the test holds each write's completion and delivers
// them last-first for one flush and in issue order for the next; durable_lsn
// must not move until the last one.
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
std::atomic<u64> g_durable{0};
u32 g_issued = 0;
std::atomic<u32> g_round{0};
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
  if (n > 1 && std::all_of(g_held, g_held + n, [](const Held& h) { return h.ready; })) {
    const u64 lsn = g_wal->durable_lsn();
    const u32 calls = g_durable_calls;
    for (u32 j = 0; j < n; ++j) {
      CHECK_EQ(g_wal->durable_lsn(), lsn);
      CHECK_EQ(g_durable_calls, calls);
      const u32 i = g_round == 0 ? n - 1 - j : j;
      g_held[i].done(g_held[i].ctx, g_held[i].result);
    }
    CHECK_EQ(g_durable_calls, calls + 1);
    g_issued = 0;
    ++g_round;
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
      g_durable = g_wal->durable_lsn();
    };
  });
  for (u64 round = 1; round <= 2; ++round) {
    rt.submit(0, [&] {
      std::vector<u8> payload(kMaxPayload, 0x5a);
      for (u64 i = 0; i < kRecords; ++i) {
        g_wal->append(RecType::UPDATE, 300, ObjectID{1, i + 1}, 1, 1, payload.data(), kMaxPayload);
      }
      g_wal->poll(sri_now_ns(), /*force=*/true);
    });
    for (int i = 0; i < 10000 && g_durable < round * kRecords; ++i) {
      std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    CHECK_EQ(g_durable.load(), round * kRecords);
  }
  CHECK_EQ(g_round, 2u);
  rt.run_on_all([&](u16) {
    stats = g_wal->stats();
    g_wal.reset();
  });
  rt.stop();

  CHECK_EQ(stats.flushes, 2u);
  CHECK(stats.written_bytes > 4ull * kMaxWalWrite);
  CHECK_EQ(stats.write_bytes_max, u64{kMaxWalWrite});
  u64 seen = 0;
  const StreamScan s = scan_stream(dir, 0, 1, uuid, [&](const WalRecord& r, const u8*) {
    CHECK_EQ(r.lsn, seen + 1);
    ++seen;
  });
  CHECK_EQ(seen, 2 * kRecords);
  CHECK_EQ(s.torn_tails, 0u);
  CHECK_EQ(std::system(("rm -rf '" + dir + "'").c_str()), 0);
  std::printf("test_wal_write_cap: %llu bytes in two flushes went out in writes of at most %u bytes, durable only after the last, and read back whole\n",
              static_cast<unsigned long long>(stats.written_bytes), kMaxWalWrite);
  return 0;
}
