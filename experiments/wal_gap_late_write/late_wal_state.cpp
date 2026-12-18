#define main afr_r33_main
#include "../../tests/test_afr_r33.cpp"
#undef main
// Late write after recovery: the dead writer's flush 11..15 lands in P after a
// new process recovered P as 1..10 and acked 11..13 in its own segment 11.
int main() {
  const std::string dir = fresh_dir("late");
  std::vector<Rec> a, late, fresh;
  for (u64 l = 1; l <= 10; ++l) a.push_back({l, false, 10});
  for (u64 l = 11; l <= 15; ++l) late.push_back({l, false, 10});   // dead process, never acked
  for (u64 l = 11; l <= 13; ++l) fresh.push_back({l, false, 50});  // new process, acked
  const Built full = build_segment(1, {a, late});
  std::vector<u8> seen(full.bytes.begin(), full.bytes.begin() + full.flush_at[1]);
  seen.resize(full.bytes.size(), 0);
  put_segment(dir, 1, seen);
  std::printf("recovery before the late write: %zu records\n", scan_lsns(dir, 1).size());
  put_segment(dir, 11, build_segment(11, {fresh}).bytes);
  put_segment(dir, 1, full.bytes);  // the late write lands
  // Catch-up from `from` to 13: sizes of LSN 11..13 as delivered. Sender may
  // start at L-1 to check the tail CRC, so 10 must be tried as well as 11.
  auto catch_up = [&](u64 from) {
    std::vector<u32> sizes;
    const bool ok = read_stream_range(dir, 0, from, 14, kUuid, [&](const u8* rec, u32) {
      WalRecord w; std::memcpy(&w, rec, sizeof(w));
      if (w.lsn >= 11) sizes.push_back(w.total_len);
      return true;
    });
    std::printf("catch-up read %llu..13 ok=%d; LSN 11..13 record sizes:", (unsigned long long)from, ok);
    for (u32 s : sizes) std::printf(" %u", s);
    std::printf("\n");
    return ok ? sizes : std::vector<u32>{};
  };
  const std::vector<u32> dead(3, record_size(10)), acked(3, record_size(50));
  std::printf("acked records are %u bytes, the dead writer's %u\n", record_size(50), record_size(10));
  int bad = 0;
  bad += catch_up(1) != dead;
  bad += catch_up(10) != dead;
  bad += catch_up(11) != acked;
  auto [code, err] = in_child(dir, [&] { scan_lsns(dir, 1); });
  std::printf("restart scan: exit %d: %s\n", code, err.c_str());
  bad += code != 134 || err.find("WAL gap before segment") == std::string::npos;
  rm_rf(dir);
  std::printf(bad ? "UNEXPECTED: %d observation(s) differ from the finding\n" : "all observations as in the finding\n", bad);
  return bad != 0;
}
