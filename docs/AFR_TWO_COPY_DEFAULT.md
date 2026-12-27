# The two-copy default is not enforced under witness HA (PROPOSED)

Status: PROPOSED, docs only. No engine code, default, wire or format change. Nothing here is accepted until cody says
so. Evidence: `experiments/afr_two_copy_default`, main `f756aeb`, 2026-12-27.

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

FACT-RUN, real processes, SIGKILL, 3 of 3 each:

| Case | default | `--replica-timeout-ms 0` (control) |
|---|---|---|
| Witness pair, standby killed | OK after 2.0-2.1 s | no OK in 12 s; OK once the standby is back |
| Witness pair, primary killed | OK 2.0 s after the promotion | no OK in 12 s; OK once the old primary has rejoined |
| The same, standby without `--replica-of` | OK at once | **OK at once** |
| Static pair | exit 2 | no OK in 12 s |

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
2. Reads stop too: after a standby loss the primary's lease ends and it answers `E_STALE` (3 of 3), because it never
   records NOT READY.
3. The same value is the timeout that declares a silent standby down (`src/core/engine.cpp:976`,
   `src/core/replication.cpp:692`); at 0 a hung link is never dropped [FACT-SRC, not run].

**Alternative:** keep the timeout and the witness request; open the acknowledgement gate only with an explicit opt-in.
A scratch build with that change (one line at `allow_degrade(true)`, plus a start-up refusal of `--witness` without
`--replica-of`) was run once per case, exploratory: writes wait, reads keep answering, `STATUS` shows `blocked=2`,
and writes complete once the other node is back.

## 6. Cost

A two-node group stops accepting writes whenever either node is down: a crash, a restart, or after every failover
until the old primary rejoins in sync. Reads continue. That is the trade PR148 chose; PR155 leaves its
failover-availability cost "still to be revisited". Two copies and write availability together need a third data copy,
which the current design does not have.

## 7. Owner decisions

| # | Question | Recommendation |
|---|---|---|
| TC-1 | Record the default as a DEFECT against `m = 2` (new register row, section 8)? | **Yes** |
| TC-2 | Under witness HA, should writes wait by default while fewer than two copies are available, with reads continuing? | **Yes**: it is the November decision applied |
| TC-3 | Allow one-copy writes only with a new explicit flag, given on both nodes of the group (name proposed: `--allow-one-copy`)? | **Yes.** Not `--accept-acked-write-loss`, which accepts a different loss. Keep the timeout's meaning. A setting held in the witness record would be a format change: not now |
| TC-4 | Refuse to start with `--witness` and no `--replica-of` unless that flag is given? | **Yes**: otherwise a failover bypasses TC-2 |
| TC-5 | Report one-copy operation in `STATUS`, also for a node without `--replica-of`? | **Yes**, status only (AFR-R-28). Telling the client in the answer stays with AFR-D-14 |
| TC-6 | Build it now? | **Not yet**: Codex and Duet review this first, then a separate build go |

## 8. Proposed register row

For `docs/SNC_GUARANTEES.md`, not edited here because PR #707 changes that file. The number is assigned when it lands.

> AFR-R-(next) | Default sync group under witnesses admits writes on one copy without an opt-in | known in part (G-12
> VIOLATED, R-28) | G-11, G-12 | standby lost past `replica_timeout_ms`; every failover; a promoted node without
> `--replica-of` | E (`experiments/afr_two_copy_default`, 3 of 3) | **DEFECT** (proposed) | silent weakening, high |
> admission default | `docs/AFR_TWO_COPY_DEFAULT.md` TC-2..TC-5

## 9. What a default change would touch

Measured, exploratory: the 45 scripted tests that start servers or witnesses, once, on the scratch build of section 5.
26 pass and 19 fail; the same 19 pass on the unchanged build (`test_fail_closed` on a rerun alone; its first
run, beside two others, hit a port already in use). Several stop at their first failure, so more cases inside them may
need the flag.

- **Fail because the primary now waits (TC-2):** `test_async_failover`, `test_backup_restore` (the
  witness case), `test_baseline_ha`, `test_baseline_retry`, `test_ckpt_failover`, `test_port_auth_client`, `test_primary_lease`, `test_ready_order`,
  `test_restart_yield`, `test_sync_readiness`.
- **Fail because a standby has no `--replica-of` (TC-4):** `test_baseline_move`, `test_control`,
  `test_fail_closed`, `test_health_baseline`, `test_lab_witness_guard`, `test_lease_growth`, `test_port_auth_admin`,
  `test_promote_guard`, `test_xnode_proc`.
- **By reading, not run:** the `tls_suite` runs of these tests; `bench/run_failover.py` (kill, degraded, partition and
  rearm all write to a lone node), `bench/run_retries.py`; `bench/lab/lab.py` (standbys need `--replica-of`; its
  failover steps need a rejoin or the flag); `bench/profile_check.py` (Profile B must say which mode it runs);
  `docs/REPLICATION.md`, `docs/CLUSTER.md` and `docs/EXPERIMENTAL_BASELINE.md` where they say a promoted node runs
  alone.
- **Not affected:** the C++ engine tests, which set `replica_sync`, `replica_timeout_ms` and `allow_degrade` themselves.

Most of these tests want a lone primary on purpose; they would pass the flag. New tests: default waits after a standby
loss and after a failover, reads continue, writes complete after the rejoin, the flag restores today's behaviour, and
the refusal of TC-4.
