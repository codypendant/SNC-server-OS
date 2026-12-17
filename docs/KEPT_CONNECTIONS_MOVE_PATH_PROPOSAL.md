# Kept connections on the slot-move placement path in TLS mode: design proposal (PROPOSED)

Status: PROPOSED, for Codex and Duet. Authorizes nothing. No code until both approve and cody says yes, because it
changes #130's one-shot rule (`CONTROL_CONNECTIONS_DESIGN.md` 4.2, section 6) and the port-authentication rule that
keeps K0 connections off in TLS mode. It replaces section 6.5 of `TLS_RESUMPTION_PROPOSAL.md` (on #357's branch)
and answers Codex's section 6 findings (#357 comment 7810393870) and Duet's K1-K7
(`investigations/duet/review-r41-r45-fixes`, `REVIEW_PR382_and_TLS_PROPOSAL_s6.md`).

## 1. Problem

Every copy-ahead `MOVE STAGE` (4 objects) makes 8 one-shot dials in 4 sequential levels:
1. the driver to the destination's admin port;
2. the destination's `PLACEMENT SYNC` to one witness;
3. that witness's READ round, to all 3 witnesses, itself included;
4. its PREPARE round, to the same 3, with one synced promise each.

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

The `tls` job has passed at every head so far. This corrects the "known TLS-mode failure in CI" wording in the
resumption proposal. But the margin runs from 1 s to 22 s, depending on the hosted runner. In the two slow runs,
unrelated tests were 10-28% slower, and timing on the same machine before and after the merge was unchanged. So
INFERRED: the margin depends on the runner, and the job will flake. The coordinator has ruled that the deadline is
not lengthened and the test is not skipped.

## 2. Requirement (Duet K1)

Today the only stated requirement is the test: copy-ahead in TLS mode under 60 s on a 4-vCPU runner, with margin.
No production slot-move rate is stated. Proposed target, to be confirmed by cody before any build: TLS copy-ahead
time at most 1.5x plain on the same host, at p50 and at the worst of 10 runs. That is about 25 s on the dev VM.

## 3. Proposal

The rules below hold in TLS mode, and on the MOVE placement path only.

- **K3 first (Duet), no rule change.** A witness answers its own acceptor in-process instead of dialing itself.
  That removes 2 of the 6 witness dials. A promise is synced before it counts, exactly as on the wire. This is
  built and measured on its own before anything below.
- **K-drv.** The driver's MOVE steps use kept connections. They are already on #130's closed list (4.2). This
  turns that list on in TLS mode, for the driver only.
- **K-node.** The MOVE handler's `PLACEMENT SYNC` uses a kept connection. The start-barrier and promotion SYNCs
  stay one-shot (#130 4.2, 4.5).
- **K-rounds.** The witness runs the READ and PREPARE rounds of `read_linear` on kept peer connections, only for a
  SYNC that arrived marked as coming from a MOVE handler. Every `ha/<g>` machine, promotion, start barrier and lease
  stays one-shot.
- **The mark selects transport only (Duet K6).** The marked and unmarked paths run the same `read_linear`, with
  the same quorum, ballots and promises. A forged mark can only change which socket is used.
- **Tickets stay disabled.** Resumption is a separate decision (Codex), even though it is the only option that
  makes HA-path asks cheaper (Duet K2).

## 4. Rules for a kept connection (Codex's findings)

- **R1, validity on every reuse, at both ends.** Before each request, the dialer re-checks the stored peer
  certificate and the expected name. The certificate must not be expired, and the chain must still verify against
  the cluster CA loaded at start. The server checks the same for the dialer's certificate before it serves each
  request. Any failure closes the connection without sending.
- **R2, age cap (Duet K5: both checks, not either).** A kept connection is closed after at most 1 hour, or at the
  peer certificate's expiry warning, whichever comes first. Rotation is a restart, which closes the connections.
- **R3, descriptors bounded separately.**
  - Dialer, idle: at most 1 per (peer, channel).
  - Dialer, active: at most 1 per request in flight, with a hard cap of 4 per peer. Past the cap, a request
    dials one-shot as today. The high-water mark is measured (section 5).
  - Server, kept: at most 8 per peer, with the oldest idle one closed first. This is counted apart from the
    acceptor's pending-handshake pool, so kept connections never take handshake slots.
- **R4, discard on doubt.** A connection is closed, never reused, after any of: a timeout; a sequence-number
  mismatch; a short read; a TLS alert; an error reply. One request at a time per connection, with an echoed
  sequence number, so a late reply can never be taken for a new one.
- **R5, lost PREPARE reply.** If a PREPARE reply is lost, the connection is discarded and `read_linear` restarts
  with a fresh, higher ballot. It never re-sends on the same ballot. The acceptor's promise is synced before the
  reply, exactly as today, so a lost reply never loses a promise. A test must prove this (section 6).
- **R6, deadlines unchanged.** Every request keeps its current deadline, so failure detection does not move.

## 5. Measurement before any decision (Codex, Duet K4)

The estimates are INFERRED from idle levels scaled by two load factors, 1.49 and 1.77. They can't promise a
number: K-all about 20-21 s, K-both about 29 s, K-drv + K-node about 43 s. So each step is a prototype that is
measured before the next one:
- Measured only on the MOVE path, loaded and end to end.
- Copy-ahead time and STAGE p50/p99 in `test_s1` health, 10 runs, on the dev VM and in the hosted `tls` job.
- Reconnect counts and descriptor high-water marks.
- Steps in order: K3, then K3 + K-drv + K-node, then all four.
- Pass criterion (section 2): at most 1.5x plain at p50 and at the worst run, and no new failure in the full or
  `tls` suites.
- Stop at the first step that passes.

## 6. Tests required with the build

- **Expiry:** a peer certificate expires while its connection is idle. The next checkout closes the connection and
  re-dials, and the handshake is refused.
- **Rotation:** a witness restarts with a new certificate. Kept connections fail at once, re-dial, and verify the
  new name.
- **Delayed reply:** a reply held past the deadline. The connection is discarded, and the late bytes are never
  read as the next reply.
- **Lost PREPARE reply:** a fault hook drops the reply after the promise is synced. `read_linear` succeeds on a
  higher ballot, and the promise is on disk.
- **Saturated reconnects:** witnesses restart during a move while strangers flood the acceptor. The move finishes
  or fails within its deadlines, and no HA-path ask is delayed beyond today's.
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
order with K3 first, and whether the measurement plan is enough for cody to decide on.
