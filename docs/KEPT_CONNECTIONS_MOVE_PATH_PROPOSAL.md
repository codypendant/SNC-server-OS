# Kept connections on the slot-move placement path in TLS mode: design proposal (PROPOSED)

Status: PROPOSED, for Codex and Duet. Authorizes nothing. No code until both approve and cody says yes, because it
changes #130's one-shot rule (`CONTROL_CONNECTIONS_DESIGN.md` 4.2, section 6) and the port-authentication rule that
keeps K0 connections off in TLS mode. It replaces section 6.5 of `TLS_RESUMPTION_PROPOSAL.md` (on #357's branch)
and answers Codex's section 6 findings (#357 comment 7810393870) and Duet's K1-K7
(`investigations/duet/review-r41-r45-fixes`, `REVIEW_PR382_and_TLS_PROPOSAL_s6.md`). Revision 2 answers Codex's
HOLD at `8852acce` (#402 comment 7819236883): R1, R2, R3, R5, R6, sections 1, 2 and 5, and the tests. Revision 3
answers Duet's HOLD at `8852acce` (`361dd7a`): D2 (K3's code path and its crash test) and D3 (ACCEPT and COMMIT).
Revision 4 answers Codex's HOLD at `3eebc146` (#402 comment 7819463382): K3 is dropped from this proposal.

## 1. Problem

Every copy-ahead `MOVE STAGE` (4 objects) makes 8 one-shot dials in 4 sequential levels:
1. the driver to the destination's admin port;
2. the destination's `PLACEMENT SYNC` to one witness;
3. that witness's READ round, to all 3 witnesses, itself included;
4. its PREPARE round, to the same 3, with one synced promise each.

If the PREPARE round finds an unfinished value (`best != 0` in `read_linear`), an ACCEPT round and a COMMIT round
follow, 3 more dials each. That happens only when a move's read races an unfinished write on the same machine,
and the idle measurements below never hit it. It is out of scope here: those rounds stay one-shot (section 3), and
section 5 counts how often a marked SYNC takes that path.

Idle p50 per level, dev VM (4 vCPU), in ms:

| Level | Dials | Plain | TLS |
|---|---|---|---|
| driver to destination | 1 | about 0.12 | about 2.5 |
| destination to witness | 1 | 0.12 | 2.51 |
| READ round | 3 | +0.36 | +3.46 |
| PREPARE round | 3 | +1.67 | +4.73 |
| whole STAGE in `test_s1` health (loaded) | 8 | 8.0 | 24.2 |

`test_s1` health copy-ahead time, with the deadline at 60 s (FACT):

| Where | Plain | TLS |
|---|---|---|
| dev VM, 2026-12-17 | 16.0-17.0 s | 49.0-55.5 s |
| hosted `tls` job | not run | 37.9, 38.1, 42.0, 51.7, 58.9 s |

The slot-move check (`test_s1` health) has passed in every hosted `tls` job so far. The `tls` job as a whole
has failed elsewhere (`q4_normal`, `s10_majority_loss`), so this narrows the "known TLS-mode failure in CI" wording
in the resumption proposal to: passing, with a thin margin. The margin runs from 1 s to 22 s, depending on the
hosted runner. In the two slow runs, unrelated tests were 10-28% slower, and timing on the same machine before and
after the merge was unchanged. So INFERRED: the margin depends on the runner, and the job will flake. The
coordinator has ruled that the deadline is
not lengthened and the test is not skipped.

## 2. Requirement (Duet K1)

Today the only stated requirement is the test: copy-ahead in TLS mode under 60 s on a 4-vCPU runner, with margin.
No production slot-move rate is stated. Provisional target, alongside the unchanged 60 s deadline and to be
confirmed by cody before any build: TLS copy-ahead time at most 1.5x plain. The two are measured as pairs on the
same runner (section 5). The 20 s estimate for K-all is not measured.

## 3. Proposal

The rules below hold in TLS mode, and on the MOVE placement path only.

- **No in-process self-answer (K3 dropped, Codex at `3eebc146`).** Calling `Node::handle` directly from
  `Node::broadcast` would bypass the 300 ms round timeout: `broadcast` joins every worker, and a local call can wait
  on `mu_` or in `save()`'s fsync past the deadline, so two prompt remote promises could not release the round. That
  breaks R6. Bounding it needs a detached local job, ownership of its late result, and a cap on outstanding jobs:
  more machinery than it saves. Instead, the witness's link to itself is kept under K-rounds like any other peer,
  through `ha::ask` with its timeout. That removes the same 2 handshakes and keeps the deadline as it is today.
- **K-drv.** The driver's MOVE steps use kept connections. They are already on #130's closed list (4.2). This
  turns that list on in TLS mode, for the driver only.
- **K-node.** The MOVE handler's `PLACEMENT SYNC` uses a kept connection. The start-barrier and promotion SYNCs
  stay one-shot (#130 4.2, 4.5).
- **K-rounds.** The witness runs the READ and PREPARE broadcasts of `read_linear` on kept peer connections, only
  for a SYNC that arrived marked as coming from a MOVE handler. ACCEPT and COMMIT, which run only when an unfinished
  value is found, stay one-shot. Every `ha/<g>` machine, promotion, start barrier and lease stays one-shot.
- **The mark selects transport only (Duet K6).** The marked and unmarked paths run the same `read_linear`, with
  the same quorum, ballots and promises. A forged mark can only change which socket is used.
- **Tickets stay disabled.** Resumption is a separate decision (Codex), even though it is the only option that
  makes HA-path asks cheaper (Duet K2).

## 4. Rules for a kept connection (Codex's findings)

- **R1, validity before every dispatch, at both ends.** Immediately before a request is written, after any
  wait, the dialer re-verifies the stored peer chain (leaf and every intermediate) against the cluster CA loaded at
  start, at the current time, and re-checks the expected name. The server does the same for the dialer's chain
  before it serves each request. So an intermediate that expires while the leaf is still valid closes the connection,
  and so does a request that waited past an expiry. Any failure closes the connection without sending.
- **R2, age cap (Duet K5: both checks, not either).** A kept connection is closed after at most 1 hour, or at the
  earliest expiry warning in the peer chain, whichever comes first. Rotation is a restart, which closes the
  connections. Closures are logged with their reason, `age cap` or `peer chain invalid`, so the two are told apart.
- **R3, one budget, never more dials than today.**
  - A kept request replaces a one-shot dial; it never adds one. Per (peer, channel), the dialer holds at most 1 kept
    connection, carrying 1 request at a time. If that connection is busy, the request dials one-shot at once, exactly
    as today. So outstanding requests and dials are bounded by today's one-shot pattern, kept or not. The witness
    already runs one `read_linear` at a time (`one_at_a_time_`), so its rounds never need the fallback.
  - Idle sockets: at most 1 per (peer, channel) at the dialer. At the server, at most 8 kept per peer. When all 8
    are in use, a new connection is served exactly like a one-shot dial: one request, reply, close. The server never
    refuses for this cap.
  - Kept connections never sit in the acceptor's pending-handshake pool. HA-path asks stay one-shot, so their
    capacity is today's, minus the MOVE handshakes that no longer compete with them.
- **R4, discard on doubt.** A connection is closed, never reused, after any of: a timeout; a sequence-number
  mismatch; a short read; a TLS alert; an error reply. One request at a time per connection, with an echoed
  sequence number, so a late reply can never be taken for a new one.
- **R5, a lost reply is a missing reply. `read_linear` does not change.** A reply lost on a kept connection
  discards that connection and counts exactly as a missing one-shot reply does today. `read_linear` keeps its quorum
  rule: two promises out of three are enough, so one silent witness does not stop progress. It also keeps its LATE,
  NACK and accepted-value handling. When the round fails, it retries on a fresh, higher ballot (`next_ballot()`)
  within the original deadline, as today. Promises are synced before the reply, as today.
- **R6, deadlines unchanged.** Every request keeps its current deadline. A reconnect or a one-shot fallback is
  spent inside that deadline, never added to it, so failure detection does not move.

## 5. Measurement before any decision (Codex, Duet K4)

The estimates are INFERRED from idle levels scaled by two load factors, 1.49 and 1.77. They can't promise a
number: K-all about 20-21 s, K-both about 29 s, K-drv + K-node about 43 s. So each step is a prototype that is
measured before the next one:
- Measured only on the MOVE path, loaded and end to end.
- Copy-ahead time and STAGE p50/p99 in `test_s1` health, with 10 plain and TLS pairs run on the same runner, on the
  dev VM and on hosted runners. Report the median and the maximum of the paired TLS/plain ratios, and count timeouts.
- Reconnect counts, descriptor high-water marks, and how many marked SYNCs took the ACCEPT and COMMIT path.
- Steps in order: K-drv + K-node, then all three.
- Pass criterion (section 2): the maximum paired ratio is at most 1.5x, there are 0 timeouts at the 60 s deadline,
  and there is no new failure in the full or `tls` suites.
- Stop at the first step that passes.

## 6. Tests required with the build

- **Expiry, at both ends:** a leaf expires while its connection is idle, and separately an intermediate expires
  while the leaf stays valid. A request queued across the expiry is checked before dispatch. Each case closes the
  connection and logs `peer chain invalid`; the re-dial is refused. A connection past the age cap logs `age cap`.
- **Rotation:** a witness restarts with a new certificate. Kept connections fail at once, re-dial, and verify the
  new name.
- **Delayed reply:** a reply held past the deadline. The connection is discarded, and the late bytes are never
  read as the next reply.
- **One witness persistently silent:** its kept connection drops every reply. `read_linear` succeeds on the two
  remaining promises, at each attempt, with no restart.
- **Quorum lost after sync, then recovered:** two replies are dropped after their promises are synced. The round
  fails, the connections are discarded, and the retry on a higher ballot succeeds once the links recover, within
  the deadline. Each acceptor's promise file is read and shows the first ballot before the retry's ballot can
  overwrite it.
- **Saturated reconnects:** witnesses restart during a move while strangers flood the acceptor, and all 8 server
  slots are held. The move finishes or fails within its deadlines; outstanding dials never exceed the one-shot
  baseline; no HA-path ask is delayed beyond today's.
- **Stalled local promise:** the witness's own acceptor is held in `save()` past the round deadline while the two
  remote peers answer at once. The round completes on the two remote promises within its deadline. When the stall
  is released, its late reply is discarded with its connection (R4) and never counted in another round. The local
  promise is still durable before any reply carrying it is sent.
- **Mark misuse:** a marked SYNC from a non-MOVE caller returns exactly what an unmarked one returns.

## 7. Design text this changes (after approval, in the same PR as the build)

- `CONTROL_CONNECTIONS_DESIGN.md` 4.2: the closed list gains the MOVE handler's SYNC, plus the witness rounds for a
  marked SYNC. The sentence keeping every READ inside `read_linear` one-shot gets the MOVE exception.
- `CONTROL_CONNECTIONS_DESIGN.md` section 6: Paxos writes stay one-shot except PREPARE in a marked SYNC.
- `PORT_AUTHENTICATION_DESIGN.md` (as built, S3): kept connections on in TLS mode for the listed MOVE-path callers
  only, under rules R1-R6.

## 8. Related finding (not part of this proposal)

On loopback, every connection to a witness counts as known. That includes peers, nodes and `snc_ctl`. They all
share the 4-slot pending-handshake pool, and an eviction is silent. Locally, `s10_majority_loss` in TLS mode showed
0 evictions at the real size under 16 CPU burners. With the pool cut to 3 slots, it evicted and failed. So the
headroom is one slot. Kept connections would lower the pressure on that pool. The eviction log goes on main as its
own PR, and the pool is not resized without evidence.

## 9. Asked of Codex and Duet

Break R1-R6, and above all R5 (lost PREPARE) and R1 (reuse after expiry). Rule on the section 2 target, the build
order, and whether the measurement plan is enough for cody to decide on.
