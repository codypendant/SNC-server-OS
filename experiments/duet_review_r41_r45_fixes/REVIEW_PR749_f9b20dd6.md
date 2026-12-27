# Duet review: PR 749 at f9b20dd6656f125d58f66c062d13af5dc7b4df6d

Verdict: **APPROVE** at `f9b20dd6` for parity with C++, with **N1 open against both engines** (not a Rust divergence; a decision for
Cody/Fable on C++ first). Duet's F1 is half resolved: memory is now bounded and matches C++; a client that reads every answer can still
be closed, and C++ closes it the same way.
Codex: no "Codex independent review" comment on PR 749 (checked 22:26Z).
Heads: 012602f2 at start; f9b20dd6 at end (merges 747's new head; only change: main's set_backlog import).

## Slice comparison
- `d57d785a` (Duet FINDINGS) -> `012602f2`: the slice = old slice + 647e4927 (waiter budget) + c3caaeb3 (free_ports without listening);
  the rest of `c3caaeb3..012602f2` equals the base move `8c8a7e42..daca8401` line for line in rust/src.
- `012602f2` -> `f9b20dd6`: conn.rs import (`set_backlog`) and sys.rs context only.

## Read (647e4927)
Admission mirrors C++ Shard::admit / admit_answer_wait: 32 MiB default, WAITER=256 (C++ static_assert sizeof(Waiter)==256), first waiter
always admitted, mutations/creates reserve WAITER+max_result before the lookup, deletes 2 or 1 WAITER, reads admitted after running with the
real result length, Overloaded=9 matches C++ enum order. Holds counted in `ready()` on first wait; the server calls ready() right after each
request, and answers for closed clients stay in `waiting` until durable, so nothing leaks. A refused create still burns an ID (same as C++).
API note: `ready()` now takes &mut and counts a held Pending; a library caller that drops a held Pending leaks budget (server does not).

## Run
- At f9b20dd6 (C++ Release of the same tree): fmt, clippy plain/faults: pass. cargo test --release: 22 binaries, 125 passed, 0 failed,
  17 ignored. faults 2, cross_engine 6, ring 1, differential seeds 1-3: pass. Process tests: 3 pass, 52 not yet. Same at 012602f2.
- Mutants (each killed by a test; tree restored, `git status` clean), at 012602f2 and again at f9b20dd6:
  M1 no budget check, M2 cost ignores result bytes, M3 reads not admitted, M4 tombstone not held, M5 refuse when nothing waits,
  M6 flag not wired, M7 >= instead of >, M8 mutation reserves no result, M9 durable delete reserves one waiter: 9/9 KILLED
  (admission.rs, server.rs).
- Attack probes (probes/duet_p7.rs, slowio.c, slowio2.c; outputs p7a_shim.out, p7b.out, n749_probes.out, duet_probe_749.out):
  - p7a, one client reads every answer; 1 durable deposit + 200,000 durable reads of that object in one write.
    Flush held by --group-commit-us 2000000, both engines:
    GET (200-byte result): Rust ok=0 overloaded=126,417 then CLOSED; C++ identical (ok=0, 126,417, CLOSED). Rust peak RSS 24 MB, C++ 61 MB.
    GET_BALANCE: both ok=123,361 overloaded=76,640, not closed.
    fdatasync slowed (LD_PRELOAD), Rust: 300 ms GET closed after 126,417 refusals; 30 ms GET closed with 0 answers delivered (f9b20dd6).
  - p7b, writer pipelines durable deposits, reader pipelines durable GETs and reads all, 6 s, Rust, slow fdatasync:
    30 ms: reader closed in 2 of 6 runs (after ~2.1 M answers); 300 ms: 0 of 4. Peak RSS 24-30 MB. Writer never refused or closed.
  - Earlier F1 probe (duet_probe p4, GET_BALANCE): 012602f2 at 300 ms closed after 1,909,727 of 2,200,000 answers, peak 19.7 MB
    (was 297 MB at d57d785a); f9b20dd6 at 300 ms not closed (10.56 M answers, 36 MB); at 30 ms closed after 437,742 of 740,000.
  - p7c, APPLIED deposits behind slow sync: memory stays 6-7 MB (Rust), no refusals.
  - p3 (reads not blocked by a slow sync) pass; p5 kill -9 during held WAL write: 5/5 rounds recovered max acked version.
  - Over-budget requests get E_OVERLOADED with nothing done: shown by admission.rs (refused deposit leaves the version; refused create
    answers the null ID) and read in code; not separately probed over the wire.

## N1 (both engines): released answers can exceed the 8 MiB output bound of a client that reads
Budget 32 MiB / (256 + 200) = ~73,500 GET waiters; released together they are ~18 MB of answers (48 + 200 each), pushed in one loop turn
before any send, so `push` closes the client at OUT_HARD (8 MiB). C++ conn_set.cpp has the same 1 MiB soft / 8 MiB hard bounds counted on
queued output only, and closed the client identically in p7a. Possible fixes (for C++ first): count owed answers toward the soft bound,
or keep the per-connection share of the waiter budget under OUT_HARD.

## Run vs inferred
- Run: everything above. C++ comparison only with the flush held by --group-commit-us: C++ uses io_uring, so the fdatasync shim does not
  slow it; forcing its pwritev2 fallback (slowio2.c) makes the shard thread itself block, which is not comparable (all 200,001 OK there).
- Inferred: that C++ under a real slow device with continuous load closes readers as Rust's p7b/p4 do (same code structure and bounds).

## Not run
A real slow block device (no device-mapper here); loom, dm-log-writes, bench; C++ process tests.
