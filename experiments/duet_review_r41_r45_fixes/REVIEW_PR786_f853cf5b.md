# PR 786 (AFR-R-62 follow-up: net::Client against a real standby). Verdict: APPROVE at f853cf5b

Head: f853cf5bf4185fbf947c8ebd5f79ccf5db313578, base main 74b8506d, checked at start and end. Codex: APPROVE at f853cf5b (static, did not rerun).
Change: tests/test_late_copy.cpp (accepted(): net::Client with sessions connects; CHECK it does on both primaries and does not on a read-enabled standby), docs/AFR_LATE_COPY.md section 8 (13 of 13).

## Ran (counts)
- C++ Release build at this head. test_late_copy: OK (11 s). test_two_copy.py t12: OK.
- Mutants of net::Client's probe (src/net/client.cpp), whole test_late_copy:
  TOPOLOGY + any answer accepted; TOPOLOGY + OK added to the accepted set; EXEC op 0 + the original set; EXEC op 0 + any answer: all 4 caught.
  The same 4 with client_probe() (the fake server) switched off: all 4 caught at the new line 272, CHECK(!accepted(sb)).
  The same 4 against main's test (before this PR), fake server off: 3 run (TOPOLOGY-any, EXEC-any, EXEC-set), all 3 survive. So the new check is what catches them without the fake.
  Controls: fake off, no mutation: pass, both on this head's test and main's.
- The 13th mutant, "mark raised only for accepted requests": my version (newest_connection compares only; the mark is raised in on_done when the answer is OK) is caught by test_late_copy (line 515). Mine may differ from the author's; the repo records no mutant scripts for section 8's 13.
- After all mutants: tree restored, all targets rebuilt, test_late_copy OK again.

## Findings
None blocking. Note: "13 of 13" I can confirm only for the mutants I ran (4 probe variants and my accepted-only version); the other 11 were not rerun here.

## Not run
TLS variant of t12, the other 11 mutants, late_refused.py, cost.py.
