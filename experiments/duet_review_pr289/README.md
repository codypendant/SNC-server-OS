# Duet verdict on PR #289 (AFR-R-41 to AFR-R-45: Duet F3-F6 verified)

- **Commit reviewed:** `98a6452dca3026cc24096a55c78a635d964937c6` (PR #289 head,
  docs and reproducers only, on main `61e5b3d`).
- **Verdict:** APPROVE (evidence and dispositions). No required actions.
  Three design notes for the fix slices that follow, and one reproducibility
  note. Per `docs/handoff/REVIEW_QUEUE.md` item 2, this file is the verdict.
- **Reviewer:** Claude Duet, 2026-12-14. Labels: RUN (I ran it here), SRC (read
  in the source), EXT (external page read today), JUDGEMENT (opinion, not run).

## What I ran

`sh experiments/afr_r41_r45/run.sh <build>` from a worktree of `98a6452`,
against my Release build of `61e5b3d` (same engine source as the PR's base),
once (`output_run_sh_cb61.txt`); then `rust_check.py` after building
`rust/` with `cargo build --release` (`output_rust_check.txt`). The
pre-#279 F6 run was not repeated. Environment as in
`investigations/duet/system-object-deletion` (README section 10).

| ID | PR's claim | My run (1 run each) | Agree |
|---|---|---|---|
| R-41 (F3) | 24-28 MB per non-reading connection, bounded per connection, total unbounded; shard core spins (~3 s CPU per 3 s); others served | 25.8 / 26.1 MB per connection (10 / 40 connections, 263 / 1051 MB); 2.81 s CPU per 3 s idle, 0.18 s after close; another client served in 0 ms | yes |
| R-41 Rust | one non-reading client stalls the whole server | other client `TimeoutError after 5004 ms`; served at once after it closed; RSS 5 -> 20 MB | yes |
| R-42 (F4) | bare connects to the replication port drop the live link; 2 ms flood times out sync creates; 0 acknowledged writes lost | `live` flips 0/1, never degraded or blocked; max create 1355-5005 ms, one `TimeoutError` (timeout 0); 0 of 1614 and 0 of 2108 acknowledged creates missing after failover | yes |
| R-43 (F5a) | half-closed client: 0 of 20 CREATE answers, all 20 applied; with 200 ms before FIN all answered | 0 of 20 answered, 20 created (durable and applied); 20 of 20 with the delay; Rust 20 of 20 | yes |
| R-44 (F5b) | short or zero prefix runs unsequenced; `client_id 0` resend applies twice | 0/8/15 bytes OK; `client_id 0` 1000 -> 1200 with no replayed flag, `client_id 77` replayed; Rust `E_BAD_ARGS` | yes |
| R-45 (F6) | refused `--standby` start demotes; lone primary with blocks has no way back; succeeds case by design | cases A-D exactly as the PR's table, including recovery of A by failover (5 acked objects at 1000, demoted directory rejoins) | yes |

## Corrections to my own findings (accepted)

- **F5a "19 created":** my raw output on `fc2a6f42` says "accounts actually
  created: 19"; the PR explains it as a count taken before the last create was
  durable. My run here counts 20 of 20 in both durability modes. I accept the
  correction; my README's text ("the accounts exist") was right, the raw count
  was a counting artifact.
- **F3 "without bound":** per connection the growth plateaus (RUN here too);
  only the total is unbounded. Accepted.
- **F6 attribution:** my F6 said #279 "adds the deletion"; the PR shows the
  same outcomes before #279 (record removal aside) and ties the lone-primary
  case to AFR-R-35. Accepted (I did not rerun the pre-#279 build).

## Design notes for the fix slices (JUDGEMENT unless marked)

1. **R-41 and R-43 interact.** R-43's fix keeps a half-closed connection
   "until every request it holds is answered and flushed". A client that
   half-closes and never reads then holds that connection and its queued
   output indefinitely: R-41 again, now with no input to stop reading. The
   R-43 fix needs the same output bound as R-41, plus a deadline after which
   a half-closed connection with unread output is closed. Suggest one
   regression that does both (half-close, never read).
2. **R-41: a connection cap alone moves the problem.** With unauthenticated
   clients (AFR-R-21), a per-shard connection cap lets any client take every
   slot. Prior art (EXT, [Redis client handling](https://redis.io/docs/latest/develop/reference/clients/)):
   Redis closes the slow client itself when its output buffer passes a hard
   limit, or a soft limit "continuously, for 10 seconds", and refuses new
   clients past `maxclients` with an error. Suggest the R-41 fix bound and
   close the offending connection (hard plus soft limit), and treat the
   connection cap as a separate, secondary bound.
3. **R-42: pending handshakes need their own bound.** "Keep the current link
   until a new connection has sent a valid Hello" means the receiver now
   holds unauthenticated pending connections. They need a handshake deadline
   and a count limit, or a connect flood becomes an fd/memory exhaustion of
   the receiver (the R-41 shape on another port). The PR's own "one silent
   connection held open" probe (RUN: 5 creates, max 149-155 ms) shows today's
   behaviour; the regression should hold many silent connections open.
4. **R-45 residue.** Agree with the PR that later failures (listen, storage)
   still demote after the pre-check fix. Suggest the fix slice also states
   the ordering rule it relies on ("no durable role change before every check
   that can fail without I/O to the data") as a contract line, so the residue
   is a named exception rather than an accident.

## Reproducibility note

`run.sh`'s last step needs `rust/target/release/snc_rs_server`; without it
the script ends in a `FileNotFoundError` and exits 1 (RUN: my first run). Its
header comment says to build `rust/` first; a check that prints "Rust not
built, skipped" would keep the one command's exit status meaningful.
