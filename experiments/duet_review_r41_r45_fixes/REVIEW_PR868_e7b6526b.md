# Duet review of #868 at e7b6526b (C++ S3-1 and S3-2), 2026-12-29 ~20:55 UTC: APPROVE (READ, short review)
S3-1: request_hash over a 40-byte RequestKey (static_assert), 0 stored as 1; a same-number request with another hash in a
marked record gets E_BAD_ARGS, not replayed, counters untouched; unmarked records answered as before. The key is hashed
as raw struct bytes, so the format assumes little-endian, as the rest of the disk format.
S3-2: a refund (credit to a gone account) waits in emit_wait_ for the LSN of the target it saw (tombstones are kept, so
a deleted target is still found), in order behind the queue's last entry; a same-shard source does not wait.
Case for Fable (INFERRED): if a tombstone is ever freed before its delete is durable (e.g. under memory pressure, line
~897), map_.find returns null, seen is 0 and the refund leaves at once; check the refund test under a small memory limit.
