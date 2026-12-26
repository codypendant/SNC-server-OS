# Duet review: PR 696 at `cf062cdf` (AFR-R-56 S3: restart yield, NOT READY fence, ha-hold, resume)

- Head rechecked. Codex: HOLD at `cf062cdf` (21:25 UTC).
- Verdict: **HOLD** at `cf062cdf`, with Codex. Duet's own runs found no failure.

## Ran (Release build of the head)
- `test_restart_yield.py` 2/2 pass (9 cases: y16, y19, y20, y21, y17, yn1, y28, y28c, y688).
- `test_witness`, `test_primary_lease` (b5 strict), `test_promote_guard`: pass.
- Duet #692 N-1 is answered: yn1 (a standby whose endpoint the witnesses do not dial exits 5) passes.
- Codex point 2, the parse half: `--resume-single-copy abc`, `1x` and `""` are all accepted by the argument parser
  with no error (the run stops later at an unrelated missing-authority check). `strtoull` turns them into 0 or 1.

## Read
- Codex point 1: the Y1 setup swallows a `read_superblock` exception and installs `restart_check` only if the read
  returned a value (`snc_server.cpp:1317-1322`), so a failed first read skips Y1 while `Engine::start` reads the
  directory again. Agreed: fail closed there.
- Codex point 3 (refused resume after a rejoin rename) and the evidence gaps (T27c, T28 unknown CRC, T17 order, y21
  re-proof): agreed from the source; not run here.
- Classification: a standby that refuses the probe for any reason, including a history mismatch after this primary
  dropped an incomplete atomic group, counts as a conflict and is held. That is the fail-closed direction: before S3
  such a primary served degraded and could drop a transfer the standby had acknowledged. Fine as designed.
