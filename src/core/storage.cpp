#include "snc/storage.h"

#include <dirent.h>
#include <fcntl.h>
#include <sys/file.h>
#include <sys/random.h>
#include <sys/stat.h>
#include <unistd.h>

#include <algorithm>
#include <cerrno>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <stdexcept>
#include <thread>

#include "snc/sri.h"

namespace snc {
static_assert(kMaxWalWrite % kBlock == 0, "each WAL write stays block aligned for O_DIRECT");
static_assert(kSbSpacing >= kSbSlot + kMaxWalWrite, "one WAL write touches at most one superblock slot");

namespace {

constexpr char kSuperMagic[8] = {'S', 'N', 'C', 'S', 'U', 'P', 'R', '1'};
constexpr char kWalMagic[8] = {'S', 'N', 'C', 'W', 'A', 'L', '0', '1'};
constexpr char kCkptMagic[8] = {'S', 'N', 'C', 'C', 'K', 'P', '0', '1'};
constexpr char kManifestMagic[8] = {'S', 'N', 'C', 'M', 'A', 'N', 'I', '1'};

std::string hex16(u64 v) {
  char b[17];
  std::snprintf(b, sizeof(b), "%016llx", static_cast<unsigned long long>(v));
  return b;
}

u8* aligned_block(std::size_t bytes) {
  void* p = std::aligned_alloc(kBlock, (bytes + kBlock - 1) / kBlock * kBlock);
  if (p == nullptr) storage_fatal("out of memory for I/O buffer");
  return static_cast<u8*>(p);
}

// With stop, reads 1 MiB at a time and gives up once stop() is true.
bool read_file(const std::string& path, std::vector<u8>& out, std::size_t max = SIZE_MAX,
               const std::function<bool()>& stop = nullptr) {
  int fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  if (fd < 0) return false;
  struct stat st;
  if (::fstat(fd, &st) != 0) {
    ::close(fd);
    return false;
  }
  if (static_cast<u64>(st.st_size) > max) {  // refused unread (AFR-R-39)
    ::close(fd);
    errno = EFBIG;
    return false;
  }
  out.resize(static_cast<std::size_t>(st.st_size));
  std::size_t got = 0;
  const std::size_t step = stop ? std::size_t{1} << 20 : out.size();
  while (got < out.size()) {
    if (stop && stop()) {
      ::close(fd);
      return false;
    }
    ssize_t n = ::pread(fd, out.data() + got, std::min(step, out.size() - got), static_cast<off_t>(got));
    if (n <= 0) {
      if (n < 0 && errno == EINTR) continue;
      ::close(fd);
      storage_fatal("read failed: " + path);
    }
    got += static_cast<std::size_t>(n);
  }
  ::close(fd);
  return true;
}

void write_all_sync(int fd, const void* data, std::size_t len, off_t off, const std::string& what) {
  const u8* p = static_cast<const u8*>(data);
  while (len > 0) {
    ssize_t n = ::pwrite(fd, p, len, off);
    if (n < 0 && errno == EINTR) continue;
    if (n <= 0) storage_fatal("write failed: " + what);
    p += n;
    len -= static_cast<std::size_t>(n);
    off += n;
  }
  if (::fdatasync(fd) != 0) storage_fatal("fdatasync failed: " + what);
}

bool header_ok(const FileHeader& h, const char (&magic)[8], u16 stream, const Uuid& uuid) {
  FileHeader c = h;
  c.crc32c = 0;
  return std::memcmp(h.magic, magic, 8) == 0 && h.format == kFormatVersion &&
         h.stream == stream && crc32c(&c, sizeof(c)) == h.crc32c &&
         std::memcmp(h.space_uuid, uuid.data(), 16) == 0;
}

FileHeader make_header(const char (&magic)[8], u16 stream, u64 seq, u64 first_lsn,
                       const Uuid& uuid) {
  FileHeader h{};
  std::memcpy(h.magic, magic, 8);
  h.format = kFormatVersion;
  h.stream = stream;
  h.seq = seq;
  h.first_lsn = first_lsn;
  std::memcpy(h.space_uuid, uuid.data(), 16);
  h.crc32c = crc32c(&h, sizeof(h));
  return h;
}

u64 new_nonce() {
  u64 n = 0;
  while (n == 0) {
    if (::getrandom(&n, sizeof(n), 0) != static_cast<ssize_t>(sizeof(n))) storage_fatal("getrandom failed");
  }
  return n;
}

bool all_zero(const u8* p, std::size_t n) {
  for (std::size_t i = 0; i < n; ++i) {
    if (p[i]) return false;
  }
  return true;
}

}  // namespace

void storage_fatal(const std::string& what) {
  std::fprintf(stderr, "snc storage: %s (errno %d)\n", what.c_str(), errno);
  std::abort();
}

// ---- Paths ---------------------------------------------------------------------

std::string stream_dir(const std::string& d, u16 stream) {
  char b[16];
  std::snprintf(b, sizeof(b), "s%03u", stream);
  return d + "/wal/" + b;
}

std::string segment_path(const std::string& d, u16 stream, u64 first_lsn) {
  return stream_dir(d, stream) + "/" + hex16(first_lsn) + ".wal";
}

std::string ckpt_dir(const std::string& d, u64 seq) { return d + "/ckpt/" + hex16(seq); }

std::string part_path(const std::string& d, u64 seq, u16 stream) {
  char b[24];
  std::snprintf(b, sizeof(b), "/part-%03u.ckpt", stream);
  return ckpt_dir(d, seq) + b;
}

void fsync_dir(const std::string& path) {
  int fd = ::open(path.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC);
  if (fd < 0) storage_fatal("open dir failed: " + path);
  if (::fsync(fd) != 0) storage_fatal("fsync dir failed: " + path);
  ::close(fd);
}

void make_dirs(const std::string& path) {
  std::string cur;
  std::size_t i = 0;
  while (i <= path.size()) {
    std::size_t j = path.find('/', i);
    if (j == std::string::npos) j = path.size();
    cur = path.substr(0, j);
    if (!cur.empty()) {
      if (::mkdir(cur.c_str(), 0755) == 0) {
        std::size_t slash = cur.rfind('/');
        fsync_dir(slash == std::string::npos || slash == 0 ? (slash == 0 ? "/" : ".")
                                                            : cur.substr(0, slash));
      } else if (errno != EEXIST) {
        storage_fatal("mkdir failed: " + cur);
      }
    }
    i = j + 1;
  }
}

namespace {
// A missing directory lists as empty. Any other failure is fatal, or with
// `failed` given, reported there; never read as an empty directory.
std::vector<std::string> list_dir(const std::string& path, bool dirs_only, bool* failed = nullptr) {
  std::vector<std::string> out;
  auto fail = [&](const std::string& what) {
    if (!failed) storage_fatal(what);
    *failed = true;
    out.clear();
  };
  DIR* d = ::opendir(path.c_str());
  if (d == nullptr) {
    if (errno != ENOENT) fail("cannot list " + path);
    return out;
  }
  errno = 0;
  while (dirent* e = ::readdir(d)) {
    std::string n = e->d_name;
    if (n == "." || n == "..") continue;
    struct stat st;
    if (dirs_only && ::fstatat(::dirfd(d), e->d_name, &st, 0) != 0) storage_fatal("cannot stat WAL directory entry " + n);
    if (dirs_only && !S_ISDIR(st.st_mode)) storage_fatal("not a directory in WAL directory: " + n);
    out.push_back(std::move(n));
    errno = 0;
  }
  if (errno != 0) fail("cannot list " + path);
  ::closedir(d);
  std::sort(out.begin(), out.end());
  return out;
}
}  // namespace

void lock_ring_file(int fd, const std::string& path) {
  if (::flock(fd, LOCK_EX | LOCK_NB) != 0) storage_fatal("cannot lock " + path);
}

namespace {
constexpr char kFenceMagic[8] = {'S', 'N', 'C', 'I', 'O', 'F', '0', '1'};

// lstat: 'd' directory, 'f' regular file, 0 missing; anything else is fatal.
char kind(const std::string& path) {
  struct stat st;
  if (::lstat(path.c_str(), &st) != 0) {
    if (errno == ENOENT) return 0;
    storage_fatal("cannot stat " + path);
  }
  if (S_ISDIR(st.st_mode)) return 'd';
  if (S_ISREG(st.st_mode)) return 'f';
  storage_fatal("not a regular file or directory: " + path);
}

void ring_files(const std::string& dir, int depth, std::vector<std::string>& out) {
  if (kind(dir) == 0) return;
  if (kind(dir) != 'd') storage_fatal("not a directory: " + dir);
  for (const std::string& n : list_dir(dir, false)) {
    const std::string p = dir + "/" + n;
    const char k = kind(p);
    if (depth == 0 && k != 'd') storage_fatal("not a directory: " + p);
    if (depth == 0) ring_files(p, 1, out);
    else if (k == 'f') out.push_back(p);
    else storage_fatal("not a regular file: " + p);
  }
}
}  // namespace

void io_fence_start(const std::string& d, bool adopt, u32 wait_ms) {
  std::vector<std::string> files;
  ring_files(d + "/wal", 0, files);
  ring_files(d + "/ckpt", 0, files);
  const std::string fence = d + "/io_fence";
  const char fk = kind(fence);
  if (fk != 0) {
    std::vector<u8> b;
    u32 crc = 0;
    if (fk != 'f' || !read_file(fence, b, 12) || b.size() != 12 || std::memcmp(b.data(), kFenceMagic, 8) != 0 ||
        (std::memcpy(&crc, b.data() + 8, 4), crc != crc32c(kFenceMagic, 8))) {
      storage_fatal("damaged " + fence);
    }
  } else {
    if (!files.empty() && !adopt) {
      throw std::runtime_error(
          "this data directory was last written by a binary without I/O fencing (AFR-R-49): start it once with "
          "--io-fence-adopt, only after the machine's kernel has rebooted since that binary last ran "
          "(docs/AFR_R49_FIX_DESIGN.md, Rule Q)");
    }
    if (adopt) std::fprintf(stderr, "snc: --io-fence-adopt: operator confirmed a kernel reboot since the last unfenced writer of %s\n", d.c_str());
    u8 b[12];
    std::memcpy(b, kFenceMagic, 8);
    const u32 crc = crc32c(kFenceMagic, 8);
    std::memcpy(b + 8, &crc, 4);
    const std::string tmp = fence + ".tmp";
    const int fd = ::open(tmp.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW | O_CLOEXEC, 0644);
    if (fd < 0 || ::write(fd, b, sizeof(b)) != static_cast<ssize_t>(sizeof(b)) || ::fsync(fd) != 0 ||
        ::close(fd) != 0 || ::rename(tmp.c_str(), fence.c_str()) != 0) {
      storage_fatal("cannot write " + fence);
    }
    fsync_dir(d);
  }
  u64 waited_ms = 0;
  for (const std::string& f : files) {
    const int fd = ::open(f.c_str(), O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0) storage_fatal("cannot open " + f);
    while (::flock(fd, LOCK_EX | LOCK_NB) != 0) {
      if (errno == EINTR) continue;
      if (errno != EWOULDBLOCK) storage_fatal("cannot lock " + f);
      if (waited_ms >= wait_ms) {
        ::close(fd);
        throw std::runtime_error("file still locked after " + std::to_string(wait_ms) + " ms: " + f +
                                 "; an earlier process's I/O has not finished (AFR-R-49)");
      }
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
      waited_ms += 10;
    }
    ::close(fd);
  }
}

std::vector<u16> list_streams(const std::string& d) {
  std::vector<u16> out;
  for (const auto& n : list_dir(d + "/wal", true)) {
    unsigned s = n.size() == 4 && n[0] == 's' ? 0 : kMaxShards;
    for (std::size_t i = 1; i < n.size() && s < kMaxShards; ++i) {
      s = n[i] >= '0' && n[i] <= '9' ? s * 10 + static_cast<unsigned>(n[i] - '0') : kMaxShards;
    }
    if (s >= kMaxShards) storage_fatal("unknown entry in WAL directory: " + n);
    out.push_back(static_cast<u16>(s));
  }
  return out;
}

std::vector<u64> list_segments(const std::string& d, u16 stream, bool* failed) {
  std::vector<u64> out;
  for (const auto& n : list_dir(stream_dir(d, stream), false, failed)) {
    if (n == "spare.tmp" || n == "watermark") continue;
    u64 lsn = 0;
    bool ok = n.size() == 20 && n.compare(16, 4, ".wal") == 0;
    for (std::size_t i = 0; i < 16 && ok; ++i) {
      const char c = n[i];
      ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
      lsn = lsn << 4 | static_cast<u64>(c <= '9' ? c - '0' : c - 'a' + 10);
    }
    if (!ok) {  // a name read loosely could alias a live segment, which reclaim then deletes (AFR-R-47)
      if (!failed) storage_fatal("unknown entry in WAL stream directory " + stream_dir(d, stream) + ": " + n);
      *failed = true;
      return {};
    }
    out.push_back(lsn);
  }
  std::sort(out.begin(), out.end());
  return out;
}

std::string watermark_path(const std::string& d, u16 stream) { return stream_dir(d, stream) + "/watermark"; }

namespace {
constexpr char kWatermarkMagic[8] = {'S', 'N', 'C', 'W', 'M', 'R', 'K', '1'};

void encode_watermark(u8* slot, u16 stream, const Uuid& uuid, const Uuid& key, u64 generation, u64 lsn) {
  std::memset(slot, 0, kWatermarkSector);
  WatermarkSlot w{};
  std::memcpy(w.magic, kWatermarkMagic, 8);
  w.format = kFormatVersion;
  w.stream = stream;
  w.generation = generation;
  std::memcpy(w.space_uuid, uuid.data(), 16);
  w.lsn = lsn;
  std::memcpy(w.key, key.data(), 16);
  std::memcpy(slot, &w, sizeof(w));
  w.crc32c = crc32c(slot, kWatermarkSector);
  std::memcpy(slot, &w, sizeof(w));
  for (u32 at = kWatermarkSector; at < kBlock; at += kWatermarkSector) std::memcpy(slot + at, slot, kWatermarkSector);
}

// A valid watermark sector at p of any stream or space.
bool watermark_sector_ok(const u8* p, WatermarkSlot* out) {
  WatermarkSlot w;
  std::memcpy(&w, p, sizeof(w));
  if (std::memcmp(w.magic, kWatermarkMagic, 8) != 0) return false;
  u8 copy[kWatermarkSector];
  std::memcpy(copy, p, kWatermarkSector);
  std::memset(copy + offsetof(WatermarkSlot, crc32c), 0, 4);
  if (crc32c(copy, kWatermarkSector) != w.crc32c) return false;
  *out = w;
  return true;
}

bool watermark_slot_ok(const u8* p, WatermarkSlot* out) {
  if (!watermark_sector_ok(p, out)) return false;
  for (u32 at = kWatermarkSector; at < kBlock; at += kWatermarkSector) {
    if (std::memcmp(p + at, p, kWatermarkSector) != 0) return false;
  }
  return true;
}
}  // namespace

void create_watermark(const std::string& d, u16 stream, const Uuid& uuid, u64 lsn, const Uuid* key) {
  const Uuid k = key ? *key : random_uuid();
  const std::string path = watermark_path(d, stream);
  const int fd = ::open(path.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  if (fd < 0) storage_fatal("create WAL watermark failed: " + path);
  std::vector<u8> b(kWatermarkFileBytes);
  encode_watermark(b.data() + kBlock, stream, uuid, k, 1, lsn);
  encode_watermark(b.data(), stream, uuid, k, 2, lsn);
  write_all_sync(fd, b.data(), b.size(), 0, path);
  if (::fsync(fd) != 0) storage_fatal("fsync WAL watermark failed: " + path);
  ::close(fd);
  fsync_dir(stream_dir(d, stream));
}

WatermarkRead read_watermark(const std::string& d, u16 stream, const Uuid& uuid, u64* lsn, u64* generation,
                             Uuid* key) {
  std::vector<u8> b;
  if (!read_file(watermark_path(d, stream), b, kWatermarkFileBytes)) {
    return errno == ENOENT ? WatermarkRead::MISSING : WatermarkRead::DAMAGED;
  }
  if (b.size() != kWatermarkFileBytes) return WatermarkRead::DAMAGED;
  bool any = false;
  for (u32 k = 0; k < 2; ++k) {
    WatermarkSlot w;
    if (!watermark_slot_ok(b.data() + k * kBlock, &w) || w.format != kFormatVersion || w.stream != stream ||
        std::memcmp(w.space_uuid, uuid.data(), 16) != 0) {
      continue;
    }
    if (!any || w.generation > *generation) {
      *lsn = w.lsn;
      *generation = w.generation;
      if (key) std::memcpy(key->data(), w.key, 16);
    }
    any = true;
  }
  return any ? WatermarkRead::OK : WatermarkRead::DAMAGED;
}

bool segment_header_ok(const std::string& d, u16 stream, u64 first_lsn, const Uuid& uuid) {
  const int fd = ::open(segment_path(d, stream, first_lsn).c_str(), O_RDONLY | O_CLOEXEC);
  if (fd < 0) return false;
  FileHeader h{};
  const bool got = ::pread(fd, &h, sizeof(h), 0) == static_cast<ssize_t>(sizeof(h));
  ::close(fd);
  return got && header_ok(h, kWalMagic, stream, uuid) && h.first_lsn == first_lsn;
}

// ---- History -------------------------------------------------------------------------

namespace {
constexpr char kHistoryMagic[8] = {'S', 'N', 'C', 'H', 'I', 'S', 'T', '1'};
constexpr std::size_t kHistoryHead = 8 + 16 + 4 + 4;
}  // namespace

HistoryRead read_history(const std::string& d, History& out) {
  std::vector<u8> b;
  if (!read_file(d + "/history", b, kHistoryHead + 8 * 65536 + 4)) return errno == ENOENT ? HistoryRead::MISSING : HistoryRead::DAMAGED;
  u32 n = 0, crc = 0;
  if (b.size() >= kHistoryHead) std::memcpy(&n, b.data() + 24, 4);
  if (b.size() < kHistoryHead + 4 || n > 65536 || b.size() != kHistoryHead + 8ull * n + 4 ||
      std::memcmp(b.data(), kHistoryMagic, 8) != 0) {
    return HistoryRead::DAMAGED;
  }
  std::memcpy(&crc, b.data() + b.size() - 4, 4);
  if (crc != crc32c(b.data(), b.size() - 4)) return HistoryRead::DAMAGED;
  std::memcpy(out.id.data(), b.data() + 8, 16);
  out.forked_through.resize(n);
  if (n) std::memcpy(out.forked_through.data(), b.data() + kHistoryHead, 8ull * n);
  return HistoryRead::OK;
}

void (*g_debug_write_history)() = nullptr;

void write_history(const std::string& d, const History& h) {
  if (g_debug_write_history) g_debug_write_history();
  const u32 n = static_cast<u32>(h.forked_through.size());
  std::vector<u8> b(kHistoryHead + 8ull * n + 4, 0);
  std::memcpy(b.data(), kHistoryMagic, 8);
  std::memcpy(b.data() + 8, h.id.data(), 16);
  std::memcpy(b.data() + 24, &n, 4);
  if (n) std::memcpy(b.data() + kHistoryHead, h.forked_through.data(), 8ull * n);
  const u32 crc = crc32c(b.data(), b.size() - 4);
  std::memcpy(b.data() + b.size() - 4, &crc, 4);
  const std::string path = d + "/history", tmp = path + ".tmp";
  const int fd = ::open(tmp.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  if (fd < 0 || ::write(fd, b.data(), b.size()) != static_cast<ssize_t>(b.size()) || ::fsync(fd) != 0) {
    if (fd >= 0) ::close(fd);
    storage_fatal("cannot write " + tmp);
  }
  ::close(fd);
  if (::rename(tmp.c_str(), path.c_str()) != 0) storage_fatal("cannot rename " + tmp);
  fsync_dir(d);
}

constexpr char kAuthorityMagic[8] = {'S', 'N', 'C', 'A', 'U', 'T', 'H', '1'};

AuthorityRead read_lease_authority(const std::string& d, u64& out) {
  std::vector<u8> b;
  if (!read_file(d + "/lease_authority", b, 20)) return errno == ENOENT ? AuthorityRead::MISSING : AuthorityRead::DAMAGED;
  u32 crc = 0;
  if (b.size() != 20 || std::memcmp(b.data(), kAuthorityMagic, 8) != 0) return AuthorityRead::DAMAGED;
  std::memcpy(&crc, b.data() + 16, 4);
  std::memcpy(&out, b.data() + 8, 8);
  return crc == crc32c(b.data(), 16) && out != 0 ? AuthorityRead::OK : AuthorityRead::DAMAGED;
}

void write_lease_authority(const std::string& d, u64 id) {
  u8 b[20];
  std::memcpy(b, kAuthorityMagic, 8);
  std::memcpy(b + 8, &id, 8);
  const u32 crc = crc32c(b, 16);
  std::memcpy(b + 16, &crc, 4);
  const std::string path = d + "/lease_authority", tmp = path + ".tmp";
  const int fd = ::open(tmp.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  if (fd < 0 || ::write(fd, b, sizeof b) != static_cast<ssize_t>(sizeof b) || ::fsync(fd) != 0) {
    if (fd >= 0) ::close(fd);
    storage_fatal("cannot write " + tmp);
  }
  ::close(fd);
  if (::rename(tmp.c_str(), path.c_str()) != 0) storage_fatal("cannot rename " + tmp);
  fsync_dir(d);
}

void remove_lease_authority(const std::string& d) {
  const std::string path = d + "/lease_authority";
  if (::unlink(path.c_str()) != 0 && errno != ENOENT) storage_fatal("cannot remove " + path);
  fsync_dir(d);
}

// ---- Superblock ------------------------------------------------------------------

Uuid random_uuid() {
  Uuid u;
  if (::getrandom(u.data(), u.size(), 0) != static_cast<ssize_t>(u.size())) {
    storage_fatal("getrandom failed");
  }
  return u;
}

Superblock new_superblock(const Uuid& uuid) {
  Superblock sb{};
  std::memcpy(sb.magic, kSuperMagic, 8);
  sb.format = kFormatVersion;
  sb.generation = 0;
  std::memcpy(sb.space_uuid, uuid.data(), 16);
  sb.next_lease = 1;  // lease 0 is reserved
  sb.active_ckpt = 0;
  return sb;
}

namespace {
std::string g_fail_slot;
int g_fail_errno = 0;

const char* const kSbFiles[2] = {"/superblock.a", "/superblock.b"};

// A valid copy, or nothing. A valid copy of another format refuses the start (R-32).
std::optional<Superblock> decode_slot(std::vector<u8> b, const std::string& path) {
  if (b.size() < sizeof(Superblock)) return std::nullopt;
  Superblock sb;
  std::memcpy(&sb, b.data(), sizeof(sb));
  std::memset(b.data() + offsetof(Superblock, crc32c), 0, 4);
  if (std::memcmp(sb.magic, kSuperMagic, 8) != 0 || crc32c(b.data(), b.size()) != sb.crc32c) return std::nullopt;
  if (sb.format != kFormatVersion) {
    throw std::runtime_error("superblock copy " + path + " has format " + std::to_string(sb.format) +
                             "; this build reads only format " + std::to_string(kFormatVersion));
  }
  return sb;
}

// Reads `len` bytes at `off`; false if the file is missing.
bool read_at(const std::string& path, std::vector<u8>& out, u64 off, u32 len, u64* size) {
  int fd = -1;
  if (path == g_fail_slot) {
    g_fail_slot.clear();
    errno = g_fail_errno;
  } else {
    fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  }
  struct stat st;
  if (fd < 0 || ::fstat(fd, &st) != 0) {
    const int e = errno;
    if (fd >= 0) ::close(fd);
    if (e == ENOENT) return false;
    throw std::runtime_error("cannot read superblock copy " + path + ": " + std::strerror(e));
  }
  *size = static_cast<u64>(st.st_size);
  out.assign(len, 0);
  const ssize_t n = off + len <= *size ? ::pread(fd, out.data(), len, static_cast<off_t>(off)) : 0;
  const int e = n < 0 ? errno : EIO;
  ::close(fd);
  if (off + len <= *size && n != static_cast<ssize_t>(len)) {
    throw std::runtime_error("cannot read superblock copy " + path + ": " + std::strerror(e));
  }
  return true;
}
}  // namespace

void debug_fail_superblock_read_once(const std::string& path, int err) {
  g_fail_slot = path;
  g_fail_errno = err;
}

SuperblockRead read_superblock_slots(const std::string& d) {
  SuperblockRead r;
  const char* bad_file = nullptr;  // missing or of the wrong size
  for (int f = 0; f < 2; ++f) {
    const std::string path = d + kSbFiles[f];
    u64 size = 0;
    std::vector<u8> b;
    if (!read_at(path, b, 0, kSbSlot, &size)) {
      bad_file = kSbFiles[f];
      continue;
    }
    if (size == kBlock && read_at(path, b, 0, kBlock, &size) && decode_slot(b, path)) {
      throw std::runtime_error("superblock copy " + path +
                               " has the one-copy layout of a format-2 build before the four-slot superblock; "
                               "this build reads only the four-slot layout");
    }
    if (size != kSbFileBytes) bad_file = kSbFiles[f];
    for (int k = 0; k < 2; ++k) {
      const u64 at = k * kSbSpacing;
      if (at + kSbSlot > size) break;
      read_at(path, b, at, kSbSlot, &size);
      if (decode_slot(b, path)) r.slot[f][k] = b;
    }
  }
  std::vector<const std::vector<u8>*> copies;
  for (const auto& file : r.slot) {
    for (const auto& b : file) {
      if (!b.empty()) copies.push_back(&b);
    }
  }
  const auto gen = [](const std::vector<u8>* b) {
    Superblock sb;
    std::memcpy(&sb, b->data(), sizeof(sb));
    return sb.generation;
  };
  const std::vector<u8>* best = nullptr;
  for (const std::vector<u8>* c : copies) {
    for (const std::vector<u8>* o : copies) {
      if (gen(c) == gen(o) && *c != *o) {
        throw std::runtime_error("two superblock copies in " + d + " hold generation " + std::to_string(gen(c)) +
                                 " with different contents");
      }
    }
    if (!best || gen(c) > gen(best)) best = c;
  }
  const int valid = static_cast<int>(copies.size());
  if (valid == 0) return r;  // init never wrote a copy
  if (bad_file) throw std::runtime_error("superblock file " + d + bad_file + " is missing or has the wrong size");
  Superblock sb;
  std::memcpy(&sb, best->data(), sizeof(sb));
  r.sb = sb;
  r.all_valid = valid == 4;
  return r;
}

std::optional<Superblock> read_superblock(const std::string& d, bool* both) {
  const SuperblockRead r = read_superblock_slots(d);
  if (both) *both = r.all_valid;
  return r.sb;
}

namespace {
// Writes copy `bytes` into slot k of both files, one after the other, each synced.
void write_slots(const std::string& d, int k, const u8* bytes) {
  for (const char* name : kSbFiles) {
    const std::string path = d + name;
    int fd = ::open(path.c_str(), O_WRONLY | O_CLOEXEC | O_DIRECT);
    if (fd < 0 && errno == EINVAL) fd = ::open(path.c_str(), O_WRONLY | O_CLOEXEC);
    if (fd < 0) storage_fatal("open superblock failed: " + path);
    write_all_sync(fd, bytes, kSbSlot, static_cast<off_t>(k * kSbSpacing), path);
    ::close(fd);
  }
}

}  // namespace

void init_superblock_files(const std::string& d) {
  for (const char* name : kSbFiles) {
    const std::string path = d + name;
    const int fd = ::open(path.c_str(), O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0 || ::ftruncate(fd, static_cast<off_t>(kSbFileBytes)) != 0 || ::fsync(fd) != 0) {
      storage_fatal("cannot create superblock file " + path);
    }
    ::close(fd);
  }
  fsync_dir(d);
}

namespace {
u8* encode_superblock(const Superblock& sb_in) {
  Superblock sb = sb_in;
  u8* block = aligned_block(kSbSlot);
  std::memset(block, 0, kSbSlot);
  sb.crc32c = 0;
  std::memcpy(block, &sb, sizeof(sb));
  sb.crc32c = crc32c(block, kSbSlot);
  std::memcpy(block, &sb, sizeof(sb));
  return block;
}
}  // namespace

void write_superblock(const std::string& d, const Superblock& sb) {
  struct stat st;
  for (const char* name : kSbFiles) {
    if (::stat((d + name).c_str(), &st) != 0 || static_cast<u64>(st.st_size) != kSbFileBytes) {
      storage_fatal("superblock file " + d + name + " is missing or has the wrong size");
    }
  }
  u8* block = encode_superblock(sb);
  write_slots(d, static_cast<int>(sb.generation % 2), block);
  std::free(block);
}

void restore_superblock_copies(const std::string& d) {
  const SuperblockRead r = read_superblock_slots(d);
  if (!r.sb) return;
  const auto holds_newest = [&](const std::vector<u8>& b) {
    Superblock sb;
    return !b.empty() && (std::memcpy(&sb, b.data(), sizeof(sb)), sb.generation == r.sb->generation);
  };
  const std::vector<u8>* copy = nullptr;
  for (const auto& file : r.slot) {
    for (const auto& b : file) {
      if (holds_newest(b)) copy = &b;
    }
  }
  const int k = static_cast<int>(r.sb->generation % 2);
  u8* block = aligned_block(kSbSlot);
  std::memcpy(block, copy->data(), kSbSlot);
  for (int f = 0; f < 2; ++f) {
    if (holds_newest(r.slot[f][k])) continue;  // equal bytes, by the read's tie rule
    const std::string path = d + kSbFiles[f];
    const int fd = ::open(path.c_str(), O_WRONLY | O_CLOEXEC);
    if (fd < 0) storage_fatal("open superblock failed: " + path);
    write_all_sync(fd, block, kSbSlot, static_cast<off_t>(k * kSbSpacing), path);
    ::close(fd);
  }
  std::free(block);
}

// ---- Manifest ----------------------------------------------------------------------

namespace {
struct Out {
  std::vector<u8> b;
  template <typename T>
  void put(const T& v) {
    const u8* p = reinterpret_cast<const u8*>(&v);
    b.insert(b.end(), p, p + sizeof(T));
  }
  void bytes(const void* p, std::size_t n) {
    const u8* q = static_cast<const u8*>(p);
    b.insert(b.end(), q, q + n);
  }
};
struct In {
  const std::vector<u8>& b;
  std::size_t off = 0;
  bool ok = true;
  template <typename T>
  T get() {
    T v{};
    if (off + sizeof(T) > b.size()) {
      ok = false;
      return v;
    }
    std::memcpy(&v, b.data() + off, sizeof(T));
    off += sizeof(T);
    return v;
  }
  void bytes(void* p, std::size_t n) {
    if (off + n > b.size()) {
      ok = false;
      return;
    }
    std::memcpy(p, b.data() + off, n);
    off += n;
  }
};
}  // namespace

void write_manifest(const std::string& d, const Manifest& m) {
  Out o;
  o.bytes(kManifestMagic, 8);
  o.put(kFormatVersion);
  o.put(m.seq);
  o.bytes(m.space_uuid.data(), 16);
  o.put(m.n_shards);
  o.put(m.slots.epoch);
  o.put(m.slots.n_shards);
  o.bytes(m.slots.owner.data(), sizeof(u16) * kSlots);
  o.put(static_cast<u32>(m.start_lsn.size()));
  for (u64 l : m.start_lsn) o.put(l);
  o.put(static_cast<u32>(m.types.size()));
  for (const auto& t : m.types) {
    o.put(t.type_id);
    o.put(t.schema_ver);
    o.put(static_cast<u16>(t.name.size()));
    o.bytes(t.name.data(), t.name.size());
  }
  o.put(static_cast<u32>(m.parts.size()));
  for (const auto& p : m.parts) {
    o.put(p.stream);
    o.put(p.objects);
    o.put(p.bytes);
  }
  o.put(crc32c(o.b.data(), o.b.size()));

  std::string dir = ckpt_dir(d, m.seq);
  std::string tmp = dir + "/manifest.tmp", fin = dir + "/manifest";
  int fd = ::open(tmp.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  if (fd < 0) storage_fatal("open manifest failed");
  write_all_sync(fd, o.b.data(), o.b.size(), 0, tmp);
  ::close(fd);
  if (::rename(tmp.c_str(), fin.c_str()) != 0) storage_fatal("rename manifest failed");
  fsync_dir(dir);
}

std::optional<Manifest> read_manifest(const std::string& d, u64 seq) {
  std::vector<u8> b;
  if (!read_file(ckpt_dir(d, seq) + "/manifest", b) || b.size() < 12) return std::nullopt;
  u32 stored;
  std::memcpy(&stored, b.data() + b.size() - 4, 4);
  if (crc32c(b.data(), b.size() - 4) != stored) return std::nullopt;
  In in{b};
  char magic[8] = {};
  in.bytes(magic, 8);
  if (std::memcmp(magic, kManifestMagic, 8) != 0 || in.get<u16>() != kFormatVersion) {
    return std::nullopt;
  }
  Manifest m;
  m.seq = in.get<u64>();
  in.bytes(m.space_uuid.data(), 16);
  m.n_shards = in.get<u16>();
  m.slots.epoch = in.get<u32>();
  m.slots.n_shards = in.get<u16>();
  in.bytes(m.slots.owner.data(), sizeof(u16) * kSlots);
  m.start_lsn.resize(in.get<u32>());
  for (auto& l : m.start_lsn) l = in.get<u64>();
  m.types.resize(in.get<u32>());
  for (auto& t : m.types) {
    t.type_id = in.get<u32>();
    t.schema_ver = in.get<u16>();
    t.name.resize(in.get<u16>());
    in.bytes(t.name.data(), t.name.size());
  }
  m.parts.resize(in.get<u32>());
  for (auto& p : m.parts) {
    p.stream = in.get<u16>();
    p.objects = in.get<u64>();
    p.bytes = in.get<u64>();
  }
  if (!in.ok || in.off != b.size() - 4) return std::nullopt;
  return m;
}

// ---- Reading -------------------------------------------------------------------------

namespace {

WalRecord record_at(const std::vector<u8>& buf, std::size_t off) {
  WalRecord r;
  std::memcpy(&r, buf.data() + off, sizeof(r));
  return r;
}

// Both readers walk segments here, so catch-up never ships a group recovery
// drops (AFR-R-33).
class SegmentWalk {
 public:
  SegmentWalk(const std::vector<u8>& buf, u64 expected) : buf_(buf), expected_(expected) {}
  // false at the end, with `group` holding any group cut off there.
  bool next_group(std::vector<std::size_t>& group) {
    group.clear();
    while (off_ + sizeof(WalRecord) <= buf_.size()) {
      const u32 len = check_record(buf_.data() + off_, buf_.size() - off_);
      Frame f;
      if (len == 0 && check_frame(buf_.data() + off_, buf_.size() - off_, &f) != 0) {
        off_ += kFrameSize;
        continue;
      }
      if (len == 0) {
        // A whole zero block is the unwritten rest of the segment: flushes
        // are block-padded and only one is in flight per stream, so nothing
        // written can follow it.
        if (off_ % kBlock == 0 && all_zero(buf_.data() + off_, std::min(off_ + kBlock, buf_.size()) - off_)) break;
        // Zero padding to the end of a flushed block: skip to the next block.
        const std::size_t block_end = (off_ / kBlock + 1) * kBlock;
        if (!all_zero(buf_.data() + off_, std::min(block_end, buf_.size()) - off_)) {
          torn_ = true;
          break;
        }
        off_ = block_end;
        continue;
      }
      const WalRecord r = record_at(buf_, off_);
      if (expected_ != 0 && r.lsn != expected_) {
        torn_ = true;  // hole: the rest of this segment was never acknowledged
        break;
      }
      expected_ = r.lsn + 1;
      group.push_back(off_);
      off_ += len;
      // One op's records are flushed together, so a group never spans segments.
      if (!(r.flags & kRecGroupNext)) return true;
    }
    stop_ = off_;
    off_ = buf_.size();
    return false;
  }
  bool torn() const { return torn_; }
  // Where the walk stopped: every byte before it is checked or zero.
  std::size_t stop() const { return stop_; }
  u64 expected() const { return expected_; }

 private:
  const std::vector<u8>& buf_;
  std::size_t off_ = kBlock;
  std::size_t stop_ = 0;
  u64 expected_;
  bool torn_ = false;
};

// AFR-D-02 (docs/AFR_D02_END_OF_LOG_DESIGN.md 5.2 step 1). Only one flush is
// in flight per stream, so a frame of this segment whose flush starts above
// the end of the log `e` proves every LSN below that start was durable: the
// missing records are damage, not a torn tail. The whole segment is searched,
// since the walk can step over such a frame before it stops.
void refuse_lost_flushes(const std::vector<u8>& buf, u64 nonce, u64 e, const std::string& path) {
  for (std::size_t at = kBlock; at + kFrameSize <= buf.size(); at += 8) {
    u32 len;
    std::memcpy(&len, buf.data() + at + 4, 4);
    Frame f;
    if (len != kFrameSize || check_frame(buf.data() + at, buf.size() - at, &f) == 0) continue;
    if (f.nonce == nonce && f.last_lsn >= f.first_lsn && f.first_lsn > e) {
      storage_fatal("acknowledged WAL records missing from LSN " + std::to_string(e) + " (frame for LSN " +
                    std::to_string(f.first_lsn) + " at offset " + std::to_string(at) + "): " + path);
    }
  }
}

// FM-6: a watermark write for LSN W >= e that landed on the log instead of
// its file leaves the file behind the acknowledged end; any one sector of it,
// past where the walk stopped and under the file's key, is the trace. Sectors
// inside valid records are payload.
void refuse_misdirected_watermark(const std::vector<u8>& buf, std::size_t stop, u16 stream, const Uuid& uuid,
                                  const Uuid& key, u64 e, const std::string& path) {
  for (std::size_t at = stop / kWatermarkSector * kWatermarkSector; at + kWatermarkSector <= buf.size();
       at += kWatermarkSector) {
    WatermarkSlot w;
    if (watermark_sector_ok(buf.data() + at, &w) && w.stream == stream && w.lsn >= e &&
        std::memcmp(w.space_uuid, uuid.data(), 16) == 0 && std::memcmp(w.key, key.data(), 16) == 0) {
      storage_fatal("a WAL watermark sector (LSN " + std::to_string(w.lsn) + ") inside a WAL segment at offset " +
                    std::to_string(at) + ": " + path);
    }
  }
}

}  // namespace

StreamScan scan_stream(const std::string& d, u16 stream, u64 from_lsn, const Uuid& uuid,
                       const RecordFn& fn, bool synced) {
  StreamScan out;
  std::vector<u64> segs = list_segments(d, stream);
  u64 wm = 0, wm_gen = 0;
  Uuid wm_key{};
  const WatermarkRead wm_read = synced ? read_watermark(d, stream, uuid, &wm, &wm_gen, &wm_key) : WatermarkRead::OK;
  u64 expected = 0;  // next LSN the stream must continue with; 0 = not started
  std::vector<u8> buf;
  std::vector<std::size_t> group;
  u64 seg_first = 0;  // first LSN of the last segment read
  // Covered entirely by the checkpoint: a later real segment (not a stray
  // under a segment name, AFR-R-48) starts at or before from_lsn. Not read.
  auto covered = [&](std::size_t si) {
    for (std::size_t j = si + 1; j < segs.size() && segs[j] <= from_lsn; ++j) {
      if (segment_header_ok(d, stream, segs[j], uuid)) return true;
    }
    return false;
  };
  for (std::size_t si = 0; si < segs.size(); ++si) {
    if (covered(si)) continue;
    std::string path = segment_path(d, stream, segs[si]);
    if (!read_file(path, buf)) storage_fatal("cannot read WAL segment " + path);
    FileHeader h{};
    if (buf.size() >= sizeof(h)) std::memcpy(&h, buf.data(), sizeof(h));
    if (buf.size() < kBlock || !header_ok(h, kWalMagic, stream, uuid)) {
      // A crash while creating the newest segment leaves it empty or zero.
      if (si + 1 == segs.size() && all_zero(buf.data(), buf.size())) break;
      FileHeader c = h;
      c.crc32c = 0;
      if (std::memcmp(h.magic, kWalMagic, 8) == 0 && crc32c(&c, sizeof(c)) == h.crc32c && h.format != kFormatVersion) {
        storage_fatal("WAL segment has format " + std::to_string(h.format) + ", this build reads only " +
                      std::to_string(kFormatVersion) + ": " + path);
      }
      storage_fatal("bad WAL segment header: " + path);
    }
    if (expected != 0 && h.first_lsn != expected) {
      storage_fatal("WAL gap before segment (spec C4): " + path);
    }
    seg_first = h.first_lsn;
    SegmentWalk w(buf, expected);
    while (true) {
      const bool whole = w.next_group(group);
      if (group.empty()) break;
      if (out.last_lsn == 0 && from_lsn > 0 && record_at(buf, group.front()).lsn > from_lsn) {
        storage_fatal("WAL missing records before " + path);
      }
      const WalRecord last = record_at(buf, group.back());
      out.last_lsn = last.lsn;
      out.last_crc = last.crc32c;
      if (!whole) {
        for (std::size_t at : group) out.holes.push_back(record_at(buf, at).lsn);
        break;
      }
      for (std::size_t at : group) {
        const WalRecord g = record_at(buf, at);
        if (g.lsn < from_lsn) continue;
        if (out.first_lsn == 0) out.first_lsn = g.lsn;
        ++out.records;
        out.bytes += g.total_len;
        fn(g, buf.data() + at + sizeof(WalRecord));
      }
    }
    if (w.torn()) ++out.torn_tails;
    expected = w.expected();
    if (synced) {
      const u64 e = expected != 0 ? expected : h.first_lsn;
      refuse_lost_flushes(buf, h.seq, e, path);
      if (wm_read == WatermarkRead::OK) refuse_misdirected_watermark(buf, w.stop(), stream, uuid, wm_key, e, path);
    }
  }
  if (synced) {
    const u64 next = expected != 0 ? expected : seg_first != 0 ? seg_first : std::max<u64>(from_lsn, 1);
    switch (wm_read) {
      case WatermarkRead::MISSING:
        if (!segs.empty()) storage_fatal("WAL watermark missing: " + watermark_path(d, stream));
        break;
      case WatermarkRead::DAMAGED:
        if (!segs.empty()) storage_fatal("damaged WAL watermark: " + watermark_path(d, stream));
        break;
      case WatermarkRead::OK:
        if (wm >= next) {
          storage_fatal("acknowledged WAL records missing from LSN " + std::to_string(next) + " (watermark " +
                        std::to_string(wm) + "): " + stream_dir(d, stream));
        }
        break;
    }
  }
  return out;
}

bool read_stream_range(const std::string& d, u16 stream, u64 from_lsn, u64 to_lsn,
                       const Uuid& uuid, const std::function<bool(const u8*, u32)>& fn,
                       const std::function<bool()>& stop) {
  if (from_lsn >= to_lsn) return true;
  auto stopped = [&] { return stop && stop(); };
  bool failed = false;
  std::vector<u64> segs = list_segments(d, stream, &failed);
  if (failed) return false;
  u64 next = from_lsn;
  std::vector<u8> buf;
  std::vector<std::size_t> group;
  for (std::size_t si = 0; si < segs.size() && next < to_lsn; ++si) {
    if (si + 1 < segs.size() && segs[si + 1] <= next) continue;  // all before `next`
    if (segs[si] > next) return false;  // the segment holding `next` is gone
    if (!read_file(segment_path(d, stream, segs[si]), buf, SIZE_MAX, stopped)) return false;  // or deleted
    FileHeader h{};
    if (buf.size() < kBlock) return false;
    std::memcpy(&h, buf.data(), sizeof(h));
    if (!header_ok(h, kWalMagic, stream, uuid)) return false;
    SegmentWalk w(buf, 0);
    u32 seen = 0;
    while (next < to_lsn) {
      const bool whole = w.next_group(group);
      if ((seen += static_cast<u32>(group.size())) >= 1024) {
        seen = 0;
        if (stopped()) return false;
      }
      for (std::size_t at : group) {
        const WalRecord r = record_at(buf, at);
        if (r.lsn < next || r.lsn >= to_lsn) continue;
        if (!whole || r.lsn != next) return false;  // a group recovery drops, or a hole
        if (!fn(buf.data() + at, r.total_len)) return false;
        ++next;
      }
      if (!whole) break;
    }
  }
  return next >= to_lsn;
}

u64 scan_part(const std::string& d, u64 seq, u16 stream, const Uuid& uuid, const RecordFn& fn) {
  std::string path = part_path(d, seq, stream);
  std::vector<u8> buf;
  if (!read_file(path, buf)) storage_fatal("missing checkpoint part: " + path);
  FileHeader h{};
  if (buf.size() < kBlock) storage_fatal("short checkpoint part: " + path);
  std::memcpy(&h, buf.data(), sizeof(h));
  if (!header_ok(h, kCkptMagic, stream, uuid) || h.seq != seq) {
    storage_fatal("bad checkpoint part header: " + path);
  }
  u64 n = 0;
  std::size_t off = kBlock;
  while (off < buf.size()) {
    u32 len = check_record(buf.data() + off, buf.size() - off);
    if (len == 0) storage_fatal("corrupt checkpoint part: " + path);
    WalRecord r;
    std::memcpy(&r, buf.data() + off, sizeof(r));
    if (r.rec_type != static_cast<u16>(RecType::IMAGE)) storage_fatal("non-image in part: " + path);
    fn(r, buf.data() + off + sizeof(WalRecord));
    ++n;
    off += len;
  }
  return n;
}

// ---- WAL writer -------------------------------------------------------------------

WalStream::WalStream(const WalConfig& cfg, u16 stream, u64 next_lsn)
    : cfg_(cfg), stream_(stream), next_lsn_(next_lsn), durable_lsn_(next_lsn - 1) {
  if (cfg_.max_active_bytes < kWalActiveInitial || cfg_.max_active_bytes > kWalActiveHardMax) {
    storage_fatal("WAL max_active_bytes " + std::to_string(cfg_.max_active_bytes) + " outside [" +
                  std::to_string(kWalActiveInitial) + ", " + std::to_string(kWalActiveHardMax) + "]");
  }
  active_cap_ = flushing_cap_ = static_cast<u32>(kWalActiveInitial);  // fits the largest record (1 MiB payload)
  // Each buffer has room in front for the flush's opening frame, so the
  // write starts block-aligned; the closing frame and padding fit behind.
  active_ = aligned_block(active_cap_ + kBlock) + kFrameSize;
  flushing_ = aligned_block(flushing_cap_ + kBlock) + kFrameSize;
  make_dirs(stream_dir(cfg_.data_dir, stream_));
  open_watermark();
  // Recovery found no valid record at or after next_lsn, so a segment that
  // already carries this name holds only a header, zeros or an unacknowledged
  // tail (a crash right after a rollover, or a restart with no writes since
  // the last one). Replace it rather than tripping over O_EXCL.
  ::unlink(segment_path(cfg_.data_dir, stream_, next_lsn_).c_str());
  open_segment(next_lsn_);
}

WalStream::~WalStream() {
  if (fd_ >= 0) ::close(fd_);
  if (wm_fd_ >= 0) ::close(wm_fd_);
  std::free(wm_buf_);
  std::free(active_ - kFrameSize);
  std::free(flushing_ - kFrameSize);
}

// Before the first segment: a stream with segments always has a watermark.
// Records recovered above it become durable here, so it is raised to them
// before anything is served.
void WalStream::open_watermark() {
  const std::string path = watermark_path(cfg_.data_dir, stream_);
  const u64 end = next_lsn_ - 1;
  u64 w = 0;
  const WatermarkRead got = read_watermark(cfg_.data_dir, stream_, cfg_.uuid, &w, &wm_gen_, &wm_key_);
  // Without a segment nothing is acknowledged, and a crash inside the
  // file's creation leaves it damaged: it is made again.
  if (got != WatermarkRead::OK && !list_segments(cfg_.data_dir, stream_).empty()) {
    storage_fatal((got == WatermarkRead::MISSING ? "WAL watermark missing: " : "damaged WAL watermark: ") + path);
  }
  if (got == WatermarkRead::OK && w > end && cfg_.sync) {
    storage_fatal("WAL watermark " + std::to_string(w) + " above the recovered end " + std::to_string(end) + ": " + path);
  }
  const bool fresh = got != WatermarkRead::OK;
  if (fresh) {
    wm_key_ = random_uuid();
    create_watermark(cfg_.data_dir, stream_, cfg_.uuid, end, &wm_key_);
    wm_gen_ = 2;
  }
  if (cfg_.direct) wm_fd_ = ::open(path.c_str(), O_RDWR | O_CLOEXEC | O_DIRECT);
  if (wm_fd_ < 0) wm_fd_ = ::open(path.c_str(), O_RDWR | O_CLOEXEC);
  if (wm_fd_ < 0) storage_fatal("open WAL watermark failed: " + path);
  wm_buf_ = aligned_block(kBlock);
  if (!fresh && w != end) {
    ++wm_gen_;
    encode_watermark(wm_buf_, stream_, cfg_.uuid, wm_key_, wm_gen_, end);
    write_all_sync(wm_fd_, wm_buf_, kBlock, static_cast<off_t>((wm_gen_ % 2) * kBlock), path);
  }
}

void WalStream::submit_watermark() {
  wm_lsn_ = wm_pending_;
  wm_pending_ = 0;
  wm_inflight_ = true;
  ++wm_gen_;
  encode_watermark(wm_buf_, stream_, cfg_.uuid, wm_key_, wm_gen_, wm_lsn_);
  sri_write(wm_fd_, (wm_gen_ % 2) * kBlock, wm_buf_, kBlock, cfg_.sync, &WalStream::watermark_done, this);
}

void WalStream::watermark_done(void* ctx, int result) {
  auto* w = static_cast<WalStream*>(ctx);
  if (result != static_cast<int>(kBlock)) {
    errno = result < 0 ? -result : EIO;
    storage_fatal("WAL watermark write failed (spec C7: fail-stop)");
  }
  w->wm_inflight_ = false;
  w->durable_lsn_ = w->wm_lsn_;
  if (w->on_durable) w->on_durable(w->on_durable_ctx);
  if (w->wm_pending_ != 0 && !w->wm_inflight_) w->submit_watermark();
}

void WalStream::open_segment(u64 first_lsn) {
  if (fd_ >= 0) ::close(fd_);
  std::string path = segment_path(cfg_.data_dir, stream_, first_lsn);
  // O_EXCL: a segment name is a first LSN and is never reused, so an
  // existing file means two writers or a bug.
  int flags = O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC;
  fd_ = -1;
  if (cfg_.direct) {
    fd_ = ::open(path.c_str(), flags | O_DIRECT, 0644);
    if (fd_ < 0 && errno == EINVAL) {
      ::unlink(path.c_str());  // the filesystem refused O_DIRECT; use buffered I/O
    }
  }
  direct_ = fd_ >= 0;
  if (fd_ < 0) fd_ = ::open(path.c_str(), flags, 0644);
  if (fd_ < 0) storage_fatal("create WAL segment failed: " + path);
  lock_ring_file(fd_, path);
  // Reserve the space so steady-state writes do not extend the file. Only
  // the first segment and rollovers that find no spare come through here.
  if (::fallocate(fd_, 0, 0, static_cast<off_t>(cfg_.segment_bytes)) != 0 &&
      ::ftruncate(fd_, static_cast<off_t>(cfg_.segment_bytes)) != 0) {
    storage_fatal("size WAL segment failed: " + path);
  }
  u8* block = aligned_block(kBlock);
  std::memset(block, 0, kBlock);
  nonce_ = new_nonce();
  FileHeader h = make_header(kWalMagic, stream_, nonce_, first_lsn, cfg_.uuid);
  std::memcpy(block, &h, sizeof(h));
  write_all_sync(fd_, block, kBlock, 0, path);
  std::free(block);
  if (::fsync(fd_) != 0) storage_fatal("fsync WAL segment failed: " + path);
  fsync_dir(stream_dir(cfg_.data_dir, stream_));
  seg_off_ = kBlock;
  ++stats_.segments;
}

u64 WalStream::grown_capacity(u64 cap, u64 len, u64 extra, u64 max) {
  // Checked by subtraction, so no sum is ever formed that could wrap, for
  // any u64 inputs.
  if (len > max || extra > max - len || kBlock > max - len - extra) return 0;
  const u64 need = len + extra + kBlock;  // <= max
  if (cap > max) return max;  // never in WalStream (caps start at 2 MiB <= max): clamp anyway
  if (cap == 0) cap = 1;
  while (cap < need) {
    if (cap > max / 2) return max;  // the next doubling would pass max: max fits need
    cap *= 2;
  }
  return cap;
}

void WalStream::ensure_capacity(u64 extra) {
  if (u64{active_len_} + extra + kBlock <= active_cap_) return;  // extra < 2^32 + 64 here (both callers): the sum stays below 2^34
  const u64 cap64 = grown_capacity(active_cap_, active_len_, extra, cfg_.max_active_bytes);
  if (cap64 == 0) {
    // Fail-stop (spec C7) before anything changes: growing would pass the
    // supported maximum, and past it the u32 sizes would wrap.
    storage_fatal("WAL stream " + std::to_string(stream_) + ": active buffer would exceed its supported maximum (" +
                  std::to_string(active_len_) + " buffered + " + std::to_string(extra) + " + padding > " +
                  std::to_string(cfg_.max_active_bytes) + " bytes)");
  }
  const u32 cap = static_cast<u32>(cap64);
  u8* bigger = aligned_block(std::size_t{cap} + kBlock) + kFrameSize;
  std::memcpy(bigger, active_, active_len_);
  std::free(active_ - kFrameSize);
  active_ = bigger;
  active_cap_ = cap;
}

u64 WalStream::append(RecType type, u32 type_id, const ObjectID& id, u64 version, u16 schema_ver,
                      const u8* payload, u32 payload_len, u16 flags) {
  // Wide: record_size() in u32 would wrap for a payload near 4 GiB.
  const u64 size64 = (u64{sizeof(WalRecord)} + payload_len + 7u) & ~u64{7};
  ensure_capacity(size64);  // fail-stop if it cannot fit: size64 <= max < 2^32 below
  const u32 size = static_cast<u32>(size64);
  u64 lsn = next_lsn_++;
  encode_record(active_ + active_len_, type, lsn, type_id, id, version, schema_ver, payload,
                payload_len, flags);
  if (active_len_ == 0) {
    active_first_lsn_ = lsn;
    active_since_ns_ = sri_now_ns();
  }
  active_len_ += size;
  if (active_len_ > stats_.active_bytes_peak) stats_.active_bytes_peak = active_len_;
  active_last_lsn_ = lsn;
  group_open_ = flags & kRecGroupNext;
  ++stats_.records;
  stats_.record_bytes += size;
  return lsn;
}

bool WalStream::append_raw(const u8* rec) {
  WalRecord h;
  std::memcpy(&h, rec, sizeof(h));
  if (h.lsn != next_lsn_) return false;
  ensure_capacity(h.total_len);  // fail-stop if it cannot fit
  std::memcpy(active_ + active_len_, rec, h.total_len);
  ++next_lsn_;
  if (active_len_ == 0) {
    active_first_lsn_ = h.lsn;
    active_since_ns_ = sri_now_ns();
  }
  active_len_ += h.total_len;
  if (active_len_ > stats_.active_bytes_peak) stats_.active_bytes_peak = active_len_;
  active_last_lsn_ = h.lsn;
  group_open_ = h.flags & kRecGroupNext;
  ++stats_.records;
  stats_.record_bytes += h.total_len;
  return true;
}

bool WalStream::poll(u64 now_ns, bool force) {
  if (!inflight_ && active_len_ > 0 &&
      (force || active_len_ >= cfg_.flush_bytes ||
       now_ns - active_since_ns_ >= u64{cfg_.group_commit_us} * 1000)) {
    if (group_open_) {
      storage_fatal("WAL stream " + std::to_string(stream_) + ": flush inside an atomic group (LSN " +
                    std::to_string(active_last_lsn_) + " continues)");
    }
    start_flush();
  }
  return active_len_ > 0;
}

void WalStream::start_flush() {
  if (on_flush) on_flush(on_flush_ctx, active_, active_len_, active_first_lsn_, active_last_lsn_);
  const u32 used = kFrameSize + active_len_ + kFrameSize;
  const u32 padded = (used + kBlock - 1) / kBlock * kBlock;
  if (seg_off_ > kBlock && seg_off_ + padded > cfg_.segment_bytes) {
    u64 t0 = sri_now_ns();
    if (!take_spare(active_first_lsn_)) {
      open_segment(active_first_lsn_);
      ++stats_.segment_opens;
    }
    stats_.rollover_us_max = std::max(stats_.rollover_us_max, (sri_now_ns() - t0) / 1000);
  }
  const Frame f{active_first_lsn_, active_last_lsn_, nonce_};
  encode_frame(active_ - kFrameSize, f);
  encode_frame(active_ + active_len_, f);
  std::memset(active_ - kFrameSize + used, 0, padded - used);
  std::swap(active_, flushing_);
  std::swap(active_cap_, flushing_cap_);
  flushing_last_lsn_ = active_last_lsn_;
  active_len_ = 0;
  inflight_ = true;
  u64 off = seg_off_;
  u8* buf = flushing_ - kFrameSize;
  u32 len = padded;
  flushing_len_ = len;
  flushing_done_ = 0;
  writes_inflight_ = (len + kMaxWalWrite - 1) / kMaxWalWrite;
  seg_off_ += padded;
  stats_.written_bytes += len;
  ++stats_.flushes;
  flush_start_ns_ = sri_now_ns();
  for (u32 at = 0; at < len; at += kMaxWalWrite) {
    const u32 n = std::min(len - at, kMaxWalWrite);
    stats_.write_bytes_max = std::max<u64>(stats_.write_bytes_max, n);
    sri_write(fd_, off + at, buf + at, n, cfg_.sync, &WalStream::flush_done, this);
  }
}

bool WalStream::take_spare(u64 first_lsn) {
  if (cfg_.spares == nullptr) return false;
  bool direct = false;
  int fd = cfg_.spares->take(stream_, &direct);
  if (fd < 0) {
    cfg_.spares->request(stream_);  // not ready yet: create this one here
    return false;
  }
  // HeaderFirst (docs/AFR_001_D02_RESTART_RESEED_NOTE.md B.2): the header is
  // durable before the name, and the name before any record, so a crash can
  // never leave records in a file that recovery would not adopt.
  const std::string spare = spare_path(cfg_.data_dir, stream_);
  std::string path = segment_path(cfg_.data_dir, stream_, first_lsn);
  u8* block = aligned_block(kBlock);
  std::memset(block, 0, kBlock);
  const u64 nonce = new_nonce();
  FileHeader h = make_header(kWalMagic, stream_, nonce, first_lsn, cfg_.uuid);
  std::memcpy(block, &h, sizeof(h));
  write_all_sync(fd, block, kBlock, 0, spare);
  std::free(block);
  if (::renameat2(AT_FDCWD, spare.c_str(), AT_FDCWD, path.c_str(), RENAME_NOREPLACE) != 0) {
    storage_fatal("rename WAL spare failed: " + path);
  }
  fsync_dir(stream_dir(cfg_.data_dir, stream_));
  // Only now may the preparer reuse the spare name.
  cfg_.spares->request(stream_);
  ::close(fd_);
  fd_ = fd;
  direct_ = direct;
  nonce_ = nonce;
  seg_off_ = kBlock;
  ++stats_.segments;
  ++stats_.spares_used;
  return true;
}

// ---- Segment preparer -----------------------------------------------------------

std::string spare_path(const std::string& d, u16 stream) { return stream_dir(d, stream) + "/spare.tmp"; }

SegmentPreparer::SegmentPreparer(const std::string& data_dir, u16 streams, u64 segment_bytes,
                                 bool direct)
    : dir_(data_dir), segment_bytes_(segment_bytes), direct_(direct),
      slots_(new Slot[streams]), n_(streams) {
  thread_ = std::thread([this] { run(); });
}

SegmentPreparer::~SegmentPreparer() {
  {
    std::lock_guard<std::mutex> g(mu_);
    stop_ = true;
  }
  cv_.notify_one();
  thread_.join();
  for (u16 s = 0; s < n_; ++s) {
    int fd = slots_[s].fd.exchange(-1);
    if (fd >= 0) ::close(fd);  // the file stays as an unused spare
  }
}

namespace {
void (*g_spare_prepared_hook)(u16) = nullptr;
void (*g_spare_check_hook)(u16) = nullptr;
}

void debug_on_spare_prepared(void (*fn)(u16 stream)) { g_spare_prepared_hook = fn; }
void debug_on_spare_check(void (*fn)(u16 stream)) { g_spare_check_hook = fn; }

int SegmentPreparer::take(u16 stream, bool* direct) {
  Slot& sl = slots_[stream];
  // A request made while this spare was being prepared must not outlive the
  // take, or the preparer would replace spare.tmp before the shard renames it.
  sl.wanted.store(false);
  int fd = sl.fd.exchange(-1);
  if (fd >= 0) *direct = sl.direct.load(std::memory_order_relaxed);
  return fd;
}

void SegmentPreparer::request(u16 stream) {
  if (!slots_[stream].wanted.exchange(true)) {
    std::lock_guard<std::mutex> g(mu_);
    cv_.notify_one();
  }
}

void SegmentPreparer::run() {
  std::unique_lock<std::mutex> lk(mu_);
  while (!stop_) {
    bool did = false;
    for (u16 s = 0; s < n_ && !stop_; ++s) {
      Slot& sl = slots_[s];
      const bool empty = sl.fd.load() < 0;
      if (g_spare_check_hook) g_spare_check_hook(s);
      if (empty && sl.wanted.load()) {
        lk.unlock();
        prepare(s);
        lk.lock();
        did = true;
      }
    }
    if (!did) cv_.wait(lk);
  }
}

void SegmentPreparer::prepare(u16 stream) {
  Slot& sl = slots_[stream];
  std::string path = spare_path(dir_, stream);
  make_dirs(stream_dir(dir_, stream));
  ::unlink(path.c_str());  // a leftover spare from an earlier run
  int flags = O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC;
  int fd = -1;
  if (direct_) {
    fd = ::open(path.c_str(), flags | O_DIRECT, 0644);
    if (fd < 0 && errno == EINVAL) ::unlink(path.c_str());
  }
  bool direct = fd >= 0;
  if (fd < 0) fd = ::open(path.c_str(), flags, 0644);
  if (fd < 0) storage_fatal("create WAL spare failed: " + path);
  lock_ring_file(fd, path);
  if (::fallocate(fd, 0, 0, static_cast<off_t>(segment_bytes_)) != 0 &&
      ::ftruncate(fd, static_cast<off_t>(segment_bytes_)) != 0) {
    storage_fatal("size WAL spare failed: " + path);
  }
  if (::fsync(fd) != 0) storage_fatal("fsync WAL spare failed: " + path);
  fsync_dir(stream_dir(dir_, stream));
  sl.direct.store(direct, std::memory_order_relaxed);
  sl.wanted.store(false);
  if (g_spare_prepared_hook) g_spare_prepared_hook(stream);
  sl.fd.store(fd);
}

u64 spare_taken_for(const std::string& d, u16 stream, const Uuid& uuid) {
  const std::string path = spare_path(d, stream);
  int fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  if (fd < 0) {
    if (errno == ENOENT) return 0;
    storage_fatal("cannot open WAL spare " + path);
  }
  auto read_at = [&](u8* to, std::size_t len, u64 off) {
    std::size_t have = 0;
    while (have < len) {
      const ssize_t n = ::pread(fd, to + have, len - have, static_cast<off_t>(off + have));
      if (n < 0 && errno == EINTR) continue;
      if (n < 0) storage_fatal("cannot read WAL spare " + path);
      if (n == 0) break;
      have += static_cast<std::size_t>(n);
    }
    return have;
  };
  FileHeader h{};
  read_at(reinterpret_cast<u8*>(&h), sizeof(h), 0);
  if (header_ok(h, kWalMagic, stream, uuid) && h.first_lsn != 0) {
    ::close(fd);
    const std::string to = segment_path(d, stream, h.first_lsn);
    struct stat st{};
    if (::lstat(to.c_str(), &st) == 0) storage_fatal("WAL spare names an existing segment: " + to);
    if (errno != ENOENT) storage_fatal("cannot check WAL segment " + to);
    return h.first_lsn;
  }
  FileHeader c = h;
  c.crc32c = 0;
  if (std::memcmp(h.magic, kWalMagic, 8) == 0 && crc32c(&c, sizeof(c)) == h.crc32c) {
    storage_fatal("WAL spare has a header for another stream, space or format: " + path);
  }
  // Records reach a spare only after its header and name are durable, and a
  // crash during the take can tear only the header block, so any data after
  // it takes a fault. SEEK_DATA skips unwritten extents where supported.
  std::vector<u8> buf(1u << 20);
  u64 off = kBlock;
  for (;;) {
    const off_t at = ::lseek(fd, static_cast<off_t>(off), SEEK_DATA);
    if (at < 0 && errno == ENXIO) break;
    if (at >= 0) off = static_cast<u64>(at);
    const std::size_t n = read_at(buf.data(), buf.size(), off);
    if (n == 0) break;
    for (std::size_t k = 0; k < n; ++k) {
      if (buf[k] != 0) storage_fatal("WAL spare holds data but no valid header: " + path);
    }
    off += n;
  }
  ::close(fd);
  return 0;
}

void adopt_spare(const std::string& d, u16 stream, u64 first_lsn) {
  const std::string to = segment_path(d, stream, first_lsn);
  if (::renameat2(AT_FDCWD, spare_path(d, stream).c_str(), AT_FDCWD, to.c_str(), RENAME_NOREPLACE) != 0) {
    storage_fatal("adopt WAL spare failed: " + to);
  }
  fsync_dir(stream_dir(d, stream));
}

void WalStream::flush_done(void* ctx, int result) {
  auto* w = static_cast<WalStream*>(ctx);
  if (result >= 0) w->flushing_done_ += static_cast<u32>(result);
  if (result < 0 || (--w->writes_inflight_ == 0 && w->flushing_done_ != w->flushing_len_)) {
    errno = result < 0 ? -result : EIO;
    storage_fatal("WAL write failed (spec C7: fail-stop)");
  }
  if (w->writes_inflight_ > 0) return;
  w->inflight_ = false;
  u64 us = (sri_now_ns() - w->flush_start_ns_) / 1000;
  ++w->stats_.flush_us_log2[std::min(23, us == 0 ? 0 : 63 - __builtin_clzll(us))];
  w->stats_.flush_us_max = std::max(w->stats_.flush_us_max, us);
  w->stats_.flush_us_ewma.add(us);
  w->wm_pending_ = w->flushing_last_lsn_;
  if (!w->wm_inflight_) w->submit_watermark();
}

u64 lease_high_water(const std::string& dir, const Superblock& sb) {
  u64 hw = std::max(sb.lease_hi, sb.next_lease);
  Uuid u;
  std::memcpy(u.data(), sb.space_uuid, 16);
  const auto seen = [&](const WalRecord& r, const u8*) {
    if (r.id.lease() >= kFirstBlockLease) hw = std::max(hw, r.id.lease() + 1);
  };
  if (sb.active_ckpt != 0) {
    const std::optional<Manifest> m = read_manifest(dir, sb.active_ckpt);
    if (!m || m->seq != sb.active_ckpt || m->space_uuid != u) {
      throw std::runtime_error("superblock names a checkpoint with no valid manifest in " + dir);
    }
    for (const auto& p : m->parts) {
      if (scan_part(dir, m->seq, p.stream, u, seen) != p.objects) {
        throw std::runtime_error("checkpoint part object count mismatch in " + dir);
      }
    }
  }
  // A reclaimed segment is gone, so the scan starts where the oldest begins.
  for (u16 s : list_streams(dir)) {
    const std::vector<u64> segs = list_segments(dir, s);
    if (!segs.empty()) scan_stream(dir, s, std::max<u64>(segs.front(), 1), u, seen);
  }
  return hw;
}

}  // namespace snc
