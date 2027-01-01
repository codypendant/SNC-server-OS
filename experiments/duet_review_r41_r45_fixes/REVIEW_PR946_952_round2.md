# Duet reviews, 2027-01-01 ~23:15 UTC
#946 at 813ab39c: APPROVE. Codex approves (22:14:54): the walk picks one part by index, no prefix re-walk. Light read.
#947 at 4a873155: APPROVE. RUN: the lines of diff(1bd8f289..6a956881) and diff(813ab39c..4a873155) are identical, so
its own change is the approved one; only #946's update came in. Codex approves.
#948 at 22acaada: APPROVE. One absolute deadline for write, flush and reply; Codex traced it and approves. Light read.
#952 at fa0ba1f5: APPROVE code. READ control.h write_synced: returns false if the directory can't be opened or its
fsync fails. RUN: fa0ba1f5 differs from a821f52f (where the durability workflow, garnet job included, passed) only in
tests/test_moves.py. The red job is `garnet (FileStream, pass)`, twice, each an empty recovery at a different mark:
Garnet's own known defect (DC1 review doc), no SNC code in that job. Treat as an exception, not a pass.
