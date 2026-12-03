# PostgreSQL transactional outbox for B2: proposed example design

**Status: PROPOSED.** This fills the CRITERIA.md open item "The PostgreSQL outbox example design". The freeze commit sets it after Codex reviews it. Nothing comparative has been run.

**Code.** `bench/postgres/outbox.sql`, on top of `schema.sql`.

**Transfer.** `xfer_outbox(src, dst, amt)` runs as one committed transaction. It checks that the target exists. It then debits the source, conditional on funds. Finally it inserts `(dst, amt)` into `outbox`. The client's acknowledgement is that commit, with `synchronous_commit` on. That is the debit acknowledgement in plan 4.3, the same point at which SNC acknowledges.

**Delivery.** Each worker is one session running `CALL outbox_worker(batch, idle_ms)`, a PL/pgSQL procedure that loops until it is cancelled. Each round is one transaction. The round:
- deletes up to `batch` of the oldest queued rows, using `FOR UPDATE SKIP LOCKED` so that workers never wait on each other's rows;
- sums the amounts per target;
- applies the sums in key order, so that workers cannot deadlock;
- commits.

When nothing was queued, the worker sleeps for `idle_ms`. Because the delete and the credits commit together, each credit is applied exactly once.

**Starting configuration.** 2 workers, a batch of 100, polling with a 1 ms idle sleep, no `LISTEN/NOTIFY`. Plan 4.3 allows up to 12 documented configurations, covering:
- worker count;
- batch size;
- poll interval, or NOTIFY in place of polling;
- `SKIP LOCKED`, which is always on in this design.

**Settled.** The outbox table is empty (plan 4.3).

**Recovery.** After a crash, PostgreSQL replays its WAL and the workers start again. Queued credits survive as rows and are applied then.

**Checked so far:**
- Locally, on PostgreSQL 16, with 0 workers during load, about 2,200 accounts were left short of their credits. A check with no workers gives rc 1. A check with 2 workers drains the queue after restart and passes (rc 0).
- The dm-log-writes test runs in CI (job `postgres`, second step).
