# Duet review: PR 741 at `d194ee4837aea29fa44e3e631cfc2c7d00225663` (and the superseded `b15dc839`)

"Specify every durable format and wire message in bytes, with shared vectors (Rust Stage 0b)". Base: main `3fb53192`.

The head moved during this review: asked for `b15dc839`; at 16:35 UTC the author pushed `d194ee48` (docs/formats
SMALL_FILES.md and SUPERBLOCK.md, and a lock check in tests/test_format_vectors.cpp; no vector file changed).

**Codex verdict:** HOLD at `b15dc839` (comment 16:33 UTC: the `lock` file row is wrong, C++ locks the directory; and
the superblock term at offset 56). **No Codex verdict at `d194ee48`** when last checked.

**Verdicts:**
- `b15dc839`: FINDINGS. I found the same defect independently by running: a real C++ data directory holds no `lock`
  file (`ckpt history io_fence role superblock.a superblock.b wal`), and `engine.cpp` 1033-1034 flocks the directory
  itself, while `SMALL_FILES.md` listed "`lock`: empty; a running process holds an exclusive flock on it".
- `d194ee48`: **APPROVE**, with the low notes below. Codex's verdict on this head is still owed (this PR changes format
  documents, so it needs Codex as well).

## Ran

- C++ build (CMake, RelWithDebInfo, OpenSSL 3.5.10) of `test_format_vectors snc_server snc_witness snc_ctl xengine`.
- `test_format_vectors` at `b15dc839`: 5 of 5 passed (1.66-1.90 s each). At `d194ee48`: 7 of 7 passed.
- Byte flips, C++ (`probes/flip_cpp.sh`, at `b15dc839`; vectors are identical at `d194ee48`): one hex digit changed
  on a random data line of each of the 13 files, one file at a time: the test exited 1 for **13 of 13**, each restored.
- Byte flips, Rust (`probes/flip_rust.sh`, `cargo test --release --test format_vectors`), 4 random data lines in each
  file the Rust test reads, then 7 chosen lines of `wal_torn.hex`:
  - caught: `object_id` text lines (2/2), `superblock` slot-1 generation-1 lines (2/2), `wal_plain` (4/4),
    `wal_torn` header line 2 and record lines 131, 140.
  - not caught, as the PR's scope says: `object_id` hash/slot lines (2/2, Rust does not check slot hashes),
    `superblock` slot-0 generation-6 lines, `client.hex` TOPOLOGY and other-group lines, `wal.hex` (grouped streams),
    zero padding in a segment's header block (`wal_torn` lines 3, 14, 30, 149) and lines inside the torn group itself.
- Rust: `cargo test --release` at `d194ee48`: 60 passed, 0 failed (14 binaries); `format_vectors` 6 of 6.
- C++ mutant (separate tree and build, deleted afterwards): `encode_superblock` writes byte 100 of the zero area as 1
  before the CRC. `test_format_vectors` exit 1: "superblock.hex differs ... at slot 0 (offset 0), generation 6".
  Caught. (Not re-run: the author's flock-removed mutant.)

## Read (sample of specs against code)

- SUPERBLOCK.md against `include/snc/wal_format.h` `Superblock` (88 bytes, field order and offsets) and
  `storage.cpp` `encode_superblock` (CRC over the 8,192-byte slot with the field zeroed): match.
- WAL.md header and record tables against `FileHeader` (48 bytes) and `WalRecord` (56 bytes, `static_assert`s);
  header offset 16 is the nonce (`make_header(kWalMagic, stream, nonce, first_lsn, uuid)`, storage.cpp 1172, 1323);
  `payload_len` at most 1 MiB (`kMaxPayload = 1u << 20`); stream and segment name rules against `list_streams` /
  `list_segments`: match.
- CLIENT_WIRE.md request and response headers against `wire.h` `ReqHeader`/`RespHeader`; "below 48 or above
  48 + 65,536 closes" against `conn_set.cpp` 187 and `kMaxFrame = sizeof(ReqHeader) + kMaxArgs` (64 KiB): match.
- SMALL_FILES.md at `d194ee48`: history (`kHistoryHead = 32`, n at 24, at most 65,536), `ha-hold` text
  (`snc_server.cpp` 1440), the new Locks section (directory flock at engine.cpp 1033; ring files; 120 s =
  `io_fence_wait_ms = 120'000`): match.
- test_format_vectors.cpp: the check compares the whole rendered file text (labels included) and fails on a missing
  or extra `.hex` file. Rust's `format_vectors.rs` compares bytes for ObjectIDs, three client answers, and re-encoded
  WAL records (each must occur somewhere in the vector segment, a weaker check than a position match).

## Attack findings (all low; none blocks)

- **N1 (cross-PR):** WAL.md says `spare.tmp` "never read as log; its header may already be valid", which matches C++
  (header written and synced before the rename). PR 743 refuses a headed `spare.tmp` as damage. One of the two must
  change before Rust reads C++ directories (Stage 2). Recorded in the PR 743 review too.
- **N2:** WAL.md and SUPERBLOCK.md say the header block's tail and the slot's tail are "zero". The Rust reader ignores
  nonzero bytes there (flips not caught, run). Whether C++'s reader enforces it I did not run. Either say "written as
  zero, not checked" or have the readers check.
- **N3 (inferred from reading):** `refused_while_locked` waits on `waitpid` with no timeout; if a future engine does not
  refuse, the test hangs rather than fails (CTest's timeout would end it). The fixed address and ports
  (127.83.78.67:29100-29220) mean two copies cannot run at once.

## Not run

- Big-endian, formats older than 3, replication/seed/witness vectors against independent decoders (the PR's
  throwaway decoder), clippy, differential seeds, the author's flock-removed mutant, the vectors under CPU load.
