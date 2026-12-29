// AFR-R-33 (docs/AFR_R33_DISPOSITION.md section 5): both WAL readers follow
// one atomic-group rule, recovery records what it drops, and a directory
// that dropped a group starts a new history before it writes or serves.
//
//   T1 storage: a group torn at its closing record, then a later segment.
//      scan_stream reports the hole though the stream's last record is
//      complete; read_stream_range refuses every range touching the hole
//      and agrees with scan_stream on every other range (cases 1 and 5).
//   T5 persistence: a fork is recorded once; restarts, with and without
//      writes, keep the history; a later torn group forks again.
//   T6 several holes: groups cut in two segments before one recovery: one
//      fork, covering the higher.
//   T7 property: random groups torn at every 512-byte boundary inside the
//      last flush: holes found exactly when a group is cut, no reuse of a
//      present LSN, readers agree, state from catch-up equals recovery's.
//   T9 crash window: the history is written before any new WAL segment,
//      and a crash before it forks again at the next start.
//   T10 migration: a standby directory holding data with no readable
//      history is refused; an empty one starts; a primary takes a new one.
//   T15 AFR-R-37: a well-formed history with 65536 streams (the most
//      read_history accepts) starts and keeps it; a stale entry for stream
//      65535 is cleared.
//   T16 AFR-R-38: a WAL directory entry other than s000..s255 is refused
//      (it once reached stream 65535 or a second copy of a stream).
//   T17 AFR-R-39: 32 GiB history, lease_authority and superblock files are
//      refused without being read.
//   T18: a WAL directory listing or segment read that fails (here EMFILE, a
//      dangling segment) and a stream entry that is not a directory stop
//      recovery instead of reading as empty; catch-up reports them as failed.
#include <dirent.h>
#include <fcntl.h>
#include <poll.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <csignal>
#include <unistd.h>

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <map>
#include <mutex>
#include <random>
#include <set>
#include <string>
#include <thread>
#include <vector>

#include "harness.h"
#include "snc/tls.h"
#include "snc/storage.h"
#include "snc/types/account.h"
#include "snc/wal_format.h"

using namespace snc;
using namespace snc::account;
using namespace snc::test;

namespace {

constexpr i64 kStart = 1000;
const Uuid kUuid = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};

std::string fresh_dir(const char* tag) {
  std::string t = std::string("/tmp/snc-r33-") + tag + "-XXXXXX";
  CHECK(::mkdtemp(t.data()) != nullptr);
  return t;
}

void rm_rf(const std::string& d) { CHECK_EQ(std::system(("rm -rf '" + d + "'").c_str()), 0); }

// ---- Hand-built WAL segments ----------------------------------------------------

struct Rec {
  u64 lsn;
  bool next;  // kRecGroupNext
  u32 payload;
};

struct Built {
  std::vector<u8> bytes;
  std::vector<std::size_t> offs;  // per record
  std::vector<std::size_t> ends;
  std::vector<std::size_t> flush_at;  // offset where each flush starts
};

void put_frame(std::vector<u8>& b, const Frame& f) {
  b.resize(b.size() + kFrameSize);
  encode_frame(b.data() + b.size() - kFrameSize, f);
}

// A segment: header block, then flushes, each between its frames and padded to a block.
Built build_segment(u64 first_lsn, const std::vector<std::vector<Rec>>& flushes, u16 stream = 0) {
  Built b;
  b.bytes.assign(kBlock, 0);
  FileHeader h{};
  std::memcpy(h.magic, "SNCWAL01", 8);
  h.format = kFormatVersion;
  h.stream = stream;
  h.first_lsn = first_lsn;
  std::memcpy(h.space_uuid, kUuid.data(), 16);
  h.crc32c = crc32c(&h, sizeof(h));
  std::memcpy(b.bytes.data(), &h, sizeof(h));
  for (const auto& f : flushes) {
    b.flush_at.push_back(b.bytes.size());
    const Frame frame{f.front().lsn, f.back().lsn, h.seq};
    put_frame(b.bytes, frame);
    for (const Rec& r : f) {
      std::vector<u8> payload(r.payload);
      for (u32 i = 0; i < r.payload; ++i) payload[i] = static_cast<u8>(r.lsn * 31 + i);
      ObjectID id{r.lsn % 5 + 1, 7};
      const std::size_t at = b.bytes.size();
      b.bytes.resize(at + record_size(r.payload));
      encode_record(b.bytes.data() + at, RecType::UPDATE, r.lsn, 1, id, r.lsn, 1, payload.data(), r.payload,
                    r.next ? kRecGroupNext : 0);
      b.offs.push_back(at);
      b.ends.push_back(b.bytes.size());
    }
    put_frame(b.bytes, frame);
    b.bytes.resize((b.bytes.size() + kBlock - 1) / kBlock * kBlock, 0);
  }
  return b;
}

Uuid space_of(const std::string& dir) {
  const std::optional<Superblock> sb = read_superblock(dir);
  if (!sb) return kUuid;
  Uuid u;
  std::memcpy(u.data(), sb->space_uuid, 16);
  return u;
}

void put_segment(const std::string& dir, u64 first_lsn, std::vector<u8> bytes, u16 stream = 0) {
  FileHeader h;
  std::memcpy(&h, bytes.data(), sizeof(h));
  std::memcpy(h.space_uuid, space_of(dir).data(), 16);
  h.crc32c = 0;
  h.crc32c = crc32c(&h, sizeof(h));
  std::memcpy(bytes.data(), &h, sizeof(h));
  make_dirs(stream_dir(dir, stream));
  FILE* f = std::fopen(segment_path(dir, stream, first_lsn).c_str(), "wb");
  CHECK(f != nullptr);
  CHECK_EQ(std::fwrite(bytes.data(), 1, bytes.size(), f), bytes.size());
  std::fclose(f);
}

struct Read {
  bool ok;
  std::vector<u64> lsns;
};

Read read_range(const std::string& dir, u64 from, u64 to) {
  Read r;
  r.ok = read_stream_range(dir, 0, from, to, space_of(dir), [&](const u8* rec, u32) {
    WalRecord w;
    std::memcpy(&w, rec, sizeof(w));
    r.lsns.push_back(w.lsn);
    return true;
  });
  return r;
}

std::vector<u64> scan_lsns(const std::string& dir, u64 from, StreamScan* out = nullptr) {
  std::vector<u64> l;
  StreamScan s = scan_stream(dir, 0, from, space_of(dir), [&](const WalRecord& r, const u8*) { l.push_back(r.lsn); });
  if (out) *out = s;
  return l;
}

// PO-1 on every range: a read succeeds exactly when every LSN in it is one
// scan_stream delivers, and then delivers exactly those, in order. A failed
// read delivers no record of a dropped group.
void check_agreement(const std::string& dir, const std::vector<u64>& delivered, const std::vector<u64>& holes,
                     u64 max_lsn) {
  const std::set<u64> have(delivered.begin(), delivered.end());
  for (u64 from = 1; from <= max_lsn + 1; ++from) {
    for (u64 to = from + 1; to <= max_lsn + 2; ++to) {
      bool all = true;
      std::vector<u64> want;
      for (u64 l = from; l < to; ++l) {
        if (!have.count(l)) all = false;
        want.push_back(l);
      }
      const Read r = read_range(dir, from, to);
      if (r.ok != all) std::fprintf(stderr, "range [%llu, %llu): ok %d, expected %d\n",
                                    (unsigned long long)from, (unsigned long long)to, r.ok, all);
      CHECK_EQ(r.ok, all);
      if (r.ok) CHECK(r.lsns == want);
      for (u64 l : r.lsns) CHECK(std::find(holes.begin(), holes.end(), l) == holes.end());
    }
  }
}

void t1_storage() {
  const std::string dir = fresh_dir("t1");
  // Segment 1: [1], [2 3]; then a flush [4 5 6] whose closing record 6 is
  // torn (zero from its start to the block's end). Recovery's next LSN is 6;
  // segment 6 holds the later records 6 and 7.
  Built a = build_segment(1, {{{1, false, 40}, {2, true, 300}, {3, false, 40}},
                              {{4, true, 200}, {5, true, 900}, {6, false, 600}}});
  std::fill(a.bytes.begin() + static_cast<long>(a.offs[5]),
            a.bytes.begin() + static_cast<long>((a.offs[5] / kBlock + 1) * kBlock), 0);
  put_segment(dir, 1, a.bytes);
  put_segment(dir, 6, build_segment(6, {{{6, false, 80}}, {{7, false, 80}}}).bytes);

  StreamScan s;
  const std::vector<u64> got = scan_lsns(dir, 1, &s);
  CHECK((got == std::vector<u64>{1, 2, 3, 6, 7}));
  CHECK((s.holes == std::vector<u64>{4, 5}));  // though LSN 7, the last, is complete
  CHECK_EQ(s.last_lsn, 7u);
  const u64 h = 4;
  CHECK(!read_range(dir, 1, 8).ok);
  CHECK(!read_range(dir, h, 8).ok);
  CHECK(!read_range(dir, h + 1, 8).ok);
  CHECK(!read_range(dir, 2, h + 1).ok);
  CHECK(!read_range(dir, h - 1, h + 1).ok);  // the tail-CRC read of a standby at next_lsn 5
  CHECK(read_range(dir, 1, h).ok);
  CHECK(read_range(dir, 6, 8).ok);
  check_agreement(dir, got, s.holes, 7);
  rm_rf(dir);
  std::printf("T1 storage: holes {4,5} below complete LSN 7; every range touching them refused\n");
}

// Records' state: id -> (version, payload crc), the version rule applied.
using State = std::map<std::pair<u64, u64>, std::pair<u64, u32>>;
void apply(State& st, const WalRecord& r, const u8* payload) {
  auto& cur = st[{r.id.hi, r.id.lo}];
  if (r.version > cur.first) cur = {r.version, crc32c(payload, r.payload_len)};
}

void t7_property() {
  const std::string dir = fresh_dir("t7");
  std::mt19937_64 rng(33);
  u64 cases = 0, cut = 0;
  for (int round = 0; round < 40; ++round) {
    std::vector<std::vector<Rec>> flushes;
    u64 lsn = 1;
    const int n_flush = 1 + static_cast<int>(rng() % 4);
    for (int f = 0; f < n_flush; ++f) {
      std::vector<Rec> fl;
      const int groups = 1 + static_cast<int>(rng() % 4);
      for (int g = 0; g < groups; ++g) {
        const int len = 1 + static_cast<int>(rng() % 3);
        for (int i = 0; i < len; ++i) fl.push_back({lsn++, i + 1 < len, static_cast<u32>(rng() % 700)});
      }
      flushes.push_back(fl);
    }
    const Built b = build_segment(1, flushes);
    const bool later = rng() % 2;
    for (std::size_t at = b.flush_at.back() + 512; at < b.bytes.size(); at += 512) {
      std::vector<u8> torn = b.bytes;
      std::fill(torn.begin() + static_cast<long>(at), torn.end(), 0);
      rm_rf(dir);
      CHECK_EQ(::mkdir(dir.c_str(), 0755), 0);
      put_segment(dir, 1, torn);
      // The model: records wholly before the tear survive; the last group is
      // cut if its last surviving record says another follows.
      std::vector<std::size_t> kept;
      for (std::size_t i = 0; i < b.offs.size(); ++i) {
        if (b.ends[i] <= at) kept.push_back(i);
      }
      std::vector<u64> want_holes;
      std::vector<u64> all_recs;
      for (const auto& f : flushes)
        for (const Rec& r : f) all_recs.push_back(r.lsn);
      auto rec = [&](std::size_t i) {
        u64 k = 0;
        for (const auto& f : flushes)
          for (const Rec& r : f)
            if (k++ == i) return r;
        return Rec{};
      };
      for (std::size_t j = kept.size(); j-- > 0;) {
        const Rec r = rec(kept[j]);
        if (j + 1 == kept.size() && !r.next) break;
        if (j + 1 < kept.size() && !r.next) break;
        want_holes.insert(want_holes.begin(), r.lsn);
      }
      const u64 last_kept = kept.empty() ? 0 : rec(kept.back()).lsn;
      u64 max_lsn = last_kept;
      if (later) {
        put_segment(dir, last_kept + 1, build_segment(last_kept + 1, {{{last_kept + 1, false, 64}}}).bytes);
        max_lsn = last_kept + 1;
      }
      StreamScan s;
      State from_scan, from_read;
      std::vector<u64> got;
      s = scan_stream(dir, 0, 1, space_of(dir), [&](const WalRecord& r, const u8* p) {
        got.push_back(r.lsn);
        apply(from_scan, r, p);
      });
      CHECK(s.holes == want_holes);                                  // PO-3
      CHECK_EQ(s.last_lsn, max_lsn);                                 // PO-2: next_lsn above every LSN present
      check_agreement(dir, got, s.holes, max_lsn);                   // PO-1
      // Catch-up from LSN 1 up to the first hole (or the end) rebuilds
      // what recovery built from the same records, and ends on a group's
      // closing record (PO-8).
      const u64 stop = want_holes.empty() ? max_lsn + 1 : want_holes.front();
      WalRecord last{};
      CHECK(read_stream_range(dir, 0, 1, stop, space_of(dir), [&](const u8* p, u32) {
        std::memcpy(&last, p, sizeof(last));
        apply(from_read, last, p + sizeof(WalRecord));
        return true;
      }));
      if (stop > 1) CHECK(!(last.flags & kRecGroupNext));
      if (!want_holes.empty() && later) {
        const Read r = read_range(dir, max_lsn, max_lsn + 1);
        CHECK(r.ok);
        std::vector<u8> one;
        read_stream_range(dir, 0, max_lsn, max_lsn + 1, space_of(dir), [&](const u8* p, u32) {
          WalRecord w;
          std::memcpy(&w, p, sizeof(w));
          apply(from_read, w, p + sizeof(WalRecord));
          return true;
        });
      }
      CHECK(from_scan == from_read);
      ++cases;
      if (!want_holes.empty()) ++cut;
    }
  }
  rm_rf(dir);
  std::printf("T7 property: %llu torn streams (%llu with a cut group); readers agree on every range\n",
              (unsigned long long)cases, (unsigned long long)cut);
  CHECK(cut > 0 && cut < cases);
}

// ---- Engine level -----------------------------------------------------------------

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

std::vector<ObjectID> make_accounts(Engine& eng, u32 n) {
  std::vector<ObjectID> ids;
  for (u32 i = 0; i < n; ++i) {
    OneResult r = one(eng, 0, [&](Completion c, void* ctx) {
      CreateArgs a{};
      a.balance_cents = kStart;
      a.created_ns = 1;
      a.email_len = 1;
      a.email[0] = 'e';
      a.name_len = 1;
      a.name[0] = 'n';
      create(kTypeId, ByteView(&a, sizeof(a)), {}, c, ctx);
    });
    if (r.r.status != Status::OK) std::fprintf(stderr, "create: %s\n", status_name(r.r.status));
    CHECK_EQ(r.r.status, Status::OK);
    ids.push_back(r.r.id);
  }
  return ids;
}

void transfers(Engine& eng, const std::vector<ObjectID>& ids, u32 n, u32 seed) {
  std::mt19937_64 rng(seed);
  for (u32 i = 0; i < n; ++i) {
    const ObjectID from = ids[rng() % ids.size()];
    ObjectID to;
    do to = ids[rng() % ids.size()];
    while (to == from);
    OneResult r = one(eng, 0, [&](Completion c, void* ctx) {
      TransferArgs t{to, 1, 7};
      execute(from, kOpTransfer, ByteView(&t, sizeof(t)), {}, c, ctx);
    });
    CHECK(r.r.status == Status::OK || r.r.status == Status::E_APP);
  }
}

// Money is conserved and no transfer is half applied.
void conserved(Engine& eng, u32 n) {
  CHECK(eng.wait_emits());
  i64 total = 0;
  u64 entries = 0;
  eng.for_each_object(0, [&](const ObjectHeader& h) {
    if (h.type_id != kTypeId) return;
    const auto* a = reinterpret_cast<const AccountV1*>(h.payload());
    total += a->balance_cents;
    entries += a->n_out + a->n_in;
  });
  CHECK_EQ(total, kStart * static_cast<i64>(n));
  CHECK_EQ(entries, 0u);
}

// Tears the closing record of the last atomic group in this segment.
// Returns the LSN of the group's first record.
u64 tear_last_group(const std::string& path) {
  std::vector<u8> b;
  {
    FILE* f = std::fopen(path.c_str(), "rb");
    CHECK(f != nullptr);
    b.resize(8u << 20);
    b.resize(std::fread(b.data(), 1, b.size(), f));
    std::fclose(f);
  }
  std::size_t off = kBlock, close_at = 0;
  u64 first = 0, open = 0;
  while (off + sizeof(WalRecord) <= b.size()) {
    const u32 len = check_record(b.data() + off, b.size() - off);
    Frame fr;
    if (len == 0 && check_frame(b.data() + off, b.size() - off, &fr) != 0) {
      off += kFrameSize;
      continue;
    }
    if (len == 0) {
      if (off % kBlock == 0) break;
      off = (off / kBlock + 1) * kBlock;
      continue;
    }
    WalRecord r;
    std::memcpy(&r, b.data() + off, sizeof(r));
    if (r.flags & kRecGroupNext) {
      if (open == 0) open = r.lsn;
    } else if (open != 0) {
      first = open;
      close_at = off;
      open = 0;
    } else {
      open = 0;
    }
    off += len;
  }
  CHECK(close_at != 0);
  FILE* f = std::fopen(path.c_str(), "r+b");
  const u32 bad = 0xdeadbeef;
  std::fseek(f, static_cast<long>(close_at), SEEK_SET);
  CHECK_EQ(std::fwrite(&bad, 4, 1, f), 1u);
  std::fclose(f);
  return first;
}

History history_of(const std::string& dir) {
  History h;
  CHECK(read_history(dir, h) == HistoryRead::OK);
  return h;
}

void t5_t6_persistence() {
  const std::string dir = fresh_dir("t5");
  constexpr u32 kN = 50;
  std::vector<ObjectID> ids;
  {
    Engine eng(config(dir, true));
    eng.start();
    ids = make_accounts(eng, kN);
    transfers(eng, ids, 300, 1);
    eng.stop();
  }
  const History h0 = history_of(dir);
  // T6: two groups cut before any recovery ran (as an older binary would
  // leave them): the last transfer's, and one more in a later segment.
  std::vector<u64> segs = list_segments(dir, 0);
  const u64 low = tear_last_group(segment_path(dir, 0, segs.back()));
  const u64 high = low + 1;
  put_segment(dir, high, build_segment(high, {{{high, true, 64}}}).bytes);
  {
    Engine eng(config(dir, false));
    eng.start();
    conserved(eng, kN);
    eng.stop();
  }
  const History h1 = history_of(dir);
  CHECK(h1.id != h0.id);
  CHECK_EQ(h1.forked_through.size(), 1u);
  CHECK_EQ(h1.forked_through[0], high);  // one fork covers both
  // T5: restarts with and without writes keep it.
  for (int i = 0; i < 2; ++i) {
    Engine eng(config(dir, false));
    eng.start();
    if (i == 1) transfers(eng, ids, 200, 2);
    conserved(eng, kN);
    eng.stop();
    const History h = history_of(dir);
    CHECK(h.id == h1.id && h.forked_through == h1.forked_through);
  }
  // A later torn group forks again.
  segs = list_segments(dir, 0);
  const u64 later = tear_last_group(segment_path(dir, 0, segs.back()));
  CHECK(later > high);
  {
    Engine eng(config(dir, false));
    eng.start();
    conserved(eng, kN);
    eng.stop();
  }
  const History h2 = history_of(dir);
  CHECK(h2.id != h1.id && h2.id != h0.id);
  CHECK_EQ(h2.forked_through[0], later);
  rm_rf(dir);
  std::printf("T5/T6: two holes, one fork through LSN %llu; restarts keep it; a later hole forks again\n",
              (unsigned long long)high);
}

// Runs fn in a child; returns its exit status and stderr.
std::pair<int, std::string> in_child(const std::string& dir, const std::function<void()>& fn) {
  std::fflush(stdout);
  const std::string err = dir + ".stderr";
  const pid_t pid = ::fork();
  CHECK(pid >= 0);
  if (pid == 0) {
    const int efd = ::open(err.c_str(), O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (efd < 0 || ::dup2(efd, 2) < 0) std::_Exit(3);
    ::alarm(120);
    fn();
    std::_Exit(0);
  }
  int ws = 0;
  CHECK_EQ(::waitpid(pid, &ws, 0), pid);
  std::string text;
  if (FILE* f = std::fopen(err.c_str(), "r")) {
    char buf[4096];
    std::size_t k;
    while ((k = std::fread(buf, 1, sizeof(buf), f)) > 0) text.append(buf, k);
    std::fclose(f);
  }
  ::unlink(err.c_str());
  return {WIFEXITED(ws) ? WEXITSTATUS(ws) : 128 + WTERMSIG(ws), text};
}

std::vector<u64> g_segs_before;
std::string g_dir;

void t9_crash_window() {
  const std::string dir = fresh_dir("t9");
  std::vector<ObjectID> ids;
  {
    Engine eng(config(dir, true));
    eng.start();
    ids = make_accounts(eng, 10);
    transfers(eng, ids, 50, 3);
    eng.stop();
  }
  const History h0 = history_of(dir);
  tear_last_group(segment_path(dir, 0, list_segments(dir, 0).back()));
  g_segs_before = list_segments(dir, 0);
  g_dir = dir;
  auto [code, err] = in_child(dir, [&] {
    g_debug_write_history = [] {
      // Nothing written yet: no new WAL segment (no record, no ack, no link).
      std::_Exit(list_segments(g_dir, 0) == g_segs_before ? 9 : 8);
    };
    Engine eng(config(dir, false));
    eng.start();
    std::_Exit(7);
  });
  if (code != 9) std::fprintf(stderr, "child exit %d: %s\n", code, err.c_str());
  CHECK_EQ(code, 9);
  CHECK(history_of(dir).id == h0.id);  // the crash left the old history
  {
    Engine eng(config(dir, false));
    eng.start();
    conserved(eng, 10);
    eng.stop();
  }
  CHECK(history_of(dir).id != h0.id);  // the next start forked
  rm_rf(dir);
  std::printf("T9: history written before any WAL segment; a crash before it forks at the next start\n");
}

// A crash after the fork's history write but before its checkpoint: the
// next start does not fork again, yet must still checkpoint above the hole.
void t14_crash_before_fork_checkpoint() {
  const std::string dir = fresh_dir("t14");
  {
    Engine eng(config(dir, true));
    eng.start();
    const std::vector<ObjectID> ids = make_accounts(eng, 10);
    eng.checkpoint();
    transfers(eng, ids, 50, 4);
    eng.stop();
  }
  const u64 hole = tear_last_group(segment_path(dir, 0, list_segments(dir, 0).back()));
  History h = history_of(dir);
  h.id = random_uuid();
  h.forked_through = {hole};
  write_history(dir, h);
  auto ckpt_start = [&] {
    const std::optional<Superblock> sb = read_superblock(dir);
    CHECK(sb.has_value());
    const std::optional<Manifest> m = read_manifest(dir, sb->active_ckpt);
    CHECK(m.has_value());
    return m->start_lsn[0];
  };
  CHECK(ckpt_start() <= hole);
  {
    Engine eng(config(dir, false));
    eng.start();
    conserved(eng, 10);
    eng.stop();
  }
  CHECK(history_of(dir).id == h.id);
  CHECK(ckpt_start() > hole);
  rm_rf(dir);
  std::printf("T14: a crash between the fork and its checkpoint: the next start checkpoints above LSN %llu\n",
              (unsigned long long)hole);
}

void t10_migration() {
  const std::string dir = fresh_dir("t10");
  {
    Engine eng(config(dir, true));
    eng.start();
    make_accounts(eng, 5);
    eng.stop();
  }
  const History h0 = history_of(dir);
  auto standby = [&](const std::string& d) {
    Engine::Config c = config(d, true);
    c.standby = true;
    c.init_uuid = space_of(d);
    c.replica_port = 0;
    return c;
  };
  auto start_standby = [&](const std::string& d) {
    return in_child(d, [&] {
      try {
        Engine eng(standby(d));
        eng.start();
        eng.stop();
      } catch (const std::exception& e) {
        std::fprintf(stderr, "refused: %s\n", e.what());
        std::_Exit(1);
      }
    });
  };
  // Written by an older binary: no history file.
  CHECK_EQ(::unlink((dir + "/history").c_str()), 0);
  auto [c1, e1] = start_standby(dir);
  CHECK_EQ(c1, 1);
  CHECK(e1.find("no history file") != std::string::npos && e1.find("Reseed") != std::string::npos);
  // Damaged.
  write_history(dir, h0);
  {
    FILE* f = std::fopen((dir + "/history").c_str(), "r+b");
    std::fseek(f, 9, SEEK_SET);
    const int byte = std::fgetc(f);
    std::fseek(f, 9, SEEK_SET);
    std::fputc(byte ^ 0xFF, f);
    std::fclose(f);
  }
  auto [c2, e2] = start_standby(dir);
  CHECK_EQ(c2, 1);
  CHECK(e2.find("damaged history file") != std::string::npos);
  // Empty: starts, and has no history until its primary's.
  const std::string empty = fresh_dir("t10e");
  auto [c3, e3] = start_standby(empty);
  if (c3 != 0) std::fprintf(stderr, "%s\n", e3.c_str());
  CHECK_EQ(c3, 0);
  History none;
  CHECK(read_history(empty, none) == HistoryRead::MISSING);
  auto [c4, e4] = start_standby(empty);  // restarted before it met a primary: still empty
  CHECK_EQ(c4, 0);
  // No object left and the WAL that held them reclaimed: not empty.
  const std::string gone = fresh_dir("t10g");
  {
    Engine eng(config(gone, true));
    eng.start();
    for (const ObjectID& id : make_accounts(eng, 3)) {
      AmountArgs all{kStart, 3};
      CHECK_EQ(one(eng, 0, [&](Completion c, void* ctx) {
                 execute(id, kOpWithdraw, ByteView(&all, sizeof(all)), {}, c, ctx);
               }).r.status,
               Status::OK);
      CHECK_EQ(one(eng, 0, [&](Completion c, void* ctx) { remove(id, {}, c, ctx); }).r.status, Status::OK);
    }
    eng.stop();
  }
  {
    Engine eng(config(gone, false));
    eng.start();
    eng.checkpoint();
    eng.stop();
  }
  CHECK(!list_segments(gone, 0).empty() && list_segments(gone, 0).front() > 1);
  CHECK_EQ(::unlink((gone + "/history").c_str()), 0);
  auto [c5, e5] = start_standby(gone);
  CHECK_EQ(c5, 1);
  CHECK(e5.find("no history file") != std::string::npos);
  rm_rf(gone);
  // A new space never keeps a history file it finds.
  const std::string reused = fresh_dir("t10r");
  make_dirs(reused);
  write_history(reused, h0);
  {
    Engine eng(config(reused, true));
    eng.start();
    eng.stop();
  }
  CHECK(history_of(reused).id != h0.id);
  rm_rf(reused);
  // A primary without one takes a new history. (dir was last a standby's:
  // one that met a primary naming its lease authority, L1-E.)
  CHECK_EQ(::unlink((dir + "/history").c_str()), 0);
  write_lease_authority(dir, snc::test::kLeaseAuthority);
  {
    Engine eng(config(dir, false));
    eng.start();
    eng.stop();
  }
  CHECK(history_of(dir).id != h0.id);
  rm_rf(dir);
  rm_rf(empty);
  std::printf("T10: standby with data and no (or a damaged) history refused; empty one starts\n");
}

}  // namespace

// A stream removed by a shard-count change and added back restarts at LSN 1:
// a hole there forks again, whatever the old stream's forks covered.
void t6b_regrown_stream() {
  const std::string dir = fresh_dir("t6b");
  auto cfg = [&](u16 n, bool init) {
    Engine::Config c = config(dir, init);
    c.runtime.n_shards = n;
    return c;
  };
  auto run = [&](u16 n, bool init) {
    Engine eng(cfg(n, init));
    eng.start();
    eng.stop();
  };
  auto cut_group_at_1 = [&] {
    const std::vector<u64> segs = list_segments(dir, 1);
    CHECK(!segs.empty());
    for (u64 seg : segs) CHECK_EQ(::unlink(segment_path(dir, 1, seg).c_str()), 0);
    put_segment(dir, 1, build_segment(1, {{{1, true, 64}}}, 1).bytes, 1);
  };
  run(2, true);
  cut_group_at_1();
  run(2, false);
  const History h1 = history_of(dir);
  CHECK(h1.forked_through.size() == 2 && h1.forked_through[1] == 1);
  run(1, false);
  run(2, false);
  const History h2 = history_of(dir);
  CHECK(h2.id != h1.id);  // a changed shard count is a new history itself
  CHECK_EQ(h2.forked_through[1], 0u);
  run(2, false);
  CHECK(history_of(dir).id == h2.id);
  cut_group_at_1();
  run(2, false);
  CHECK(history_of(dir).id != h2.id);
  rm_rf(dir);
  std::printf("T6b: a stream added back after a shard-count change forks again at LSN 1\n");
}

// Catch-up endpoints (Codex re-review): read_stream_range delivers part of a
// group for a range cut inside it, so the WAL never flushes inside a group.
void t13_group_endpoints() {
  const std::string dir = fresh_dir("t13");
  put_segment(dir, 1, build_segment(1, {{{1, false, 40}, {2, true, 300}, {3, false, 40}}}).bytes);
  CHECK((read_range(dir, 3, 4).lsns == std::vector<u64>{3}));
  CHECK((read_range(dir, 1, 3).lsns == std::vector<u64>{1, 2}));
  rm_rf(dir);

  const std::string wdir = fresh_dir("t13w");
  WalConfig wc;
  wc.data_dir = wdir;
  wc.uuid = kUuid;
  wc.segment_bytes = 1u << 20;
  wc.sync = false;
  wc.direct = false;
  const u8 payload[16] = {};
  auto [code, err] = in_child(wdir, [&] {
    WalStream w(wc, 0, 1);
    w.append(RecType::UPDATE, 300, ObjectID{1, 1}, 1, 1, payload, sizeof(payload), kRecGroupNext);
    w.poll(sri_now_ns(), /*force=*/true);
  });
  CHECK(code != 0);
  CHECK(err.find("flush inside an atomic group (LSN 1 continues)") != std::string::npos);
  rm_rf(wdir);
  const Built raw = build_segment(1, {{{1, true, 40}, {2, false, 40}}});
  auto [code1, err1] = in_child(wdir, [&] {
    WalStream w(wc, 0, 1);
    CHECK(w.append_raw(raw.bytes.data() + raw.offs[0]));  // as a standby installs it
    w.poll(sri_now_ns(), /*force=*/true);
  });
  CHECK(code1 != 0);
  CHECK(err1.find("flush inside an atomic group (LSN 1 continues)") != std::string::npos);
  rm_rf(wdir);

  const std::string wdir2 = fresh_dir("t13w2");
  wc.data_dir = wdir2;
  auto [code2, err2] = in_child(wdir2, [&] {
    WalStream w(wc, 0, 1);
    w.on_flush = [](void*, const u8*, u32, u64 first, u64 last) {
      std::fprintf(stderr, "chunk %llu-%llu\n", (unsigned long long)first, (unsigned long long)last);
      std::_Exit(0);  // no runtime here to write it
    };
    w.append(RecType::UPDATE, 300, ObjectID{1, 1}, 1, 1, payload, sizeof(payload), kRecGroupNext);
    w.append(RecType::UPDATE, 300, ObjectID{1, 2}, 1, 1, payload, sizeof(payload));
    w.poll(sri_now_ns(), /*force=*/true);
    std::_Exit(4);
  });
  CHECK_EQ(code2, 0);
  CHECK(err2 == "chunk 1-2\n");
  rm_rf(wdir2);
  std::printf("T13: a range cut inside a group delivers part of it; the WAL refuses to flush inside one\n");
}

void t15_most_streams() {
  const std::string dir = fresh_dir("t15");
  {
    Engine eng(config(dir, true));
    eng.start();
    make_accounts(eng, 1);
    eng.stop();
  }
  History h = history_of(dir);
  h.forked_through.assign(65536, 0);
  h.forked_through[65535] = 5;  // no such stream: restarts at LSN 1
  write_history(dir, h);
  auto [code, err] = in_child(dir, [&] {
    ::alarm(20);
    Engine eng(config(dir, false));
    eng.start();
    eng.stop();
  });
  if (code != 0) std::fprintf(stderr, "exit %d: %s\n", code, err.c_str());
  CHECK_EQ(code, 0);
  const History after = history_of(dir);
  CHECK(after.id == h.id && after.forked_through.size() == 65536 && after.forked_through[65535] == 0);
  rm_rf(dir);
  std::printf("T15: a history with 65536 streams starts and is kept\n");
}

void t16_damaged_stream_names() {
  const std::string dir = fresh_dir("t16");
  auto start = [&](u16 n, bool init) {
    Engine::Config c = config(dir, init);
    c.runtime.n_shards = n;
    Engine eng(c);
    eng.start();
    eng.stop();
  };
  start(1, true);
  const u64 gen = read_superblock(dir)->generation;
  const History h0 = history_of(dir);
  for (const char* name : {"s-01", "s+00", "s1-0", "s 01", "s0x1", "sabc", "s256", "s999", "s0000", "spare"}) {
    const std::string path = dir + "/wal/" + name;
    CHECK_EQ(::mkdir(path.c_str(), 0755), 0);
    auto [code, err] = in_child(dir, [&] {
      ::alarm(20);
      start(2, false);
    });
    CHECK(code != 0);
    CHECK(err.find(std::string("unknown entry in WAL directory: ") + name) != std::string::npos);
    CHECK(read_superblock(dir)->generation == gen && history_of(dir).id == h0.id);
    CHECK_EQ(::rmdir(path.c_str()), 0);
  }
  CHECK_EQ(::mkdir((dir + "/wal/s255").c_str(), 0755), 0);
  start(2, false);
  rm_rf(dir);
  std::printf("T16: a WAL directory with a noncanonical stream name is refused before any write\n");
}

void t17_oversized_metadata() {
  const std::string dir = fresh_dir("t17");
  {
    Engine eng(config(dir, true));
    eng.start();
    make_accounts(eng, 1);
    eng.stop();
  }
  const std::string sb_new = dir + "/superblock.a";
  write_lease_authority(dir, 7);
  for (const std::string& f : {dir + "/history", dir + "/lease_authority", sb_new}) {
    CHECK_EQ(::truncate(f.c_str(), 32ll << 30), 0);
  }
  auto [code, err] = in_child(dir, [&] {
    unsigned long pages = 0;  // headroom of 1 GiB over what the child already maps
    FILE* f = std::fopen("/proc/self/statm", "r");
    CHECK(f != nullptr && std::fscanf(f, "%lu", &pages) == 1);
    std::fclose(f);
    const rlim_t cap = pages * static_cast<rlim_t>(::sysconf(_SC_PAGESIZE)) + (1ull << 30);
    const rlimit as{cap, cap};
    CHECK_EQ(::setrlimit(RLIMIT_AS, &as), 0);
    History h;
    CHECK(read_history(dir, h) == HistoryRead::DAMAGED);
    u64 a = 0;
    CHECK(read_lease_authority(dir, a) == AuthorityRead::DAMAGED);
    try {
      (void)read_superblock(dir);
      CHECK(false);
    } catch (const std::runtime_error& e) {
      CHECK(std::string(e.what()).find("superblock.a is missing or has the wrong size") != std::string::npos);
    }
  });
  if (code != 0) std::fprintf(stderr, "exit %d: %s\n", code, err.c_str());
  CHECK_EQ(code, 0);
  rm_rf(dir);
  std::printf("T17: oversized history, lease_authority and superblock files are refused unread\n");
}

void t18_unreadable_wal_dirs() {
  const std::string dir = fresh_dir("t18");
  put_segment(dir, 1, build_segment(1, {{{1, false, 64}}}).bytes);
  CHECK(scan_lsns(dir, 1) == std::vector<u64>{1});
  auto [code, err] = in_child(dir, [&] {
    const rlimit nofile{0, 0};
    CHECK_EQ(::setrlimit(RLIMIT_NOFILE, &nofile), 0);
    list_segments(dir, 0);
  });
  CHECK(code != 0);
  CHECK(err.find("cannot list " + stream_dir(dir, 0)) != std::string::npos);
  auto [code2, err2] = in_child(dir, [&] {
    std::FILE* f = std::fopen((dir + "/wal/s001").c_str(), "w");
    CHECK(f != nullptr);
    std::fclose(f);
    list_streams(dir);
  });
  CHECK(code2 != 0);
  CHECK(err2.find("not a directory in WAL directory: s001") != std::string::npos);
  CHECK(list_segments(dir, 7).empty());
  auto [code3, err3] = in_child(dir, [&] {
    const rlimit nofile{0, 0};
    CHECK_EQ(::setrlimit(RLIMIT_NOFILE, &nofile), 0);
    bool failed = false;
    CHECK(list_segments(dir, 0, &failed).empty() && failed);
    CHECK(!read_stream_range(dir, 0, 1, 2, kUuid, [](const u8*, u32) { return true; }));
  });
  CHECK_EQ(code3, 0);
  CHECK_EQ(::symlink("/nonexistent", segment_path(dir, 0, 2).c_str()), 0);
  auto [code4, err4] = in_child(dir, [&] { scan_lsns(dir, 2); });
  CHECK(code4 != 0);
  CHECK(err4.find("cannot read WAL segment " + segment_path(dir, 0, 2)) != std::string::npos);
  rm_rf(dir);
  std::printf("T18: an unlistable stream, an unreadable segment or a non-directory stream stops recovery\n");
}

void t19_damaged_segment_names() {
  const std::string dir = fresh_dir("t19");
  put_segment(dir, 1, build_segment(1, {{{1, false, 64}}}).bytes);
  put_segment(dir, 3, build_segment(3, {{{3, false, 64}}}).bytes);
  for (const char* name : {"+000000000000003.wal", " 000000000000003.wal", "0x00000000000003.wal",
                           "000000000000000G.wal", "000000000000000A.wal", "-000000000000001.wal",
                           "000000000000003.wal", "00000000000000003.wal", "0000000000000003.WAL",
                           "0000000000000003.wal.bak", "segment"}) {
    const std::string path = stream_dir(dir, 0) + "/" + name;
    std::FILE* f = std::fopen(path.c_str(), "w");
    CHECK(f != nullptr);
    std::fclose(f);
    auto [code, err] = in_child(dir, [&] { scan_lsns(dir, 1); });
    CHECK(code != 0);
    CHECK(err.find("unknown entry in WAL stream directory " + stream_dir(dir, 0) + ": " + name) != std::string::npos);
    auto [code2, err2] = in_child(dir, [&] {
      bool failed = false;
      CHECK(list_segments(dir, 0, &failed).empty() && failed);
    });
    CHECK_EQ(code2, 0);
    CHECK_EQ(::unlink(path.c_str()), 0);
  }
  std::FILE* f = std::fopen((stream_dir(dir, 0) + "/spare.tmp").c_str(), "w");
  CHECK(f != nullptr);
  std::fclose(f);
  CHECK(list_segments(dir, 0) == (std::vector<u64>{1, 3}));
  rm_rf(dir);
  std::printf("T19: a stream directory entry that is not a canonical segment name is refused\n");
}

// A noncanonical name that parses to a live segment's LSN made checkpoint
// reclamation delete that segment while it still held records after the
// checkpoint.
void t20_alias_reclaim() {
  const std::string dir = fresh_dir("t20");
  auto [code, err] = in_child(dir, [&] {
    Engine eng(config(dir, true));
    eng.start();
    make_accounts(eng, 8000);
    const std::vector<u64> segs = list_segments(dir, 0);
    CHECK(segs.size() >= 2);
    const std::string alias = stream_dir(dir, 0) + "/+" + segment_path(dir, 0, segs.back()).substr(stream_dir(dir, 0).size() + 2);
    std::FILE* f = std::fopen(alias.c_str(), "w");
    CHECK(f != nullptr);
    std::fclose(f);
    eng.checkpoint();
    CHECK_EQ(::unlink(alias.c_str()), 0);
    make_accounts(eng, 500);
    std::_Exit(0);
  });
  CHECK_EQ(std::system(("rm -f '" + stream_dir(dir, 0) + "'/+*").c_str()), 0);
  auto [code2, err2] = in_child(dir, [&] {
    Engine eng(config(dir, false));
    eng.start();
    u64 n = 0;
    eng.for_each_object(0, [&](const ObjectHeader& h) { n += h.type_id == kTypeId; });
    CHECK_EQ(n, 8000u);
    eng.stop();
  });
  if (code2 != 0) std::fprintf(stderr, "restart exit %d: %s\n", code2, err2.c_str());
  CHECK(code != 0);
  CHECK(err.find("unknown entry in WAL stream directory") != std::string::npos);
  CHECK_EQ(code2, 0);
  rm_rf(dir);
  std::printf("T20: a segment alias stops the checkpoint before it deletes a segment it still needs\n");
}

// T21 (#387): a catch-up read cancelled inside a segment larger than one
// read stops at the next 1 MiB read, before the segment's records are walked.
void t21_cancel_in_read() {
  const std::string dir = fresh_dir("t21");
  std::vector<Rec> recs;
  for (u64 l = 1; l <= 4096; ++l) recs.push_back({l, false, 1000});
  const Built b = build_segment(1, {recs});
  CHECK(b.bytes.size() > (3u << 20));
  put_segment(dir, 1, b.bytes);
  CHECK(read_range(dir, 1, 4097).lsns.size() == 4096);
  int stops = 0;
  u64 delivered = 0;
  const bool ok = read_stream_range(dir, 0, 1, 4097, space_of(dir), [&](const u8*, u32) {
    ++delivered;
    return true;
  }, [&] { return ++stops >= 2; });
  CHECK(!ok);
  CHECK_EQ(stops, 2);
  CHECK_EQ(delivered, 0u);
  std::printf("T21 cancel in read: %zu-byte segment, stopped after the first 1 MiB read\n", b.bytes.size());
  rm_rf(dir);
}

// A stray file under the canonical name of the next LSN made reclaim delete
// the active segment; with few later writes the empty stray then passed as a
// crash-created newest segment, and the writes were lost without an error.
void t22_canonical_stray_reclaim() {
  const std::string dir = fresh_dir("t22");
  auto [code, err] = in_child(dir, [&] {
    Engine eng(config(dir, true));
    eng.start();
    make_accounts(eng, 8000);
    const std::vector<u64> segs = list_segments(dir, 0);
    CHECK(segs.size() >= 2);
    std::FILE* f = std::fopen(segment_path(dir, 0, segs.back() + 1).c_str(), "w");
    CHECK(f != nullptr);
    std::fclose(f);
    eng.checkpoint();
    make_accounts(eng, 50);
    std::_Exit(0);
  });
  if (code != 0) std::fprintf(stderr, "child exit %d: %s\n", code, err.c_str());
  CHECK_EQ(code, 0);
  auto [code2, err2] = in_child(dir, [&] {
    Engine eng(config(dir, false));
    eng.start();
    u64 n = 0;
    eng.for_each_object(0, [&](const ObjectHeader& h) { n += h.type_id == kTypeId; });
    if (n != 8050) std::fprintf(stderr, "recovered %llu of 8050 accounts\n", (unsigned long long)n);
    CHECK_EQ(n, 8050u);
    eng.stop();
  });
  if (code2 != 0) std::fprintf(stderr, "restart exit %d: %s\n", code2, err2.c_str());
  CHECK_EQ(code2, 0);
  rm_rf(dir);
  std::printf("T22: a stray file under a segment name does not get the active segment reclaimed\n");
}

// A stray below the checkpoint must not make recovery read a covered segment
// and then stop on a gap (AFR-R-48 adversarial QA).
void t23_stray_below_checkpoint() {
  const std::string dir = fresh_dir("t23");
  put_segment(dir, 1, build_segment(1, {{{1, false, 64}}}).bytes);
  std::FILE* f = std::fopen(segment_path(dir, 0, 2).c_str(), "w");
  CHECK(f != nullptr);
  std::fclose(f);
  put_segment(dir, 3, build_segment(3, {{{3, false, 64}, {4, false, 64}}}).bytes);
  put_segment(dir, 5, build_segment(5, {{{5, false, 64}}}).bytes);
  CHECK(scan_lsns(dir, 5) == std::vector<u64>{5});
  auto [code, err] = in_child(dir, [&] { scan_lsns(dir, 1); });
  CHECK(code != 0);
  CHECK(err.find("bad WAL segment header: " + segment_path(dir, 0, 2)) != std::string::npos);
  rm_rf(dir);
  std::printf("T23: a stray below the checkpoint is skipped with the segments it lies among\n");
}

// ---- AFR-D-02 slice 1: HeaderFirst and spare recovery (B.4) ----------------------

u64 count_accounts(const std::string& dir, u16 shards = 1) {
  auto [code, err] = in_child(dir, [&] {
    Engine::Config c = config(dir, false);
    c.runtime.n_shards = shards;
    Engine eng(c);
    eng.start();
    unsigned long long k = 0;
    for (u16 s = 0; s < shards; ++s) eng.for_each_object(s, [&](const ObjectHeader& h) { k += h.type_id == kTypeId; });
    eng.stop();
    std::fprintf(stderr, "accounts %llu\n", k);
  });
  const std::size_t at = err.rfind("accounts ");
  if (code != 0 || at == std::string::npos) std::fprintf(stderr, "restart exit %d: %s\n", code, err.c_str());
  CHECK_EQ(code, 0);
  return std::strtoull(err.c_str() + at + 9, nullptr, 10);
}

// Acknowledged creates across several rollovers through spares, then a crash.
std::string rolled_dir(const char* tag, u32 accounts, u16 shards = 1) {
  const std::string dir = fresh_dir(tag);
  auto [code, err] = in_child(dir, [&] {
    Engine::Config c = config(dir, true);
    c.runtime.n_shards = shards;
    Engine eng(c);
    eng.start();
    make_accounts(eng, accounts);
    CHECK(eng.stats(0).wal.spares_used >= 1);
    std::_Exit(0);
  });
  if (code != 0) std::fprintf(stderr, "exit %d: %s\n", code, err.c_str());
  CHECK_EQ(code, 0);
  return dir;
}

std::vector<u8> file_bytes(const std::string& path) {
  std::vector<u8> b;
  std::FILE* f = std::fopen(path.c_str(), "rb");
  CHECK(f != nullptr);
  u8 buf[65536];
  std::size_t k;
  while ((k = std::fread(buf, 1, sizeof(buf), f)) > 0) b.insert(b.end(), buf, buf + k);
  std::fclose(f);
  return b;
}

void put_file(const std::string& path, const std::vector<u8>& b) {
  std::FILE* f = std::fopen(path.c_str(), "wb");
  CHECK(f != nullptr);
  CHECK_EQ(std::fwrite(b.data(), 1, b.size(), f), b.size());
  std::fclose(f);
}

// T24: a rename lost after the header and records landed (one fault): the
// spare is adopted by its header and every acknowledged create comes back.
void t24_lost_rename_adopted() {
  const std::string dir = rolled_dir("t24", 6000);
  const std::vector<u64> segs = list_segments(dir, 0);
  CHECK(segs.size() >= 2);
  CHECK_EQ(::rename(segment_path(dir, 0, segs.back()).c_str(), spare_path(dir, 0).c_str()), 0);
  CHECK_EQ(count_accounts(dir), 6000u);
  CHECK(list_segments(dir, 0).back() >= segs.back());
  rm_rf(dir);
  std::printf("T24: a spare whose rename was lost is adopted by its header; 6000 of 6000 creates back\n");
}

// T25: refusals of B.4. Each leaves every file as it was.
void t25_spare_refusals() {
  const std::string dir = rolled_dir("t25", 6000);
  const std::vector<u64> segs = list_segments(dir, 0);
  const std::string newest = segment_path(dir, 0, segs.back());
  const std::vector<u8> seg = file_bytes(newest);
  auto refuses = [&](const char* what) {
    auto [code, err] = in_child(dir, [&] {
      Engine eng(config(dir, false));
      eng.start();
    });
    if (err.find(what) == std::string::npos) std::fprintf(stderr, "exit %d: %s\n", code, err.c_str());
    CHECK_EQ(code, 128 + SIGABRT);
    CHECK(err.find(std::string("snc storage: ") + what) != std::string::npos);
    CHECK(list_segments(dir, 0) == segs);
    CHECK(file_bytes(newest) == seg);
  };
  // A spare taken for a name that exists: a lost unlink or a misdirected write.
  put_file(spare_path(dir, 0), seg);
  refuses("WAL spare names an existing segment: ");
  CHECK(file_bytes(spare_path(dir, 0)) == seg);
  // Records behind a zero header.
  std::vector<u8> b = seg;
  std::fill(b.begin(), b.begin() + kBlock, 0);
  put_file(spare_path(dir, 0), b);
  refuses("WAL spare holds data but no valid header: ");
  CHECK(file_bytes(spare_path(dir, 0)) == b);
  // One record longer than a block, and a valid record behind a zero first
  // data block (Codex, #572): each is data behind no header.
  std::vector<u8> payload(4096, 7);
  const ObjectID id{1, 7};
  b.assign(1u << 20, 0);
  encode_record(b.data() + kBlock, RecType::CREATE, 1, 1, id, 1, 1, payload.data(), 4096, 0);
  CHECK(check_record(b.data() + kBlock, b.size() - kBlock) > kBlock);
  put_file(spare_path(dir, 0), b);
  refuses("WAL spare holds data but no valid header: ");
  CHECK(file_bytes(spare_path(dir, 0)) == b);
  b.assign(1u << 20, 0);
  encode_record(b.data() + 2 * kBlock, RecType::CREATE, 1, 1, id, 1, 1, payload.data(), 8, 0);
  CHECK(check_record(b.data() + 2 * kBlock, b.size() - 2 * kBlock) != 0);
  put_file(spare_path(dir, 0), b);
  refuses("WAL spare holds data but no valid header: ");
  CHECK(file_bytes(spare_path(dir, 0)) == b);
  // One stray byte past the scanner's first MiB (Duet, #572).
  b.assign(4u << 20, 0);
  b[(3u << 20) + 123] = 1;
  put_file(spare_path(dir, 0), b);
  refuses("WAL spare holds data but no valid header: ");
  CHECK(file_bytes(spare_path(dir, 0)) == b);
  // A valid header for another stream.
  b = seg;
  FileHeader h{};
  std::memcpy(&h, b.data(), sizeof(h));
  h.stream = 1;
  h.crc32c = 0;
  h.crc32c = crc32c(&h, sizeof(h));
  std::memcpy(b.data(), &h, sizeof(h));
  put_file(spare_path(dir, 0), b);
  refuses("WAL spare has a header for another stream, space or format: ");
  CHECK_EQ(::unlink(spare_path(dir, 0).c_str()), 0);
  CHECK_EQ(count_accounts(dir), 6000u);
  rm_rf(dir);
  std::printf("T25: a spare naming an existing segment, records behind no header, another stream's header: refused, files untouched\n");
}

// T26: every stream's spare is judged before any is adopted, so a refusal
// in one stream leaves a taken spare in another under its spare name.
void t26_classify_before_adopt() {
  const std::string dir = rolled_dir("t26", 6000, 2);
  const std::vector<u64> segs = list_segments(dir, 0);
  CHECK(list_streams(dir).size() == 2);
  CHECK_EQ(::rename(segment_path(dir, 0, segs.back()).c_str(), spare_path(dir, 0).c_str()), 0);
  std::vector<u8> b = file_bytes(spare_path(dir, 0));
  std::fill(b.begin(), b.begin() + kBlock, 0);
  put_file(spare_path(dir, 1), b);
  auto [code, err] = in_child(dir, [&] {
    Engine::Config c = config(dir, false);
    c.runtime.n_shards = 2;
    Engine eng(c);
    eng.start();
  });
  CHECK_EQ(code, 128 + SIGABRT);
  CHECK(err.find("snc storage: WAL spare holds data but no valid header: " + spare_path(dir, 1)) != std::string::npos);
  CHECK(::access(spare_path(dir, 0).c_str(), F_OK) == 0);
  CHECK(::access(segment_path(dir, 0, segs.back()).c_str(), F_OK) != 0);
  // Both spares valid, stream 1's naming a segment that exists (Codex,
  // #572): refused before stream 0's is renamed.
  const std::vector<u64> segs1 = list_segments(dir, 1);
  const std::vector<u8> spare0 = file_bytes(spare_path(dir, 0));
  const std::vector<u8> seg1 = file_bytes(segment_path(dir, 1, segs1.back()));
  put_file(spare_path(dir, 1), seg1);
  auto [code2, err2] = in_child(dir, [&] {
    Engine::Config c = config(dir, false);
    c.runtime.n_shards = 2;
    Engine eng(c);
    eng.start();
  });
  CHECK_EQ(code2, 128 + SIGABRT);
  CHECK(err2.find("snc storage: WAL spare names an existing segment: " + segment_path(dir, 1, segs1.back())) !=
        std::string::npos);
  CHECK(list_segments(dir, 0) == std::vector<u64>(segs.begin(), segs.end() - 1));
  CHECK(list_segments(dir, 1) == segs1);
  CHECK(file_bytes(spare_path(dir, 0)) == spare0);
  CHECK(file_bytes(spare_path(dir, 1)) == seg1);
  CHECK(file_bytes(segment_path(dir, 1, segs1.back())) == seg1);
  CHECK_EQ(::unlink(spare_path(dir, 1).c_str()), 0);
  CHECK_EQ(count_accounts(dir, 2), 6000u);
  rm_rf(dir);
  std::printf("T26: a refusal in stream 1 (data behind no header, or a name that exists) leaves stream 0's taken spare unadopted\n");
}

// T27: spares that were never taken (all zero, or a header torn by a crash
// during the take, with no records) start normally.
void t27_untaken_spares() {
  const std::string dir = rolled_dir("t27", 3000);
  std::vector<u8> b(1u << 20, 0);
  put_file(spare_path(dir, 0), b);
  CHECK_EQ(count_accounts(dir), 3000u);
  for (std::size_t i = 0; i < 512; ++i) b[i] = static_cast<u8>(i * 37 + 1);
  put_file(spare_path(dir, 0), b);
  CHECK_EQ(count_accounts(dir), 3000u);
  rm_rf(dir);
  std::printf("T27: an all-zero spare and one with a torn header and no records start normally\n");
}

// ---- AFR-D-02 slice 2: flush frames and the end-of-log rule -----------------------

struct Flush {
  std::size_t at;   // opening frame, block-aligned
  std::size_t end;  // after the closing frame
  Frame f;
};

std::vector<Flush> flushes_of(const std::vector<u8>& b) {
  std::vector<Flush> out;
  std::size_t off = kBlock;
  while (off + kFrameSize <= b.size()) {
    Frame f;
    if (check_frame(b.data() + off, b.size() - off, &f) == 0) break;
    std::size_t at = off + kFrameSize;
    while (u32 len = check_record(b.data() + at, b.size() - at)) at += len;
    Frame c;
    CHECK(check_frame(b.data() + at, b.size() - at, &c) != 0 && c.first_lsn == f.first_lsn && c.last_lsn == f.last_lsn);
    out.push_back({off, at + kFrameSize, f});
    off = (at + kFrameSize + kBlock - 1) / kBlock * kBlock;
  }
  return out;
}

std::string one_segment_dir(const char* tag, u32 accounts) {
  const std::string dir = fresh_dir(tag);
  auto [code, err] = in_child(dir, [&] {
    Engine eng(config(dir, true));
    eng.start();
    make_accounts(eng, accounts);
    std::_Exit(0);
  });
  CHECK_EQ(code, 0);
  return dir;
}

void refuses_missing(const std::string& dir, u64 lsn) {
  auto [code, err] = in_child(dir, [&] {
    Engine eng(config(dir, false));
    eng.start();
  });
  const std::string want = "snc storage: acknowledged WAL records missing from LSN " + std::to_string(lsn) + " ";
  if (err.find(want) == std::string::npos) std::fprintf(stderr, "exit %d: %s\n", code, err.c_str());
  CHECK_EQ(code, 128 + SIGABRT);
  CHECK(err.find(want) != std::string::npos);
}

// T28: damage to a middle flush, by CRC or by zeroing its whole block, and a
// fault running from inside one flush into the opening of the newest: later
// frames prove the records were acknowledged, so recovery refuses and
// changes nothing.
void t28_middle_damage_refused() {
  const std::string dir = one_segment_dir("t28", 20);
  const std::string seg = segment_path(dir, 0, list_segments(dir, 0).back());
  const std::vector<u8> orig = file_bytes(seg);
  const std::vector<Flush> fl = flushes_of(orig);
  CHECK(fl.size() >= 20);
  const Flush& m = fl[fl.size() / 2];
  std::vector<u8> b = orig;
  b[m.at + kFrameSize + sizeof(WalRecord) + 3] ^= 1;
  put_file(seg, b);
  refuses_missing(dir, m.f.first_lsn);
  CHECK(file_bytes(seg) == b);
  b = orig;
  std::fill(b.begin() + m.at, b.begin() + m.at + kBlock, 0);
  put_file(seg, b);
  refuses_missing(dir, m.f.first_lsn);
  // Only the newest flush's closing frame is left to see this one.
  const Flush& p = fl[fl.size() - 2];
  const Flush& n = fl.back();
  b = orig;
  std::fill(b.begin() + p.at + kFrameSize + 8, b.begin() + n.at + kFrameSize + 8, 0);
  put_file(seg, b);
  refuses_missing(dir, p.f.first_lsn);
  // The walk reads the zeroed rest of one flush as padding and steps over the
  // newest flush's opening frame before stopping at its torn record; that
  // frame, the only one left past the end, still refuses (Codex, #577).
  b = orig;
  std::fill(b.begin() + p.at + kFrameSize, b.begin() + n.at, 0);
  b[n.at + kFrameSize + 9] ^= 1;
  std::fill(b.begin() + n.end - kFrameSize, b.begin() + n.end, 0);
  put_file(seg, b);
  refuses_missing(dir, p.f.first_lsn);
  put_file(seg, orig);
  CHECK_EQ(count_accounts(dir), 20u);
  rm_rf(dir);
  std::printf("T28: CRC damage, a zeroed middle flush and a fault across two flushes refuse; nothing changed\n");
}

// T29: later frames from another segment (another nonce), or frames whose
// flush starts at or below the end (the flush in flight at a crash), do not
// refuse: that tail is torn, as before.
void t29_frames_that_do_not_refuse() {
  const std::string dir = one_segment_dir("t29", 20);
  const std::string seg = segment_path(dir, 0, list_segments(dir, 0).back());
  const std::vector<u8> orig = file_bytes(seg);
  const std::vector<Flush> fl = flushes_of(orig);
  const Flush& m = fl[fl.size() / 2];
  std::vector<u8> b = orig;
  std::fill(b.begin() + m.at, b.begin() + m.at + kBlock, 0);
  for (std::size_t i = fl.size() / 2 + 1; i < fl.size(); ++i) {
    for (std::size_t at : {fl[i].at, fl[i].end - kFrameSize}) {
      Frame f = fl[i].f;
      ++f.nonce;
      encode_frame(b.data() + at, f);
    }
  }
  put_file(seg, b);
  CHECK_EQ(count_accounts(dir), 20u - (fl.size() - fl.size() / 2));
  rm_rf(dir);
  // The newest flush torn after its opening frame: its frames start at e.
  const std::string dir2 = one_segment_dir("t29b", 20);
  const std::string seg2 = segment_path(dir2, 0, list_segments(dir2, 0).back());
  b = file_bytes(seg2);
  b[flushes_of(b).back().at + kFrameSize + 9] ^= 1;
  put_file(seg2, b);
  CHECK_EQ(count_accounts(dir2), 19u);
  rm_rf(dir2);
  std::printf("T29: frames of another nonce, and the newest flush torn after its frame, are a torn tail\n");
}

// T30, the stated residual (5.3, U-a/U-b): damage inside the newest
// acknowledged flush, or a lost newest flush, leaves no later frame, so one
// copy cannot tell it from a crash. Recorded here so a change to it is seen.
void t30_newest_flush_residual() {
  const std::string dir = one_segment_dir("t30", 20);
  const std::string seg = segment_path(dir, 0, list_segments(dir, 0).back());
  std::vector<u8> b = file_bytes(seg);
  const Flush last = flushes_of(b).back();
  std::fill(b.begin() + last.at, b.begin() + last.at + kBlock, 0);
  put_file(seg, b);
  CHECK_EQ(count_accounts(dir), 19u);
  rm_rf(dir);
  std::printf("T30: a lost newest flush is still accepted on one copy (residual U-b, design 5.3)\n");
}

// T31 (R-32): a format-1 superblock copy or WAL segment, valid in every
// other respect, refuses the start by name instead of reading as absent.
void t31_old_format_refused() {
  const std::string dir = one_segment_dir("t31", 5);
  const std::string seg = segment_path(dir, 0, list_segments(dir, 0).back());
  std::vector<u8> b = file_bytes(seg);
  const std::vector<u8> orig = b;
  FileHeader h{};
  std::memcpy(&h, b.data(), sizeof(h));
  h.format = 1;
  h.crc32c = 0;
  h.crc32c = crc32c(&h, sizeof(h));
  std::memcpy(b.data(), &h, sizeof(h));
  put_file(seg, b);
  auto [code, err] = in_child(dir, [&] {
    Engine eng(config(dir, false));
    eng.start();
  });
  CHECK_EQ(code, 128 + SIGABRT);
  CHECK(err.find("snc storage: WAL segment has format 1, this build reads only 3: " + seg) != std::string::npos);
  put_file(seg, orig);
  for (const char* name : {"/superblock.a", "/superblock.b"}) {
    const std::string path = dir + name;
    if (::access(path.c_str(), F_OK) != 0) continue;
    const std::vector<u8> keep = file_bytes(path);
    std::vector<u8> sb(keep.begin(), keep.begin() + kBlock);  // a format-1 file: one 4 KiB copy
    const u16 one = 1;
    std::memcpy(sb.data() + offsetof(Superblock, format), &one, 2);
    std::memset(sb.data() + offsetof(Superblock, crc32c), 0, 4);
    const u32 crc = crc32c(sb.data(), kBlock);
    std::memcpy(sb.data() + offsetof(Superblock, crc32c), &crc, 4);
    put_file(path, sb);
    auto [c2, e2] = in_child(dir, [&] {
      Engine eng(config(dir, false));
      eng.start();
    });
    CHECK(c2 != 0);
    CHECK(e2.find("superblock copy " + path + " has format 1; this build reads only format 3") != std::string::npos);
    put_file(path, keep);
  }
  CHECK_EQ(count_accounts(dir), 5u);
  rm_rf(dir);
  std::printf("T31: a format-1 WAL segment or superblock copy refuses the start by name\n");
}

// T32: the rule in a segment taken from a spare (its nonce came with the
// take, not with open_segment).
void t32_rule_in_spare_segment() {
  const std::string dir = rolled_dir("t32", 6000);
  const std::vector<u64> segs = list_segments(dir, 0);
  CHECK(segs.size() >= 2);
  const std::string seg = segment_path(dir, 0, segs.back());
  std::vector<u8> b = file_bytes(seg);
  const std::vector<Flush> fl = flushes_of(b);
  CHECK(fl.size() >= 3);
  const Flush& m = fl[fl.size() / 2];
  b[m.at + kFrameSize + sizeof(WalRecord) + 3] ^= 1;
  put_file(seg, b);
  refuses_missing(dir, m.f.first_lsn);
  rm_rf(dir);
  std::printf("T32: damage in a middle flush of a segment taken from a spare refuses\n");
}

// T33: no refusal where nothing acknowledged is missing: a fresh directory
// torn in its first flush (its frames start at the segment's first LSN); a
// frame whose last LSN is below its first; and under wal_sync=none, where
// flushes reach the device in any order (design 5.2 step 6).
void t33_no_false_refusal() {
  const std::string dir = one_segment_dir("t33", 1);
  const std::string seg = segment_path(dir, 0, list_segments(dir, 0).back());
  std::vector<u8> b = file_bytes(seg);
  const std::vector<Flush> fl = flushes_of(b);
  CHECK_EQ(fl.size(), 1u);
  b[fl[0].at + kFrameSize + 9] ^= 1;
  put_file(seg, b);
  CHECK_EQ(count_accounts(dir), 0u);
  rm_rf(dir);

  const std::string d2 = one_segment_dir("t33b", 20);
  const std::string s2 = segment_path(d2, 0, list_segments(d2, 0).back());
  b = file_bytes(s2);
  const std::vector<Flush> f2 = flushes_of(b);
  const Flush& m = f2[f2.size() / 2];
  std::fill(b.begin() + m.at, b.begin() + m.at + kBlock, 0);
  for (std::size_t i = f2.size() / 2 + 1; i < f2.size(); ++i) {
    for (std::size_t at : {f2[i].at, f2[i].end - kFrameSize}) {
      Frame f = f2[i].f;
      f.last_lsn = f.first_lsn - 1;
      encode_frame(b.data() + at, f);
    }
  }
  put_file(s2, b);
  CHECK_EQ(count_accounts(d2), 20u - (f2.size() - f2.size() / 2));
  rm_rf(d2);

  const std::string d3 = one_segment_dir("t33c", 20);
  const std::string s3 = segment_path(d3, 0, list_segments(d3, 0).back());
  b = file_bytes(s3);
  const std::vector<Flush> f3 = flushes_of(b);
  const Flush& m3 = f3[f3.size() / 2];
  std::fill(b.begin() + m3.at, b.begin() + m3.at + kBlock, 0);
  put_file(s3, b);
  auto [code, err] = in_child(d3, [&] {
    Engine::Config c = config(d3, false);
    c.wal_sync = false;
    Engine eng(c);
    eng.start();
    eng.stop();
  });
  if (code != 0) std::fprintf(stderr, "exit %d: %s\n", code, err.c_str());
  CHECK_EQ(code, 0);
  rm_rf(d3);
  std::printf("T33: a torn first flush, a frame with last below first, and wal_sync=none do not refuse\n");
}

// ---- AFR-D-02 slice 3: the four-slot superblock (D02-4) ---------------------------

// Linked with --wrap=fsync and --wrap=fdatasync: while g_sync_dir is set, each
// sync of that directory or a file in it is recorded by name, in order.
std::string g_sync_dir;
std::vector<std::string> g_syncs;
std::mutex g_syncs_mu;  // shard and preparer threads sync WAL files beside the starting thread

void record_sync(const char* kind, int fd) {
  if (g_sync_dir.empty()) return;
  char path[4096];
  const ssize_t n = ::readlink(("/proc/self/fd/" + std::to_string(fd)).c_str(), path, sizeof(path) - 1);
  if (n <= 0) return;
  const std::string p(path, static_cast<std::size_t>(n));
  std::lock_guard<std::mutex> g(g_syncs_mu);
  if (p == g_sync_dir) g_syncs.push_back(std::string(kind) + " dir");
  if (p.rfind(g_sync_dir + "/", 0) == 0) g_syncs.push_back(std::string(kind) + " " + p.substr(g_sync_dir.size() + 1));
}

extern "C" int __real_fsync(int);
extern "C" int __real_fdatasync(int);
extern "C" int __wrap_fsync(int fd) {
  record_sync("fsync", fd);
  return __real_fsync(fd);
}
extern "C" int __wrap_fdatasync(int fd) {
  record_sync("fdatasync", fd);
  return __real_fdatasync(fd);
}

u64 slot_generation(const std::vector<u8>& f, int k) {
  Superblock sb;
  std::memcpy(&sb, f.data() + k * kSbSpacing, sizeof(sb));
  return sb.generation;
}

void sb_refused(const std::string& dir, const char* want) {
  auto [code, err] = in_child(dir, [&] {
    Engine eng(config(dir, false));
    eng.start();
  });
  if (code == 0 || err.find(want) == std::string::npos) std::fprintf(stderr, "exit %d: %s\n", code, err.c_str());
  CHECK(code != 0);
  CHECK(err.find(want) != std::string::npos);
}

// T34: layout, and one write of the largest size misdirected anywhere into a
// superblock file destroys at most one slot: the start keeps every create.
void t34_misdirected_largest_write() {
  const std::string dir = fresh_dir("t34");
  {
    Engine eng(config(dir, true));
    eng.start();
    make_accounts(eng, 5);
    eng.stop();
  }
  const u64 g = read_superblock(dir)->generation;
  bool all = false;
  CHECK(read_superblock(dir, &all).has_value() && all);
  for (const char* name : {"/superblock.a", "/superblock.b"}) {
    const std::vector<u8> f = file_bytes(dir + name);
    CHECK_EQ(f.size(), kSbFileBytes);
    CHECK_EQ(slot_generation(f, static_cast<int>(g % 2)), g);
    CHECK_EQ(slot_generation(f, static_cast<int>((g + 1) % 2)), g - 1);
  }
  const std::vector<u8> keep = file_bytes(dir + "/superblock.a");
  constexpr u64 kFault = 4ull << 20;  // the Linux default ceiling on one device command
  // From the start of each slot, and from the last block of each slot: the
  // write runs on toward the next slot.
  for (const u64 at : {u64{0}, u64{kSbSlot - kBlock}, kSbSpacing, kSbSpacing + kSbSlot - kBlock,
                       kSbSpacing - kFault + kBlock}) {
    std::vector<u8> f = keep;
    std::memset(f.data() + at, 0x6b, std::min<u64>(kFault, kSbFileBytes - at));
    put_file(dir + "/superblock.a", f);
    const SuperblockRead r = read_superblock_slots(dir);
    CHECK(!r.slot[0][0].empty() || !r.slot[0][1].empty());
    CHECK_EQ(r.sb->generation, g);
  }
  put_file(dir + "/superblock.a", keep);
  CHECK_EQ(count_accounts(dir), 5u);
  rm_rf(dir);
  std::printf("T34: four slots in two files; a misdirected 4 MiB write touches at most one\n");
}

// T35: a crash between the two files of a write (generation g+1 in one file
// only): recovery copies g+1 into the other file before its own write, so
// g+1 keeps two copies (design rule 4).
void t35_one_copy_restored_first() {
  const std::string dir = fresh_dir("t35");
  {
    Engine eng(config(dir, true));
    eng.start();
    make_accounts(eng, 3);
    eng.stop();
  }
  Superblock next = *read_superblock(dir);
  const u64 g1 = ++next.generation;
  const int k = static_cast<int>(g1 % 2);
  const std::vector<u8> b_before = file_bytes(dir + "/superblock.b");
  write_superblock(dir, next);
  put_file(dir + "/superblock.b", b_before);  // the write to b never landed
  bool all = false;
  CHECK_EQ(read_superblock(dir, &all)->generation, g1);
  CHECK(all);
  CHECK_EQ(count_accounts(dir), 3u);
  for (const char* name : {"/superblock.a", "/superblock.b"}) {
    CHECK_EQ(slot_generation(file_bytes(dir + name), k), g1);
  }
  rm_rf(dir);
  std::printf("T35: a generation in one file only is copied to the other before the next write\n");
}

// T36: refusals. Two copies of one generation that differ; a missing file
// once a copy exists. A crash in init before any copy (files of any size, no
// valid slot) is not damage: init runs again.
void t36_refusals_and_init() {
  const std::string dir = fresh_dir("t36");
  {
    Engine eng(config(dir, true));
    eng.start();
    eng.stop();
  }
  const u64 g = read_superblock(dir)->generation;
  const std::vector<u8> keep = file_bytes(dir + "/superblock.b");
  std::vector<u8> f = keep;
  const u64 at = (g % 2) * kSbSpacing;
  f[at + 300] ^= 1;
  const u32 zero = 0;
  std::memcpy(f.data() + at + offsetof(Superblock, crc32c), &zero, 4);
  const u32 crc = crc32c(f.data() + at, kSbSlot);
  std::memcpy(f.data() + at + offsetof(Superblock, crc32c), &crc, 4);
  put_file(dir + "/superblock.b", f);
  sb_refused(dir, "with different contents");
  put_file(dir + "/superblock.b", keep);
  CHECK_EQ(::unlink((dir + "/superblock.b").c_str()), 0);
  sb_refused(dir, "superblock.b is missing or has the wrong size");
  put_file(dir + "/superblock.b", keep);
  // Both files cut to end at slot 1: every slot is still valid, so this is
  // damage, not an unfinished init, and nothing is rewritten.
  const std::vector<u8> a_keep = file_bytes(dir + "/superblock.a");
  for (const char* name : {"/superblock.a", "/superblock.b"}) {
    CHECK_EQ(::truncate((dir + name).c_str(), static_cast<off_t>(kSbSpacing + kSbSlot)), 0);
  }
  sb_refused(dir, "is missing or has the wrong size");
  CHECK(file_bytes(dir + "/superblock.a") == std::vector<u8>(a_keep.begin(), a_keep.begin() + kSbSpacing + kSbSlot));
  CHECK(file_bytes(dir + "/superblock.b") == std::vector<u8>(keep.begin(), keep.begin() + kSbSpacing + kSbSlot));
  // A format-2 build before this slice wrote one 4 KiB copy per file. Not an
  // init cut short: it refuses by name.
  for (const char* name : {"/superblock.a", "/superblock.b"}) {
    std::vector<u8> one(keep.begin() + at, keep.begin() + at + kBlock);
    std::memset(one.data() + offsetof(Superblock, crc32c), 0, 4);
    const u32 c1 = crc32c(one.data(), kBlock);
    std::memcpy(one.data() + offsetof(Superblock, crc32c), &c1, 4);
    put_file(dir + name, one);
  }
  sb_refused(dir, "has the one-copy layout of a format-2 build before the four-slot superblock");
  rm_rf(dir);

  const std::string fresh = fresh_dir("t36i");
  put_file(fresh + "/superblock.a", {});
  put_file(fresh + "/superblock.b", std::vector<u8>(kSbFileBytes, 0));
  {
    Engine eng(config(fresh, true));
    eng.start();
    make_accounts(eng, 2);
    eng.stop();
  }
  bool all = false;
  CHECK(read_superblock(fresh, &all).has_value() && all);
  CHECK_EQ(count_accounts(fresh), 2u);
  rm_rf(fresh);

  // Init died after sizing both files but before syncing them: both already
  // have full size. The retry still syncs both files and then the directory
  // before it writes the first copy.
  const std::string sized = fresh_dir("t36s");
  for (const char* name : {"/superblock.a", "/superblock.b"}) {
    put_file(sized + name, std::vector<u8>(kSbFileBytes, 0));
  }
  char real[4096];
  CHECK(::realpath(sized.c_str(), real) != nullptr);
  g_sync_dir = real;
  g_syncs.clear();
  {
    Engine eng(config(sized, true));
    eng.start();
    eng.stop();
  }
  g_sync_dir.clear();
  const auto first = [&](const std::string& what) {
    return std::find(g_syncs.begin(), g_syncs.end(), what) - g_syncs.begin();
  };
  const auto copy = std::min(first("fdatasync superblock.a"), first("fdatasync superblock.b"));
  CHECK(copy < static_cast<long>(g_syncs.size()));
  const auto files = std::max(first("fsync superblock.a"), first("fsync superblock.b"));
  CHECK(files < copy);
  CHECK(std::find(g_syncs.begin() + files, g_syncs.begin() + copy, "fsync dir") != g_syncs.begin() + copy);
  rm_rf(sized);
  std::printf("T36: differing copies of one generation, a missing file, files cut short with valid slots and the interim one-copy layout refuse; a cut-short init reruns and syncs both files and the directory first\n");
}

// T37: once the node runs, either superblock file missing or of the wrong
// size is damage, as at start (design rule 3). The write stops the node and
// leaves both files as found instead of re-creating the file.
void t37_runtime_write_refuses_damaged_file() {
  const std::string dir = fresh_dir("t37");
  {
    Engine eng(config(dir, true));
    eng.start();
    eng.stop();
  }
  Superblock next = *read_superblock(dir);
  ++next.generation;
  for (const char* name : {"superblock.a", "superblock.b"}) {
    const std::string p = dir + "/" + name;
    const std::string other = dir + (name[11] == 'a' ? "/superblock.b" : "/superblock.a");
    const std::vector<u8> keep = file_bytes(p);
    const std::vector<u8> other_keep = file_bytes(other);
    std::vector<u8> grown = keep;
    grown.resize(kSbFileBytes + kBlock, 0);
    for (const auto& damaged : {std::vector<u8>(keep.begin(), keep.begin() + kSbSpacing + kSbSlot), grown,
                                std::vector<u8>()}) {
      const bool missing = damaged.empty();
      if (missing) {
        CHECK_EQ(::unlink(p.c_str()), 0);
      } else {
        put_file(p, damaged);
      }
      auto [code, err] = in_child(dir, [&] { write_superblock(dir, next); });
      if (code == 0) std::fprintf(stderr, "T37: write with a damaged %s exited 0\n", name);
      CHECK_EQ(code, 128 + SIGABRT);
      CHECK(err.find(std::string(name) + " is missing or has the wrong size") != std::string::npos);
      CHECK(file_bytes(other) == other_keep);
      if (missing) {
        CHECK(::access(p.c_str(), F_OK) != 0);
      } else {
        CHECK(file_bytes(p) == damaged);
      }
    }
    put_file(p, keep);
  }
  write_superblock(dir, next);
  CHECK_EQ(read_superblock(dir)->generation, next.generation);
  rm_rf(dir);
  std::printf("T37: a missing, short or long superblock file stops the runtime write, files untouched\n");
}

// T38: a seed makes the directory a space only after everything it fetched is
// synced: checkpoint files, history and lease_authority first, then both
// superblock files and the directory, then the first copy.
// True once the child wrote its ready byte; false if it exited first or not
// within 30 s, and then the child is killed and reaped.
bool wait_ready(int fd, pid_t child) {
  pollfd p{fd, POLLIN, 0};
  char r;
  if (::poll(&p, 1, 30000) == 1 && ::read(fd, &r, 1) == 1) return true;
  ::kill(child, SIGKILL);
  ::waitpid(child, nullptr, 0);
  return false;
}

void t38_seed_order() {
  {
    int early[2];
    CHECK(::pipe(early) == 0);
    const pid_t gone = ::fork();
    CHECK(gone >= 0);
    if (gone == 0) std::_Exit(1);
    ::close(early[1]);
    CHECK(!wait_ready(early[0], gone));
    ::close(early[0]);
  }
  const std::string pd = fresh_dir("t38p");
  {
    Engine eng(config(pd, true));
    eng.start();
    make_accounts(eng, 3);
    eng.stop();
  }
  const u16 base = free_ports(20000, 30000, 2);
  int ready[2];
  CHECK(::pipe(ready) == 0);
  std::fflush(stdout);
  const pid_t primary = fork_child();
  if (primary == 0) {
    ::close(ready[0]);
    Engine::Config c = config(pd, false);
    c.replica_host = "127.0.0.1";
    c.replica_port = base;
    c.replica_sync = false;
    c.seed_port = static_cast<u16>(base + 1);
    Engine p(c);
    p.start();
    (void)!::write(ready[1], "r", 1);
    for (;;) ::pause();
  }
  ::close(ready[1]);
  const bool up = wait_ready(ready[0], primary);
  ::close(ready[0]);
  if (!up) std::fprintf(stderr, "T38: the primary exited or hung before it was ready\n");
  CHECK(up);
  const std::string sd = fresh_dir("t38s");
  char real[4096];
  CHECK(::realpath(sd.c_str(), real) != nullptr);
  Engine::Config c = config(sd, false);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.init_uuid = space_of(pd);
  c.replica_port = base;
  c.seed_from = "127.0.0.1:" + std::to_string(base + 1);
  g_sync_dir = real;
  g_syncs.clear();
  {
    Engine s(c);
    s.start();
    s.stop();
  }
  g_sync_dir.clear();
  ::kill(primary, SIGKILL);
  CHECK_EQ(::waitpid(primary, nullptr, 0), primary);
  const auto first = [&](const std::string& prefix) {
    return std::find_if(g_syncs.begin(), g_syncs.end(), [&](const std::string& x) { return x.rfind(prefix, 0) == 0; }) -
           g_syncs.begin();
  };
  const long n = static_cast<long>(g_syncs.size());
  const auto at = [&](const std::string& x) {
    return static_cast<long>(std::find(g_syncs.begin(), g_syncs.end(), x) - g_syncs.begin());
  };
  const long copy = std::min(first("fdatasync superblock."), n);
  const long sb_first = std::min(first("fsync superblock.a"), first("fsync superblock.b"));
  const long files = std::max(first("fsync superblock.a"), first("fsync superblock.b"));
  const std::optional<Superblock> sb = read_superblock(sd);
  CHECK(sb.has_value());
  // The seed is the primary's checkpoint; the standby has replaced it with its own by now.
  const std::string seq = ckpt_dir(pd, read_superblock(pd)->active_ckpt).substr(pd.size() + 1);
  CHECK_EQ(sb->active_ckpt, read_superblock(pd)->active_ckpt + 1);
  std::vector<std::string> ckpt_files;
  if (DIR* d = ::opendir((pd + "/" + seq).c_str())) {
    while (dirent* e = ::readdir(d)) {
      if (e->d_type == DT_REG) ckpt_files.push_back("fsync " + seq + "/" + e->d_name);
    }
    ::closedir(d);
  }
  const long seq_dir = at("fsync " + seq);
  long parent = -1;
  for (long i = seq_dir + 1; i < sb_first && i < n; ++i) {
    if (g_syncs[i] == "fsync ckpt") parent = i;
  }
  // The seed's own writes: lease_authority is written again once the standby
  // has verified it with a peer, after the superblock.
  const auto before = [&](const std::string& prefix, long end) {
    long at = -1;
    for (long i = 0; i < std::min(end, n); ++i) {
      if (g_syncs[i].rfind(prefix, 0) == 0) at = i;
    }
    return at;
  };
  const long hist = before("fsync history", sb_first), auth = before("fsync lease_authority", sb_first);
  long data_dir = -1;
  for (long i = std::max(hist, auth) + 1; i < sb_first && i < n; ++i) {
    if (g_syncs[i] == "fsync dir") data_dir = i;
  }
  // The empty log its checkpoint asks for (rule E): the file, its name and its directory's.
  const long header = before("fdatasync wal/s000/", sb_first), name = before("fsync wal/s000", header);
  const bool log = header >= 0 && name >= 0 && at("fsync wal") < sb_first;
  bool ok = log && copy < n && files < copy && !ckpt_files.empty() && seq_dir < n && parent >= 0 &&
            hist >= 0 && auth >= 0 && data_dir >= 0 &&
            std::find(g_syncs.begin() + files, g_syncs.begin() + copy, "fsync dir") != g_syncs.begin() + copy;
  for (const std::string& f : ckpt_files) ok = ok && at(f) < seq_dir;
  if (!ok) {
    for (const std::string& f : ckpt_files) std::fprintf(stderr, "  expected: %s\n", f.c_str());
    for (const std::string& x : g_syncs) std::fprintf(stderr, "  %s\n", x.c_str());
  }
  CHECK(ok);
  bool all = false;
  CHECK(read_superblock(sd, &all).has_value() && all);
  rm_rf(sd);
  rm_rf(pd);
  std::printf("T38: a seed syncs each checkpoint file, then its directory and ckpt/, history and lease_authority, the log's first segment, the data directory, both superblock files and the directory, before the first copy\n");
}

// A standby seeded from `pd`, whose images are newer than the log it gets with
// the seed, and which receives nothing more. The seed names LSNs that the
// standby's own log lacks, so it is only good until the standby has a
// checkpoint of its own, which its first start takes.
void lagging_seed(const std::string& pd) {
  const u16 base = free_ports(20000, 30000, 3);
  int ready[2];
  CHECK(::pipe(ready) == 0);
  std::fflush(stdout);
  const pid_t primary = fork_child();
  if (primary == 0) {
    Engine::Config c = config(pd, false);
    c.replica_host = "127.0.0.1";
    c.replica_port = static_cast<u16>(base + 2);  // nobody
    c.replica_sync = false;
    c.seed_port = static_cast<u16>(base + 1);
    Engine p(c);
    p.start();
    (void)!::write(ready[1], "r", 1);
    for (;;) ::pause();
  }
  ::close(ready[1]);
  CHECK(wait_ready(ready[0], primary));
  ::close(ready[0]);
  const u64 seed = read_superblock(pd)->active_ckpt;
  const std::string sd = fresh_dir("t39s");
  Engine::Config c = config(sd, false);
  c.standby = true;
  c.standby_host = "127.0.0.1";
  c.init_uuid = space_of(pd);
  c.replica_port = base;
  c.seed_from = "127.0.0.1:" + std::to_string(base + 1);
  auto run = [&](const std::function<void()>& fn) {
    auto [code, err] = in_child(sd, fn);
    if (code != 0 && code != 128 + SIGABRT) std::fprintf(stderr, "exit %d: %s\n", code, err.c_str());
    return std::pair(code, err);
  };

  // Killed before it has that checkpoint.
  CHECK_EQ(run([&] {
    Engine::debug_ckpt_hold_commit(true);
    std::thread([] {
      while (!Engine::debug_ckpt_commit_reached()) ::usleep(1000);
      std::_Exit(0);
    }).detach();
    Engine(c).start();
  }).first, 0);
  CHECK_EQ(read_superblock(sd)->active_ckpt, seed);
  auto [code, err] = run([&] { Engine(c).start(); });
  CHECK_EQ(code, 128 + SIGABRT);
  CHECK(err.find("WAL records missing from LSN 21: ") != std::string::npos);
  CHECK(err.find("A standby whose seeding was cut short is seeded again") != std::string::npos);
  rm_rf(sd);

  // With it: killed, started again, promoted while it lags, killed, started as
  // the primary, twice.
  CHECK_EQ(run([&] {
    Engine s(c);
    s.start();
    std::_Exit(0);
  }).first, 0);
  CHECK_EQ(read_superblock(sd)->active_ckpt, seed + 1);
  ::kill(primary, SIGKILL);
  CHECK_EQ(::waitpid(primary, nullptr, 0), primary);
  CHECK_EQ(run([&] {
    Engine s(c);
    s.start();
    s.promote(1);
    make_accounts(s, 1);
    std::_Exit(0);
  }).first, 0);
  for (int k = 0; k < 2; ++k) CHECK_EQ(count_accounts(sd), 21u);
  rm_rf(sd);
}

// T39: the log must reach what its checkpoint holds (docs/RUST_STAGE2_DESIGN.md
// section 3), here images newer than the LSN the log is replayed from.
void t39_log_reaches_checkpoint() {
  const std::string dir = fresh_dir("t39");
  auto [code, err] = in_child(dir, [&] {
    Engine eng(config(dir, true));
    eng.start();
    const std::vector<ObjectID> ids = make_accounts(eng, 20);
    const u64 seq = read_superblock(dir)->active_ckpt + 1;
    Engine::debug_ckpt_walk_limit(1);
    std::thread t([&] { eng.checkpoint(); });
    while (::access(part_path(dir, seq, 0).c_str(), F_OK) != 0) ::usleep(1000);
    transfers(eng, ids, 100, 39);
    Engine::debug_ckpt_walk_limit(0);
    t.join();
    std::_Exit(0);
  });
  CHECK_EQ(code, 0);
  const std::optional<Manifest> m = read_manifest(dir, read_superblock(dir)->active_ckpt);
  const u64 start = m->start_lsn[0];
  u64 newest = 0;
  CHECK(scan_part(dir, m->seq, m->parts[0], space_of(dir), [&](const WalRecord& r, const u8*) { newest = std::max(newest, r.lsn); }));
  CHECK(start == 21 && newest > start);
  CHECK_EQ(count_accounts(dir), 20u);
  lagging_seed(dir);
  auto refused = [&](const std::string& why) {
    auto [c, e] = in_child(dir, [&] {
      Engine eng(config(dir, false));
      eng.start();
    });
    if (e.find(why) == std::string::npos) std::fprintf(stderr, "exit %d: %s\n", c, e.c_str());
    CHECK_EQ(c, 128 + SIGABRT);
    CHECK(e.find(why) != std::string::npos);
  };
  const std::vector<u64> segs = list_segments(dir, 0);
  CHECK(segs.size() >= 2 && segs[0] == 1);
  for (std::size_t i = 1; i < segs.size(); ++i) CHECK_EQ(::unlink(segment_path(dir, 0, segs[i]).c_str()), 0);
  const std::vector<u8> log = file_bytes(segment_path(dir, 0, 1));
  auto end_at = [&](u64 lsn) {
    std::vector<u8> b = log;
    for (const Flush& f : flushes_of(log)) {
      if (f.f.first_lsn >= lsn) std::fill(b.begin() + static_cast<long>(f.at), b.end(), 0);
    }
    put_file(segment_path(dir, 0, 1), b);
  };
  end_at(start - 5);
  refused("WAL records missing from LSN " + std::to_string(start - 5) + ": the checkpoint was taken with the log up to LSN " +
          std::to_string(newest) + ": ");
  end_at(start);
  refused("WAL records missing from LSN " + std::to_string(start) + ": ");
  remove_stream(dir, 0);
  refused("has no segment, but checkpoint " + std::to_string(m->seq) + " needs it from LSN 21 on");
  WalConfig wc;
  wc.data_dir = dir;
  wc.uuid = space_of(dir);
  WalStream(wc, 0, start);  // as a log looks whose first segment begins exactly there
  refused("WAL records missing from LSN 21: ");
  rm_rf(dir);
  std::printf("T39: a log that ends before the checkpoint's start, or its newest image, is refused; a seed that lags starts again, promoted too, once it has a checkpoint of its own\n");
}

// T40: superblock slot placement (docs/AFR_D02_SB_PLACEMENT_DESIGN.md).
// The two copies of a generation (a and b at one offset) must be at least
// kSbSpacing apart on the device and each slot one contiguous range; init
// checks before the first copy, every start before recovery writes.
std::vector<SbExtent> whole(u64 dev, u32 flags = 0) { return {{0, dev, kSbFileBytes, flags | 1u}}; }

SbPlacement judged(std::vector<SbExtent> a, std::vector<SbExtent> b) {
  const std::vector<SbExtent> files[2] = {std::move(a), std::move(b)};
  return judge_sb_placement(files).result;
}

// Both files map to the given extents until reset.
void force_map(std::vector<SbExtent> a, std::vector<SbExtent> b) {
  debug_sb_extents([a, b](int f, std::vector<SbExtent>& out) {
    out = f ? b : a;
    return true;
  });
}

std::string start_error(const Engine::Config& c) {
  try {
    Engine eng(c);
    eng.start();
    eng.stop();
  } catch (const std::runtime_error& e) {
    return e.what();
  }
  return "";
}

void t40_superblock_placement() {
  const u64 M = kSbSpacing, base = 1ull << 30;
  // Judged on extent maps.
  CHECK(judged(whole(base), whole(base + 2 * M)) == SbPlacement::PASS);
  CHECK(judged(whole(base), whole(base + M)) == SbPlacement::PASS);
  CHECK(judged(whole(base), whole(base + M - 1)) == SbPlacement::FAIL);
  CHECK(judged(whole(base + M - 1), whole(base)) == SbPlacement::FAIL);
  // The R640 shape: a slot 1 and b slot 0 only M - 16 KiB apart, each generation's pair 8 MiB apart.
  CHECK(judged({{0, base, kSbSlot, 0}, {M, base + M, kSbSlot, 1}},
               {{0, base + (8ull << 20), kSbSlot, 0}, {M, base + (8ull << 20) + M, kSbSlot, 1}}) == SbPlacement::PASS);
  // Slot 1 of b moved next to slot 1 of a: that generation's pair too close, the other pair fine.
  CHECK(judged({{0, base, kSbSlot, 0}, {M, base + M, kSbSlot, 1}},
               {{0, base + 4 * M, kSbSlot, 0}, {M, base + M + kSbSlot, kSbSlot, 1}}) == SbPlacement::FAIL);
  // A slot over two extents: fine when they meet on the device, refused when split.
  const u64 half = kSbSlot / 2;
  CHECK(judged({{0, base, half, 0}, {half, base + half, kSbFileBytes - half, 1}}, whole(base + 4 * M)) ==
        SbPlacement::PASS);
  CHECK(judged({{0, base, half, 0}, {half, base + 2 * half + kBlock, kSbFileBytes - half, 1}}, whole(base + 4 * M)) ==
        SbPlacement::FAIL);
  // Unmapped slots (a sparse file) never pass.
  CHECK(judged({{0, base, kSbSlot, 1}}, whole(base + 4 * M)) == SbPlacement::FAIL);
  CHECK(judged({{0, base, kSbSlot - 1, 0}, {M, base + M, kSbSlot, 1}}, whole(base + 4 * M)) == SbPlacement::FAIL);
  // Unwritten (fallocated) extents count; unknown, delalloc, encoded, unaligned, inline and shared do not.
  CHECK(judged(whole(base, 0x800), whole(base + 2 * M, 0x800)) == SbPlacement::PASS);
  for (u32 flag : {0x2u, 0x4u, 0x8u, 0x100u, 0x200u, 0x2000u}) {
    CHECK(judged(whole(base), whole(base + 2 * M, flag)) == SbPlacement::FAIL);
  }

  // A real init where the file system has a device: both files fully
  // allocated, the check passes, and writing the copies (unwritten to
  // written) moves no slot (B11). SNC_PLACEMENT_DIR names a directory on
  // ext4 or XFS where the check must pass.
  {
    const char* on = std::getenv("SNC_PLACEMENT_DIR");
    const std::string dir = on ? std::string(on) + "/t40-real" : fresh_dir("t40-real");
    if (on) CHECK(::mkdir(dir.c_str(), 0700) == 0);
    const SbPlacementReport fresh = [&] {
      init_superblock_files(dir, true);
      return check_sb_placement(dir);
    }();
    if (fresh.result == SbPlacement::PASS) {
      Superblock sb = new_superblock(random_uuid());
      write_superblock(dir, sb);
      ++sb.generation;
      write_superblock(dir, sb);
      const SbPlacementReport written = check_sb_placement(dir);
      CHECK(written.result == SbPlacement::PASS);
      CHECK(std::memcmp(fresh.at, written.at, sizeof(fresh.at)) == 0);
      std::printf("T40: init on this file system: PASS, slots unmoved by the first writes\n");
    } else {
      CHECK(!on);
      std::printf("T40: init on this file system: %s (no ext4 or XFS here)\n", fresh.detail.c_str());
    }
    rm_rf(dir);
  }

  const std::vector<SbExtent> near_a = whole(base), near_b = whole(base + M - kBlock);
  // A refused init writes no copy, and its retry refuses again.
  {
    const std::string dir = fresh_dir("t40-init");
    force_map(near_a, near_b);
    for (int attempt = 0; attempt < 2; ++attempt) {
      const std::string err = start_error(config(dir, true));
      CHECK(err.find("superblock placement check failed") != std::string::npos);
      CHECK(err.find("does not start until the space is re-seeded or re-initialized") != std::string::npos);
      CHECK(!read_superblock(dir));
    }
    debug_sb_extents(nullptr);
    rm_rf(dir);
  }
  // A space whose placement fails later (or an existing space, D-P4) is
  // refused at start before recovery writes anything: superblock bytes and
  // the WAL stay as they were.
  {
    const std::string dir = fresh_dir("t40-start");
    {
      Engine eng(config(dir, true));
      eng.start();
      make_accounts(eng, 3);
      eng.stop();
    }
    // One copy of the newest generation lost, so rule 4 would rewrite it.
    {
      const u64 g = read_superblock(dir)->generation;
      std::vector<u8> damaged = file_bytes(dir + "/superblock.b");
      std::fill(damaged.begin() + (g % 2) * kSbSpacing, damaged.begin() + (g % 2) * kSbSpacing + kSbSlot, 0);
      put_file(dir + "/superblock.b", damaged);
    }
    const std::vector<u8> a = file_bytes(dir + "/superblock.a"), b = file_bytes(dir + "/superblock.b");
    const std::vector<u64> segs = list_segments(dir, 0);
    const std::vector<u8> seg = file_bytes(segment_path(dir, 0, segs.back()));
    force_map(near_a, near_b);
    const std::string err = start_error(config(dir, false));
    CHECK(err.find("superblock placement check failed") != std::string::npos);
    CHECK(file_bytes(dir + "/superblock.a") == a);
    CHECK(file_bytes(dir + "/superblock.b") == b);
    CHECK(list_segments(dir, 0) == segs);
    CHECK(file_bytes(segment_path(dir, 0, segs.back())) == seg);
    force_map(whole(base), whole(base + 2 * M));
    CHECK(start_error(config(dir, false)).empty());
    // Placement that cannot be read: refused unless the operator accepts it.
    debug_sb_extents([](int, std::vector<SbExtent>&) { return false; });
    CHECK(start_error(config(dir, false)).find("--sb-placement unchecked") != std::string::npos);
    Engine::Config c = config(dir, false);
    c.sb_placement_unchecked = true;
    CHECK(start_error(c).empty());
    debug_sb_extents(nullptr);
    rm_rf(dir);
  }
  // tmpfs has no device: the check says so and the start goes on.
  if (::access("/dev/shm", W_OK) == 0) {
    std::string d = "/dev/shm/snc-r33-t40-XXXXXX";
    CHECK(::mkdtemp(d.data()) != nullptr);
    init_superblock_files(d, false);
    const SbPlacementReport r = check_sb_placement(d);
    if (r.result == SbPlacement::NO_DEVICE) std::printf("T40: tmpfs: no device-placement evidence, start allowed\n");
    rm_rf(d);
  }
  std::printf("T40: placement judged per generation pair; init refuses before the first copy, every start before recovery writes; unchecked only with the flag\n");
}

int main() {
  register_type();
  // The TLS variant (tests/tls_variant.sh): the same tests over mutual TLS.
  if (const char* d = std::getenv("SNC_TEST_TLS_DIR")) {
    const std::string why = snc::tls::init(d, "lab", snc::tls::MEMBER);
    if (!why.empty()) {
      std::fprintf(stderr, "TLS: %s\n", why.c_str());
      return 1;
    }
  }
  t1_storage();
  t7_property();
  t5_t6_persistence();
  t6b_regrown_stream();
  t9_crash_window();
  t14_crash_before_fork_checkpoint();
  t10_migration();
  t13_group_endpoints();
  t15_most_streams();
  t16_damaged_stream_names();
  t17_oversized_metadata();
  t18_unreadable_wal_dirs();
  t19_damaged_segment_names();
  t20_alias_reclaim();
  t21_cancel_in_read();
  t22_canonical_stray_reclaim();
  t23_stray_below_checkpoint();
  t24_lost_rename_adopted();
  t25_spare_refusals();
  t26_classify_before_adopt();
  t27_untaken_spares();
  t28_middle_damage_refused();
  t29_frames_that_do_not_refuse();
  t30_newest_flush_residual();
  t31_old_format_refused();
  t32_rule_in_spare_segment();
  t33_no_false_refusal();
  t34_misdirected_largest_write();
  t35_one_copy_restored_first();
  t36_refusals_and_init();
  t37_runtime_write_refuses_damaged_file();
  t38_seed_order();
  t39_log_reaches_checkpoint();
  t40_superblock_placement();
  std::printf("test_afr_r33: OK\n");
  return 0;
}
