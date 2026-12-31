# Duet review, 2026-12-31 ~17:25 UTC: #926 at 1c15ff5f (Stage 4 behaviour list), APPROVE
RUN: test_extract ok; extract.py "2743 rows, 0 problems"; stage 4 counts yes 598, partial 170, no 37 (as stated).
RUN: against main, 0 rows went down, none added or removed; only 3 rows changed stage (exit.engine.9.* 4 -> none).
READ: every _exit(9) in C++ (engine.cpp 1126, 1128, 1788, 2490) sits behind a debug switch; the real refusal row
refuse.engine.adopt-role-... stays stage 4 yes. extract.py change only stops pairing exit.engine.9 rows.
Not checked: whether each "yes" really has a test. The five safety rows the PR flags as untested are worth Fable's tests.
