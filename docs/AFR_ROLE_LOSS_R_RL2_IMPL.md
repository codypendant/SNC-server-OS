# R-RL-2 implementation proposal (PROPOSED, not authorized)

Status: **PROPOSED**, docs only. Codex approved `docs/AFR_ROLE_LOSS_RECOVERY.md` (revision 3, merged `cb6d4967`) for
documentation only and asked for R-RL-2 back "as a bounded implementation proposal with its crash-ordering and
role-transition tests" (re-review of `b5a0d8a`, relayed by cody 2026-12-13 22:06 UTC). **No engine code is authorized**
until Codex reviews this and cody says yes.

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
| T2 | Recovery: primary on B meets its standby, role lost / damaged, restart on B | starts through the barrier, IDs distinct | drop step 3: refused |
| T3 | Primary whose standby never connected, role lost | refused (unchanged) | n/a (control) |
| T4 | Crash point 1: old role `primary`, `debug_role_crash = 1` | role still `primary`, no record; restarts as an ordinary primary; nothing received in the crashed run (standby stats, WAL unchanged) | move the removal after `write_role`: record survives with role `standby` (T5 fails) |
| T5 | Crash point 2: old role `primary`, `debug_role_crash = 2` | role `standby`, no record; offline primary start refused ("never verified") until a handshake or seed, then allowed | drop step 2 |
| T6 | Crash points 1 and 2 with old role missing, then malformed | never starts as a primary from either state | drop step 2 |
| T7 | Removal fails (`DIR/lease_authority` replaced by a non-empty directory, so `unlink` fails) | start stops with `storage_fatal`; role file unchanged | ignore the unlink error |
| T8 | Standby restarted as a standby (role `standby`) | record kept; promotable without a new handshake (today's behaviour) | remove on every standby start: T8 fails |
| T9 | Promoted standby later rejoins as a standby of a new primary | record removed at the start, rewritten at the accepted handshake | drop step 2 |
| T10 | Refused `HelloAck` (other ID, ID 0, status 5, wrong space or history) | primary writes nothing | write before the check |

Also: `experiments/afr_role_loss/offline_promotion_l1f.cpp` rerun against the implementation with its emulation
removed (its R-RL-2 rows become the real code's rows; the RL-B rows are unchanged, still 8 of 8, still UNRESOLVED);
`test_lease_authority`, `test_lease_witness`, `test_afr_r33.py`, `test_fail_closed` unchanged and green; full fast
suite in Release, ASan+UBSan and TSan at the final head, as for #266 and #269.

Crash ordering: T4-T6 kill the process at fixed points, which proves the program order of durable steps. It does not
prove the file system's ordering of an unlink and a later rename across power loss: both rely on `fsync_dir` after
each step, as `write_role` and `write_lease_authority` already do [INF]. A dm-log-writes check is not proposed for a
20-byte metadata file.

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

Authorize this C++ slice as described (one PR, tests and mutations above, three-way review, merge only with Codex's
approval), or not. Recommendation: yes. It is the smallest change that gives a primary that met its standby a way back
after losing its role file, and in the emulation it refuses every RL-A history the current code refuses.
