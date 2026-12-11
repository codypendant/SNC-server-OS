// AFR-R-33 reproduction (docs/SNC_GUARANTEES.md section 13). Not part of the build:
//   g++ -std=c++20 -Iinclude -Itests experiments/afr_r33_torn_group/repro.cpp <build>/libsnc_core.a \
//       -lmimalloc -lxxhash -luring -lpthread
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>
#include <unistd.h>
#include "harness.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wal_format.h"
using namespace snc; using namespace snc::account; using namespace snc::test;

Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c; c.runtime.n_shards = 1; c.expected_objects = 4096; c.data_dir = dir; c.init = init;
  c.wal_segment_bytes = 1u << 20; return c;
}
ObjectID mk(Engine& eng) {
  OneResult r = one(eng, 0, [&](Completion c, void* ctx) {
    CreateArgs a{}; a.balance_cents = 1000; a.created_ns = 1; a.email_len = 1; a.email[0] = 'e'; a.name_len = 1; a.name[0] = 'n';
    create(kTypeId, ByteView(&a, sizeof(a)), {}, c, ctx); });
  CHECK_EQ(r.r.status, Status::OK); return r.r.id;
}
int main() {
  register_type();
  char tmpl[] = "/tmp/snc-repro4-XXXXXX"; std::string dir = mkdtemp(tmpl);
  ObjectID a, b;
  { Engine eng(config(dir, true)); eng.start(); a = mk(eng); b = mk(eng); eng.stop(); }
  { Engine eng(config(dir, false)); eng.start();
    OneResult r = one(eng, 0, [&](Completion c, void* ctx) { TransferArgs t{b, 5, 7}; execute(a, kOpTransfer, ByteView(&t, sizeof(t)), {}, c, ctx); });
    CHECK_EQ(r.r.status, Status::OK); eng.stop(); }
  u64 group_lsn = 0;
  { std::vector<u64> segs = list_segments(dir, 0); std::string path = segment_path(dir, 0, segs.back());
    FILE* f = std::fopen(path.c_str(), "r+b"); std::vector<u8> buf(1u << 20);
    std::size_t n = std::fread(buf.data(), 1, buf.size(), f), off = kBlock, last_at = 0;
    while (off + sizeof(WalRecord) <= n) {
      u32 len = check_record(buf.data() + off, n - off);
      if (len == 0) { if (off % kBlock == 0) break; off = (off / kBlock + 1) * kBlock; continue; }
      WalRecord rec; std::memcpy(&rec, buf.data() + off, sizeof(rec));
      if (rec.flags & kRecGroupNext) group_lsn = rec.lsn;
      last_at = off; off += len; }
    u32 bad = 0xdeadbeef; std::fseek(f, (long)last_at, SEEK_SET); std::fwrite(&bad, 4, 1, f); std::fclose(f); }
  std::printf("torn: closing record of the group whose first record is LSN %llu\n", (unsigned long long)group_lsn);
  { Engine eng(config(dir, false)); eng.start();
    OneResult r = one(eng, 0, [&](Completion c, void* ctx) { AmountArgs d{1, 0}; execute(b, kOpDeposit, ByteView(&d, sizeof(d)), {}, c, ctx); });
    CHECK_EQ(r.r.status, Status::OK); eng.stop(); }
  Uuid uuid; std::memcpy(uuid.data(), read_superblock(dir)->space_uuid, 16);
  std::printf("recovery scan (scan_stream):\n");
  StreamScan sc = scan_stream(dir, 0, 0, uuid, [&](const WalRecord& h, const u8*) {
    if (h.lsn >= group_lsn) std::printf("  lsn %llu flags %u\n", (unsigned long long)h.lsn, h.flags); });
  std::printf("  last_lsn %llu torn_tails %llu\n", (unsigned long long)sc.last_lsn, (unsigned long long)sc.torn_tails);
  std::printf("disk catch-up (read_stream_range from %llu):\n", (unsigned long long)group_lsn);
  bool ok = read_stream_range(dir, 0, group_lsn, sc.last_lsn + 1, uuid, [&](const u8* rec, u32) {
    WalRecord h; std::memcpy(&h, rec, sizeof(h));
    std::printf("  lsn %llu flags %u id_match_a %d id_match_b %d\n", (unsigned long long)h.lsn, h.flags, h.id == a, h.id == b);
    return true; });
  std::printf("  complete %d\n", ok);
  std::system(("rm -rf " + dir).c_str());
}
