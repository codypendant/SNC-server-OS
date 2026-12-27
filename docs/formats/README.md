# Durable formats and wire messages, in bytes

What the C++ engine writes and sends today (as built), in enough detail to decode every byte without the source
(AFR-G-49). It describes; it decides nothing. A later format or wire change edits the document and its vector together.

| Document | Covers | Vectors (`tests/vectors/`) |
|---|---|---|
| [OBJECT_ID.md](OBJECT_ID.md) | ObjectID, mint leases, slot hash, slot map | `object_id.hex` |
| [SUPERBLOCK.md](SUPERBLOCK.md) | `superblock.a`, `superblock.b` | `superblock.hex` |
| [WAL.md](WAL.md) | segments, records, groups, frames, the end of the log | `wal.hex`, `wal_plain.hex`, `wal_torn.hex` |
| [CHECKPOINT.md](CHECKPOINT.md) | manifest and parts | `checkpoint.hex` |
| [PAYLOADS.md](PAYLOADS.md) | Account, Session and SlotState payloads, op arguments | `payloads.hex`, `client.hex` |
| [SMALL_FILES.md](SMALL_FILES.md) | role, history, lease_authority, io_fence, links_generation, node, placement, ha-hold | `small_files.hex` |
| [CLIENT_WIRE.md](CLIENT_WIRE.md) | client protocol v0 | `client.hex` |
| [REPLICATION_WIRE.md](REPLICATION_WIRE.md) | SNCREPL6 | `replication.hex` |
| [SEED_WIRE.md](SEED_WIRE.md) | SNCSEED4 | `seed.hex` |
| [WITNESS.md](WITNESS.md) | witness lines, state file, the placement line | `witness.hex` |
| [ADMIN.md](ADMIN.md) | admin lines, slot-move lines, kept connections | `admin.hex` |

Not covered: the node-link frames between groups (cross-node operations), which Rust needs only for clusters, and the
TLS layer, which carries the same bytes.

## Conventions

- Integers are little-endian and unsigned unless the type is `i64`. `u16`, `u32`, `u64` are 2, 4 and 8 bytes.
- Offsets are in bytes from the start of the structure. Structures have no padding beyond what a table lists.
- "Zero" fields are written as zero. Readers ignore them unless the text says otherwise.
- **CRC** is CRC-32C: Castagnoli, reflected polynomial `0x82F63B78`, initial value and final XOR `0xFFFFFFFF`.
  `crc("123456789") = 0xE3069283`. `crc(data, seed = c)` continues an earlier CRC `c`: `crc(b, seed = crc(a)) = crc(a ‖ b)`,
  and seed 0 is the plain CRC.
- **XXH3-64** and **XXH64** are the public xxHash functions with seed 0. Their result is a `u64`.
- `BLOCK` is 4096 bytes. The storage `format` is 3 in every header that has one.
- A UUID is 16 raw bytes. In text it is 32 lowercase hex digits, no dashes, in byte order.
- A text line ends with one `\n`; fields are separated by spaces.

## Vectors

`tests/vectors/*.hex` are text: a `# label` line, then the item's bytes as lowercase hex, 32 bytes a line, until the
next label. All durable files and messages in them belong to one example space (UUID `10 11 .. 1f`, two shards,
checkpoint 3) unless a label says otherwise.

`tests/test_format_vectors.cpp` rebuilds them with the engine's encoders and with real `snc_server` and `snc_witness`
processes, and compares each file whole, so one changed byte fails it. `test_format_vectors --write` rewrites them after
an intended change. `rust/tests/format_vectors.rs` decodes the ones the Rust engine reads today.
