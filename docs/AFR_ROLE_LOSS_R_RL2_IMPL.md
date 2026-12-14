# R-RL-2 implementation (MERGED, PR #279, `04a8a2be`)

Status: **MERGED** 2026-12-14 as `04a8a2be` (squash of #279 at `c12a6701`; final-head full suite green). Owner cody, 2026-12-13 23:10 UTC, "Yes." to the coordinator's ask to build R-RL-2
as one bounded C++ slice per this document plus the power-loss test T11, with three-way adversarial verification,
final-head CI, recovery and replication tests and sanitizer qualification before any merge; out of scope RL-B, witness
architecture changes and general disaster-recovery tooling. Built in PR #279; Codex review of `a84e3063`: CONDITIONAL
APPROVE, merge after final qualification and the corrections recorded in section 5.

History: Codex APPROVED this proposal for documentation merge at `0a2443fd` with one addition, T11, and recommended
the slice; that review was not an authorization. Codex approved `docs/AFR_ROLE_LOSS_RECOVERY.md` (revision 3, merged
`cb6d4967`) for documentation only and asked for R-RL-2 back "as a bounded implementation proposal with its
crash-ordering and role-transition tests" (re-review of `b5a0d8a`, relayed by cody 2026-12-13 22:06 UTC).

Unchanged by this proposal: the L1-F start gate (`engine.cpp:1099-1106`), AFR-G-01 (PARTIAL), RL-B (UNRESOLVED, a
separate owner contract decision), the recorded counterexamples, wire and on-disk formats. Rust has no replication:
nothing to do there.

Line numbers are main at `cb6d4967` [FACT-SRC].

## 1. Change (C++, about 25 lines)

1. **Remove helper** (`storage.cpp`, beside `write_lease_authority` at `:248`): `remove_lease_authority(dir)` unlinks
   `DIR/lease_authority`; `ENOENT` is success; any other error, or a failed `fsync_dir(dir)` after it, is
   `storage_fatal` (fail closed, as `write_lease_authority` is).
2. **Invalidate** (`engine.cpp:1005`): `if (standby_()) write_role(dir, STANDBY)` becomes: when starting as a standby
   and `role != DirRole::STANDBY` (primary, missing, malformed), call `remove_lease_authority(dir)` first, then
   `write_role`. Both run before the record is read (`:1040`), the seed fetch (`:1016`), the shards (`:1208`) and the
   receivers (`:1386`).
3. **Primary writes** (`replication.cpp:482`, the `HelloAck` check): `Sender::Config` gains
   `NodeAuthority* authority` (set by `replica_config`, `engine.cpp:924-930`, as the receiver's is at `:923`). After a
   `HelloAck` passes (status 0, same nonzero ID), under `authority->mu`, if not `established`: `establish()`, then
   `established = true`, before the first record is shipped. Same once-per-directory guard the standby uses
   (`replication.cpp:727-731`).
4. **Message** (`engine.cpp:1059`): the `establish` log line drops "standby" ("lease authority verified with the
   peer").
5. **Test hook** (precedent: `debug_barrier_crash`, `snc.h:495-500`): `Engine::Config::debug_role_crash` (0 off;
   1: `_exit(9)` after the removal is durable, before `write_role`; 2: `_exit(9)` after `write_role`). Engine-level
   tests set it in a forked child; no `snc_server` flag.

Not changed: the start gate, `take_lease_block`, the seed paths, promotion, the record format.

## 2. Tests (`tests/test_lease_authority.cpp`, new case `role_loss`; real engine, child processes, real sockets)

Each with its negative mutation (the named piece removed alone must make the case fail).

| # | Case | Expected | Mutation |
|---|---|---|---|
| T1 | RL-A: primary on B meets its standby (record written), then standby toward A naming B (refused), role left / lost / damaged, start as primary on B with B handing out A's blocks | refused, all three | drop step 2: 8 of 8 reissued |
| T2 | Recovery: primary on B acknowledges 8 creates, meets its standby, role lost / damaged, restart on B | starts through the barrier; none of its 8 acknowledged IDs is issued again; the same start given its own old blocks again is refused and leaves the role lost | drop step 3: refused |
| T3 | Primary whose standby never connected, role lost | refused (unchanged) | n/a (control) |
| T4 | Crash point 1: old role `primary`, `debug_role_crash = 1` | role still `primary`, no record; restarts as an ordinary primary; nothing received in the crashed run (standby stats, WAL unchanged) | move the removal after `write_role`: record survives with role `standby` (T5 fails) |
| T5 | Crash point 2: old role `primary`, `debug_role_crash = 2` | role `standby`, no record; offline primary start refused ("never verified") until a handshake or seed, then allowed | drop step 2 |
| T6 | Crash points 1 and 2 with old role missing, then malformed | never starts as a primary from either state | drop step 2 |
| T7 | Removal fails (`DIR/lease_authority` replaced by a non-empty directory, so `unlink` fails) | start stops with `storage_fatal`; role file unchanged | ignore the unlink error |
| T8 | Standby restarted as a standby (role `standby`) | record kept; then started as a primary with no peer and no new handshake: starts, role `primary`, none of the old primary's 8 acknowledged IDs issued again | remove on every standby start: T8 fails |
| T9 | Promoted standby later rejoins as a standby of a new primary | record removed at the start, rewritten at the accepted handshake | drop step 2 |
| T10 | Refused `HelloAck` (other ID, ID 0, status 5, wrong space or history) | primary writes nothing | write before the check |
| T11 | Power loss during the transition (dm-log-writes, below) | no replayed image pairs role `standby` with a readable record; from a non-`primary` role a primary start succeeds exactly when a readable record is present (a missing or malformed role beside valid evidence is the recoverable T2 state) | reverse step 2's order |

Also: `experiments/afr_role_loss/offline_promotion_l1f.cpp` rerun against the implementation with its emulation
removed (its R-RL-2 rows become the real code's rows; the RL-B rows are unchanged, still 8 of 8, still UNRESOLVED);
`test_lease_authority`, `test_lease_witness`, `test_afr_r33.py`, `test_fail_closed` unchanged and green; full fast
suite in Release, ASan+UBSan and TSan at the final head, as for #266 and #269.

Crash ordering: T4-T6 kill the process at fixed points, which proves the program order of durable steps, not storage
order after a sudden power loss. Codex (review of `0a2443fd`, relayed by cody 2026-12-13 23:09 UTC): a 20-byte
record is not exempt from durability requirements. So the slice adds a power-loss test; T4-T6 and their mutations
stay.

**T11, power loss (dm-log-writes).** Uses the existing rig `bench/durability/dlw.py run` (loop device under
dm-log-writes, marks during the run, each mark's log replayed onto a fresh image = the disk after losing every
volatile cache at that instant) and the `durability.yml` hosted-VM job, which has device-mapper (the cloud container
does not).
- Workload (test-only driver, engine API, in the mount): repeat many times: put the directory in the "primary with a
  record" state (role `primary`, `DIR/lease_authority` written durably), then start it as a standby with no primary to
  meet (step 2 runs: removal, directory fsync, role `standby`), stop. A variant starts from role missing and malformed.
- Check on every replayed image: role `standby` with stale verification evidence (a readable record) is forbidden; and when the role does
  not read exactly `primary`, a start as a primary from the image (with blocks of the named authority) starts if and
  only if a readable record is present, and is otherwise refused by the "never verified its lease authority" gate. Any
  other image or refusal is a failure. (As built: a missing or malformed role beside a record is the workload's own
  starting state, a role-lost primary before its standby start removes anything, which is the T2 recovery case; the
  earlier wording that called that pair a failure contradicted T2.)
- Negative control: a build with step 2's order reversed (role written before the removal) must produce at least one
  failing mark. (As built: the driver writes role `standby`, waits 20 ms, then removes the record with the engine's own
  helper, without starting an Engine; it shows the rig catches that pair on disk, not that it would catch the engine's
  reversed order, whose window is one directory fsync.) A build that drops only the directory fsync is run and reported, but may pass on ext4, whose journal
  can order the unlink before the later rename anyway [INF]; that is a property of the file system, not evidence for
  the fsync, and the fsync stays.
- Recorded: marks, void marks, per-mark outcome, kernel and file system, as for the `snc_server` dlw job.

## 3. Risks to check during the build [INF]

- Existing tests where a former primary rejoins as a standby and is promoted again before it handshakes (failback in
  `test_afr_r33.py`, `test_lease_witness`, `test_baseline_ha`): under R-RL-2 such a promotion is refused until the
  handshake. If one exists, the test is wrong about safety or needs to wait for the handshake; neither is changed
  without saying so.
- `--rejoin` and `--adopt-role standby` both reach the same start path; T9 covers the first, `test_fail_closed`
  legacy cases the second.
- The primary's write runs on a shard thread, once per directory: one fsync of a 20-byte file at the first accepted
  handshake.

## 4. Decision for cody (after Codex)

Authorize this C++ slice as described (one PR; T1-T11 and their mutations; three-way adversarial verification;
final-head CI, recovery and replication tests, sanitizer qualification; merge only with Codex's approval), or not. Out
of scope: RL-B, witness architecture, general disaster-recovery tooling. Recommendation: yes. It is the smallest change that gives a primary that met its standby a way back
after losing its role file, and in the emulation it refuses every RL-A history the current code refuses.

## 5. As built (PR #279)

Evidence, GitHub-hosted VM, `durability` workflow job `role` [FACT-RUN]:

| Head | Engine run | Reversed control | No-fsync variant (reported) |
|---|---|---|---|
| `a2a37202` (run 49180019270) | 40/40 marks clean | 34/40 marks failed (detected) | 40/40 clean |
| `a84e3063` (run 49186444085) | 40/40 marks clean | 29/40 marks failed (detected) | 40/40 clean |

The no-fsync variant passes, so T11 does not show by itself that the directory fsync is necessary; on ext4 the later
role rename and its fsync may persist the unlink anyway [INF]. The fsync stays as the ordering the design requires.

Sanitizer qualification at `a2a37202`: Release, ASan+UBSan and TSan fast suites (ctest -LE slow) 61/61 each, no
sanitizer reports. `test_fail_closed` legacy_primary pinned the old refusal of a role-lost primary that had met its
standby; it now asserts the recovery (refused by the start barrier while the control plane is down, serving once it
answers).

Codex corrections on `a84e3063`: T2 now uses acknowledged IDs and asserts none is issued again; T8 starts the
restarted standby as a primary with no new handshake; status and T11 wording above. `snc-b2` stays red on the frozen
B1 identity (any engine change after 833ef22), classified separately; no benchmark criteria or hashes change.
Unchanged: RL-B UNRESOLVED, AFR-G-01 PARTIAL. A lone primary that never met a standby and loses its role file still
has no supported way back.
