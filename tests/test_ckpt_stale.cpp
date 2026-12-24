// AFR-R-53 (docs/AFR_CKPT_STALE_IMAGE.md): recovery refuses a checkpoint whose
// manifest or parts are not the ones the superblock names.
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>
#include <sys/wait.h>
#include <unistd.h>
#include "harness.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wal_format.h"
using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {

Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c;
  c.runtime.n_shards = 1;
  c.expected_objects = 4096;
  c.data_dir = dir;
  c.init = init;
  c.wal_segment_bytes = 1u << 20;
  c.lease_blocks = lease_blocks;
  c.lease_authority = kLeaseAuthority;
  return c;
}

std::string slurp(const std::string& path) {
  std::ifstream f(path, std::ios::binary);
  return std::string(std::istreambuf_iterator<char>(f), {});
}

void put(const std::string& path, const std::string& b) {
  std::ofstream f(path, std::ios::binary | std::ios::trunc);
  f.write(b.data(), static_cast<std::streamsize>(b.size()));
  CHECK(f.flush().good());
}

ObjectID create_account(Engine& eng, char tag) {
  OneResult r = one(eng, 0, [&](Completion c, void* ctx) {
    CreateArgs a{};
    a.balance_cents = 1000;
    a.email_len = 1;
    a.email[0] = tag;
    create(kTypeId, ByteView(&a, sizeof(a)), {}, c, ctx);
  });
  CHECK_EQ(r.r.status, Status::OK);
  return r.r.id;
}

void exec(Engine& eng, ObjectID id, u32 op, i64 cents) {
  OneResult r = one(eng, 0, [&](Completion c, void* ctx) {
    AmountArgs a{cents, 0};
    execute(id, op, ByteView(&a, sizeof(a)), {}, c, ctx);
  });
  CHECK_EQ(r.r.status, Status::OK);
}

i64 balance(Engine& eng, ObjectID id) {
  OneResult r = one(eng, 0, [&](Completion c, void* ctx) { execute(id, kOpGetBalance, {}, {}, c, ctx); });
  CHECK_EQ(r.r.status, Status::OK);
  i64 b;
  std::memcpy(&b, r.bytes.data(), sizeof(b));
  return b;
}

void rm(const std::string& path) { std::filesystem::remove_all(path); }

struct Dir {
  std::string path;
  u64 seq_a = 0, seq_b = 0;
  std::string part_a, manifest_a;
  ObjectID x;
};

// Checkpoint A, acknowledged changes, checkpoint B, clean stop. A's files are
// saved before B removes them. Changes: a deposit to X, or with `swap` Z
// emptied and deleted and W created (same object count and part size).
Dir setup(bool swap = false) {
  char t[] = "/tmp/snc-ckstale-XXXXXX";
  Dir d;
  d.path = ::mkdtemp(t);
  {
    Engine eng(config(d.path, true));
    eng.start();
    d.x = create_account(eng, 'x');
    const ObjectID z = swap ? create_account(eng, 'z') : ObjectID{};
    d.seq_a = eng.checkpoint().seq;
    d.part_a = slurp(part_path(d.path, d.seq_a, 0));
    d.manifest_a = slurp(ckpt_dir(d.path, d.seq_a) + "/manifest");
    if (swap) {
      exec(eng, z, kOpWithdraw, 1000);
      OneResult r = one(eng, 0, [&](Completion c, void* ctx) { remove(z, {}, c, ctx); });
      CHECK_EQ(r.r.status, Status::OK);
      create_account(eng, 'w');
    } else {
      exec(eng, d.x, kOpDeposit, 5);
    }
    d.seq_b = eng.checkpoint().seq;
    eng.stop();
  }
  CHECK(::access(ckpt_dir(d.path, d.seq_a).c_str(), F_OK) != 0);
  return d;
}

void refused(const Dir& d, const char* what, const char* want) {
  int err[2];
  CHECK_EQ(::pipe(err), 0);
  std::fflush(stdout);
  const pid_t pid = ::fork();
  if (pid == 0) {
    ::dup2(err[1], 2);
    Engine eng(config(d.path, false));
    eng.start();
    ::_exit(0);
  }
  ::close(err[1]);
  std::string out;
  char b[512];
  for (ssize_t n; (n = ::read(err[0], b, sizeof(b))) > 0;) out.append(b, static_cast<std::size_t>(n));
  ::close(err[0]);
  int st = 0;
  ::waitpid(pid, &st, 0);
  CHECK(WIFSIGNALED(st) && WTERMSIG(st) == SIGABRT);
  CHECK(out.find(want) != std::string::npos);
  std::printf("  %s: refused (%s)\n", what, want);
}

}  // namespace

int main() {
  register_type();

  {
    Dir d = setup();
    Engine eng(config(d.path, false));
    eng.start();
    CHECK_EQ(eng.recovery().checkpoint_seq, d.seq_b);
    CHECK_EQ(balance(eng, d.x), 1005);
    eng.stop();
    rm(d.path);
    std::printf("  intact: recovers from checkpoint B\n");
  }
  // Case 11: A's manifest and part restored, A's manifest under B's name.
  {
    Dir d = setup();
    make_dirs(ckpt_dir(d.path, d.seq_a));
    put(part_path(d.path, d.seq_a, 0), d.part_a);
    put(ckpt_dir(d.path, d.seq_a) + "/manifest", d.manifest_a);
    put(ckpt_dir(d.path, d.seq_b) + "/manifest", d.manifest_a);
    refused(d, "older manifest under the active name", "superblock names a checkpoint with no valid manifest");
    rm(d.path);
  }
  // A part whose size is not the manifest's, with every record valid and the
  // object count right.
  {
    Dir d = setup();
    Manifest m = *read_manifest(d.path, d.seq_b);
    m.parts.at(0).bytes += kBlock;
    write_manifest(d.path, m);
    refused(d, "part size differs from the manifest", "checkpoint part differs from its manifest");
    rm(d.path);
  }
  // Cases 1 and 5: B's header over A's whole body, same size and count.
  for (const bool swap : {false, true}) {
    Dir d = setup(swap);
    const std::string pb = part_path(d.path, d.seq_b, 0);
    const std::string b = slurp(pb);
    CHECK_EQ(b.size(), d.part_a.size());
    put(pb, b.substr(0, kBlock) + d.part_a.substr(kBlock));
    refused(d, swap ? "stale body, deleted and created objects" : "stale body", "checkpoint part differs from its manifest");
    rm(d.path);
  }
  // Case 2: only X's record in B's part is A's.
  {
    Dir d = setup();
    const std::string pb = part_path(d.path, d.seq_b, 0);
    std::string b = slurp(pb);
    const auto at = [&](const std::string& part) {
      for (std::size_t off = kBlock; off < part.size();) {
        const u8* r = reinterpret_cast<const u8*>(part.data()) + off;
        const u32 len = check_record(r, part.size() - off);
        CHECK(len != 0);
        WalRecord h;
        std::memcpy(&h, r, sizeof(h));
        if (h.id == d.x) return std::make_pair(off, len);
        off += len;
      }
      CHECK(false);
      return std::make_pair(std::size_t{0}, u32{0});
    };
    const auto [ob, lb] = at(b);
    const auto [oa, la] = at(d.part_a);
    CHECK_EQ(lb, la);
    b.replace(ob, lb, d.part_a, oa, la);
    put(pb, b);
    refused(d, "one stale record", "checkpoint part differs from its manifest");
    rm(d.path);
  }
  std::printf("test_ckpt_stale: OK\n");
}
