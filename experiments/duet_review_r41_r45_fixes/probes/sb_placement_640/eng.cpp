// usage: eng init|open DIR [unchecked]
#include <cstdio>
#include <string>
#include "harness.h"
#include "snc/storage.h"
#include "snc/types/account.h"
using namespace snc;
using namespace snc::test;
int main(int argc, char** argv) {
  account::register_type();
  Engine::Config c;
  c.runtime.n_shards = 1;
  c.expected_objects = 4096;
  c.data_dir = argv[2];
  c.init = std::string(argv[1]) == "init";
  c.wal_segment_bytes = 1u << 20;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
#ifdef HAS_SBP
  c.sb_placement_unchecked = argc > 3;
#endif
  try {
    Engine eng(c);
    eng.start();
    eng.stop();
    std::printf("STARTED\n");
  } catch (const std::exception& e) {
    std::printf("REFUSED: %s\n", e.what());
    return 1;
  }
  return 0;
}
