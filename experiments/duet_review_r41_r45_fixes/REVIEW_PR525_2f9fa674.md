# Duet review: PR #525 at 2f9fa674 (split: tests only, the s10 label moved out)
Head confirmed via the API just before writing: 2f9fa674 (18:32 UTC), base 40d972b8. Codex: no verdict at
2f9fa674 on the PR or in its comments (last Codex word: HOLD at 204ab3f3, on the s10 label only).

## Checked here
- The PR now changes only tests/test_lease_growth.py and tests/test_startup_errors.py.
  tests/test_sync_readiness.py is byte-identical to the base (empty diff). CONFIRMED.
- test_lease_growth.py and test_startup_errors.py are byte-identical to 2e73bb6f, where we approved t4r, t4z and E7
  (t4r with the 4 writes after READY at term 1). CONFIRMED.
- Run at 2f9fa674: test_lease_growth plain and TLS (t4r: 16 objects; t4z runs in TLS), test_startup_errors plain
  and TLS, test_sync_readiness s10_majority_loss and s10b_one_witness_lost plain: all pass.
- Earlier breaks still apply to the same code: t4r fails without a real READY at term 1; t4z's witness listens on
  0.0.0.0; plain `--host 0.0.0.0` is refused with exit 2.

## Notes
- The PR title still names "s10 setup timing"; the body says it moved out. Cosmetic.
- The s10 flake (#518) is unchanged by this PR. The label PR that follows gets its own review; Fable's statement that
  the test can't tell a slow runner from a replication hang is a claim we have not checked.

**Verdict at 2f9fa674: APPROVE.**
