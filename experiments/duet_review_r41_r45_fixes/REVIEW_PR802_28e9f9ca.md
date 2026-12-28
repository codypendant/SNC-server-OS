# Duet review of PR #802 at 28e9f9ca (2026-12-28 ~06:45 UTC)
New since bcceb5d2 (APPROVE): 3ee2241a (rust/tests/server.rs: a started server is one that answers, not one whose port accepts;
after #794 the ports open before the directory) and 28e9f9ca, a merge of main 44062c33 (#794 merged). The PR's own lines against
main are bcceb5d2's plus that server.rs change (read). Codex: no verdict.
Ran (Release, this machine): the Rust suite 149 passed, 0 failed; server, commit, recovery, shard, cli 8 loops each, 0 failures.
a_write_waits_for_the_group_commit_time 10/10 with the new wait, and 10/10 with the old one put back: the race the commit fixes
did not show here; the fix rests on reading (#794's ports-first order), which is right.
Verdict: APPROVE 28e9f9ca.
