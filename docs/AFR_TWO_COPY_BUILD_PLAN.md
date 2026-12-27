# Build plan: strict two-copy default under witnesses

- **Status: PROPOSED.** No build is authorized (TC-6, `docs/handoff/TC_Two_Copy_Owner_Decision.md`).
- **Rule to build:** TC-2 to TC-5 of `docs/AFR_TWO_COPY_DEFAULT.md`. Citations are to main at `f756aeb`.
- **Not in it:** any one-copy option, a client, replication, witness or disk format change, a new flag, Rust (it has no
  replication), R640 runs.

## 1. The change

1. **The acknowledgement gate stays closed (TC-2).** `snc_server` stops calling `allow_degrade(true)`
   (`tools/snc_server.cpp:2391`). The shard then keeps holding completions (`repl_hold_`) while its standby is away,
   and reports itself blocked, which it already does while a grant is pending.
2. **NOT READY is still recorded while waiting.** This is required (Duet): the witnesses' answer to `NOTREADY` is what
   lets a primary without its standby's lease keep authority (`set_alone`, PL-1). Without it every read answers
   `E_STALE`, as with `--replica-timeout-ms 0` today. The request, its version rules and READY afterwards do not
   change; only the log text does ("NOT READY recorded; writes wait for the standby").
3. **`--witness` without `--replica-of` exits 2 (TC-4)**, beside the PL-6 checks (`tools/snc_server.cpp:908`), for
   primaries and standbys, with no override. `--replica-of` on a standby names its peer and is used once it is
   promoted.
4. **`STATUS` gains four fields (TC-5)**, appended to the line: `min_copies` (the configured minimum), `achievable`
   (`ha`, `local`, or `wait` when no durable write can be acknowledged now), `writes_waiting` (completions held for
   durability, summed over shards) and `reduced` (1 when earlier acknowledged writes may be on fewer copies than
   `min_copies`). Present on every node, with or without a sender.

The Engine API keeps `allow_degrade`: embedders and the C++ tests use it.

**Consequences to state in the docs**
- With no witness majority, NOT READY cannot be recorded, so reads stop as well as writes. Today is the same.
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
| **S3 the rule** | Section 1 items 1 to 3 together, the 10 TC-2 tests, the scripts, the new tests | Yes |
| **S4 records** | Register row (TC-1), AFR-G-12 and AFR-R-28 status, `REPLICATION.md` with the runbook, `CLUSTER.md`, `EXPERIMENTAL_BASELINE.md` | None |

Items 1 and 3 ship together: the gate without the refusal leaves the bypass open. S4's runbook text is reviewed with
S3 and merges right after it; no build with S3 and without S4 is released or run on the R640.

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
`test_restart_yield` y17 needs a primary that acknowledges alone to build its conflict. Under the rule that state
can come only from an older build or the Engine API, so S3 must build it that way or say why it cannot.

## 4. New tests

Real processes, with a negative control: the previous build must fail T1, T2 and T5.

| # | Test |
|---|---|
| T1 | Standby killed: no OK for 12 s; a read of an unchanged object answers; a read of the changed one waits; the same requests answer OK after the standby returns; balance exact |
| T2 | Failover: the same on the promoted node, until the old primary rejoins |
| T3 | Both killed, primary restarted with `--resume-single-copy`: writes wait until a cleared standby has seeded |
| T4 | A standby stopped (SIGSTOP), and a cut link, instead of killed: the timeout still declares it down, writes wait, then complete |
| T5 | `--witness` without `--replica-of`: exit 2, as primary and as standby |
| T6 | No witness majority while the standby is down: no OK, reads `E_STALE`; both recover |
| T7 | Primary killed while writes wait: the standby is not promoted (NOT READY); after the primary restarts, a resent sequenced write applies once |
| T8 | A client with a session times out, resends with the original session and sequence: applied once |
| T9 | Checkpoint, seed and catch-up all finish while writes wait |
| T10 | Two groups, one waiting: transfers and a slot move involving it wait and then finish; the other group is unaffected |
| T11 | `STATUS`: healthy, waiting, catching up, standalone, static pair at 0, static pair with the opt-in |

T4, T6, T7, T9 and T10 are untested today and are where this plan is most likely to be wrong. A failure there stops S3
and comes back to review.

## 5. Runbook changes (`docs/REPLICATION.md`, AFR-R-56)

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
