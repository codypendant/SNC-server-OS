# The two-copy default is not enforced under witness HA

Status: TC-1 to TC-5 ACCEPTED, TC-6 deferred (cody, 2026-12-27, `docs/handoff/TC_Two_Copy_Owner_Decision.md`). No build
is authorized; the plan is `docs/AFR_TWO_COPY_BUILD_PLAN.md`. Nothing is built.
Evidence: `experiments/afr_two_copy_default`, main `f756aeb`, 2026-12-27.

Rev 2 answers the HOLDs of Codex (#713 comment 8112941448) and Duet (`6127f64d`) at `a18ee040`; both confirm the
finding. Changed: TC-3 (the opt-in belongs to the group, not to each node), the read and write wording, and new runs:
one request held open across the rejoin, reads of changed and unchanged objects, different settings per node, and
`--resume-single-copy`.

## 1. Finding

**Under witness HA, a group started with default flags acknowledges writes that are on one copy.** That departs from
the owner's `m = 2` default. The supported static pair matches it.

- **The decision** (`docs/handoff/PR148_Owner_Decisions.md` section 3, 2026-11-16, ACCEPTED): with fewer than two
  durable copies, "new writes are refused or wait"; `m = 1` "only through an explicit per-group setting"; one-copy
  writes are "LOCAL_DURABLE, never HA_DURABLE"; "Do not silently weaken the default to improve availability."
- **No later owner decision found that changes it.** PR155 (item 4), PR157, PR160 and PR171 restate it. PL-6/B (2026-12-26)
  covers only the static pair, and chose waiting. PL-1 (2026-12-23) accepted that a primary with NOT READY on record
  keeps authority to serve; it says nothing about how many copies a write needs, and reading it as `m = 1` would be the
  silent weakening PR148 forbids.
- **Partly on record already.** `docs/SNC_GUARANTEES.md` marks AFR-G-12 VIOLATED, and AFR-R-28 covers the missing
  report. Neither names the admission itself: that no setting was needed to get `m = 1`.

## 2. What each setup does today

| Setup | Default flags, one node lost | Matches `m = 2` |
|---|---|---|
| Static pair (`--replica-of`, no `--witness`) | Refuses to start (PL-6, exit 2). Supported with `--replica-timeout-ms 0`: writes wait | Yes |
| Static pair with `--accept-acked-write-loss` | OK on one copy after 2 s | Yes, by explicit opt-in |
| Witness HA, standby lost | OK on one copy after 2 s | **No** |
| Witness HA, after a failover | The promoted node answers OK alone after 2 s, until the old primary rejoins in sync | **No** |
| Witness HA, promoted standby started without `--replica-of` | OK on one copy at once, whatever the timeout | **No** |

How it happens [FACT-SRC]: `replica_timeout_ms` defaults to 2000 (`include/snc/snc.h:404`). Past it a gated primary
asks the witnesses (`NOTREADY`), which grant it to the current term without asking for an opt-in, and `snc_server`
then calls `allow_degrade(true)`. A node with no `--replica-of` has no replication sender, so nothing holds its
acknowledgements. `bench/lab/lab.py` starts its standbys that way (`start_node`: only member 0 gets `--replica-of`).

What the grant does protect: while it is out, the witnesses promote nobody, so a failover does not lose the one-copy
writes. They are lost if that one machine's data is lost.

## 3. Evidence

FACT-RUN, real processes, SIGKILL, 3 of 3 each. Every write is one request on one connection, kept open to the end;
in every run with a rejoin, the final balance equals the start plus one per OK.

| Case | default | `--replica-timeout-ms 0` (control) |
|---|---|---|
| Witness pair, standby killed | OK after 2.0 s | no OK in 12 s; the same request answers OK once the standby is back |
| Witness pair, primary killed | OK 2.0 s after the promotion | no OK in 12 s; the same request answers OK once the old primary has rejoined |
| The same, standby without `--replica-of` | OK at once | **OK at once** |
| Both killed, primary restarted with `--resume-single-copy` | OK after 2.0 s | no OK in 12 s; OK once the standby is back |
| Static pair | exit 2 | no OK in 12 s |

**Waiting is not refusing.** The waiting write is already applied and logged on the primary; only its OK is withheld.
Until then it is in doubt. A client that gives up may resend it only with its original session and sequence, if it was
sent with them and the session has not expired. A new session cannot recognise an earlier unsequenced write, so that
client must reconcile the outcome itself. A primary without authority answers `E_STALE` instead, before applying
anything.

**A setting on each node does not bind the group** (one node at the default, the other at 0): whichever node is primary
follows its own flag. With node 0 at the default and node 1 at 0, node 0 acknowledges alone when it loses node 1, and
node 1 waits after a failover. Reversed, node 0 waits and node 1 acknowledges alone. 3 of 3 for all four.

**What a client is told: nothing.** The OK has the same status, flags and size on one copy as on two.

**What an operator can see:** admin `STATUS` shows `degraded=2` (both shards) and `live=0`; the node logs "continuing
without it". Without `--replica-of`, `STATUS` shows `degraded=0`; `role=n` is the only sign.

**Not tested:** network partitions, a hung standby, multi-group clusters, loss of the surviving disk.

## 4. What existing fixes cover

- **PL-6 refusals (#671):** static pairs and async pairs under witnesses. Not a sync pair under witnesses.
- **AFR-R-56 (#689, #692, #696):** restarts. A restarted primary does not serve until its standby answers, unless the
  operator passes `--resume-single-copy`. So a restart with the standby gone waits, while a primary that kept running
  goes on alone.

## 5. Why not just set the default to 0

1. It does not cover the third case above.
2. All reads stop after a standby loss: the primary's lease ends and it answers `E_STALE` (3 of 3), because it never
   records NOT READY.
3. The same value is the timeout that declares a silent standby down (`src/core/engine.cpp:976`,
   `src/core/replication.cpp:692`); at 0 a hung link is never dropped [FACT-SRC, not run].

**Alternative:** keep the timeout and the witness request, and keep the acknowledgement gate closed (nothing calls
`allow_degrade(true)`). A scratch build with that change, plus a start-up refusal of `--witness` without `--replica-of`,
gave 3 of 3 (exploratory, `output_prototype.txt`):
- after a standby loss, a failover, or a `--resume-single-copy` restart, no write got an OK in 12 s; the same request
  answered OK once the other node was back;
- a read of an object whose last write is on two copies answered; a read of the object just written waited, as reads
  wait for the durability of what they return (`src/core/shard.cpp:663-666`, `shard.h:576-579`);
- `STATUS` showed `blocked=2`.

## 6. Cost

**A two-node group acknowledges no durable write while either node is down**: a crash, a restart, or after every
failover until the old primary is back in sync. Failover then protects acknowledged writes and most reads, not write
availability. An object with a waiting write cannot be read normally either. That is the trade PR148 chose; PR155
leaves its failover-availability cost "still to be revisited". Two copies and write availability together need a third
data copy, which the current design does not have.

## 7. Owner decisions

| # | Question | Recommendation | Codex, Duet on rev 1 |
|---|---|---|---|
| TC-1 | Record the admission default as a DEFECT against `m = 2`, separate from AFR-R-28 (section 8)? | **Yes** | yes, yes |
| TC-2 | Under witness HA, withhold the OK of a durable write until it is on two copies, at the cost in section 6? Reads keep answering when the primary has authority and what they return is on two copies | **Yes**: it is the November decision applied | yes with narrower read wording (now used), yes with the cost stated |
| TC-3 | Ship that strict default with no one-copy option at all, and design `m = 1` separately as a setting of the group (section 7.1)? | **Yes** (changed: rev 1 proposed a flag on each node) | no to rev 1's flag; Codex asked for this |
| TC-4 | Refuse to start a data node with `--witness` and no `--replica-of`, would-be standbys included, with no local flag to override it? | **Yes**: otherwise a failover bypasses TC-2 | yes, yes |
| TC-5 | Have `STATUS` report the configured minimum, the durability achievable now, blocked writes, and reduced redundancy, also on a node with no replication sender? | **Yes**, status only. Telling the client in the answer stays with AFR-D-14 | yes, yes |
| TC-6 | Build it now? | **Not yet**: a separate build go after TC-1 to TC-5 | defer, defer |

### 7.1 Where `m = 1` would live (direction only, not part of a yes to TC-3)

- `docs/AFR_001_CORE_DECISIONS.md` 3.2 already proposes a minimum set size "recorded in the group record", which the
  witnesses hold. A primary would then open its gate only on a grant that says the group's minimum is 1.
- The setting would survive restart, promotion and rejoin, because each primary gets it from the record with its grant,
  never from its own command line.
- A missing, unreadable or unknown value means 2.
- It changes the witnesses' stored state and a reply, so it needs its own design, review and owner decision.

`--resume-single-copy` does not change the minimum. It lets a primary start without its standby's answer; its writes
still wait for a second copy.

## 8. Proposed register row

For `docs/SNC_GUARANTEES.md`, not edited here because PR #707 changes that file. The number is assigned when it lands.

> AFR-R-(next) | Default sync group under witnesses admits writes on one copy without an opt-in | known in part (G-12
> VIOLATED, R-28) | G-11, G-12 | standby lost past `replica_timeout_ms`; every failover; a promoted node without
> `--replica-of` | E (`experiments/afr_two_copy_default`, 3 of 3) | **DEFECT** (proposed) | silent weakening, high |
> admission default | `docs/AFR_TWO_COPY_DEFAULT.md` TC-2 to TC-5

## 9. What a default change would touch

Measured, exploratory: the 45 scripted tests that start servers or witnesses, once, on the scratch build of section 5.
26 pass and 19 fail; the same 19 pass on the unchanged build (`test_fail_closed` on a rerun alone; its first run, beside
two others, hit a port already in use). Several stop at their first failure, so they may hold more affected cases.

- **Fail because the primary now waits (TC-2), 10:** `test_async_failover`, `test_backup_restore` (the witness case),
  `test_baseline_ha`, `test_baseline_retry`, `test_ckpt_failover`, `test_port_auth_client`, `test_primary_lease`,
  `test_ready_order`, `test_restart_yield`, `test_sync_readiness`.
- **Fail because a standby has no `--replica-of` (TC-4), 9:** `test_baseline_move`, `test_control`, `test_fail_closed`,
  `test_health_baseline`, `test_lab_witness_guard`, `test_lease_growth`, `test_port_auth_admin`, `test_promote_guard`,
  `test_xnode_proc`.
- **By reading, not run:** the `tls_suite` runs of these tests; `bench/run_failover.py` and `bench/run_retries.py`
  (they write to a lone promoted node); `bench/lab/lab.py` (standbys need `--replica-of`, its failover steps a
  rejoin); `bench/profile_check.py` (Profile B); `docs/REPLICATION.md`, `docs/CLUSTER.md` and
  `docs/EXPERIMENTAL_BASELINE.md` where they say a promoted node runs alone; and the AFR-R-56 runbook in
  `docs/REPLICATION.md`, whose steps 1 to 4 start standbys without `--replica-of` or expect writes after
  `--resume-single-copy` (Duet N-1).
- **Not affected:** the C++ engine tests, which set `replica_sync`, `replica_timeout_ms` and `allow_degrade` themselves.

With no one-copy option (TC-3), tests that write to a lone primary on purpose must bring the other node back first or
expect the wait. The build plan decides each one; no assertion is dropped to get green.

New tests a build needs: section 3's cases as regressions, both kinds of read, one request held across the rejoin, the
`--resume-single-copy` case, the TC-4 refusal, and the TC-5 fields with and without a sender.
