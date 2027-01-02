// Cross-engine file check (AFR-D-02): the C++ side of rust/tests/cross_engine.rs.
//   xengine read DIR    prints the superblock, the history file if there is one, every record the
//                       C++ reader recovers, and the end of the log: last LSN, torn tails, last
//                       LSN of a dropped group; a refusal exits nonzero with the reason on stderr.
//   xengine write DIR   writes a space the C++ way: both superblock files, two generations,
//                       and a WAL of Account creates and deposits in several flushes, most of them
//                       in atomic groups.
//   xengine maps FILE   per line, "P TEXT" a placement map or "C TEXT" a --cluster list: how it reads, with the map's
//                       checksums, or that it does not.
//   xengine placement DIR  prints the superblock placement verdict, as rust/tests/cross_engine.rs does.
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <memory>
#include <optional>
#include <string>
#include <thread>

#include "snc/cluster.h"
#include "snc/native_runtime.h"
#include "snc/placement.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wal_format.h"

using namespace snc;

namespace {
constexpr u64 kAccounts = 20;
constexpr int kFlushes = 12;

std::unique_ptr<WalStream> g_wal;
std::atomic<u64> g_durable{0};

bool poll(void*) {
  if (g_wal) g_wal->poll(sri_now_ns(), false);
  return false;
}

void print_map(const ClusterMap& m) { std::printf(" %08x %08x\n", m.crc(), m.shape_crc()); }

int read_maps(const std::string& path) {
  std::ifstream in(path);
  for (std::string line; std::getline(in, line);) {
    const std::string text = line.substr(2);
    if (line[0] == 'P') {
      const auto p = Placement::decode(text);
      std::printf("%s", p ? p->encode().c_str() : "malformed\n");
      if (p) print_map(p->map());
      continue;
    }
    try {
      const auto groups = parse_cluster(text);
      const ClusterMap map = ClusterMap::make(groups);
      for (const ClusterGroup& g : groups) {
        for (const ClusterMember& m : g.members) {
          std::printf("[%s@%s:%u:%u:%u]", m.name.c_str(), m.host.c_str(), m.link_port, g.n_shards, m.client_port);
        }
        std::printf(",");
      }
      print_map(map);
    } catch (const std::invalid_argument& e) {
      std::printf("%s\n", e.what());
    }
  }
  return 0;
}

int read_dir(const std::string& dir) {
  const std::optional<Superblock> sb = read_superblock(dir);
  if (!sb) {
    std::fprintf(stderr, "no superblock\n");
    return 3;
  }
  Uuid uuid;
  std::memcpy(uuid.data(), sb->space_uuid, 16);
  std::printf("sb %llu %llu %llu ", (unsigned long long)sb->generation, (unsigned long long)sb->next_lease,
              (unsigned long long)sb->active_ckpt);
  for (u8 b : uuid) std::printf("%02x", b);
  std::printf("\n");
  History h;
  if (read_history(dir, h) == HistoryRead::OK) {
    std::printf("history ");
    for (u8 b : h.id) std::printf("%02x", b);
    for (u64 l : h.forked_through) std::printf(" %llu", (unsigned long long)l);
    std::printf("\n");
  }
  const StreamScan end = scan_stream(dir, 0, list_segments(dir, 0).at(0), uuid, [](const WalRecord& r, const u8* payload) {
    std::printf("rec %llu %u %u %u %llu %llu %llu %u ", (unsigned long long)r.lsn, unsigned(r.rec_type), unsigned(r.flags), r.type_id,
                (unsigned long long)r.id.hi, (unsigned long long)r.id.lo, (unsigned long long)r.version,
                unsigned(r.schema_ver));
    for (u32 i = 0; i < r.payload_len; ++i) std::printf("%02x", payload[i]);
    std::printf("\n");
  });
  std::printf("end %llu %u %llu\n", (unsigned long long)end.last_lsn, unsigned(end.torn_tails),
              (unsigned long long)(end.holes.empty() ? 0 : end.holes.back()));
  return 0;
}

int write_dir(const std::string& dir) {
  const Uuid uuid = random_uuid();
  make_dirs(dir);
  Superblock sb = new_superblock(uuid);
  init_superblock_files(dir, true);
  write_superblock(dir, sb);
  ++sb.generation;
  write_superblock(dir, sb);

  ShardHooks hooks;
  hooks.poll = poll;
  RuntimeConfig rc;
  rc.n_shards = 1;
  rc.pin = false;
  NativeRuntime rt(rc, hooks);
  rt.start();
  rt.submit(0, [&] {
    WalConfig wc;
    wc.data_dir = dir;
    wc.uuid = uuid;
    g_wal = std::make_unique<WalStream>(wc, 0, 1);
    g_wal->on_durable = [](void*) { g_durable = g_wal->durable_lsn(); };
  });
  u64 lsn = 0;
  for (int f = 0; f < kFlushes; ++f) {
    rt.submit(0, [&, f] {
      for (u64 i = 0; i < kAccounts; ++i) {
        account::AccountV1 a{};
        a.balance_cents = static_cast<i64>(1000 + i + 10 * f);
        a.created_ns = 1;
        a.updated_ns = 1 + f;
        a.op_count = f;
        g_wal->append(f == 0 ? RecType::CREATE : RecType::UPDATE, account::kTypeId, ObjectID{1, i + 1},
                      static_cast<u64>(f + 1), 1, reinterpret_cast<const u8*>(&a), sizeof(a),
                      i % 3 != 0 && i + 1 < kAccounts ? kRecGroupNext : 0);
      }
      g_wal->poll(sri_now_ns(), /*force=*/true);
    });
    lsn += kAccounts;
    for (int i = 0; i < 10000 && g_durable < lsn; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    if (g_durable < lsn) return 4;
  }
  rt.run_on_all([&](u16) { g_wal.reset(); });
  rt.stop();
  return read_dir(dir);
}
}  // namespace

int main(int argc, char** argv) {
  if (argc != 3) {
    std::fprintf(stderr, "usage: xengine read|write|placement DIR | maps FILE\n");
    return 2;
  }
  const std::string mode = argv[1];
  if (mode == "read") return read_dir(argv[2]);
  if (mode == "maps") return read_maps(argv[2]);
  if (mode == "write") return write_dir(argv[2]);
  if (mode == "placement") {
    const SbPlacementReport r = check_sb_placement(argv[2]);
    static const char* const names[] = {"PASS", "NO_DEVICE", "UNCHECKED", "FAIL"};
    if (r.result == SbPlacement::PASS)
      std::printf("PASS %llu %llu %llu %llu\n", (unsigned long long)r.at[0][0], (unsigned long long)r.at[1][0],
                  (unsigned long long)r.at[0][1], (unsigned long long)r.at[1][1]);
    else if (r.result == SbPlacement::NO_DEVICE)
      std::printf("NO_DEVICE\n");
    else
      std::printf("%s: %s\n", names[static_cast<int>(r.result)], r.detail.c_str());
    return 0;
  }
  return 2;
}
