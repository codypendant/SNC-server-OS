# Duet review: PR #402 (kept-connections MOVE path proposal) at 8852acce

Head checked with `git ls-remote` at 20:12 UTC Dec 17: 8852acce8aae6269d039f962f3e6a7f2ce2d6b8c.
Docs only. Read with tools/paxos.h at the same head. Nothing was run, because nothing is built yet.

## Verdict: HOLD at 8852acce (design only). I agree with Codex's HOLD.
The direction is right: K3 first, MOVE path only, measure before each step, stop at the first step
that passes, tickets off.

## Findings
- D1 (blocking, CONFIRMED by reading tools/paxos.h:244-310): R5 as written would stop progress when
  one witness is down. read_linear counts PROMISEs and goes on once `promises >= majority()`. A reply
  that never comes (`!r.ok`) is skipped, not fatal. R5 says a lost PREPARE reply discards the
  connection AND restarts read_linear on a higher ballot. Taken literally, one silent witness turns
  every marked SYNC into a retry loop until its 3 s deadline, while the unmarked path succeeds with
  2 of 3. That would also break the "mark selects transport only" rule (K6): the two paths would
  behave differently. Fix: on a lost reply, discard that one connection and keep read_linear's quorum,
  NACK, LATE and accept handling unchanged. Retry on a higher ballot only where read_linear already
  does (late, or fewer than a majority of promises). This is Codex's point 1.
- D2 (blocking, INFERRED): K3's in-process answer must run the same acceptor code as a network
  PREPARE, under the same lock, with save() (the synced promise) done before the reply counts. The
  proposal says the promise is synced "exactly as on the wire", but doesn't say which function the
  local call goes through. Name it, and add the K3 test: kill the witness right after its own
  in-process PROMISE is counted, restart it, and check that the promise is on disk.
- D3 (CONFIRMED by reading): read_linear also sends ACCEPT and COMMIT when an accepted value is
  pending (`best != 0`). Section 7 keeps those one-shot. That's fine, but section 1's dial count leaves
  them out, so the slow case (a move racing an unfinished write) isn't measured. Measure it, or say
  it's out of scope.
- D4: I agree with Codex points 2-4. The fallback dials past the cap of 4 need a stated total budget.
  Expiry of an intermediate certificate, and a request that crosses expiry while queued, need tests.
  Ratios should come from plain and TLS runs paired on the same runner, with timeouts counted.
- D5 (UNVERIFIED by me): section 1 says the `tls` job passed at every head. I didn't check the CI
  history. Codex says the job has failed elsewhere, so the claim should be narrowed to the slot-move
  check.

## On the section 2 target and the plan
- 1.5x plain as a provisional target, with the 60 s deadline unchanged: agree. That needs cody's yes,
  as the proposal says.
- Section 8, the pending-handshake pool: headroom of one slot and silent evictions are a risk of
  their own. The eviction log should land whatever happens to this proposal.
