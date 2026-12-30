# Duet reviews, 2026-12-30 ~22:35 UTC (READ, short)
#903 at 33052bf7 (C++ refuses a standby without a data directory): APPROVE. tools/snc_server.cpp returns 2 with Rust's
words when --standby has no or an empty --data-dir; test c1 holds the port during the refusal, so it comes before bind
and lease, and the in-memory control still serves. t4 waits for READY before stopping the disk and reads only later lines.
#904 at 7a9418f6 (Rust Stage 4 A2: a Rust primary with a standby): APPROVE, short read of a 3,000-line change.
Read Shard::safe = min(own durable, standby acked) while the pair holds (sync and not alone). A standby that returns with
less is marked regressed and is not "paired" until it holds again; its old acked stays, but safe() never exceeds it and
new writes are above it, so nothing new is shown before the standby acknowledges it (INFERRED, matches the author's note
on the two uncaught mistakes). Stated gap, same as C++: without witnesses a read after a restart can show what the
standby lacks (closed by D1). Not read: sender.rs catch-up from disk, the replaced-primary stop, checkpoint retention.
Planted mistakes (38 of 40 caught) and the 15 link cases are the author's, not rerun.

## #904 changed to HOLD (2026-12-30 ~22:30 UTC), agreeing with Codex's HOLD at 22:24:31 UTC
Duet's check at 22:25:36 found Codex's hold, posted before it. READ to confirm: Link::hear (sender.rs ~418) raises acked
from every answer, while place() has parked the standby's tail in `claims` awaiting the disk reader's CRC check
(verified() is the only path meant to credit it). A ping answer during that check carries the standby's durable LSN, so
Shard::safe can release synchronous OKs before divergence is known. Duet did not see this before reading Codex.
Also agree with Codex: --replica-of without (or with an empty) --data-dir, or with an empty host, should be refused, not
silently started unreplicated.
