// The C++ side of torn_flush.py.
//   big_flush write DIR COUNT...  one WAL flush for each COUNT (balance updates of one account), 8 MiB segments
//   big_flush write-forged ...    the same, each payload holds bytes that are a valid log record
//   big_flush read < DIRs         one line for each directory: "ok LAST RECORDS HASH TORN" or "refused REASON"
#include <sys/wait.h>
#include <unistd.h>

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <iostream>
#include <memory>
#include <string>
#include <thread>

#include "snc/native_runtime.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wal_format.h"

using namespace snc;

std::unique_ptr<WalStream> g_wal;
std::atomic<u64> g_durable{0};

int write_dir(const std::string& dir, char** counts, int n, bool forged) {
  const Uuid uuid = random_uuid();
  make_dirs(dir);
  init_superblock_files(dir, true);
  write_superblock(dir, new_superblock(uuid));
  ShardHooks hooks;
  hooks.poll = [](void*) { if (g_wal) g_wal->poll(sri_now_ns(), false); return false; };
  RuntimeConfig rc;
  rc.n_shards = 1;
  rc.pin = false;
  NativeRuntime rt(rc, hooks);
  rt.start();
  rt.submit(0, [&] {
    WalConfig wc;
    wc.data_dir = dir;
    wc.uuid = uuid;
    wc.segment_bytes = 8u << 20;
    g_wal = std::make_unique<WalStream>(wc, 0, 1);
    g_wal->on_durable = [](void*) { g_durable = g_wal->durable_lsn(); };
  });
  u64 lsn = 0;
  for (int f = 0; f < n; ++f) {
    const u64 count = std::strtoull(counts[f], nullptr, 10);
    rt.submit(0, [&, count, lsn, forged] {
      for (u64 i = 1; i <= count; ++i) {
        account::AccountV1 a{};
        a.balance_cents = static_cast<i64>(lsn + i);
        if (forged) {  // a client's e-mail address that is a valid log record with a far higher LSN
          encode_record(reinterpret_cast<u8*>(a.email), RecType::DELETE, 1u << 30, 0, ObjectID{1, 2}, 1, 1, nullptr, 0, 0);
          a.email_len = record_size(0);
        }
        g_wal->append(lsn + i == 1 ? RecType::CREATE : RecType::UPDATE, account::kTypeId, ObjectID{1, 1}, lsn + i, 1,
                      reinterpret_cast<const u8*>(&a), sizeof(a));
      }
      g_wal->poll(sri_now_ns(), true);
    });
    lsn += count;
    for (int i = 0; i < 20000 && g_durable < lsn; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    if (g_durable < lsn) return 4;
  }
  rt.run_on_all([&](u16) { g_wal.reset(); });
  rt.stop();
  return 0;
}

// FNV-1a over what recovery gets of each record, in the order it gets it.
void mix(u64& h, const void* p, std::size_t n) {
  for (std::size_t i = 0; i < n; ++i) h = (h ^ static_cast<const u8*>(p)[i]) * 0x100000001b3ull;
}

int main(int argc, char** argv) {
  if (argc > 3 && std::strcmp(argv[1], "write") == 0) return write_dir(argv[2], argv + 3, argc - 3, false);
  if (argc > 3 && std::strcmp(argv[1], "write-forged") == 0) return write_dir(argv[2], argv + 3, argc - 3, true);
  for (std::string dir; std::getline(std::cin, dir);) {
    int err[2];
    if (::pipe(err) != 0) return 2;
    if (::fork() == 0) {
      ::dup2(err[1], 1);
      ::dup2(err[1], 2);
      Uuid uuid;
      std::memcpy(uuid.data(), read_superblock(dir)->space_uuid, 16);
      u64 h = 0xcbf29ce484222325ull;
      const StreamScan s = scan_stream(dir, 0, 1, uuid, [&h](const WalRecord& r, const u8* payload) {
        mix(h, &r.lsn, 8), mix(h, &r.rec_type, 2), mix(h, &r.type_id, 4), mix(h, &r.id, 16), mix(h, &r.version, 8);
        mix(h, &r.schema_ver, 2), mix(h, payload, r.payload_len);
      });
      std::printf("ok %llu %llu %016llx %llu\n", (unsigned long long)s.last_lsn, (unsigned long long)s.records,
                  (unsigned long long)h, (unsigned long long)s.torn_tails);
      std::fflush(stdout);
      ::_exit(0);
    }
    ::close(err[1]);
    std::string said;
    char b[512];
    for (ssize_t k; (k = ::read(err[0], b, sizeof(b))) > 0;) said.append(b, k);
    ::close(err[0]);
    ::wait(nullptr);
    if (said.rfind("ok ", 0) != 0) said = "refused " + said;
    std::cout << said.substr(0, said.find('\n')) << std::endl;
  }
}
