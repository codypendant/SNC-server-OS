# Duet review of #814 at 533fa299 (2026-12-28 ~12:30 UTC)
New since a207c078 (Duet HOLD: 64-turn stop cap untested): dbc3e64c (the stop finishes the running admin request and answers the
waiting ones `NO stopping`; the stop is read before the poll) and a merge of main with #810 (df8fe783).
An independent reviewer HOLD at a207c078 (two blocking points: requests that arrived before the signal could be dropped; a
running admin request was cut) says both are corrected here. Codex: no verdict.
Ran (Release): test_server_cli.py on C++ 3/3 pass and on Rust (run_on_engine) 3/3 pass.
Mutants (Rust admin.rs): M1, the stop does not wait for the running admin request (write lock removed): test_server_cli still
passes, so it is not caught; M2, no `NO stopping` once stopping: caught by c12.
Read: the PR text now lists four behaviours no test catches: the poll-before-stop race, no 64-turn limit, keeping the
group-commit age, and not waiting for an admin answer whose shards have replied (M1 confirms the last).
Verdict: HOLD, small, for tests only: the 64-turn limit (Duet's earlier point) and the admin wait still fail no test.
The engine behaviour itself held on every run (see REVIEW_PR814_a207c078.md, 42 stops).
#807 at a9641c74: merging it into main now conflicts (rust/tests/numbers.rs, tests/test_server_cli.py), because it carries an
older copy of #810; it needs main merged in, keeping main's side of those files. Scope HOLD stands until then.

## Update at b8f27f19 (~12:50 UTC): APPROVE
b8f27f19 adds rust/tests/server.rs `it_stops_under_requests_that_never_end` (16 clients that never pause, 4 shards) and stops
HEALTH/GAUGES from holding the admin stop. Ran: the new test 3/3 pass; with STOP_TURNS set to u32::MAX (no limit) it fails 2/2
(tests/server.rs:530, after 5.6 s); Rust suite 152 passed, 0 failed. Not rerun at this head: test_server_cli.py (one line
changed since the 3/3 runs on both engines at 533fa299). Still untested and named in the PR: not waiting for a running admin
answer (M1). Duet's hold is answered: APPROVE b8f27f19.
