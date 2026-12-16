# R-0: Rust storage fault tests (2026-12-15)

R-0 of `docs/RUST_TRANSITION_READINESS.md` (criteria at #329 `b940dad`, merged `ded04ab`). cody approved it on
2026-12-15 at 22:30 UTC. The engine is unchanged apart from error labels and the test-only `faults` feature.

Runner: GitHub-hosted `ubuntu-24.04` VM (the `rust.yml` job "rust shard under dm-log-writes"), root, loop device
backed by a file in `/var/tmp/c7`, device-mapper on top where a case needs it. ext4 (`mkfs.ext4 -m 0 -N 64 -E
nodiscard`, mke2fs 1.47.0), mounted `noatime` (`data=journal` for `sync`). rustc 1.100.1, strace 6.8. Every
segment was opened with O_DIRECT (`direct_io true` in every row). 16 armed runs: the 13 R-0 cases each run an
unarmed control first; the three earlier cases (`eio`, `enospc`, `rollover`) run armed only. Afterwards the storage is restored (dm cases: linear table, `e2fsck -fy`, remount) and the server
restarted on it. Every account must then hold between its acknowledged and its sent deposits.

## Results

Final head after the mutation revert: `c7-f2b8d2e.jsonl`, 29 of 29 runs PASS (16 armed, 13 controls). Earlier full pass: `c7-f6adc94.jsonl`.
The table quotes `f6adc94`; the `f2b8d2e` rows match except where noted.

| Case | Fault | Observed | Outcome |
| --- | --- | --- | --- |
| sync | `data=journal`, dm `error` under load | `pwrite64(4<…/0000000000000001.wal>, …, 4096, 39481344) = 4096`, then `fdatasync(4<same>) = -1 EIO` | SIGABRT `WAL sync failed: Input/output error`; 0 acked lost; 1 unacked deposit recovered |
| header-write, header-sync, dir-sync, set-len (run) | failpoint, 2nd segment creation (rollover) | `fault injected: <point> pass 2` | SIGABRT `WAL segment rollover failed: segment <step>: Input/output error`; 0 acked lost |
| header-write, header-sync, dir-sync, set-len (open) | failpoint, 1st creation at the next start | `fault injected: <point> pass 1` | exit 1 `open: Io(… "segment <step>: …")`, never listened; clean retry serves, 0 acked lost |
| leftover-remove, leftover-sync (open) | header write fails once (leaves an empty segment), then a failpoint at removing it / syncing the dir | both failpoint lines | exit 1 `leftover segment removal` / `leftover segment directory sync`; clean retry serves, 0 acked lost |
| recovered-sync | dm-flakey `error_writes` (reads pass), caches dropped | `fsync(4<…/0000000000000001.wal>) = -1 EIO` | SIGABRT `syncing recovered WAL segments failed`, never listened, data files unchanged; 0 acked lost |
| read | dm `error` over the oldest segment's first record block, caches dropped | `read(4<…/0000000000000001.wal>, …, 67104768) = -1 EIO` | exit 1 `open: Io(… "reading …wal: Input/output error")` (not `Corrupt`), never listened, data files unchanged; 0 acked lost |
| eio, enospc, rollover | as before | | unchanged, PASS |

Note: in `10f3532` and in the final run `f2b8d2e` the failed sync returned EROFS instead of EIO (the journal had
aborted inside the same commit), and the final run recovered no unacknowledged deposit. The oracle accepts EIO or EROFS for the syncs, and only EIO for the read.

No case needed any manual SNC recovery. The clean restart served on the restored storage every time. `e2fsck -fy`
on the restored dm device is a filesystem step, done by the harness in every dm case.

## Negative check (mutations, reverted)

A mutated engine ignores the sync error in `flush`, treats a read error as end of log, ignores recovered-segment
sync errors, and ignores every segment-creation step's error. All 13 new armed cases failed against it. In the raw
rows of a run whose restart was refused, `bad` lists accounts with no balance read (`null`), not measured deficits.

- `sync`: the server kept going until the journal-aborted write failed. **One acknowledged deposit was lost**
  (an account recovered 49602 against 49603 acknowledged). This is the only mutation that measured a deficit.
- `header-write-run`: the restart refused the headerless segment (`bad segment header`), so no balance could be read.
  The other rollover cases aborted later with the wrong message (ENOSPC).
- The open cases served instead of refusing.
- `recovered-sync`: the open failed later, at the superblock write, with the wrong exit.
- `read`: the mutated server served from a log cut at the unreadable segment and replaced segment 1. The next restart
  refused the log (`starts at LSN 248545`), so no balance could be read.
- Leftover cases: with only the leftover handling mutated, removal failure fell through to `File exists` and the
  ignored directory sync served. Both FAIL (run locally on loop devices).

Files: `mutation-a358075-ci.jsonl` (stopped by the job's 30-minute limit after `set-len-open`),
`mutation-54bcdf0-ci.jsonl` (dm cases), `mutation-leftover-local.jsonl`.

## Harness self-test

`c7.py` checks its own sync oracle at start. A write on another segment, a short write, another thread's write,
a failed write, or an unexpected errno must all be rejected.
