# Duet review: PR #799 at 8a396db3

- Head: 8a396db3017cd6d02c724c1bbbbbc6d01725cead (gh api at start and at end; unchanged). One commit on main 4e32321e:
  tests/test_witness.py (state files under /dev/shm), docs/PAXOS_BALLOTS.md section 8, docs/REPLICATION.md.
- Codex: **APPROVE at 8a396db3** (comment 8139542882, 04:51 UTC, static): asks to treat 300 ms as a reply budget with other
  overhead and the CI disk cause as inferred; notes the test checks decision order, not power-loss durability.
- Verdict: **APPROVE 8a396db3** (with notes).

## Read
The diff: the test change is only the four `tempfile.mkdtemp(..., dir="/dev/shm")` calls and a docstring paragraph;
no assertion, timeout or retry changed. tools/paxos.h save (fsync tmp, rename, fsync dir) and the 300 ms `broadcast`;
test_witness.py trial, multi_group, ready_order; CMakeLists (test_witness is in the fast tier and in tls_suite); the CI
job log of the failure (job 161459487706, read-only): `ready_order`, `adopted_not_ready: (12, 'NO no quorum')`, in TLS mode.

## Ran (counts; C++ Release build with OpenSSL 3.5.10; tools/ and src/ identical between main, #794's head and this head)
- test_witness.py BUILD, as ctest's add_test runs it, plain mode: 3 of 3 pass (23-24 s); /dev/shm left clean.
- TLS mode as the tls_suite job (SNC_TEST_TLS=1, PYTHONPATH=tests/tls_suite): 2 of 2 pass.
- TLS mode with 3 busy loops on the 4 CPUs: 3 of 3 pass. With 6 busy loops: 3 of 3 FAIL, in multi_group ("never learned
  every group's primary" x2, "another group's standby promoted" x1); not in ready_order. Starvation, not disk: the
  change does not claim to cover it, and main's test has the same exposure (inferred; main not run under load).
- LD_PRELOAD shim (probes/slowsync.c: fsync/fdatasync under a path sleep N ms, N read from a flag file at each call):
  - 160 ms on /tmp: main's test fails (all three witnesses slow: "never learned the primary"); this head passes, 1 run each.
  - 160 ms on /dev/shm: this head fails the same way, so the test still depends on the saves being fast, and the pass
    above comes from where the files are, not from a changed assertion.
- The doc's claim, three C++ snc_witness over the test's fake pair (probes/slow_witness.py, --failover-ms 1000):
  - 5 NOTREADY + 1 DEGRADE per cell (12 cells): 0 and 130 ms per fsync: all decided in every arrangement. 170 ms: all
    three slow -> NO no quorum (each ~3 s), DEGRADE NO no quorum; one slow, two fast -> decided; two slow, one stopped ->
    NO no quorum; one slow, one fast, one stopped -> NO no quorum.
  - Failover only (8 cells): at 130 ms promoted while slow in all four arrangements; at 170 ms promoted while slow only
    with two fast witnesses; in the three majority-slow cells no PROMOTE in 8 s, and the PROMOTE came 0.10-0.15 s after
    the delay was removed. Live witnesses agreed on the chosen state in every cell.
  - So the REPLICATION.md paragraph and the PAXOS_BALLOTS.md table hold as run here (my timings differ: these cells
    used 8 s of slowness, not 20 s).

## Attack: does the test change hide a real failure?
- The failure needs two saves that together pass 300 ms on a witness that must answer; on tmpfs a save no longer
  touches a disk. Everything else the test checks (never both a grant and a promotion, exactly one decision, same
  chosen state, the ready-order cases) is unchanged and still runs: CONFIRMED by reading the diff and by the shim run.
- That the CI runner's disk was the cause is inferred by the PR and by me; the job log does not show save times. Under
  heavy CPU starvation the new test still fails (in another function), so a future failure of this test on CI is not
  necessarily a disk.
- A slower save path (for example a third fsync) is no longer caught by this test. Nothing else in the fast tier times
  witness saves (inferred from a grep for /dev/shm and witness tests; not proven).

## Notes (not blocking)
1. At 130 ms, in the cells "all three slow" and "two slow, one stopped", the fake standby got 2 PROMOTEs (1 in every
   other cell): the promotion call was sent again while saves were slow. A real node treats a second PROMOTE at the same term as done
   (inferred from FakeNode only; not run against snc_server).
2. NOT READY blocks failover by design; the doc's table cells say "five NOTREADY ... and one promotion", so its
   promotion runs must have sent READY again or run separately. The table does not say which (inferred).
3. Other suites with witness state on the runner's disk keep the exposure; the PR says so.

## Not run
The Rust witness at 170 ms (the doc's sentence on Rust); 20 s slow periods; LEASES TAKE under delay; hosted CI.
