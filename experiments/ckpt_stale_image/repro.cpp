// Stale checkpoint IMAGE under the current part header (Codex Q4 on PR #628). Not part of the build:
//   g++ -std=c++20 -O1 -Iinclude -Itests experiments/ckpt_stale_image/repro.cpp <build>/libsnc_core.a \
//       <build>/libsnc_tls.a <openssl>/libssl.a <openssl>/libcrypto.a -lmimalloc -lxxhash -luring -lpthread -ldl
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <map>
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

Engine::Config config(const std::string& dir, bool init, u16 shards = 1) {
  Engine::Config c;
  c.runtime.n_shards = shards;
  c.expected_objects = 4096;
  c.data_dir = dir;
  c.init = init;
  c.wal_segment_bytes = 1u << 20;
  c.lease_blocks = snc::test::lease_blocks;
  c.lease_authority = snc::test::kLeaseAuthority;
  return c;
}

ObjectID create_account(Engine& eng, u16 shard, char tag) {
  OneResult r = one(eng, shard, [&](Completion c, void* ctx) {
    CreateArgs a{};
    a.balance_cents = 1000;
    a.created_ns = 1;
    a.email_len = 1;
    a.email[0] = tag;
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

// Withdraws the whole balance (an account must be empty), then deletes it.
void remove_account(Engine& eng, ObjectID id, i64 balance) {
  OneResult w = one(eng, 0, [&](Completion c, void* ctx) {
    AmountArgs all{balance, 0};
    execute(id, kOpWithdraw, ByteView(&all, sizeof(all)), {}, c, ctx);
  });
  CHECK_EQ(w.r.status, Status::OK);
  OneResult r = one(eng, 0, [&](Completion c, void* ctx) { remove(id, {}, c, ctx); });
  CHECK_EQ(r.r.status, Status::OK);
}

// Balance, or -1 if the object is not found.
i64 balance(Engine& eng, ObjectID id) {
  OneResult r = one(eng, 0, [&](Completion c, void* ctx) { execute(id, kOpGetBalance, {}, {}, c, ctx); });
  if (r.r.status == Status::E_NOT_FOUND) return -1;
  CHECK_EQ(r.r.status, Status::OK);
  i64 b;
  std::memcpy(&b, r.bytes.data(), sizeof(b));
  return b;
}

std::vector<u8> slurp(const std::string& path) {
  std::ifstream f(path, std::ios::binary);
  return std::vector<u8>(std::istreambuf_iterator<char>(f), {});
}

void spit(const std::string& path, const std::vector<u8>& b) {
  std::ofstream f(path, std::ios::binary | std::ios::trunc);
  f.write(reinterpret_cast<const char*>(b.data()), static_cast<std::streamsize>(b.size()));
}

// Offset and length of each IMAGE record in a part, by ObjectID.
std::map<ObjectID, std::pair<std::size_t, u32>> images(const std::vector<u8>& part) {
  std::map<ObjectID, std::pair<std::size_t, u32>> out;
  for (std::size_t off = kBlock; off < part.size();) {
    const u32 len = check_record(part.data() + off, part.size() - off);
    CHECK(len != 0);
    WalRecord r;
    std::memcpy(&r, part.data() + off, sizeof(r));
    out[r.id] = {off, len};
    off += len;
  }
  return out;
}

u64 active_ckpt(const std::string& dir) {
  bool both = false;
  return read_superblock(dir, &both)->active_ckpt;
}

// The acknowledged history each case recovers against: object -> balance (-1 = deleted, never created again).
using Acked = std::map<ObjectID, i64>;
std::map<ObjectID, char> g_name;

struct Dir {
  std::string path;
  u64 seq_a = 0, seq_b = 0;
  std::vector<std::vector<u8>> part_a;  // part s of checkpoint A, saved before checkpoint B removed it
  std::vector<u8> manifest_a;
  Acked acked;
  std::vector<ObjectID> ids;
};

// Two checkpoints A then B with acknowledged changes between them, then a clean stop.
//   kind 0: X, Y created; A; deposit X +5; B.
//   kind 1: X, Y, Z created; A; empty and delete Z, create W; B.
//   kind 2: as 0, then deposit X +7 after B (in the WAL above B's start LSN).
//   kind 3: as 1, but no W: B holds one object fewer.
//   kind 4: two shards, X on shard 0 and Y on shard 1; A; deposit X +5, Y +9; B.
Dir setup(int kind) {
  char tmpl[] = "/tmp/snc-ckstale-XXXXXX";
  Dir d;
  d.path = mkdtemp(tmpl);
  const u16 shards = kind == 4 ? 2 : 1;
  ObjectID x, y, z, w;
  {
    Engine eng(config(d.path, true, shards));
    eng.start();
    x = create_account(eng, 0, 'x');
    y = create_account(eng, kind == 4 ? 1 : 0, 'y');
    g_name[x] = 'X';
    g_name[y] = 'Y';
    d.ids = {x, y};
    d.acked = {{x, 1000}, {y, 1000}};
    if (kind == 1 || kind == 3) {
      z = create_account(eng, 0, 'z');
      g_name[z] = 'Z';
      d.ids.push_back(z);
      d.acked[z] = 1000;
    }
    d.seq_a = eng.checkpoint().seq;
    eng.stop();
  }
  for (u16 s = 0; s < shards; ++s) d.part_a.push_back(slurp(part_path(d.path, d.seq_a, s)));
  d.manifest_a = slurp(ckpt_dir(d.path, d.seq_a) + "/manifest");
  {
    Engine eng(config(d.path, false, shards));
    eng.start();
    if (kind == 0 || kind == 2 || kind == 4) {
      deposit(eng, x, 5);
      d.acked[x] = 1005;
    }
    if (kind == 4) {
      deposit(eng, y, 9);
      d.acked[y] = 1009;
    }
    if (kind == 1 || kind == 3) {
      remove_account(eng, z, 1000);
      d.acked[z] = -1;
    }
    if (kind == 1) {
      w = create_account(eng, 0, 'w');
      g_name[w] = 'W';
      d.ids.push_back(w);
      d.acked[w] = 1000;
    }
    d.seq_b = eng.checkpoint().seq;
    if (kind == 2) {
      deposit(eng, x, 7);
      d.acked[x] = 1012;
    }
    eng.stop();
  }
  CHECK_EQ(active_ckpt(d.path), d.seq_b);
  CHECK(access(ckpt_dir(d.path, d.seq_a).c_str(), F_OK) != 0);  // A is gone once B commits
  return d;
}

std::string show(i64 b) { return b < 0 ? "absent" : std::to_string(b); }

// Recovers in a child (storage_fatal aborts) and compares every object with the acknowledged history.
void recover(const Dir& d, const char* label, u16 shards = 1) {
  std::fflush(stdout);
  int pipes[2][2];
  if (pipe(pipes[0]) != 0 || pipe(pipes[1]) != 0) std::abort();
  pid_t pid = fork();
  if (pid == 0) {
    dup2(pipes[1][1], 2);
    dup2(pipes[0][1], 1);
    Engine eng(config(d.path, false, shards));
    eng.start();
    std::string got;
    int wrong = 0;
    for (ObjectID id : d.ids) {
      const i64 b = balance(eng, id), want = d.acked.at(id);
      got += std::string(" ") + g_name[id] + "=" + show(b);
      if (b != want) {
        ++wrong;
        got += std::string("(acked ") + show(want) + ")";
      }
    }
    eng.stop();
    std::printf("%s|%d|%llu\n", got.c_str(), wrong, static_cast<unsigned long long>(eng.recovery().checkpoint_seq));
    std::fflush(stdout);
    _exit(0);
  }
  close(pipes[0][1]);
  close(pipes[1][1]);
  auto drain = [](int fd) {
    std::string s;
    char b[512];
    for (ssize_t n; (n = read(fd, b, sizeof(b))) > 0;) s.append(b, static_cast<std::size_t>(n));
    close(fd);
    return s;
  };
  const std::string out = drain(pipes[0][0]), err = drain(pipes[1][0]);
  int st = 0;
  waitpid(pid, &st, 0);
  const std::size_t at = err.find("snc storage: ");
  std::string fatal = at == std::string::npos ? "" : err.substr(at, err.find('\n', at) - at);
  if (const std::size_t e = fatal.rfind(" (errno "); e != std::string::npos) fatal.resize(e);
  if (WIFEXITED(st) && WEXITSTATUS(st) == 0) {
    const std::size_t p1 = out.find('|'), p2 = out.rfind('|');
    const int wrong = std::atoi(out.substr(p1 + 1, p2 - p1 - 1).c_str());
    std::printf("  %s: STARTED from checkpoint %s;%s -> %s\n", label, out.substr(p2 + 1, out.size() - p2 - 2).c_str(),
                out.substr(0, p1).c_str(), wrong ? "SILENT WRONG STATE" : "recovers correctly");
  } else if (WIFSIGNALED(st) && WTERMSIG(st) == SIGABRT && !fatal.empty()) {
    std::printf("  %s: REFUSED (storage_fatal): %s\n", label, fatal.substr(13).c_str());
  } else {
    std::printf("  %s: child ended without a storage_fatal (status 0x%x): %s\n", label, st, err.c_str());
  }
}

void done(const Dir& d) { (void)std::system(("rm -rf " + d.path).c_str()); }

int main() {
  register_type();
  const std::string sep = "  ";

  std::printf("Case 1: B's part = B's header block + A's whole body (same objects, X's older balance)\n");
  Dir d = setup(0);
  std::string pb = part_path(d.path, d.seq_b, 0);
  std::vector<u8> b = slurp(pb), a = d.part_a[0];
  std::printf("%sA body %zu bytes, B body %zu bytes, same length: %s\n", sep.c_str(), a.size() - kBlock, b.size() - kBlock,
              a.size() == b.size() ? "yes" : "no");
  std::vector<u8> mixed(b.begin(), b.begin() + kBlock);
  mixed.insert(mixed.end(), a.begin() + kBlock, a.end());
  spit(pb, mixed);
  recover(d, "case 1");
  done(d);

  std::printf("Case 2: only X's IMAGE record in B's part replaced by X's record from A (partially stale)\n");
  d = setup(0);
  pb = part_path(d.path, d.seq_b, 0);
  b = slurp(pb);
  a = d.part_a[0];
  const ObjectID x = d.ids[0];
  auto ia = images(a)[x], ib = images(b)[x];
  CHECK_EQ(ia.second, ib.second);
  std::memcpy(b.data() + ib.first, a.data() + ia.first, ia.second);
  spit(pb, b);
  recover(d, "case 2");
  done(d);

  std::printf("Case 3: A's whole part (its own header, seq A) in place of B's part\n");
  d = setup(0);
  spit(part_path(d.path, d.seq_b, 0), d.part_a[0]);
  recover(d, "case 3");
  done(d);

  std::printf("Case 4: as case 1, but X changed again after B began (deposit +7 in the WAL above B's start)\n");
  d = setup(2);
  pb = part_path(d.path, d.seq_b, 0);
  b = slurp(pb);
  mixed.assign(b.begin(), b.begin() + kBlock);
  mixed.insert(mixed.end(), d.part_a[0].begin() + kBlock, d.part_a[0].end());
  spit(pb, mixed);
  recover(d, "case 4");
  done(d);

  std::printf("Case 5: Z deleted and W created between A and B; B's header + A's body (same object count)\n");
  d = setup(1);
  pb = part_path(d.path, d.seq_b, 0);
  b = slurp(pb);
  mixed.assign(b.begin(), b.begin() + kBlock);
  mixed.insert(mixed.end(), d.part_a[0].begin() + kBlock, d.part_a[0].end());
  spit(pb, mixed);
  recover(d, "case 5");
  done(d);

  std::printf("Case 6: Z deleted between A and B (no create); B's header + A's body (one object more)\n");
  d = setup(3);
  pb = part_path(d.path, d.seq_b, 0);
  b = slurp(pb);
  mixed.assign(b.begin(), b.begin() + kBlock);
  mixed.insert(mixed.end(), d.part_a[0].begin() + kBlock, d.part_a[0].end());
  spit(pb, mixed);
  recover(d, "case 6");
  done(d);

  std::printf("Case 7: B's body zeroed (a lost write to the new file reads as zeros)\n");
  d = setup(0);
  pb = part_path(d.path, d.seq_b, 0);
  b = slurp(pb);
  std::memset(b.data() + kBlock, 0, b.size() - kBlock);
  spit(pb, b);
  recover(d, "case 7");
  done(d);

  std::printf("Case 8: B's part cut after its first record (truncated)\n");
  d = setup(0);
  pb = part_path(d.path, d.seq_b, 0);
  b = slurp(pb);
  b.resize(kBlock + check_record(b.data() + kBlock, b.size() - kBlock));
  spit(pb, b);
  recover(d, "case 8");
  done(d);

  std::printf("Case 9: two shards; each of B's parts gets A's body of the same stream (both stale)\n");
  d = setup(4);
  for (u16 s = 0; s < 2; ++s) {
    pb = part_path(d.path, d.seq_b, s);
    b = slurp(pb);
    mixed.assign(b.begin(), b.begin() + kBlock);
    mixed.insert(mixed.end(), d.part_a[s].begin() + kBlock, d.part_a[s].end());
    spit(pb, mixed);
  }
  recover(d, "case 9", 2);
  done(d);

  std::printf("Case 10: two shards; B's part bodies swapped between streams (each under its own header)\n");
  d = setup(4);
  {
    std::vector<u8> p0 = slurp(part_path(d.path, d.seq_b, 0)), p1 = slurp(part_path(d.path, d.seq_b, 1));
    std::vector<u8> n0(p0.begin(), p0.begin() + kBlock), n1(p1.begin(), p1.begin() + kBlock);
    n0.insert(n0.end(), p1.begin() + kBlock, p1.end());
    n1.insert(n1.end(), p0.begin() + kBlock, p0.end());
    spit(part_path(d.path, d.seq_b, 0), n0);
    spit(part_path(d.path, d.seq_b, 1), n1);
  }
  recover(d, "case 10", 2);
  done(d);

  std::printf("Case 11: A's manifest and parts restored beside B's, A's manifest under B's name\n");
  d = setup(0);
  make_dirs(ckpt_dir(d.path, d.seq_a));
  spit(part_path(d.path, d.seq_a, 0), d.part_a[0]);
  spit(ckpt_dir(d.path, d.seq_a) + "/manifest", d.manifest_a);
  spit(ckpt_dir(d.path, d.seq_b) + "/manifest", d.manifest_a);
  recover(d, "case 11");
  done(d);
}
