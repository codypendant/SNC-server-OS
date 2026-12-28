# Duet review: PR #793 at 15263da1fd891af69e8d96c3a743ad5b4542c115

Head: 15263da1 at start and at end (gh api). Base 94211f39. Change vs 1ade343c: tests/test_xnode_proc.py only (ready_state, after_stop, x7b_reads; x7 loop branches on the value fc.wait returns) and CMakeLists adds x7b_reads to the test_xnode_proc add_test line.

Codex: no "Codex independent review at" comment on 15263da1 yet. Last one is HOLD at 1ade343c (missed-read race).

## Verdict: APPROVE (test-only change; Codex's race is closed, proven in the real process test)

## Ran (Release build at 15263da1, OpenSSL /home/user/openssl-3.5.10, -j2)
- x7b_reads: pass.
- x7b alone 6/6 pass (no late NOT READY occurred naturally in these 6). The full add_test line (x6 x7 x7b x7b_reads x33) 1/1: all pass.
- Codex's race in the real process test (probes/probe_race.py): node 4 SIGSTOPped 1.0 s just before node 3's first SIGSTOP forces a late NOT READY (v4 after READY v3, role4=s); fc.ha_state wrapped so the next two reads return None and then the older READY.
  - 15263da1, 3/3: retry path every time: late recorded [[4,0,true,0]], node 3 SIGCONT, stopped again, the injected None and older READY were refused by ready_state, node 4 promoted, node3_role "f", entries_both 8, pass.
  - 1ade343c, 2/2: wrong path every time: the second late() read got the injected None, the loop broke as "promoted" with node 4 still standby, node 3 never failed over (node3_role "p", entries_both 4, nothing recorded) and the test still PASSED. So the injection really exercises the race, and on the old head it led to a silent vacuous pass.
- Broken engine (probes/mutant_quarantine_live.diff: a quarantined entry keeps gating, so it counts toward live): x7b at 15263da1 fails 2/2 (node 1 xnode_remote_live 80 and 81, not 0).
- Test-logic mutants (probes/x7b_reads_mutants.txt), checked by x7b_reads:
  - M1 (re-read for the late check) and M1b: CAUGHT, but only by IndexError when the fake read list runs out, not by an assertion.
  - M2 (drop st[0] > ready[0]): CAUGHT.
  - M5 (return a bool): CAUGHT.
  - M6 (any role counts as promoted): CAUGHT.
  - M3 (drop the term/degraded/member match): NOT CAUGHT by x7b_reads. In the real x7b it fails 3/3, "timed out: group 1 READY again" (the witnesses show the promotion state before role(4) reads "p", and M3 takes that state for a late NOT READY). So it fails loudly, not silently.
  - M4 (drop the degraded check only): NOT CAUGHT by x7b_reads. Not run in the process test.
  - M7 (ready_state drops "> after"): NOT CAUGHT by x7b_reads. With the race injection x7b still passed 1/1, because the next loop read fresh state.

## Notes (not blocking)
1. x7b_reads pins the re-read and the version test but not the state match (M3) or ready_state (M7). A fixture read of a newer promotion state (term+1, member 1) would pin M3.
2. Pre-existing, from reading plus n3.log (inferred): the n3.log check uses the first "back in sync" line, which is the one from startup. It therefore does not prove that node 3 re-synced after the resume. ready_state is the real guard.

## Run vs inferred
Everything above is from runs except note 2 and the M3 mechanism, which is inferred from the witness and node logs.
Not run: M4 in the process test; x7b under CPU load; the ctest harness itself (the add_test command line was run directly instead).
