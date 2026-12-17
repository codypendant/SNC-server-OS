#define main afr_r33_main
#include "/home/user/wt-seg/tests/test_afr_r33.cpp"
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
  std::vector<u32> sizes;
  const bool ok = read_stream_range(dir, 0, 1, 14, kUuid, [&](const u8* rec, u32) {
    WalRecord w; std::memcpy(&w, rec, sizeof(w));
    if (w.lsn >= 11) sizes.push_back(w.total_len);
    return true;
  });
  std::printf("catch-up read 1..13 ok=%d; LSN 11..13 record sizes:", ok);
  for (u32 s : sizes) std::printf(" %u", s);
  std::printf("  (acked records are %u bytes, the dead writer's %u)\n", record_size(50), record_size(10));
  auto [code, err] = in_child(dir, [&] { scan_lsns(dir, 1); });
  std::printf("restart scan: exit %d: %s\n", code, err.c_str());
  rm_rf(dir);
}
