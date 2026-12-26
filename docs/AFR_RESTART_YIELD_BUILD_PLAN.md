# AFR-R-56 build plan: restart yield (Y1) with promotion proof (R1)

- **Status: PROPOSED.** This is a plan for the combined review that `docs/handoff/AFR_R56_Owner_Decision.md`
  (decision 6) asks for before any build go. Nothing here is built. The build go goes back to cody after Codex and
  Duet have reviewed this plan.
- **Design:** `docs/AFR_RESTART_YIELD_DESIGN.md` rev 3 (#674). Citations are to main at `af274223`.
- **Rev 2** answers Codex's HOLD at `a67fb345` (#683 comment 8086087974): a stale NOT READY is fenced (3.1), the
  record's node identity is defined (4.1), the cutover and the S2-before-S3 window are bounded (5), and P6a is scoped
  to standby promotion (2).
- **Owner direction already given (2026-12-26):** Y1 only together with R1; never serve on an unanswered probe; proof
  per shard, current process, current term, checked where a promotion executes; no acknowledged-LSN field now.

## 1. Slices

Each slice is one PR, with Codex and Duet at the exact head and cody's merge tap. Y1 must never be released without R1,
so the order is fixed and slice 3 waits for slice 2 to merge.

| Slice | Contents | Code areas |
|---|---|---|
| **S1 proof** | Wire SNCREPL6. The primary sends a per-shard `proven` control frame while that shard's sync readiness predicate holds for the current link. The standby keeps `proven = (term, shards)` in memory: cleared at process start and on a term change, kept across link loss, never set by Y1's probe. STATUS reports `proven=0|1`. Nothing uses it yet | `replication.h/.cpp`, `shard.cpp`, `snc_server.cpp` STATUS |
| **S2 promotion guard** | `PROMOTE <term> <uuid>`. The guard runs in the promotion path just before `eng.promote()`, and a SIGUSR1 without an accepted request is ignored. Bare `PROMOTE` is refused. `PROMOTE FORCE <term>` only on the node the record names. The witness sends the arguments on every retry, proposes only for `proven=1`, and logs a refused decided promotion once per term. The witness gains a linear read of `ha/<g>` that also names the asking node's slot (4.1). Rule RJ (section 4). `reverse.py` becomes a regression test | `snc_server.cpp` (admin handler, main loop, `--rejoin`), `snc_witness.cpp`, `paxos.h` |
| **S3 restart yield** | The NOT READY fence (3.1), node and witness. Y1 steps 0-5, with step 1 probing in the degraded case too (3.1). `ha-hold` (file, fsync, directory fsync) before NOT READY. NOT READY on a linear base. Distinct exit statuses for yield, hold, no majority and unanswered. Never serve on a timeout. `case3.py` becomes a regression test | `snc_server.cpp` start, `Engine::start` order, `shard.cpp` before `finish_recovery` |
| **S4 records** | The R2′ text in section 2, the register row AFR-R-56 (FIXED IN C++, reference configuration), `REPLICATION.md` (proof, yield, hold, FORCE, cutover), the operator runbook for `ha-hold` and FORCE, `STATUS.md` | docs only |

Rust has no replication, so no slice touches it.

## 2. Contract text (R2′), exactly what changes

R2′ is conditionally frozen (`docs/AFR_001_R2_AND_SINGLE_COPY.md` 3; owner 2026-11-17). Frozen rules 1-5, P1-P4, P7
and S1-S5 do not change. The new text lands in S4 and fills clauses that the freeze excluded or left as TEXT ONLY.

| Clause | Today | New text (proposed) |
|---|---|---|
| **P5, silent-loss clause (excluded, O4)** | "unless that copy was silently lost (G-14(b), D-02 on HOLD)" | Within one fault, a copy that lost its newest flush is not promotable: a standby by R1 (it restarted, so it is unproven), a primary by Y1 (it yields or holds). Two faults stay outside, as section 7 of the design states |
| **P6** | `j` attests local facts in STATUS | For **standby promotion only** (a witness promoting a standby to `t+1`, and `PROMOTE FORCE` on a standby): `j` holds proof for every shard, from a primary of its current term, since its process started. **The attestation is checked by `j` itself where the promotion executes**, not only by the witness at proposal (new clause P6a). P6a does not apply to 4.2's sole-copy re-promotion of a restarted degraded primary, which keeps P2-P7 as frozen |
| **R6.0** | "a restarted primary never serves its old term again" | Unchanged. New clause R6.0a describes how the reference configuration meets R6.0 when the standby may be ahead: the linear read, the probe, yield, hold, and never serving on a timeout. Restarts where every shard is behind or equal still resume the old term. That is the known R6.0 nonconformance, recorded and not changed here |
| **4.2 (degraded re-promotion)** | frozen | Unchanged. A degraded group stays a single copy (D02-3) |

## 3. Witness state machine

- **No new state and no state-file format change.** The `ha/<g>` value keeps its fields (term, primary, uuid, degraded,
  version).
- **New behaviours:**
  - A linear read of `ha/<g>` for nodes (S2). Today `READ` returns one acceptor's learned value (`paxos.h:141-145`).
    The linear read finishes a value that was chosen but announced to nobody, as READY does (`snc_witness.cpp:504-510`).
  - NOT READY on a linear base when a node asks for a hold (S3). Today NOT READY always takes a fresh version
    (`snc_witness.cpp:493-495`). For a hold, the base read must see a promotion that was chosen but not yet announced,
    so that the reply can say "a later term exists".
  - The promotion retry sends `PROMOTE <decided term> <uuid>` (S2), and eligibility also requires `proven=1`.
- **What never changes:** a decided promotion is never undone (`snc_witness.cpp:1068-1069`). An unproven decided node
  leaves the group unavailable (design section 6). An automatic re-decision toward the other node is not proposed.

### 3.1 A stale NOT READY is fenced (rev 2, Codex HOLD item 1)

**The schedule (Codex; the transition FACT-CODE, the cluster schedule INF).** Witness W0 holds a queued NOTREADY.
The primary times out and retries; W1 chooses it (v2), then READY (v3), and both copies persist write X. The
primary loses its newest flush and restarts; its probe sees X ahead, so it yields. Before the promotion, W0 finishes
the old request: the term still matches, and NOT READY is chosen at v4 (`snc_witness.cpp:513-542` refuses a NOT READY
only for another space or another term). The primary's next linear read sees "degraded at its own term", skips the
probe, and serves without X. One storage fault is enough. The witness has no request expiry (`docs/SYNC_READINESS.md`
F7).

**Fence (S3, witness and node).** `DEGRADE` and `NOTREADY` carry `after=N`, the latest version this node was
answered, as READY already does. The witness refuses one when the base is READY at a version above `N`
("ready since v=M"). The node then reads linearly and asks again with the new `N`. A NOT READY on a base that is
already NOT READY at this term is chosen as today. A refused NOT READY means the primary stays blocked rather than
running alone, so the safe direction holds; the cost is one more round when a reply was lost.

**Second guard (S3, node).** Y1 step 1 no longer skips the probe when the record is degraded at the node's own term.
It probes. Any shard ahead or in conflict leads to a hold (`ha-hold`, then exit), never to serving. The witnesses
promote nothing from a degraded record, so a yield would help nothing. An unanswered probe in the degraded case
continues as today: the group was already a single copy (D02-3).

**Tests (S3):** T23, a stale NOT READY released **before the primary's first linear read**, is refused, and the
primary yields. T24, the same release **between the yield and the supervisor's retry**, is refused, and the retry
yields again. T25, with the fence mutated out, the second guard still holds in T23 and T24.

## 4. Rule RJ: `--rejoin` under witnesses (Codex's required item)

**Today (FACT-CODE, `snc_server.cpp:1119-1137`).** `--rejoin` asks its peer. If the peer is primary of the same space,
the node moves its directory aside and starts as its standby. In every other case, including an unreachable peer,
it prints "starting as primary" and starts as primary with its existing directory. That start takes the start barrier
(`engine.cpp:1175-1203`) outside `eng.promote()`, so neither R1 nor Y1 guards it.

**RJ (proposed, S2).** With `--witness`, `--rejoin` decides from the linear read of `ha/<g>`, not from the peer's answer:

| Witness record | Outcome |
|---|---|
| no majority answers | refuse to start (distinct status); never start as primary |
| names the peer as primary | standby as today: move aside, then reseed when the peer answers; while the peer is unreachable, wait or refuse, never start as primary |
| names this node as primary at its durable term | a restarted primary: Y1 (S3) decides |
| names this node at a term above its durable term (a decided promotion it never executed) | refuse ("decided promotion, no proof in this process"). Only `PROMOTE FORCE` on this node, by an operator, can serve |
| degraded at this node's term | single copy, as today (D02-3) |

Step 0 (`ha-hold`) runs before any `--rejoin` decision, and so before the directory is moved aside.

### 4.1 Who the record names (rev 2, Codex HOLD item 2)

**Today (FACT-CODE).** The record stores `primary` as a slot index, 0 for the witness's `--primary` endpoint and 1
for `--standby` (`snc_witness.cpp:117-131`). Both nodes of a pair share the space UUID and are given no member index
(`tests/test_health.py:380-419`). So a node cannot tell from the record alone whether it is named.

**Rule.** The slot is bound to the node's admin endpoint as configured on the witnesses, and that binding never
changes with the role: promotion flips `primary`, not the slots.
- The linear read takes the asking node's admin endpoint and answers with the slot it matches. No match, or two
  matches, is refused ("ambiguous identity"), and the node refuses to start or to promote.
- A node that serves on another address than the one configured is refused. The operator fixes the configuration.
- Every witness of the group must hold the same two endpoints. Disagreement is refused at the read.

**Promotion checks at execution (S2).** A witnessed promotion executes only if a linear read at execution shows
the decision for this group, this UUID and this node's slot at exactly the local term plus one, and the node holds
proof. Same-term and skipped-term requests are refused. `PROMOTE FORCE <term>` waives only the proof: the record
must still name this slot at exactly local plus one (`Engine::promote`, `engine.cpp:1678`, `:1724`, is the path both
take).

Without `--witness`, `--rejoin` is unchanged. Pairs without witnesses are already refused or need
`--accept-acked-write-loss` since PL-6 (#671).

## 5. Wire and version handling

- **SNCREPL6:** `kMagic` becomes `SNCREPL6`. One frame kind, `kFrameProven = 3` (len 0, `first_lsn` = the primary's
  durable LSN that the predicate covered, `last_lsn` = the term). No struct size changes.
- **Mixed versions fail closed.**
  - The handshake already refuses another magic by name ("another replication version: a mixed pair does not run",
    `replication.cpp:529-532`; `:807`). A mixed pair never becomes READY, so no automatic promotion follows.
  - Admin, new node with an old witness: the old witness sends bare `PROMOTE`, which is refused, so there is no
    automatic failover.
  - Admin, old node with a new witness: `PROMOTE <term> <uuid>` gets "NO unknown request" (`snc_server.cpp:1778`), so
    there is no automatic failover.
  - Seed protocol: unchanged (SNCSEED4).
  - The upgrade is a coordinated cutover, as for the primary lease (`docs/AFR_PRIMARY_LEASE_DESIGN.md` 5.6). Both nodes
    and every witness are upgraded together, and the cutover resumes from the witnesses' term and roles.
  - Old DEGRADE and NOTREADY without `after=` are refused by a new witness (3.1), so an old primary cannot run alone.
- **What a refused handshake does not do (rev 2, Codex HOLD item 3).** It does not revoke a READY recorded before the
  cutover, nor a promotion decided but not executed.
  - **Retained READY:** after the cutover the standby starts unproven, so it cannot be promoted until a new-build
    primary proves it. A primary that restarts with an old READY goes through Y1 (after S3).
  - **Decided but unexecuted promotion:** the new-build node has no proof in its new process, so it refuses. The group
    is unavailable until `PROMOTE FORCE` on the named node, or until the operator restores. This is stated in the
    runbook (S4).
- **Between S2 and S3.** Main then has R1 without Y1. For the restart half that is today's behaviour, no worse; for the
  reverse half it is better. Main between those merges is not a release: no build after S2 and before S3 is deployed
  or run on the R640. The owner record already says Y1 never ships without R1, and the reverse holds here too: the
  release is S1-S3 together.
- **BP-2 (decision 5 revisited, as Codex and Duet asked).** An acknowledged-LSN field could ride in the same bump at
  little extra cost. It still leaves the newest acknowledgement ambiguous for one round trip, so it changes no yield and
  no safety outcome (design section 3). **Recommendation: leave it out.**

## 6. Tests and negative mutations

Each test is deterministic, uses the existing hooks (`--debug-admin`, witness `--debug 1`, `DEBUG HOLD/RELEASE`,
SIGSTOP) or a new hook named in its slice, and runs in ctest. Every slice must catch its mutations with a test that
leaves the mutated state in place.

**S1**
- T1: STATUS `proven=0` at standby start, and `proven=1` after catch-up under the predicate.
- T2: an idle, caught-up pair becomes proven.
- T3: a regressed standby restart, with pings delivered and data held back, stays `proven=0`.
- T4: losing the link keeps `proven=1`; a term change clears it.
- T5: a mixed SNCREPL5/SNCREPL6 pair refuses by name and is never READY. With a READY retained from before the
  cutover, the unproven new-build standby is not promoted.
- Mutations: marker sent on `in_sync` instead of the readiness predicate; `proven` read from disk; link loss clears
  `proven`.

**S2**
- T6, restart window (a): the standby restarts after the witness's STATUS and before the decision. No promotion.
- T7, restart window (b): the standby restarts after the decision and before `PROMOTE`. No promotion, the witness
  logs the refusal, and the group is unavailable.
- T8: the first promotion reply is lost. Exactly one promotion, no double term.
- T9: a SIGUSR1 without an accepted request does not promote.
- T10: bare `PROMOTE` is refused; FORCE on a node the record does not name is refused; FORCE on the named node
  promotes and logs possible loss.
- T11: an old-build witness with a new node, and a new witness with an old node: no promotion either way. A
  promotion decided before the cutover and not executed is refused by the new node, and recovers only through
  `PROMOTE FORCE`.
- T11b: a `PROMOTE` at the node's own term, and one at local plus two, are refused; ambiguous identity (two
  endpoints matching, or none) is refused.
- T12 (RJ): `--rejoin` with the peer unreachable and the record naming the peer does not start as primary. Tested
  separately from a successful reseed.
- T13 (RJ): `--rejoin` with the record naming this node at a decided T+1 and the peer down refuses, then the
  operator's `PROMOTE FORCE` on that node recovers the group end to end.
- T13b (RJ): `ha-hold` present refuses before `--rejoin` moves anything aside.
- T14 (RJ): `--rejoin` with no witness majority refuses.
- T15: `reverse.py` (damaged) gives no promotion, and the acknowledged create is never served as missing.
- Mutations: guard only in the admin handler; witness ignores `proven`; retry without the term; FORCE without the
  record check; promotion accepted at the same or a skipped term; slot taken from the role instead of the endpoint; `--rejoin` unreachable branch starts as primary.

**S3**
- T16: `case3.py` (damaged) yields, the standby is promoted, and acknowledged deposit 8 is present.
- T17: hold transition. Crash before `ha-hold` is durable, crash after it and before NOT READY, NOT READY chosen with
  the reply lost, and a promotion chosen concurrently with the NOT READY proposal. The old primary never serves, and
  the outcome is the proven standby or nothing.
- T18: `ha-hold` refuses every later start until it is removed.
- T19: an unanswered probe never leads to serving, at any elapsed time. "Ahead", then unanswered on retry, never
  serves.
- T20: no witness majority, never serves.
- T21: the joint case (primary lost its newest flush, standby restarted) gives no promotion and no serving.
- T22: an `ha-hold` write or directory fsync error exits without sending NOT READY.
- Mutations: NOT READY accepted without `after=`; skip the probe when degraded; drop the probe; compare `>=` instead of `>`; ignore the CRC; NOT READY before the probe; NOT READY before
  `ha-hold` is durable; plain `READ` in step 1; treat an unanswered shard as behind; serve after `failover_ms`.

**Every slice:** fast and TLS suites green at the head, and full-suite CI dispatched once.

## 7. What the build does not include

- D02-3 (single copy), two-fault cases, and the hidden-prefix case of AFR-R-03 (design section 7).
- An automatic re-decision of a refused promotion.
- R640 runs, and any change to `failover_ms`, lease or timeout values.

## 8. Questions for cody (after Codex and Duet)

- **BP-1, build go:** build S1-S4 in this order, under section 1's rules. A yes authorizes the four PRs, the SNCREPL6
  bump with a cutover upgrade, the NOT READY fence (a witness request change), and the R2′ text in section 2. **Recommended: yes.**
- **BP-2, acknowledged-LSN field:** leave it out of SNCREPL6 (section 5). **Recommended: yes, leave it out.**
- **BP-3, rule RJ:** under witnesses, `--rejoin` decides from the linear witness read, by endpoint-bound slot (4.1),
  and never falls back to starting as primary (section 4). A yes accepts that a supervisor restart with no witness majority, or with an unreachable peer
  that the record names, is an outage. **Recommended: yes.**
