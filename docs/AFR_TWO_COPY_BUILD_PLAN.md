# Build plan: strict two-copy default under witnesses

- **Status: PROPOSED.** No build is authorized (TC-6, `docs/handoff/TC_Two_Copy_Owner_Decision.md`).
- **Rule to build:** TC-2 to TC-5 of `docs/AFR_TWO_COPY_DEFAULT.md`. Citations are to main at `f756aeb`.
- **Not in it:** any one-copy option, a client, replication, witness or disk format change, a new flag, Rust (it has no
  replication), R640 runs.
- **Rev 2** answers Codex's HOLD at `8d4c7be8` (#714 comment 8113381403): T6 and T7 are each split by timing, the read
  outage in section 1 is narrowed, `test_restart_yield` y17 stays mandatory (it still reaches its conflict, run), and
  S3 carries the start-up and recovery instructions.

## 1. The change

1. **The acknowledgement gate stays closed (TC-2).** `snc_server` stops calling `allow_degrade(true)`
   (`tools/snc_server.cpp:2391`). The shard then keeps holding completions (`repl_hold_`) while its standby is away,
   and reports itself blocked, which it already does while a grant is pending.
2. **NOT READY is still recorded while waiting.** This is required (Duet): the witnesses' answer to `NOTREADY` is what
   lets a primary without its standby's lease keep authority (`set_alone`, PL-1). Without it every read answers
   `E_STALE`, as with `--replica-timeout-ms 0` today. The request, its version rules and READY afterwards do not
   change; only the log text does ("NOT READY recorded; writes wait for the standby"). Everything that waits for
   "witness: granted" changes with it in S3: `test_async_failover`, `test_baseline_ha`, `test_baseline_retry`,
   `test_ckpt_failover`, `test_fail_closed`, `test_primary_lease`, `test_ready_order`, `test_restart_yield`,
   `test_sync_readiness` and `bench/run_failover.py`, keeping #716's rule that such a wait starts just before the
   standby is lost.
3. **`--witness` without `--replica-of` exits 2 (TC-4)**, beside the PL-6 checks (`tools/snc_server.cpp:908`), for
   primaries and standbys, with no override. `--replica-of` on a standby names its peer and is used once it is
   promoted.
4. **`STATUS` gains four fields (TC-5)**, appended to the line: `min_copies` (the configured minimum), `achievable`
   (`ha`, `local`, or `wait` when no durable write can be acknowledged now), `writes_waiting` (completions held for
   durability, summed over shards) and `reduced` (1 when earlier acknowledged writes may be on fewer copies than
   `min_copies`). Present on every node, with or without a sender.

The Engine API keeps `allow_degrade`: embedders and the C++ tests use it.

**Consequences to state in the docs**
- If the witness majority is lost **before** NOT READY is recorded, reads stop too once the lease ends (`E_STALE`). If
  it is lost **after**, the primary keeps authority for its term until it asks READY (`src/core/shard.cpp:3177-3181`),
  and reads of unchanged objects go on. No one-copy OK in either case. Read authority works as today.
- **A waiting write is in the primary's log.** Two copies can therefore still differ at the same LSN after a lone run,
  although nothing was acknowledged there. The restart yield, `ha-hold` and the conflict runbook stay necessary.
- `--replica-timeout-ms 0` with `--witness` still loses all reads after a standby loss. It is no longer needed for two
  copies, and the docs say not to use it there.
- A group with one member in the map must not be given `--witness`; it uses `--control` alone.
- A standby started without `--witness` is no bypass: it refuses the witnesses' `PROMOTE`, so it is not promoted
  (FACT-RUN, 3 of 3, 20 s each).

## 2. Slices

One PR each, Codex and Duet at the exact head, cody's merge tap.

| Slice | Contents | Behaviour change |
|---|---|---|
| **S1 set-up** | Every witness-managed standby in the 9 TC-4 tests and in `bench/lab/lab.py` gets `--replica-of`; one-member groups lose `--witness` | None in the engine or tools |
| **S2 STATUS** | The four fields, with tests in each state of section 4 | Admin `STATUS` only |
| **S3 the rule** | Section 1 items 1 to 3 together, the 10 TC-2 tests, the scripts, the new tests, and in `REPLICATION.md` the corrected start-up commands and recovery steps (section 5) | Yes |
| **S4 records** | Register row (TC-1), AFR-G-12 and AFR-R-28 status, the rest of `REPLICATION.md`, `CLUSTER.md`, `EXPERIMENTAL_BASELINE.md` | None |

Items 1 and 3 ship together: the gate without the refusal leaves the bypass open. The operator's instructions change in
the same PR as the behaviour, so no commit has one without the other.

**Upgrade.** No format changes, so old and new builds can talk. During a mixed pair the rule holds only while the
primary runs the new build. A command line with `--witness` and no `--replica-of` must be fixed before the upgrade.

## 3. Existing tests and scripts

Rule for every edit: a test that checked "the lone primary acknowledges" now checks the wait, then the OK of the same
request after the rejoin. No assertion about lost, duplicated or stale data changes. Each PR lists the old and the new
assertion side by side.

| Group | Files | Planned change |
|---|---|---|
| TC-4, S1 | `test_baseline_move`, `test_control`, `test_fail_closed`, `test_health_baseline`, `test_lab_witness_guard`, `test_lease_growth`, `test_port_auth_admin`, `test_promote_guard`, `test_xnode_proc` | `--replica-of` on standbys |
| TC-2, S3, a failover then writes | `test_async_failover`, `test_backup_restore` (H), `test_baseline_retry` (`q1_kill`, `q1_stop`, `q5_kill_kill`, `r11_guard`), `test_port_auth_client` (c4), `test_primary_lease` (b1), `test_sync_readiness` (`s3`, `s7`), `test_ready_order` (`c3`) | Bring the other node back, then require every pending write to complete |
| TC-2, S3, a standby loss then writes | `test_baseline_ha` (`q3_runtime`, `q3_restart`, `q4_normal`), `test_baseline_retry` (`b3_stalled_catchup`), `test_ckpt_failover`, `test_ready_order` (`c2`), `test_restart_yield` (y17), `test_sync_readiness` (`s4`) | Require NOT READY recorded and reads served within the old grant bound, and no OK until the standby is back |
| Scripts, S1 and S3 | `bench/lab/lab.py`, `bench/run_failover.py`, `bench/run_retries.py`, `bench/profile_check.py` | Rejoin before writing after a failover; `degraded` becomes a wait case; Profile B refuses `--witness` without `--replica-of` |

The list comes from one run of a scratch build; tests stopped at their first failure, so S1 and S3 may find more.
**`test_restart_yield` y17 keeps every check**: the failed hold write, the crash once the hold is durable, the conflict
exit, the refused later starts, and the divergent histories. Only its set-up line changes: the three deposits on the
lone primary are sent and not acknowledged. They are logged there, which is what the conflict needs. FACT-RUN on a
scratch build with item 1: no OK for the three deposits, and every later check of y17 passes, 3 of 3. S3 also runs y17
once with node 0's lone run on the previous build, for a mixed upgrade.

## 4. New tests

Real processes, with a negative control: the previous build must fail T1, T2 and T5.

| # | Test |
|---|---|
| T1 | Standby killed: no OK for 12 s; a read of an unchanged object answers; a read of the changed one waits; the same requests answer OK after the standby returns; balance exact |
| T2 | Failover: the same on the promoted node, until the old primary rejoins |
| T3 | Both killed, primary restarted with `--resume-single-copy`: writes wait until a cleared standby has seeded |
| T4 | A standby stopped (SIGSTOP), and a cut link, instead of killed: the timeout still declares it down, writes wait, then complete |
| T5 | `--witness` without `--replica-of`: exit 2, as primary and as standby |
| T6a | From confirmed READY, the witness majority is lost first, then the standby: after the lease ends every request answers `E_STALE`; no OK; both recover |
| T6b | The standby is lost, NOT READY is confirmed at the witnesses, then the majority is lost: a read of an unchanged object still answers; no OK for a write; recovers |
| T7a | Writes wait, NOT READY is confirmed at the witnesses, then the primary is killed: the standby is not promoted. After the primary restarts, the pending operation is resent with its original session and sequence, and its effect is there exactly once |
| T7b | The link to a proven standby is cut and the primary is killed while READY is still on record: promotion is allowed. Every write acknowledged before is there; the pending operation, resent the same way to the new primary, takes effect exactly once |
| T8 | A client with a session times out, resends with the original session and sequence: applied once |
| T9 | While writes wait, a checkpoint, a seed and catch-up must each finish; the waiting writes complete only after them |
| T10 | Two groups, one waiting. During the outage: the other group's own writes keep completing. Only after the rejoin: transfers and a slot move that involve the waiting group, each exactly once |
| T11 | `STATUS`: healthy, waiting, catching up, standalone, static pair at 0, static pair with the opt-in |

Every wait in these tests has a bound, and each test names what must progress during the outage and what the rejoin
releases. T4, T6, T7, T9 and T10 are untested today and are where this plan is most likely to be wrong. A failure in
any of them stops S3 and comes back to review.

## 5. Runbook changes, in S3 (`docs/REPLICATION.md`, AFR-R-56)

- **Step 1, standby gone for good:** `--resume-single-copy` starts the primary and serves reads; writes wait until the
  new standby has seeded. The step must say so, and must not promise service before that.
- **Step 2, growing one node into a pair:** the standby starts first and now needs `--replica-of` naming its peer.
- **Steps 3 and 4, a cleared or restored standby:** the same flag on every `--standby` command, and the same wait
  after `--resume-single-copy`.
- **Failing over again:** "the promoted node runs alone" becomes "serves reads; writes wait for the rejoin". Restarting
  the failed node is then what restores writes, so the supervisor with `--rejoin` matters more than before.

## 6. What is measured

On the development VM, exploratory, 5 runs each, old and new build:
- after a failover, the time from promotion to the first OK, with the old primary restarted at once, at 100K and 1M
  objects: the write outage an operator will see;
- after a standby returns, the time to the first OK, for 10 s and 60 s of waiting;
- after a standby loss, how long reads are refused before NOT READY is recorded;
- memory (`RESOURCES`: waiters, resident size) over 60 s of waiting under full client load, which must stop growing
  once every client is waiting;
- healthy steady-state throughput, expected unchanged. A drop beyond the runs' own spread stops S3.

## 7. Question for the owner, after Codex and Duet

| # | Question | Recommendation |
|---|---|---|
| TB-1 | Build S1 to S4 in this order, each with both reviews and your merge tap? | **Yes**, once Codex and Duet approve this plan |
