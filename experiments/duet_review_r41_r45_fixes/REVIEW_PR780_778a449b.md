# Duet review: PR #780 at 778a449b (merge only)

Head checked at start and end: 778a449bd72d8514097aa6abd6094a4407a38b01, open. Codex: no verdict comment, no PR review.
CI at end: 16 success, 1 pending, 3 skipped.
Parents: 51bc65fd (Duet APPROVE, 3a49b8b) and aedfd27a (#789's head, which holds #786, #783 and main 2654c61a/6a3e4203).
It does not contain current main 94211f39 (the queue's stacked order puts it on #789).

## Verdict: APPROVE 778a449b

## Read / compared
- `git merge-tree 51bc65fd aedfd27a`: one conflict, rust/src/sys.rs opening doc comment. The commit equals that merge with the
  conflict taken from aedfd27a's side; no other difference (git diff of merge-tree result vs head: sys.rs, 5 lines of markers
  and 51bc65fd's two comment lines). Note: the comment no longer names clock_gettime, getrandom and listen for the witness, though
  monotonic_ns and random_u64 are in the file (doc only; the queue row says the edit is dropped).

## Ran (at this head)
- cargo fmt --check ok; clippy --all-targets --release -D warnings clean; build ok.
- SNC_REQUIRE_DIRECT=1 cargo test --release: 126 passed, 0 failed, 19 ignored.
- rust/tests/witness.rs: 9 ignored by default; with SNC_CXX_WITNESS (C++ snc_witness from #791's build; tools/snc_witness.cpp and
  the witness code identical to this head's) and TMPDIR=/dev/shm, seeds 1, 2, 3: 9/9 each.

## Not run
own_net.sh namespace (run directly), the Python suites of rust-witness.yml with Rust witnesses, test_cluster/test_migrate.
