# Duet review: PR #783 (C++ ED-7) at c7a58e8c (and merge head 5f90704d)

- Head at start: c7a58e8c6c85e95f6bd7663637971576d646daf7. Head at end: 5f90704d (merge of main 2654c61a into c7a58e8c).
  5f90704d's tree a4b907fb equals `git merge-tree c7a58e8c 2654c61a` (clean merge, checked); main 4d314411..2654c61a changes
  no C++ (only tests/rust_tests.txt among src/include/tools/tests), so the C++ binaries are the same. Merges cleanly with main 6a3e4203.
- Codex: "Codex independent review at `c7a58e8c...` -- APPROVE ED-7 follow-up" (2026-12-28 01:08Z). No Codex verdict on 5f90704d.
- Verdict: APPROVE c7a58e8c; APPROVE 5f90704d as a clean merge of it (not re-run at 5f90704d).

## Ran (C++ Release, OpenSSL /home/user/openssl-3.5.10, -j2)
- test_two_copy t6b at c7a58e8c: 6/6 pass.
- test_s1 dst_promote at c7a58e8c: 5/5 pass (~5 s each; promoted_before_retry phase 0, serving 0; probe served 0).
- test_empty_primary early, twice at c7a58e8c: 1/1 pass each.
- Mutant 1 (ED-7 defeated: Shard::authorized() drops the record-term check, i.e. record taken as given; probes/783_mutant.diff):
  - test_empty_primary early: FAILS 2/2 (AssertionError {'OK','E_NOT_FOUND'}: the unrecorded primary answers).
  - test_two_copy t6b: PASSES 3/3. test_empty_primary twice: PASSES 3/3.
- Mutant 2 (NOT READY ignored: authorized() = lease only; probes/783_mutant2.diff): t6b FAILS 2/2 ("3 reads in 6 s").

## Attack
- recorded() now waits until the newest of "NOT READY recorded" / "standby back in sync" lines is NOT READY. Both strings exist in
  tools/snc_server.cpp (2441, 2507) and the NOT READY line prints only after not_ready() succeeded. This is stricter than before
  (old code could pass on a startup NOT READY followed by READY). Same 20 s timeout. Only loss: the timeout message no longer
  includes the node log (diagnostics only). Not a weakening.
- dst_promote SIGSTOP/SIGCONT: p is snc_ctl itself (ctl_bg Popen of the binary, not a shell), so the stop holds the driver. The
  assertion (promoted node not STAGED, not serving) now reads the promoted node's own state with no retry possible in between;
  the probe thread keeps sampling through. It removes a race that could fail the test spuriously; the claim checked is unchanged.
  Teardown on failure between STOP and CONT: Codex says Cluster teardown kills/reaps it (not checked by me).
- Finding (info, not blocking): t6b does not detect an ED-7 defeat (mutant 1 passes). t6b tests the NOT READY path, not ED-7;
  ED-7 is caught by test_empty_primary early. test_empty_primary twice also passes on mutant 1 (inferred: node 1 is kept silent by
  another mechanism, not by the record-term check), so "early" is the one test pinning ED-7's check.

## Not run
- Full test_two_copy / test_s1 / test_empty_primary suites; TLS port-auth tests; anything at 5f90704d.
