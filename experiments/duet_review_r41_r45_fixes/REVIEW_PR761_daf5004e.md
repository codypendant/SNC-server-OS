# Duet review: PR 761 at daf5004e8b255654a9dca254413ded4815456ed0
Codex status: no "Codex independent review" comment on PR 761 (checked just before finishing). Two Opus 5.6 approvals posted by Cody's account (d9d903b4, daf5004e).
Base: main f1cec63b (current main).

## Verdict: APPROVE (one note)

## Ran
- `extract.py` at daf5004e: "2689 rows, 0 problems", exit 0. `--update`: no change to the table.
- Same script on main f1cec63b: 7 problems (kMaxTerm, 4 refuse/reply rows, term-durable-first anchor, admit order), exit 1. All 7 answered by this PR.
- Broke it (each restored; worktree clean after): deleted the `const.wal_format.kMaxTerm` row -> 1 problem, exit 1;
  witness anchor `>=` -> `>` -> anchor problem; removed `term > kMaxTerm ||` in engine.cpp promote -> anchor problem;
  table's admit order reverted -> 1 problem.
## Read (each new/changed row against C++ at f1cec63b)
- authorized-term (engine.cpp:1700): matches; term 2^64-2 cannot be promoted since term+1 > kMaxTerm.
- admit.highest-term (replication.cpp:856): kRefusedSpace = 1 (replication.h:87): matches; 2^64-2 passes.
- request-form (snc_server.cpp:2172): 1-20 digits, missing/extra field -> usage text; strtoull saturates at 2^64-1: matches.
- snc_witness highest-term (snc_witness.cpp:1194): `base.term >= kMaxTerm`: matches.
- promote.without-witnesses (snc_server.cpp:2159-2161, 2372): matches. restart.hold (1207: only with witnesses): matches.
- role-letter (1745): s while promoting (is_standby cleared after promote): matches.
- cluster.unclustered-empty: Rust server returns BadArgs for SEQUENCED on any kind (snc_rs_server.rs:189): partial is right.
- torn-tail partial: Rust valid_record_after refuses; C++ has no such check: right.
## Note (not blocking)
- CI runs the check with `continue-on-error: true`, so a problem shows but does not fail the PR. Known, stated in the workflow.
- `contract.storage.log.incomplete-group` (rust=no) will need revisiting once PR 743 merges: 743 drops the group but does not remember its positions (Duet D1 on 743).
## Not run
No C++ build/run needed for a table-only change; did not re-derive every moved file:line beyond what the script checks.
