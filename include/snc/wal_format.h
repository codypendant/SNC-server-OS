// Persistent formats (spec section 12): superblock, WAL segment header, WAL
// and checkpoint records. Little-endian, fixed-width, CRC-32C protected.
#pragma once

#include "snc/object_id.h"

namespace snc {

inline constexpr u32 kBlock = 4096;
inline constexpr u16 kFormatVersion = 2;

u32 crc32c(const void* data, std::size_t len, u32 seed = 0);

// Superblock: two 4 KiB copies, written alternately; the valid copy with the
// highest generation wins.
struct Superblock {
  char magic[8];      // "SNCSUPR1"
  u16 format;
  u16 flags;          // kSbRoleTracked; 0 before it existed (and older binaries keep what they read)
  u32 crc32c;         // over the 4 KiB block with this field zeroed
  u64 generation;
  u8 space_uuid[16];
  u64 next_lease;     // section 1
  u64 active_ckpt;    // checkpoint sequence, 0 = none yet
  u64 term;           // replication term: +1 at each promotion (docs/REPLICATION.md)
  // The block of mint leases this node holds from the control plane,
  // [lease_lo, lease_hi), next_lease inside it (docs/CONTROL_PLANE.md
  // section 11). 0, 0: none; leases come from this space's own counter
  // (superblocks written before blocks existed read as that).
  u64 lease_lo;
  u64 lease_hi;
  // The identity of the authority those blocks came from (0: none yet;
  // superblocks from before it read as 0). Blocks from any other are
  // refused (docs/AFR_LEASE_REUSE.md 7.7).
  u64 lease_authority;
};
static_assert(sizeof(Superblock) == 88);
// Lease blocks start here, above any lease a space's own counter reaches.
inline constexpr u64 kFirstBlockLease = u64{1} << 32;
// The data directory keeps DIR/role (docs/MIGRATION_FAIL_CLOSED.md 4.3):
// from then on a missing or unreadable role file reads as "standby", never
// as a primary's own disk. Without it (a directory from before DIR/role),
// the role is unknown: such a directory starts as a standby (--standby) or
// is adopted once as a primary's (docs/LEGACY_ROLE.md), never assumed one.
inline constexpr u16 kSbRoleTracked = 1;

// First 4 KiB block of every WAL segment and checkpoint part.
struct FileHeader {
  char magic[8];      // "SNCWAL01" or "SNCCKP01"
  u16 format;
  u16 stream;
  u32 crc32c;         // over this struct with this field zeroed
  u64 seq;            // WAL: unused (file name carries first LSN); ckpt: checkpoint seq
  u64 first_lsn;      // WAL: first LSN in the segment; ckpt: stream start_lsn
  u8 space_uuid[16];
};
static_assert(sizeof(FileHeader) == 48);

// K2 watermark (docs/AFR_001_D02_CRASH_DESIGN.md section 4): wal/sNNN/watermark
// holds two 4 KiB slots, generation g in slot g mod 2. Every acknowledged LSN
// of the stream is at or below `lsn` of the newest valid slot. A slot is eight
// copies of one 512-byte sector, so any one sector of a misdirected write
// identifies itself (FM-6). `key` is random per file and never leaves it, so
// payload bytes a client chose cannot pass for a watermark sector.
struct WatermarkSlot {
  char magic[8];      // "SNCWMRK1"
  u16 format;
  u16 stream;
  u32 crc32c;         // over the 512-byte sector with this field zeroed
  u64 generation;
  u8 space_uuid[16];
  u64 lsn;
  u8 key[16];
};
static_assert(sizeof(WatermarkSlot) == 64);
inline constexpr u64 kWatermarkFileBytes = 2 * kBlock;
inline constexpr u32 kWatermarkSector = 512;

enum class RecType : u16 { CREATE = 1, UPDATE = 2, DELETE = 3, IMAGE = 5, FRAME = 6 };

// WalRecord::flags. A record with kRecGroupNext belongs to one atomic group
// with the records after it, up to and including the first record without
// the flag: recovery installs the whole group or none of it.
inline constexpr u16 kRecGroupNext = 1;

struct WalRecord {
  u32 crc32c;        //  0  over bytes [4, total_len)
  u32 total_len;     //  4  header + payload, rounded up to 8
  u64 lsn;           //  8
  u16 rec_type;      // 16
  u16 flags;         // 18
  u32 type_id;       // 20
  ObjectID id;       // 24
  u64 version;       // 40  object version after this record
  u16 schema_ver;    // 48
  u16 reserved;      // 50
  u32 payload_len;   // 52  0 for DELETE
};
static_assert(sizeof(WalRecord) == 56);
static_assert(offsetof(WalRecord, id) == 24 && offsetof(WalRecord, payload_len) == 52);

inline u32 record_size(u32 payload_len) {
  return (static_cast<u32>(sizeof(WalRecord)) + payload_len + 7u) & ~7u;
}

// Writes a record (header + payload + zero padding) to `dst`, which must have
// record_size(payload_len) bytes. Returns that size.
u32 encode_record(u8* dst, RecType type, u64 lsn, u32 type_id, const ObjectID& id, u64 version,
                  u16 schema_ver, const u8* payload, u32 payload_len, u16 flags = 0);

// Validates the record at `p` with `avail` bytes readable. Returns its total
// length, or 0 if it is not a valid record (zeros, torn, or corrupt).
u32 check_record(const u8* p, std::size_t avail);

// A flush frame (docs/AFR_D02_END_OF_LOG_DESIGN.md 5.1): opens and closes
// every WAL flush. lsn = the flush's first LSN; payload = its last LSN and
// the segment's nonce. It takes no LSN, and check_record rejects it, so
// nothing but the WAL readers ever sees one.
inline constexpr u32 kFrameSize = 72;
struct Frame {
  u64 first_lsn;
  u64 last_lsn;
  u64 nonce;
};
void encode_frame(u8* dst, const Frame& f);
// kFrameSize if `p` holds a valid frame (CRC included), else 0.
u32 check_frame(const u8* p, std::size_t avail, Frame* out);

}  // namespace snc
