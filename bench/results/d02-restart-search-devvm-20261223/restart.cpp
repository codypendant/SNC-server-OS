#include <cstdio>
#include <cstdlib>
#include "../snc-server-os/tests/harness.h"
#include "snc/snc.h"
#include "snc/types/account.h"
using namespace snc;
int main(int argc, char** argv) {
  snc::account::register_type();
  Engine::Config c;
  c.runtime.n_shards = static_cast<u16>(std::atoi(argv[2]));
  c.runtime.pin = false;
  c.expected_objects = std::strtoull(argv[3], nullptr, 10);
  c.data_dir = argv[1];
  c.lease_blocks = [](u64, u64& lo, u64& hi, u64& authority) {
    authority = snc::test::kLeaseAuthority;
    lo = u64{1} << 50;
    hi = lo + 65536;
    return true;
  };
  c.lease_authority = snc::test::kLeaseAuthority;
  Engine e(c);
  e.start();
  const RecoveryReport& r = e.recovery();
  std::printf("total %.3f sb %.3f ckpt %.3f replay %.3f index %.3f final_ckpt %.3f records %llu objects %llu\n", r.total_s,
              r.superblock_s, r.checkpoint_load_s, r.wal_replay_s, r.index_rebuild_s, r.final_checkpoint_s,
              (unsigned long long)r.wal_records_replayed, (unsigned long long)r.objects);
  e.stop();
}
