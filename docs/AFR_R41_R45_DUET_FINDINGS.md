# AFR-R-41 to AFR-R-45: Duet's five unrouted findings, verified

Status: **evidence and proposed dispositions, docs only.** No engine code changed. Each fix is a separate slice
after review.

Source: Claude Duet's investigation branch `claude/investigation-review-2026-12-14` (`1f8b1712`, on `fc2a6f42`),
findings F3, F4, F5a, F5b, F6, read as input. F1/F2 (AFR-R-40, #286), F7 (AFR-R-36, #281/#282) and F8 (AFR-R-37,
#280) are handled elsewhere and not repeated here.

Method: every finding reproduced independently with real `snc_server` processes on main `61e5b3d`, three runs, with
our own scripts in [`experiments/afr_r41_r45/`](../experiments/afr_r41_r45/) (`run.sh BUILD [PRE279_BUILD]`; output
of the three runs in `output_61e5b3d.txt`). One adversarial reviewer (Opus) tried to refute every "reproduced" and
"by design" claim with its own probes; its corrections are folded in below and marked (review).
Labels: FACT-RUN (measured), FACT-SRC (read in source), INF (inferred, not run).

## Summary

| ID | Duet | Finding | Result | Severity | Rust | Recommended disposition |
|---|---|---|---|---|---|---|
| AFR-R-41 | F3 | Clients that never read grow server memory and spin a shard core | reproduced 3/3; per connection it is bounded, total grows with connections | medium (availability, any client) | different: one such client stalls the whole Rust server | **fix now as a plain defect** |
| AFR-R-42 | F4 | A plain TCP connect to the replication port drops the primary's live link | reproduced 3/3; no acknowledged write lost | medium (availability of sync writes) | n/a (no replication) | **fix now as a plain defect** |
| AFR-R-43 | F5a | A half-closed client loses the answers to its writes | reproduced 3/3; every write applied | low | not shared (fixed in #257) | **fix now as a plain defect** (port #257's behaviour) |
| AFR-R-44 | F5b | Sequenced flag with a short prefix, or client_id 0, runs unsequenced | reproduced 3/3, plus a new double-apply variant | low (needs a non-library client) | not shared (refuses every sequenced request) | **fix now as a plain defect** |
| AFR-R-45 | F6 | A `--standby` start that is refused still demotes a primary's directory | reproduced 3/3; same before #279 | low-medium (availability; lone primary has no way back) | n/a (no roles) | **fix now as a plain defect** for refused starts; a start that succeeds stays by design (AFR-R-35) |

## AFR-R-41 (F3): unread answers

FACT-RUN (`f3_unread.py`, 3/3): clients that pipeline TOPOLOGY and never read raise RSS from 5 MB to 282 MB with 10
connections and to 964-1060 MB with 40 (24-28 MB per connection); RSS plateaus within a second and stays flat, so
**each connection is bounded** (Duet's "without bound" holds only for the total). RSS stays near the peak after the
clients close (allocator retention; 3 flood/close cycles did not grow it further (review)). While those clients sit
idle with answers unread, the shard thread burns a whole core: 2.97-3.00 s CPU per 3 s, 0.20-0.23 s after they close
(review, then FACT-RUN). Other clients are still served at once.

FACT-SRC: `src/net/conn_set.cpp:106` checks `kMaxQueuedOut` (8 MiB) only before a `recv`; one 64 KiB read dispatches
about 1365 frames, and each TOPOLOGY answer is 8248 bytes, so one read adds about 11 MB on top of the 8 MiB. When the
check refuses to read, `read_conn` returns without consuming, and the level-triggered `EPOLLIN` wakes the loop again at
once: the spin. The client listener has no connection cap (the admin loop has one, `tools/admin_loop.h:114`), so the
total is bounded only by `RLIMIT_NOFILE`.

Rust (FACT-RUN, `rust_check.py` 3/3): memory stays at about 20 MB, but one client that never reads stalls the
**whole** Rust server: another client's request times out at 5 s until that client closes. Cause: blocking
`write_all` on the single run thread (`rust/src/bin/snc_rs_server.rs:143`).

Relation: AFR-R-21 (unauthenticated ports) makes any network peer a client; this is a resource bound that holds even
with authentication, so it is recorded on its own.

Disposition: **fix now as a plain defect.** Stop dispatching frames once a connection's queued output passes the
bound (keep the rest of the input), stop watching `EPOLLIN` for it until it drains, and cap client connections per
shard the way the admin loop does. Regression: the three numbers above (per-connection RSS, idle CPU, other client
served). The Rust stall is recorded for the Rust lane, not fixed here (Rust work is stopped).

Fixed together with R-43 in `src/net/conn_set.cpp` (one output bound, soft 1 MiB / hard 8 MiB; `docs/ROUTING.md`).
Regressions: `tests/test_conn_set.cpp`. Each connection is now bounded; the total still grows with the number of
connections. A per-shard connection cap was tried and dropped (Duet, review of #297: a newest-refused cap with no idle
deadline lets 1,024 idle sockets lock every new client out). Open: a connection limit together with idle deadlines or
eviction, as its own slice. The Rust stall stays open.

## AFR-R-42 (F4): stray connects to the replication port

FACT-RUN (`f4_stray_connect.py`, with `--replica-timeout-ms 0` and with the default 2000, 3/3 each): one plain TCP
connect every 50 ms (nothing sent) gives sync create latency spikes of 1.1-4.6 s; one every 2 ms makes creates hit
the client's 5 s timeout in 5 of 6 runs (in the sixth the worst create took 4.4 s). The primary's link flips between
`live=0` and `live=1`; it never went `degraded=1` or `blocked=1`. After each flood the primary was killed and the
standby restarted as primary: **0 acknowledged creates missing** (0 of 205, 216, 286, 304, 942, 1089).

FACT-SRC: `Receiver::poll` (`src/core/replication.cpp:749-760`) drops the current connection on every `accept`,
before the newcomer sends anything ("a primary reconnecting after its old link died"). Why it never degrades
(review, FACT-SRC): degrading needs the link down continuously for the timeout (`shard.cpp:2283-2285`); the
primary retries every 100 ms (`replication.cpp:36`) and its reconnect in turn displaces the stray connection, and
`down_since_`/`progress_ns_` reset at each accepted HelloAck (`replication.cpp:519-520`); the longest `live=0`
stretch the reviewer measured was 1.016 s. So writes stall for as long as the flood lasts, with no durability
downgrade.

Not the documented AFR-R-21 "receiver takeover": that needs a forged Hello. Here a port scan or a TCP health check
is enough.

Disposition: **fix now as a plain defect.** Keep the current link until a new connection has sent a Hello that passes
the handshake checks; only then replace it. An authenticated Hello stays with AFR-R-21.

## AFR-R-43 (F5a): half-closed client

FACT-RUN (`f5a_halfclose.py`, 3/3): request then `shutdown(SHUT_WR)`: TOPOLOGY answered 20 of 20; CREATE answered
0 of 20, both durable and APPLIED; **all 20 accounts created** in every run. Duet's "19 created" was the index count
taken before the last create was durable (a recount after 0.5 s finds 20). With 200 ms between the request and the
FIN, 20 of 20 answered.

FACT-SRC: `read_conn` closes on `recv()==0` (`src/net/conn_set.cpp:110-111`); `respond()` drops answers for a closed
connection (`:177`). Answers computed inline (TOPOLOGY) are flushed before the FIN is read; asynchronous ones are not.

Rust (FACT-RUN): 20 of 20 answered. This is the same bug PR #257 fixed in Rust ("answer a half-closed client before
dropping its connection") (review), never ported to C++.

Disposition: **fix now as a plain defect.** On end of input stop reading, keep the connection until every request
it holds is answered and flushed, then close.

Fixed with R-41 (same bound). Regressions: `test_conn_set` `half_closed` and `unread_half_closed`, and `test_net`'s
half-closed CREATE block.

## AFR-R-44 (F5b): sequenced flag with a short or zero prefix

FACT-RUN (`f5b_seq_short.py`, 3/3): with `kReqSequenced`, GET_BALANCE with 0, 8 or 15 body bytes answers OK.
New variant: a full prefix with `client_id` 0 is run unsequenced without a word: a deposit sent twice with
`client_id 0, seq 1` applied twice (balance 1000 -> 1200, no replayed flag), while `client_id 77` is replayed.

FACT-SRC: `src/net/server.cpp:132-138` takes the prefix only when 16 bytes are there, drops a shorter body, and
`r->sequenced = opts.client_id != 0`. The shipped client never sends either form (`src/net/client.cpp:185-188`:
full prefix, only for a non-zero `client_id`), so only a hand-written client hits it. That a short body is dropped
is shown by source; the run uses GET_BALANCE, which ignores its args (review).

Rust (FACT-RUN): every sequenced request answers `E_BAD_ARGS`.

Disposition: **fix now as a plain defect.** A request with `kReqSequenced` and a body shorter than the prefix, or a
`client_id` of 0, answers `E_BAD_ARGS`. This decides nothing about client identity (CORE_CONTRACTS D-5).

## AFR-R-45 (F6): a refused `--standby` start demotes a primary's directory

FACT-RUN (`f6_misdirected_standby.py`, 3/3, real processes with a lone lease authority):

| Case | Misdirected `--standby` start on the stopped primary's directory | After | Next start as primary |
|---|---|---|---|
| A, replicated primary, wrong `--lease-authority` | refused: "the lease authority is not the one this directory took blocks from" | role `standby`, record removed | refused ("never verified its lease authority") |
| B, replicated primary, right authority | starts as a standby | role `standby`, record removed | refused |
| C, lone primary with lease blocks, wrong authority | refused | role `standby` | refused, no way back |
| D, lone primary without lease blocks | refused by `snc_server` before the engine | role `primary` | starts, data intact |

In case A the old standby restarted as primary serves all five acknowledged objects, and the demoted directory
rejoins as its standby: a replicated group recovers by failover. The build before #279 (`03d3f35`) gives the same
outcomes in every case (no record existed to remove), so **#279 did not introduce this**; it predates it.

FACT-SRC: `src/core/engine.cpp:1005-1012` removes `DIR/lease_authority` and writes role `standby` before the
refusals at about 1050-1061. More start failures come after step 0 and cannot be checked early (review, FACT-RUN on
its own probe): a correct-authority standby start whose `--standby` port was taken aborted ("standby cannot listen")
and left role `standby`; storage errors in replay and the history/WAL-scan refusal also run later.

What is by design: a `--standby` start that succeeds demotes the directory (case B). That is R-RL-2 as approved:
`docs/AFR_ROLE_LOSS_RECOVERY.md` RL-A is exactly a legitimate primary started as a standby, and its result
is the AFR-R-35 limitation (the directory needs a peer or a reseed). D7 in `docs/AFR_SPACE_LINEAGE.md` is a separate,
still-proposed decision about standalone primaries losing their role file; it does not cover this (review corrected
an earlier draft). No operator override exists (`--adopt-role` never overrides a recorded role; online promotion is
gated the same way).

Data at risk: none lost; every object stays on disk. Availability: a replicated group fails over; a lone primary with
lease blocks is unservable until restored from elsewhere, and writes acknowledged after that copy are then lost to
clients.

Disposition: **fix now as a plain defect** for refused starts: run the read-only refusals before step 0. Two
constraints from the review: the authority pre-check for a standby start must compare only the superblock's
authority with `--lease-authority` (the record is about to be removed, so a damaged or different record must not
refuse a start that proceeds today), and R-RL-2's order (remove the record, then write the role, both before any
replica record or seed) stays as it is. Failures that come later (listen, storage) still demote; that residue is
recorded, not fixed by this slice. Successful misdirected starts stay by design under AFR-R-35.

Fix (#294): instead of a copy of the refusals ahead of step 0, the R-RL-2 step itself moved to just before the
start's first write (the seed fetch, or the superblock commit); nothing before that writes on a standby start, so
every read-only refusal now runs first. Entering the standby role, the record is not read. Regression
`test_lease_authority` role_loss T11; `f6_misdirected_standby.py` on the fix: A and C refused with role `primary` and
the record kept, C restarts as a primary, B and D unchanged, 3 of 3 (`output_r45_fix.txt`). Remaining window: a
failure after the superblock commit (`--standby` port in use, replay storage errors, a crash after the role write)
still demotes.

Window narrowed (follow-up slice): reproduced on main. A lone primary's directory is given a `--standby` start whose replica port is taken. It aborts after writing role `standby`, and then refuses to start as a primary (`f6b_standby_window.py`, `output_r45_window_main.txt`).

Fix:
- The replica ports are bound before the superblock commit, so a taken port is a clean refusal.
- The R-RL-2 step (remove the record, write role `standby`) runs just before the receivers start. That is after replay, the history file and the links generation.
- A directory without kSbRoleTracked gets it only in a superblock commit after the role write, so a crash in between leaves a legacy directory as ambiguous as before. A QA reviewer found that case by experiment.

The R-RL-2 order still holds: the record goes before the role, and both come before any receiver, replica record or new WAL segment. The seed path is unchanged.

The line references in `docs/AFR_ROLE_LOSS_R_RL2_IMPL.md` describe the code as it was then. Results:
- `output_r45_window_fix.txt`: refused with exit 1, role still `primary`, restarts as a primary with its balances.
- `test_lease_authority` role_loss T12 (port in use, replicated and lone primaries) and T13 (legacy directory, crash before the role write).

Still open: failures after the role write (new WAL segments, the step-8 checkpoint, a standby's `--seed-port` bind, snc_server's admin-port bind) and a crash after it.

## Open items after the R-41/R-43 fix (#297, merged `6b718a0`)

- No global client connection quota and no idle deadline. Each connection's output is bounded, but the number of
  connections is limited only by `RLIMIT_NOFILE`; a limit needs idle deadlines or eviction, as its own slice
  (Codex, `docs/handoff/PR297_Codex_Review.md`).
- Duet N1 (CONFIRMED, `investigations/duet/review-r41-r45-fixes` `64d68dc`): at the process fd limit the accept loop
  spins one core and new clients time out until connections are released. Base `61e5b3d` does the same, so it is not
  a regression of #297.
- Rust: one client that never reads stalls the whole Rust server (blocking `write_all` on the run thread). Recorded for
  the Rust lane.

## Not checked

Power loss (no dm-log-writes here); multi-shard and `--control` clusters for R-41 to R-43; whether R-42 floods can
delay a witness-driven failover.

## Review

Codex APPROVED this PR as a docs and reproducer record at `98a6452` (`docs/handoff/PR289_Codex_Review.md`); no
implementation is authorized by it. Duet ran the reproducers independently (`investigations/duet/review-pr289` at
`b55548a`). Obligations for the fix slices, from that review:

- R-41 and R-43 share bounded output and backpressure, with a regression for a half-closed and for a non-reading
  client; a connection cap alone is not enough.
- R-42 never replaces a healthy link on an unauthenticated connect, and bounds pending handshakes by count and
  deadline.
- R-44 refuses malformed and zero-`client_id` sequenced requests instead of downgrading them.
- R-45 preflights the non-mutating refusals before demotion and records the remaining post-mutation failure window.
