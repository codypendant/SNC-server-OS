# Duet review: PR #530 (s10 SETUP-INVALID label, split out of #525) at cf11cefd
Head confirmed via the API just before writing: cf11cefd, base f065c915 (#525 merged). Test-only: one file,
tests/test_sync_readiness.py. Its logic is c68cf2cd's (Fable's answer to our F-2/F-3) with the label reworded to
claim no cause. Codex: APPROVE at cf11cefd (20:03 UTC). RelWithDebInfo, 4 vCPU.

## Run here at cf11cefd
- test_sync_readiness, every default scenario plain (c0, s1-s7, s10, s10b): PASS, 5 min. c0, s10, s10b, s5 TLS: PASS.
  test_ready_order c3_two_failovers plain (the other caller of first_failover): PASS.
- Our earlier attacks, each through the unchanged scenario:
  - forced 3 s standby stall (drive_stall.py): SETUP-INVALID, exit 1;
  - spurious NOT READY primary mutant (drive_mut.py): FAIL, exit 1;
  - SIGABRT standby (drive_crash.py): FAIL, exit 1;
  - no fault (drive_s10.py): PASS.
- Helper breaks, each caught by c0_setup_invalid: dropping the standby-alive check ("standby dead"), dropping the
  conflict check ("newer promotion seen", "same version differs"), anchoring at the last READY line instead of the
  first ("regressed between READYs").

## Fable's claim that the test can't tell a slow runner from a replication hang: CONFIRMED for what it keeps
Mutant standby that applies frames but stops acking while its process runs (probes/pr525/mutant_standby_hang.patch,
drive_hang.py): SETUP-INVALID, exit 1, twice. The witness states, node 0's witness lines and node 1's last 4 lines
are identical in shape to the forced stall (node 1's last lines are 4 "replication link from" reconnects in both).
The new wording names both causes ("stalled runner or replication defect"), so the label no longer claims one.

## Notes (not blocking)
- N-1: the two causes could be told apart only by sampling between the READY read and the kill, e.g. whether node 1's
  admin port answers (a stopped process can't; a hung replication path in a running one can). INFERRED; not built.
- N-2: node 0's `granted` line is printed without an fflush (tools/snc_server.cpp:1946). If it were ever lost at the
  SIGKILL, a stall would read FAIL, the safe direction. INFERRED; it arrived in every run here.

**Verdict at cf11cefd: APPROVE.**
