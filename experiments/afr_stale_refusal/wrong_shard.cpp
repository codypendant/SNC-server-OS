// A sequenced create near an object, on group 0 of 2 (2 shards), sent to the right or the wrong shard, for a slot this
// group serves or not; and a deposit to the same target. First with authority absent (sync, gated, its standby never
// up), then with it (no replication). The session was never opened here.
#include <cstdio>
#include <cstdlib>
#include <string>

#include "harness.h"
#include "snc/cluster.h"
#include "snc/slot_map.h"
#include "snc/types/account.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

int main() {
  register_type();
  const u16 ports = free_ports(24000, 30000, 24);
  bool stale = true;
  for (const bool authority : {false, true}) {
    char dir[] = "/tmp/snc-wrong-XXXXXX";
    Engine::Config c;
    c.runtime.n_shards = 2;
    c.expected_objects = 4096;
    c.data_dir = mkdtemp(dir);
    c.init = true;
    c.lease_blocks = snc::test::lease_blocks;
    c.lease_authority = snc::test::kLeaseAuthority;
    for (u16 g = 0; g < 2; ++g) {
      ClusterGroup grp;
      grp.n_shards = 2;
      const u16 at = static_cast<u16>(ports + g * 10);
      grp.members.push_back({"127.0.0.1", at, static_cast<u16>(at + 5)});
      c.cluster.push_back(grp);
    }
    if (!authority) {
      c.replica_host = "127.0.0.1";
      c.replica_port = static_cast<u16>(ports + 20);
      c.replica_sync = c.replica_degrade_gated = true;
    }
    {
      Engine eng(c);
      eng.start();
      std::printf("authority %s\n", authority ? "held" : "absent");
      const SlotMap map = SlotMap::make_default(2);
      for (const bool served : {true, false}) {
        ObjectID id{1, 1};
        while ((eng.cluster().group_of[slot_of(id)] == 0) != served) ++id.lo;
        for (const bool right : {true, false}) {
          const u16 at = right ? map.owner_of(id) : static_cast<u16>(1 - map.owner_of(id));
          ExecOptions o;
          o.session = ObjectID{7, 7};
          o.seq = 1;
          const Status made = one(eng, at, [&](Completion cb, void* ctx) {
            CreateArgs a{};
            a.balance_cents = 1;
            a.email_len = a.name_len = 1;
            a.email[0] = a.name[0] = 'e';
            create_near(id, kTypeId, ByteView(&a, sizeof(a)), o, cb, ctx);
          }).r.status;
          const Status paid = one(eng, at, [&](Completion cb, void* ctx) {
            AmountArgs a{1, 0};
            execute(id, kOpDeposit, ByteView(&a, sizeof(a)), o, cb, ctx);
          }).r.status;
          std::printf("  slot %-10s %s shard: near-create %-18s deposit %s\n", served ? "served," : "elsewhere,",
                      right ? "right" : "wrong", status_name(made), status_name(paid));
          if (!authority)
            for (const Status s : {made, paid}) stale &= s == Status::E_STALE || (!right && s == Status::E_NOT_OWNER);
        }
      }
      eng.stop();
    }
    CHECK_EQ(std::system(("rm -rf " + std::string(dir)).c_str()), 0);
  }
  std::printf("%s\n", stale ? "PASS: without authority only E_STALE, or E_NOT_OWNER from the wrong shard" : "FAIL");
  return !stale;
}
