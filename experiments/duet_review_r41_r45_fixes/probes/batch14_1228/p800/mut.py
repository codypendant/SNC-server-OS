import sys
p = sys.argv[1]
s = open(p).read()
def rep(a, b):
    global s
    assert s.count(a) == 1, a
    s = s.replace(a, b)
# sampler: C3 freeze after a long stall ends
rep("""          if (v != prog_count[s]) {
            prog_count[s] = v;
            prog_changed[s] = now;
          }""", """          static const char* mut = std::getenv("SNC_MUT");
          if (mut && std::string(mut) == "C3" && v != prog_count[s] && now - prog_changed[s] > 1000000000ull) {
            prog_count[s] = v;
            prog_changed[s] = now;
            mut_frozen[s] = 1;
          }
          if (mut_frozen[s]) continue;
          if (v != prog_count[s]) {
            prog_count[s] = v;
            prog_changed[s] = now;
          }""")
rep("""  bool prog_ok = true;
""", """  bool prog_ok = true;
  std::vector<int> mut_frozen(n_shards, 0);
  std::vector<u64> mut_latch(n_shards, 0);
""")
rep("""        const u64 stall = v != prog_count[s] || now < prog_changed[s] ? 0 : now - prog_changed[s];
""", """        u64 stall = v != prog_count[s] || now < prog_changed[s] ? 0 : now - prog_changed[s];
        {
          const char* mut = std::getenv("SNC_MUT");
          const std::string m = mut ? mut : "";
          if (m == "C3" && mut_frozen[s]) stall = now - prog_changed[s];
          if (m == "C1") { if (stall > mut_latch[s]) mut_latch[s] = stall; stall = mut_latch[s]; }
          if (m == "C2") stall = 0;
        }
""")
rep("""        dp.submit(static_cast<u16>(sh), [ms] {
          const u64 end = admin::mono_ns() + u64{ms} * 1000000;""", """        const char* mutp = std::getenv("SNC_MUT");
        const std::string mutm = mutp ? mutp : "";
        if (mutm == "B") {
          const unsigned gap = std::getenv("SNC_MUT_GAP") ? std::atoi(std::getenv("SNC_MUT_GAP")) : 200;
          const unsigned b2 = std::getenv("SNC_MUT_B2") ? std::atoi(std::getenv("SNC_MUT_B2")) : 2500;
          std::thread([&eng, sh, ms, gap, b2] {
            std::this_thread::sleep_for(std::chrono::milliseconds(ms + gap));
            const Engine::DataPlane dp2 = eng.data_plane();
            if (dp2) dp2.submit(static_cast<u16>(sh), [b2] {
              const u64 end = admin::mono_ns() + u64{b2} * 1000000;
              while (admin::mono_ns() < end) {
              }
            });
            std::printf("debug: MUT B second stall shard %u for %u ms\\n", sh, b2);
            std::fflush(stdout);
          }).detach();
        }
        const u64 mult = mutm == "A" ? 100 : 1;
        dp.submit(static_cast<u16>(sh), [ms, mult] {
          const u64 end = admin::mono_ns() + u64{ms} * 1000000 * mult;""")
open(p, "w").write(s)
