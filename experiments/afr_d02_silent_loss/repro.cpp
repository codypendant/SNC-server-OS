// AFR-D-02 reproduction on today's C++ engine. Not part of the build:
//   g++ -std=c++20 -O1 -Iinclude -Itests experiments/afr_d02_silent_loss/repro.cpp <build>/libsnc_core.a \
//       <build>/libsnc_tls.a <openssl>/libssl.a <openssl>/libcrypto.a -lmimalloc -lxxhash -luring -lpthread -ldl
#include <cstdio>
#include <cstdlib>
#include <cstring>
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

constexpr int kDeposits = 8;

Engine::Config config(const std::string& dir, bool init) {
  Engine::Config c;
  c.runtime.n_shards = 1;
  c.expected_objects = 4096;
  c.data_dir = dir;
  c.init = init;
  c.wal_segment_bytes = 1u << 20;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  return c;
}

ObjectID create_account(Engine& eng) {
  OneResult r = one(eng, 0, [&](Completion c, void* ctx) {
    CreateArgs a{};
    a.balance_cents = 1000;
    a.created_ns = 1;
    a.email_len = 1;
    a.email[0] = 'e';
    a.name_len = 1;
    a.name[0] = 'n';
    create(kTypeId, ByteView(&a, sizeof(a)), {}, c, ctx);
  });
  CHECK_EQ(r.r.status, Status::OK);
  return r.r.id;
}

void deposit(Engine& eng, ObjectID id, i64 cents) {
  OneResult r = one(eng, 0, [&](Completion c, void* ctx) {
    AmountArgs d{cents, 0};
    execute(id, kOpDeposit, ByteView(&d, sizeof(d)), {}, c, ctx);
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

struct Rec {
  u64 lsn;
  std::size_t off;
  u32 crc;
};

std::vector<Rec> records(const std::string& path) {
  std::vector<Rec> out;
  FILE* f = std::fopen(path.c_str(), "rb");
  std::vector<u8> buf(1u << 20);
  std::size_t n = std::fread(buf.data(), 1, buf.size(), f), off = kBlock;
  std::fclose(f);
  while (off + sizeof(WalRecord) <= n) {
    u32 len = check_record(buf.data() + off, n - off);
    if (len == 0) {
      if (off % kBlock == 0 && buf[off] == 0 && buf[off + 1] == 0) {
        bool z = true;
        for (std::size_t i = off; i < off + kBlock && z; ++i) z = buf[i] == 0;
        if (z) break;
      }
      off = (off / kBlock + 1) * kBlock;
      continue;
    }
    WalRecord r;
    std::memcpy(&r, buf.data() + off, sizeof(r));
    out.push_back({r.lsn, off, r.crc32c});
    off += len;
  }
  return out;
}

void poke(const std::string& path, std::size_t off, const void* p, std::size_t n) {
  FILE* f = std::fopen(path.c_str(), "r+b");
  std::fseek(f, static_cast<long>(off), SEEK_SET);
  std::fwrite(p, 1, n, f);
  std::fclose(f);
}

std::string newest_segment(const std::string& dir) {
  std::vector<u64> segs = list_segments(dir, 0);
  return segment_path(dir, 0, segs.back());
}

// Builds a directory holding one account (1000) and kDeposits acknowledged deposits of 1, each its own flush.
// With older_segment, one more restart follows, so the deposits sit in a segment that is no longer the newest.
std::string setup(ObjectID& id, std::string& seg, std::vector<Rec>& recs, bool older_segment) {
  char tmpl[] = "/tmp/snc-d02-XXXXXX";
  std::string dir = mkdtemp(tmpl);
  {
    Engine eng(config(dir, true));
    eng.start();
    id = create_account(eng);
    eng.stop();
  }
  {
    Engine eng(config(dir, false));
    eng.start();
    for (int i = 0; i < kDeposits; ++i) deposit(eng, id, 1);
    CHECK_EQ(balance(eng, id), 1000 + kDeposits);
    eng.stop();
  }
  seg = newest_segment(dir);
  recs = records(seg);
  if (older_segment) {
    Engine eng(config(dir, false));
    eng.start();
    deposit(eng, id, 100);
    eng.stop();
  }
  return dir;
}

// Restarts in a child (storage_fatal aborts), reads the balance, then writes one deposit of 1000 and reports its LSN.
void recover(const std::string& dir, ObjectID id, const char* label, const std::string& seg, const std::vector<Rec>& before) {
  std::fflush(stdout);
  int err[2];
  if (pipe(err) != 0) std::abort();
  pid_t pid = fork();
  if (pid == 0) {
    dup2(err[1], 2);
    close(err[0]);
    close(err[1]);
    Engine eng(config(dir, false));
    eng.start();
    const i64 b = balance(eng, id);
    deposit(eng, id, 1000);
    eng.stop();
    std::printf("  recovery started (no refusal); balance after recovery %lld (acknowledged: %lld)\n",
                static_cast<long long>(b), static_cast<long long>(1000 + kDeposits));
    const std::string now = newest_segment(dir);
    if (now != seg) std::printf("  new writes go to a new segment %s\n", now.substr(now.rfind('/') + 1).c_str());
    for (const Rec& r : records(now)) {
      for (const Rec& o : before) {
        if (o.lsn == r.lsn && o.crc != r.crc) {
          std::printf("  LSN %llu reused: acknowledged record crc %08x, now crc %08x\n",
                      static_cast<unsigned long long>(r.lsn), o.crc, r.crc);
        }
      }
    }
    std::fflush(stdout);
    _exit(0);
  }
  close(err[1]);
  std::string msg;
  char b[512];
  for (ssize_t n; (n = read(err[0], b, sizeof(b))) > 0;) msg.append(b, static_cast<std::size_t>(n));
  close(err[0]);
  int st = 0;
  waitpid(pid, &st, 0);
  const std::size_t at = msg.find("snc storage: ");
  const std::string fatal = at == std::string::npos ? "" : msg.substr(at, msg.find('\n', at) - at);
  if (WIFEXITED(st)) {
    std::printf("  %s: child exited %d%s\n", label, WEXITSTATUS(st), WEXITSTATUS(st) == 0 ? " after recovery, a read and a write" : "");
  } else if (WIFSIGNALED(st) && WTERMSIG(st) == SIGABRT && !fatal.empty()) {
    std::printf("  %s: REFUSED by storage_fatal (SIGABRT): %s\n", label, fatal.c_str());
  } else {
    std::printf("  %s: child died, signal %d, no storage_fatal message (not a refusal)\n", label, WIFSIGNALED(st) ? WTERMSIG(st) : -1);
  }
}

int main() {
  register_type();
  ObjectID id;
  std::string seg;
  std::vector<Rec> recs;

  std::printf("Case 1: CRC damage in deposit 3 of %d, newest segment, later flushes intact\n", kDeposits);
  std::string dir = setup(id, seg, recs, false);
  std::printf("  deposits at LSN %llu..%llu, each its own flush\n", static_cast<unsigned long long>(recs[recs.size() - kDeposits].lsn),
              static_cast<unsigned long long>(recs.back().lsn));
  const Rec d3 = recs[recs.size() - kDeposits + 2];
  u32 bad = 0xdeadbeef;
  poke(seg, d3.off + 16, &bad, 4);
  recover(dir, id, "case 1", seg, recs);
  (void)std::system(("rm -rf " + dir).c_str());

  std::printf("Case 2: deposit 3's whole flush block zeroed, newest segment, later flushes intact\n");
  dir = setup(id, seg, recs, false);
  std::vector<u8> zero(kBlock, 0);
  poke(seg, recs[recs.size() - kDeposits + 2].off, zero.data(), kBlock);
  recover(dir, id, "case 2", seg, recs);
  (void)std::system(("rm -rf " + dir).c_str());

  std::printf("Case 3: the final acknowledged flush (deposit %d) zeroed (lost write)\n", kDeposits);
  dir = setup(id, seg, recs, false);
  poke(seg, recs.back().off, zero.data(), kBlock);
  recover(dir, id, "case 3", seg, recs);
  (void)std::system(("rm -rf " + dir).c_str());

  std::printf("Case 4: CRC damage in deposit 3, segment no longer the newest\n");
  dir = setup(id, seg, recs, true);
  poke(seg, recs[recs.size() - kDeposits + 2].off + 16, &bad, 4);
  recover(dir, id, "case 4", seg, recs);
  (void)std::system(("rm -rf " + dir).c_str());

  std::printf("Case 5 (AFR-R-23): newest superblock copy damaged\n");
  dir = setup(id, seg, recs, false);
  bool both = false;
  Superblock hi = *read_superblock(dir, &both);
  const std::string slot = dir + ((hi.generation % 2) ? "/superblock.b" : "/superblock.a");
  poke(slot, 40, &bad, 4);
  Superblock lo = *read_superblock(dir, &both);
  std::printf("  generation %llu -> %llu, next_lease %llu -> %llu, lease_hi %llu -> %llu, term %llu -> %llu\n",
              (unsigned long long)hi.generation, (unsigned long long)lo.generation, (unsigned long long)hi.next_lease,
              (unsigned long long)lo.next_lease, (unsigned long long)hi.lease_hi, (unsigned long long)lo.lease_hi,
              (unsigned long long)hi.term, (unsigned long long)lo.term);
  recover(dir, id, "case 5", seg, {});
  (void)std::system(("rm -rf " + dir).c_str());

  std::printf("Case 6 (disk state built by hand): a spare's rename lost by a crash, its first write lost\n");
  dir = setup(id, seg, recs, false);
  poke(seg, 0, zero.data(), kBlock);
  poke(seg, recs[recs.size() - kDeposits].off, zero.data(), kBlock);
  if (std::rename(seg.c_str(), spare_path(dir, 0).c_str()) != 0) std::printf("  rename failed\n");
  std::printf("  newest segment now spare.tmp: header and deposit 1 zeroed, deposits 2-%d intact\n", kDeposits);
  recover(dir, id, "case 6", seg, {});
  (void)std::system(("rm -rf " + dir).c_str());
}
