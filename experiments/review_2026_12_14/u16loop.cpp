#include <cstdio>
#include <cstdlib>
#include <string>
#include "harness.h"
#include "snc/storage.h"
using namespace snc;
const Uuid kUuid = {1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16};
Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c; c.runtime.n_shards = 1; c.expected_objects = 4096; c.data_dir = dir; c.init = init;
  c.init_uuid = kUuid; c.wal_segment_bytes = 1u << 20; c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority; return c;
}
int main(int argc, char** argv) {
  std::string dir = "/tmp/snc-scratch-u16"; std::system(("rm -rf " + dir + "; mkdir -p " + dir).c_str());
  { Engine e(config(dir, true)); e.start(); e.stop(); }
  History h; HistoryRead r = read_history(dir, h); std::printf("read=%d n=%zu\n", (int)r, h.forked_through.size());
  size_t n = argc > 1 ? std::atoi(argv[1]) : 65536;
  h.forked_through.assign(n, 0);
  write_history(dir, h);
  History h2; r = read_history(dir, h2); std::printf("crafted read=%d n=%zu\n", (int)r, h2.forked_through.size());
  std::fflush(stdout);
  { Engine e(config(dir, false)); e.start(); std::printf("restart ok\n"); e.stop(); }
}
