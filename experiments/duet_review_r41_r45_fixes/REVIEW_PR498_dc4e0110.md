# Duet review: PR #498 (test-only follow-up to #495 gaps) at dc4e0110
Head confirmed dc4e0110 via the API before writing. Codex: APPROVE at dc4e0110 (16:54:47 UTC, nonblocking comment nit).
CI at dc4e0110: running when written (2 success, 2 in progress, 3 skipped).

## #495 merge
#495 merged as b5b2aec7. Diff 39f170be..b5b2aec7 touches only docs/handoff (Codex review file, review queue): the
merged code is exactly what we approved. CONFIRMED.

## What the new tests guard, tested by breaking the code (all run here)
Each break is applied at dc4e0110, the named test run, and the failure read to check it fails for the right reason:
- Damaged lease_authority refusal removed (engine rebind): `test_lease_authority rebind` fails at the "untouched"
  check (files changed: the superblock got rewritten before recovery's own damaged-file refusal). Right reason:
  the later refusal has the same message, so the snapshot check is what tells them apart. CLOSED (survived at 39f170be).
- OLD == NEW allowed (parser): rebindflag fails, stderr is the later "needs --lease-authority NEW" message, not the
  parser's. Right reason (the test asserts the parser's message). CLOSED.
- F < 2^32 allowed: rebindflag fails, the server got as far as recovery ("records no lease authority"). Right
  reason. CLOSED.
- NEW == 0 allowed: rebindflag fails on the later-check message. Right reason.
- OLD == 0 allowed: caught, but by an older case ("0:b2" without --data-dir): the flag is then ignored, the server
  starts and the test times out after 20 s. Caught, through a hang rather than a clean assert. Note only.

## Our #495 gaps
- Closed: damaged authority file with the flag; the OLD==NEW and F<2^32 parser checks.
- Open (as Fable says): a superblock write torn during the rebind (no test hook). Harmless as built (the generation
  bump writes the other copy; INFERRED from write_superblock's copy choice, not run).
- Agree with Codex's nit: the Python comment says --lease-authority is NEW, but it is fixed at b2.

**Verdict at dc4e0110: APPROVE.**
